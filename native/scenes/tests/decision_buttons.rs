//! #889 guard: an approval, question or permission card builds its actions with `Button::decision` (the pill), never a
//! square or another kind. The subject set is derived: every scenes source line that builds a button labelled with a
//! decision word, plus every button in the chat question card and the peer approval and held-run rows.
//! A call is read whole, however many lines it spans (#890).
//!
//! Sizes by place, Good Company (BRAND.md section 8, adopted Nov 19 2026; contract change from the 28/32 squares): every
//! button is a full pill; a decision in a list row and an action in a settings row are the small 32 pill; a card, page
//! or dialog footer's action is 40 (main at least 120 wide); the area's one primary is the 40 ink pill; an icon button
//! is 28 round.

use std::path::Path;

use gpui::{div, px, size, Bounds, Context, IntoElement, InteractiveElement, ParentElement, Pixels, Render, Styled, TestAppContext, Window};
use nova_kit::controls::{card as kcard, Button, ButtonKind, PillSize};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

const WORDS: [&str; 8] = ["\"Approve\"", "\"Decline\"", "\"Allow\"", "\"Deny\"", "\"Accept\"", "\"Always allow\"", "\"Link\"", "\"Review\""];
/// Buttons that carry a decision word but only open something (no answer is given): the Factory's 36 px "needs you"
/// strip's Review opens the ticket, and a 36 px pill cannot sit in that strip (#890).
const OPENS: [&str; 3] = ["\"factory-waiting-open\"", "activity-review-", "ticket-review-"];
const BUILDS: [&str; 3] = ["Button::", "kcard::primary(", "kcard::quiet("];

/// The offending lines of one file: a decision line or a card-scope line that builds a non-Decision button.
fn offenders(name: &str, src: &str) -> Vec<String> {
    let mut in_card = false;
    let mut out = Vec::new();
    let lines: Vec<&str> = src.lines().collect();
    for (n, line) in lines.iter().enumerate() {
        if line.starts_with("fn ") || line.starts_with("pub fn ") {
            in_card = line.contains("fn question_card(");
        }
        let builds = BUILDS.iter().any(|b| line.contains(b)) && !line.contains("Button::decision(");
        let at = BUILDS.iter().filter_map(|b| line.find(b)).min().unwrap_or(0);
        let call = if builds { whole_call(&line[at..], &lines[n + 1..]) } else { String::new() };
        let decides = WORDS.iter().any(|w| call.contains(w)) || call.contains("peer-approval-yes") || call.contains("peer-held-");
        if builds && (in_card || decides) && !OPENS.iter().any(|o| call.contains(o)) {
            out.push(format!("{name}:{}: {}", n + 1, line.trim()));
        }
    }
    out
}

/// The call that starts at `first` (the build's own text), to the parenthesis that closes it, across `rest` as needed.
fn whole_call(first: &str, rest: &[&str]) -> String {
    let (mut out, mut depth, mut open) = (String::new(), 0i32, false);
    for line in std::iter::once(&first).chain(rest) {
        for ch in line.chars() {
            out.push(ch);
            depth += match ch {
                '(' => 1,
                ')' => -1,
                _ => 0,
            };
            open |= ch == '(';
            if open && depth <= 0 {
                return out;
            }
        }
        out.push('\n');
    }
    out
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<String>, seen: &mut usize) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            walk(&p, root, out, seen);
        } else if p.extension().is_some_and(|x| x == "rs") {
            let name = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if name.ends_with("_tests.rs") || name.starts_with("pages/home/tests") {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            *seen += src.matches("Button::decision(").count();
            out.extend(offenders(&name, &src));
        }
    }
}

#[test]
fn approval_and_question_cards_build_only_decision_buttons() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut bad, mut seen) = (Vec::new(), 0);
    walk(&root, &root, &mut bad, &mut seen);
    assert!(seen >= 10, "the scan reaches the decision cards (found {seen} Button::decision calls)");
    assert!(bad.is_empty(), "approval and question cards must use Button::decision:\n{}", bad.join("\n"));
}

