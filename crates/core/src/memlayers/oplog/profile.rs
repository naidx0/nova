//! Only the portable fields of the desktop profile have a preference uid. The local document never does.
use super::{pref_logged, uid_known, uid_of, Store};
use rusqlite::{Connection, OptionalExtension, Result, TransactionBehavior};
use serde::{de::IgnoredAny, Deserialize};
use serde_json::{Map, Value};

const LEGACY_NAME: &str = "desktop.legacy_peer_digest";
const CHECKED: &str = "checked";
const UNVERIFIED: &str = "unverified";
const LOCAL: &str = "desktop.preferences";
pub(super) const KEY: &str = "desktop.profile";
const FIELDS: [&str; 3] = ["name", "portrait", "art"];

fn eligible(field: &str, value: &Value) -> bool {
    match (field, value.as_str()) {
        ("portrait" | "art", Some(s)) => Store::valid_desktop_portrait(field, s),
        ("name", Some(name)) => {
            Store::valid_desktop_name(name)
                && !name.contains(['/', '\\'])
                && !name.to_ascii_lowercase().starts_with("data:")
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
    #[serde(rename = "art")]
    _art: Option<IgnoredAny>,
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
        super::PROJECT_STYLES if !super::valid_styles(&doc.patch) => None,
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

fn private_name(profile: &Value) -> Option<&str> {
    let name = &profile["name"];
    name.as_str().filter(|_| !eligible("name", name))
}

fn malformed_identity(doc: &Value) -> bool {
    doc.get("profile").is_some_and(|p| {
        !p.is_object()
            || p.get("name")
                .is_some_and(|name| !name.as_str().is_some_and(Store::valid_desktop_name))
    })
}

impl Store {
    /// Settings and linked computers accept the same portrait choices.
    pub fn valid_desktop_portrait(field: &str, value: &str) -> bool {
        matches!(
            (field, value),
            (
                "portrait",
                "purple" | "black" | "azure" | "mint" | "amber" | "coral" | "rose" | "silver"
            ) | (
                "art",
                "planet"
                    | "triple"
                    | "galaxy"
                    | "ringed"
                    | "crescent"
                    | "comet"
                    | "eclipse"
                    | "nebula"
                    | "initial"
            )
        )
    }

    /// Settings and migration must agree on what counts as a known local name.
    pub fn valid_desktop_name(name: &str) -> bool {
        !name.is_empty()
            && name.trim() == name
            && name.chars().count() <= 64
            && !name.chars().any(|c| c.is_control() || matches!(c,
                '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'))
    }

    /// Return the portable name and whether an older desktop copied a private name into this peer.
    pub fn desktop_peer_name(&self, peer: &str) -> Result<(Option<String>, bool)> {
        let Some(doc) = read(&self.conn)?.filter(|doc| !malformed_identity(doc)) else {
            // A repair can happen outside Settings. Recheck the peer before publishing anything.
            self.set_kv(LEGACY_NAME, UNVERIFIED)?;
            return Err(rusqlite::Error::InvalidQuery);
        };
        let profile = &doc["profile"];
        let private = private_name(profile);
        let legacy = self.kv(LEGACY_NAME)?;
        // Older versions left the peer name in place on clear. Without a name to compare,
        // don't publish a path-like alias or capture it as the fallback on the first rename.
        let copied = !eligible("name", &Value::from(peer))
            && match legacy.as_deref() {
                Some(CHECKED) => false,
                Some(UNVERIFIED) => true,
                Some(old) => old == crate::proof::sha256_hex(peer.as_bytes()),
                None => match profile["name"].as_str() {
                    Some(original) => original == peer,
                    None => profile.is_object(),
                },
            };
        let shared = profile["name"].as_str().filter(|_| private.is_none());
        Ok((shared.map(str::to_owned), copied))
    }

    /// Only mark the upgrade complete after the peer store has committed its new name.
    pub fn finish_desktop_name_upgrade(&self) -> Result<()> {
        if self.kv(LEGACY_NAME)?.as_deref() != Some(CHECKED) {
            self.set_kv(LEGACY_NAME, CHECKED)?;
        }
        Ok(())
    }

    /// Commit the local settings and just the profile fields changed here together.
    pub fn save_desktop_preferences(&self, prefs: &Value) -> Result<()> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let old = read(&tx)?.ok_or(rusqlite::Error::InvalidQuery)?;
        // Peers may start long after the first edit. Keep only a local comparison for the old peer record.
        if malformed_identity(&old) {
            // Settings can repair the document before peers start. There is no old name to compare.
            self.set_kv(LEGACY_NAME, UNVERIFIED)?;
        } else if old["profile"].is_object() && old["profile"]["name"] != prefs["profile"]["name"] {
            // A new private name cannot vouch for an alias left behind by an earlier clear.
            let original = old["profile"]["name"]
                .as_str()
                .map(|name| crate::proof::sha256_hex(name.as_bytes()));
            tx.execute(
                "INSERT OR IGNORE INTO app_kv(key,value) VALUES(?1,?2)",
                (LEGACY_NAME, original.as_deref().unwrap_or(UNVERIFIED)),
            )?;
        }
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
    if malformed_identity(&doc) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    if doc["profile"].is_null() {
        doc["profile"] = Value::Object(Map::new());
    }
    let keep_name = private_name(&doc["profile"]).is_some();
    let profile = doc["profile"]
        .as_object_mut()
        .ok_or(rusqlite::Error::InvalidQuery)?;
    for (key, value) in patch.as_object().unwrap() {
        // The log has no operation for a private name. Only an explicit local edit releases it.
        if key == "name" && keep_name {
            continue;
        }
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
