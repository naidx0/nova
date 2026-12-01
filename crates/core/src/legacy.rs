//! Names from before the Captain -> Pilot rename (Nov 16 2026), accepted for one release so nothing a person or a script
//! already has breaks: old command names, old JSON keys in arguments and in stored rows, old scope prefixes.
//! Accept-only: the new names are the only ones listed, written and documented. Remove this module and its callers when
//! the grace release ends (the `legacy_names` tests name every case it covers).

use serde_json::Value;
use std::borrow::Cow;

/// `captain_set` -> `pilot_set`, `captains_status` -> `pilots_status`; any other name comes back unchanged.
pub fn cmd(name: &str) -> Cow<'_, str> {
    if let Some(rest) = name.strip_prefix("captains_") {
        Cow::Owned(format!("pilots_{rest}"))
    } else if let Some(rest) = name.strip_prefix("captain_") {
        Cow::Owned(format!("pilot_{rest}"))
    } else {
        Cow::Borrowed(name)
    }
}

/// The value with every `captain`/`captains` object key renamed to `pilot`/`pilots` (at any depth), unless the new key
/// is already there. Borrowed when nothing needed renaming.
pub fn args(v: &Value) -> Cow<'_, Value> {
    if !has_old_key(v) {
        return Cow::Borrowed(v);
    }
    let mut c = v.clone();
    rename_keys(&mut c);
    Cow::Owned(c)
}

fn has_old_key(v: &Value) -> bool {
    match v {
        Value::Object(m) => {
            m.contains_key("captain") || m.contains_key("captains") || m.values().any(has_old_key)
        }
        Value::Array(a) => a.iter().any(has_old_key),
        _ => false,
    }
}

fn rename_keys(v: &mut Value) {
    match v {
        Value::Object(m) => {
            for (old, new) in [("captain", "pilot"), ("captains", "pilots")] {
                if let Some(x) = m.remove(old) {
                    m.entry(new).or_insert(x);
                }
            }
            m.values_mut().for_each(rename_keys);
        }
        Value::Array(a) => a.iter_mut().for_each(rename_keys),
        _ => {}
    }
}

/// `v["pilot"]`, else the pre-rename `v["captain"]` (a stored row or an old peer wrote it).
pub fn pilot_key(v: &Value) -> &Value {
    match v.get("pilot") {
        Some(x) if !x.is_null() => x,
        _ => v.get("captain").unwrap_or(&Value::Null),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_names_commands_map_to_the_new_ones() {
        assert_eq!(cmd("captain_set"), "pilot_set");
        assert_eq!(cmd("captains_status"), "pilots_status");
        assert_eq!(cmd("captains_pause_all"), "pilots_pause_all");
        assert_eq!(cmd("captain_defaults_get"), "pilot_defaults_get");
        assert_eq!(cmd("pilot_set"), "pilot_set", "new names pass through");
        assert_eq!(cmd("goal_get"), "goal_get");
    }

    #[test]
    fn legacy_names_keys_are_renamed_at_any_depth_and_the_new_key_wins() {
        let old = json!({"id":"a","captain":{"skills":["x"]},"list":[{"captain":"b"}]});
        let new = args(&old);
        assert_eq!(new["pilot"]["skills"][0], "x");
        assert_eq!(new["list"][0]["pilot"], "b");
        assert!(new.get("captain").is_none());
        let both = json!({"captain":"old","pilot":"new"});
        assert_eq!(args(&both)["pilot"], "new");
        let none = json!({"id":"a"});
        assert!(
            matches!(args(&none), Cow::Borrowed(_)),
            "nothing to rename: no copy"
        );
    }

    #[test]
    fn legacy_names_pilot_key_reads_the_new_then_the_old() {
        assert_eq!(pilot_key(&json!({"pilot":"a"})), "a");
        assert_eq!(pilot_key(&json!({"captain":"b"})), "b");
        assert_eq!(pilot_key(&json!({"pilot":null,"captain":"b"})), "b");
        assert!(pilot_key(&json!({})).is_null());
    }
}
