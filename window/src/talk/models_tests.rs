//! The list of who answers, for somebody with six providers and eighty models of them.

use serde_json::{Value, json};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, PointerButton, ScrollPhase};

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

pub fn agents(change: impl Fn(&mut Value)) -> Value {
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
    // The line of the open one covers what is under it.
    let part = s.window.ui.closest(it, ".models-its").and_then(|its| s.window.ui.closest(its, ".models-part"));
    let line = part.map(|part| s.window.ui.children(part)[0]).map(|line| s.rect(line));
    (sees(top, high) && line.is_none_or(|[_, line, _, high]| y >= line + high - 0.5)).then_some(it)
}

/// The same after the list was scrolled as far as it takes.
fn scrolled_to(s: &mut Screen, what: &str, says: &str) -> Option<NodeId> {
    let it = s.all(what).into_iter().find(|it| s.window.ui.text_content(*it).starts_with(says))?;
    s.window.ui.scroll_into_view(it, stencil_ui::ScrollBlock::Nearest);
    s.run(48.0);
    in_sight(s, what, says)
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
        // It is not one of the first four of its provider.
        let more = s.each(".models-more").first().is_some_and(|it| it != "Show fewer");
        let more = if opened && more { in_sight(s, ".models-more", "Show") } else { None };
        if let Some(it) = line.or(more) {
            did.push(format!("presses {} at {:?}", s.window.ui.text_content(it), s.rect(it)));
            s.press_with(it, PointerButton::Primary);
            (presses, opened) = (presses + 1, true);
            s.run(400.0);
        } else {
            s.wheel(".models-all", 100.0);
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
fn all_six_providers_are_a_little_scrolling_away_in_every_window() {
    let mut s = screen(states);
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        s.press(".model");
        s.run(500.0);
        let [x, y, w, h] = s.rect(s.one(".models"));
        assert!(x >= 0.0 && y >= 0.0 && x + w <= wide && y + h <= high, "{wide}: the sheet is at {x} {y} {w} {h}");
        let lines = s.each(".models-provider");
        assert_eq!(lines.len(), 5, "{wide}: {lines:?}");
        for (_, label, _, _) in SIX.iter().filter(|it| it.0 != "grok") {
            // The one of this chat stands open, so there is not room for all six at once: a little scrolling shows them.
            assert!(scrolled_to(&mut s, ".models-provider", label).is_some(), "{wide}: {label} has to be looked for");
        }
        // It works, so that there is a newer one is nothing for here. That Nova needs one nobody can say.
        assert_eq!(lines[2], format!("{}{}", SIX[2].1, SIX[2].3.len()), "{wide}: its name and how many it offers");
        assert!(!lines.iter().any(|it| it.contains("Grok")), "{wide}: nobody is signed in there");
        assert!(!s.says(".models").to_lowercase().contains("older"), "{wide}");
        // What was used last stands on top.
        let last = s.each(".models-all .model-one");
        assert!(last[..3] == ["Opus 5.6", "GPT-6.2 Sol", "Kimi K3"], "{wide}: {last:?}");
        // The last one opens and goes up, so that what it offers is there. The others go as it unrolls, and not at once.
        let first = s.all(".models-provider")[0];
        let mut stood = vec![s.rect(first)[1]];
        let devin = scrolled_to(&mut s, ".models-provider", "Devin").unwrap();
        let devin = s.part(devin, ".models-opens");
        stood[0] = s.rect(first)[1];
        s.press_with(devin, PointerButton::Primary);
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
        assert!(
            in_sight(&mut s, ".models-its .model-one", "SWE-2 Flash").is_some(),
            "{wide}: what it offers is hidden"
        );
        let more = in_sight(&mut s, ".models-more", "Show 10 more");
        s.press_with(more.expect("the way to the others is in sight"), PointerButton::Primary);
        s.run(400.0);
        assert!(s.each(".models-its .model-one").iter().any(|it| it.starts_with(FAR)), "{wide}: {}", s.says(".models"));
        // It is one list: the wheel goes down to the last of them, and the line of the open one stays on top.
        for _ in 0..12 {
            s.wheel(".models-all", 100.0);
        }
        s.run(300.0);
        let last = *s.all(".models-its .model-one").last().unwrap();
        assert_eq!(s.window.ui.text_content(last).trim(), "SWE-1", "{wide}: the last of them is there");
        let ([_, ly, _, lh], [_, ty, _, th]) = (s.rect(last), s.rect(s.one(".models-all")));
        assert!(ly + lh <= ty + th + 0.5, "{wide}: the last model cannot be reached");
        assert!(in_sight(&mut s, ".models-provider", "Devin").is_some(), "{wide}: whose models are these?");
        // And back up to the others.
        for _ in 0..12 {
            s.wheel(".models-all", -100.0);
        }
        s.run(300.0);
        assert!(in_sight(&mut s, ".models-provider", "Claude Code").is_some(), "{wide}");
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
fn the_numbers_and_the_arrows_of_all_providers_stand_in_one_column() {
    let mut s = screen(|_| ());
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        s.press(".model");
        s.run(500.0);
        let rows = s.all(".models-provider");
        assert_eq!(rows.len(), SIX.len(), "{wide}");
        for part in [".models-many", ".arrow"] {
            let ends = |it: &NodeId| {
                let [x, _, w, _] = s.seen(s.part(*it, part));
                x + w
            };
            let ends: Vec<f32> = rows.iter().map(ends).collect();
            assert!(ends.iter().all(|it| (it - ends[0]).abs() < 0.5), "{wide}: {part} ends at {ends:?}");
        }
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
    for look in nova_desk::Ground::ALL.map(nova_desk::Ground::key) {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.shots(&format!("retired-{look}"), &SIZES, 400.0);
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    s.press(line);
    s.run(500.0);
    assert!(s.says(".pane.on .model").contains("GPT-6.2 Sol"), "{}", s.says(".pane.on .model"));
    assert!(s.all(line).is_empty(), "nothing is left to change");
}

/// Forty models of one agent. What one opened is on top, the keys go through all of them without one that hides behind the
/// line of their agent, and to go on in a list never moves the field.
#[test]
fn a_long_list_is_one_that_scrolls_and_says_whose_models_these_are() {
    let mut s = screen(|_| ());
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        s.press(".model");
        s.run(500.0);
        assert_eq!(s.all(".models-its").len(), 1, "{wide}: each of the others is one line");
        let field = s.rect(s.one(".models-field"));
        let omp = scrolled_to(&mut s, ".models-provider", "OMP").unwrap();
        let opens = s.part(omp, ".models-opens");
        s.press_with(opens, PointerButton::Primary);
        s.run(500.0);
        let [_, top, _, room] = s.rect(s.one(".models-all"));
        let line = |s: &mut Screen| s.rect(s.one(".models-provider.open"));
        // Four and the way to the others fit under it, so it stays where it was pressed.
        assert!(in_sight(&mut s, ".models-provider", "OMP").is_some(), "{wide}: whose models are these?");
        assert!(in_sight(&mut s, ".models-its .model-one", "Llama 5 Scout").is_some(), "{wide}");
        assert_eq!((s.all(".models-its .model-one").len(), s.says(".models-more")), (4, "Show 36 more".into()));
        for n in 0..40 {
            s.key(Key::Down, Modifiers::default());
            s.run(32.0);
            if n == 4 {
                assert!(s.window.ui.has_class(s.one(".models-more"), "on"), "{wide}: the keys pass it by");
                s.key(Key::Enter, Modifiers::default());
                s.run(400.0);
            }
            let on = s.one(".model-row.on");
            let ([_, y, _, h], held) = (s.rect(on), line(&mut s));
            assert!(
                y >= held[1] + held[3] - 0.5 && y + h <= top + room + 0.5,
                "{wide}: number {n} at {y} is hidden: the line {held:?}, the list {top} {room}"
            );
        }
        assert!((line(&mut s)[1] - top).abs() < 1.0, "{wide}: its line is on top");
        // The bar of the list has the last 10 of it, and a star keeps 8 from that.
        let star = s.part(s.one(".model-row.on"), ".model-star svg");
        let ([x, _, w, _], star) = (s.rect(s.one(".models-all")), s.rect(star));
        assert!(x + w - star[0] - star[2] >= 18.0, "{wide}: {star:?} in {x} {w}");
        assert_eq!(s.rect(s.one(".models-field")), field, "{wide}: the field moves");
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

/// "We should only show so many models. Maybe four. Just make it obvious." As bright as a name, and the first that comes stands
/// where one pressed.
#[test]
fn decided_an_opened_provider_shows_four_and_the_others_come_where_one_presses() {
    let mut s = screen(|_| ());
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        s.press(".model");
        s.run(500.0);
        let omp = scrolled_to(&mut s, ".models-provider", "OMP").unwrap();
        let opens = s.part(omp, ".models-opens");
        s.press_with(opens, PointerButton::Primary);
        s.run(500.0);
        let few = s.each(".models-its .model-one");
        // The one that was used stands among them, in the order of its provider.
        assert_eq!(few, ["Llama 5 Scout", "Llama 5 Maverick", "Qwen 4 Coder", "Kimi K3"], "{wide}");
        let line = in_sight(&mut s, ".models-more", "Show 36 more").expect("it is in sight");
        let name = s.part(s.all(".models-its .model-row")[0], ".models-name");
        // The line came under the pointer that pressed, and what is under one has white words.
        s.does(InputEvent::PointerLeave);
        s.run(200.0);
        let color = |it| s.window.ui.node(it).style().computed.color(stencil_ui::css::Property::Color);
        assert_eq!(color(line), color(name), "{wide}: as bright as a name");
        let words = s.part(line, ".models-more-says");
        assert!((s.rect(words)[0] - s.rect(name)[0]).abs() < 1.0, "{wide}: its words begin with the names");
        let stood = s.rect(line);
        s.press_with(line, PointerButton::Primary);
        s.run(500.0);
        let all = s.all(".models-its .model-row");
        assert_eq!((all.len(), s.says(".models-more").as_str()), (40, "Show fewer"), "{wide}");
        let first = s.rect(all[4]);
        assert!((first[1] - stood[1]).abs() < 1.0, "{wide}: {first:?}, and one pressed at {stood:?}");
        // The way back is at their end, and stays in sight as they go.
        for _ in 0..14 {
            s.wheel(".models-all", 100.0);
        }
        s.run(300.0);
        let line = in_sight(&mut s, ".models-more", "Show fewer").expect("after the last of them");
        s.press_with(line, PointerButton::Primary);
        s.run(500.0);
        assert_eq!(s.each(".models-its .model-one"), few, "{wide}");
        assert!(in_sight(&mut s, ".models-more", "Show 36 more").is_some(), "{wide}: it went out of sight");
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

/// What a turn of the wheel, a key and a letter cost in a list of forty models of one agent, each picture as a screen of 120
/// a second has it. `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "numbers to look at"]
fn measures_of_a_long_list_of_models() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let mut s = screen(|_| ());
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.window.rate.screen = 120.0;
    s.run(400.0);
    s.press(".model");
    s.run(500.0);
    s.window.nova.act(|d| d.open_provider(4));
    s.run(500.0);
    s.press(".models-more");
    s.run(500.0);
    s.image();
    let mut out = String::new();
    let mut says = |name: &str, mut all: Vec<f64>| {
        all.sort_by(f64::total_cmp);
        let at = |part: f64| all[((all.len() - 1) as f64 * part) as usize];
        out += &format!(
            "{name}: {} pictures, p50 {:.2}, p95 {:.2}, most {:.2} ms\n",
            all.len(),
            at(0.5),
            at(0.95),
            at(1.0)
        );
    };
    let list = s.one(".models-all");
    let (x, y) = s.middle(list);
    let mut all = vec![];
    for n in 0..240 {
        let dy = if n / 60 % 2 == 0 { 14.0 } else { -14.0 };
        s.does(InputEvent::Wheel {
            x,
            y,
            dx: 0.0,
            dy,
            precise: true,
            phase: ScrollPhase::default(),
            momentum: ScrollPhase::default(),
            mods: Modifiers::default(),
        });
        let it = s.moment();
        all.push(it.works + it.draws);
    }
    says("wheel", all);
    let mut all = vec![];
    for n in 0..120 {
        if n % 3 == 0 {
            let (key, mods) = (Key::Down, Modifiers::default());
            s.does(InputEvent::KeyDown { key, mods, repeat: false, physical: stencil_ui::Physical::default() });
        }
        let it = s.moment();
        all.push(it.works + it.draws);
    }
    says("keys", all);
    let mut all = vec![];
    for letter in ["k", "i", "m", "i", " ", "f", "a", "s", "t"] {
        s.does(InputEvent::Text(letter.into()));
        for _ in 0..4 {
            let it = s.moment();
            all.push(it.works + it.draws);
        }
    }
    says("letters", all);
    std::fs::write(folder.join("models-speed.txt"), out).unwrap();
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
    // It opens the last agent, which it scrolls to first.
    let devin = scrolled_to(&mut s, ".models-provider", "Devin").unwrap();
    let devin = s.part(devin, ".models-opens");
    s.press_with(devin, PointerButton::Primary);
    rolls(&mut s, 30);
    s.tap(".models-more");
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
    for look in nova_desk::Ground::ALL.map(nova_desk::Ground::key) {
        s.window.nova.act(|d| _ = d.set("frame", look));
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
    s.choose("New session to the side");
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
    let usable: Vec<_> = SIX.iter().map(|it| it.1).filter(|it| *it != "Grok Build").collect();
    assert_eq!(s.each(".models-provider b"), usable, "nobody is signed in to Grok Build");
    assert_eq!(s.all(".models-provider .models-mark").len(), 5);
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
    let it = all.into_iter().find(|it| {
        let its = s.part(*it, ".models-name");
        s.window.ui.text_content(its) == name
    });
    s.press_with(it.unwrap(), PointerButton::Primary);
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
        assert_eq!(s.each(".models-new"), ["Use for new sessions"], "{wide}");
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

/// As their programs say it: the same model by the short name of one and with a road in front in another.
fn ways() -> Value {
    let one = |id: &str, label: &str| json!({"name": id, "label": label, "efforts": ["low", "medium", "high"]});
    json!([
        {"name": "claude", "label": "Claude Code", "version": "1.0.0", "signed_in": true, "models": [
            one("opus[1m]", "Opus 5.6 (1M context)"),
            one("sonnet", "Sonnet 5.6"),
            one("haiku", "Haiku 5.5"),
        ]},
        {"name": "codex", "label": "Codex", "version": "1.0.0", "signed_in": true, "models": [
            one("gpt-6.2-sol", "GPT-6.2 Sol"), one("gpt-6.2-luna", "GPT-6.2 Luna"),
        ]},
        {"name": "grok", "label": "Grok Build", "version": "1.0.0", "signed_in": true, "models": [one("grok-5", "Grok 5")]},
        {"name": "omp", "label": "OMP", "version": "1.0.0", "signed_in": true, "models": [
            one("openai-codex/gpt-6.2-sol", "ChatGPT / GPT-6.2 Sol"),
            one("anthropic/claude-opus-5-6", "Claude / Opus 5.6"),
        ]},
        {"name": "opencode", "label": "OpenCode", "version": "1.0.0", "signed_in": true, "models": [
            one("openai/gpt-6.2-sol", "OpenAI / GPT-6.2 Sol"),
        ]},
    ])
}

fn with_ways() -> Screen {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("agents.json"), ways().to_string()).unwrap();
    });
    s.until("who is here", |s| {
        s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 4 && all.iter().all(|it| !it.silent()))
    });
    s.window.nova.act(|d| d.begin_with(0, "codex"));
    new_chat(&mut s);
    s
}

/// The box says it, whatever it is that one presses.
fn box_says(s: &Screen) -> (String, String) {
    let d = &s.window.nova.desk;
    d.pick_words(s.window.nova.here().unwrap())
}

/// The owner did not know what "Now" was for: the list begins with those used last, and the first of them is the one of this
/// chat. Its agent is open, and "Effort" stands right under the last line.
#[test]
fn the_list_begins_with_last_used_and_ends_right_above_the_effort() {
    let mut s = screen(states);
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        s.press(".model");
        s.run(500.0);
        assert_eq!(s.each(".models-of")[0], "Last used", "{wide}");
        assert_eq!(s.each(".models-all .model-one")[..3], ["Opus 5.6", "GPT-6.2 Sol", "Kimi K3"], "{wide}");
        // How hard it thinks stands beside the slider and nowhere else.
        assert_eq!(s.says(".models").matches("High").count(), 1, "{wide}: {}", s.says(".models"));
        assert_eq!(s.each(".model-row.on .models-name"), ["Opus 5.6"], "{wide}");
        assert!(s.says(".models-provider.open").starts_with("Claude Code"), "{wide}");
        assert_eq!(s.all(".models-its .model-one").len(), 4, "{wide}");
        assert!(!s.says(".models").contains("Now"), "{wide}");
        for closed in [false, true] {
            if closed {
                s.tap(".models-provider.open .models-opens");
                s.run(500.0);
            }
            let end = *s.all(".models-all > .models-part, .models-adds").last().unwrap();
            s.window.ui.scroll_into_view(end, stencil_ui::ScrollBlock::Nearest);
            s.run(48.0);
            let ([_, y, _, h], [_, effort, ..]) = (s.rect(end), s.rect(s.one(".hard")));
            assert!(
                (0.0..18.0).contains(&(effort - y - h)),
                "{wide}: {} dots of nothing, closed: {closed}",
                effort - y - h
            );
        }
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

#[test]
fn the_same_model_in_another_agent_is_found_by_typing_its_name() {
    let mut s = with_ways();
    s.press(".model");
    s.run(400.0);
    let field = s.rect(s.one(".models-field"));
    s.types("6.2 sol");
    s.run(400.0);
    assert_eq!(s.each(".models-its .model-one, .model-one").len(), 3, "{:?}", s.each(".model-one"));
    assert_eq!(s.rect(s.one(".models-field")), field, "the field stays under the hands");
    let omp = s.all(".model-one")[1];
    s.press_with(omp, PointerButton::Primary);
    s.run(400.0);
    let pick = s.window.nova.desk.pick_of(s.window.nova.here().unwrap()).unwrap();
    assert_eq!((&*pick.agent, pick.model.as_deref()), ("omp", Some("openai-codex/gpt-6.2-sol")));
}

/// With the keys alone from the box to the one used before, and also with less motion.
#[test]
fn the_pair_that_i_used_before_comes_back_with_the_keys_alone() {
    let mut s = with_ways();
    for (agent, id, step) in [("claude", "sonnet", 0), ("grok", "grok-5", 2)] {
        let thing = s.window.nova.here().unwrap();
        s.window.nova.act(|d| {
            d.choose_model(thing);
            let i = d
                .choosing()
                .unwrap()
                .all
                .iter()
                .position(|it| it.agent == agent && it.id.as_deref() == Some(id))
                .unwrap();
            d.take_model(i);
            d.take_effort(step);
            d.close_models();
        });
        s.say("say Hello");
        s.until("its session", |s| s.window.nova.desk.thing(thing).is_some());
        let over = |it: &nova_model::Thing| matches!(it.mark, nova_model::Mark::Fresh | nova_model::Mark::Seen);
        s.until("its answer", |s| s.window.nova.desk.thing(thing).is_some_and(over));
    }
    // The one that it leaves is then the last one used.
    for (less, name, effort) in [(false, "Sonnet 5.6", "Low"), (true, "Grok 5", "High")] {
        s.window.ui.set_reduced_motion(less);
        s.press(".model");
        s.run(400.0);
        let last = s.all(".models-part .model-one")[1];
        assert_eq!(s.window.ui.text_content(last), name);
        s.key(Key::Down, Modifiers::default());
        s.key(Key::Enter, Modifiers::default());
        s.run(400.0);
        assert!(s.all(".models").is_empty());
        assert_eq!(box_says(&s), (name.into(), effort.into()), "less motion: {less}");
    }
}

/// "Desk", with two agents, was here and is away now.
fn desk_sleeps(s: &mut Screen) {
    use nova_model::{Down, Got};
    let agents: Vec<nova_model::AgentInfo> = s
        .window
        .nova
        .desk
        .agents_at(0)
        .unwrap()
        .iter()
        .filter(|it| matches!(&*it.name, "grok" | "omp"))
        .cloned()
        .collect();
    s.window.nova.act(|d| {
        let now = d.now();
        crate::crowd::elsewhere(d, "desk", "Desk", false, 0..1, 1, now);
        (1..500).for_each(|id| d.hear("desk", Down::Got { id, got: Ok(Got::Agents(agents.clone())) }));
        d.hear("desk", Down::Bye { words: nova_model::AWAY.into() });
    });
}

/// The list is that of the chosen computer, which stands at the box: neither a line of it nor what a screen reader says names
/// one, also when another one sleeps.
#[test]
fn no_computer_is_named_in_the_list_of_models() {
    let mut s = with_ways();
    desk_sleeps(&mut s);
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        s.press(".model");
        s.run(500.0);
        let mut all = s.says(".models");
        for it in s.all(".models, .models *") {
            for name in ["title", "aria-label"] {
                all += &s.window.ui.attr(it, name).and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default();
            }
        }
        assert!(all.contains("Find a model"), "{wide}: {all}");
        let names = [0, 1].map(|h| s.window.nova.desk.nick(h));
        assert!(!names.iter().any(|it| all.contains(&**it)), "{wide}: {names:?} in {all}");
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

/// One is signed out, one is not on this computer. Neither is a line between the others.
fn lacking(it: &mut Value) {
    match it["name"].as_str() {
        Some("grok") => it["signed_in"] = json!(false),
        Some("devin") => (it["version"], it["models"]) = (Value::Null, json!([])),
        _ => {}
    }
}

#[test]
fn add_has_the_agents_that_one_cannot_use_yet_each_with_one_press() {
    let mut s = screen(lacking);
    for (n, (wide, high)) in SIZES.into_iter().enumerate() {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        s.press(".model");
        s.run(500.0);
        assert_eq!(s.each(".models-provider").len(), 4, "{wide}: only what one can use");
        assert!(s.all(".models-other").is_empty() && !s.says(".models").contains("Grok"), "{wide}");
        let field = s.rect(s.one(".models-field"));
        // It is there as the list opens, right over the effort, and stays there however far one scrolls.
        let add = s.rect(s.one(".models-add"));
        let effort = s.rect(s.one(".hard"));
        assert!((0.0..16.0).contains(&(effort[1] - add[1] - add[3])), "{wide}: {add:?} over {effort:?}");
        let list = s.rect(s.one(".models-all"));
        assert!(add[1] >= list[1] + list[3] - 0.5, "{wide}: {add:?} under {list:?}");
        for _ in 0..12 {
            s.wheel(".models-all", 100.0);
        }
        s.run(300.0);
        assert_eq!(s.rect(s.one(".models-add")), add, "{wide}: it scrolls away");
        assert_eq!(s.says(".models-add"), "Add an agent", "{wide}");
        assert!(s.all(".models-provider .models-does").is_empty(), "{wide}: what works has no press here");
        s.press(".models-add");
        s.run(500.0);
        let all = s.each(".models-other");
        assert!(all.len() == 2, "{wide}: {all:?}");
        assert!(all[0] == "Grok BuildSign in", "{wide}: {all:?}");
        assert!(all[1] == "Devingoes with a Devin planInstall", "{wide}: {all:?}");
        for name in ["Grok Build", "Devin"] {
            let it = s.all(".models-other").into_iter().find(|it| s.window.ui.text_content(*it).starts_with(name));
            let it = it.unwrap();
            let ([x, y, w, h], [px, _, pw, _]) = (s.rect(it), s.rect(s.part(it, ".models-does")));
            let ([_, top, _, _], [_, end, ..]) = (s.rect(s.one(".models-add")), s.rect(s.one(".hard")));
            assert!(h > 0.0 && y > top && y + h <= end + 0.5, "{wide}: {name} is out of sight");
            assert!(px + pw <= x + w - 10.0, "{wide}: its press is under the bar");
        }
        assert_eq!(s.rect(s.one(".models-field")), field, "{wide}: the field moves");
        // The keys go to it, and Enter is its press. The other way is a press itself.
        if n % 2 == 0 {
            s.key(Key::Down, Modifiers::default());
            s.run(100.0);
            assert!(s.window.ui.has_class(s.all(".models-other")[0], "on"), "{wide}");
            s.key(Key::Enter, Modifiers::default());
        } else {
            let press = s.part(s.all(".models-other")[0], ".models-does");
            s.press_with(press, PointerButton::Primary);
        }
        s.run(500.0);
        assert!(s.all(".models").is_empty(), "{wide}: the list goes, and what signs in comes");
        let terminal =
            |s: &Screen| s.window.nova.desk.things().any(|it| matches!(it.kind, nova_model::Kind::Terminal { .. }));
        s.until("the terminal in which one signs in", terminal);
        s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
        s.run(400.0);
    }
}

/// 59: the line of the settings opens the list of the box, with its slider, and what one takes there new sessions begin with.
#[test]
fn the_settings_open_the_list_of_the_box_for_new_sessions() {
    let mut s = screen(lacking);
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.window.nova.act(|d| d.begin_with(0, "claude"));
        new_chat(&mut s);
        s.press(".pane.on .box .model");
        s.run(500.0);
        // The same lines and the same slider.
        let looks = |s: &Screen| (s.says(".models-names"), s.all(".models .slider").len());
        let of_box = looks(&s);
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);

        s.sheet("agents");
        s.until("the line", |s| !s.all("#begins-with").is_empty());
        assert_eq!(s.says("#begins-with"), "Opus 5.6High", "{wide}");
        assert!(s.all("#default-model").is_empty(), "{wide}: one choice, and not first an agent and then a model");
        opens_for_new(&mut s);
        assert_eq!(looks(&s), of_box, "{wide}");
        let sheet = s.rect(s.one(".models"));
        assert!(sheet[0] >= 0.0 && sheet[1] >= 0.0, "{wide}: {sheet:?}");
        assert!(sheet[0] + sheet[2] <= wide && sheet[1] + sheet[3] <= high, "{wide}: {sheet:?}");

        takes(&mut s, "GPT-6.2 Sol");
        assert_eq!(s.says("#begins-with"), "GPT-6.2 SolHigh", "{wide}: at once, and the list stays for the slider");
        assert!(s.all(".models-new").is_empty(), "{wide}: it is for new sessions already");
        let slider = s.one(".models .slider");
        s.window.ui.focus(slider);
        s.key(Key::Left, Modifiers::default());
        s.run(300.0);
        assert_eq!(s.says("#begins-with"), "GPT-6.2 SolMedium", "{wide}");
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        assert!(s.all(".models").is_empty() && !s.all("#begins-with").is_empty(), "{wide}: only the list goes");
        assert!(s.window.nova.desk.choosing().is_none(), "{wide}: and nobody chooses any more");

        // With the keys: Enter takes and closes, and the settings stay.
        opens_for_new(&mut s);
        s.types("haiku");
        s.run(300.0);
        s.key(Key::Enter, Modifiers::default());
        s.run(400.0);
        assert!(s.all(".models").is_empty(), "{wide}");
        assert_eq!(s.says("#begins-with"), "Haiku 5.5Medium", "{wide}");
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        assert!(s.all("#begins-with").is_empty(), "{wide}: one Escape is one step");
        assert_eq!(new_chat(&mut s), "Haiku 5.5", "{wide}");
    }
    let mut s = s.again();
    s.until("the box", |s| !s.all(".pane.on .box .model-name").is_empty());
    assert_eq!(new_chat(&mut s), "Haiku 5.5", "also tomorrow");
}

/// Its line stays between the others and has the press that asks again. Then its free models are there without a sign-in.
#[test]
fn opencode_says_that_it_has_no_model_yet_and_tries_again_from_the_list() {
    let mut all = ways();
    let had = all[4]["models"].take();
    (all[4]["signed_in"], all[4]["catalog_failed"]) = (Value::Null, json!(true));
    all[4]["models"] = json!([]);
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("agents.json"), all.to_string()).unwrap();
    });
    s.until("who is here", |s| s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 4));
    s.window.nova.act(|d| d.begin_with(0, "codex"));
    new_chat(&mut s);
    for (n, (wide, high)) in SIZES.into_iter().enumerate() {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        s.press(".model");
        s.run(500.0);
        let it = s.all(".models-provider").into_iter().find(|it| s.window.ui.text_content(*it).starts_with("OpenCode"));
        let it = it.unwrap_or_else(|| panic!("its line: {:?}", s.each(".models .row")));
        assert_eq!(s.window.ui.text_content(it), "OpenCodehas no model yetTry againSign in", "{wide}");
        s.window.ui.scroll_into_view(it, stencil_ui::ScrollBlock::Center);
        s.run(200.0);
        s.shot(&format!("models-opencode-no-model-{n}"));
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
    (all[4]["models"], all[4]["catalog_failed"]) = (had, json!(false));
    (all[4]["works_without_sign_in"], all[4]["says_who"]) = (json!(true), json!(false));
    std::fs::write(s.folder().join("agents.json"), all.to_string()).unwrap();
    s.press(".model");
    s.run(500.0);
    let presses = s.all(".models-provider .models-does");
    assert_eq!(presses.iter().map(|it| s.window.ui.text_content(*it)).collect::<Vec<_>>(), ["Try again", "Sign in"]);
    let again = presses[0];
    s.window.ui.scroll_into_view(again, stencil_ui::ScrollBlock::Center);
    s.run(200.0);
    s.press_with(again, PointerButton::Primary);
    s.until("its models", |s| {
        s.window
            .nova
            .desk
            .agents_at(0)
            .is_some_and(|all| all.iter().any(|it| it.name == "opencode" && !it.models.is_empty()))
    });
    s.run(500.0);
    s.press(".model");
    s.run(500.0);
    assert!(s.all(".models-provider .models-does").is_empty(), "{}", s.says(".models"));
    s.shot("models-opencode-loaded");
}