#[test]
fn the_scan_catches_a_planted_square() {
    let planted = "fn question_card(q: &Q) {\n    let go = Button::primary(\"q-send\", \"Send\").large();\n}\nfn other() {\n    let b = Button::secondary(\"x\", \"Deny\");\n    let ok = Button::decision(\"y\", \"Allow\", true);\n    let fine = Button::secondary(\"z\", \"Save\");\n}\n";
    let got = offenders("planted.rs", planted);
    assert_eq!(got.len(), 2, "the square Send in the card and the secondary Deny: {got:?}");
}

/// #890: a call spread over lines is still read whole, and Link and Review are decision words.
#[test]
fn the_scan_reads_a_call_across_lines() {
    let planted = "fn row() {\n    let b = Button::primary(\n        \"y\",\n        \"Link\",\n    );\n    let r = Button::secondary(\"r\", \"Review\");\n    let ok = Button::secondary(\"z\", \"Save\");\n}\n";
    let got = offenders("planted.rs", planted);
    assert_eq!(got.len(), 2, "the split Link and the secondary Review: {got:?}");
}

/// A list row's decisions as People, Devices and Home build them, a card footer's, a settings row's action and the
/// page's big action, side by side.
struct Places;

impl Render for Places {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let at = |sel: &'static str, b: Button| div().debug_selector(move || sel.into()).child(b.on_click(|_, _, _| {}));
        div()
            .p(px(20.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(12.))
            .child(div().flex().items_start().gap(px(8.)).child(at("row-no", Button::decision("row-no", "Decline", false).in_list())).child(at("row-yes", Button::decision("row-yes", "Accept", true).in_list())))
            .child(div().flex().items_start().gap(px(8.)).child(at("foot-go", kcard::primary("foot-go", "OK"))).child(at("foot-skip", kcard::quiet("foot-skip", "Deny"))))
            .child(at("setting", Button::setting("setting", "Create a code", ButtonKind::Secondary)))
            .child(at("big", Button::primary_large("big", "Start")))
    }
}

