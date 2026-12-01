//! Writes the mark assets from the generator, and checks the committed copies are current.
//!
//! Regenerate after changing the generator:
//! `cargo test -p nova-kit --lib marks::export::write_assets -- --ignored`
//! Files: `assets/marks/{researcher,scout,atlas,iris}.svg`, `workspace-logo.svg`, `motion.json`,
//! and the data block of `gallery.html` (the page itself is hand-written around it).

use std::path::PathBuf;

use super::avatar::{Avatar, Logo, LogoContent};
use super::geom::Capsule;
use super::palette::{hex, PALETTE};
use super::spec::{presets, team, Family, MarkSpec, Pattern, Rig, Weight};
use super::states::{k, pose_base, still_t, Pose, State, BLEND_MS, LOOP_MS};
use super::svg::{logo_file, mark_file, num};

fn assets() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/marks")
}

/// The generated pilots of the gallery: names and the state each shows in the Live view.
const PILOTS: [&str; 24] = [
    "Harbor", "Quill", "Juniper", "Compass", "Ledger", "Ember", "Orbit", "Tally", "Sable", "Fern", "Beacon", "Marlow",
    "Cinder", "Wren", "Pilot", "Vesper", "Basil", "Nimbus", "Rook", "Sorrel", "Kestrel", "Tern", "Halyard", "Moss",
];
/// People; the three from the reference keep their TOKENS 1.5 colours (graphite, clay, slate).
const PEOPLE: [(&str, &str, Option<usize>); 12] = [
    ("u_max", "Sam Doe", Some(0)),
    ("u_priya", "Priya Shah", Some(3)),
    ("u_jordan", "Jordan", Some(4)),
    ("u_ana", "Ana María de la Cruz", None),
    ("u_kenji", "Kenji Watanabe", None),
    ("u_lea", "Léa Moreau", None),
    ("u_sam", "Sam O'Neill", None),
    ("u_fatima", "Fatima Al-Sayed", None),
    ("u_wei", "李伟", None),
    ("u_noah", "Noah Becker", None),
    ("u_zoe", "Zoë Okafor", None),
    ("u_ravi", "ravi.k@labs.example", None),
];

/// The reference workspaces: Naid Labs keeps its graphite tile; the rest come from their ids.
pub fn gallery_workspaces() -> Vec<(&'static str, Logo)> {
    let naid = Logo {
        content: LogoContent::Mark(MarkSpec::new(Family::Circle, 4, -45.0, 0x4e41d).weight(Weight::Bold)),
        swatch: super::palette::GRAPHITE,
    };
    vec![
        ("Naid Labs", naid),
        ("Sequence", Logo { content: LogoContent::Mark(MarkSpec::new(Family::Lines, 3, -30.0, 0x5e9).pattern(Pattern::Step).weight(Weight::Bold)), swatch: super::palette::GREEN }),
        ("Personal", Logo::letter("ws_personal", "Personal")),
        ("Northwind", Logo::workspace("ws_northwind")),
        ("Halcyon Studio", Logo::workspace("ws_halcyon")),
        ("Field Notes", Logo::workspace("ws_field_notes")),
        ("Orchard", Logo { content: LogoContent::Image, swatch: 9 }),
        ("Tidewater", Logo::workspace("ws_tidewater")),
    ]
}