fn opens_for_new(s: &mut Screen) {
    let line = s.one("#begins-with");
    s.window.ui.scroll_into_view(line, stencil_ui::ScrollBlock::Center);
    s.run(48.0);
    s.press("#begins-with");
    s.run(500.0);
}

/// An agent that one signs in to from there goes the same way as from the box.
#[test]
fn in_the_settings_the_list_adds_an_agent_too() {
    let mut s = screen(lacking);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.sheet("agents");
    s.until("the line", |s| !s.all("#begins-with").is_empty());
    opens_for_new(&mut s);
    s.press(".models-add");
    s.run(400.0);
    let press = s.part(s.all(".models-other")[0], ".models-does");
    s.press_with(press, PointerButton::Primary);
    s.run(500.0);
    assert!(s.all(".models").is_empty());
    let terminal =
        |s: &Screen| s.window.nova.desk.things().any(|it| matches!(it.kind, nova_model::Kind::Terminal { .. }));
    s.until("the terminal in which one signs in", terminal);
}

/// How far the list goes in each of the pictures of `does`, 120 a second.
fn steps(s: &mut Screen, pictures: usize, mut does: impl FnMut(&mut Screen, usize)) -> Vec<f32> {
    let list = s.one(".models-all");
    let mut was = s.window.ui.node(list).scroll.y;
    let one = |n| {
        does(s, n);
        s.frame_at(s.now + 1000.0 / 120.0);
        let now = s.window.ui.node(list).scroll.y;
        now - std::mem::replace(&mut was, now)
    };
    (0..pictures).map(one).collect()
}