fn places(cx: &mut TestAppContext) -> impl Fn(&str) -> Bounds<Pixels> {
    cx.update(nova_kit::theme::init);
    let (_v, vcx) = cx.add_window_view(|_, _| Places);
    vcx.run_until_parked();
    let got: Vec<(&str, Bounds<Pixels>)> = ["row-yes", "row-no", "foot-go", "foot-skip", "setting", "big"].into_iter().map(|s| (s, vcx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn")))).collect();
    move |sel: &str| got.iter().find(|(s, _)| *s == sel).unwrap().1
}

#[gpui::test]
fn a_list_row_decision_is_the_28_outline(cx: &mut TestAppContext) {
    let b = places(cx);
    for sel in ["row-yes", "row-no"] {
        assert_eq!(b(sel).size.height, px(nova_kit::controls::PillSize::Small.height()), "{sel}: a decision in a list row is the small pill");
    }
    assert!(b("row-yes").size.width < px(96.), "the row's yes hugs its label: {:?}", b("row-yes").size);
    // A row's decision is the `.in_list()` one: a bare `decision(main)` is a card's affirmative, which takes the blue.
    for d in [Button::decision("d", "Decline", false), Button::decision("d", "Decline", false).in_list(), Button::decision("d", "Accept", true).in_list()] {
        assert_eq!(d.corner_radius(), d.height() / 2.0, "a row decision is a full pill");
    }
    assert!(!Button::decision("d", "Decline", false).in_list().is_filled(), "a row's no is the grey pill, never the ink fill");
}

/// A thread approval card's decisions are 28 (UI-RULES section 3: both actions in a thread approval row): the real
/// question card's footer, Send and the row it sits in, are 28 tall. Contract change (Max, Nov 26 2026): a Pilot chat
/// docks its question in the Ask tray, which has no footer, so the card measured is a channel's; Reply in thread is on
/// no card.
#[gpui::test]
fn a_thread_approval_decision_is_28(cx: &mut TestAppContext) {
    use nova_scenes::chat::data::{self, ChatSource};
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, vcx) = cx.add_window_view(|_, cx| nova_scenes::chat::ThreadView::new(data::Fixtures.thread("site-launch"), cx));
    view.update(vcx, |v, cx| {
        v.set_items(data::items_question_channel());
        cx.notify();
    });
    vcx.run_until_parked();
    let small = px(PillSize::Medium.height());
    let (go, foot) = (vcx.debug_bounds("q-go-3").expect("Send"), vcx.debug_bounds("q-foot-3").expect("footer"));
    assert_eq!(go.size.height, small, "a thread approval card's Send is the card pill");
    assert_eq!(foot.size.height, small, "the footer row is the pill's height: {:?}", foot.size);
}

/// The kit card footers (`kcard::primary` / `kcard::quiet`, the dialog and sheet footers) are 32 tall (UI-RULES section
/// 4), the main one 96 wide and the area's one ink fill, the quiet one an outline; both at the 10 px corner.
#[gpui::test]
fn a_card_footer_action_is_32(cx: &mut TestAppContext) {
    let b = places(cx);
    for sel in ["foot-go", "foot-skip"] {
        assert_eq!(b(sel).size.height, px(nova_kit::controls::card::PILL_H), "{sel}: a kit card footer's button is the card pill");
    }
    assert_eq!(b("foot-go").size.width, px(nova_kit::controls::LONG_MIN), "a footer's main is at least LONG_MIN wide");
    let (go, skip) = (kcard::primary("g", "OK"), kcard::quiet("s", "Deny"));
    assert_eq!((go.corner_radius(), skip.corner_radius()), (nova_kit::controls::card::PILL_H / 2., nova_kit::controls::card::PILL_H / 2.), "full pills");
    assert!(go.is_filled() && !skip.is_filled(), "one ink primary in the footer, the other the grey pill");
}

/// The peer cards' decisions (Run on my plan / Not now, Allow / Always allow / Deny) are the 28 button too, so both
/// card families match (#1079). Read from source: these cards draw only from a live peer store.
#[test]
fn peer_card_decisions_are_the_28_button() {
    let src = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/chat/peer.rs")).unwrap();
    let lines: Vec<&str> = src.lines().collect();
    let calls: Vec<String> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains("Button::decision(") && ["peer-held-run-", "peer-held-no-", "peer-approval-yes-"].iter().any(|id| l.contains(id)))
        .map(|(n, l)| {
            // A `let b = Button::decision(..);` is followed by the line that finishes the button (`b.on_click(..)`).
            let call = whole_call(&l[l.find("Button::decision(").unwrap()..], &lines[n + 1..]);
            if l.trim_start().starts_with("let ") { format!("{call}\n{}", lines[n + 1]) } else { call }
        })
        .collect();
    assert_eq!(calls.len(), 3, "the scan reaches the three peer decision calls");
    let big: Vec<&str> = calls.iter().map(|c| c.as_str()).filter(|c| c.contains("PillSize::Medium") || c.contains("PillSize::Large") || c.contains(".large()")).collect();
    assert!(big.is_empty(), "peer card decisions are the 28 button:\n{}", big.join("\n"));
}

#[gpui::test]
fn a_settings_row_action_is_28_and_the_area_primary_32_ink(cx: &mut TestAppContext) {
    let b = places(cx);
    assert_eq!(b("setting").size.height, px(nova_kit::controls::PillSize::Small.height()));
    assert_eq!(Button::setting("s", "Copy", ButtonKind::Secondary).corner_radius(), nova_kit::controls::PillSize::Small.height() / 2., "a settings action is a full pill");
    assert!(!Button::setting("s", "Copy", ButtonKind::Secondary).is_filled(), "a secondary settings action is an outline");
    assert_eq!(b("big").size.height, px(nova_kit::controls::card::PILL_H), "the area's one primary is the card pill");
    let big = Button::primary_large("p", "Start");
    assert_eq!(big.corner_radius(), nova_kit::controls::card::PILL_H / 2.);
    let t = nova_kit::theme::Theme::light();
    assert!(big.is_filled() && big.chrome(&t, 0.0).0 == t.text1 && big.ink(&t) == t.bg, "the area primary is ink: a text1 fill, a bg label");
    assert_eq!(Button::icon_only("i", "x").corner_radius(), 14.0, "an icon button is 28 round");
}

