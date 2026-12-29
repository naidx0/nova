//! A list can have paging information on its envelope, on the list itself or both.
use super::{Asks, Ms, now, text};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{cell::RefCell, collections::BTreeMap};

#[derive(Debug, PartialEq)]
pub(super) enum Next<'a> {
    End,
    More(&'a Value),
    Unknown,
}

/// Unreadable or contradictory markers never establish that an absent item went away.
pub(super) fn next<'a>(mut page: &'a Value, names: &[&str]) -> Next<'a> {
    let (mut more, mut token) = (None, None);
    while page.is_object() {
        for key in ["", "pagination", "pageInfo", "page_info"] {
            let info = if key.is_empty() { Some(page) } else { page.get(key) };
            let Some(info) = info else { continue };
            let mut known = false;
            for field in ["has_more", "hasMore", "hasNextPage", "has_next_page", "more"] {
                let Some(value) = info.get(field) else { continue };
                let Some(flag) = value.as_bool() else { return Next::Unknown };
                if more.replace(flag).is_some_and(|old| old != flag) {
                    return Next::Unknown;
                }
                known = true;
            }
            for field in ["next", "next_cursor", "nextCursor", "endCursor", "end_cursor"] {
                let Some(value) = info.get(field) else { continue };
                // A GraphQL end cursor is present on the final page too.
                if matches!(field, "endCursor" | "end_cursor") && more != Some(true) {
                    continue;
                }
                known = true;
                if value.is_null() || value == false || value == "" {
                    continue;
                }
                if (!value.is_u64() && value.as_str().is_none_or(|s| s.trim().is_empty()))
                    || token.replace(value).is_some_and(|old| old != value)
                {
                    return Next::Unknown;
                }
            }
            if !key.is_empty() && !known {
                return Next::Unknown;
            }
        }
        let Some(inner) = names.iter().find_map(|key| page.get(*key).filter(|it| it.is_array() || it.is_object()))
        else {
            break;
        };
        page = inner;
    }
    match (more, token) {
        (Some(true), None) | (Some(false), Some(_)) => Next::Unknown,
        (_, Some(value)) => Next::More(value),
        (_, None) => Next::End,
    }
}

pub(super) fn complete(of: &Value, names: &[&str], needs: &[&[&str]], limit: usize) -> bool {
    next(of, names) == Next::End && rows(of, names, needs, limit)
}

/// All records on this page are present. A known continuation can explain a page at the limit.
pub(super) fn segment(of: &Value, names: &[&str], limit: usize) -> bool {
    match next(of, names) {
        Next::End => rows(of, names, &[], limit),
        Next::More(_) => rows(of, names, &[], limit + 1),
        Next::Unknown => false,
    }
}

fn rows(of: &Value, names: &[&str], needs: &[&[&str]], limit: usize) -> bool {
    let mut page = of;
    loop {
        if let Some(rows) = page.as_array() {
            return rows.len() < limit && rows.iter().all(|it| needs.iter().all(|keys| text(it, keys).is_some()));
        }
        let Some(inner) = names.iter().map(|key| &page[*key]).find(|it| it.is_array() || it.is_object()) else {
            return false;
        };
        page = inner;
    }
}

pub(super) type Positions = BTreeMap<String, Position>;

/// Where to resume a single list. One project can have many pages even when its team has only one.
#[derive(Clone, Default, Deserialize, Serialize)]
pub(super) struct Position {
    after: Value,
    skip: usize,
    /// Start of a scan whose preceding pages all had usable rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    began: Option<Ms>,
}

pub(super) struct Page<'a> {
    name: String,
    here: Position,
    save: &'a RefCell<Positions>,
}

impl Asks<'_> {
    pub(super) fn page(&self, name: impl Into<String>) -> Page<'_> {
        let name = name.into();
        let here = self.pages.borrow_mut().remove(&name).unwrap_or_default();
        Page { name, here, save: &self.pages }
    }
}

const AFTER: [&str; 4] = ["cursor", "startcursor", "after", "until"];

pub(super) fn cursor(name: &str) -> bool {
    AFTER.contains(&name)
}

impl Page<'_> {
    pub(super) fn first(&self) -> bool {
        self.here.after.is_null() && self.here.skip == 0
    }

    /// Each tool is told only the fields it declares.
    pub(super) fn args(&self) -> Vec<(&'static str, Value)> {
        if self.here.after.is_null() {
            return vec![];
        }
        AFTER.map(|key| (key, self.here.after.clone())).into()
    }

    /// The final page alone cannot establish that something on a previous page disappeared.
    pub(super) fn advance(&self, of: &Value, names: &[&str]) -> bool {
        if let Next::More(after) = next(of, names)
            && after != &self.here.after
        {
            self.save.borrow_mut().insert(self.name.clone(), Position { after: after.clone(), ..Position::default() });
        }
        self.first()
    }

    /// A traversal can establish a cutoff even when no single page contains every assignment.
    pub(super) fn scan(&self, of: &Value, names: &[&str], needs: &[&[&str]], limit: usize) -> Option<Ms> {
        let first = self.advance(of, names);
        let began = if first { now() } else { self.here.began? };
        if let Some(next) = self.save.borrow_mut().get_mut(&self.name)
            && rows(of, names, needs, limit + 1)
        {
            next.began = Some(began);
        }
        complete(of, names, needs, limit).then_some(began)
    }

    /// Finish the rows we already received before advancing to the next server page.
    pub(super) fn batch<'a, T>(&self, of: &Value, names: &[&str], rows: &'a [T], count: usize) -> &'a [T] {
        let start = if self.here.skip < rows.len() { self.here.skip } else { 0 };
        let end = (start + count).min(rows.len());
        if end < rows.len() {
            self.save.borrow_mut().insert(self.name.clone(), Position { skip: end, ..self.here.clone() });
        } else {
            self.advance(of, names);
        }
        &rows[start..end]
    }
}
