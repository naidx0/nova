//! The list of who answers, for somebody with six providers and eighty models of them.

use serde_json::{Value, json};
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use crate::tests::Screen;

/// What of each: the name of its program, the ends of its models.
const SIX: [(&str, &str, &str, &[&str]); 6] = [
    ("claude", "Claude Code", "", &["Opus 5.6", "Fable 5.2", "Sonnet 5.6", "Haiku 5.5", "Opus 5.5", "Sonnet 5.5"]),
    (
        "codex",
        "Codex",
        "GPT-6",
        &[" Luna", ".1 Terra", ".2 Sol", ".3 Astra", ".3 Astra Mini", ".2 Sol Mini", ".1 Sol", ".1 Luna"],
    ),
    ("antigravity", "Antigravity", "Gemini 4 ", &["Neon", "Argon", "Carbon", "Xenon", "Helium", "Radon"]),
    ("grok", "Grok Build", "Grok ", &["4.7", "4.7 Fast", "4.6", "4.6 Fast", "4.5", "Code 2"]),
    (
        "omp",
        "OMP",
        "",
        &[
            "Llama 5 Scout",
            "Llama 5 Maverick",
            "Qwen 4 Coder",
            "Qwen 4 Max",
            "Qwen 4 Small",
            "Kimi K3",
            "Kimi K3 Fast",
            "GLM 5",
            "GLM 5 Air",
            "DeepSeek V4",
            "DeepSeek R3",
            "Mistral Large 4",
            "Mistral Small 4",
            "Codestral 3",
            "Devstral 2",
            "Nova Pro 2",
            "Nova Lite 2",
            "Command R4",
            "Jamba 3",
            "Phi 6",
            "Gemma 5",
            "Granite 5",
            "MiniMax M3",
            "Step 4",
            "Hermes 5",
            "Yi 3",
            "Nemotron 5",
            "Olmo 4",
            "Seed 3",
            "Ernie 6",
            "Hunyuan 3",
            "Falcon 4",
            "Solar 3",
            "Exaone 5",
            "Palmyra 6",
            "Sonar 3",
            "Reka 3",
            "Arcee 2",
            "Inkling 2",
            "Mercury 3",
        ],
    ),
    (
        "devin",
        "Devin",
        "SWE-",
        &[
            "2",
            "2 Flash",
            "2 Long",
            "1.9",
            "1.9 Flash",
            "1.8",
            "1.8 Flash",
            "1.7",
            "1.7 Flash",
            "1.6",
            "1.6 Flash",
            "1.5",
            "1.5 Flash",
            "1",
        ],
    ),
];
/// In the middle of the last one.
const FAR: &str = "SWE-1.9 Flash";
pub const SIZES: [(f32, f32); 3] = [(1440.0, 900.0), (860.0, 700.0), (480.0, 900.0)];

fn agents(change: impl Fn(&mut Value)) -> Value {
    let one = |(name, label, starts, models): (&str, &str, &str, &[&str])| {
        let models: Vec<_> = models
            .iter()
            .map(|it| json!({"name": format!("{starts}{it}"), "efforts": ["low", "medium", "high", "xhigh"]}))
            .collect();
        let mut it = json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true, "models": models,
            "accounts": matches!(name, "claude" | "codex")});
        change(&mut it);
        it
    };
    SIX.map(one).into()
}

pub fn screen(change: impl Fn(&mut Value)) -> Screen {
    let agents = agents(change);
    assert_eq!(SIX.iter().map(|it| it.3.len()).sum::<usize>(), 80);
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("agents.json"), agents.to_string()).unwrap();
    });
    s.until("who is here", |s| {
        s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 5 && all.iter().all(|it| !it.silent()))
    });
    // Three of them have answered before.
    s.window.nova.act(|d| d.begin_with(0, "claude"));
    for name in ["Kimi K3", "GPT-6.2 Sol", "Opus 5.6"] {
        s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
        s.run(300.0);
        let thing = s.window.nova.here().unwrap();
        s.window.nova.act(|d| {
            d.choose_model(thing);
            let at = d.choosing().unwrap().all.iter().position(|it| it.name == name).unwrap();
            d.take_model(at);
            d.close_models();
        });
        s.say(&format!("say {name}"));
        s.until("its session", |s| s.window.nova.desk.thing(thing).is_some());
        // Not only that nobody works: it may not have begun.
        let over = |it: &nova_model::Thing| matches!(it.mark, nova_model::Mark::Fresh | nova_model::Mark::Seen);
        s.until("its answer", |s| s.window.nova.desk.thing(thing).is_some_and(over));
    }
    s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(500.0);
    s
}