/// The actions a settings row carries (grok-ref.md section 4). Each one is the 28 button, through `Button::setting`.
const ROW_WORDS: [&str; 8] = ["\"Create a code\"", "\"Join\"", "\"Copy\"", "\"Remove\"", "\"Connect\"", "\"Choose\"", "\"Open\"", "\"Start\""];

fn row_offenders(name: &str, src: &str) -> Vec<String> {
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let Some(at) = ["Button::secondary(", "Button::primary(", "Button::new("].iter().filter_map(|b| line.find(b)).min() else { continue };
        let call = whole_call(&line[at..], &lines[n + 1..]);
        if ROW_WORDS.iter().any(|w| call.contains(w)) {
            out.push(format!("{name}:{}: {}", n + 1, line.trim()));
        }
    }
    out
}

#[test]
fn settings_row_actions_are_the_28_button() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/pages/settings");
    let (mut bad, mut files) = (Vec::new(), 0);
    for e in std::fs::read_dir(&root).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if p.extension().is_some_and(|x| x == "rs") && !name.ends_with("_tests.rs") {
            files += 1;
            bad.extend(row_offenders(&name, &std::fs::read_to_string(&p).unwrap()));
        }
    }
    assert!(files >= 10, "the scan reaches the settings pages ({files})");
    assert!(bad.is_empty(), "settings-row actions must use Button::setting:\n{}", bad.join("\n"));
}

#[test]
fn the_row_scan_catches_a_planted_square() {
    let planted = "fn row() {\n    let c = Button::secondary(\n        \"c\",\n        \"Copy\",\n    );\n    let ok = Button::setting(\"j\", \"Join\", ButtonKind::Primary);\n    let other = Button::secondary(\"x\", \"Save\");\n}\n";
    assert_eq!(row_offenders("planted.rs", planted).len(), 1, "the split secondary Copy only");
}

/// Opens `route` at a desktop window and lets every motion finish on a virtual clock.
fn page(cx: &mut TestAppContext, route: Route, then: impl FnOnce(&mut Window, &mut gpui::App)) -> &mut gpui::VisualTestContext {
    cx.update(nova_kit::theme::init);
    let mut t = std::time::Instant::now();
    nova_kit::motion::set_virtual_now(Some(t));
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(size(px(1440.), px(1200.)));
    vcx.update(|w, cx| then(w, cx));
    for _ in 0..40 {
        t += std::time::Duration::from_millis(50);
        nova_kit::motion::set_virtual_now(Some(t));
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
    }
    vcx
}

/// A held computer's row on Devices: Decline, then the main Link at the row's right edge.
#[gpui::test]
fn a_held_rows_main_decision_is_the_rightmost(cx: &mut TestAppContext) {
    let vcx = page(cx, Route::SettingsPage("devices/confirm".into()), |_, _| {});
    let (link, no) = (vcx.debug_bounds("device-link-0").expect("the held row's Link"), vcx.debug_bounds("device-no-0").expect("its Decline"));
    assert_eq!((link.size.height, no.size.height), (px(nova_kit::controls::PillSize::Small.height()), px(nova_kit::controls::PillSize::Small.height())), "row buttons");
    assert!(link.left() > no.right(), "the main Link sits right of Decline: link {link:?}, decline {no:?}");
}

