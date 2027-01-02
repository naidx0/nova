//! What `@` and `/` offer in the box, what they make of the words there, and what goes to the agent.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::*;
use nova_model::{
    tools::{Deed, DoHere, Place},
    *,
};
use world::*;

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
    shop: WorkspaceId,
    talk: ThingId,
}

fn agent(name: &str, label: &str) -> AgentInfo {
    AgentInfo {
        name: name.into(),
        label: label.into(),
        version: Some("1".into()),
        signed_in: Some(true),
        models: vec![ModelInfo {
            id: "opus".into(),
            label: "Opus".into(),
            efforts: vec!["high".into()],
            usual: None,
            is: None,
        }],
        can: Can { shorten: true, ..Can::default() },
        says_who: true,
        sign_in: String::new(),
        ..AgentInfo::default()
    }
}

fn space(c: &mut Engine, id: WorkspaceId, change: impl Fn(&mut Workspace)) {
    let Some((_, nova_model::Row::Workspace(it))) =
        c.file.rows.values().find(|(_, it)| matches!(it, nova_model::Row::Workspace(it) if it.id == id))
    else {
        panic!()
    };
    let mut it = it.clone();
    change(&mut it);
    c.write(vec![nova_model::Row::Workspace(it)], vec![]);
}

impl World {
    fn new() -> Self {
        let mut c = Engine::new("PC", 7);
        (c.calm, c.part) = (true, 1000);
        let files =
            ["src/pay.rs", "docs/pay.md", "src/cart/mod.rs", "src/pay/mod.rs", "docs/open hours.md", "店舗/営業.md"];
        c.names = files.map(String::from).into();
        let slash = |writes: &str, about: &str| Slash { writes: writes.into(), about: about.into() };
        c.slashes = vec![
            slash("/review", "Look at a pull request"),
            slash("/notes", "Its own notes"),
            slash("/compact", "Its own way"),
        ];
        let skill = |name: &str, about: &str| Skill {
            id: SkillId::Home(name.into()),
            name: name.into(),
            description: about.into(),
            notice: None,
        };
        c.skills =
            vec![skill("notes", "Keep notes"), skill("release", "Cut a release"), skill("usage", "Not this one")];
        c.agents = vec![agent("claude", "Claude Code")];
        c.make_nova();
        let shop = c.space("Shop");
        let bakery = c.space("Bakery");
        space(&mut c, bakery, |it| it.folder = Some("/bakery".into()));
        let talk = c.thread(shop, "Open on Sundays");
        let pick = Some(Pick { agent: "claude".into(), model: None, effort: None });
        c.change(talk, |it| {
            (it.fill, it.kind) = (Some(Fill { used: 90, all: 200, ..Fill::default() }), Kind::Thread { pick })
        });
        c.thread(shop, "Pay by card");
        let mut it = Self { app: App::new(1, 1), all: vec![c], rng: Rng(1), shop, talk };
        it.rest();
        it.app.desk.go(View::Thing(talk));
        it.rest();
        it
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    /// The list once everything has come that these words ask for.
    fn list(&mut self, thing: ThingId, text: &str) -> Option<(usize, Vec<Offer>)> {
        self.app.desk.typed(thing, text);
        self.rest();
        self.app.desk.offers(thing, text)
    }

    /// Each row as `Group: name`.
    fn rows(&mut self, text: &str) -> Vec<String> {
        let all = self.list(self.talk, text).map(|it| it.1).unwrap_or_default();
        all.into_iter().map(|it| format!("{}: {}", it.group, it.name)).collect()
    }

    /// Takes the first row and leaves these words in the box.
    fn take(&mut self, thing: ThingId, text: &str) -> String {
        let (at, all) = self.list(thing, text).unwrap();
        self.app.desk.takes(thing, &all[0]);
        let text = format!("{}{} ", &text[..at], all[0].writes);
        self.app.desk.typed(thing, &text);
        text
    }

    fn sends(&mut self, thing: ThingId, text: &str) -> Said {
        self.app.desk.typed(thing, text);
        self.app.desk.send(thing, None);
        self.rest();
        let Body::Said(said) = &self.all[0].file.items[&thing].last().unwrap().body else { panic!() };
        said.clone()
    }
}

#[test]
fn at_offers_files_what_is_open_sessions_and_projects() {
    let mut w = World::new();
    let page = |url: &str, profile| Kind::Page { url: url.into(), profile };
    let site = w.app.desk.new_tab(Strip::Browser);
    w.app.desk.start(site, page("https://pay.example/", Profile::Mine), "Paying");
    w.rest();
    w.app.desk.go(View::Thing(w.talk));
    let rows = w.rows("look at @pay");
    for row in ["File: pay.rs", "File: pay.md", "File: mod.rs", "Open: Paying", "Session: Pay by card"] {
        assert!(rows.iter().any(|it| it == row), "{row} in {rows:?}");
    }
    // One that stands open in a tab of its own, and what is put away.
    let card = w.app.desk.things().find(|it| it.name == "Pay by card").unwrap().id;
    w.app.desk.go(View::Thing(card));
    w.rest();
    assert_eq!(w.rows("@pay by"), ["Session: Pay by card"], "it is open");
    w.app.desk.settle(card, true);
    w.rest();
    assert_eq!(w.rows("@pay by"), ["Session: Pay by card"], "it is settled");
    assert_eq!(w.rows("@bak"), ["Project: Bakery"]);
    assert_eq!(w.rows("@open"), ["File: open hours.md"], "and not the talk that it is in");
    assert_eq!(w.rows("@cart")[..1], ["Folder: cart"]);
    assert_eq!(w.rows("@営"), ["File: 営業.md"], "another script");
}

#[test]
fn slash_offers_skills_what_the_program_knows_and_what_nova_does_each_name_once() {
    let mut w = World::new();
    assert_eq!(w.rows("/rel"), ["Skill: release"]);
    assert_eq!(w.rows("/rev"), ["Claude Code: review"]);
    assert_eq!(w.rows("/ren"), ["Nova: rename"]);
    assert_eq!(w.rows("/notes"), ["Skill: notes"], "a skill and a command of the same name are one");
    assert_eq!(w.rows("/usa"), ["Nova: usage"], "a word of Nova is the same whatever else has it");
    assert_eq!(w.rows("/comp"), ["Nova: compact"]);
    assert_eq!(w.rows("please /re"), ["Skill: release"], "in the middle only what is read there");
    let all = w.rows("/");
    assert_eq!(all.len(), 2 + 1 + 18, "all there is, and one goes through it: {all:?}");
    for group in ["Skill", "Claude Code", "Nova"] {
        assert!(all.iter().any(|it| it.starts_with(group)), "{group} in {all:?}");
    }
    space(&mut w.all[0], w.shop, |it| it.skills_off = vec![SkillId::Home("release".into())]);
    w.rest();
    assert_eq!(w.rows("/rel"), [""; 0], "it is switched off");
}

#[test]
fn nothing_comes_where_the_sign_means_something_else() {
    let mut w = World::new();
    for text in [
        "mail pay@",
        "mail me@pay",
        "https://pay",
        "/usr/bin",
        "~/pay",
        "src/pay",
        "and/or",
        "@",
        "1/re",
        "/re view",
        "@zzz",
        "/zzz",
        "@pay nothing like it",
        "@ pay",
        "/ re",
        "a\n@pay\n",
        "/usr\\pay",
    ] {
        let rows = w.rows(text);
        assert!(if text == "@" { !rows.is_empty() } else { rows.is_empty() }, "{text:?}: {rows:?}");
    }
    for (text, row) in [
        ("(@pay.rs", "File: pay.rs"),
        ("one\n@pay.rs", "File: pay.rs"),
        ("@pay by", "Session: Pay by card"),
        ("@src/pay.rs", "File: pay.rs"),
    ] {
        assert_eq!(w.rows(text).first().map(String::as_str), Some(row), "{text:?}");
    }
}

#[test]
fn what_was_named_goes_along_as_long_as_it_stands_there() {
    let mut w = World::new();
    let pay = *w.app.desk.threads().iter().find(|it| **it != w.talk).unwrap();
    let text = w.take(w.talk, "look at @pay.rs");
    assert_eq!(text, "look at @pay.rs ");
    let text = w.take(w.talk, &format!("{text}and @pay by"));
    assert_eq!(text, "look at @pay.rs and @Pay by card ");
    let named = w.app.desk.named(w.talk, &text);
    let whole = format!("nova:{pay}");
    assert_eq!(named, [(8..15, "/shop/src/pay.rs".into()), (20..32, whole.clone())]);
    assert_eq!(w.app.desk.offers(w.talk, "look at @pay.rs"), None, "it is named already");
    // A longer word is another one, and a dot at the end of a sentence is none of it.
    assert_eq!(
        w.app.desk.named(w.talk, "@pay.rs2 and @pay.rs. And @Pay by cards"),
        [(13..20, "/shop/src/pay.rs".into())]
    );

    let said = w.sends(w.talk, &text);
    assert_eq!((said.text.trim_end(), said.files), (text.trim_end(), vec!["/shop/src/pay.rs".to_owned(), whole]));
    let said = w.sends(w.talk, "again @pay.rs");
    assert_eq!(said.files, [""; 0], "nobody chose it for this one");

    w.take(w.talk, "look at @pay.rs");
    let said = w.sends(w.talk, "look at nothing");
    assert_eq!(said.files, [""; 0], "it was taken out");
}

#[test]
fn a_message_that_is_taken_back_has_its_names_in_its_words_and_nowhere_else() {
    let mut w = World::new();
    let text = w.take(w.talk, "look at @cart/mod");
    let text = w.take(w.talk, &format!("{text}and @pay by"));
    w.app.desk.typed(w.talk, &text);
    w.app.desk.attach(w.talk, vec!["/home/till.png".into()]);
    w.app.desk.send(w.talk, None);
    let item = w.app.desk.row(w.talk, 0).unwrap().id.item;
    w.app.desk.take_back(w.talk, item);
    w.rest();
    let paper = w.app.desk.paper(w.talk);
    assert_eq!((paper.text.trim_end(), paper.files), (text.trim_end(), &["/home/till.png".to_owned()][..]));
    assert_eq!(w.app.desk.named(w.talk, &text).len(), 2, "they are chips again");
}

/// Nova puts it along, so it is a chip and stands in no words, also when the message comes back.
#[test]
fn what_goes_along_is_a_chip_and_no_word() {
    let mut w = World::new();
    let it = nova_model::Along {
        from: w.talk,
        says: "Frame Basket".into(),
        tells: "This is about the frame \"Basket\".".into(),
        points: true,
        shapes: vec!["a1".into()],
        only: true,
        letter: None,
    };
    assert_eq!(w.app.desk.is_called(&it.file()), "Frame Basket");
    w.app.desk.typed(w.talk, "make it wider");
    w.app.desk.attach(w.talk, vec![it.file()]);
    w.app.desk.send(w.talk, None);
    let item = w.app.desk.row(w.talk, 0).unwrap().id.item;
    w.app.desk.take_back(w.talk, item);
    w.rest();
    let paper = w.app.desk.paper(w.talk);
    assert_eq!((paper.text, paper.files), ("make it wider", &[it.file()][..]));
}

/// Each file in a list of what was changed asks for its name with each picture.
#[test]
fn a_file_that_is_no_drawing_has_its_name_without_a_look_at_the_sessions() {
    let w = World::new();
    let desk = &w.app.desk;
    let from = desk.rows_seen();
    for (path, name) in
        [("src/pay.rs", "pay.rs"), (r"C:\shop\open hours.md", "open hours.md"), ("Makefile", "Makefile")]
    {
        assert_eq!(desk.file_called(path), name);
    }
    assert_eq!(desk.rows_seen() - from, 0, "rows gone through");
}

#[test]
fn a_name_that_two_files_have_stands_with_its_folder() {
    let mut w = World::new();
    let text = w.take(w.talk, "@cart/mod");
    assert_eq!(text, "@src/cart/mod.rs ");
    assert_eq!(w.app.desk.named(w.talk, &text), [(0..16, "/shop/src/cart/mod.rs".into())]);
}

#[test]
fn what_was_taken_last_stands_first() {
    let mut w = World::new();
    let files =
        |w: &mut World| w.rows("@pay").into_iter().filter(|it| it.starts_with("File")).take(2).collect::<Vec<_>>();
    assert_eq!(files(&mut w), ["File: pay.rs", "File: pay.md"]);
    for first in ["File: pay.md", "File: pay.rs", "File: pay.md"] {
        let (_, all) = w.list(w.talk, "@pay").unwrap();
        let one = all.iter().find(|it| format!("{}: {}", it.group, it.name) == first).unwrap();
        w.app.desk.takes(w.talk, one);
        w.app.desk.typed(w.talk, "");
        assert_eq!(files(&mut w)[0], first);
    }
    w.rest();
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(files(&mut w), ["File: pay.md", "File: pay.rs"], "also tomorrow");
}

#[test]
fn a_message_that_is_an_act_of_nova_is_done_and_nothing_else_is() {
    let mut w = World::new();
    let talk = w.talk;
    let here = |deed, place, what, to: Option<&str>| {
        Some(Wish::Here(DoHere { id: uuid::Uuid::nil(), deed, place, what, on: None, to: to.map(Into::into) }))
    };
    let desk = &w.app.desk;
    assert_eq!(desk.act_of(talk, "/usage "), here(Deed::Show, Some(Place::Usage), None, None));
    assert_eq!(desk.act_of(talk, "/rename Opening hours"), here(Deed::Rename, None, Some(talk), Some("Opening hours")));
    assert_eq!(desk.act_of(talk, "/settle"), here(Deed::Settle, None, Some(talk), None));
    assert_eq!(desk.act_of(talk, "/compact"), Some(Wish::Shorten));
    assert_eq!(desk.act_of(talk, "/plan"), Some(Wish::Go(View::Plan(talk))));
    assert_eq!([desk.act_of(talk, "/model"), desk.act_of(talk, "/rename ")], [Some(Wish::Models), Some(Wish::Words)]);
    assert_eq!(desk.act_of(talk, "/model opus high"), here(Deed::Model, None, Some(talk), Some("opus high")));
    // Nothing runs, so there is nothing to stop. And the rest goes to the agent as it was written.
    for text in ["/stop", "/usage of the shop", "/review", "/notes", "usage", "see /usage", "/usages", "/", ""] {
        assert_eq!(desk.act_of(talk, text), None, "{text:?}");
    }
    assert_eq!(w.sends(talk, "/review #2").text, "/review #2");
}

#[test]
fn a_word_that_does_something_is_a_chip_once_it_is_over() {
    let mut w = World::new();
    w.list(w.talk, "/");
    let mut chips = |text: &str| {
        w.app.desk.typed(w.talk, text);
        w.app.desk.chips(w.talk, text)
    };
    assert_eq!(chips("/rename Hours"), Vec::from_iter(Some(0..7)));
    assert_eq!(chips("/review #2 with /notes and /none "), [0..7, 16..22]);
    for text in ["/rename", "/usr/bin and /renames ", "see /rename ", "a/notes "] {
        assert_eq!(chips(text), [0..0; 0], "{text:?}");
    }
}

/// Each of them is really done by the way that Nova's own tool goes.
#[test]
fn an_act_does_what_novas_own_tool_does() {
    let mut w = World::new();
    let talk = w.talk;
    let does = |w: &mut World, text: &str| {
        let Some(Wish::Here(it)) = w.app.desk.act_of(talk, text) else { panic!("{text}") };
        let answer = w.app.desk.here(&it);
        w.rest();
        assert!(answer.ok, "{text}: {}", answer.text);
    };
    does(&mut w, "/rename Opening hours");
    assert_eq!(w.app.desk.thing(talk).unwrap().name, "Opening hours");
    does(&mut w, "/model opus high");
    let Kind::Thread { pick: Some(pick) } = &w.app.desk.thing(talk).unwrap().kind else { panic!() };
    assert_eq!((pick.model.as_deref(), pick.effort.as_deref()), (Some("opus"), Some("high")));
    does(&mut w, "/pin");
    assert!(w.app.desk.thing(talk).unwrap().pinned && w.app.desk.act_of(talk, "/pin").is_none());
    does(&mut w, "/settle");
    assert!(w.app.desk.thing(talk).unwrap().settled);
}

#[test]
fn a_new_session_and_novas_own_talk_have_the_list_too() {
    let mut w = World::new();
    let new = w.app.desk.new_tab(Strip::Agent);
    let (_, all) = w.list(new, "@pay").unwrap();
    assert!(all.iter().any(|it| (&*it.group, &*it.name) == ("File", "pay.rs")));
    assert!(w.list(new, "/model").is_some() && w.list(new, "/rename").is_none(), "it has no name yet");
    let nova = w.app.desk.nova().unwrap();
    let (_, all) = w.list(nova, "@pay").unwrap();
    assert_eq!((&*all[0].group, &*all[0].name), ("Session", "Pay by card"));
    assert!(all.iter().any(|it| it.name == "pay.rs"), "the files of the session beside it: {all:?}");
    assert!(all.iter().all(|it| it.group != "Nova"), "it is Nova");
    let (_, all) = w.list(nova, "/rev").unwrap();
    assert_eq!(all[0].name, "review", "what its program does");
    assert!(w.list(nova, "/usage").is_some() && w.list(nova, "/settle").is_none(), "nobody puts Nova away");
}

#[test]
fn a_letter_comes_in_time_with_many_files_and_sessions() {
    let mut w = World::new();
    w.all[0].names = (0..20_000).map(|n| format!("src/part{}/pay_{n}.rs", n % 300)).collect();
    for n in 0..100 {
        w.all[0].thread(w.shop, &format!("Pay {n}"));
    }
    w.rest();
    assert_eq!(w.rows("@pay").len(), 8);
    let begun = std::time::Instant::now();
    for text in ["@", "@p", "@pa", "@pay", "@pay 1", "@pay_1999", "@src", "@zz", "/", "/r"] {
        w.app.desk.typed(w.talk, text);
        w.app.desk.offers(w.talk, text);
    }
    let took = begun.elapsed() / 10;
    assert!(took.as_millis() < if cfg!(debug_assertions) { 100 } else { 4 }, "{took:?} a letter");
}

/// A folder was empty when it was opened, an agent wrote in it, and `@index` went out as letters.
#[test]
fn a_file_that_was_just_written_is_there_behind_the_next_sign() {
    let mut w = World::new();
    assert_eq!(w.rows("@index"), [""; 0]);
    w.all[0].names.push("index.html".into());
    w.rows("Add the opening hours to @");
    assert_eq!(w.rows("Add the opening hours to @index"), ["File: index.html"]);
}

/// The phone finishes no words. All names of a project are up to a megabyte, and on a slow line the answer that runs waits
/// behind them.
#[test]
fn who_finishes_no_words_asks_for_the_files_only_behind_a_sign() {
    let mut w = World::new();
    w.app.desk.finishes_no_words();
    for text in ["A", "Add the", "Add the opening hours. /re"] {
        w.rows(text);
        w.app.now += 61_000;
        w.rest();
    }
    assert_eq!(w.all[0].asked_names, 0, "nobody names anything");
    assert_eq!(w.rows("Add them to @pay.md"), ["File: pay.md"], "also when it is put there in one piece");
    assert_eq!(w.all[0].asked_names, 1);
    w.rows("Add them to @pay.md and");
    assert_eq!(w.all[0].asked_names, 1, "they are known for a while");
    w.rows("Add them to @pay.md and @");
    assert_eq!(w.all[0].asked_names, 2);
}

/// The list is asked for only when it is wanted, so a line that breaks just then must not cost it.
#[test]
fn a_line_that_breaks_behind_the_first_sign_still_brings_the_files() {
    for before in [true, false] {
        let mut w = World::new();
        w.app.desk.finishes_no_words();
        w.rows("Add them to");
        if before {
            w.app.cut(&mut w.all, 0);
        }
        w.app.desk.typed(w.talk, "Add them to @");
        w.app.act(&mut w.all);
        if !before {
            w.app.cut(&mut w.all, 0);
        }
        w.rest();
        let files = w.rows("Add them to @pay").iter().filter(|it| it.starts_with("File: ")).count();
        assert!(files > 1, "away before it was typed: {before}");
    }
}

/// "You have to @Nova, @threads, in different chats."
#[test]
fn at_offers_nova_then_sessions_then_files_then_the_other_computers() {
    let mut w = World::new();
    let groups = |rows: &[String]| {
        let mut all: Vec<_> = rows.iter().map(|it| it.split(':').next().unwrap().to_owned()).collect();
        all.dedup();
        all
    };
    let all = w.rows("ask @");
    assert_eq!(groups(&all)[..3], ["Nova", "Session", "File"], "{all:?}");
    assert_eq!(all[0], "Nova: Nova");
    let nova = w.app.desk.nova().unwrap();
    let text = w.take(w.talk, "what is open, @nov");
    assert_eq!(text, "what is open, @Nova ");
    assert_eq!(w.sends(w.talk, &text).files, [format!("nova:{nova}")]);
}

/// It came only after the first `/`, seconds later, and never where nobody had chosen a project.
#[test]
fn what_the_program_does_is_known_before_one_types_a_slash() {
    let mut w = World::new();
    let known = |w: &World, thing, text: &str| {
        w.app.desk.offers(thing, text).is_some_and(|it| it.1.iter().any(|it| it.name == "review"))
    };
    assert!(known(&w, w.talk, "/rev"), "nobody has typed anything");
    let new = w.app.desk.new_tab(Strip::Agent);
    assert!(known(&w, new, "/rev"), "at once in a new tab");
}

/// Some open a talk to say it, with all servers of the person, so a window asks for that only when it is wanted.
#[test]
fn what_a_program_says_only_in_a_talk_is_asked_at_the_first_slash() {
    let mut w = World::new();
    w.all[0].waits_for_slash = true;
    w.app.close_and_open(&mut w.all);
    w.rest();
    let known =
        |w: &World| w.app.desk.offers(w.talk, "/rev").is_some_and(|it| it.1.iter().any(|it| it.name == "review"));
    assert!(!known(&w), "nobody has typed anything");
    assert_eq!(w.rows("/rev"), ["Claude Code: review"], "and at once when somebody does");
}

#[test]
fn a_program_that_did_not_say_what_it_does_is_asked_again_soon() {
    let mut w = World::new();
    let all = std::mem::take(&mut w.all[0].slashes);
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(w.rows("/rev"), [""; 0]);
    assert_eq!(w.app.desk.unknown(w.talk, "/zzz"), None, "nobody can tell yet");
    w.all[0].slashes = all;
    w.app.now += 6_000;
    w.rest();
    assert_eq!(w.rows("/rev"), ["Claude Code: review"]);
}

#[test]
fn a_command_that_its_agent_does_not_know_is_said_and_everything_else_goes() {
    let mut w = World::new();
    w.rows("/");
    let desk = &w.app.desk;
    assert_eq!(
        desk.unknown(w.talk, "/zzz now").unwrap(),
        "Claude Code does not know /zzz. Enter again sends it as words."
    );
    for text in ["/review #2", "/notes", "/rename It", "/usr/bin is full", "/ 2", "see /zzz", "zzz", ""] {
        assert_eq!(desk.unknown(w.talk, text), None, "{text:?}");
    }
}

fn tools(rows: &[String]) -> Vec<&str> {
    rows.iter().filter_map(|it| it.strip_prefix("Tool: ")).collect()
}

/// "`@` offers what Nova can do, not only files and sessions."
#[test]
fn at_offers_what_nova_can_do_and_takes_no_place_from_sessions_and_files() {
    let mut w = World::new();
    let all = w.rows("@");
    let nine = ["Canvas", "Browser", "Terminal", "Library", "Inbox", "Memory", "Plan", "Helper", "Window"];
    assert_eq!(tools(&all), nine);
    let first = all.iter().position(|it| it.starts_with("Tool")).unwrap();
    assert!(
        all[..first].iter().any(|it| it.starts_with("Session")) && all[..first].iter().any(|it| it.starts_with("File"))
    );
    assert_eq!(all.len(), 8 + nine.len(), "as many others as before: {all:?}");
    assert_eq!(w.rows("@canv"), ["Tool: Canvas"]);
    assert_eq!(w.rows("@term"), ["Tool: Terminal"]);
    // Whoever writes the whole word means it.
    w.all[0].thread(w.shop, "Canvas for the wall");
    w.rest();
    assert_eq!(w.rows("@canv"), ["Session: Canvas for the wall", "Tool: Canvas"]);
    assert_eq!(w.rows("@canvas")[0], "Tool: Canvas");

    let text = w.take(w.talk, "draw it on @canvas");
    assert_eq!(text, "draw it on @Canvas ");
    assert_eq!(w.app.desk.chips(w.talk, &text), Vec::from_iter(Some(11..18)));
    assert_eq!(w.sends(w.talk, &text).files, ["nova:tool/canvas"]);
    assert_eq!(w.app.desk.is_called("nova:tool/canvas"), "Canvas");
    assert_eq!(w.rows("@")[0], "Tool: Canvas", "what was used last stands before all");
    let new = w.app.desk.new_tab(Strip::Agent);
    assert!(w.list(new, "@canvas").is_some_and(|it| it.1[0].group == "Tool"), "in the box of a new session");
}

#[test]
fn a_tool_that_its_agent_may_not_use_is_not_offered() {
    let mut w = World::new();
    let road = w.app.desk.road_of(w.talk).unwrap().to_owned();
    w.app.desk.hear(&road, Down::Rights(Rights::Reads));
    let all = w.rows("@");
    assert!(!all.iter().any(|it| it == "Tool: Canvas" || it == "Tool: Window"), "it only reads: {all:?}");
    assert!(all.iter().any(|it| it == "Tool: Library"), "{all:?}");
    w.app.desk.hear(&road, Down::Rights(Rights::All));
    let talk = w.talk;
    let id = RoutineId::new();
    w.all[0].change(talk, |it| it.routine = Some(id));
    w.rest();
    let all = w.rows("@");
    assert_eq!(tools(&all), ["Library", "Inbox", "Plan", "Helper"], "nobody sits in the run of a routine");
    let when = routines::When::Every { minutes: 60 };
    let reads = routines::Routine { as_you: true, ..routines::Routine::new(id, "Read my inbox".into(), when, None, 0) };
    w.app.desk.hear(&road, Down::Rows { rows: vec![nova_model::Row::Routine(reads)], rev: 0, anew: false });
    let all = w.rows("@");
    assert_eq!(tools(&all), ["Browser", "Library", "Inbox", "Plan", "Helper"], "it reads pages as the person");
}

#[test]
fn a_service_that_works_here_and_a_lent_window_are_offered_by_their_names() {
    use nova_model::servers::{Login, Reach, Works};
    let mut w = World::new();
    let tool = |name: &str| servers::Tool { name: name.into(), about: String::new(), reads: true };
    let server = |name: &str, url: &str, login| Server {
        id: ServerId::new(),
        rev: 0,
        name: name.into(),
        reach: Reach::Address(url.into()),
        keys: vec![],
        login,
        on: true,
        not_in: vec![],
        works: Works::Yes,
        tools: vec![tool("list")],
        mail: None,
        agents: false,
        inbox: false,
        thinks: false,
        writes: false,
        presses: false,
        apart: false,
        brings: vec![],
        trying: None,
        loading: false,
        made: 1,
    };
    let linear = server("linear-1", "https://mcp.linear.app/mcp", Some(Login::Saved));
    let out = server("notion", "https://mcp.notion.com/mcp", Some(Login::Needed));
    let mut elsewhere = server("figma", "https://mcp.figma.com/mcp", None);
    elsewhere.not_in = vec![w.shop];
    w.all[0].write([linear, out, elsewhere].map(nova_model::Row::Server).into(), vec![]);
    w.rest();
    let all = w.rows("@");
    let connected: Vec<_> = all.iter().filter(|it| it.starts_with("Connected")).collect();
    assert_eq!(connected, ["Connected: Linear"], "signed in, and on in this project");
    let text = w.take(w.talk, "@line");
    assert_eq!(w.app.desk.named(w.talk, &text), [(0..7, "nova:tool/connector/linear-1/Linear".into())]);

    let lent = |to, name: &str| Lent {
        id: LentId::new(),
        to,
        name: name.into(),
        program: "Ledger".into(),
        tab: false,
        whole: false,
        needs: None,
    };
    let other = *w.app.desk.threads().iter().find(|it| **it != w.talk).unwrap();
    w.app.desk.lent = vec![lent(w.talk, "Invoices 1/2"), lent(other, "Invoices of others")];
    assert_eq!(w.rows("@invo"), ["Tool: Invoices 1 2"], "only what is lent to this one");
    let text = w.take(w.talk, "add them up in @invo");
    assert_eq!(text, "add them up in @Invoices 1 2 ");
    assert_eq!(w.app.desk.named(w.talk, &text).len(), 1);
}

#[test]
fn what_is_put_into_the_box_stands_behind_the_words_that_are_there() {
    let mut w = World::new();
    let canvas = w.app.desk.ours_for(w.talk).into_iter().find(|it| it.name == "Canvas").unwrap();
    w.app.desk.typed(w.talk, "Draw the shop");
    w.app.desk.puts(w.talk, 13, &canvas);
    assert_eq!(w.app.desk.paper(w.talk).text, "Draw the shop @Canvas ");
    let (at, all) = w.list(w.talk, "Draw the shop (@termi").unwrap();
    w.app.desk.puts(w.talk, at, &all[0]);
    assert_eq!(w.app.desk.paper(w.talk).text, "Draw the shop (@Terminal ");
}

/// Second reader: a room with these guests, as the window of its owner or of one of them knows it.
fn room_of(w: &mut World, guests: &[&str], me: Option<usize>, shared: Vec<rooms::Shared>) {
    let id = RoomId::of(w.talk);
    let person =
        |n: usize, name: &str| rooms::Person { id: PersonId(uuid::Uuid::from_u128(n as u128 + 1)), name: name.into() };
    let all: Vec<_> = guests
        .iter()
        .enumerate()
        .map(|(n, name)| rooms::Guest {
            workspace: false,
            who: person(n, name),
            may: rooms::May::Ask,
            see: rooms::See::All,
            came: 1,
        })
        .collect();
    let me = me.map(|n| all[n].who.id);
    let owner = rooms::Person { id: PersonId(id.0), name: "Owner".into() };
    let room = rooms::Room { id, rev: 0, thing: w.talk, owner, guests: all, shared, agents: None, open: vec![], me };
    w.all[0].write(vec![nova_model::Row::Room(room)], vec![]);
    w.rest();
}

/// What a person presses in an answer goes to the agent that asked, so in a room that one is called by it. A file that they
/// chose there goes along, and what stands half written in the box stays.
#[test]
fn what_is_answered_reaches_the_agent_in_a_room_too() {
    let mut w = World::new();
    w.app.desk.typed(w.talk, "half a thought");
    let answers = |w: &mut World, files: &[&str]| {
        let files = files.iter().map(|it| (*it).to_owned()).collect();
        w.app.desk.say_back(w.talk, "Which one? | Rye | answered", files);
        w.rest();
        let Body::Said(said) = &w.all[0].file.items[&w.talk].last().unwrap().body else { panic!() };
        (said.text.clone(), said.files.clone())
    };
    let alone = "Which one? | Rye | answered".to_owned();
    assert_eq!(answers(&mut w, &["/pictures/rye.png"]), (alone, vec!["/pictures/rye.png".to_owned()]));
    for me in [None, Some(0)] {
        room_of(&mut w, &["Ada"], me, vec![]);
        assert_eq!(answers(&mut w, &[]).0, "@agent Which one? | Rye | answered", "{me:?}");
    }
    assert_eq!(w.app.desk.paper(w.talk).text, "half a thought");
}

/// What came after a row, in the order of the talk, also what was sent just now and is not at its computer yet.
#[test]
fn what_came_below_a_row_is_known_at_once() {
    let mut w = World::new();
    let said = |text: &str| {
        let (by, sent, text) = (Who::Me, Sent::Taken, text.into());
        Body::Said(Said { by, text, files: vec![], pick: None, sent, answers: vec![], left_out: false, chosen: vec![] })
    };
    let wrote = |text: &str| Body::Words { text: text.into(), done: true };
    for body in [said("One"), wrote("Which?"), said("Two"), wrote("Good.")] {
        w.all[0].add(w.talk, body);
    }
    w.rest();
    w.app.desk.typed(w.talk, "Three");
    w.app.desk.send(w.talk, None);
    let desk = &w.app.desk;
    let says = |it: &Item| match &it.body {
        Body::Said(Said { text, .. }) | Body::Words { text, .. } => Some(text.clone()),
        _ => None,
    };
    let below = |text: &str| {
        let row = (0..desk.rows(w.talk)).filter_map(|i| desk.row(w.talk, i)).find(|it| match &it.is {
            Is::Said(it) => it.text == text,
            Is::Words { text: it, .. } => *it == text,
            _ => false,
        });
        desk.below(w.talk, row.unwrap().id.item).filter_map(says).collect::<Vec<_>>()
    };
    assert_eq!(below("Which?"), ["Two", "Good.", "Three"]);
    assert_eq!(below("Two"), ["Good.", "Three"]);
    assert_eq!(below("Three"), [""; 0]);
}

#[test]
fn read_letters_that_find_add_an_agent_find_an_agent_there() {
    let mut w = World::new();
    w.all[0].agents = vec![agent("claude", "Claude Code"), agent("codex", "Codex")];
    room_of(&mut w, &["Ada"], None, vec![]);
    assert!(w.rows("@").contains(&"Agent: Claude Code".into()), "{:?}", w.rows("@"));
    let rows = w.rows("ask @add");
    let desk = &w.app.desk;
    let there = desk.room_names(desk.room(w.talk).unwrap(), "add", true).len();
    assert_eq!((rows, there > 0), (vec![": Add an agent".to_owned()], true));
}

#[test]
fn read_the_word_that_calls_the_agent_is_not_taken_for_adding_one() {
    let mut w = World::new();
    room_of(&mut w, &["Ada"], None, vec![]);
    assert!(
        !w.rows("what do you think @agent").contains(&": Add an agent".into()),
        "{:?}",
        w.rows("what do you think @agent")
    );
}

#[test]
fn read_a_guest_finds_a_shared_file_after_a_long_turn() {
    for more in [10, 300] {
        let mut w = World::new();
        w.all[0].page = 100;
        // They come back to it: the window has the last page, as after a restart.
        w.talk = w.all[0].thread(w.shop, "The room");
        room_of(&mut w, &["Ada"], Some(0), vec![]);
        let it = rooms::Shared {
            id: ItemId(uuid::Uuid::from_u128(9)),
            is: rooms::SharedIs::File,
            name: "guide.md".into(),
            from: None,
            open: true,
        };
        w.all[0].add(w.talk, Body::Shared(it));
        for n in 0..more {
            w.all[0].add(w.talk, Body::Note(format!("step {n}")));
        }
        w.rest();
        w.app.desk.go(View::Thing(w.talk));
        w.rest();
        assert!(w.rows("@").contains(&"Shared: guide.md".into()), "{more}: {:?}", w.rows("@"));
    }
}

#[test]
fn an_invitation_that_nobody_used_leaves_every_name_and_deed_as_it_was() {
    let mut w = World::new();
    let all = ["@", "@pay", "/", "/set", "look at @can"];
    let before = all.map(|it| w.rows(it));
    assert!(before[0].iter().any(|it| it.starts_with("Tool: ")), "{before:?}");
    let unknown = w.app.desk.unknown(w.talk, "/nonsense");
    assert!(unknown.is_some());
    room_of(&mut w, &[], None, vec![]);
    assert!(w.app.desk.room(w.talk).is_some() && w.app.desk.company(w.talk).is_none());
    assert_eq!(all.map(|it| w.rows(it)), before);
    assert_eq!(w.app.desk.unknown(w.talk, "/nonsense"), unknown);
    w.take(w.talk, "look at @pay.rs");
    let said = w.sends(w.talk, "look at @pay.rs now");
    assert_eq!(said.files.len(), 1, "a file goes along: {said:?}");
}

/// As the window does it: first the desk hears what was taken, and then the words are there.
fn calls(w: &mut World, before: &str, group: &str, name: &str, after: &str) -> String {
    let (at, all) = w.list(w.talk, before).unwrap();
    let it = all.into_iter().find(|it| it.group == group && it.name == name).unwrap();
    w.app.desk.typed(w.talk, &format!("{before}{after}"));
    w.app.desk.chooses(w.talk, at, &it);
    let text = format!("{}{} {after}", &before[..at], it.writes);
    w.app.desk.typed(w.talk, &text);
    text
}

#[test]
fn what_is_taken_in_a_room_goes_along_as_what_it_is() {
    use rooms::Called;
    let mut w = World::new();
    w.all[0].agents[0].can.rooms = true;
    w.app.desk.look_again();
    w.rest();
    let shared = rooms::Shared {
        id: ItemId(uuid::Uuid::from_u128(9)),
        is: rooms::SharedIs::File,
        name: "claude".into(),
        from: None,
        open: true,
    };
    room_of(&mut w, &["Claude", "Claude Code"], None, vec![shared.clone()]);
    let [first, second] = [1, 2].map(|n| Called::Person(PersonId(uuid::Uuid::from_u128(n))));
    let went = |w: &mut World| {
        w.app.desk.send(w.talk, None);
        w.rest();
        let all = w.all[0].chosen.last().unwrap().clone();
        all.into_iter().map(|it| (it.at, it.name, it.is)).collect::<Vec<_>>()
    };
    // Four that are called the same, each as itself, and one of them behind words that came later.
    let text = calls(&mut w, "é @cl", "Person", "Claude", "");
    let text = calls(&mut w, &format!("{text}@cl"), "Shared", "claude", "");
    let text = calls(&mut w, &format!("{text}@cl"), "Agent", "Claude Code", "");
    let text = calls(&mut w, &format!("{text}@cl"), "Person", "Claude Code", "");
    w.app.desk.typed(w.talk, &format!("Oh, {text}"));
    let names = [
        (7, "Claude", first.clone()),
        (15, "claude", Called::Shared(shared.id)),
        (23, "claude", Called::Agent("claude".into())),
        (31, "Claude Code", second.clone()),
    ];
    assert_eq!(went(&mut w), names.map(|(at, name, is)| (at, name.to_owned(), is)));
    // What was changed since is only words, and what stands behind it is still itself.
    let text = calls(&mut w, "@cl", "Person", "Claude Code", "");
    let text = calls(&mut w, &format!("{text}and @cl"), "Person", "Claude", " bye");
    w.app.desk.typed(w.talk, &text.replace("Code", "Cody"));
    assert_eq!(went(&mut w), [(17, "Claude".into(), first)]);
    // A message that was refused comes back with them, before what is typed there now.
    calls(&mut w, "refuse @cl", "Person", "Claude Code", "");
    w.app.desk.send(w.talk, None);
    w.rest();
    let refused = (0..).map_while(|n| w.app.desk.row(w.talk, n)).last().unwrap().id.item;
    calls(&mut w, "so @cl", "Person", "Claude Code", "");
    w.app.desk.take_back(w.talk, refused);
    let text = w.app.desk.paper(w.talk).text.replace("refuse", "please");
    assert_eq!(text, "please @Claude Code \n\nso @Claude Code ");
    w.app.desk.typed(w.talk, &text);
    assert_eq!(went(&mut w), [(7, "Claude Code".into(), second.clone()), (25, "Claude Code".into(), second)]);
}

#[test]
fn agents_are_all_there_behind_the_letters_that_found_them() {
    let mut w = World::new();
    w.all[0].agents = vec![agent("claude", "Claude Code"), agent("codex", "Codex")];
    room_of(&mut w, &["Addison", "Agent Smith"], None, vec![]);
    let adding = |w: &World, typed: &str| {
        let desk = &w.app.desk;
        let all = desk.room_names(desk.room(w.talk).unwrap(), typed, true);
        all.into_iter().map(|it| it.name).collect::<Vec<_>>()
    };
    w.app.desk.look_again();
    w.rest();
    assert_eq!([adding(&w, ""), adding(&w, "add")], [["Claude Code", "Codex"], ["Claude Code", "Codex"]]);
    assert_eq!((adding(&w, "cod"), adding(&w, "xyz")), (vec!["Claude Code".into(), "Codex".into()], vec![]));
    assert_eq!(w.rows("@add"), ["Person: Addison", ": Add an agent"]);
    assert_eq!(w.rows("@agent"), ["Person: Agent Smith"]);
    assert_eq!(w.rows("@ag"), ["Person: Agent Smith", ": Add an agent"]);
}

/// It stays where it stood with its reason, so the list does not jump, and it cannot be taken.
#[test]
fn an_agent_that_is_signed_out_keeps_its_place_and_says_why() {
    let mut w = World::new();
    w.all[0].agents = vec![agent("claude", "Claude Code"), agent("codex", "Codex")];
    w.all[0].agents.iter_mut().for_each(|it| it.can.rooms = true);
    room_of(&mut w, &["Ada"], None, vec![]);
    let mut there = |signed_in| {
        w.all[0].agents[0].signed_in = Some(signed_in);
        w.app.desk.look_again();
        w.rest();
        let desk = &w.app.desk;
        let all = desk.room_names(desk.room(w.talk).unwrap(), "", true);
        all.into_iter().map(|it| (it.name, it.about, it.is == nova_desk::Offered::Unavailable)).collect::<Vec<_>>()
    };
    let codex = ("Codex".to_owned(), String::new(), false);
    assert_eq!(there(true), [("Claude Code".into(), String::new(), false), codex.clone()]);
    assert_eq!(there(false), [("Claude Code".into(), "Signed out".into(), true), codex]);
}

#[test]
fn a_guest_of_an_older_engine_sees_what_the_window_has_of_the_talk() {
    let mut w = World::new();
    w.talk = w.all[0].thread(w.shop, "The room");
    w.app.desk.go(View::Thing(w.talk));
    let it = rooms::Shared {
        id: ItemId(uuid::Uuid::from_u128(9)),
        is: rooms::SharedIs::File,
        name: "guide.md".into(),
        from: None,
        open: true,
    };
    w.all[0].add(w.talk, Body::Shared(it));
    room_of(&mut w, &["Ada"], Some(0), vec![]);
    assert!(w.app.desk.room(w.talk).unwrap().agents.is_none());
    assert_eq!(w.rows("@"), ["Person: Owner", "Shared: guide.md"]);
}

// ---- What the second reader of #667 tried.

fn r667_room(names: &[&str]) -> World {
    let mut w = World::new();
    w.all[0].agents[0].can.rooms = true;
    w.app.desk.look_again();
    w.rest();
    let shared = rooms::Shared {
        id: ItemId(uuid::Uuid::from_u128(9)),
        is: rooms::SharedIs::File,
        name: "claude".into(),
        from: None,
        open: true,
    };
    room_of(&mut w, names, None, vec![shared]);
    w
}

fn r667_went(w: &mut World) -> Vec<(usize, String, rooms::Called)> {
    w.app.desk.send(w.talk, None);
    w.rest();
    let all = w.all[0].chosen.last().unwrap().clone();
    all.into_iter().map(|it| (it.at, it.name, it.is)).collect()
}

/// Of two that are written alike the first is deleted: what is left is not the first.
#[test]
fn r667_of_two_written_alike_the_one_that_stays_is_itself() {
    let mut w = r667_room(&["Ada"]);
    let text = calls(&mut w, "@cl", "Shared", "claude", "");
    let text = calls(&mut w, &format!("{text}@cl"), "Agent", "Claude Code", "");
    assert_eq!(text, "@claude @claude ");
    // The first one is marked and deleted.
    w.app.desk.typed(w.talk, "@claude ");
    let went = r667_went(&mut w);
    assert!(
        went.is_empty() || went == [(0, "claude".to_owned(), rooms::Called::Agent("claude".into()))],
        "the file was deleted and the agent stayed, and what goes is {went:?}"
    );
}

/// A message that waited comes back into the box with what was chosen in it.
fn r667_comes_back(stops: bool) {
    let mut w = r667_room(&["claude"]);
    w.all[0].change(w.talk, |it| it.mark = Mark::Working { work: Work::Run });
    let run = Some(RunId(w.all[0].id()));
    let first = w.all[0].item(w.talk, run, Body::Words { text: "I look.".into(), done: true });
    w.all[0].write(vec![], vec![first]);
    w.rest();
    calls(&mut w, "@cl", "Person", "claude", "");
    let text = w.app.desk.paper(w.talk).text.to_owned();
    let text = calls(&mut w, &format!("{text}wants @cl"), "Agent", "Claude Code", "");
    let first = r667_went(&mut w);
    assert_eq!(first.len(), 2);
    let item = w.all[0].file.items[&w.talk].last().unwrap().id;
    if stops {
        w.app.desk.stop(w.talk)
    } else {
        w.app.desk.take_back(w.talk, item)
    }
    w.rest();
    assert_eq!(w.app.desk.paper(w.talk).text, text, "it is back");
    assert_eq!(r667_went(&mut w), first, "stops: {stops}");
}

#[test]
fn r667_a_message_that_waited_comes_back_with_what_was_chosen() {
    r667_comes_back(false);
}

#[test]
fn r667_a_stop_brings_it_back_with_what_was_chosen() {
    r667_comes_back(true);
}

/// And after a restart, and with words in front, and in the middle.
#[test]
fn r667_after_a_restart_it_is_still_chosen() {
    let mut w = r667_room(&["Claude"]);
    let text = calls(&mut w, "hi @cl", "Person", "Claude", "");
    w.rest();
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(w.app.desk.paper(w.talk).text, text);
    w.app.desk.typed(w.talk, &format!("é {text}"));
    assert_eq!(r667_went(&mut w).len(), 1);
}

/// Of the second reader: one goes to the beginning and calls somebody else too, letter by letter as the hand does it.
#[test]
fn reader_a_chosen_name_stays_itself_when_another_is_called_right_before_it() {
    use rooms::Called;
    let mut wrong = vec![];
    for first in ["@Ada ", "@Ada, ", " ", "@Claude "] {
        let mut w = World::new();
        room_of(&mut w, &["Claude", "Ada"], None, vec![]);
        let text = calls(&mut w, "@cl", "Person", "Claude", "say hello");
        let mut typed = String::new();
        for letter in first.chars() {
            typed.push(letter);
            w.app.desk.typed(w.talk, &format!("{typed}{text}"));
        }
        w.app.desk.send(w.talk, None);
        w.rest();
        let all = w.all[0].chosen.last().unwrap().clone();
        let there = all.iter().any(|it| it.at == first.len() && matches!(it.is, Called::Person(_)));
        if !there {
            wrong.push(format!("{first:?} before {text:?}: {all:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Where a name stands, and who that is.
type Stands = (usize, rooms::Called);

/// A room with one person and one file of the same name, and a text in which each is chosen once between these letters.
fn alike(rng: &mut Rng) -> (World, String, Vec<Stands>) {
    let mut w = World::new();
    let file = rooms::Shared {
        id: ItemId(uuid::Uuid::from_u128(9)),
        is: rooms::SharedIs::File,
        name: "Ada".into(),
        from: None,
        open: true,
    };
    room_of(&mut w, &["Ada"], None, vec![file]);
    let desk = &mut w.app.desk;
    let all = desk.room_names(desk.room(w.talk).unwrap(), "ada", false);
    let (mut text, mut chosen) = (letters(rng, 3), vec![]);
    for it in &all {
        let Offered::Calls(is) = &it.is else { continue };
        chosen.push((text.len(), is.clone()));
        text += &format!("@Ada {}", letters(rng, 3));
    }
    assert_eq!(chosen.len(), 2);
    desk.typed(w.talk, &text);
    for ((at, _), it) in chosen.iter().zip(&all) {
        desk.chooses(w.talk, *at, it);
    }
    (w, text, chosen)
}

/// Letters of the names themselves, so that a change can be read in many ways.
fn letters(rng: &mut Rng, most: usize) -> String {
    let n = rng.to(most + 1);
    (0..n).map(|_| ["@", "A", "d", "a", " ", "@Ada ", " @Ada", "\u{e9}"][rng.to(8)]).collect()
}

/// Something is put in or taken out outside of the names: the new words, where the change ended, and where each is then.
fn a_change(rng: &mut Rng, text: &str, chosen: &[Stands]) -> Option<(String, usize, Vec<Stands>)> {
    let places: Vec<_> = text.char_indices().map(|it| it.0).chain([text.len()]).collect();
    let from = places[rng.to(places.len())];
    let to = if rng.one_in(2) { from } else { places[rng.to(places.len())].max(from) };
    let new = letters(rng, 3);
    let now = format!("{}{new}{}", &text[..from], &text[to..]);
    let mut all = vec![];
    for (at, is) in chosen {
        let at = match at + 4 {
            end if end <= from => *at,
            _ if to <= *at => at + new.len() - (to - from),
            _ => return None,
        };
        // A letter right behind it makes it another name.
        if now[at + 4..].starts_with(|c: char| c.is_alphanumeric()) {
            return None;
        }
        all.push((at, is.clone()));
    }
    Some((now, from + new.len(), all))
}

/// Whatever is put in or taken out outside of the names, nobody becomes somebody else, also where the letters are the same.
#[test]
fn a_change_beside_the_names_makes_nobody_somebody_else() {
    changes_beside(false);
}

/// And where the box knows the place of the change, all stay who they are.
#[test]
fn a_change_beside_the_names_leaves_all_of_them_where_the_place_is_known() {
    changes_beside(true);
}

fn changes_beside(known: bool) {
    let mut wrong = vec![];
    for seed in 0..300 {
        let mut rng = Rng(seed);
        let (mut w, mut text, mut chosen) = alike(&mut rng);
        let mut said = vec![text.clone()];
        for _ in 0..12 {
            let Some((now, behind, all)) = a_change(&mut rng, &text, &chosen) else { continue };
            w.app.desk.typed_at(w.talk, &now, known.then_some(behind));
            (text, chosen) = (now, all);
            said.push(text.clone());
        }
        let went: Vec<_> = r667_went(&mut w).into_iter().map(|it| (it.0, it.2)).collect();
        if !went.iter().all(|it| chosen.contains(it)) || known && went.len() < chosen.len() {
            wrong.push(format!("{seed}: {said:?}: {went:?} and not {chosen:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} of 300, first {}", wrong.len(), wrong[0]);
}

/// Its words are changed while it waits, and then it is taken back: who was chosen behind the change is where they are now.
#[test]
fn what_was_chosen_comes_back_out_of_a_message_that_was_changed() {
    let mut w = r667_room(&["claude"]);
    w.all[0].change(w.talk, |it| it.mark = Mark::Working { work: Work::Run });
    let run = Some(RunId(w.all[0].id()));
    let first = w.all[0].item(w.talk, run, Body::Words { text: "I look.".into(), done: true });
    w.all[0].write(vec![], vec![first]);
    w.rest();
    calls(&mut w, "@cl", "Person", "claude", "wants it");
    assert_eq!(r667_went(&mut w).len(), 1);
    let item = w.all[0].file.items[&w.talk].last().unwrap().id;
    assert!(w.app.desk.edit(w.talk, item));
    w.app.desk.edited(w.talk, |it| it.text = format!("Well, {}", it.text));
    w.app.desk.stop(w.talk);
    w.rest();
    assert_eq!(w.app.desk.paper(w.talk).text, "Well, @claude wants it");
    let went = r667_went(&mut w);
    assert!(matches!(&went[..], [(6, _, rooms::Called::Person(_))]), "{went:?}");
}

/// A session with a name of one letter is not named by a file on the drive of that letter.
#[test]
fn a_drive_names_no_session_of_that_letter() {
    let mut w = World::new();
    let one = w.all[0].thread(w.shop, "D");
    w.rest();
    let text = w.take(w.talk, "look at @D");
    assert_eq!(w.app.desk.named(w.talk, &text), [(8..10, format!("nova:{one}"))]);
    assert_eq!(w.app.desk.named(w.talk, "look at @D: now"), [(8..10, format!("nova:{one}"))]);
    for path in ["look at @D:/note.txt", "look at @D:\\note.txt"] {
        assert_eq!(w.app.desk.named(w.talk, path), [], "{path}");
    }
}