/// The words of this one as they lie in the list, when all of it is in sight.
fn in_sight(s: &mut Screen, what: &str, says: &str) -> Option<NodeId> {
    let it = s.all(what).into_iter().find(|it| s.window.ui.text_content(*it).starts_with(says))?;
    let ([_, y, _, h], [_, top, _, high]) = (s.rect(it), s.rect(s.one(".models-all")));
    let sees = |top: f32, high: f32| h > 0.0 && y >= top - 0.5 && y + h <= top + high + 0.5;
    // What a provider offers scrolls in its own part of the list.
    let its = s.window.ui.closest(it, ".models-its").map(|its| s.rect(its));
    (sees(top, high) && its.is_none_or(|[_, top, _, high]| sees(top, high))).then_some(it)
}

/// From the open box to a model of the last provider, as with a pointer: presses, turns of the wheel, and how long Nova takes
/// for that until nothing moves any more.
fn walks(s: &mut Screen) -> (usize, usize, f64) {
    let began = s.now;
    s.press(".model");
    s.run(400.0);
    let (mut presses, mut turns) = (1, 0);
    let mut opened = false;
    let mut did = vec![];
    loop {
        let open = s.each(".models-provider.open");
        let its = s.all(".models-its").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
        did.push(format!("{} open {open:?} its {its:?} here {:?}", s.now, s.window.nova.here()));
        assert!(
            !s.all(".models-all").is_empty(),
            "the list went away after {presses} presses and {turns} turns: {did:#?}"
        );
        if let Some(it) = in_sight(s, ".model-one", FAR) {
            s.press_with(it, PointerButton::Primary);
            return (presses + 1, turns, s.now - began);
        }
        let line = if opened { None } else { in_sight(s, ".models-provider", "Devin") };
        // What waits under a line of its own is the last of them.
        let more = || s.all(".models-more").last().map(|it| s.window.ui.text_content(*it)).unwrap_or_default();
        let more = if opened || line.is_some() { None } else { Some(more()) };
        let more = more.filter(|it| !it.is_empty()).and_then(|it| {
            let last = *s.all(".models-more").last().unwrap();
            in_sight(s, ".models-more", &it).filter(|it| *it == last)
        });
        if let Some(it) = line.or(more) {
            did.push(format!("presses {} at {:?}", s.window.ui.text_content(it), s.rect(it)));
            s.press_with(it, PointerButton::Primary);
            (presses, opened) = (presses + 1, true);
            s.run(400.0);
        } else {
            s.wheel(if opened && !s.all(".models-its").is_empty() { ".models-its" } else { ".models-all" }, 100.0);
            turns += 1;
            assert!(turns < 60, "never there: {}", s.says(".models"));
        }
    }
}

/// What there is to say of three of them: signed out, a newer one is there, which is nothing for here, and a model that goes.
fn states(it: &mut Value) {
    match it["name"].as_str() {
        Some("grok") => it["signed_in"] = json!(false),
        Some("antigravity") => it["newer"] = json!("1.2.0"),
        Some("codex") => {
            // 23 December 2127.
            it["retires"] = json!([{"model": "GPT-6.1 Terra", "label": "GPT-6.1 Terra", "at": 4_985_236_800_000_i64, "then": "GPT-6.2 Sol"}]);
        }
        _ => {}
    }
}

