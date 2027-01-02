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
    assert_eq!(s.says(".may-who"), "OMP asks first instead");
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
    assert_eq!(s.window.nova.note(), Some("Agent permissions: Auto"));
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
    hello(&mut s);
    opens(&mut s);
    assert_eq!(s.all(".may-one").len(), 4);
    assert!(s.says(".may-one.on").starts_with("Read-only"));
    s.press("#agents-may-asks");
    s.until("it is gone", |s| s.all(".may-one").len() == 3);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    here(&mut s);
    assert!(!s.says(MENU).contains("Read-only"), "{}", s.says(MENU));
}

const MENU: &str = ".pop:not(.closing)";

fn hello(s: &mut Screen) {
    let before = s.all(".pane.on .row-answer").len();
    s.say("say Hello");
    s.until("an answer", |s| s.all(".pane.on .row-answer").len() > before && s.window.nova.desk.running().is_empty());
    s.run(200.0);
}

/// The line behind the three dots of the session in front.
fn line(s: &mut Screen) -> String {
    s.press(".pane.on [aria-label=More]");
    s.run(300.0);
    let all = s.each(&format!("{MENU} .mi"));
    all.into_iter().find(|it| it.trim().starts_with("Permissions: ")).unwrap_or_default().trim().to_owned()
}

fn closes(s: &mut Screen) {
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
}

/// What can be chosen for the session in front alone.
fn here(s: &mut Screen) {
    let says = line(s);
    s.choose(&says);
    s.run(400.0);
}

/// All that stands in the box, over it and under it, also for one who only hears it.
fn at_box(s: &Screen) -> String {
    let all = s.all(".pane.on .dock-in, .pane.on .dock-in *").into_iter();
    let of =
        |it, name: &str| s.window.ui.attr(it, name).and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default();
    let heard: String = all.map(|it| format!("{} {}\n", of(it, "title"), of(it, "aria-label"))).collect();
    s.says(".pane.on .dock-in") + &heard
}

/// People choose it for their agents in the settings. The box says nothing of it: not at the first start, not in a new
/// session, not in one that goes on, and not where it differs.
#[test]
fn decided_nothing_about_permissions_in_the_box() {
    let none = |s: &Screen| {
        let says = at_box(s);
        for word in ["agents may", "Agents may", "Bypass", "Ask before", "Asks", "Auto"] {
            assert!(!says.contains(word), "{word} in {says}");
        }
    };
    none(&begins_here(&six()));
    let mut s = screen();
    for rights in [Rights::Auto, Rights::Asks, Rights::All] {
        s.window.nova.act(|d| d.let_agents(0, rights));
        for (agent, ..) in SIX {
            let new = begins(&mut s, agent);
            none(&s);
            if rights == Rights::Auto {
                hello(&mut s);
                none(&s);
                s.window.nova.act(|d| d.let_here(new, Rights::Asks));
                s.run(300.0);
                none(&s);
            }
        }
    }
}

/// A helper inside of a program has what that has, and its engine would refuse any other.
#[test]
fn a_helper_inside_of_a_program_has_no_choice_of_its_own() {
    let mut s = screen();
    let one = begins(&mut s, "claude");
    hello(&mut s);
    assert_eq!(line(&mut s), "Permissions: default");
    closes(&mut s);
    let mut it = s.window.nova.desk.thing(one).unwrap().clone();
    (it.inside, it.rev) = (true, it.rev + 1);
    let rev = it.rev;
    let rows = vec![nova_model::Row::Thing(it)];
    s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Rows { rev, rows, anew: false }));
    s.run(300.0);
    assert_eq!(line(&mut s), "");
}