/// 57: "Make sure it's just easy to scroll through. It's the biggest part of it." By wheel, touchpad and keys through a long
/// list and back, and no picture is far from the one before. `NOVA_PICTURES=<folder>` writes the numbers down.
#[test]
fn the_list_goes_by_wheel_touchpad_and_keys_without_a_jump() {
    let mut s = screen(|_| ());
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    s.press(".model");
    s.run(500.0);
    // The longest: all forty of one provider.
    s.window.nova.act(|d| d.open_provider(4));
    s.run(500.0);
    s.tap(".models-more");
    s.run(800.0);
    let list = s.one(".models-all");
    s.window.ui.scroll_to(list, 0.0, 0.0, stencil_ui::ScrollBehavior::Instant);
    s.run(100.0);
    let (x, y) = s.middle(list);
    let end = s.window.ui.max_scroll(list).y;
    assert!(end > 900.0, "{end}");
    let mut said = String::new();
    let mut goes = |name: &str, all: &[f32], down: bool, most: f32| {
        let far = all.iter().fold(0.0f32, |far, it| far.max(it.abs()));
        said +=
            &format!("{name}: {:.0} in all, at most {far:.1} from one picture to the next\n", all.iter().sum::<f32>());
        assert!(far <= most, "{name}: {far} in one picture: {all:?}");
        assert!(all.iter().all(|it| if down { *it >= -0.1 } else { *it <= 0.1 }), "{name}: back and forth: {all:?}");
    };
    for (name, precise, by, every) in [("wheel", false, 100.0, 12), ("touchpad", true, 9.0, 1)] {
        for down in [true, false] {
            let all = steps(&mut s, 220, |s, n| {
                if n % every == 0 && n < 180 {
                    let (phase, mods) = (ScrollPhase::default(), Modifiers::default());
                    let dy = if down { by } else { -by };
                    s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise, phase, momentum: phase, mods });
                }
            });
            assert!((all.iter().sum::<f32>().abs() - end).abs() < 1.0, "{name}: it comes to the end");
            goes(name, &all, down, 20.0);
        }
    }
    // A key that is held says so 30 times a second. The first one stands on the first line, and it stops at both ends.
    let physical = stencil_ui::Physical::default();
    let held = |s: &mut Screen, key: Key, lines: usize| {
        steps(s, lines * 4 + 60, |s, n| {
            if n % 4 == 0 && n / 4 < lines {
                s.does(InputEvent::KeyDown { key, mods: Modifiers::default(), repeat: n > 0, physical });
            }
        })
    };
    let lines = s.window.nova.desk.choosing().unwrap().rows().len();
    s.window.nova.act(|d| d.light_model(None));
    held(&mut s, Key::Up, lines);
    assert_eq!(s.window.ui.node(list).scroll.y, 0.0);
    for (name, key, down) in [("keys down", Key::Down, true), ("keys up", Key::Up, false)] {
        let all = held(&mut s, key, lines);
        assert!((all.iter().sum::<f32>().abs() - end).abs() < 1.0, "{name}: it comes to the end and stays: {all:?}");
        goes(name, &all, down, 16.0);
    }
    // One press at a time, and each line is whole in sight when it has it.
    s.window.nova.act(|d| d.open_provider(3));
    s.run(600.0);
    for key in [Key::Down, Key::Up] {
        for n in 0..lines {
            s.key(key, Modifiers::default());
            s.run(400.0);
            let Some(on) = s.all(".models-all .row.on").first().copied() else { continue };
            let ([_, y, _, h], [_, top, _, high]) = (s.rect(on), s.rect(list));
            assert!(y >= top - 0.5 && y + h <= top + high + 0.5, "{key:?} {n}: {}", s.window.ui.text_content(on));
        }
    }
    // With less motion it is there at once.
    s.window.ui.set_reduced_motion(true);
    let far = steps(&mut s, 30, |s, n| {
        if n == 0 {
            s.window.nova.act(|d| d.open_provider(4));
        }
    });
    assert!(far.iter().filter(|it| it.abs() > 0.1).count() <= 1, "{far:?}");
    if let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) {
        std::fs::write(folder.join("models-steps.txt"), said).unwrap();
    }
}

