//! "Needs you" wears a clean exclamation, not the hand (walk r6, Nov 30 11:03, on the Sub-threads rows: "this hand I
//! circled is just kind of broken ... maybe like um a shield an exclamation mark i don't know something nice and
//! clean"). Every session state's glyph and ink; the Sub-threads row draws it; no hand means needs you in a native crate.
#![cfg(test)]
use std::path::Path;

use gpui::{px, size, TestAppContext, VisualTestContext};
use nova_kit::Theme;
use nova_shell::{Chrome, SessionStatus as S};

use super::details::{last_run, state_glyph};

/// Each state's glyph and ink in the Details pane and the Sub-threads pane: Needs you is the exclamation in a circle in
/// its words' ink (second text, as the "Needs you" under the title), Failed the circle with an x so the two never read
/// alike, the rest as they were, in third text. A failed routine run is Failed's glyph too: the same pane lists both.
#[test]
fn every_session_state_wears_its_glyph_and_ink() {
    for t in [Theme::light(), Theme::dark()] {
        let want = [
            (Some(S::Working), "spinner", t.text3),
            (Some(S::NeedsYou), "alert-circle", t.text2),
            (Some(S::PrReady), "git-pull-request", t.text3),
            (Some(S::Merged), "check", t.text3),
            (Some(S::Failed), "x-circle", t.text3),
            (Some(S::Stopped), "pause", t.text3),
            (None, "check", t.text3),
        ];
        assert!(S::ALL.iter().all(|s| want.iter().any(|w| w.0 == Some(*s))), "every state is listed");
        for (st, glyph, ink) in want {
            assert_eq!(state_glyph(st, &t), (glyph, ink), "{st:?}");
            assert!(nova_kit::icons::path(glyph).is_some(), "{glyph} is drawn");
        }
        let needs = state_glyph(Some(S::NeedsYou), &t).0;
        assert!(S::ALL.iter().filter(|s| **s != S::NeedsYou).all(|s| state_glyph(Some(*s), &t).0 != needs), "one glyph, one meaning");
    }
    assert_eq!(last_run("Failed 5m ago").0, "x-circle", "a failed run is not Needs you's glyph");
}

fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
}

/// The row Max circled (107d, the Pilot's Details with three sub-threads): the one that needs you draws the
/// exclamation, never the hand.
#[gpui::test]
fn the_sub_thread_that_needs_you_draws_the_exclamation(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let s = crate::registry::find("107d").expect("the scene is registered");
    let route = (s.route)();
    let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route.clone(), Chrome::Mac));
    vcx.simulate_resize(size(px(s.width), px(s.height)));
    settle(vcx);
    let rows = super::sessions::rows(&super::data::items_sessions(3));
    let needs = rows.iter().find(|r| r.status == Some(S::NeedsYou)).expect("control: the sample has a sub-thread that needs you");
    let at = |vcx: &mut VisualTestContext, glyph: &str| vcx.debug_bounds(format!("details-session-state-{}-{glyph}", needs.ix).leak()).is_some();
    assert!(at(vcx, "alert-circle"), "the exclamation on {:?}", needs.title);
    assert!(!at(vcx, "hand"), "no hand on {:?}", needs.title);
}

/// The kinds of hand that stay a hand: Take over and Hand back, and a browser's scroll.
const HAND_MEANS: [&str; 2] = ["\"Take over\"", "(\"Scrolled\""];

/// `src` up to its first test module: a `#[cfg(test)]` on any other item (a thread local, a helper) cuts nothing.
fn drawn(src: &str) -> &str {
    let mut at = 0;
    while let Some(i) = src[at..].find("#[cfg(test)]") {
        let cut = at + i;
        let next = src[cut + "#[cfg(test)]".len()..].trim_start();
        if ["mod ", "pub mod ", "pub(crate) mod "].iter().any(|m| next.starts_with(m)) {
            return &src[..cut];
        }
        at = cut + 1;
    }
    src
}