/// 939: Devices' ask rows keep People's rhythm: 56 tall, Decline then the filled Link or Allow as 28 px pills at the
/// right edge, and the waiting computer's age on the detail line before them. Each page draws in an app of its own: a
/// second window in one test app shares the first one's Settings overlay, and with the sheet sized to its window (88%)
/// two window sizes redraw each other without end. The app itself opens one window.
#[gpui::test]
fn devices_ask_rows_are_56_tall_with_the_filled_decision_rightmost(cx: &mut TestAppContext) {
    ask_rows(cx, ("devices/confirm", "device-held-0", "device-link-0", "device-no-0"));
}

/// 939, the waiting computer's rows, as above.
#[gpui::test]
fn devices_wait_rows_are_56_tall_with_the_filled_decision_rightmost(cx: &mut TestAppContext) {
    ask_rows(cx, ("devices/wait", "device-wait-0", "device-allow-0", "device-decline-0"));
}

fn ask_rows(cx: &mut TestAppContext, (slug, row, yes, no): (&str, &'static str, &'static str, &'static str)) {
    let vcx = page(cx, Route::SettingsPage(slug.into()), |_, _| {});
    let r = vcx.debug_bounds(row).unwrap_or_else(|| panic!("{row} drawn"));
    assert!((f32::from(r.size.height) - 56.).abs() <= 1., "{row} is {:?} tall", r.size.height);
    let (y, n) = (vcx.debug_bounds(yes).unwrap_or_else(|| panic!("{yes}")), vcx.debug_bounds(no).unwrap_or_else(|| panic!("{no}")));
    assert_eq!((y.size.height, n.size.height), (px(nova_kit::controls::PillSize::Small.height()), px(nova_kit::controls::PillSize::Small.height())), "{row}: row buttons");
    assert!(n.right() <= y.left(), "{row}: Decline before the filled answer");
    let edge = f32::from(r.right() - y.right());
    assert!((0. ..=16.).contains(&edge), "{row}: the filled answer is {edge} px from the right edge");
    // Contract change (walk Dec 1, d/prompt.md: "the time ... it's just not aligned with the accept or decline"): an
    // ask's age sits on its buttons' centre line, before them, here as on People.
    if slug == "devices/wait" {
        let age = vcx.debug_bounds("device-wait-0-age:2m").expect("the waiting computer's age");
        assert!(f32::from(age.center().y - n.center().y).abs() <= 1. && age.right() <= n.left(), "the age sits on the buttons' centre line before them");
    } else {
        // 964: the held yes says its age the same way.
        let age = vcx.debug_bounds("device-held-0-age:2m").expect("the held yes's age");
        assert!(f32::from(age.center().y - n.center().y).abs() <= 1. && age.right() <= n.left(), "the held age sits on the buttons' centre line before them");
    }
}

/// 617: a held read's row keeps the ask rows' rhythm — 56 tall, Never then Once and Always as 28 pills at the
/// right edge.
#[gpui::test]
fn the_held_read_row_keeps_the_ask_rows_rhythm(cx: &mut TestAppContext) {
    let vcx = page(cx, Route::SettingsPage("devices/read_held".into()), |_, _| {});
    let r = vcx.debug_bounds("read-held-0").expect("the held read row");
    assert!((f32::from(r.size.height) - 56.).abs() <= 1., "read-held-0 is {:?} tall", r.size.height);
    let (never, once, always) = (
        vcx.debug_bounds("read-never-0").expect("Never"),
        vcx.debug_bounds("read-once-0").expect("Once"),
        vcx.debug_bounds("read-always-0").expect("Always"),
    );
    for b in [never, once, always] {
        assert_eq!(b.size.height, px(nova_kit::controls::PillSize::Small.height()), "the row's buttons are small pills: {b:?}");
    }
    assert!(never.right() <= once.left() && once.right() <= always.left(), "Never, Once, Always read left to right");
    let edge = f32::from(r.right() - always.right());
    assert!((0. ..=16.).contains(&edge), "Always is {edge} px from the right edge");
}

/// The confirm sheet (People's and Devices' code preview): its footer is 32, the primary first (contract change,
/// Max, Dec 1 night: "The pop-ups are consistent. They follow our kind of protocols": every pop-up's foot is the one primary first, then the quiet actions).
#[gpui::test]
fn the_confirm_sheets_footer_is_32(cx: &mut TestAppContext) {
    let vcx = page(cx, Route::SettingsPage("people".into()), |w, cx| nova_scenes::pages::settings::sample_preview(false, w, cx));
    let (ok, cancel) = (vcx.debug_bounds("people-preview-ok").expect("Join"), vcx.debug_bounds("people-preview-cancel").expect("Cancel"));
    assert_eq!((ok.size.height, cancel.size.height), (px(nova_kit::controls::card::PILL_H), px(nova_kit::controls::card::PILL_H)), "a sheet footer is the card pill");
    assert!(ok.size.width >= px(96.), "its main is at least 96 wide: {ok:?}");
    assert!(ok.right() <= cancel.left(), "the primary first, Cancel after it");
}

/// The functions of one file that draw a decision's buttons side by side without the shared row. A function that
/// builds a card's primary beside a quiet pill, or two `Button::decision`s that are not a list row's, must lay them out
/// through `decision_row`, `decision_footer` or a dialog foot (`foot_primary`, the kit shell's `dialog::foot`), which
/// stretch them 60:40.
fn loose_rows(name: &str, src: &str) -> Vec<String> {
    let src = src.split("#[cfg(test)]").next().unwrap_or(src);
    let mut out = Vec::new();
    let mut body = String::new();
    let mut head = String::new();
    let mut flush = |head: &str, body: &str, out: &mut Vec<String>| {
        let count = |needle: &str| body.matches(needle).count();
        let primaries = count("card::primary(");
        let quiets = count("card::quiet(");
        let decisions = count("Button::decision(").saturating_sub(count(".in_list()"));
        let rowed = ["decision_row", "decision_footer", "foot_primary(", "dialog::foot("].iter().any(|r| body.contains(r));
        if !head.is_empty() && ((primaries >= 1 && quiets >= 1) || decisions >= 2) && !rowed {
            out.push(format!("{name}: {}", head.trim()));
        }
    };
    for line in src.lines() {
        let t = line.trim_start();
        let starts = (line.len() - t.len() <= 4) && (t.starts_with("fn ") || t.starts_with("pub fn ") || t.starts_with("pub(crate) fn ") || t.starts_with("pub(super) fn "));
        if starts {
            flush(&head, &body, &mut out);
            head = line.to_string();
            body.clear();
        }
        body.push_str(line);
        body.push('\n');
    }
    flush(&head, &body, &mut out);
    out
}

fn walk_rows(dir: &Path, root: &Path, out: &mut Vec<String>, seen: &mut usize) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            walk_rows(&p, root, out, seen);
        } else if p.extension().is_some_and(|x| x == "rs") {
            let name = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if name.ends_with("_tests.rs") || name.starts_with("pages/home/tests") {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            *seen += src.matches("decision_row").count() + src.matches("decision_footer").count();
            out.extend(loose_rows(&name, &src));
        }
    }
}