/// With four agents of which one is open there is room for all of them at 1440 by 1200: the list is as high as they are. At
/// 1440 by 900 there is not as much beside the box, which stands in the middle of a new tab: it takes what there is.
#[test]
fn the_list_is_as_high_as_what_stands_in_it() {
    let mut s = screen(lacking);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    s.press(".model");
    s.run(500.0);
    let ([_, y, _, h], [_, by, _, bh]) = (s.rect(s.one(".models")), s.rect(s.one(".pane.on .box")));
    assert!((y - by - bh - 8.0).abs() < 1.0 && (y + h - 892.0).abs() < 1.0, "from {y} to {}, under {}", y + h, by + bh);
    s.key(Key::Escape, Modifiers::default());
    s.window.ui.set_viewport(1440.0, 1200.0, 1.0);
    s.run(400.0);
    s.press(".model");
    s.run(500.0);
    let list = s.one(".models-all");
    let (has, needs) = (s.window.ui.box_size(list).h, s.window.ui.scroll_size(list).h);
    assert!((has - needs).abs() < 1.0, "nothing scrolls: {has} for {needs}");
    let (last, list) = (*s.all(".models-all > .models-part").last().unwrap(), s.rect(list));
    let last = s.rect(last);
    assert!((list[1] + list[3] - last[1] - last[3]).abs() < 1.0, "{last:?} is the end of {list:?}");
}