#[test]
fn all_six_providers_are_seen_at_once_in_every_window() {
    let mut s = screen(states);
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        s.press(".model");
        s.run(500.0);
        let [x, y, w, h] = s.rect(s.one(".models"));
        assert!(x >= 0.0 && y >= 0.0 && x + w <= wide && y + h <= high, "{wide}: the sheet is at {x} {y} {w} {h}");
        let lines = s.each(".models-provider");
        assert_eq!(lines.len(), 6, "{wide}: {lines:?}");
        for (_, label, _, _) in SIX {
            assert!(in_sight(&mut s, ".models-provider", label).is_some(), "{wide}: {label} has to be looked for");
        }
        // It works, so that there is a newer one is nothing for here. That Nova needs one nobody can say.
        assert_eq!(lines[2], format!("{}{}", SIX[2].1, SIX[2].3.len()), "{wide}: its name and how many it offers");
        assert!(lines[3].contains("not signed in") && lines[3].contains("Sign in"), "{wide}: {}", lines[3]);
        assert!(!s.says(".models").to_lowercase().contains("older"), "{wide}");
        // What was used last stands on top.
        let last = s.each(".models-all .model-one");
        assert!(last[0].starts_with("Opus 5.6") && last[1..3] == ["GPT-6.2 Sol", "Kimi K3"], "{wide}: {last:?}");
        // The last one opens in its place, and still all six are seen. The others make room as it unrolls, and not at once.
        let first = s.all(".models-provider")[0];
        let mut stood = vec![s.rect(first)[1]];
        s.tap(".models-part:last-child .models-opens");
        for _ in 0..30 {
            s.frame();
            stood.push(s.rect(first)[1]);
        }
        let all = (stood[0] - stood[30]).abs();
        assert!(
            all < 8.0 || stood.windows(2).all(|two| (two[0] - two[1]).abs() < all * 0.7),
            "{wide}: they jump: {stood:?}"
        );
        s.run(100.0);
        assert!(s.each(".models-its .model-one").iter().any(|it| it.starts_with(FAR)), "{wide}: {}", s.says(".models"));
        assert!(
            in_sight(&mut s, ".models-its .model-one", "SWE-2 Flash").is_some(),
            "{wide}: what it offers is hidden"
        );
        // What does not fit scrolls, down to the last of them.
        let [_, top, _, high_its] = s.rect(s.one(".models-its"));
        assert!(
            top + high_its <= y + h,
            "{wide}: what it offers ends at {} and the sheet at {}",
            top + high_its,
            y + h
        );
        for _ in 0..12 {
            s.wheel(".models-its", 100.0);
        }
        s.run(300.0);
        let last = *s.all(".models-its .model-one").last().unwrap();
        assert!(s.window.ui.text_content(last).starts_with("SWE-1"));
        let ([_, ly, _, lh], [_, ty, _, th]) = (s.rect(last), s.rect(s.one(".models-its")));
        assert!(ly + lh <= ty + th + 0.5, "{wide}: the last model cannot be reached");
        // A low window has no room for that and what one of them offers. Then the list scrolls.
        for (_, label, _, _) in SIX.iter().filter(|_| high >= 900.0) {
            assert!(in_sight(&mut s, ".models-provider", label).is_some(), "{wide}: {label} went out of sight");
        }
        let [_, y, _, h] = s.rect(s.one(".models .slider"));
        assert!(y + h <= high - 8.0, "{wide}: the effort is out of sight");
        // While one types it stands as it stood.
        let (sheet, field) = (s.rect(s.one(".models")), s.rect(s.one(".models-field")));
        s.types("flash");
        s.run(300.0);
        let flash = s.each(".models-its .model-one");
        assert!(flash.len() == 6 && flash.iter().all(|it| it.contains("lash")), "{wide}: {flash:?}");
        assert_eq!((s.rect(s.one(".models")), s.rect(s.one(".models-field"))), (sheet, field), "{wide}: it moves");
        for _ in 0..5 {
            s.backspace();
        }
        s.run(500.0);
        s.window.nova.act(|d| d.open_provider(1));
        s.run(500.0);
        assert!(
            s.says(".models-its").contains("retires 23 December, then GPT-6.2 Sol"),
            "{wide}: {}",
            s.says(".models")
        );
        // Enter never takes one that goes as long as another fits.
        s.types("gpt");
        s.run(300.0);
        let on = s.each(".models-all .row.on");
        assert!(on.len() == 1 && on[0].starts_with("GPT") && !on[0].contains("retires"), "{wide}: {on:?}");
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

#[test]
fn a_model_that_is_gone_is_changed_for_the_next_one_with_one_press() {
    let mut s = screen(|it| {
        if it["name"] == "codex" {
            it["retires"] =
                json!([{"model": "GPT-6 Luna", "label": "GPT-6 Luna", "at": 43_200_000, "then": "GPT-6.2 Sol"}]);
        }
    });
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        d.choose_model(thing);
        let at = d.choosing().unwrap().all.iter().position(|it| it.name == "GPT-6 Luna").unwrap();
        d.take_model(at);
        d.close_models();
    });
    s.run(500.0);
    let line = ".pane.on [data-does=\"next\"]";
    assert!(s.says(".pane.on .talk-held").contains("GPT-6 Luna retired on 1 January"), "{}", s.says(".pane.on"));
    for (ground, look) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", ground));
        s.shots(&format!("retired-{look}"), &SIZES, 400.0);
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    s.press(line);
    s.run(500.0);
    assert!(s.says(".pane.on .model").contains("GPT-6.2 Sol"), "{}", s.says(".pane.on .model"));
    assert!(s.all(line).is_empty(), "nothing is left to change");
}

