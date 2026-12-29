use nova_model::Rights;
use serde_json::{Value, json};
use stencil_ui::{Key, Modifiers};

use crate::tests::Screen;

const CTRL: Modifiers = Modifiers { primary: true, secondary: false, shift: false, alt: false, alt_right: false };
/// Each with whether it has a mode in which its maker decides what is risky. All six can be told to ask. What the real ones
/// can their drivers say; here it is made up.
const SIX: [(&str, &str, bool); 6] = [
    ("claude", "Claude Code", true),
    ("codex", "Codex", true),
    ("antigravity", "Antigravity", true),
    ("grok", "Grok Build", true),
    ("omp", "OMP", false),
    ("devin", "Devin", true),
];

fn six() -> Value {
    let one = |(name, label, auto): (&str, &str, bool)| {
        json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true, "models": [format!("{label} One")],
            "can": {"holds_asks": true, "holds_reads": true, "holds_auto": auto}})
    };
    json!(SIX.map(one))
}

fn screen() -> Screen {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("agents.json"), six().to_string()).unwrap();
    });
    s.until("who is here", |s| {
        s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 5 && all.iter().all(|it| !it.silent()))
    });
    s
}

fn begins(s: &mut Screen, agent: &str) -> nova_model::ThingId {
    s.window.nova.act(|d| d.begin_with(0, agent));
    s.key(Key::Char('t'), CTRL);
    s.run(200.0);
    s.window.nova.here().unwrap()
}

fn opens(s: &mut Screen) {
    super::to_setting(&mut s.window.nova, "agents-may");
    s.run(400.0);
}

/// By its name. What stands under that in the line is not the name.
fn chooses(s: &mut Screen, name: &str) {
    let of = |s: &Screen, it, what: &str| {
        let parts = s.window.ui.query_all_in(it, what).unwrap();
        parts.into_iter().map(|it| s.window.ui.text_content(it)).collect::<String>()
    };
    let all = s.all(".pop:not(.closing) .mi");
    let line = all.into_iter().find(|it| {
        let whole = s.window.ui.text_content(*it);
        whole.trim().strip_suffix(&of(s, *it, "[part=detail]")) == Some(name)
    });
    let line = line.unwrap_or_else(|| panic!("no {name} in {}", s.says(".mi")));
    s.press_with(line, stencil_ui::PointerButton::Primary);
}

fn told(s: &Screen, rights: &str) -> usize {
    s.log().lines().filter(|line| *line == format!("rights {rights}")).count()
}

/// One press for all six: each session that is there already, whoever answers in it, has it with its next words.
#[test]
fn one_press_counts_for_all_six_from_their_next_words_on() {
    let mut s = screen();
    let all = SIX.map(|(agent, ..)| {
        let thing = begins(&mut s, agent);
        s.say("say Hello");
        s.until("an answer", |s| s.says(".row-answer").contains("Hello"));
        s.until("it rests", |s| !s.window.nova.desk.paper(thing).works);
        thing
    });
    opens(&mut s);
    let names: Vec<_> = s.all(".may-one b").into_iter().map(|it| s.window.ui.text_content(it)).collect();
    assert_eq!(names, ["Ask before commands", "Auto", "Bypass"]);
    // Only the one that has no such mode is named, and what it does instead.
    assert_eq!(s.says(".may-who"), "OMP asks instead");
    assert!(s.says("#agents-may-auto").contains("OMP asks"));
    for about in s.each(".may-about") {
        assert!(about.split(' ').count() <= 5, "{about}");
    }
    let tip = |s: &Screen, it: &str| s.window.ui.attr(s.one(it), "title").and_then(|it| Some(it.text()?.into_owned()));
    assert!(tip(&s, "#agents-may-asks").unwrap().contains("own settings still runs"));
    assert!(tip(&s, "#agents-may-bypass").unwrap_or_default().is_empty());
    s.press("#agents-may-asks");
    s.until("it is so", |s| s.window.nova.desk.rights_at(0) == Some(Rights::Asks));
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    for (n, thing) in all.into_iter().enumerate() {
        s.window.nova.act(|d| d.go(nova_desk::View::Thing(thing)));
        s.run(200.0);
        s.press(".pane.on textarea");
        s.say("say Again");
        s.until("an answer", |s| s.says(".pane.on .row-answer").contains("Again"));
        assert_eq!(told(&s, "Asks"), n + 1, "{}", SIX[n].0);
    }
    // One press takes it back.
    opens(&mut s);
    s.press("#agents-may-auto");
    s.until("it is so", |s| s.window.nova.desk.rights_at(0) == Some(Rights::Auto));
    assert_eq!(s.window.nova.note(), Some("What agents may do: Auto"));
    // The one before it is still on its way out, in the same place. Its Undo would have led back past this choice.
    assert_eq!(s.all(".note").len(), 2);
    s.press(".note.bye button");
    s.run(50.0);
    assert_eq!(s.window.nova.desk.rights_at(0), Some(Rights::Auto), "what goes takes no press any more");
    s.press(".note:not(.bye) button");
    s.until("as before", |s| s.window.nova.desk.rights_at(0) == Some(Rights::Asks));
}