/// Seven that one cannot use yet have a place of their own that scrolls, and the keys bring each of them in sight.
#[test]
fn many_under_add_scroll_and_leave_the_list_its_room() {
    let mut s = screen(|it| {
        if it["name"] != "claude" {
            it["signed_in"] = json!(false);
        }
    });
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        s.press(".model");
        s.run(500.0);
        s.press(".models-add");
        s.run(500.0);
        let sheet = s.rect(s.one(".models"));
        assert!(sheet[1] + sheet[3] <= high, "{wide}: {sheet:?}");
        assert!(s.rect(s.one(".models-all"))[3] > 90.0, "{wide}: nothing is left of the list");
        for n in 0..s.all(".models-other").len() {
            s.key(Key::Down, Modifiers::default());
            s.run(400.0);
            let it = s.all(".models-other")[n];
            assert!(s.window.ui.has_class(it, "on"), "{wide}: number {n}");
            let ([_, y, _, h], [_, top, _, room]) = (s.rect(it), s.rect(s.one(".models-others")));
            assert!(y >= top - 0.5 && y + h <= top + room + 0.5, "{wide}: number {n} at {y} is hidden in {top} {room}");
        }
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

#[test]
fn whoever_has_nothing_yet_sees_all_of_them_at_once() {
    let mut out = agents(|it| it["signed_in"] = json!(false));
    out[5]["version"] = Value::Null;
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("agents.json"), out.to_string()).unwrap();
    });
    s.until("who is here", |s| s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 5));
    let thing = s.window.nova.here();
    if thing.is_none() {
        new_chat(&mut s);
    }
    let thing = s.window.nova.here().unwrap();
    super::models::open(&mut s.window.nova, thing);
    s.run(500.0);
    assert_eq!((s.each(".models-other").len(), s.all(".models-provider").len()), (6, 0));
    assert!(s.all(".models-none").is_empty(), "{}", s.says(".models"));
}