/// Max, Nov 26 ("let's go to our 60:40 flow again"): every row of decision buttons in the scenes (approval and ask
/// cards, the channel's model card, sheet feet, dialog feet, Home's deck and detail) goes through the kit's one
/// stretched 60:40 row. The subject set is every function in the scenes' source.
#[test]
fn every_decision_row_goes_through_the_shared_sixty_forty_row() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut bad, mut seen) = (Vec::new(), 0);
    walk_rows(&root, &root, &mut bad, &mut seen);
    assert!(seen >= 20, "control: the scan reaches the decision rows (found {seen})");
    assert!(bad.is_empty(), "decision buttons laid out by hand (use kcard::decision_row or decision_footer):\n{}", bad.join("\n"));
}

#[test]
fn the_row_scan_catches_a_planted_loose_footer() {
    let planted = "fn sheet() {\n    let save = kcard::primary(\"s\", \"Save\");\n    let cancel = kcard::quiet(\"c\", \"Cancel\");\n    div().flex().child(save).child(cancel)\n}\nfn card() {\n    let a = Button::decision(\"a\", \"Approve\", true);\n    let d = Button::decision(\"d\", \"Decline\", false);\n    div().child(a).child(d)\n}\nfn fine() {\n    let save = kcard::primary(\"s\", \"Save\");\n    let cancel = kcard::quiet(\"c\", \"Cancel\");\n    kcard::decision_footer(\"f\", [(\"s\".into(), save), (\"c\".into(), cancel)])\n}\nfn list_row() {\n    let a = Button::decision(\"a\", \"Link\", true).in_list();\n    let d = Button::decision(\"d\", \"Decline\", false).in_list();\n}\nfn one() {\n    let a = kcard::primary(\"m\", \"Merge\");\n    let b = kcard::primary(\"n\", \"Review\");\n}\nfn shell_foot() {\n    let save = kcard::primary(\"s\", \"Save\");\n    let cancel = kcard::quiet(\"c\", \"Cancel\");\n    dialog::foot(\"f\", [(\"c\".into(), cancel)], Some((\"s\".into(), save)))\n}\n";
    let got = loose_rows("planted.rs", planted);
    assert_eq!(got.len(), 2, "the loose sheet foot and the loose card row, nothing else: {got:?}");
    assert!(got[0].contains("fn sheet") && got[1].contains("fn card"), "{got:?}");
}

