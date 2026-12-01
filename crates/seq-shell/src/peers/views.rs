//! The JSON the UI reads (docs/CORE-API.md, "Peer chats (v-next)" and "Friends, codes, invitations and profiles").
//! Everything a peer sent is checked before it is shown: names and titles are one plain line of bounded length, ids
//! are the protocol's id alphabet, keys are keys. What does not check out is refused, never shown half.
use icu_properties::props::{BidiClass, DefaultIgnorableCodePoint, GeneralCategory};
use icu_properties::{CodePointMapData, CodePointSetData};
use seq_peer::codes::{CodeState, OpenCode, Slot, Target};
use seq_peer::id::KeyId;
use serde_json::{json, Value};
use unicode_segmentation::UnicodeSegmentation;

/// A member or chat id as the protocol spells them.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '@'))
}

/// A control, bidirectional or zero-width character: it hides or reorders text from the reader.
pub fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// A name another machine sent, as it is stored and shown (838): control, bidirectional, default-ignorable (zero
/// width, tags, variation selectors, U+3164 and the like) and line or paragraph separator characters removed, at most
/// `max` graphemes then an ellipsis (a name already cut that way stays as it is), `fallback` (the short key) when
/// nothing is left.
pub fn clean_name(raw: &str, fallback: &str, max: usize) -> String {
    let ignorable = CodePointSetData::new::<DefaultIgnorableCodePoint>();
    let gc = CodePointMapData::<GeneralCategory>::new();
    let kept: String = raw
        .chars()
        .filter(|&c| {
            let cat = gc.get(c);
            !(hidden(c)
                || ignorable.contains(c)
                || cat == GeneralCategory::LineSeparator
                || cat == GeneralCategory::ParagraphSeparator)
        })
        .collect();
    let t = kept.trim();
    if t.is_empty() {
        return fallback.to_string();
    }
    let g: Vec<&str> = t.graphemes(true).collect();
    if g.len() <= max || (g.len() == max + 1 && g[max] == "\u{2026}") {
        return t.to_string();
    }
    g[..max].concat() + "\u{2026}"
}

/// A name placed in a sentence: a right-to-left name sits in an FSI/PDI isolate, so it cannot reorder the words
/// around it.
pub fn isolate(name: &str) -> String {
    let bidi = CodePointMapData::<BidiClass>::new();
    let rtl = |c| {
        matches!(
            bidi.get(c),
            BidiClass::RightToLeft | BidiClass::ArabicLetter
        )
    };
    if name.chars().any(rtl) {
        format!("\u{2068}{name}\u{2069}")
    } else {
        name.to_string()
    }
}

/// One plain line: not empty, at most `max` characters, no control, bidirectional or zero-width characters.
pub fn plain_line(s: &str, max: usize) -> bool {
    let t = s.trim();
    !t.is_empty() && t.chars().count() <= max && !t.chars().any(hidden)
}

/// A target from another machine (a code's offer), checked: a chat id, a title of one line, a team id and name.
pub fn target_ok(t: &Target) -> bool {
    match t {
        Target::Chat {
            chat_id,
            title,
            host_addr,
            ..
        } => {
            valid_id(chat_id)
                && plain_line(title, 200)
                && host_addr.as_ref().is_none_or(|a| a.valid())
        }
        Target::Team { team_id, name, .. } => valid_id(team_id) && plain_line(name, 80),
        Target::Device { name, .. } => plain_line(name, 80),
    }
}

/// A target as the UI names it: `{ into: "chat", chat_id, title }` or `{ into: "team", team_id, name, role }`. The
/// host's key and address stay out of the UI.
pub fn target(t: &Option<Target>) -> Value {
    match t {
        Some(Target::Chat { chat_id, title, .. }) => {
            json!({ "into": "chat", "chat_id": chat_id, "title": title })
        }
        Some(Target::Team {
            team_id,
            name,
            role,
        }) => json!({ "into": "team", "team_id": team_id, "name": name, "role": role }),
        Some(Target::Device { name, kind }) => {
            let mut t = json!({ "into": "device", "name": name });
            if *kind == seq_peer::social::DeviceKind::Remote {
                t["kind"] = json!("remote");
            }
            t
        }
        None => Value::Null,
    }
}