/// Behind the three dots of a session, for that one alone, and with the keyboard alone.
#[test]
fn one_session_may_less_than_the_others_from_its_three_dots() {
    let mut s = screen();
    let one = begins(&mut s, "claude");
    hello(&mut s);
    let dots = s.one(".pane.on [aria-label=More]");
    for _ in 0..40 {
        if s.window.ui.focused() == Some(dots) {
            break;
        }
        s.key(Key::Tab, Modifiers::default());
        s.run(50.0);
    }
    assert_eq!(s.window.ui.focused(), Some(dots), "Tab leads there");
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    s.shot("may-dots");
    assert!(s.says(MENU).contains("Permissions: default"), "{}", s.says(MENU));
    s.choose("Permissions: default");
    s.run(400.0);
    s.shot("may-dots-open");
    chooses(&mut s, "Ask before commands");
    s.until("it holds", |s| s.window.nova.desk.own_rights(one) == Some(Rights::Asks));
    s.run(300.0);
    assert_eq!(line(&mut s), "Permissions: Ask before commands");
    closes(&mut s);
    s.press(".pane.on textarea");
    hello(&mut s);
    assert_eq!(told(&s, "Asks"), 1);
    assert_eq!(s.window.nova.desk.rights_at(0), Some(Rights::All));
    begins(&mut s, "codex");
    hello(&mut s);
    assert_eq!(line(&mut s), "Permissions: default", "no other one");
    closes(&mut s);
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(one)));
    s.run(300.0);
    here(&mut s);
    chooses(&mut s, "Bypass");
    s.until("it follows its computer again", |s| s.window.nova.desk.own_rights(one).is_none());
    s.run(300.0);
    assert_eq!(line(&mut s), "Permissions: default");
}

/// Behind the three dots of each of the six, with only what that one can be told.
#[test]
fn one_agent_may_differ_and_one_press_takes_it_back() {
    let mut s = screen();
    s.window.nova.act(|d| d.let_agents(0, Rights::Auto));
    // Agents that are not here have a number too, and no row.
    let row = |s: &Screen, label: &str| {
        let is = |n: &usize| s.told(&format!("#program-{n}")).contains(label);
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
        s.home();
        let at = row(&s, label);
        if s.all(&format!("#more-program-{at}")).is_empty() {
            s.opens(&format!("#program-{at}"));
            s.run(400.0);
        }
        s.press(&format!("#more-program-{at}"));
        s.run(300.0);
        s.choose("Permissions: default");
        s.run(400.0);
        let all = lines(&s);
        assert_eq!(all.len(), if auto { 4 } else { 3 }, "{all:?}");
        assert_eq!(all.iter().any(|it| it.starts_with("Auto")), auto, "{all:?}");
        let gets = if auto { "DefaultAuto".into() } else { format!("Default{label} asks first instead") };
        assert_eq!(all[0], gets);
        if n == 0 || !auto {
            s.shot(&format!("may-one-{agent}"));
        }
        chooses(&mut s, "Bypass");
        s.until("it holds", |s| s.window.nova.desk.agent_choice(agent) == Some(Rights::All));
        assert_eq!(s.window.nova.note(), Some(&*format!("{label}: Bypass")));
        s.until("its row says it", |s| s.told(&format!("#program-{at}")).contains("Bypass"));
        if n == 0 {
            s.shot("may-one-differs");
        }
        s.press(".note:not(.bye) button");
        s.until("as before", |s| s.window.nova.desk.agent_choice(agent).is_none());
    }
    s.window.nova.act(|d| _ = d.let_agent("codex", Some(Rights::Asks)));
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    for (agent, says, named) in [("claude", "Auto", "Auto"), ("codex", "Asks", "Ask before commands")] {
        let new = begins(&mut s, agent);
        assert_eq!(s.window.nova.desk.rights_of(new).map(|it| nova_desk::settings::may(it).name), Some(named));
        assert_eq!(s.window.nova.desk.own_rights(new), None, "{agent}: it is the rule for this agent");
        let before = told(&s, says);
        s.say("say Hello");
        s.until("an answer", |s| s.says(".pane.on .row-answer").contains("Hello"));
        assert_eq!(told(&s, says), before + 1, "{agent}");
    }
}

/// One that has no such mode asks instead. Its talk says so in one line, once, and no other one says anything.
#[test]
fn one_without_a_mode_of_its_own_says_in_its_talk_once_that_it_asks() {
    let mut s = screen();
    s.window.nova.act(|d| d.let_agents(0, Rights::Auto));
    for (agent, label, auto) in SIX {
        begins(&mut s, agent);
        let (rights, before) = (if auto { "Auto" } else { "Asks" }, [told(&s, "Auto"), told(&s, "Asks")]);
        hello(&mut s);
        hello(&mut s);
        let after = [told(&s, "Auto"), told(&s, "Asks")];
        assert_eq!(after, [before[0] + usize::from(auto), before[1] + usize::from(!auto)], "{agent} is told {rights}");
        let says = s.says(".pane.on [role=log]").matches(" doesn't support Auto, so it asks first.").count();
        assert_eq!(says, usize::from(!auto), "{agent}");
        if !auto {
            assert!(
                s.says(".pane.on [role=log]").contains(&format!("{label} doesn't support Auto, so it asks first."))
            );
            s.shot("may-no-auto");
        }
    }
}

