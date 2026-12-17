//! In-app addresses a generated card may point at (docs/genui-plan.md, slices 1 and 7b): `sequence://settings/<page>`,
//! `sequence://setting/<key>` and `sequence://thread/<id>`; a card shown in a chat (slice 7c) may also name
//! `sequence://ticket/<id>`, `sequence://page/<key>` and `sequence://file/<path>`, which open beside that chat's thread.
//! An address only names a place; the app opens it when the person presses it.

use crate::artifacts::SETTING_CARD_KEYS;

pub const SCHEME: &str = "sequence://";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppLink {
    /// A Settings page by its slug ("appearance", "agents/models").
    SettingsPage(String),
    /// One setting by its key ("theme", "tool.browser"); the app opens the page that holds it.
    Setting(String),
    /// A stored thread by its id.
    Thread(i64),
    /// A ticket by its id, beside the card's thread.
    Ticket(i64),
    /// A Page by its key, beside the card's thread.
    Page(String),
    /// A file by its path inside the card's thread's project.
    File(String),
}

/// A path inside a project: relative, forward slashes, no `..`, `.` or empty part, no drive or scheme.
pub(crate) fn rel_path(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 512
        && !s.contains(['\\', ':', '\0'])
        && s.split('/')
            .all(|p| !p.is_empty() && p != "." && p != ".." && !p.chars().any(char::is_control))
}

/// A store id: digits only, no leading zero, positive.
fn id(s: &str) -> Option<i64> {
    (!s.is_empty() && s.len() <= 18 && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

fn slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.starts_with('/')
        && !s.ends_with('/')
        && !s.contains("//")
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '/'))
}

/// The place `href` names, or `None` for anything that is not exactly one known address.
pub fn parse(href: &str) -> Option<AppLink> {
    parse_in(href, None)
}

/// [`parse`] for a card shown in `thread`: a ticket, a Page or a file is a place only there.
pub fn parse_in(href: &str, thread: Option<i64>) -> Option<AppLink> {
    let (kind, rest) = href.strip_prefix(SCHEME)?.split_once('/')?;
    let beside = thread.is_some();
    match kind {
        "settings" if slug(rest) => Some(AppLink::SettingsPage(rest.into())),
        "setting" => {
            let tool = rest
                .strip_prefix("tool.")
                .is_some_and(|t| slug(t) && !t.contains('/'));
            (tool || SETTING_CARD_KEYS.contains(&rest)).then(|| AppLink::Setting(rest.into()))
        }
        "thread" => id(rest).map(AppLink::Thread),
        "ticket" if beside => id(rest).map(AppLink::Ticket),
        "page" if beside && slug(rest) && !rest.contains('/') => Some(AppLink::Page(rest.into())),
        "file" if beside && rel_path(rest) => Some(AppLink::File(rest.into())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settings_page_and_a_setting_key_parse() {
        assert_eq!(
            parse("sequence://settings/appearance"),
            Some(AppLink::SettingsPage("appearance".into()))
        );
        assert_eq!(
            parse("sequence://settings/agents/models"),
            Some(AppLink::SettingsPage("agents/models".into()))
        );
        assert_eq!(
            parse("sequence://setting/theme"),
            Some(AppLink::Setting("theme".into()))
        );
        assert_eq!(
            parse("sequence://setting/tool.browser"),
            Some(AppLink::Setting("tool.browser".into()))
        );
    }

    #[test]
    fn a_thread_parses() {
        assert_eq!(parse("sequence://thread/42"), Some(AppLink::Thread(42)));
    }

    /// Slice 7c: a ticket, a Page and a file open beside the card's thread, so they are places only for a card shown in
    /// one; the same address with no thread is no place.
    #[test]
    fn a_ticket_a_page_and_a_file_are_places_only_beside_a_thread() {
        let ok = [
            ("sequence://ticket/7", AppLink::Ticket(7)),
            (
                "sequence://page/weekly-report",
                AppLink::Page("weekly-report".into()),
            ),
            (
                "sequence://file/src/main.rs",
                AppLink::File("src/main.rs".into()),
            ),
        ];
        for (href, place) in ok {
            assert_eq!(parse_in(href, Some(3)), Some(place), "{href}");
            assert_eq!(parse(href), None, "{href} with no thread");
        }
        for bad in [
            "sequence://ticket/0",
            "sequence://page/Weekly",
            "sequence://page/a/b",
            "sequence://file/",
            "sequence://file//etc/passwd",
            "sequence://file/../secret",
            "sequence://file/src/../../x",
            "sequence://file/./a",
            "sequence://file/C:/x",
            "sequence://file/a\\b",
            "sequence://file/a//b",
        ] {
            assert_eq!(parse_in(bad, Some(3)), None, "{bad}");
        }
    }

    #[test]
    fn every_setting_card_key_has_an_address() {
        for key in SETTING_CARD_KEYS {
            assert_eq!(
                parse(&format!("{SCHEME}setting/{key}")),
                Some(AppLink::Setting(key.into())),
                "{key}"
            );
        }
    }

    #[test]
    fn anything_else_is_no_place() {
        for bad in [
            "https://example.com",
            "sequence://",
            "sequence://settings/",
            "sequence://settings/../etc",
            "sequence://settings/Appearance",
            "sequence://settings//x",
            "sequence://settings/x/",
            "sequence://setting/not_a_key",
            "sequence://setting/tool.",
            "sequence://setting/tool.a/b",
            "sequence://join/abc",
            "sequence://thread/",
            "sequence://thread/0",
            "sequence://thread/012",
            "sequence://thread/-3",
            "sequence://thread/3a",
            "sequence://thread/99999999999999999999",
            "sequence://page/weekly",
            "sequence://ticket/4",
            "sequence://file/src/main.rs",
            "sequence://run/rm",
            " sequence://settings/appearance",
            "javascript:alert(1)",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
