//! BRAND 19, revised (motion is key, smooth animations): every state change moves on the kit's
//! tokens (`nova_kit::motion::ease`, `spring`), nothing moves at rest, and under reduced motion (the system's setting,
//! or Motion off in Settings) everything lands at once in the same end state.
//!
//! Two halves: the kit's one choke point (a transition or a tween runs over its token and then rests), and a scan of
//! the app's code for anything that could move outside the files allowed to drive time by hand.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nova_kit::motion::{dur, ease, set_virtual_now, spring, ButtonMotion, ButtonPose, ButtonStage, Curve, Transition, Tween};

/// The files that may run a loop that redraws by itself: the Pilots' eyes (their marks, and the working eyes that
/// stand where a spinner stood), the shimmer (`tags.rs`), and a button's wake for its next stage. A loop anywhere else
/// would move at rest.
const LOOPS: [&str; 5] = [
    "kit/src/motion.rs",
    "kit/src/marks/",
    "kit/src/controls/tags.rs",
    "kit/src/controls/spinner.rs",
    "kit/src/controls/button.rs",
];
/// The files that may turn elapsed time into progress by hand: the choke point itself, the eyes and the marks, and the
/// overlay layer and toasts (which fade on the same tokens). Everything else goes through a `Transition` or `Tween`.
const TIMED: [&str; 5] = ["kit/src/motion.rs", "kit/src/controls/spinner.rs", "kit/src/marks/", "kit/src/overlays/layer.rs", "kit/src/overlays/toast.rs"];

fn allowed(path: &str, list: &[&str]) -> bool {
    list.iter().any(|a| path.starts_with(a))
}

/// A loop that redraws by itself in `code`.
fn loops(code: &str) -> bool {
    ["decorative_frame(", "decorative_frame_in(", "decorative_wake_in(", "decorative_probe(", "fluid_frame_in(", "fluid_probe("].iter().any(|p| code.contains(p))
}

/// Progress made from elapsed time by hand in `code`: a line that reads a time since something and divides its
/// seconds.
fn timed(code: &str) -> bool {
    code.lines().any(|l| (l.contains("duration_since(") || l.contains(".elapsed()")) && (l.contains(".as_secs_f32() /") || l.contains(".as_secs_f64() /")))
}

/// Every Rust source of the app (the kit, the scenes, the shell, the surfaces, the app), as (path from `native/`, code
/// before its test module). A file that is a test module of its own (`#[cfg(test)] mod x;`, or `#![cfg(test)]` inside
/// it) is left out.
fn sources() -> Vec<(String, String)> {
    let all = every_source();
    let tests: Vec<String> = all
        .iter()
        .flat_map(|(path, text)| {
            let dir = path.strip_suffix("/mod.rs").or(path.strip_suffix("/lib.rs")).or(path.strip_suffix("/main.rs")).map_or_else(|| path.trim_end_matches(".rs").to_string(), str::to_string);
            text.split("#[cfg(test)]").skip(1).filter_map(move |r| {
                let name = r.trim_start().strip_prefix("mod ")?.split(';').next()?.trim().to_string();
                (!name.contains(' ') && !name.contains('{')).then(|| format!("{dir}/{name}.rs"))
            }).collect::<Vec<_>>()
        })
        .collect();
    all.into_iter().filter(|(p, text)| !tests.contains(p) && !text.contains("#![cfg(test)]")).map(|(p, text)| (p, before_tests(&text))).collect()
}

/// `text` up to its inline test module (`#[cfg(test)] mod x {`): a test-only helper or a `mod x;` above it does not end
/// the code.
fn before_tests(text: &str) -> String {
    let mut at = 0;
    while let Some(i) = text[at..].find("#[cfg(test)]") {
        let start = at + i;
        let rest = text[start + "#[cfg(test)]".len()..].trim_start();
        if rest.strip_prefix("mod ").is_some_and(|r| r.find('{').is_some_and(|b| r.find(';').is_none_or(|s| b < s))) {
            return text[..start].to_string();
        }
        at = start + 1;
    }
    text.to_string()
}