/// It is no choice any more. Who chose it before keeps it, and sees it until they choose another.
#[test]
fn who_lets_agents_only_read_sees_that_until_they_choose_another() {
    let mut s = screen();
    s.window.nova.act(|d| d.let_agents(0, Rights::Reads));
    begins(&mut s, "claude");
    assert_eq!(sign(&s), "Reads");
    opens(&mut s);
    assert_eq!(s.all(".may-one").len(), 4);
    assert!(s.says(".may-one.on").starts_with("Only read"));
    s.press("#agents-may-asks");
    s.until("it is gone", |s| s.all(".may-one").len() == 3);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.press(".pane.on [id^='may-here-']");
    s.run(300.0);
    assert!(!s.text().contains("Only read"), "{}", s.text());
}

/// What the session at hand says beside its box.
fn sign(s: &Screen) -> String {
    s.says(".pane.on [id^='may-here-']")
}

/// At the box, for this session alone, also before its first word, and with the keyboard alone.
#[test]
fn one_session_may_less_than_the_others_and_says_so_at_its_box() {
    let mut s = screen();
    let new = begins(&mut s, "claude");
    assert_eq!(sign(&s), "Bypass");
    let its = s.one(".pane.on [id^='may-here-']");
    for _ in 0..40 {
        if s.window.ui.focused() == Some(its) {
            break;
        }
        s.key(Key::Tab, Modifiers::default());
        s.run(50.0);
    }
    assert_eq!(s.window.ui.focused(), Some(its), "Tab leads there");
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    s.shot("may-here-menu");
    chooses(&mut s, "Ask before commands");
    s.until("it says so", |s| sign(s) == "Asks");
    s.press(".pane.on textarea");
    s.say("say Hello");
    s.until("an answer", |s| s.says(".row-answer").contains("Hello"));
    assert_eq!(told(&s, "Asks"), 1);
    assert_eq!(s.window.nova.desk.rights_at(0), Some(Rights::All));
    begins(&mut s, "codex");
    assert_eq!(sign(&s), "Bypass", "no other one");
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(new)));
    s.run(300.0);
    s.press(".pane.on [id^='may-here-']");
    s.run(300.0);
    chooses(&mut s, "Bypass");
    s.until("it follows its computer again", |s| sign(s) == "Bypass");
    assert_eq!(s.window.nova.desk.own_rights(new), None);
}

