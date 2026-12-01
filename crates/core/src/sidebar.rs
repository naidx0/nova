//! The sidebar as the person arranged it (owner, Nov 5 2026: "the sidebar is yours"): per person per workspace, the
//! sections' order (the Direct list is one of them, `DIRECT`), each section's rows top to bottom (a row moved to another
//! section is listed there), the pinned rows and the hidden sections. One JSON document in `app_kv` at
//! `sidebar.layout.<workspace or main>.<person>` (no schema change); a write reports `Settings { workspace }`, so every
//! shell following the settings reads it again. A workspace nobody arranged yet reads [`SidebarLayout::default`]: the
//! store's sections in the store's order, Direct last, nothing pinned or hidden.
use crate::changes::Change;
use crate::chatapi::ApiError;
use crate::store::Store;
use serde::{Deserialize, Serialize};

/// The section id of the Direct list.
pub const DIRECT: &str = "@direct";
/// Ids and keys longer than this, or more entries than [`MAX_ENTRIES`] in one list, are refused.
const MAX_LEN: usize = 256;
const MAX_ENTRIES: usize = 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidebarLayout {
    /// Section ids top to bottom (a project section's title, `DIRECT`); a section not named keeps the store's place,
    /// above the named ones.
    #[serde(default)]
    pub sections: Vec<String>,
    /// Per section, its rows' keys top to bottom (a thread `t40`, a group chat, a Pilot's id).
    #[serde(default)]
    pub rows: Vec<(String, Vec<String>)>,
    /// Pinned rows top to bottom, by the route they open (`channel:t40`, `dm:researcher`, `home`).
    #[serde(default)]
    pub pinned: Vec<String>,
    /// Sections the person hid.
    #[serde(default)]
    pub hidden: Vec<String>,
}

fn check(what: &str, list: &[String]) -> Result<(), ApiError> {
    if list.len() > MAX_ENTRIES {
        return Err(ApiError::invalid(format!(
            "{what}: at most {MAX_ENTRIES} entries"
        )));
    }
    match list.iter().find(|s| s.is_empty() || s.len() > MAX_LEN) {
        Some(bad) => Err(ApiError::invalid(format!(
            "{what}: {bad:?} is not 1 to {MAX_LEN} characters"
        ))),
        None => Ok(()),
    }
}

/// Each entry once, the first place it was named.
fn dedupe(list: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    list.retain(|s| seen.insert(s.clone()));
}

impl SidebarLayout {
    /// Refuses an empty or overlong id and too many entries; keeps each entry's first place.
    fn checked(mut self) -> Result<Self, ApiError> {
        check("sections", &self.sections)?;
        check("pinned", &self.pinned)?;
        check("hidden", &self.hidden)?;
        let titles: Vec<String> = self.rows.iter().map(|(s, _)| s.clone()).collect();
        check("rows", &titles)?;
        for (s, keys) in &self.rows {
            check(s, keys)?;
        }
        dedupe(&mut self.sections);
        dedupe(&mut self.pinned);
        dedupe(&mut self.hidden);
        let mut seen = std::collections::HashSet::new();
        self.rows.retain(|(s, _)| seen.insert(s.clone()));
        for (_, keys) in self.rows.iter_mut() {
            dedupe(keys);
        }
        Ok(self)
    }
}

fn kv_key(workspace: Option<&str>, person: &str) -> String {
    format!("sidebar.layout.{}.{person}", workspace.unwrap_or("main"))
}

impl Store {
    fn sidebar_scope(&self, workspace: Option<&str>, person: &str) -> Result<String, ApiError> {
        if person.is_empty() || person.len() > MAX_LEN {
            return Err(ApiError::invalid("person: 1 to 256 characters"));
        }
        if let Some(w) = workspace {
            match self.workspace(w) {
                Ok(Some(_)) => {}
                Ok(None) => return Err(ApiError::not_found(format!("There is no workspace {w}."))),
                Err(e) => return Err(ApiError::invalid(e.to_string())),
            }
        }
        Ok(kv_key(workspace, person))
    }

    /// The person's sidebar in a workspace (`None`: Main, the store with no workspace); the default when never arranged.
    pub fn sidebar_layout(
        &self,
        workspace: Option<&str>,
        person: &str,
    ) -> Result<SidebarLayout, ApiError> {
        let key = self.sidebar_scope(workspace, person)?;
        Ok(self
            .kv(&key)?
            .and_then(|j| crate::json_from_str(&j).ok())
            .unwrap_or_default())
    }

