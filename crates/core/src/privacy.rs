//! Privacy, setup progress, export and reset (docs/redesign/GAPS.md 2.9; Settings 623, 624, 627): two more settings
//! documents in `app_kv`, a zip of the person's own data, and a reset of every settings document.
use crate::changes::Change;
use crate::chatapi::ApiError;
use crate::settings::AppSettings;
use crate::store::Store;
use rusqlite::types::ValueRef;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::io::Write;
use std::path::Path;

const PRIVACY: &str = "settings.privacy";
const SETUP: &str = "settings.setup";
/// The guided setup's steps, in order (627).
pub const STEPS: [&str; 5] = ["workspace", "providers", "tools", "pilots", "voice"];

/// What leaves this computer and how long chats stay (623). Every default is the private one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Privacy {
    /// Delete chats after this many days; `None` keeps them.
    pub delete_after_days: Option<u32>,
    pub require_touch_id: bool,
    pub crash_reports: bool,
    pub usage_stats: bool,
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            delete_after_days: None,
            require_touch_id: true,
            crash_reports: false,
            usage_stats: false,
        }
    }
}

/// Keys older builds wrote and nothing reads any more (1037, 1106, 1107). Dropped before parsing, on load and on a
/// patch, so an old document keeps its other values; any other unknown key is still refused.
const LEGACY_PRIVACY_KEYS: [&str; 2] = ["provider_training", "sync_chats"];