/// The lines of `src`'s drawn code (before its tests) that name the `hand` glyph for anything but a hand. The 001
/// catalogue lists every glyph by name and means none.
fn hands(src: &str) -> Vec<String> {
    let drawn = drawn(src);
    let drawn = match drawn.split_once("pub const CATALOGUE") {
        Some((head, rest)) => format!("{head}{}", rest.split_once("];").map_or("", |r| r.1)),
        None => drawn.to_string(),
    };
    drawn.lines().filter(|l| l.contains("\"hand\"") && !HAND_MEANS.iter().any(|m| l.contains(m))).map(|l| l.trim().to_string()).collect()
}

fn sources(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).expect("readable").flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            sources(&p, out);
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

/// Ask first is the shield, one icon for one idea: Ask, Auto and Full access read shield, shield-check and zap in the
/// composer's access menu and the share menu (both `access_icon`), and the peer chat's mode mark says the same.
#[test]
fn ask_first_is_the_shield_everywhere() {
    use nova_data::sequence_core::approval::Mode;
    let access = crate::pages::foundations::composer::access_icon;
    assert_eq!([Mode::Ask, Mode::Auto, Mode::Skip].map(access), ["shield", "shield-check", "zap"]);
    assert_eq!(["ask", "auto", "skip", ""].map(super::peer::mode_icon), ["shield", "shield-check", "zap", "shield"], "the peer chat's mark");
    assert!(nova_kit::icons::path("shield").is_some(), "shield is drawn");
}

/// One meaning, one glyph: no drawn code in a native crate wears the hand for needs you or an approval that waits on the
/// person. The files are every crate's src, never listed here; a planted needs-you hand is caught, a planted Take over is
/// not, and the scan finds the hands that stay.
#[test]
fn no_hand_means_needs_you_anywhere_in_native() {
    assert_eq!(
        hands("fn mark() { d.child(icon(\"hand\", 16., t.text1)) }\n#[cfg(test)]\nmod tests { const X: &str = \"hand\"; }"),
        ["fn mark() { d.child(icon(\"hand\", 16., t.text1)) }"],
        "control: a planted needs-you hand is caught, a test's is not read"
    );
    assert_eq!(
        hands("#[cfg(test)]\nthread_local! { static N: u8 = 0; }\npub const GLYPH: &str = \"hand\";"),
        ["pub const GLYPH: &str = \"hand\";"],
        "control: a test-only item before drawn code hides nothing"
    );
    assert!(hands("Button::secondary(id, if taken { \"Hand back\" } else { \"Take over\" }).icon(\"hand\")").is_empty(), "control: Take over keeps its hand");
    assert!(hands("pub const CATALOGUE: [&str; 2] = [\n    \"hand\", \"home\",\n];").is_empty(), "control: the catalogue names it");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let native = root.join("native");
    let mut files = Vec::new();
    for krate in std::fs::read_dir(&native).expect("the native crates").flatten() {
        if krate.path().join("src").is_dir() {
            sources(&krate.path().join("src"), &mut files);
        }
    }
    let (mut found, mut kept) = (Vec::new(), 0);
    for f in &files {
        let src = std::fs::read_to_string(f).expect("utf-8");
        if src.lines().any(|l| l.trim() == "#![cfg(test)]") {
            continue;
        }
        kept += drawn(&src).lines().filter(|l| l.contains("\"hand\"") && HAND_MEANS.iter().any(|m| l.contains(m))).count();
        let rel = f.strip_prefix(&native).unwrap_or(f).display().to_string();
        found.extend(hands(&src).into_iter().map(|l| format!("{rel}: {l}")));
    }
    assert!(files.len() > 200 && kept >= 3, "the scan reads every crate's src and finds the hands that stay: {} files, {kept} kept", files.len());
    assert!(found.is_empty(), "a hand that means needs you: {found:#?}");
}