/// Sixty pictures a second, in a folder: `ffmpeg` makes the film, as slow as one wants.
#[test]
#[ignore = "a film"]
fn film_of_the_models() {
    let mut s = screen(states);
    s.window.ui.set_viewport(860.0, 700.0, 1.0);
    s.run(400.0);
    let mut n = 0;
    let mut rolls = |s: &mut Screen, many: usize| {
        for _ in 0..many {
            // What moves is drawn anew, and not kept from the picture before.
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 60.0);
            s.shot(&format!("film-{n:03}"));
            n += 1;
        }
    };
    rolls(&mut s, 5);
    // No picture is lost between the press and the first one.
    s.tap(".model");
    rolls(&mut s, 30);
    s.tap(".models-part:last-child .models-opens");
    rolls(&mut s, 30);
    s.types("gpt");
    rolls(&mut s, 30);
    s.key(Key::Escape, Modifiers::default());
    rolls(&mut s, 20);
}

#[test]
#[ignore = "pictures and a count"]
fn pictures_of_six_providers_and_eighty_models() {
    let mut s = screen(states);
    for (ground, look) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", ground));
        for (wide, high) in SIZES {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.press(".model");
            s.run(500.0);
            s.shot(&format!("models-{look}-{wide}-open"));
            s.types("gpt");
            s.run(400.0);
            s.shot(&format!("models-{look}-{wide}-find"));
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
        }
    }
    let mut walked = String::new();
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        eprintln!("{wide} by {high}, tab {:?}", s.window.nova.here());
        let (presses, turns, ms) = walks(&mut s);
        walked += &format!("to {FAR} at {wide} by {high}: {presses} presses, {turns} turns of the wheel, {ms:.0} ms\n");
        if !s.all(".models").is_empty() {
            s.key(Key::Escape, Modifiers::default());
        }
        s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
        s.run(400.0);
        s.window.nova.act(|d| d.begin_with(0, "claude"));
    }
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        std::fs::write(std::path::Path::new(&folder).join("models-walk.txt"), walked).unwrap();
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_how_a_session_begins() {
    let mut s = screen(states);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.window.nova.act(|d| _ = d.set("frame", "gray"));
    s.run(500.0);
    s.shot("begins");
    s.press(".pane.on .model");
    s.run(600.0);
    s.shot("begins-open");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.say("say The price changed from three to four.");
    s.until("an answer", |s| s.says(".pane.on .answer").contains("price") && s.window.nova.desk.running().is_empty());
    s.press(".pane.on .with-plus");
    s.run(400.0);
    s.shot("beside-plus");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.press(".pane.on [aria-label=More]");
    s.run(400.0);
    s.shot("beside-more");
    s.choose("New session beside");
    s.run(900.0);
    s.shot("beside");
}

/// Who answers is the one thing to choose. It stands in the box with the sign of its agent, the one that was used last, and
/// Enter alone begins with it. The list has the agents as its groups.
#[test]
fn a_session_begins_with_its_model_and_nothing_else_to_choose() {
    let mut s = screen(states);
    assert_eq!(s.each(".pane.on .kind"), ["Page", "Terminal", "Canvas", "Project"]);
    assert_eq!(s.says(".pane.on .box .model-name"), "Opus 5.6");
    assert_eq!(s.all(".pane.on .box .model .model-sign").len(), 1);
    // The arrow stands 6 beside the last word.
    let (word, arrow) = (s.one(".pane.on .model .effort"), s.one(".pane.on .model .model-opens"));
    let (word, arrow) = (s.rect(word), s.rect(arrow));
    assert!((arrow[0] - (word[0] + word[2] - 14.0) - 6.0).abs() < 0.6, "{word:?} {arrow:?}");
    s.press(".pane.on .box .model");
    s.run(500.0);
    assert_eq!(s.each(".models-provider b"), SIX.map(|it| it.1));
    assert_eq!(s.all(".models-provider .models-mark").len(), 6);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.press(".pane.on textarea");
    s.say("say Hello");
    s.until("an answer", |s| s.says(".pane.on .answer").contains("Hello"));
    assert_eq!(s.says(".pane.on .box .model-name"), "Opus 5.6");
    assert!(s.all(".pane.on .box .model-sign").is_empty(), "it was chosen");
}

