//! The Pilot mark is one drawing, everywhere it appears. This guard enforces it two ways:
//!
//! 1. A scan of every surface that could draw a mark. Native screens draw it only through
//!    `nova_kit::marks::{pilot, frozen}` reached via `nova_kit::icons::{mark, live_mark}`; the
//!    (spec, ink) a `Mark` draws comes only from `icons::look` / `icons::spec_ink`; the site draws
//!    the committed `assets/marks/*.svg` only through `site/src/nova/Mark.tsx`. A file that paints
//!    bars or eyes itself, renders a mark file itself, or re-derives a mark's spec or swatch ink
//!    fails this scan. The scanned tree is the grep-derived mark surface list: `icons::pilot`,
//!    `mark_of`, the avatar code, the kit, the token page's callers and the site assets.
//! 2. The site and site-nova marks are byte-for-byte copies of the canonical package in
//!    `docs/brand/pilot` (what `scripts/make-icon.py` installs), so the favicon and navbar mark
//!    cannot drift from the approved face, and the small marks stay the purpose-built optical
//!    files rather than a big one shrunk down.

use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    // native/kit/tests -> native/kit -> native -> repo root.
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn rust_and_site_files(root: &Path) -> Vec<(String, String)> {
    const DIRS: [&str; 6] = ["native/kit/src", "native/scenes/src", "native/shell/src", "native/app/src", "native/data/src", "site/src"];
    // Pilot surfaces outside those trees (#365): the mark gallery and its motion data.
    const EXTRA: [&str; 2] = ["assets/marks/gallery.html", "assets/marks/motion.json"];
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = DIRS.iter().map(|d| root.join(d)).collect();
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(&dir).unwrap_or_else(|_| panic!("{} should exist", dir.display())) {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs" || x == "tsx" || x == "ts") {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                if rel.contains("/tests/") || rel.ends_with("tests.rs") || rel.ends_with("_tests.rs") {
                    continue;
                }
                out.push((rel, fs::read_to_string(&p).unwrap()));
            }
        }
    }
    for rel in EXTRA {
        out.push((rel.to_string(), fs::read_to_string(root.join(rel)).unwrap()));
    }
    out
}

const BOT_MIRROR: &str = "site/src/nova/bots.ts";

/// Why a line is a violation, if it is one.
fn violation(path: &str, line: &str) -> Option<&'static str> {
    if line.trim_start().starts_with("//") {
        return None; // comments describe the rule; they are not the drawing
    }
    let drawing = path.starts_with("native/kit/src/marks/"); // the shared drawing itself
    let resolver = path == "native/kit/src/icons.rs"; // the one spec+ink resolver
    let site_mark = path == "site/src/nova/Mark.tsx"; // the site's one mark loader
    // The site's one bot-motion mirror: the web cannot run Rust, so bots.ts ports bot_motion::bot_pose,
    // and nova-kit's bot_pose_fixture + site/tests/bot-pose.test.mjs pin it sample for sample.
    let bot_mirror = path == BOT_MIRROR;
    if line.contains("svg().path(") && (line.contains("marks/") || line.contains("m.path()")) {
        return Some("renders a mark file itself, not through icons::mark / marks::pilot");
    }
    if !drawing && (line.contains("paint_pose(") || line.contains("paint_pose_at(")) {
        return Some("paints mark bars/eyes itself, not through marks::pilot");
    }
    if !drawing && !resolver && (line.contains("ink_light") || line.contains("ink_dark")) {
        return Some("reads a swatch's ink itself, not through icons::spec_ink / icons::look");
    }
    if !resolver && line.contains("preset_id()") && line.contains("::preset") {
        return Some("re-derives a mark's spec, not through icons::look");
    }
    // #377: every shape's eyes are the shared pair built in marks/spec.rs; a surface or a shape
    // that lays out its own eye rig fails here.
    if !drawing && (line.contains("EyeRig") || line.contains("pilot_eye")) {
        return Some("builds or redraws the Pilot eyes, not through the shared rig");
    }
    if !site_mark && line.contains("assets/marks") && line.contains(".svg") {
        return Some("loads a mark asset itself, not through nova/Mark");
    }
    // #365: a Pilot draws its eyes at every size, in every container. A file that gates the eyes
    // on size, hides them behind a flag, or builds a pose of its own draws a Pilot without eyes.
    for bad in ["noEyes", "eyes_min_px", "eyes: false", "eyes:false", "EYES_MIN_PX", "eyes_visible"] {
        if line.contains(bad) {
            return Some("gates or drops the Pilot eyes; eyes draw at every size");
        }
    }
    // "Pose {" at a word start only: `ButtonPose` (the button state machine, #333) ends in the
    // same letters but is not the mark's pose — the sweep found the scan tripping on it (#340).
    let pose_literal = line
        .match_indices("Pose {")
        .any(|(i, _)| line[..i].chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || c == '_')));
    if !drawing && !bot_mirror && pose_literal {
        return Some("builds a mark pose itself, not through marks::states::pose");
    }
    None
}