/// Behind the three dots of each of the six, with only what that one can be told.
#[test]
fn one_agent_may_differ_and_one_press_takes_it_back() {
    let mut s = screen();
    s.window.nova.act(|d| d.let_agents(0, Rights::Auto));
    // Agents that are not here have a number too, and no row.
    let row = |s: &Screen, label: &str| {
        let is = |n: &usize| s.says(&format!("#program-{n}")).contains(label);
        (0..32).find(is).unwrap_or_else(|| panic!("no row of {label}"))
    };
    let lines = |s: &Screen| {
        let all = s.all(".pop:not(.closing) .mi").into_iter();
        all.map(|it| s.window.ui.text_content(it).trim().to_owned()).collect::<Vec<_>>()
    };
    for (n, (agent, label, auto)) in SIX.into_iter().enumerate() {
        // The Undo of the one before lies outside of the settings, and a press there closes them.
        super::open(&mut s.window.nova, super::List::Connected);
        s.run(400.0);
        let at = row(&s, label);
        if s.all(&format!("#more-program-{at}")).is_empty() {
            s.press(&format!("#program-{at} .entry"));
            s.run(400.0);
        }
        s.press(&format!("#more-program-{at}"));
        s.run(300.0);
        s.choose("May: as the others");
        s.run(400.0);
        let all = lines(&s);
        assert_eq!(all.len(), if auto { 4 } else { 3 }, "{all:?}");
        assert_eq!(all.iter().any(|it| it.starts_with("Auto")), auto, "{all:?}");
        let gets = if auto { "As the othersAuto".into() } else { format!("As the others{label} asks instead") };
        assert_eq!(all[0], gets);
        if n == 0 || !auto {
            s.shot(&format!("may-one-{agent}"));
        }
        chooses(&mut s, "Bypass");
        s.until("it holds", |s| s.window.nova.desk.agent_choice(agent) == Some(Rights::All));
        assert_eq!(s.window.nova.note(), Some(&*format!("{label}: Bypass")));
        s.until("its row says it", |s| s.says(&format!("#program-{at}")).contains("Bypass"));
        if n == 0 {
            s.shot("may-one-differs");
        }
        s.press(".note:not(.bye) button");
        s.until("as before", |s| s.window.nova.desk.agent_choice(agent).is_none());
    }
    s.window.nova.act(|d| _ = d.let_agent("codex", Some(Rights::Asks)));
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    for (agent, says) in [("claude", "Auto"), ("codex", "Asks")] {
        let new = begins(&mut s, agent);
        assert_eq!((sign(&s).as_str(), s.window.nova.desk.own_rights(new)), (says, None), "{agent}");
        let before = told(&s, says);
        s.say("say Hello");
        s.until("an answer", |s| s.says(".pane.on .row-answer").contains("Hello"));
        assert_eq!(told(&s, says), before + 1, "{agent}");
    }
}

/// The sign says what holds, and not what was chosen for others.
#[test]
fn one_without_a_mode_of_its_own_says_at_its_box_that_it_asks() {
    let mut s = screen();
    s.window.nova.act(|d| d.let_agents(0, Rights::Auto));
    for (agent, _, auto) in SIX {
        begins(&mut s, agent);
        assert_eq!(sign(&s), if auto { "Auto" } else { "Asks" }, "{agent}");
        let (rights, before) = (if auto { "Auto" } else { "Asks" }, [told(&s, "Auto"), told(&s, "Asks")]);
        s.say("say Hello");
        s.until("an answer", |s| s.says(".pane.on .row-answer").contains("Hello"));
        let after = [told(&s, "Auto"), told(&s, "Asks")];
        assert_eq!(after, [before[0] + usize::from(auto), before[1] + usize::from(!auto)], "{agent} is told {rights}");
    }
}

#[test]
fn the_first_start_says_what_agents_may_do_and_one_press_goes_on() {
    let mut s = screen();
    // As a store that is made new has it.
    s.window.nova.act(|d| d.let_agents(0, Rights::Asks));
    crate::first::begins(&mut s.window.nova);
    s.key(Key::Char('t'), CTRL);
    s.run(400.0);
    assert_eq!(s.says(".pane.on .fresh-asks"), "What agents may do");
    let on = s.one(".pane.on .may-one.on");
    assert!(s.window.ui.text_content(on).starts_with("Ask before commands"));
    s.press(".pane.on #first-goes-on");
    s.run(400.0);
    assert!(s.all(".may-three").is_empty());
    s.say("say Hello");
    s.until("an answer", |s| s.says(".row-answer").contains("Hello"));
    // Whoever has worked here is not asked again.
    crate::first::begins(&mut s.window.nova);
    s.key(Key::Char('t'), CTRL);
    s.run(400.0);
    assert!(s.all(".may-three").is_empty());
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_agents_may_do() {
    let mut s = screen();
    s.window.nova.act(|d| d.let_agents(0, Rights::Asks));
    for (ground, look) in [("gray", "night"), ("black", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", ground));
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            crate::first::begins(&mut s.window.nova);
            s.key(Key::Char('t'), CTRL);
            s.run(500.0);
            s.shot(&format!("may-first-{look}-{wide}"));
            s.press(".pane.on #first-goes-on");
            opens(&mut s);
            s.shot(&format!("may-settings-{look}-{wide}"));
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
            s.press(".pane.on [id^='may-here-']");
            s.run(400.0);
            s.shot(&format!("may-here-{look}-{wide}-open"));
            chooses(&mut s, "Auto");
            s.run(400.0);
            s.shot(&format!("may-here-{look}-{wide}"));
        }
    }
}