fn takes(s: &mut Screen, name: &str) {
    let all = s.all(".models-all .model-one");
    let it = all.into_iter().find(|it| s.window.ui.text_content(*it) == name).unwrap();
    s.press_with(it, PointerButton::Primary);
    s.run(400.0);
}

fn new_chat(s: &mut Screen) -> String {
    s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(400.0);
    s.says(".pane.on .box .model-name")
}

/// Another model in this chat is for this chat. One press on its line, and new ones begin with it.
#[test]
fn a_model_is_for_its_chat_until_one_press_makes_it_the_one_of_new_chats() {
    let mut s = screen(states);
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.window.nova.act(|d| d.begin_with(0, "claude"));
        assert_eq!(new_chat(&mut s), "Opus 5.6");
        s.press(".pane.on .box .model");
        s.run(500.0);
        assert!(s.all(".models-new").is_empty(), "{wide}: they begin with it already");
        takes(&mut s, "GPT-6.2 Sol");
        assert_eq!(s.each(".models-new"), ["Use for new chats"], "{wide}");
        // It stands on the line of its model, whose name stays whole beside it.
        let (press, name) = (s.one(".models-new"), s.one(".model-row:has(.models-new) .models-name"));
        assert_eq!(s.window.ui.text_content(name), "GPT-6.2 Sol");
        let ([x, _, w, _], [left, _, long, _]) = (s.rect(press), s.rect(name));
        let list = s.rect(s.one(".models-all"));
        assert!(left + long <= x && x + w <= list[0] + list[2] + 0.5, "{wide}: {left} {long}, {x} {w} in {list:?}");
        assert!(s.window.ui.scroll_size(name).w <= s.window.ui.box_size(name).w + 0.5, "{wide}: its name is cut");
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        assert_eq!(new_chat(&mut s), "Opus 5.6", "{wide}: only that chat has the other one");
        s.press(".pane.on .box .model");
        s.run(500.0);
        takes(&mut s, "GPT-6.2 Sol");
        s.press(".models-new");
        s.run(300.0);
        assert!(s.all(".models-new").is_empty() && !s.all(".models").is_empty(), "{wide}: done, and the list stays");
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        assert_eq!(new_chat(&mut s), "GPT-6.2 Sol", "{wide}");
    }
}