fn every_source() -> Vec<(String, String)> {
    let native = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut out = vec![];
    let mut dirs: Vec<PathBuf> = ["kit/src", "scenes/src", "shell/src", "surfaces/src", "app/src"].iter().map(|d| native.join(d)).filter(|d| d.is_dir()).collect();
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                let rel = p.strip_prefix(&native).unwrap().to_string_lossy().replace('\\', "/");
                out.push((rel, text));
            }
        }
    }
    out
}

/// Nothing outside its allowed files runs a loop of its own or makes progress from elapsed time by hand: every motion
/// goes through the kit's tokens, and nothing moves at rest. Each check finds a planted example first, so a scan that
/// finds nothing means something.
#[test]
fn every_motion_goes_through_the_kits_tokens() {
    assert!(loops("motion::decorative_frame_in(bounds, window, cx)"));
    assert!(loops(".child(motion::fluid_probe())"), "a loop on display frames is a loop too");
    assert!(timed("let k = now.duration_since(at).as_secs_f32() / FADE.as_secs_f32();"));
    assert!(!timed("let mins = since.elapsed().as_secs() / 60;"), "whole seconds for a label are not a motion");
    let all = sources();
    assert!(all.len() > 200, "the scan reads the app: {}", all.len());
    let mut bad = vec![];
    for (path, code) in &all {
        if loops(code) && !allowed(path, &LOOPS) {
            bad.push(format!("{path}: runs a loop of its own"));
        }
        if timed(code) && !allowed(path, &TIMED) {
            bad.push(format!("{path}: animates by hand"));
        }
    }
    assert!(bad.is_empty(), "BRAND 19: motion goes through the kit\n{}", bad.join("\n"));
}

/// A frame asked for in the arm that found no layout yet: `None => window.request_animation_frame()` after an anchor's
/// rect, or a frame asked while a scroller has no height. An anchor that is hidden or 0 high never gets one, so a bare
/// ask redraws forever; the wait goes through `motion::LayoutWait`, which gives up after a few frames.
fn unbounded_wait(code: &str) -> Vec<String> {
    let lines: Vec<&str> = code_lines(code).collect();
    lines
        .iter()
        .enumerate()
        .filter(|(i, l)| {
            l.contains("request_animation_frame()")
                && (l.contains("None =>") || (*i > 0 && lines[i - 1].contains("size.height <=")))
        })
        .map(|(_, l)| l.to_string())
        .collect()
}

/// Settings, the run line's popover, the panel and tab menus and a peer chat's jump each waited for a layout by asking
/// for the next frame for as long as it had none, so one that never came spun the GPU. Planted cases are found first.
#[test]
fn no_wait_for_a_layout_asks_for_frames_forever() {
    for (code, what) in [
        ("match slot.rect(cx) {\n    Some(a) => open(a),\n    None => window.request_animation_frame(),\n}", "an anchor's rect"),
        ("if scroll.bounds().size.height <= gpui::px(0.) {\n    window.request_animation_frame();\n}", "a scroller's size"),
    ] {
        assert!(!unbounded_wait(code).is_empty(), "the scan catches {what}");
    }
    assert!(unbounded_wait("None => if !LAYOUT.with(|w| w.retry(window)) { give_up() },").is_empty(), "a bounded wait is fine");
    let all = sources();
    assert!(all.len() > 200, "the scan reads the app: {}", all.len());
    let bad: Vec<_> = all.iter().flat_map(|(path, code)| unbounded_wait(code).into_iter().map(move |l| format!("{path}: {l}"))).collect();
    assert!(bad.is_empty(), "a wait for a layout is bounded (motion::LayoutWait)\n{}", bad.join("\n"));
}

/// Code lines of `code`: comments dropped.
fn code_lines(code: &str) -> impl Iterator<Item = &str> {
    code.lines().map(str::trim).filter(|l| !l.starts_with("//"))
}