#[test]
fn the_top_stays_when_the_list_comes() {
    let mut s = with_ways();
    s.press(".model");
    s.run(400.0);
    let stands = |s: &mut Screen| {
        let first = s.all(".model-one")[0];
        [s.one(".models-field"), first].map(|it| s.rect(it))
    };
    let top = stands(&mut s);
    // One more model comes while one looks.
    let mut all = ways();
    all[2]["models"].as_array_mut().unwrap().push(json!({"name": "grok-6", "label": "Grok 6"}));
    std::fs::write(s.folder().join("agents.new"), all.to_string()).unwrap();
    std::fs::rename(s.folder().join("agents.new"), s.folder().join("agents.json")).unwrap();
    s.window.nova.act(|d| d.look_again());
    s.until("the new model", |s| s.each(".model-one").contains(&"Grok 6".into()));
    assert_eq!(stands(&mut s), top);
}

/// 57 to 59: the list in the box, and the same from the settings. `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_one_list_in_the_box_and_in_the_settings() {
    let mut s = screen(lacking);
    for look in ["night", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        for (wide, high) in SIZES {
            s.window.ui.set_viewport(wide, high, 2.0);
            new_chat(&mut s);
            s.press(".pane.on .box .model");
            s.run(600.0);
            s.shot(&format!("57-{look}-{wide}-box"));
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
            s.sheet("agents");
            s.until("the line", |s| !s.all("#begins-with").is_empty());
            opens_for_new(&mut s);
            s.shot(&format!("59-{look}-{wide}-list"));
            s.key(Key::Escape, Modifiers::default());
            s.run(500.0);
            s.shot(&format!("59-{look}-{wide}-line"));
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
        }
    }
}