/// A store that is made now, with these who can answer.
fn begins_here(agents: &Value) -> Screen {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("first-start"), "").unwrap();
        std::fs::write(data.join("agents.json"), agents.to_string()).unwrap();
    });
    s.until("who is ready", |s| s.says(".pane.on .now-ready").contains("ready"));
    s.run(400.0);
    s
}

fn new_tab(s: &mut Screen) {
    s.key(Key::Char('t'), CTRL);
    s.run(400.0);
}

/// Who chose nothing has Auto from the first start on, and each of the six is told that in its own way: the one without a
/// check of its own asks.
#[test]
fn from_the_first_start_on_each_of_the_six_decides_what_to_ask() {
    for (agent, label, auto) in SIX {
        let mut s = begins_here(&json!([six().as_array().unwrap().iter().find(|it| it["name"] == agent).unwrap()]));
        s.say("ask rm -r old");
        s.until("its question", |s| !s.all(".question .pill").is_empty());
        assert!(!s.says(".question").contains("gents may"), "it has only its own words: {}", s.says(".question"));
        let (rights, no) = if auto { ("Auto", "Asks") } else { ("Asks", "Auto") };
        assert_eq!((told(&s, rights), told(&s, no), told(&s, "All")), (1, 0, 0), "{label}");
        assert_eq!(s.window.nova.desk.rights_at(0), Some(Rights::Auto));
    }
}

/// A store from before keeps what holds there, chosen or not.
#[test]
fn an_older_store_keeps_what_holds() {
    for rights in [Rights::All, Rights::Asks, Rights::Auto] {
        let mut s = screen();
        s.window.nova.act(|d| d.let_agents(0, rights));
        s.until("it is known", |s| s.window.nova.desk.rights_at(0) == Some(rights));
        // Another version starts on the same store.
        std::fs::write(s.folder().join("first-start"), "").unwrap();
        let mut s = s.again();
        s.until("who is ready", |s| s.says(".pane.on .now-ready").contains("ready"));
        s.run(400.0);
        assert_eq!(s.window.nova.desk.rights_at(0), Some(rights));
    }
}

/// The model is chosen once as well, with one press: from the first start on the next session begins with it. One that is
/// only picked is for its session.
#[test]
fn from_the_first_start_on_a_new_session_begins_with_the_model_that_was_made_mine() {
    let mut s = begins_here(&six());
    assert_eq!(s.says(".pane.on .box .model-name"), "Claude Code One");
    let picks = |s: &mut Screen| {
        s.press(".pane.on .model");
        // Each program says its own when it can.
        let grok = |s: &Screen| {
            s.all(".model-one").into_iter().find(|it| s.window.ui.text_content(*it).contains("Grok Build One"))
        };
        s.until("the one of Grok Build", |s| grok(s).is_some());
        s.press_with(grok(s).unwrap(), stencil_ui::PointerButton::Primary);
        s.until("it is chosen", |s| s.says(".pane.on .box .model-name") == "Grok Build One");
    };
    picks(&mut s);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    new_tab(&mut s);
    assert_eq!(s.says(".pane.on .box .model-name"), "Claude Code One", "it was picked for the other one");
    picks(&mut s);
    s.run(300.0);
    s.press(".models-new");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    new_tab(&mut s);
    assert_eq!(s.says(".pane.on .box .model-name"), "Grok Build One");
    let mut s = s.again();
    s.until("who is ready", |s| s.says(".pane.on .now-ready").contains("ready"));
    new_tab(&mut s);
    assert_eq!(s.says(".pane.on .box .model-name"), "Grok Build One");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_agents_may_do() {
    let mut s = screen();
    s.window.nova.act(|d| d.let_agents(0, Rights::Asks));
    for (ground, look) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", ground));
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.key(Key::Char('t'), CTRL);
            s.run(500.0);
            opens(&mut s);
            s.shot(&format!("may-settings-{look}-{wide}"));
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
            hello(&mut s);
            line(&mut s);
            s.shot(&format!("may-here-{look}-{wide}"));
            s.choose("Permissions: default");
            s.run(400.0);
            s.shot(&format!("may-here-{look}-{wide}-open"));
            closes(&mut s);
        }
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_first_page() {
    let mut s = begins_here(&six());
    for (ground, look) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", ground));
        s.shots(&format!("minute-ready-{look}"), &[(480.0, 800.0), (860.0, 800.0), (1440.0, 900.0)], 400.0);
    }
}