/// A line that waits on the wall clock or the test clock (a timer, a sleep, a stamp, a scene's "this long ago"): a
/// duration there is a delay, not a motion. Motion reads `motion::now()`; bookkeeping reads `Instant::now()`.
fn waits(l: &str) -> bool {
    [".timer(", "sleep(", "advance_clock(", "set_virtual_now(", "decorative_wake_in(", "_ago(", "duration_since(", ".elapsed()", "Instant::now()"].iter().any(|w| l.contains(w))
}

/// A duration or a curve written by hand in `code`, other than one that only waits: a literal `Duration`, a token's
/// duration scaled by hand, or a cubic-bezier. A named literal (`const X: Duration = ..`) counts unless every use of
/// `X` in `all` waits.
fn hand_motion(code: &str, all: &[(String, String)]) -> Vec<String> {
    let literal = |l: &str| ["Duration::from_millis(", "Duration::from_secs_f32(", "Duration::from_secs_f64("].iter().any(|d| l.contains(d));
    let scaled = |l: &str| [".dur.mul_f32(", ".dur.mul_f64(", ".dur.div_f32(", ".dur.div_f64("].iter().any(|d| l.contains(d));
    let mut out = vec![];
    for l in code_lines(code) {
        if l.contains("cubic_bezier(") || scaled(l) {
            out.push(l.to_string());
        } else if literal(l) && !waits(l) {
            let named = l.split("const ").nth(1).and_then(|r| r.split(':').next()).map(str::trim);
            let only_waits = named.is_some_and(|n| {
                let uses: Vec<_> = all.iter().flat_map(|(_, c)| code_lines(c)).filter(|u| u.contains(n) && !u.contains(&format!("const {n}"))).collect();
                !uses.is_empty() && uses.into_iter().all(waits)
            });
            if !only_waits {
                out.push(l.to_string());
            }
        }
    }
    out
}

/// Every duration and curve the app moves on is a row of `motion.rs` (`ease::*`, `HOVER`, `FRAME`, `BLINK`, `Curve`):
/// nothing outside it writes a millisecond count or a cubic-bezier of its own, so like things move alike. Planted
/// cases are found first, so a scan that finds nothing means something.
#[test]
fn no_duration_or_curve_is_written_outside_motion_rs() {
    let planted = [
        ("const FADE: Duration = Duration::from_millis(140);\nlet k = t / FADE.as_secs_f32();", "a named literal a fade runs on"),
        ("tw.to(1.0, Duration::from_millis(150), ease::HOVER.curve);", "a literal handed to a tween"),
        ("let k = cubic_bezier(0.2, 0.0, 0.0, 1.0, x);", "a curve of its own"),
        ("Ease { dur: ease::TOAST.dur.mul_f32(0.7), ..e }", "a token's duration scaled by hand"),
    ];
    for (code, what) in planted {
        assert!(!hand_motion(code, &[("planted".into(), code.into())]).is_empty(), "the scan catches {what}: {code}");
    }
    let timer = "const PAUSE: Duration = Duration::from_millis(400);\ncx.background_executor().timer(PAUSE).await;";
    assert!(hand_motion(timer, &[("planted".into(), timer.into())]).is_empty(), "a debounce that only waits is not a motion");
    let all = sources();
    assert!(all.len() > 200, "the scan reads the app: {}", all.len());
    assert!(all.iter().any(|(p, _)| p == "surfaces/src/terminal.rs"), "the scan reads the surfaces too");
    assert_eq!(before_tests("a\n#[cfg(test)]\nfn helper() {}\nb\n#[cfg(test)]\nmod tests {\nc"), "a\n#[cfg(test)]\nfn helper() {}\nb\n", "a test helper does not end the code");
    for test_file in ["kit/src/marks/body_tests.rs", "scenes/src/chat/drafts_tests.rs"] {
        assert!(!all.iter().any(|(p, _)| p == test_file), "a test module of its own is left out: {test_file}");
    }
    let bad: Vec<_> = all
        .iter()
        .filter(|(path, _)| path != "kit/src/motion.rs")
        .flat_map(|(path, code)| hand_motion(code, &all).into_iter().map(move |l| format!("{path}: {l}")))
        .collect();
    assert!(bad.is_empty(), "durations and curves live in motion.rs\n{}", bad.join("\n"));
}