fn violations(path: &str, text: &str) -> Vec<String> {
    text.lines()
        .enumerate()
        .filter_map(|(i, l)| violation(path, l).map(|w| format!("{path}:{}: {w}: {}", i + 1, l.trim())))
        .collect()
}

#[test]
fn every_surface_draws_the_shared_mark() {
    let root = repo_root();
    let mut bad = Vec::new();
    for (rel, text) in rust_and_site_files(&root) {
        bad.extend(violations(&rel, &text));
    }
    assert!(bad.is_empty(), "surfaces that bypass the shared Pilot drawing:\n{}", bad.join("\n"));
}

/// The bots.ts exemption holds only while the parity pin exists: the Rust-written fixture and the site
/// test that replays it against bots.ts.
#[test]
fn the_bot_mirror_is_pinned_to_the_rust_motion() {
    let root = repo_root();
    let t = fs::read_to_string(root.join("site/tests/bot-pose.test.mjs")).expect("site/tests/bot-pose.test.mjs missing");
    assert!(t.contains("@/nova/bots") && t.contains("fixtures/bot-poses.json"), "the site parity test no longer replays the fixture against bots.ts");
    assert!(root.join("site/tests/fixtures/bot-poses.json").is_file(), "the Rust pose fixture is missing");
    assert!(root.join(BOT_MIRROR).is_file());
}

#[test]
fn the_scan_has_positive_and_negative_controls() {
    // Positive controls: the shared drawing reached the approved ways passes the scan.
    for ok in [
        "let e = nova_kit::icons::mark(m, 20., &t);",
        "nova_kit::live_mark(m, state, size, t.bg, window, cx)",
        "nova_kit::marks::pilot(spec.rig(), State::Idle, size, ink, tint, None)",
        "nova_kit::marks::frozen(rig, state, at_ms, size, ink, surface)",
        "let (_, ink) = nova_kit::icons::look(m, t);",
        "let ink = nova_kit::icons::spec_ink(&spec, t);",
        "let saved = m.preset_id().and_then(|id| get(&format!(\"marks.{id}\")));",
        "pub fn pose(&mut self, now: Instant) -> ButtonPose {",
        "pub enum ButtonPose {",
    ] {
        assert!(violations("native/scenes/src/x.rs", ok).is_empty(), "shared call should pass: {ok}");
    }
    // The resolver and the drawing itself may contain what surfaces may not.
    for ok in [
        "m.preset_id().and_then(crate::marks::preset)",
        "gpui::rgb(if t.mode == Mode::Dark { s.ink_dark } else { s.ink_light }).into()",
    ] {
        assert!(violations("native/kit/src/icons.rs", ok).is_empty(), "the resolver may: {ok}");
    }
    assert!(violations("native/kit/src/marks/paint.rs", "crate::marks::paint::paint_pose(&pose, bounds, ink, eye, window);").is_empty());
    assert!(violations("site/src/nova/Mark.tsx", "import s from \"../assets/marks/scout.svg?raw\";").is_empty());
    // The bot-motion mirror may declare its pose (pinned to the Rust motion), and only that file.
    assert!(violations(BOT_MIRROR, "export interface Pose {").is_empty());
    assert_eq!(violations("site/src/nova/Hero.tsx", "export interface Pose {").len(), 1, "only the mirror is exempt");
    assert_eq!(violations(BOT_MIRROR, "const hide = spec.noEyes;").len(), 1, "the mirror is exempt from the pose rule alone");
    // The drawing itself may hold a pose (the workspace tile's eyeless stripes) and the blink gate.
    assert!(violations("native/kit/src/marks/paint.rs", "Pose { bars: bars.clone(), eyes: [Capsule::stadium(CENTRE, 0.0, 0.0); 2] }").is_empty());
    assert!(violations("assets/marks/gallery.html", "var blink = size >= M.blink_min_px;").is_empty());
    // Negative controls: each bypass shape the scan exists to stop is caught.
    for (path, bad) in [
        ("native/scenes/src/x.rs", ".child(svg().path(\"marks/scout.svg\").size(u(20.)))"),
        ("native/scenes/src/x.rs", ".child(svg().path(m.path()).size(u(20.)))"),
        ("native/scenes/src/x.rs", "nova_kit::marks::paint::paint_pose_at(&pose, bounds, ink, None, 1.0, window);"),
        ("native/scenes/src/x.rs", "let ink = gpui::rgb(if dark { w.ink_dark } else { w.ink_light }).into();"),
        ("native/scenes/src/x.rs", "(m.preset_id().and_then(nova_kit::marks::preset).map(|p| p.spec), m.color(t))"),
        ("site/src/nova/Hero.tsx", "import s from \"../assets/marks/scout.svg?raw\";"),
        ("native/scenes/src/x.rs", "let eyes = EyeRig { centre, pair, scale, contained, split };"),
        ("native/scenes/src/x.rs", "let eyes = pilot_eyes();"),
        // #365: a Pilot without eyes, however it is made, fails.
        ("native/scenes/src/x.rs", "let pose = Pose { bars, eyes: [a, b] };"),
        ("native/scenes/src/x.rs", "if size < EYES_MIN_PX { return; }"),
        ("native/scenes/src/x.rs", "let draw_eyes = eyes_visible(size);"),
        ("native/scenes/src/x.rs", ".child(mark(m, size, t, eyes: false))"),
        ("site/src/nova/X.tsx", "const hide = spec.noEyes;"),
        ("assets/marks/gallery.html", "var eyes=size>=M.eyes_min_px&&!opt.noEyes"),
        ("assets/marks/motion.json", "\"eyes_min_px\":18"),
    ] {
        assert_eq!(violations(path, bad).len(), 1, "bypass should fail: {path} {bad}");
    }
}

