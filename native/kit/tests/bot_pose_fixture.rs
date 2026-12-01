//! The site's bot motion (`site/src/nova/bots.ts`, `pose`) is the web mirror of
//! `marks::bot_motion::bot_pose`: the site cannot run Rust, so it keeps a TS port. This test pins the
//! port: it samples `bot_pose` over seeds, states and times into `site/tests/fixtures/bot-poses.json`,
//! and `site/tests/bot-pose.test.mjs` asserts bots.ts reproduces every sample. A change to the Rust
//! motion fails here until the fixture is regenerated (`BOT_POSES_UPDATE=1`), and then fails the site
//! test until bots.ts follows.
use nova_kit::marks::bot_motion::{bot_pose, bot_seed, BotState, EyeShape};
use std::{fs, path::PathBuf};

const FIXTURE: &str = "site/tests/fixtures/bot-poses.json";
const TIMES_MS: [f64; 8] = [0.0, 370.0, 1900.0, 4410.0, 6950.0, 7770.0, 12300.0, 31415.0];

fn fixture() -> String {
    let seeds = [0u32, bot_seed("researcher"), bot_seed("scout"), bot_seed("atlas"), 3735928559];
    let state = |s: BotState| match s {
        BotState::Idle => "idle",
        BotState::Thinking => "thinking",
        BotState::Working => "working",
        BotState::Waiting => "waiting",
        BotState::Happy => "happy",
    };
    let eye = |e: EyeShape| match e {
        EyeShape::Pill => "pill",
        EyeShape::Round => "round",
        EyeShape::Happy => "happy",
    };
    let mut rows = Vec::new();
    for seed in seeds {
        for s in BotState::ALL {
            for t in TIMES_MS {
                let p = bot_pose(seed, t, s);
                rows.push(format!(
                    "  {{\"seed\": {seed}, \"state\": \"{}\", \"tMs\": {t}, \"eye\": \"{}\", \"yaw\": {:.9}, \"roll\": {:.9}, \"lift\": {:.9}, \"sx\": {:.9}, \"sy\": {:.9}, \"gx\": {:.9}, \"gy\": {:.9}, \"blink\": {:.9}, \"sqL\": {:.9}, \"sqR\": {:.9}, \"lid\": {:.9}, \"wig\": {:.9}}}",
                    state(s), eye(p.eye), p.yaw, p.roll, p.lift, p.sx, p.sy, p.gx, p.gy, p.blink, p.sq_l, p.sq_r, p.lid, p.wig
                ));
            }
        }
    }
    format!("[\n{}\n]\n", rows.join(",\n"))
}

#[test]
fn the_site_pose_fixture_is_the_rust_motion() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(FIXTURE);
    let want = fixture();
    if std::env::var("BOT_POSES_UPDATE").is_ok() {
        fs::write(&path, &want).unwrap();
    }
    let have = fs::read_to_string(&path).unwrap_or_else(|_| panic!("{FIXTURE} missing: run with BOT_POSES_UPDATE=1"));
    assert!(have == want, "{FIXTURE} is not bot_motion::bot_pose's output: rerun with BOT_POSES_UPDATE=1, then make bots.ts match");
    // The fixture covers every state, and the motion actually moves (a frozen port would pass a frozen fixture).
    for s in ["idle", "thinking", "working", "waiting", "happy"] {
        assert!(have.contains(&format!("\"state\": \"{s}\"")), "no {s} samples");
    }
    let a = bot_pose(0, 370.0, BotState::Idle);
    let b = bot_pose(0, 4410.0, BotState::Idle);
    assert_ne!(a, b, "the sampled motion is not still");
}