/// The files that may name a curve by hand: the eyes (their lids settle on a curve of their own) and the token catalog
/// page, which plots the curves.
const CURVES: [&str; 2] = ["kit/src/marks/", "scenes/src/pages/tokens.rs"];

/// A curve named by hand in `code`: a `Curve::` written beside a duration, so one token's timing runs on another's
/// curve.
fn hand_curve(code: &str) -> Vec<String> {
    code_lines(code).filter(|l| l.contains("Curve::")).map(str::to_string).collect()
}

/// Round 2 motion inventory (Nov 27): the same kind of move ran on different curves because a token's duration was
/// paired with a curve picked by hand (`TRAY, Curve::Soft`; `HOVER, Curve::EaseOut`; a private `Ease` beside the
/// table). Every move takes its duration and its curve from one row of `ease`.
#[test]
fn no_curve_is_picked_by_hand_outside_motion_rs() {
    for (code, what) in [
        ("tw.to(want, TRAY, Curve::Soft)", "a token's duration on a curve picked by hand"),
        ("pub const ENTER: Ease = Ease { dur: ease::INSERT.dur, curve: Curve::Soft };", "a private row beside the table"),
    ] {
        assert!(!hand_curve(code).is_empty(), "the scan catches {what}: {code}");
    }
    assert!(hand_curve("tw.to(want, ease::TRAY.dur, ease::TRAY.curve)").is_empty(), "a row of the table is fine");
    assert!(hand_curve("// on `Curve::Drawer`").is_empty(), "a comment is not code");
    let all = sources();
    assert!(all.len() > 200, "the scan reads the app: {}", all.len());
    let bad: Vec<_> = all
        .iter()
        .filter(|(path, _)| path != "kit/src/motion.rs" && !allowed(path, &CURVES))
        .flat_map(|(path, code)| hand_curve(code).into_iter().map(move |l| format!("{path}: {l}")))
        .collect();
    assert!(bad.is_empty(), "curves come with their duration from one `ease` row\n{}", bad.join("\n"));
}

/// A page, a sheet, an arrival on its spring, a staggered reveal: each runs over its token, moves part way in the
/// middle, and then rests.
#[test]
fn a_transition_runs_over_its_token_then_rests() {
    let t0 = Instant::now();
    set_virtual_now(Some(t0));
    let cases = [
        (Transition::start(ease::PAGE), ease::PAGE.dur),
        (Transition::start(ease::SHEET_IN), ease::SHEET_IN.dur),
        (Transition::start(ease::POP_IN), ease::POP_IN.dur),
        (Transition::spring(spring::ARRIVE), spring::ARRIVE.settle),
    ];
    for (t, total) in cases {
        assert!(t.active() && t.progress() < 0.01, "{t:?} starts from its first frame");
        set_virtual_now(Some(t0 + total / 2));
        assert!(t.active() && t.progress() > 0.0 && t.progress() < 1.2, "{t:?} moves half way: {}", t.progress());
        set_virtual_now(Some(t0 + total + Duration::from_millis(1)));
        assert!(!t.active() && t.progress() == 1.0, "{t:?} then rests");
        set_virtual_now(Some(t0));
    }
    let late = Transition::start_delayed(ease::INSERT, Duration::from_millis(300));
    assert!(late.active() && late.progress() == 0.0, "a staggered row waits for its turn");
    set_virtual_now(Some(t0 + Duration::from_millis(300) + ease::INSERT.dur + Duration::from_millis(1)));
    assert!(!late.active(), "and rests after it");
    set_virtual_now(None);
}

/// A toggle's knob, a segment's fill, a hover: a tween glides to its target, and one retargeted mid-way carries on
/// from where it is instead of jumping.
#[test]
fn a_tween_glides_and_a_retarget_never_jumps() {
    let t0 = Instant::now();
    set_virtual_now(Some(t0));
    let mut tw = Tween::new(0.0);
    tw.to(1.0, Duration::from_millis(200), Curve::Linear);
    assert_eq!(tw.value(), 0.0, "it starts where it was");
    set_virtual_now(Some(t0 + Duration::from_millis(100)));
    let mid = tw.value();
    assert!((mid - 0.5).abs() < 0.01, "half way at 100 ms: {mid}");
    tw.to(0.0, Duration::from_millis(200), Curve::Linear);
    assert!((tw.value() - mid).abs() < 1e-4, "a retarget starts from {mid}, not from 1");
    set_virtual_now(Some(t0 + Duration::from_millis(301)));
    assert_eq!((tw.value(), tw.active()), (0.0, false), "then it rests on the new target");
    set_virtual_now(None);
}