/// The traced 001 marks (ICONS.md 3), kept for the gallery's before and after row.
#[allow(clippy::type_complexity)] // one-off data table
const TRACED: [(&str, f32, &[[f32; 4]], [[f32; 4]; 2], &str); 4] = [
    ("researcher", 11.75, &[[10.0, 24.0, 24.0, 10.0], [16.0, 40.0, 40.0, 16.0], [32.0, 46.0, 46.0, 32.0]], [[23.65, 28.0, 1.9, 3.1], [32.35, 28.0, 1.9, 3.1]], "#2e2e33"),
    ("scout", 19.0, &[[29.5, 12.25, 44.25, 27.0], [11.75, 29.0, 26.5, 43.75]], [[22.75, 25.75, 1.5, 2.5], [32.25, 26.5, 1.5, 2.5]], "#4f7f6b"),
    ("atlas", 11.75, &[[13.75, 12.5, 42.25, 12.5], [13.75, 28.0, 42.25, 28.0], [13.75, 43.5, 42.25, 43.5]], [[23.75, 28.0, 1.9, 3.1], [32.25, 28.0, 1.9, 3.1]], "#7363a0"),
    ("iris", 8.5, &[[14.5, 33.5, 33.5, 14.5], [22.5, 41.5, 41.5, 22.5]], [[23.5, 26.5, 1.4, 2.4], [32.5, 27.25, 1.4, 2.4]], "#a86f55"),
];

fn cap_json(c: &Capsule) -> String {
    format!("[{},{},{},{},{}]", num(c.a.x), num(c.a.y), num(c.b.x), num(c.b.y), num(c.r))
}