/// One app icon everywhere: the onboarding preview's icon is the bytes of the Dock's 32 px at 2x frame, both written by
/// `site/scripts/make-icon.mjs`. A copy redrawn or left behind when the icon changes fails here.
#[test]
fn the_app_icon_in_the_app_is_the_dock_icon() {
    let root = repo_root();
    for mode in ["day", "night"] {
        let app = fs::read(root.join(format!("native/scenes/assets/brand-icon-{mode}.png"))).unwrap();
        let dock = fs::read(root.join(format!("docs/brand/nova/app-icon/nova-icon-{mode}-macos-64.png"))).unwrap();
        assert!(app == dock, "native/scenes/assets/brand-icon-{mode}.png is not the Dock's 64 px {mode} frame");
    }
}

/// The site marks the runtime installs are copies of `docs/brand/pilot` outputs: the same bytes
/// `scripts/make-icon.py` writes. If a surface's mark file drifts from the package (edited by
/// hand, a different face, a big file scaled down), this fails.
#[test]
fn site_marks_are_the_shared_package() {
    let root = repo_root();
    let pkg = "docs/brand/pilot";
    let pairs: [(&str, &str); 18] = [
        ("site/public/sequence-mark.svg", "states/default/mark/svg/pilot-default-mark-32.svg"),
        ("site/public/sequence-mark-small.svg", "states/default/mark/svg/pilot-default-mark-16.svg"),
        ("site/public/sequence-mark-on-dark.svg", "states/default/mark-on-dark/svg/pilot-default-mark-on-dark-32.svg"),
        ("site/public/sequence-mark-on-dark-small.svg", "states/default/mark-on-dark/svg/pilot-default-mark-on-dark-16.svg"),
        ("site/public/nova-mark.svg", "states/default/mark/svg/pilot-default-mark-16.svg"),
        ("site/public/nova-mark-on-dark.svg", "states/default/mark-on-dark/svg/pilot-default-mark-on-dark-16.svg"),
        ("site/public/sequence-app-icon.svg", "states/default/svg/pilot-default-tile-master.svg"),
        ("site/public/logos/sequence.svg", "states/default/mark/svg/pilot-default-mark-32.svg"),
        ("site/public/favicon.svg", "platform/web/favicon.svg"),
        ("site/public/favicon.ico", "platform/web/favicon.ico"),
        ("site/public/apple-touch-icon.png", "platform/web/apple-touch-icon.png"),
        ("site/public/icon-192.png", "platform/web/icon-192.png"),
        ("site/public/icon-512.png", "platform/web/icon-512.png"),
        ("site-nova/public/sequence-mark.svg", "states/default/mark/svg/pilot-default-mark-32.svg"),
        ("site-nova/public/sequence-mark-on-dark.svg", "states/default/mark-on-dark/svg/pilot-default-mark-on-dark-32.svg"),
        ("site-nova/public/favicon.svg", "platform/web/favicon.svg"),
        ("site-nova/public/favicon.ico", "platform/web/favicon.ico"),
        ("site-nova/public/apple-touch-icon.png", "platform/web/apple-touch-icon.png"),
    ];
    let mut bad = Vec::new();
    for (dest, src) in pairs {
        let d = root.join(dest);
        let s = root.join(pkg).join(src);
        match (fs::read(&d), fs::read(&s)) {
            (Ok(db), Ok(sb)) if db == sb => {}
            (Err(_), _) => bad.push(format!("{dest} is missing (run scripts/make-icon.py)")),
            (_, Err(_)) => bad.push(format!("{pkg}/{src} is missing")),
            _ => bad.push(format!("{dest} is not the shared package file {pkg}/{src}")),
        }
    }
    assert!(bad.is_empty(), "site marks that drifted from the shared package:\n{}", bad.join("\n"));

    // The small marks are the purpose-built optical files, not the big one renamed: 16 and 32
    // are different drawings of the same face.
    let m16 = fs::read_to_string(root.join(pkg).join("states/default/mark/svg/pilot-default-mark-16.svg")).unwrap();
    let m32 = fs::read_to_string(root.join(pkg).join("states/default/mark/svg/pilot-default-mark-32.svg")).unwrap();
    assert_ne!(m16, m32, "the 16 px mark must be its own optical drawing, not the 32 px one shrunk");
}