    /// Keeps `layout` as the person's sidebar in the workspace and returns it as kept.
    pub fn sidebar_layout_set(
        &self,
        workspace: Option<&str>,
        person: &str,
        layout: SidebarLayout,
    ) -> Result<SidebarLayout, ApiError> {
        let key = self.sidebar_scope(workspace, person)?;
        let layout = layout.checked()?;
        let json = crate::json_to_string(&layout).map_err(|e| ApiError::invalid(e.to_string()))?;
        self.set_kv(&key, &json)?;
        self.changed(Change::Settings {
            workspace: workspace.map(String::from),
        });
        Ok(layout)
    }

    /// Pins `key` (last in the pinned block) or unpins it.
    pub fn sidebar_pin(
        &self,
        workspace: Option<&str>,
        person: &str,
        key: &str,
        pinned: bool,
    ) -> Result<SidebarLayout, ApiError> {
        let mut layout = self.sidebar_layout(workspace, person)?;
        layout.pinned.retain(|k| k != key);
        if pinned {
            layout.pinned.push(key.to_string());
        }
        self.sidebar_layout_set(workspace, person, layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_workspace_reads_the_default_and_each_person_and_workspace_keeps_its_own_kv() {
        let s = Store::memory_db().unwrap();
        let a = s.create_workspace("Harbor", "me").unwrap().id;
        let b = s.create_workspace("Side", "me").unwrap().id;
        assert_eq!(
            s.sidebar_layout(Some(&a), "me").unwrap(),
            SidebarLayout::default()
        );
        let mine = SidebarLayout {
            sections: vec![DIRECT.into(), "Website launch".into()],
            rows: vec![("Website launch".into(), vec!["t2".into(), "t1".into()])],
            pinned: vec!["channel:t1".into()],
            hidden: vec!["Group chats".into()],
        };
        assert_eq!(
            s.sidebar_layout_set(Some(&a), "me", mine.clone()).unwrap(),
            mine
        );
        assert_eq!(s.sidebar_layout(Some(&a), "me").unwrap(), mine);
        assert_eq!(
            s.sidebar_layout(Some(&b), "me").unwrap(),
            SidebarLayout::default(),
            "another workspace"
        );
        assert_eq!(
            s.sidebar_layout(Some(&a), "priya").unwrap(),
            SidebarLayout::default(),
            "another person"
        );
        assert_eq!(
            s.sidebar_layout(None, "me").unwrap(),
            SidebarLayout::default(),
            "Main"
        );
        let stored = s
            .kv(&format!("sidebar.layout.{a}.me"))
            .unwrap()
            .expect("in app_kv");
        assert_eq!(
            crate::json_from_str::<SidebarLayout>(&stored).unwrap(),
            mine
        );
    }

    #[test]
    fn pin_and_unpin_keep_the_rest_and_a_write_reports_the_change() {
        let mut s = Store::memory_db().unwrap();
        let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let h = heard.clone();
        s.set_change_hook(move |c| h.lock().unwrap().push(c.event()));
        let l = s.sidebar_pin(None, "me", "channel:t4", true).unwrap();
        let l2 = s.sidebar_pin(None, "me", "dm:scout", true).unwrap();
        assert_eq!(
            (l.pinned.len(), l2.pinned),
            (1, vec!["channel:t4".to_string(), "dm:scout".into()])
        );
        let back = s.sidebar_pin(None, "me", "channel:t4", false).unwrap();
        assert_eq!(
            back.pinned,
            ["dm:scout"],
            "unpin takes it out, the order of the rest kept"
        );
        assert_eq!(heard.lock().unwrap().as_slice(), ["settings://changed"; 3]);
    }

    #[test]
    fn a_bad_layout_is_refused_and_repeats_are_kept_once() {
        let s = Store::memory_db().unwrap();
        let bad = SidebarLayout {
            pinned: vec![String::new()],
            ..Default::default()
        };
        assert_eq!(
            s.sidebar_layout_set(None, "me", bad).unwrap_err().code,
            "invalid"
        );
        assert_eq!(
            s.sidebar_layout(None, "me").unwrap(),
            SidebarLayout::default(),
            "nothing written"
        );
        assert_eq!(
            s.sidebar_layout(Some("nope"), "me").unwrap_err().code,
            "not_found"
        );
        assert_eq!(s.sidebar_layout(None, "").unwrap_err().code, "invalid");
        let twice = SidebarLayout {
            sections: vec!["A".into(), "B".into(), "A".into()],
            ..Default::default()
        };
        assert_eq!(
            s.sidebar_layout_set(None, "me", twice).unwrap().sections,
            ["A", "B"]
        );
    }
}