/// "Add an agent" closed and open. `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "leaves pictures for somebody to look at"]
fn pictures_of_add() {
    let mut s = screen(lacking);
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        for (wide, high) in SIZES {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.press(".model");
            s.run(500.0);
            s.shot(&format!("02-models-{}-{wide}-opens", look.key()));
            s.press(".models-add");
            s.over_nothing();
            s.run(500.0);
            s.shot(&format!("02-models-{}-{wide}-add", look.key()));
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
        }
    }
}

/// The four looks, each size, and what there can be to say. `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_list_with_a_computer_that_sleeps() {
    let mut s = with_ways();
    desk_sleeps(&mut s);
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        for (wide, high) in SIZES {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.press(".model");
            s.run(500.0);
            s.shot(&format!("ways-{}-{wide}", look.key()));
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
        }
    }
}

/// Everything larger, while it is open: what counts as a low window is another one then, at once and not with the next picture of
/// the list.
#[test]
fn a_window_is_as_low_for_an_open_sheet_as_for_one_that_opens() {
    let mut s = screen(states);
    s.window.ui.set_viewport(1440.0, 800.0, 1.0);
    s.run(400.0);
    s.press(".model");
    s.run(500.0);
    let low = |s: &Screen| !s.all(".models.low").is_empty();
    assert!(!low(&s));
    let held = Modifiers { primary: true, ..Modifiers::default() };
    for (key, is) in [('=', true), ('-', false)] {
        s.key(Key::Char(key), held);
        s.run(600.0);
        if s.all(".models:not(.bye *)").is_empty() {
            s.press(".model");
            s.run(500.0);
        }
        assert_eq!(low(&s), is, "{key}: at {}", s.window.nova.larger());
    }
}