/// The shared row's geometry on the two feet this audit moved onto it: a sheet's foot and a three-button foot split
/// 60:40 and 60:40:40 and fill the row; a planted equal split is refused by the same reading.
struct Feet;
impl Render for Feet {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let cell = |sel: &str, b: Button| (sel.to_string(), b);
        div()
            .w(px(420.))
            .flex()
            .flex_col()
            .child(kcard::decision_footer("two", [cell("two-save", kcard::primary("s2", "Save")), cell("two-cancel", kcard::quiet("c2", "Cancel"))]))
            .child(kcard::decision_footer("three", [cell("three-save", kcard::primary("s3", "Import")), cell("three-other", Button::new("o3", ButtonKind::Destructive).label("Forget sign-ins").large()), cell("three-cancel", kcard::quiet("c3", "Cancel"))]))
            .child(kcard::decision_footer("even", [cell("even-a", kcard::quiet("a", "Later")), cell("even-b", kcard::quiet("b", "Skip"))]))
    }
}

#[gpui::test]
fn a_sheet_foot_splits_sixty_forty_and_fills_its_row(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (_, vcx) = cx.add_window_view(|_, _| Feet);
    vcx.simulate_resize(size(px(600.), px(400.)));
    vcx.run_until_parked();
    let w = |vcx: &mut gpui::VisualTestContext, sel: &'static str| vcx.debug_bounds(sel).unwrap_or_else(|| panic!("no {sel}"));
    let share = |a: Bounds<Pixels>, b: Bounds<Pixels>| f32::from(a.size.width) / f32::from(b.size.width);
    let (row, save, cancel) = (w(vcx, "two"), w(vcx, "two-save"), w(vcx, "two-cancel"));
    assert!((share(save, cancel) - 1.5).abs() < 0.03, "60:40: {save:?} {cancel:?}");
    assert!(save.left() == row.left() && cancel.right() == row.right(), "the two fill the row: {row:?}");
    assert!((f32::from(row.size.width) - (420.0 - 2.0 * kcard::PAD)).abs() < 0.5, "the row is the sheet's width inside its inset: {row:?}");
    let (a, b, c) = (w(vcx, "three-save"), w(vcx, "three-other"), w(vcx, "three-cancel"));
    assert!((share(a, b) - 1.5).abs() < 0.03 && (share(b, c) - 1.0).abs() < 0.03, "60:40:40: {a:?} {b:?} {c:?}");
    // Negative control: a row with no primary is an equal split, which the 60:40 reading refuses.
    let (x, y) = (w(vcx, "even-a"), w(vcx, "even-b"));
    assert!((share(x, y) - 1.5).abs() > 0.3, "control: an even row is not 60:40: {x:?} {y:?}");
}