fn s(v: &str) -> String {
    let mut o = String::from("\"");
    for ch in v.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '<' => o.push_str("\\u003c"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn rig_json(r: &Rig) -> String {
    let e = r.eyes;
    format!(
        "{{\"bars\":[{}],\"face\":{},\"thickness\":{},\"eyes\":{{\"cx\":{},\"cy\":{},\"scale\":{},\"contained\":{},\"split\":{},\"pair\":[{},{}]}},\"phase\":{},\"rest\":{},\"clock\":{}}}",
        r.bars.iter().map(cap_json).collect::<Vec<_>>().join(","),
        r.face,
        num(r.thickness),
        num(e.centre.x),
        num(e.centre.y),
        num(e.scale),
        e.contained,
        e.split,
        cap_json(&e.pair[0]),
        cap_json(&e.pair[1]),
        num(r.phase_ms),
        num(r.spec.rest_deg()),
        r.spec.clock_key()
    )
}

fn spec_json(m: &MarkSpec) -> String {
    format!(
        "{{\"family\":{},\"lines\":{},\"angle\":{},\"seed\":{},\"pattern\":{},\"weight\":{},\"swatch\":{},\"describe\":{},\"look\":{}}}",
        s(m.family.name()),
        m.lines,
        num(m.angle),
        m.seed,
        s(m.resolved_pattern().name()),
        s(m.resolved_weight().name()),
        m.swatch_index(),
        s(&m.describe()),
        s(super::spec::look_of(m).name)
    )
}

fn pose_json(p: &Pose) -> String {
    format!(
        "{{\"bars\":[{}],\"eyes\":[{}]}}",
        p.bars.iter().map(cap_json).collect::<Vec<_>>().join(","),
        p.eyes.iter().map(cap_json).collect::<Vec<_>>().join(",")
    )
}

/// The rigs the gallery's motion is checked against (exact JSON numbers are rounded to 0.01).
fn motion_json() -> String {
    format!(
        "{{\"loop_ms\":{},\"blend_ms\":{},\"think_amp\":{},\"think_amp_max\":{},\"think_look\":{},\"think_tilt\":{},\"swing_deg\":{},\"sweep\":{},\"round\":{},\"retract_to\":{},\"retract_down\":{},\"dash_w\":{},\"dash_h\":{},\"eye_min\":{},\"read_tilt\":{},\"read_short\":{},\"read_amp\":{},\"read_down\":{},\"write_tilt\":{},\"write_len\":{},\"write_amp\":{},\"write_up\":{},\"write_look\":{},\"write_track\":{},\"wait_open\":{},\"wait_part\":{},\"wait_short\":{},\"err_tilt\":{},\"err_sag\":{},\"err_short\":{},\"err_slip\":{},\"err_drop\":{},\"err_down\":{},\"err_up\":{},\"err_deg\":{},\"done_len\":{},\"done_gap\":{},\"done_line\":{},\"done_lid\":{},\"blink_min_px\":{},\"min_px\":{},{}}}",
        num(LOOP_MS),
        num(BLEND_MS),
        num(k::THINK_AMP),
        num(k::THINK_AMP_MAX),
        num(k::THINK_LOOK),
        num(k::THINK_TILT),
        num(k::SWING_DEG),
        num(k::SWEEP),
        num(k::ROUND),
        num(k::RETRACT_TO),
        num(k::RETRACT_DOWN),
        num(k::DASH_W),
        num(k::DASH_H),
        num(k::EYE_MIN),
        num(k::READ_TILT),
        num(k::READ_SHORT),
        num(k::READ_AMP),
        num(k::READ_DOWN),
        num(k::WRITE_TILT),
        num(k::WRITE_LEN),
        num(k::WRITE_AMP),
        num(k::WRITE_UP),
        num(k::WRITE_LOOK),
        num(k::WRITE_TRACK),
        num(k::WAIT_OPEN),
        num(k::WAIT_PART),
        num(k::WAIT_SHORT),
        num(k::ERR_TILT),
        num(k::ERR_SAG),
        num(k::ERR_SHORT),
        num(k::ERR_SLIP),
        num(k::ERR_DROP),
        num(k::ERR_DOWN),
        num(k::ERR_UP),
        num(k::ERR_DEG),
        num(k::DONE_LEN),
        num(k::DONE_GAP),
        num(k::DONE_LINE),
        num(k::DONE_LID),
        num(super::paint::BLINK_MIN_PX),
        num(super::paint::MIN_PX),
        State::ALL
            .iter()
            .filter(|st| st.animates())
            .map(|st| format!("\"still_{}\":{}", st.name(), num(still_t(*st))))
            .collect::<Vec<_>>()
            .join(",")
    )
}

pub fn gallery_data() -> String {
    let ps = presets();
    let taken: Vec<MarkSpec> = ps.iter().map(|p| p.spec).collect();
    #[allow(clippy::inconsistent_digit_grouping)] // a date seed: yyyy_mm_dd
    let gen = team(PILOTS.len(), 2026_11_05, &taken);
    let mut o = String::from("{\n\"version\":2,\n");
    o.push_str(&format!("\"motion\":{},\n", motion_json()));
    o.push_str("\"palette\":[");
    o.push_str(
        &PALETTE
            .iter()
            .map(|w| format!("{{\"name\":{},\"light\":{},\"dark\":{},\"fill\":{}}}", s(w.name), s(&hex(w.ink_light)), s(&hex(w.ink_dark)), s(&hex(w.fill))))
            .collect::<Vec<_>>()
            .join(","),
    );
    o.push_str("],\n\"presets\":[\n");
    o.push_str(
        &ps.iter()
            .map(|p| format!("{{\"id\":{},\"name\":{},\"spec\":{},\"rig\":{}}}", s(p.id), s(p.name), spec_json(&p.spec), rig_json(&p.spec.rig())))
            .collect::<Vec<_>>()
            .join(",\n"),
    );
    o.push_str("\n],\n\"pilots\":[\n");
    o.push_str(
        &gen.iter()
            .zip(PILOTS)
            .enumerate()
            .map(|(i, (m, name))| {
                format!("{{\"name\":{},\"state\":{},\"spec\":{},\"rig\":{}}}", s(name), s(State::ALL[i % State::ALL.len()].name()), spec_json(m), rig_json(&m.rig()))
            })
            .collect::<Vec<_>>()
            .join(",\n"),
    );
    o.push_str("\n],\n\"people\":[\n");
    o.push_str(
        &PEOPLE
            .iter()
            .map(|(id, name, picked)| {
                let a = Avatar::person(id, name);
                let a = match picked {
                    Some(sw) => a.with_swatch(*sw),
                    None => a,
                };
                format!("{{\"name\":{},\"initials\":{},\"swatch\":{}}}", s(name), s(&a.initials), a.swatch)
            })
            .collect::<Vec<_>>()
            .join(",\n"),
    );
    o.push_str("\n],\n\"workspaces\":[\n");
    o.push_str(
        &gallery_workspaces()
            .iter()
            .map(|(name, l)| {
                let body = match &l.content {
                    // A workspace tile draws its own stripes, never the Pilot face (#347).
                    LogoContent::Mark(m) => format!(
                        "\"kind\":\"mark\",\"spec\":{},\"bars\":[{}]",
                        spec_json(m),
                        super::spec::tile_bars(m).iter().map(cap_json).collect::<Vec<_>>().join(",")
                    ),
                    LogoContent::Letter(c) => format!("\"kind\":\"letter\",\"letter\":{}", s(c)),
                    LogoContent::Image => "\"kind\":\"image\"".into(),
                };
                format!("{{\"name\":{},\"swatch\":{},{body}}}", s(name), l.swatch)
            })
            .collect::<Vec<_>>()
            .join(",\n"),
    );
    o.push_str("\n],\n\"traced\":[\n");
    o.push_str(
        &TRACED
            .iter()
            .map(|(id, t, bars, eyes, c)| {
                format!(
                    "{{\"id\":{},\"t\":{},\"colour\":{},\"bars\":[{}],\"eyes\":[{}]}}",
                    s(id),
                    num(*t),
                    s(c),
                    bars.iter().map(|b| format!("[{},{},{},{}]", num(b[0]), num(b[1]), num(b[2]), num(b[3]))).collect::<Vec<_>>().join(","),
                    eyes.iter().map(|b| format!("[{},{},{},{}]", num(b[0]), num(b[1]), num(b[2]), num(b[3]))).collect::<Vec<_>>().join(",")
                )
            })
            .collect::<Vec<_>>()
            .join(",\n"),
    );
    // Parity samples: Rust poses the page recomputes from the rounded rigs and compares.
    o.push_str("\n],\n\"checks\":[\n");
    let mut checks = Vec::new();
    for (ri, spec) in taken.iter().chain(gen.iter().take(4)).enumerate() {
        // Rebuild the rig from the rounded numbers the page sees, so the check measures the motion.
        let rig = rounded(&spec.rig());
        for st in State::ALL {
            for (j, t) in [0.0f32, 137.0, 450.0, 811.0].into_iter().enumerate() {
                let reduced = st == State::Working && j == 3;
                checks.push(format!(
                    "{{\"rig\":{ri},\"state\":{},\"t\":{},\"reduced\":{reduced},\"pose\":{}}}",
                    s(st.name()),
                    num(t),
                    pose_json(&pose_base(&rig, st, t, reduced))
                ));
            }
        }
    }
    o.push_str(&checks.join(",\n"));
    o.push_str("\n]\n}");
    o
}

/// A rig with every number rounded the way the JSON writes it.
fn rounded(r: &Rig) -> Rig {
    let q = |v: f32| num(v).parse::<f32>().unwrap();
    let qc = |c: &Capsule| Capsule::new(super::geom::p(q(c.a.x), q(c.a.y)), super::geom::p(q(c.b.x), q(c.b.y)), q(c.r));
    let mut o = r.clone();
    o.bars = r.bars.iter().map(qc).collect();
    o.thickness = q(r.bars[r.face].r) * 2.0;
    o.eyes.centre = super::geom::p(q(r.eyes.centre.x), q(r.eyes.centre.y));
    o.eyes.pair = r.eyes.pair.map(|c| qc(&c));
    o.eyes.scale = q(r.eyes.scale);
    o.phase_ms = q(r.phase_ms);
    o
}

pub fn motion_file() -> String {
    format!(
        r#"{{
 "version": 2,
 "about": "Pilot mark motion, parametric (docs/redesign/MARKS.md 4). Generated by native/kit/src/marks/export.rs from marks/states.rs; do not edit by hand.",
 "units": "48 unit mark box (1 unit = 1 px at 48 px); E = the rig's eye scale; t = loop position 0..1 after adding the mark's phase",
 "constants": {motion},
 "states": {{
  "idle": {{"caption": "{idle}", "bars": "rest pose", "eyes": "the rest pair of eye capsules"}},
  "thinking": {{"caption": "{thinking}", "bars": "bar i slides along its own axis by A sin(2 pi t - 2 pi i / n), A = min(think_amp x longest bar, think_amp_max); then the whole mark turns think_tilt degrees about (24, 24)", "eyes": "raised think_look x E, length x 0.92, riding the face bar's slide when they sit inside it; they turn with the mark"}},
  "searching": {{"caption": "{searching}", "bars": "the whole mark turns swing_deg sin(2 pi t) degrees about (24, 24)", "eyes": "round, diameter round x E x own width share; each eye's rest centre turns with the mark and moves sweep x E cos(2 pi t) in screen x"}},
  "reading": {{"caption": "{reading}", "bars": "the outer bars keep read_short of their length from the tail (end a); the face bar slides along its own axis by read_amp x E x (f - 0.5), f = up_down(t, read_down): forward over read_down of the loop, back over the rest, smoothstep each way; then the whole mark turns read_tilt degrees about (24, 24) (level)", "eyes": "the pair slides along the face bar from its tail end (every eye end on the bar's straight run) to its head end by f, riding the bar's slide; they turn with the mark"}},
  "writing": {{"caption": "{writing}", "bars": "the bottom bar becomes a stroke write_len of its length, moved write_amp x E / 2 toward its head; its tail end (a) grows write_amp x E x up_down(t, write_up) further and eases back, the head stays; then the whole mark turns write_tilt degrees about (24, 24) (upright)", "eyes": "the rest pair moved down the face bar toward its tail by write_look x E plus write_track of the stroke's growth, never off the bar's straight run; they turn with the mark"}},
  "working": {{"caption": "{working}", "bars": "bar i (top first) scales its tip-to-tip length by r(t - i / n), its head (end b) held: 1 to retract_to over retract_down of the loop, back over the rest, smoothstep each way; never below twice its thickness, and the face bar keeps every dash on it", "eyes": "dashes dash_w x E by dash_h x E at each eye's rest centre"}},
  "waiting": {{"caption": "{waiting}", "bars": "the face bar holds; each outer bar keeps wait_short of its length and moves along the stack normal, away from the face bar, until the gap between them is its own thickness x (wait_open - wait_part x (1 + cos(2 pi t)) / 2)", "eyes": "round eyes at their rest centres"}},
  "error": {{"caption": "{error}", "bars": "the face bar holds; each outer bar keeps err_short of its length and slides err_slip x E along its own axis, toward its head on the lower side and its tail on the upper; then the whole mark turns err_tilt degrees about (24, 24) plus err_sag x f, f landing over err_down of the loop and lifting over err_up", "eyes": "each eye tipped err_deg degrees inward, length x 0.7, dropped err_drop x E; they turn with the mark"}},
  "done": {{"caption": "{done}", "bars": "still: every bar draws in to done_len of the face bar's length (never under twice its thickness, never longer than itself), and each outer bar tucks along the stack normal until done_gap units part it from the bar inside it", "eyes": "shut: each eye a line along the face bar, done_line of its own length and done_lid x E thick (at least eye_min), the pair centred on the face bar's centre"}}
 }},
 "reduced_motion": "each mode holds its own frozen frame (the still_<mode> loop positions): idle rests, thinking's slices drifted apart, searching swung to swing_deg, reading's eyes at the start of the line, writing's stroke grown, working's slices at three lengths (a stepped edge), waiting's stack fully open, error tipped over with its sag held, done closed into one block; the eyes keep each mode's look",
 "transition": "a state change blends the two poses over blend_ms with smoothstep; the whole-mark turn blends as a turn (each pose turned upright by its face bar's turn, the two blended, then turned by the eased angle)",
 "presets": [{presets}]
}}
"#,
        motion = motion_json(),
        idle = State::Idle.caption(),
        thinking = State::Thinking.caption(),
        searching = State::Searching.caption(),
        reading = State::Reading.caption(),
        writing = State::Writing.caption(),
        working = State::Working.caption(),
        waiting = State::Waiting.caption(),
        error = State::Error.caption(),
        done = State::Done.caption(),
        presets = presets().iter().map(|p| format!("\n  {{\"id\": {}, \"spec\": {}}}", s(p.id), spec_json(&p.spec))).collect::<Vec<_>>().join(",") + "\n ",
    )
}