/// Two chats beside each other. The box says at once what was chosen in it, the model and how long it thinks, and the other
/// box does not move.
#[test]
fn in_each_half_the_box_says_at_once_what_was_chosen_there_with_all_seven() {
    const SEVEN: [(&str, &str, &str); 7] = [
        ("claude", "Claude Code", "Ash"),
        ("codex", "Codex", "Birch"),
        ("antigravity", "Antigravity", "Cedar"),
        ("grok", "Grok Build", "Elm"),
        ("omp", "OMP", "Fir"),
        ("devin", "Devin", "Hazel"),
        ("opencode", "OpenCode", "Larch"),
    ];
    let all = SEVEN.map(|(name, label, tree)| {
        let models = [1, 2].map(|n| json!({"name": format!("{tree} {n}"), "efforts": ["low", "medium", "high"]}));
        json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true, "models": models})
    });
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("agents.json"), json!(all).to_string()).unwrap();
    });
    s.until("who is here", |s| {
        s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 6 && all.iter().all(|it| !it.silent()))
    });
    s.window.nova.act(|d| d.begin_with(0, "claude"));
    assert_eq!(new_chat(&mut s), "Ash 1");
    s.window.nova.act(|d| d.split(nova_desk::Side::Right)).unwrap();
    s.run(500.0);
    let (here, beside) = (".pane.on .box .model", ".pane:not(.on) .box .model");
    let left = s.says(beside);
    assert!(left.contains("Ash 1"), "{left}");
    for (agent, _, tree) in SEVEN {
        let name = format!("{tree} 2");
        s.press(here);
        s.run(500.0);
        s.types(&name);
        s.run(300.0);
        s.key(Key::Enter, Modifiers::default());
        s.run(400.0);
        assert_eq!(s.says(".pane.on .box .model-name"), name, "{agent}");
        let before = s.says(".pane.on .box .model .effort");
        s.press(here);
        s.run(500.0);
        // It stays when another model is chosen, so it is turned to where it is not yet.
        s.key(if before == "Low" { Key::Right } else { Key::Left }, Modifiers::default());
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        let after = s.says(".pane.on .box .model .effort");
        assert!(!after.is_empty() && after != before, "{agent}: {before}, then {after}");
        assert_eq!(s.says(beside), left, "{agent}: the chat beside it");
    }
    assert_eq!(new_chat(&mut s), "Ash 1", "nobody pressed for new chats");
    // The press in one half is seen at once in the other, where nothing was chosen.
    s.window.nova.act(|d| d.split(nova_desk::Side::Right)).unwrap();
    s.run(500.0);
    assert!(s.says(beside).contains("Ash 1"), "{}", s.says(beside));
    s.press(here);
    s.run(500.0);
    s.types("Birch 2");
    s.run(300.0);
    s.key(Key::Enter, Modifiers::default());
    s.run(400.0);
    assert!(s.says(beside).contains("Ash 1"), "{}", s.says(beside));
    s.press(here);
    s.run(500.0);
    s.press(".models-new");
    s.run(400.0);
    assert!(s.says(beside).contains("Birch 2"), "{}", s.says(beside));
}

/// Its program lists "default" only until another line is the same model. The box and the list then show that one as chosen.
#[test]
fn whoever_has_the_default_sees_the_line_of_that_model() {
    let lists = |data: &std::path::Path, first: &str| {
        let models = [first, "Birch 1"].map(|it| json!({"name": it, "efforts": ["low", "medium", "high"]}));
        let all = json!([{"name": "claude", "label": "Claude Code", "version": "1.0.0", "signed_in": true, "can": {"own_first": true}, "models": models}]);
        std::fs::write(data.join("agents.new"), all.to_string()).unwrap();
        std::fs::rename(data.join("agents.new"), data.join("agents.json")).unwrap();
    };
    let first = |s: &Screen, name: &str| {
        let all = s.window.nova.desk.agents_at(0).unwrap_or_default();
        all.iter().any(|it| it.name == "claude" && it.models.first().is_some_and(|it| it.id == name))
    };
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        lists(data, "default");
    });
    s.until("its list", |s| first(s, "default"));
    s.window.nova.act(|d| d.begin_with(0, "claude"));
    assert_eq!(new_chat(&mut s), "default");
    lists(s.folder(), "Ash 1");
    s.window.nova.act(|d| d.look_again());
    s.until("its other list", |s| first(s, "Ash 1"));
    s.run(400.0);
    assert_eq!(s.says(".pane.on .box .model-name"), "Ash 1");
    assert!(!s.says(".pane.on").contains("Choose another"), "nothing is wrong: {}", s.says(".pane.on"));
    s.press(".pane.on .box .model");
    s.run(500.0);
    assert_eq!(s.each(".model-row.on .models-name"), ["Ash 1"]);
    assert!(s.all(".models-new").is_empty(), "new chats begin with it already");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_model_for_new_chats() {
    let mut s = screen(states);
    for look in ["night", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        for (wide, high) in SIZES {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.press(".pane.on .box .model");
            s.run(500.0);
            takes(&mut s, "GPT-6.2 Sol");
            s.shot(&format!("for-new-{look}-{wide}"));
            s.key(Key::Escape, Modifiers::default());
            s.run(300.0);
            new_chat(&mut s);
        }
        // The plan of my own model is used up: the box says so, and the model stays.
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        let now = s.window.nova.desk.now();
        let used = |percent| {
            let until = Some(now + 3_600_000);
            let spans = vec![nova_model::health::Span { minutes: Some(300), model: String::new(), percent, until }];
            nova_model::health::Used { agent: "claude".into(), at: now, spans, ..Default::default() }
        };
        s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Plans(vec![used(100)])));
        s.run(400.0);
        s.shot(&format!("own-at-its-limit-{look}"));
        s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Plans(vec![used(10)])));
        s.run(300.0);
    }
}
