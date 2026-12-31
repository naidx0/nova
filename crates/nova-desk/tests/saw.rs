//! The pictures that an agent looked at last stand under its answer while its steps are put away.
#![allow(clippy::unwrap_used)]

use nova_desk::*;
use nova_model::*;

use crate::sees::World;

struct Turn {
    w: World,
    t: ThingId,
    run: Option<RunId>,
}

impl Turn {
    fn new() -> Self {
        let mut w = World::new(1);
        let t = w.thread(0, "Till");
        let run = Some(RunId(w.all[0].id()));
        Self { w, t, run }
    }

    fn put(&mut self, body: Body) {
        self.w.all[0].now += 1_000;
        let item = self.w.all[0].item(self.t, self.run, body);
        self.w.all[0].write(vec![], vec![item]);
    }

    /// Reads this picture, and its copy is called like that.
    fn reads(&mut self, path: &str, kept: &str) {
        let (target, picture) = (path.into(), Some(kept.into()));
        self.put(Body::Call(Call { tool: Tool::Read, target, picture, state: CallState::Done, ..Call::default() }));
    }

    fn writes(&mut self) {
        let changes = Some(Changes { files: 1, added: 3, removed: 0 });
        let target = "shop/till.ts".into();
        self.put(Body::Call(Call { tool: Tool::Write, target, changes, state: CallState::Done, ..Call::default() }));
    }

    /// Looks at a page.
    fn looks(&mut self, kept: &str, sign_in: Option<bool>) {
        self.put(Body::Did(nova_model::Did {
            what: nova_model::What::Ran,
            thing: None,
            name: "Shop".into(),
            no: None,
            picture: Some(kept.into()),
            sign_in,
            set: None,
            drew: None,
            said: None,
            sorted: None,
            kept: None,
            leads: None,
            shown: false,
        }));
    }

    fn ends(&mut self, says: &str) {
        self.put(Body::Words { text: says.into(), done: true });
        self.put(Body::Ended(Ended { why: Why::Done, took: 94_000, ..Ended::default() }));
        self.w.rest();
    }

    /// The copies that stand under the answer.
    fn saw(&self) -> Vec<String> {
        let all = self.w.rows(self.t).into_iter().filter_map(|it| if let Is::Saw(all) = it { Some(all) } else { None });
        all.flatten().map(|it| it.kept.to_owned()).collect()
    }
}

#[test]
fn none_one_five_and_a_hundred_stand_there_in_their_order() {
    for many in [0, 1, 5, 100] {
        let mut it = Turn::new();
        it.put(Body::Call(Call { tool: Tool::Read, target: "a.ts".into(), state: CallState::Done, ..Call::default() }));
        let all: Vec<_> = (0..many).map(|n| format!("{n}.png")).collect();
        all.iter().for_each(|name| it.reads(&format!("shots/{name}"), name));
        it.ends("It is charged once now.");
        assert_eq!(it.saw(), all);
    }
}

/// What it saw before it changed something looks another way now.
#[test]
fn only_those_since_the_last_change_stand_there_over_the_files() {
    let mut it = Turn::new();
    it.reads("shots/before.png", "before");
    it.writes();
    it.reads("shots/after.png", "after");
    it.ends("It is charged once now.");
    assert_eq!(it.saw(), ["after"]);
    let rows = it.w.rows(it.t);
    assert!(matches!(&rows[..], [Is::Fold { .. }, Is::Words { .. }, Is::Saw(_), Is::Files(_)]), "{rows:?}");
}

/// What is told of the answer stands under the last of it.
#[test]
fn when_it_came_stands_under_the_pictures() {
    let mut it = Turn::new();
    it.reads("shots/till.png", "till");
    it.ends("It is right.");
    let told: Vec<_> = (0..3).map(|at| it.w.app.desk.told(it.t, at).is_some()).collect();
    assert_eq!(told, [false, false, true]);
}

#[test]
fn with_its_steps_open_they_stand_only_there() {
    let mut it = Turn::new();
    it.reads("shots/till.png", "till");
    it.ends("It is right.");
    let fold = it.w.app.desk.row(it.t, 0).unwrap().id;
    it.w.app.desk.unfold(it.t, fold);
    it.w.act();
    assert_eq!(it.saw(), Vec::<String>::new());
    it.w.app.desk.unfold(it.t, fold);
    it.w.act();
    assert_eq!(it.saw(), ["till"]);
}

/// An answer writes the path as it likes. One of the same name in another folder is another one.
#[test]
fn one_that_the_answer_shows_itself_does_not_stand_there_twice() {
    let mut it = Turn::new();
    for name in ["before/till.png", "after/till.png", "The page.png", "small.png"] {
        it.reads(&format!("/work/shop/{name}"), name);
    }
    it.ends("So it is:\n\n![The till](after/till.png)\n\n![](<./The page.png>) and small.png");
    assert_eq!(it.saw(), ["before/till.png", "small.png"]);
}

#[test]
fn a_file_that_was_looked_at_twice_stands_there_as_it_was_last() {
    let mut it = Turn::new();
    it.reads("till.png", "first");
    it.reads("other.png", "other");
    it.reads("till.png", "second");
    it.ends("It is right.");
    assert_eq!(it.saw(), ["other", "second"]);
}

/// Nor one of which nobody knows it, as of one from before.
#[test]
fn no_page_on_which_one_signs_in_stands_there() {
    let mut it = Turn::new();
    it.looks("shop", Some(false));
    it.looks("sign-in", Some(true));
    it.looks("old", None);
    it.ends("It is right.");
    assert_eq!(it.saw(), ["shop"]);
}

/// The tools of some agents bear other names, so a page of Nova can come once more as what "a tool" saw.
#[test]
fn what_another_tool_saw_does_not_stand_there() {
    let mut it = Turn::new();
    it.reads("shots/till.png", "till");
    for (tool, target) in
        [(Tool::Other("browser screenshot".into()), ""), (Tool::Read, "the page"), (Tool::Web, "shop.example")]
    {
        let picture = Some("sign-in".into());
        it.put(Body::Call(Call { tool, target: target.into(), picture, state: CallState::Done, ..Call::default() }));
    }
    it.ends("It is right.");
    assert_eq!(it.saw(), ["till"]);
}

/// Each turn has its own.
#[test]
fn the_next_turn_begins_without_them() {
    let mut it = Turn::new();
    it.reads("a.png", "a");
    it.ends("One.");
    it.run = Some(RunId(it.w.all[0].id()));
    it.put(Body::Call(Call { tool: Tool::Read, target: "b.ts".into(), state: CallState::Done, ..Call::default() }));
    it.ends("Two.");
    assert_eq!(it.saw(), ["a"]);
}