/// Every generated file and its contents.
pub fn files() -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    for p in presets() {
        let r = p.spec.rig();
        let w = p.spec.swatch();
        let comment = format!(
            "Pilot mark: {} ({}). Generated by native/kit/src/marks (MARKS.md); do not edit by hand. Ink is currentColor with the light colour {} as fallback (dark {}). Eyes are mask holes. Box: 56 units = the 48 unit mark plus 4 each side.",
            p.id,
            p.spec.describe(),
            hex(w.ink_light),
            hex(w.ink_dark)
        );
        let svg = mark_file(&pose_base(&r, State::Idle, 0.0, true), p.id, w.ink_light, &comment, true);
        out.push((p.id, svg));
    }
    let (name, naid) = &gallery_workspaces()[0];
    out.push((
        "workspace-logo",
        logo_file(naid, "naid", &format!("Workspace logo ({name}), generated by native/kit/src/marks (MARKS.md 3.3): a graphite tile with a white mark. Fixed colours: it is a logo.")),
    ));
    out.push(("motion", motion_file()));
    out
}

fn path_of(name: &str) -> PathBuf {
    assets().join(if name == "motion" { "motion.json".to_string() } else { format!("{name}.svg") })
}

const DATA_START: &str = "<script id=\"marks-data\" type=\"application/json\">";
const DATA_END: &str = "</script><!-- /marks-data -->";

