//! Only the portable fields of the desktop profile have a preference uid. The local document never does.
use super::{pref_logged, uid_known, uid_of, Store};
use rusqlite::{Connection, OptionalExtension, Result, TransactionBehavior};
use serde::{de::IgnoredAny, Deserialize};
use serde_json::{Map, Value};

const LOCAL: &str = "desktop.preferences";
pub(super) const KEY: &str = "desktop.profile";
const FIELDS: [&str; 2] = ["name", "portrait"];

fn eligible(field: &str, value: &Value) -> bool {
    match (field, value.as_str()) {
        ("portrait", Some("purple" | "black")) => true,
        ("name", Some(name)) => {
            !name.is_empty()
                && name.trim() == name
                && name.chars().count() <= 64
                && !name.contains(['/', '\\'])
                && !name.to_ascii_lowercase().starts_with("data:")
                && !name.chars().any(|c| c.is_control() || matches!(c,
                    '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'))
        }
        _ => false,
    }
}

pub(super) fn valid(patch: &Value) -> bool {
    patch.as_object().is_some_and(|p| {
        !p.is_empty()
            && p.iter()
                .all(|(k, v)| FIELDS.contains(&k.as_str()) && (v.is_null() || eligible(k, v)))
    })
}

// Decode directly from the wire. A Value would discard duplicate keys before we could reject them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DesktopOp {
    #[serde(rename = "key")]
    _key: String,
    #[serde(rename = "patch")]
    _patch: Fields,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    #[serde(rename = "name")]
    _name: Option<IgnoredAny>,
    #[serde(rename = "portrait")]
    _portrait: Option<IgnoredAny>,
}

pub(super) fn decode(body: &str) -> Option<super::PrefBody> {
    // Struct deserializers also accept positional arrays. Only objects are preference operations.
    if !body.trim_start().starts_with('{') {
        return None;
    }
    let doc: super::PrefBody = serde_json::from_str(body).ok()?;
    match doc.key.as_str() {
        KEY if valid(&doc.patch) && serde_json::from_str::<DesktopOp>(body).is_ok() => Some(doc),
        key if !key.is_empty() && !key.starts_with("desktop.") => Some(doc),
        _ => None,
    }
}

fn read(c: &Connection) -> Result<Option<Value>> {
    let raw: Option<String> = c
        .prepare_cached("SELECT value FROM app_kv WHERE key=?1")?
        .query_row([LOCAL], |r| r.get(0))
        .optional()?;
    // A malformed document must never be replaced by an empty one during replay.
    Ok(match raw {
        None => Some(Value::Object(Map::new())),
        Some(s) => crate::json_from_str::<Value>(&s)
            .ok()
            .filter(Value::is_object),
    })
}

// A first offer can precede any Settings write on an already linked computer.
pub(super) fn pending(c: &Connection) -> Result<()> {
    if uid_known(c, "pref", KEY)?.is_some() {
        return Ok(());
    }
    if !c
        .prepare_cached("SELECT 1 FROM app_kv WHERE key=?1")?
        .exists([LOCAL])?
    {
        return Ok(());
    }
    let tx = c
        .is_autocommit()
        .then(|| rusqlite::Transaction::new_unchecked(c, TransactionBehavior::Immediate))
        .transpose()?;
    if uid_known(c, "pref", KEY)?.is_none() {
        if let Some(doc) = read(c)? {
            log(c, &Value::Null, &doc["profile"])?;
        }
    }
    tx.map_or(Ok(()), |t| t.commit())
}

fn log(c: &Connection, old: &Value, new: &Value) -> Result<()> {
    // A save before the first offer includes unchanged choices, without sending a superseded name.
    let first = uid_known(c, "pref", KEY)?.is_none();
    let mut patch = Map::new();
    for field in FIELDS {
        if first || old[field] != new[field] {
            if eligible(field, &new[field]) {
                patch.insert(field.into(), new[field].clone());
            } else if new.get(field).is_none() && old.get(field).is_some() {
                patch.insert(field.into(), Value::Null);
            }
        }
    }
    // Even a photo-only profile needs just one backfill pass.
    if patch.is_empty() {
        uid_of(c, "pref", KEY)?;
        return Ok(());
    }
    pref_logged(c, KEY, &Value::Object(patch))
}

impl Store {
    /// Only a name eligible to travel between computers may appear on a peer card.
    pub fn desktop_peer_name(&self) -> Result<Option<String>> {
        let doc = read(&self.conn)?.ok_or(rusqlite::Error::InvalidQuery)?;
        let name = &doc["profile"]["name"];
        Ok(name
            .as_str()
            .filter(|_| eligible("name", name))
            .map(str::to_owned))
    }

    /// Commit the local settings and just the profile fields changed here together.
    pub fn save_desktop_preferences(&self, prefs: &Value) -> Result<()> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let old = read(&tx)?.ok_or(rusqlite::Error::InvalidQuery)?;
        log(&tx, &old["profile"], &prefs["profile"])?;
        self.set_kv(LOCAL, &prefs.to_string())?;
        tx.commit()
    }
}

pub(super) fn fold(c: &Connection, patch: &Value) -> Result<()> {
    if !valid(patch) {
        return Ok(());
    }
    uid_of(c, "pref", KEY)?;
    let mut doc = read(c)?.ok_or(rusqlite::Error::InvalidQuery)?;
    if doc["profile"].is_null() {
        doc["profile"] = Value::Object(Map::new());
    }
    let profile = doc["profile"]
        .as_object_mut()
        .ok_or(rusqlite::Error::InvalidQuery)?;
    for (key, value) in patch.as_object().unwrap() {
        if value.is_null() {
            profile.remove(key);
        } else {
            profile.insert(key.clone(), value.clone());
        }
    }
    c.execute("INSERT INTO app_kv(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        (LOCAL, doc.to_string()))?;
    Ok(())
}
