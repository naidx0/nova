//! A comment can be readable even when its destination or the rest of the discussion is not.
use super::{History, MOST, SAID, Said, at, bare, complete, letters, list, paging, text};
use serde_json::Value;
use std::collections::HashMap;

pub(super) fn comments(of: &Value) -> History {
    if let Some(words) = of.as_str().or(of["text"].as_str()) {
        let mut read = marked(words);
        read.whole &= paging::next(of, SAID) == paging::Next::End;
        return read;
    }
    let mut read = History { all: vec![], whole: paging::segment(of, SAID, MOST) };
    for group in list(of, SAID) {
        let grouped = group.get("comments").is_some();
        let outer = grouped.then(|| text(group, &["discussion_id", "id"])).flatten();
        let rows = if grouped { list(group, SAID) } else { vec![group] };
        if grouped && (rows.is_empty() || !complete(group, SAID, &[], MOST)) {
            read.whole = false;
        }
        let ambiguous = grouped
            && (outer.is_none()
                || group.get("discussion_id").is_some() && text(group, &["discussion_id"]) != outer
                || group.get("id").is_some() && text(group, &["id"]) != outer);
        for row in rows {
            let Some(mut it) = Said::of(row) else {
                read.whole = false;
                continue;
            };
            it.who = text(&row["created_by"], &["id"])
                .or_else(|| text(row, &["user_id", "created_by"]))
                .or_else(|| text(&row["user"], &["id"]))
                .or_else(|| text(&row["createdBy"], &["id"]))
                .unwrap_or_default();
            // A page or block parent is never a reply destination.
            let own = text(row, &["discussion_id"]);
            it.under = if ambiguous
                || row.get("discussion_id").is_some() && own.is_none()
                || own.is_some() && outer.is_some() && own != outer
            {
                None
            } else {
                own.or_else(|| outer.clone())
            };
            it.over = it.under.is_some() && (it.over || group["resolved"] == true);
            read.whole &= it.under.is_some() && !bare(&it.who).is_empty() && it.at > 0;
            read.all.push(it);
        }
    }
    read
}

type Attributes<'a> = HashMap<&'a str, &'a str>;

/// An attribute inside a quoted value is not another attribute. Duplicates make the head ambiguous.
fn attributes(mut head: &str) -> Option<Attributes<'_>> {
    let mut fields = HashMap::new();
    while !head.trim_start().is_empty() {
        let (name, rest) = head.trim_start().split_once('=')?;
        let (name, rest) = (name.trim_end(), rest.trim_start());
        let quote = rest.chars().next().filter(|&c| matches!(c, '"' | '\''))?;
        let (value, rest) = rest[1..].split_once(quote)?;
        if name.is_empty()
            || name.contains(char::is_whitespace)
            || fields.insert(name, value).is_some()
            || !rest.is_empty() && !rest.starts_with(char::is_whitespace)
        {
            return None;
        }
        head = rest;
    }
    Some(fields)
}

fn tag(words: &str) -> Option<(&str, &str)> {
    let mut quote = None;
    for (i, c) in words.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            None if matches!(c, '"' | '\'') => quote = Some(c),
            None if c == '>' => return Some((words[..i].trim_end(), &words[i + 1..])),
            _ => {}
        }
    }
    None
}

fn comment(head: &str, words: &str, group: Option<(&str, bool)>) -> Option<Said> {
    let fields = attributes(head)?;
    let field =
        |names: &[&str]| names.iter().find_map(|key| fields.get(key).copied().map(str::trim).filter(|s| !s.is_empty()));
    let who = field(&["user", "user-url", "user-id", "author", "created-by"])?;
    let at = at(field(&["datetime", "created-time", "created", "timestamp"])?)?;
    let id = field(&["id", "url"]).map_or_else(|| format!("{} {at}", bare(who)), str::to_owned);
    let text = letters::unmarked(words).trim().to_owned();
    if text.is_empty() {
        return None;
    }
    Some(Said {
        id,
        who: who.into(),
        at,
        text,
        under: group.map(|g| g.0.to_owned()),
        over: group.is_some_and(|g| g.1),
        ..Said::default()
    })
}

/// The service also returns fragments of marked text. Only balanced, counted lists can prove absence.
fn marked(mut rest: &str) -> History {
    let mut read = History { all: vec![], whole: true };
    let (mut root, mut total, mut groups) = (false, None, 0usize);
    let (mut start, mut group) = (None, None);
    while let Some((before, after)) = rest.split_once('<') {
        read.whole &= before.trim().is_empty();
        let Some((head, after)) = tag(after) else {
            read.whole = false;
            break;
        };
        rest = after;
        let closed = head.ends_with('/');
        let head = head.strip_suffix('/').unwrap_or(head).trim_end();
        let (name, more) = head.split_once(char::is_whitespace).unwrap_or((head, ""));
        match name {
            "discussions" => {
                read.whole &= !root && total.is_none() && groups == 0;
                total = attributes(more).and_then(|fields| fields.get("total-count")?.parse::<usize>().ok());
                root = !closed;
            }
            "/discussions" => {
                read.whole &= root && start.is_none() && more.is_empty();
                root = false;
                start = None;
                group = None;
            }
            "discussion" => {
                groups += 1;
                read.whole &= root && start.is_none();
                start = (!closed).then_some(read.all.len());
                group = attributes(more).and_then(|fields| {
                    let id = fields.get("id").copied()?.trim();
                    let over = match fields.get("resolved").copied() {
                        None | Some("false") => false,
                        Some("true") => true,
                        _ => return None,
                    };
                    (!closed && !id.is_empty()).then_some((id, over))
                });
                read.whole &= group.is_some();
            }
            "/discussion" => {
                read.whole &= start.take().is_some_and(|n| n < read.all.len()) && more.is_empty();
                group = None;
            }
            "comment" if !closed => {
                let Some((words, after)) = rest.split_once("</comment") else {
                    read.whole = false;
                    break;
                };
                let Some(after) = after.trim_start().strip_prefix('>') else {
                    read.whole = false;
                    break;
                };
                rest = after;
                if let Some(it) = comment(more, words, group) {
                    read.whole &= it.under.is_some();
                    read.all.push(it);
                } else {
                    read.whole = false;
                }
            }
            _ => read.whole = false,
        }
    }
    read.whole &= rest.trim().is_empty() && start.is_none() && !root && total == Some(groups);
    read
}