fn gallery_with_data(page: &str) -> Option<String> {
    let a = page.find(DATA_START)? + DATA_START.len();
    let b = page[a..].find(DATA_END)? + a;
    Some(format!("{}\n{}\n{}", &page[..a], gallery_data(), &page[b..]))
}

#[test]
#[ignore = "writes assets/marks; run after changing the generator"]
fn write_assets() {
    for (name, body) in files() {
        std::fs::write(path_of(name), body).unwrap();
    }
    let g = assets().join("gallery.html");
    let page = std::fs::read_to_string(&g).expect("gallery.html");
    std::fs::write(&g, gallery_with_data(&page).expect("gallery data markers")).unwrap();
}

#[test]
fn committed_assets_are_current() {
    let norm = |s: String| s.replace("\r\n", "\n");
    for (name, body) in files() {
        let on_disk = norm(std::fs::read_to_string(path_of(name)).unwrap_or_default());
        assert!(on_disk == body, "assets/marks/{name} is stale: run the ignored write_assets test");
    }
    let page = norm(std::fs::read_to_string(assets().join("gallery.html")).unwrap_or_default());
    assert_eq!(gallery_with_data(&page).as_deref(), Some(page.as_str()), "gallery.html data is stale: run write_assets");
}

#[test]
fn data_mentions_every_preset_and_no_middle_dot() {
    let d = gallery_data();
    for p in presets() {
        assert!(d.contains(&format!("\"id\":\"{}\"", p.id)));
    }
    for (_, body) in files() {
        assert!(!body.contains('\u{b7}'));
    }
    assert!(!d.contains('\u{b7}'));
}