/// A button's success check draws in, and an error shakes and then holds; both ask for frames only while they move.
#[test]
fn a_buttons_success_draws_in_and_an_error_shakes() {
    let mut m = ButtonMotion::new();
    assert!(m.begin(), "a click starts the work");
    let now = Instant::now();
    m.resolve(true, now);
    assert!(matches!(m.pose(now, false, false), ButtonPose::Success { draw } if draw < 0.01), "the check starts undrawn");
    assert!(m.animating(now));
    let later = now + nova_kit::motion::feedback::SUCCESS_DRAW;
    assert_eq!(m.pose(later, false, false), ButtonPose::Success { draw: 1.0 });
    assert!(!m.animating(later));
    m.stage(ButtonStage::Error, now);
    let mid = now + nova_kit::motion::feedback::ERROR_SHAKE / 5;
    assert!(matches!(m.pose(mid, false, false), ButtonPose::Error { shake } if shake.abs() > 0.5), "it shakes");
    assert!(m.animating(mid));
    let after = now + nova_kit::motion::feedback::ERROR_SHAKE;
    assert!(!m.animating(after), "then it holds still");
}

/// Reduced motion: movement takes no time, and a reduced pose draws whole and never shakes.
#[test]
fn reduced_motion_lands_at_once() {
    assert_eq!(dur(ease::DRAWER.dur, true), Duration::ZERO);
    assert_eq!(dur(ease::DRAWER.dur, false), ease::DRAWER.dur);
    let now = Instant::now();
    let mut m = ButtonMotion::new();
    m.stage(ButtonStage::Success, now);
    assert_eq!(m.pose(now, false, true), ButtonPose::Success { draw: 1.0 });
    m.stage(ButtonStage::Error, now);
    assert_eq!(m.pose(now + Duration::from_millis(60), false, true), ButtonPose::Error { shake: 0.0 });
}

/// Contract changed: going from the model picker to Settings snapped with no motion. Audit r2 #53 had a sheet pop in on
/// the menus' 120 as a fade in place, which read as a cut: a sheet now presents over 240 ms on the iOS sheet curve
/// (Vaul's .32, .72, 0, 1) and leaves faster on `in` (docs/brand/MOTION.md). "NEVER a raw duration or curve": a
/// toggle's knob, track and press are curve tokens, and the toggle animator names them instead of a `Curve`.
#[test]
fn sheets_present_on_the_sheet_curve_and_toggles_move_on_curve_tokens() {
    assert_eq!((ease::SHEET_IN.dur, ease::SHEET_IN.curve), (Duration::from_millis(240), Curve::Drawer));
    assert_eq!((ease::SHEET_OUT.dur, ease::SHEET_OUT.curve), (Duration::from_millis(160), Curve::In));
    assert!(ease::SHEET_IN.dur > ease::MENU_IN.dur, "a sheet is a bigger move than a menu, so it takes longer");
    for (token, dur, curve) in [
        (ease::TOGGLE_KNOB, 120, Curve::Knob),
        (ease::TOGGLE_TRACK, 120, Curve::Linear),
        (ease::TOGGLE_PRESS, 90, Curve::EaseOut),
    ] {
        assert_eq!((token.dur, token.curve), (Duration::from_millis(dur), curve));
    }
    let src = include_str!("../src/motion.rs");
    let toggle = &src[src.find("impl ToggleMotion {").expect("the toggle animator")..];
    let toggle = &toggle[..toggle.find("\n}\n").expect("its end")];
    assert!(!toggle.contains("Curve::"), "the toggle animator names its tokens, never a raw curve");
}