/// #347, #461: every committed Pilot file carries its own preset's roster look — the slice and
/// eye geometry the shared drawing produces for that spec — and keeps its eye holes. A file that
/// drew anything but its spec's look would fail here.
#[test]
fn the_committed_pilot_files_share_one_face() {
    let root = repo_root();
    let geometry = |s: &str| {
        let mut g: Vec<String> = s
            .match_indices(" d=\"")
            .map(|(i, _)| {
                let rest = &s[i + 4..];
                rest[..rest.find('"').unwrap()].to_string()
            })
            .collect();
        g.sort_unstable();
        g
    };
    for p in nova_kit::marks::presets() {
        let rig = p.spec.rig();
        // Changed contract (686: Scout, Shipper and Reviewer rest at their own lean on the site as in the app):
        // the expected drawing is the preset's idle still, its bars and eyes turned by its rest, as mark_file writes it.
        let idle = nova_kit::marks::states::pose_base(&rig, nova_kit::marks::State::Idle, 0.0, true);
        let mut want: Vec<String> = idle
            .bars
            .iter()
            .chain(&idle.eyes)
            .filter(|c| c.span() >= 0.01)
            .map(|c| {
                format!(
                    "M{} {}L{} {}",
                    nova_kit::marks::svg::num(c.a.x + 4.0),
                    nova_kit::marks::svg::num(c.a.y + 4.0),
                    nova_kit::marks::svg::num(c.b.x + 4.0),
                    nova_kit::marks::svg::num(c.b.y + 4.0)
                )
            })
            .collect();
        want.sort_unstable();
        let file = root.join("assets/marks").join(format!("{}.svg", p.id));
        let text = fs::read_to_string(&file).unwrap_or_else(|_| panic!("{} missing (run write_assets)", file.display()));
        let g = geometry(&text);
        assert_eq!(g.len(), rig.bars.len() + 2, "{}: expected {} slices + 2 eyes, found {}", p.id, rig.bars.len(), g.len());
        assert_eq!(g, want, "{} draws a different face than its spec's look", p.id);
    }

    // Controls: the same comparison must catch a planted other shape and pass a real copy.
    let other: Vec<String> = ["M1 1L2 2", "M3 3L4 4", "M5 5L6 6", "M7 7L8 8", "M9 9L10 10"].iter().map(|s| s.to_string()).collect();
    let researcher = geometry(&fs::read_to_string(root.join("assets/marks/researcher.svg")).unwrap());
    assert_ne!(researcher, other, "the negative control never matches the face");
    assert_eq!(geometry(&fs::read_to_string(root.join("assets/marks/researcher.svg")).unwrap()), researcher, "the positive control");
}
