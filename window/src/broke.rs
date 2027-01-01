//! "Tell us what broke": a new issue where Nova is made, in Nova's own browser. The person reads and sends it themselves.

use nova_model::{Kind, Profile};

use crate::nova::Nova;

const NEW: &str = "https://github.com/naidx0/nova/issues/new";

pub fn tell(nova: &mut Nova) {
    opens(nova, address(env!("CARGO_PKG_VERSION"), &nova_setup::runs_on()), "Tell us what broke");
}

/// A page where Nova is made, in a tab of its own.
pub fn opens(nova: &mut Nova, url: String, name: &str) {
    nova.shut();
    nova.act(|d| {
        let new = d.new_tab(nova_desk::Strip::Browser);
        d.start(new, Kind::Page { url, profile: Profile::Mine }, name);
    });
}

/// These two are all that it takes, so nothing of a person's work can come into the address.
fn address(version: &str, system: &str) -> String {
    let mut to = format!("{NEW}?body=");
    for byte in format!("\n\n\nNova {version}, {system}").bytes() {
        if byte.is_ascii_alphanumeric() || b".-_".contains(&byte) {
            to.push(byte.into());
        } else {
            to += &format!("%{byte:02X}");
        }
    }
    to
}

#[cfg(test)]
mod tests {
    use nova_desk::View;
    use stencil_ui::{Key, Modifiers};

    use super::*;
    use crate::tests::Screen;

    #[test]
    fn what_broke_is_told_with_the_version_and_the_system_and_nothing_else() {
        assert_eq!(
            address("0.0.1", "macOS 26.6"),
            "https://github.com/naidx0/nova/issues/new?body=%0A%0A%0ANova%200.0.1%2C%20macOS%2026.6"
        );
        let system = nova_setup::runs_on();
        let (name, version) = system.split_once(' ').unwrap_or((&system, ""));
        assert!(["macOS", "Windows", "Linux"].contains(&name), "{system}");
        assert!(version.chars().all(|it| it.is_ascii_digit() || it == '.'), "{system}");
        assert_eq!(version.is_empty(), name == "Linux", "{system}");

        let mut s = Screen::new();
        s.say("called The secret payments\nsay The till is broken.");
        s.until("an answer", |s| s.says(".answer").contains("till") && s.window.nova.desk.running().is_empty());
        let whole = address(env!("CARGO_PKG_VERSION"), &system);
        let opened = |s: &Screen| {
            let View::Thing(id) = s.window.nova.desk.front() else { return String::new() };
            match s.window.nova.desk.thing(id).map(|it| &it.kind) {
                Some(Kind::Page { url, .. }) => url.clone(),
                _ => String::new(),
            }
        };
        // At the foot of the settings.
        s.sheet("computers");
        s.until("the settings", |s| !s.all("#tell-broke").is_empty());
        let row = s.one("#tell-broke");
        s.window.ui.scroll_into_view(row, stencil_ui::ScrollBlock::Center);
        s.run(200.0);
        s.shots("broke-settings", &[(1440.0, 900.0), (480.0, 800.0)], 300.0);
        let row = s.one("#tell-broke");
        s.window.ui.scroll_into_view(row, stencil_ui::ScrollBlock::Center);
        s.run(200.0);
        s.press("#tell-broke");
        s.until("its page", |s| opened(s) == whole);
        // And in the search.
        s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
        s.types("bug");
        s.until("it is found", |s| s.says(".hit.on .name") == nova_desk::BROKE);
        s.shots("broke-find", &[(1440.0, 900.0), (480.0, 800.0)], 300.0);
        let pages = s.window.nova.desk.open_pages().count();
        s.key(Key::Enter, Modifiers::default());
        s.until("a second page", |s| s.window.nova.desk.open_pages().count() == pages + 1 && opened(s) == whole);
    }
}