/// A code in the maker's list, with the name of whoever redeemed it (never the code or its token).
pub fn open_code(c: &OpenCode, name_of: impl Fn(&KeyId) -> String) -> Value {
    let state = match &c.state {
        CodeState::Open => json!({ "state": "open" }),
        CodeState::Pending { request, by } => {
            json!({ "state": "pending", "request": request, "by": name_of(by) })
        }
        CodeState::Used { by } => json!({ "state": "used", "by": name_of(by) }),
        CodeState::Declined { by } => json!({ "state": "declined", "by": name_of(by) }),
        CodeState::Locked => json!({ "state": "locked" }),
        CodeState::Expired => json!({ "state": "expired" }),
        CodeState::Revoked => json!({ "state": "revoked" }),
    };
    json!({
        "id": c.id, "kind": c.kind, "target": target(&c.target), "auto_accept": c.auto_accept,
        "created_at": c.created_at, "expires_at": c.expires_at, "state": state, "failures": c.failures,
        "uses": c.uses, "joined": c.taken.iter().filter(|t| t.slot == Slot::In).count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_another_machine_sends_is_one_bounded_plain_line_or_refused() {
        assert!(plain_line("Design review", 200));
        for bad in ["", "   ", "a\nb", "x\u{202e}gpj.exe", "zero\u{200b}width"] {
            assert!(!plain_line(bad, 200), "{bad:?}");
        }
        assert!(!plain_line(&"a".repeat(201), 200));
        assert!(valid_id("c1") && valid_id("alex@acme"));
        assert!(!valid_id("../etc") && !valid_id(&"a".repeat(65)) && !valid_id(""));
        let k = seq_peer::id::Identity::from_seed(&[1; 32]).key();
        let ok = Target::Chat {
            chat_id: "c1".into(),
            title: "Editor".into(),
            host: k,
            host_addr: None,
        };
        assert!(target_ok(&ok));
        let long = Target::Chat {
            chat_id: "c1".into(),
            title: "x".repeat(10_000),
            host: k,
            host_addr: None,
        };
        assert!(!target_ok(&long));
        // The UI never gets the host's key or address from a target.
        let v = target(&Some(ok));
        assert_eq!(
            v,
            json!({ "into": "chat", "chat_id": "c1", "title": "Editor" })
        );
    }

    #[test]
    fn a_name_loses_every_invisible_and_bidi_character() {
        let bad = [
            '\u{061c}',
            '\u{2060}',
            '\u{2061}',
            '\u{2062}',
            '\u{2063}',
            '\u{2064}',
            '\u{180e}',
            '\u{00ad}',
            '\u{2028}',
            '\u{2029}',
            '\u{e0041}',
            '\u{e007f}',
            '\u{fe0f}',
            '\u{e0100}',
            '\u{3164}',
            '\u{202e}',
            '\u{2066}',
            '\u{200b}',
        ];
        for c in bad {
            assert_eq!(
                clean_name(&format!("Al{c}ex"), "ab12cd34", 32),
                "Alex",
                "{c:?}"
            );
        }
    }

    #[test]
    fn an_empty_name_falls_back_to_the_short_key() {
        for raw in ["", "  ", "\u{200b}", "\u{3164}\u{2028}\u{e0041}"] {
            assert_eq!(clean_name(raw, "ab12cd34", 32), "ab12cd34", "{raw:?}");
        }
    }

    #[test]
    fn a_long_name_is_cut_by_grapheme_and_a_cut_name_stays_put() {
        let stack = "e\u{301}\u{302}\u{303}";
        let flag = "\u{1f1fa}\u{1f1e6}";
        let out = clean_name(&format!("{}{flag}", stack.repeat(31)), "k", 32);
        assert_eq!(out, format!("{}{flag}", stack.repeat(31)));
        let out = clean_name(&format!("{}{flag}x", stack.repeat(31)), "k", 32);
        assert_eq!(out, format!("{}{flag}\u{2026}", stack.repeat(31)));
        assert_eq!(clean_name(&out, "k", 32), out);
    }

    #[test]
    fn an_rtl_name_is_isolated_in_a_sentence() {
        assert_eq!(isolate("Alex"), "Alex");
        assert_eq!(isolate("\u{5d0}\u{5d1}"), "\u{2068}\u{5d0}\u{5d1}\u{2069}");
        assert_eq!(
            isolate("\u{639}\u{644}\u{64a}"),
            "\u{2068}\u{639}\u{644}\u{64a}\u{2069}"
        );
    }
}