fn privacy_from(mut doc: Map<String, Value>) -> Result<Privacy, serde_json::Error> {
    for k in LEGACY_PRIVACY_KEYS {
        doc.remove(k);
    }
    serde_json::from_value(Value::Object(doc))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    pub id: &'static str,
    /// `todo`, `current` or `done`.
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Setup {
    pub steps: Vec<Step>,
    /// The pilot leading setup, and its thread.
    pub pilot: Option<String>,
    pub thread_id: Option<i64>,
    pub finished: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Exported {
    pub path: String,
    pub bytes: u64,
    pub files: usize,
}

/// `patch`'s keys laid over `doc`'s (one level; `null` removes).
fn lay(doc: &mut Map<String, Value>, patch: &Value) -> Result<(), ApiError> {
    let p = patch
        .as_object()
        .ok_or_else(|| ApiError::invalid("The patch is an object."))?;
    for (k, v) in p {
        match v {
            Value::Null => doc.remove(k),
            _ => doc.insert(k.clone(), v.clone()),
        };
    }
    Ok(())
}

impl Store {
    /// The stored document parsed: `None` when nothing is stored, `Some(Err)` when it is there but does not parse.
    fn privacy_stored(&self) -> Result<Option<Result<Privacy, serde_json::Error>>, ApiError> {
        Ok(self
            .kv(PRIVACY)?
            .map(|j| crate::json_from_str::<Map<String, Value>>(&j).and_then(privacy_from)))
    }

    /// The log line for a stored document that does not parse: the error's kind and the field it names (a key, never
    /// a value; `from_value` has no position) or, for broken JSON, where. `None` once this store has said it (1137).
    fn unreadable_note(&self, e: &serde_json::Error) -> Option<String> {
        static SAID: crate::sync::Mutex<std::collections::BTreeSet<String>> =
            crate::sync::Mutex::new(std::collections::BTreeSet::new());
        // Keyed by path for once-per-store, but the path (home folder, user name) never reaches the line (1155).
        let path = self.conn.path().unwrap_or_default().to_string();
        if !SAID.lock().ok()?.insert(path) {
            return None;
        }
        // Only these serde messages quote a field name; every other quote may be a stored value (1155).
        let msg = e.to_string();
        let field = ["unknown field `", "missing field `", "duplicate field `"]
            .iter()
            .find_map(|p| msg.strip_prefix(p)?.split('`').next())
            // A stored key could forge lines or escapes: keep a short plain name only (review of 1164).
            .map(|f| {
                f.chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .take(64)
                    .collect::<String>()
            });
        let at = match field {
            Some(field) if field.is_empty() => String::new(),
            Some(field) => format!(" at field `{field}`"),
            None if e.line() > 0 => format!(" at line {} column {}", e.line(), e.column()),
            None => String::new(),
        };
        Some(format!(
            "privacy: the stored document does not parse ({:?}{at}); showing the defaults",
            e.classify()
        ))
    }

    /// True while a privacy document is stored that does not parse: the page says its values are the defaults.
    pub fn privacy_unreadable(&self) -> Result<bool, ApiError> {
        Ok(matches!(self.privacy_stored()?, Some(Err(_))))
    }

    /// The defaults stand in for a document that does not parse (logged once per store, without its content); a save
    /// then refuses rather than overwrite it (1121).
    pub fn privacy(&self) -> Result<Privacy, ApiError> {
        match self.privacy_stored()? {
            Some(Ok(p)) => Ok(p),
            Some(Err(e)) => {
                if let Some(line) = self.unreadable_note(&e) {
                    eprintln!("{line}");
                }
                Ok(Privacy::default())
            }
            None => Ok(Privacy::default()),
        }
    }

    pub fn privacy_set(&self, patch: &Value) -> Result<Privacy, ApiError> {
        if let Some(Err(_)) = self.privacy_stored()? {
            return Err(ApiError::conflict(
                "The saved privacy settings could not be read (a newer Sequence may have written them), so nothing was changed. Update Sequence, or reset settings in Advanced.",
            ));
        }
        let mut doc = serde_json::to_value(self.privacy()?)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        lay(&mut doc, patch)?;
        let p = privacy_from(doc).map_err(|e| ApiError::invalid(e.to_string()))?;
        if p.delete_after_days
            .is_some_and(|d| !(1..=3650).contains(&d))
        {
            return Err(ApiError::invalid(
                "Delete chats after 1 to 3650 days, or never (null).",
            ));
        }
        self.set_kv(PRIVACY, &crate::json_to_string(&p).unwrap_or_default())?;
        crate::memlayers::oplog::pref_logged(&self.conn, PRIVACY, patch)?;
        Ok(p)
    }

    pub fn setup_state(&self) -> Result<Setup, ApiError> {
        let doc = self.settings_doc(SETUP)?;
        Ok(Setup {
            steps: STEPS
                .iter()
                .map(|id| Step {
                    id,
                    state: doc
                        .get("steps")
                        .and_then(|s| s[*id].as_str())
                        .unwrap_or("todo")
                        .into(),
                })
                .collect(),
            pilot: crate::legacy::pilot_key(&Value::Object(doc.clone()))
                .as_str()
                .map(String::from),
            thread_id: doc.get("thread_id").and_then(Value::as_i64),
            finished: doc
                .get("finished")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    /// `patch`: `{ steps?: { step: "todo" | "current" | "done" }, pilot?, thread_id?, finished? }`; at most one step is
    /// current.
    pub fn setup_state_set(&self, patch: &Value) -> Result<Setup, ApiError> {
        let mut doc = self.settings_doc(SETUP)?;
        let mut steps = doc.get("steps").cloned().unwrap_or(json!({}));
        if let Some(s) = patch.get("steps") {
            let s = s
                .as_object()
                .ok_or_else(|| ApiError::invalid("steps is an object of step to state."))?;
            for (id, state) in s {
                if !STEPS.contains(&id.as_str()) {
                    return Err(ApiError::invalid(format!(
                        "There is no setup step {id}: use {}.",
                        STEPS.join(", ")
                    )));
                }
                if !["todo", "current", "done"].contains(&state.as_str().unwrap_or("")) {
                    return Err(ApiError::invalid("A step is todo, current or done."));
                }
                steps[id] = state.clone();
            }
        }
        if steps
            .as_object()
            .is_some_and(|s| s.values().filter(|v| *v == "current").count() > 1)
        {
            return Err(ApiError::invalid("One step at a time is current."));
        }
        let mut rest = patch.as_object().cloned().unwrap_or_default();
        rest.remove("steps");
        for (k, v) in &rest {
            let ok = match k.as_str() {
                "pilot" => {
                    v.is_null()
                        || v.as_str()
                            .is_some_and(|c| !c.trim().is_empty() && c.len() <= 64)
                }
                "thread_id" => v.is_null() || v.is_i64(),
                "finished" => v.is_boolean(),
                _ => false,
            };
            if !ok {
                return Err(ApiError::invalid(format!("Setup has no {k} like that.")));
            }
        }
        lay(&mut doc, &Value::Object(rest))?;
        doc.insert("steps".into(), steps);
        self.set_kv(SETUP, &Value::Object(doc).to_string())?;
        self.setup_state()
    }

    /// Every settings document back to its defaults (624 "Reset all settings"): Main, each workspace's overrides, notify,
    /// privacy and the pilot defaults. Setup progress stays.
    pub fn settings_reset(&self) -> Result<AppSettings, ApiError> {
        self.conn.execute(
            "DELETE FROM app_kv WHERE (key LIKE 'settings.%' AND key<>?1) OR key IN ('pilots.defaults','captains.defaults')",
            [SETUP],
        )?;
        // The reset reaches every computer: a null patch drops each synced document's synced fields.
        for (key, _) in crate::memlayers::oplog::SYNCED {
            crate::memlayers::oplog::pref_logged(&self.conn, key, &Value::Null)?;
        }
        self.changed(Change::Settings { workspace: None });
        self.app_settings(None)
    }

    /// A zip of the person's own data at `path` (623 "Export everything"): one JSON file per chat (`chats/<id>.json`:
    /// the thread and its messages as stored) and `settings.json`, `pilots.json`, `memory.json`, `tickets.json`,
    /// `docs.json` (artifacts), `canvas.json`, `notifications.json`. No key or token is in the store; connectors, which
    /// may name one, are left out.
    pub fn export_all(&self, path: &Path) -> Result<Exported, ApiError> {
        if path.extension().and_then(|e| e.to_str()) != Some("zip")
            || !path
                .parent()
                .is_some_and(|d| d.as_os_str().is_empty() || d.is_dir())
        {
            return Err(ApiError::invalid(
                "Export to a .zip file in a folder that exists.",
            ));
        }
        let fail =
            |e: std::io::Error| ApiError::invalid(format!("Could not write the export: {e}"));
        let tmp = path.with_extension("zip.part");
        let mut zip = Zip::new(std::fs::File::create(&tmp).map_err(fail)?);
        let table = |sql: &str| -> Result<Vec<u8>, ApiError> {
            Ok(crate::json_to_vec_pretty(&self.json_rows(sql, [])?).unwrap_or_default())
        };
        let mut settings = Map::new();
        for (k, v) in self.rows_kv()? {
            settings.insert(k, crate::json_from_str(&v).unwrap_or(Value::String(v)));
        }
        zip.add(
            "settings.json",
            &crate::json_to_vec_pretty(&settings).unwrap_or_default(),
        )
        .map_err(fail)?;
        for (name, sql) in [
            (
                "pilots.json",
                "SELECT id, profile, created_at, updated_at FROM teammates ORDER BY id",
            ),
            ("memory.json", "SELECT * FROM memory ORDER BY id"),
            ("tickets.json", "SELECT * FROM tickets ORDER BY id"),
            ("docs.json", "SELECT * FROM artifacts ORDER BY id"),
            ("canvas.json", "SELECT * FROM canvas_items ORDER BY id"),
            (
                "notifications.json",
                "SELECT * FROM notifications ORDER BY id",
            ),
        ] {
            zip.add(name, &table(sql)?).map_err(fail)?;
        }
        let ids: Vec<i64> = self
            .conn
            .prepare("SELECT id FROM threads ORDER BY id")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in ids {
            let chat = json!({
                "thread": self.json_rows("SELECT * FROM threads WHERE id=?1", [id])?.pop(),
                "messages": self.json_rows("SELECT id, role, kind, author, body, created_at FROM messages WHERE thread_id=?1 ORDER BY id", [id])?,
            });
            zip.add(
                &format!("chats/{id}.json"),
                &crate::json_to_vec_pretty(&chat).unwrap_or_default(),
            )
            .map_err(fail)?;
        }
        let (bytes, files) = zip.finish().map_err(fail)?;
        std::fs::rename(&tmp, path).map_err(fail)?;
        Ok(Exported {
            path: path.to_string_lossy().into_owned(),
            bytes,
            files,
        })
    }

    fn rows_kv(&self) -> rusqlite::Result<Vec<(String, String)>> {
        self.conn
            .prepare("SELECT key, value FROM app_kv WHERE key LIKE 'settings.%' OR key IN ('pilots.defaults','captains.defaults') ORDER BY key")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect()
    }

    /// Every row of a query as a JSON object of its columns.
    fn json_rows(&self, sql: &str, p: impl rusqlite::Params) -> rusqlite::Result<Vec<Value>> {
        let mut st = self.conn.prepare(sql)?;
        let names: Vec<String> = st.column_names().map(|c| c.to_string()).collect();
        let rows = st
            .query_map(p, |r| {
                let mut o = Map::new();
                for (i, n) in names.iter().enumerate() {
                    let v = match r.get_ref(i)? {
                        ValueRef::Null => Value::Null,
                        ValueRef::Integer(n) => json!(n),
                        ValueRef::Real(f) => json!(f),
                        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
                        ValueRef::Blob(b) => Value::String(format!("{} bytes", b.len())),
                    };
                    o.insert(n.clone(), v);
                }
                Ok(Value::Object(o))
            })?
            .collect();
        rows
    }
}

/// A plain zip: every entry stored (no compression), names in UTF-8. Fails rather than write past what the format holds
/// without zip64 (4 GiB, 65,535 entries).
struct Zip<W: Write> {
    out: std::io::BufWriter<W>,
    at: u64,
    central: Vec<u8>,
    files: usize,
}

fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *e = c;
        }
        t
    });
    !data.iter().fold(!0u32, |c, b| {
        t[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8)
    })
}

impl<W: Write> Zip<W> {
    fn new(w: W) -> Self {
        Self {
            out: std::io::BufWriter::new(w),
            at: 0,
            central: vec![],
            files: 0,
        }
    }

    fn add(&mut self, name: &str, data: &[u8]) -> std::io::Result<()> {
        let too_big = || std::io::Error::other("the export is over 4 GiB or 65,535 files");
        let offset = u32::try_from(self.at).map_err(|_| too_big())?;
        let size = u32::try_from(data.len()).map_err(|_| too_big())?;
        if self.files >= 65_535 {
            return Err(too_big());
        }
        let (crc, n) = (crc32(data), name.len() as u16);
        // Version 2.0, UTF-8 names, stored, 1980-01-01 00:00.
        let common = [
            &20u16.to_le_bytes()[..],
            &0x0800u16.to_le_bytes(),
            &0u16.to_le_bytes(),
            &0u16.to_le_bytes(),
            &0x21u16.to_le_bytes(),
            &crc.to_le_bytes(),
            &size.to_le_bytes(),
            &size.to_le_bytes(),
            &n.to_le_bytes(),
            &0u16.to_le_bytes(),
        ]
        .concat();
        self.out.write_all(&0x0403_4b50u32.to_le_bytes())?;
        self.out.write_all(&common)?;
        self.out.write_all(name.as_bytes())?;
        self.out.write_all(data)?;
        self.central.extend(0x0201_4b50u32.to_le_bytes());
        self.central.extend(20u16.to_le_bytes());
        self.central.extend(&common);
        self.central.extend([0u8; 10]); // comment length, disk, internal and external attributes
        self.central.extend(offset.to_le_bytes());
        self.central.extend(name.as_bytes());
        self.at += 30 + name.len() as u64 + data.len() as u64;
        self.files += 1;
        Ok(())
    }

    /// Write the central directory; returns the zip's size and its file count.
    fn finish(mut self) -> std::io::Result<(u64, usize)> {
        let too_big = || std::io::Error::other("the export is over 4 GiB");
        let start = u32::try_from(self.at).map_err(|_| too_big())?;
        let len = u32::try_from(self.central.len()).map_err(|_| too_big())?;
        let n = self.files as u16;
        self.out.write_all(&self.central)?;
        self.out.write_all(&0x0605_4b50u32.to_le_bytes())?;
        for v in [0u16, 0, n, n] {
            self.out.write_all(&v.to_le_bytes())?;
        }
        self.out.write_all(&len.to_le_bytes())?;
        self.out.write_all(&start.to_le_bytes())?;
        self.out.write_all(&0u16.to_le_bytes())?;
        self.out.flush()?;
        Ok((self.at + len as u64 + 22, self.files))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settingsapi;

    #[test]
    fn privacy_starts_private_and_takes_a_checked_patch() {
        let s = Store::memory_db().unwrap();
        let p = s.privacy().unwrap();
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            json!({ "delete_after_days": null, "require_touch_id": true, "crash_reports": false, "usage_stats": false })
        );
        let p = s
            .privacy_set(&json!({ "crash_reports": true, "delete_after_days": 90 }))
            .unwrap();
        assert_eq!(
            (p.crash_reports, p.delete_after_days, p.require_touch_id),
            (true, Some(90), true)
        );
        assert_eq!(s.privacy().unwrap(), p);
        s.privacy_set(&json!({ "require_touch_id": false }))
            .unwrap();
        assert!(
            s.privacy_set(&json!({ "require_touch_id": null }))
                .unwrap()
                .require_touch_id,
            "null sets a key back"
        );
        assert_eq!(
            s.privacy_set(&json!({ "delete_after_days": null }))
                .unwrap()
                .delete_after_days,
            None
        );
        for bad in [
            json!({ "delete_after_days": 0 }),
            json!({ "delete_after_days": 4000 }),
            json!({ "crash_reports": "yes" }),
            json!({ "telemetry": true }),
            json!(true),
        ] {
            assert_eq!(s.privacy_set(&bad).unwrap_err().code, "invalid", "{bad}");
        }
        assert!(
            s.privacy().unwrap().crash_reports,
            "a refused patch writes nothing"
        );
    }

    /// 1107: a document an older build saved (with `provider_training` and `sync_chats`) still loads and keeps
    /// every real value; the two old keys are dropped.
    #[test]
    fn an_old_privacy_document_with_legacy_keys_still_loads() {
        let s = Store::memory_db().unwrap();
        s.set_kv(
            PRIVACY,
            r#"{"sync_chats":true,"provider_training":true,"delete_after_days":30,"require_touch_id":false,"crash_reports":true,"usage_stats":true}"#,
        )
        .unwrap();
        let p = s.privacy().unwrap();
        assert_eq!(
            (
                p.delete_after_days,
                p.require_touch_id,
                p.crash_reports,
                p.usage_stats
            ),
            (Some(30), false, true, true),
            "the real values are kept, not reset to the defaults"
        );
        let v = serde_json::to_value(&p).unwrap();
        assert!(
            v.get("provider_training").is_none() && v.get("sync_chats").is_none(),
            "{v}"
        );
        // An old client patching an old key is accepted; the key is dropped.
        let p = s
            .privacy_set(
                &json!({ "provider_training": true, "sync_chats": true, "usage_stats": false }),
            )
            .unwrap();
        assert!(!p.usage_stats && p.delete_after_days == Some(30));
    }

    #[test]
    fn a_saved_document_no_longer_writes_legacy_keys() {
        let s = Store::memory_db().unwrap();
        s.set_kv(
            PRIVACY,
            r#"{"sync_chats":true,"provider_training":true,"delete_after_days":30}"#,
        )
        .unwrap();
        s.privacy_set(&json!({ "crash_reports": true })).unwrap();
        let saved: Value = crate::json_from_str(&s.kv(PRIVACY).unwrap().unwrap()).unwrap();
        assert_eq!(
            saved,
            json!({ "delete_after_days": 30, "require_touch_id": true, "crash_reports": true, "usage_stats": false })
        );
    }

    #[test]
    fn an_unknown_key_is_still_rejected() {
        let s = Store::memory_db().unwrap();
        s.privacy_set(&json!({ "delete_after_days": 7 })).unwrap();
        assert_eq!(
            s.privacy_set(&json!({ "telemetry": true }))
                .unwrap_err()
                .code,
            "invalid"
        );
        assert_eq!(
            s.privacy().unwrap().delete_after_days,
            Some(7),
            "a refused patch writes nothing"
        );
    }

    /// 1121: a stored document that does not parse (a newer build's key) is never laid over the defaults and saved.
    #[test]
    fn a_document_with_an_unknown_key_is_not_overwritten_by_a_save() {
        let s = Store::memory_db().unwrap();
        let stored = r#"{"delete_after_days":30,"require_touch_id":false,"crash_reports":true,"usage_stats":true,"from_a_newer_build":1}"#;
        s.set_kv(PRIVACY, stored).unwrap();
        assert_eq!(
            s.privacy().unwrap(),
            Privacy::default(),
            "shown as the defaults"
        );
        let e = s.privacy_set(&json!({ "usage_stats": false })).unwrap_err();
        assert_eq!(e.code, "conflict");
        assert_eq!(
            s.kv(PRIVACY).unwrap().as_deref(),
            Some(stored),
            "the stored bytes are unchanged"
        );
        assert_eq!(
            settingsapi::call(&s, "privacy_set", &json!({ "crash_reports": false }))
                .unwrap_err()
                .code,
            "conflict",
            "the settings command passes the refusal through"
        );
        assert_eq!(s.kv(PRIVACY).unwrap().as_deref(), Some(stored));
    }

    #[test]
    fn a_missing_document_still_saves() {
        let s = Store::memory_db().unwrap();
        assert!(s.kv(PRIVACY).unwrap().is_none());
        assert!(
            s.privacy_set(&json!({ "usage_stats": true }))
                .unwrap()
                .usage_stats
        );
        let saved: Value = crate::json_from_str(&s.kv(PRIVACY).unwrap().unwrap()).unwrap();
        assert_eq!(saved["usage_stats"], json!(true));
    }

    #[test]
    fn a_valid_document_still_saves_its_patch() {
        let s = Store::memory_db().unwrap();
        s.set_kv(PRIVACY, r#"{"delete_after_days":30,"require_touch_id":false,"crash_reports":true,"usage_stats":true}"#)
            .unwrap();
        let p = s.privacy_set(&json!({ "usage_stats": false })).unwrap();
        assert_eq!(
            (
                p.delete_after_days,
                p.require_touch_id,
                p.crash_reports,
                p.usage_stats
            ),
            (Some(30), false, true, false)
        );
        assert_eq!(s.privacy().unwrap(), p);
    }

    /// 1137: the refusal names the way out, and the page can tell the person the values are stand-ins.
    #[test]
    fn a_refused_save_names_the_way_out_and_the_document_reads_as_unreadable() {
        let s = Store::memory_db().unwrap();
        assert!(
            !s.privacy_unreadable().unwrap(),
            "nothing stored is not unreadable"
        );
        s.set_kv(PRIVACY, r#"{"usage_stats":true}"#).unwrap();
        assert!(
            !s.privacy_unreadable().unwrap(),
            "a valid document is readable"
        );
        s.set_kv(PRIVACY, r#"{"usage_stats":true,"from_a_newer_build":1}"#)
            .unwrap();
        assert!(s.privacy_unreadable().unwrap());
        let e = s.privacy_set(&json!({ "usage_stats": false })).unwrap_err();
        assert!(
            e.message
                .ends_with("Update Sequence, or reset settings in Advanced."),
            "{}",
            e.message
        );
        s.settings_reset().unwrap();
        assert!(
            !s.privacy_unreadable().unwrap(),
            "the Advanced reset clears it"
        );
    }

    /// 1137: the log names the field (from_value has no position), once per store rather than once per process.
    #[test]
    fn the_unreadable_log_names_the_field_once_per_store() {
        let dir = tempfile::tempdir().unwrap();
        let open = |name: &str| {
            let s = Store::open(dir.path().join(name)).unwrap();
            s.set_kv(PRIVACY, r#"{"usage_stats":true,"from_a_newer_build":1}"#)
                .unwrap();
            s
        };
        let (a, b) = (open("a.db"), open("b.db"));
        let err = |s: &Store| match s.privacy_stored().unwrap() {
            Some(Err(e)) => e,
            other => panic!("unreadable: {other:?}"),
        };
        let line = a.unreadable_note(&err(&a)).expect("the first read says it");
        assert!(line.contains("field `from_a_newer_build`"), "{line}");
        assert!(!line.contains("line 0"), "{line}");
        assert_eq!(a.unreadable_note(&err(&a)), None, "once for this store");
        b.privacy().unwrap();
        assert_eq!(b.unreadable_note(&err(&b)), None, "privacy() said it for b");
        let broken = Store::open(dir.path().join("c.db")).unwrap();
        broken.set_kv(PRIVACY, r#"{"usage_st"#).unwrap();
        let line = broken.unreadable_note(&err(&broken)).unwrap();
        assert!(
            line.contains("Eof at line 1 column"),
            "broken JSON keeps its position: {line}"
        );
    }

    /// 1155: reviewer value canaries (rev1149, adopted unchanged) and no store path in the line.
    fn note_for(doc: &str, name: &str) -> String {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join(name)).unwrap();
        s.set_kv(PRIVACY, doc).unwrap();
        let e = match s.privacy_stored().unwrap() {
            Some(Err(e)) => e,
            other => panic!("{doc}: expected unreadable, got {other:?}"),
        };
        let line = s.unreadable_note(&e).expect("first time for this store");
        assert!(
            !line.contains(&dir.path().to_string_lossy().to_string()) && !line.contains(name),
            "the store path is logged: {line}"
        );
        line
    }

    /// Claim: "never a value". A number out of u32 range: serde says "invalid value: integer `N`".
    #[test]
    fn rev_a_number_value_is_never_logged() {
        let l = note_for(r#"{"delete_after_days":987654321987}"#, "n.db");
        assert!(
            !l.contains("987654321987"),
            "a VALUE is logged (as a field): {l}"
        );
    }

    /// Claim: "never a value". A string value with a backtick in it: serde prints the string, the split takes its middle.
    #[test]
    fn rev_a_string_value_is_never_logged() {
        let l = note_for(r#"{"usage_stats":"pre `VALCANARY` post"}"#, "s.db");
        assert!(!l.contains("VALCANARY"), "a string VALUE is logged: {l}");
    }

    /// 1155: only serde's unknown, missing and duplicate field messages yield a name; the path never appears.
    #[test]
    fn the_unreadable_log_names_real_fields_and_no_path() {
        let l = note_for(r#"{"usage_stats":true,"from_a_newer_build":1}"#, "k.db");
        assert!(l.contains("field `from_a_newer_build`"), "{l}");
        let l = note_for(r#"{"usage_stats":"PLAINCANARY"}"#, "p.db");
        assert!(!l.contains("PLAINCANARY") && !l.contains('`'), "{l}");
    }

    /// Review of 1164: a stored unknown key cannot forge a log line or an escape, and its name is capped.
    #[test]
    fn rev_unknown_key_cannot_inject_lines_or_escapes() {
        let l = note_for(r#"{"x\nprivacy: FORGED line\u001b[31m":1}"#, "inj.db");
        assert!(
            !l.chars().any(|c| c.is_control()),
            "raw control chars logged: {l:?}"
        );
        let long = format!(r#"{{"{}":1}}"#, "k".repeat(500));
        let l = note_for(&long, "long.db");
        assert!(l.contains(&format!("`{}`", "k".repeat(64))), "{l}");
        assert!(!l.contains(&"k".repeat(65)), "the name is cut to 64: {l}");
        let l = note_for(r#"{"\n\u001b":1}"#, "empty.db");
        assert!(l.contains("(Data)"), "nothing left logs just the kind: {l}");
    }

    /// Review of 1164: no stored value, of any shape, reaches the line.
    #[test]
    fn rev_no_value_canary_reaches_the_line() {
        let docs = [
            r#"{"usage_stats":"CANARY"}"#,
            r#"{"usage_stats":"pre `CANARY` post"}"#,
            r#"{"usage_stats":["CANARY"]}"#,
            r#"{"usage_stats":{"CANARY":1}}"#,
            r#"{"usage_stats":7777777}"#,
            r#"{"delete_after_days":"CANARY"}"#,
            r#"{"delete_after_days":7777777777777}"#,
            r#"{"delete_after_days":-7777777}"#,
            r#"{"delete_after_days":7777.5}"#,
            r#"{"delete_after_days":["`CANARY`"]}"#,
            r#""CANARY""#,
            r#"{"usage_stats":"CANARY"#,
            r#"{"usage_stats":CANARY}"#,
            r#"["CANARY"]"#,
        ];
        for (i, doc) in docs.iter().enumerate() {
            let l = note_for(doc, &format!("c{i}.db"));
            assert!(!l.contains("CANARY") && !l.contains("7777"), "{doc} => {l}");
        }
    }

    #[test]
    fn setup_walks_its_steps_one_current_at_a_time() {
        let s = Store::memory_db().unwrap();
        let fresh = s.setup_state().unwrap();
        assert_eq!(
            fresh
                .steps
                .iter()
                .map(|x| (x.id, x.state.as_str()))
                .collect::<Vec<_>>(),
            STEPS.iter().map(|id| (*id, "todo")).collect::<Vec<_>>()
        );
        assert_eq!(
            (fresh.pilot, fresh.thread_id, fresh.finished),
            (None, None, false)
        );
        let st = s
            .setup_state_set(
                &json!({ "steps": { "workspace": "done", "providers": "done", "tools": "current" },
                                       "pilot": "researcher", "thread_id": 12 }),
            )
            .unwrap();
        assert_eq!(st.steps[2].state, "current");
        assert_eq!(
            (st.pilot.as_deref(), st.thread_id),
            (Some("researcher"), Some(12))
        );
        let st = s
            .setup_state_set(&json!({ "steps": { "tools": "done", "pilots": "current" } }))
            .unwrap();
        assert_eq!(
            st.steps
                .iter()
                .map(|x| x.state.as_str())
                .collect::<Vec<_>>(),
            ["done", "done", "done", "current", "todo"]
        );
        assert_eq!(
            st.pilot.as_deref(),
            Some("researcher"),
            "a patch keeps what it does not name"
        );
        for bad in [
            json!({ "steps": { "voice": "current" } }),
            json!({ "steps": { "billing": "done" } }),
            json!({ "steps": { "voice": "skipped" } }),
            json!({ "steps": ["voice"] }),
            json!({ "finished": "yes" }),
            json!({ "language": "en" }),
        ] {
            assert_eq!(
                s.setup_state_set(&bad).unwrap_err().code,
                "invalid",
                "{bad}"
            );
        }
        assert!(
            s.setup_state_set(&json!({ "finished": true, "pilot": null }))
                .unwrap()
                .finished
        );
        assert_eq!(s.setup_state().unwrap().pilot, None);
    }

    #[test]
    fn reset_clears_every_settings_document_but_setup() {
        let s = Store::memory_db().unwrap();
        let w = s.create_workspace("Naid Labs", "me").unwrap().id;
        s.app_settings_set(None, &json!({ "theme": "dark" }))
            .unwrap();
        s.app_settings_set(Some(&w), &json!({ "sandbox": "mac-mini-2" }))
            .unwrap();
        s.notify_settings_set(&json!({ "quiet": { "on": true } }))
            .unwrap();
        s.privacy_set(&json!({ "usage_stats": true })).unwrap();
        s.set_pilot_defaults(&crate::pilots::PilotDefaults {
            sandbox: Some("This Mac".into()),
            ..Default::default()
        })
        .unwrap();
        s.setup_state_set(&json!({ "steps": { "workspace": "done" } }))
            .unwrap();
        let main = s.settings_reset().unwrap();
        assert_eq!(main.values["theme"], "system");
        assert_eq!(s.app_settings(Some(&w)).unwrap().source["sandbox"], "main");
        assert_eq!(s.notify_settings().unwrap(), Default::default());
        assert!(!s.privacy().unwrap().usage_stats);
        assert_eq!(s.pilot_defaults().unwrap(), Default::default());
        assert_eq!(
            s.setup_state().unwrap().steps[0].state,
            "done",
            "setup progress stays"
        );
    }

    /// The entries of a zip, each checked against its CRC (a reader written from the format, not from [`Zip`]).
    fn unzip(b: &[u8]) -> Vec<(String, Vec<u8>)> {
        let u16at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
        let u32at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let end = b.len() - 22;
        assert_eq!(u32at(end), 0x0605_4b50, "end of central directory");
        let mut at = u32at(end + 16) as usize;
        let mut out = vec![];
        for _ in 0..u16at(end + 10) {
            assert_eq!(u32at(at), 0x0201_4b50, "central entry");
            let (crc, size, n, off) = (
                u32at(at + 16),
                u32at(at + 24) as usize,
                u16at(at + 28),
                u32at(at + 42) as usize,
            );
            let name = String::from_utf8(b[at + 46..at + 46 + n].to_vec()).unwrap();
            assert_eq!(u32at(off), 0x0403_4b50, "local header of {name}");
            let start = off + 30 + u16at(off + 26) + u16at(off + 28);
            let data = b[start..start + size].to_vec();
            assert_eq!(crc32(&data), crc, "{name}");
            out.push((name, data));
            at += 46 + n + u16at(at + 30) + u16at(at + 32);
        }
        out
    }

    #[test]
    fn crc32_is_the_zip_one() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn export_all_zips_the_persons_data_and_leaves_connectors_out() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        s.add_message(t, "user", "text", "Draft the tiers").unwrap();
        s.remember("global", "tiers", "Keep a free tier", "claude")
            .unwrap();
        s.app_settings_set(None, &json!({ "theme": "dark" }))
            .unwrap();
        s.conn
            .execute(
                "INSERT INTO connectors(id, profile, created_at, updated_at) VALUES('gh', ?1, 0, 0)",
                [r#"{"env":{"GITHUB_TOKEN":"ghp-not-in-the-export"}}"#],
            )
            .unwrap();
        let dir = std::env::temp_dir().join(format!("seq-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("export.zip");
        let e = s.export_all(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!((e.bytes, e.files), (bytes.len() as u64, 8));
        assert!(!dir.join("export.zip.part").exists());
        let files = unzip(&bytes);
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "settings.json",
                "pilots.json",
                "memory.json",
                "tickets.json",
                "docs.json",
                "canvas.json",
                "notifications.json",
                &format!("chats/{t}.json")
            ]
        );
        let json_of = |name: &str| -> Value {
            crate::json_from_slice(&files.iter().find(|(n, _)| n == name).unwrap().1).unwrap()
        };
        assert_eq!(json_of("settings.json")["settings.main"]["theme"], "dark");
        assert_eq!(json_of("memory.json")[0]["body"], "Keep a free tier");
        let chat = json_of(&format!("chats/{t}.json"));
        assert_eq!(
            (
                chat["thread"]["title"].as_str(),
                chat["messages"][0]["body"].as_str()
            ),
            (Some("nova-pricing"), Some("Draft the tiers"))
        );
        let all = String::from_utf8_lossy(&bytes);
        assert!(
            !all.contains("ghp-not-in-the-export"),
            "connectors stay out"
        );
        assert_eq!(
            s.export_all(&dir.join("export.txt")).unwrap_err().code,
            "invalid"
        );
        assert_eq!(
            s.export_all(&dir.join("missing").join("x.zip"))
                .unwrap_err()
                .code,
            "invalid"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
