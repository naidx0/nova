//! What a person sees and does, step by step.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::*;
use nova_model::{
    Row as Fact,
    health::{Span, Used},
    plans::DoPlan,
    tools::{Deed, DoHere, Place},
    *,
};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use uuid::Uuid;
use world::*;

pub struct World {
    pub app: App,
    pub all: Vec<Engine>,
    pub rng: Rng,
}

impl World {
    /// Computers with a workspace "Shop" each, and a window that has seen them.
    pub fn new(count: usize) -> Self {
        let mut all: Vec<_> = (0..count).map(|at| Engine::new(&format!("PC {at}"), 7 + at as u64)).collect();
        for c in &mut all {
            (c.calm, c.part) = (true, 1000);
            c.space("Shop");
        }
        let mut world = Self { app: App::new(count, 1), all, rng: Rng(1) };
        world.rest();
        world
    }

    pub fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    pub fn act(&mut self) {
        self.app.act(&mut self.all);
    }

    /// A thread on a computer, open in the window.
    pub fn thread(&mut self, at: usize, name: &str) -> ThingId {
        let space = self.all[at].spaces()[0];
        let id = self.all[at].thread(space, name);
        self.rest();
        self.app.desk.go(View::Thing(id));
        self.rest();
        id
    }

    pub fn away(&mut self, at: usize) {
        self.app.cut(&mut self.all, at);
        self.act();
    }

    pub fn rows(&self, thing: ThingId) -> Vec<Is<'_>> {
        (0..self.app.desk.rows(thing)).map(|at| self.app.desk.row(thing, at).unwrap().is).collect()
    }

    /// The row that a search for this item ends at.
    fn found(&mut self, thing: ThingId, item: ItemId) -> Option<usize> {
        self.app.shows.clear();
        self.app.desk.go_to(thing, Some(item));
        self.act();
        self.app.shows.iter().find_map(|show| if let Show::At { row, .. } = show { Some(*row) } else { None })
    }

    fn opens(&self, thing: ThingId) -> usize {
        self.app.ups.iter().filter(|up| matches!(up, Up::Open { thing: t, .. } if *t == thing)).count()
    }

    fn closes(&self, thing: ThingId) -> usize {
        self.app.ups.iter().filter(|up| **up == Up::Close { thing }).count()
    }

    fn names(&self) -> Vec<&str> {
        self.app.desk.threads().iter().map(|t| self.app.desk.entry(*t).unwrap().name).collect()
    }

    /// The strip on top: agents, then pages.
    pub fn tabs(&self) -> [Vec<&str>; 2] {
        let side = |strip| self.app.desk.tabs().iter().filter(|t| t.strip == strip).map(|t| t.look.name).collect();
        [side(Strip::Agent), side(Strip::Browser)]
    }

    /// One that I was never in.
    fn thread_behind(&mut self, name: &str) -> ThingId {
        let space = self.all[0].spaces()[0];
        let id = self.all[0].thread(space, name);
        self.rest();
        id
    }

    /// An empty page that makes a thread in this project.
    fn page_in(&mut self, project: WorkspaceId) -> ThingId {
        let new = self.app.desk.new_tab(Strip::Agent);
        self.app.desk.choose_project(new, project);
        new
    }

    /// The agent of this thread wants to know something.
    pub fn asks(&mut self, at: usize, thing: ThingId, text: &str) -> AskId {
        let id = self.all[at].id();
        let options = ["Keep", "Delete"].map(|l| Choice { label: l.into(), note: String::new() }).to_vec();
        let kind = AskKind::Choice { options, many: false, free: true };
        let ask = Ask {
            id: AskId(id),
            kind,
            text: text.into(),
            why: String::new(),
            window: None,
            needs: None,
            would: None,
            helper: None,
            wants: nova_model::Wants::Word,
            state: AskState::Open,
        };
        let mut item = self.all[at].item(thing, None, Body::Ask(ask));
        item.id = ItemId(id);
        self.all[at].write(vec![], vec![item]);
        self.all[at].now += 1000;
        let now = self.all[at].now;
        self.all[at].change(thing, |t| (t.mark, t.touched) = (Mark::Asks, now));
        AskId(id)
    }

    fn put(&mut self, held: Hold, onto: Onto) {
        self.app.desk.put_down(held, onto);
        self.act();
    }

    pub fn press(&mut self, keys: &str) {
        let held = |k: &str| keys.contains(k);
        let name = keys.rsplit('+').next().unwrap();
        let key = Key { ctrl: held("Ctrl"), cmd: false, shift: held("Shift"), alt: held("Alt"), name };
        assert!(self.app.desk.press(key), "{keys} is not known");
        self.act();
    }

    /// The panes that can be seen, in words: what, from the left, from above, how wide, how high, in hundredths.
    fn panes(&self) -> Vec<(View, [u32; 4])> {
        let part = |x: f32| (x * 100.0).round() as u32;
        let area = |a: Area| [part(a.x), part(a.y), part(a.w), part(a.h)];
        self.app.desk.tab().unwrap().panes().iter().map(|p| (p.view, area(p.area))).collect()
    }

    /// The panes with tools, and all that is in them.
    fn tools(&self) -> Vec<Vec<View>> {
        let tab = self.app.desk.tab().unwrap();
        tab.tooled_panes().iter().map(|p| tab.tools(*p).to_vec()).collect()
    }

    fn pane(&self, view: View) -> PaneId {
        self.app.desk.tab().unwrap().pane_of(view).unwrap()
    }

    /// Something of another kind than a thread, from its first word on.
    fn page(&mut self, space: WorkspaceId, name: &str, from: Option<ThingId>) -> ThingId {
        self.page_of(Profile::Agents, space, name, from)
    }

    /// What this thread's agent opened as a tab.
    fn page_alone(&mut self, name: &str, from: ThingId) -> ThingId {
        let space = self.all[0].spaces()[0];
        self.page_with(Profile::Agents, space, name, Some(from), true)
    }

    fn page_of(&mut self, profile: Profile, space: WorkspaceId, name: &str, from: Option<ThingId>) -> ThingId {
        self.page_with(profile, space, name, from, false)
    }

    fn page_with(
        &mut self,
        profile: Profile,
        space: WorkspaceId,
        name: &str,
        from: Option<ThingId>,
        alone: bool,
    ) -> ThingId {
        let id = ThingId(self.all[0].id());
        let kind = Kind::Page { url: format!("https://{name}"), profile };
        let new = Thing::new(id, space, kind, name.into(), self.all[0].now);
        self.all[0].put(Thing { from, with: alone.then_some(id), ..new });
        self.rest();
        id
    }
}

fn call(tool: Tool, target: &str, changes: Option<Changes>) -> Body {
    let (target, result) = (target.into(), String::new());
    Body::Call(Call { out: String::new(), tool, target, result, state: CallState::Done, changes, ..Call::default() })
}

fn said(is: &Is) -> (String, Option<String>, bool, bool) {
    let Is::Said(m) = is else { panic!("not a message: {is:?}") };
    (m.text.into(), m.note.clone(), m.again, m.back)
}

fn changed(added: u32, removed: u32) -> Option<Changes> {
    Some(Changes { files: 1, added, removed })
}

/// A question that was answered is a part of the work, also one that no step tells of.
#[test]
fn an_answered_question_is_put_away_with_the_work() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let ask = Ask {
        id: AskId(w.all[0].id()),
        kind: AskKind::Permission { tool: Tool::Run, target: "npm install".into(), always: true },
        text: "Allow this command?".into(),
        why: String::new(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: nova_model::Wants::Word,
        state: AskState::Answered(Answer::Allow),
    };
    let words = Body::Words { text: "All is well.".into(), done: true };
    let ended = Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
    let all = [call(Tool::Run, "npm test", None), Body::Ask(ask), words, ended].map(|body| w.all[0].item(t, run, body));
    w.all[0].write(vec![], all.into());
    w.rest();
    let rows = w.rows(t);
    assert!(matches!(rows[..], [Is::Fold { .. }, Is::Words { .. }]), "{rows:?}");
}

/// A chart, a table or cards in the middle of the work are for the person, so no line hides them.
#[test]
fn what_an_agent_showed_stays_in_sight_when_the_turn_is_over() {
    for part in [
        "```mermaid\npie\n\"a\" : 1\n```",
        "**Bread**\n\n:::cards\n:::card Rye\n:::\n:::",
        "**Bread**\n\n| a | b |\n|---|---|\n| 1 | 2 |",
        "| a |\n|---|\n| 1 |",
    ] {
        let mut w = World::new(1);
        let t = w.thread(0, "Orders");
        let run = Some(RunId(w.all[0].id()));
        let words = |text: &str| Body::Words { text: text.into(), done: true };
        let ended = Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
        let all = [
            words("I look."),
            call(Tool::Run, "ls", None),
            words(part),
            call(Tool::Run, "pwd", None),
            words("**Good.** So it is."),
            ended,
        ];
        let all = all.map(|body| w.all[0].item(t, run, body));
        w.all[0].write(vec![], all.into());
        w.rest();
        let rows = w.rows(t);
        assert!(
            matches!(rows[..], [Is::Fold { .. }, Is::Words { text, .. }, Is::Words { text: "**Good.** So it is.", .. }] if text == part),
            "{rows:?}"
        );
    }
}

/// A command that was cut off says so and is not shown as one that went wrong.
#[test]
fn a_command_that_was_cut_off_did_not_go_wrong() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let mut of = |state| {
        let mut body = call(Tool::Run, "sleep 60", None);
        if let Body::Call(call) = &mut body {
            (call.state, call.result) = (state, "[Request interrupted]".into());
        }
        // Words behind it, so that the next one is no stretch of work with it.
        let all = [body, Body::Words { text: "So.".into(), done: true }].map(|body| w.all[0].item(t, run, body));
        w.all[0].write(vec![], all.into());
        w.rest();
        // The one before is folded once the next one is there (99, #743).
        let rows = w.rows(t);
        let live = rows.iter().rev().find_map(|it| if let Is::Live { it, .. } = it { Some(it) } else { None });
        let it = live.expect("its line");
        [it.words(), &it.wrong, &it.came].map(str::to_owned)
    };
    // "A command without words of its own shows itself" (LEAD, 31 December, #730). It said that it worked in the terminal.
    assert_eq!(of(CallState::Failed), ["sleep 60", "failed", ""]);
    // Perhaps it never ran, so nobody says that it did.
    assert_eq!(of(CallState::CutOff), ["sleep 60", "", "stopped"]);
}

/// It ran, nobody pressed stop, and nothing went wrong with it: a clock was over. That stands there in a story, too.
#[test]
fn a_command_that_the_clock_ended_says_whose_clock_it_was() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let result = "Stopped after 2 hours by Claude Code's time limit";
    let mut body = call(Tool::Run, "make all", None);
    if let Body::Call(call) = &mut body {
        (call.state, call.result, call.took) = (CallState::CutOff, result.into(), Some(7_200_000));
    }
    let failed = Body::Call(Call {
        tool: Tool::Run,
        target: "make".into(),
        state: CallState::Failed,
        result: "exit 2".into(),
        ..Call::default()
    });
    let ended = Body::Ended(Ended { took: 9_000, ..Ended::default() });
    let all = [
        body,
        Body::Words { text: "So.".into(), done: true },
        failed,
        Body::Words { text: "No.".into(), done: true },
        ended,
    ];
    let all = all.map(|body| w.all[0].item(t, run, body));
    let id = all[0].id;
    w.all[0].write(vec![], all.into());
    w.rest();
    // The work of a turn that is over stands behind one line, then in chapters, then in steps.
    for _ in 0..3 {
        let shut = |is: &Is| {
            matches!(is, Is::Fold { open: false, .. } | Is::Head { open: false, .. } | Is::Quiet { open: false, .. })
        };
        let rows = (0..w.app.desk.rows(t)).filter_map(|at| w.app.desk.row(t, at));
        let ids: Vec<_> = rows.filter(|row| shut(&row.is)).map(|row| row.id).collect();
        ids.into_iter().for_each(|id| w.app.desk.unfold(t, id));
        w.act();
    }
    let rows = w.rows(t);
    let work = |it: &Is| if let Is::Live { it, .. } = it { Some((it.came.clone(), it.wrong.clone())) } else { None };
    let all: Vec<_> = rows.iter().filter_map(work).collect();
    assert_eq!(all, [(result.into(), String::new()), (String::new(), "exit 2".into())]);
    assert_eq!(w.app.desk.ended_command(t, id).unwrap(), result);
}

/// What one reads above the box is what it does and since when: of several things that run the last, the words that come,
/// or that it thinks. The talk says the newest of it in words, and no command.
#[test]
fn what_it_does_is_said_by_its_name() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let calls = |tool, target: &str, state, out: &str| {
        let (target, out) = (target.into(), out.into());
        Body::Call(Call { tool, target, result: String::new(), out, state, took: Some(400), ..Call::default() })
    };
    // A new one, or another state of the one at this place.
    let put = |w: &mut World, at: Option<usize>, body| {
        w.all[0].now += 1_000;
        let item = match at {
            Some(at) => Item { body, ..w.all[0].file.items[&t][at].clone() },
            None => w.all[0].item(t, run, body),
        };
        w.all[0].write(vec![], vec![item]);
        w.rest();
    };
    let from = w.all[0].now;
    let says = |w: &World| w.app.desk.at_work(t).map(|(at, says)| (at - from, says)).unwrap();
    let is = |at: i64, says: &str| (at, says.to_owned());
    let (running, done) = (CallState::Running, CallState::Done);
    w.all[0].change(t, |t| t.mark = Mark::Working { work: Work::Run });
    put(&mut w, None, calls(Tool::Run, "npm run build", running, "one\n  two of nine \n\n"));
    assert_eq!(says(&w), is(1_000, "Working"));
    assert_eq!((goes(&w, t), w.rows(t).len()), (vec!["Build the project".to_owned()], 1));
    assert_eq!(w.app.desk.prints(t), Some(("npm run build", "one\n  two of nine")));
    put(&mut w, None, calls(Tool::Write, "", running, ""));
    assert_eq!(says(&w), is(1_000, "Working"));
    put(&mut w, Some(1), calls(Tool::Write, "src/send.ts", running, ""));
    assert_eq!(says(&w), is(1_000, "Working"));
    put(&mut w, None, calls(Tool::Write, "src/pay.ts", running, ""));
    assert_eq!(says(&w).1, "Working");
    put(&mut w, Some(1), calls(Tool::Write, "src/send.ts", done, "+a"));
    put(&mut w, Some(2), calls(Tool::Write, "src/pay.ts", done, "+a"));
    assert_eq!(says(&w), is(1_000, "Working"), "it runs all the time");
    assert_eq!(
        goes(&w, t),
        ["Build the project", "Edit send.ts", "Edit pay.ts"],
        "the last three stand (#755, number 182)"
    );
    let Body::Call(built) = calls(Tool::Run, "npm run build", done, "built in 7 s") else { unreachable!() };
    put(&mut w, Some(0), Body::Call(Call { took: Some(7_000), ..built }));
    assert_eq!(says(&w), is(1_000, "Working"), "also between two steps");
    let Body::Call(dev) = calls(Tool::Run, "npm run dev", running, "Ready on port 3000") else { unreachable!() };
    put(&mut w, None, Body::Call(Call { behind: true, ..dev }));
    let above = (says(&w).1, w.app.desk.prints(t));
    assert_eq!(above, ("Thinking".into(), None), "what runs on behind it has a line of its own");
    put(&mut w, None, Body::Thought { text: "**The tests**\nThey call it twice.".into(), took: None });
    assert_eq!(says(&w).1, "Thinking");
    put(&mut w, None, calls(Tool::Agent, "Looks at the tests", running, ""));
    assert_eq!(says(&w).1, "Waiting for Looks at the tests");
    put(&mut w, None, Body::Words { text: "I".into(), done: false });
    // "The clock over the box jumps to 0 s when the answer begins. The time of the turn goes on until its end" (#730).
    assert_eq!(says(&w), is(1_000, "Writing"));
    // The end of its turn comes before the list hears of it: nothing is done any more, so both change in one picture.
    put(&mut w, None, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    assert_eq!((w.app.desk.at_work(t), w.app.desk.paper(t).works), (None, true));
}

/// The line over the box says "Working", "Thinking" or "Writing", and names no step: that stands in the talk, and is said once (LEAD,
/// 1 January, #755). Until 0.0.14 it said the words of the step (#730).
/// Only a request that nothing has come back from waits for the model. With whatever stands last in the talk: words that
/// wait, a note, a step that is over, a command or a helper behind.
#[test]
fn it_waits_for_the_model_only_until_something_came_back() {
    let said = |text: &str, sent| {
        Body::Said(Said {
            by: Who::Me,
            text: text.into(),
            files: vec![],
            pick: None,
            sent,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    let words = |done| Body::Words { text: "Half of it".into(), done };
    let calls = |tool, target: &str, state, behind| {
        Body::Call(Call { tool, target: target.into(), state, behind, ..Call::default() })
    };
    let (running, done) = (CallState::Running, CallState::Done);
    let (first, waits) = (|| said("One", Sent::Taken), || said("Two", Sent::Waiting));
    let thought = |took| Body::Thought { text: "Hm".into(), took };
    let cases = [
        ("sent, nothing back", vec![said("One", Sent::Starting)], "Waiting for the model"),
        ("taken, nothing back", vec![first()], "Waiting for the model"),
        ("nothing back, and more waits", vec![first(), waits()], "Waiting for the model"),
        ("an answer comes, words wait", vec![first(), words(false), waits()], "Writing"),
        ("an answer comes, words went into it", vec![first(), words(false), said("Two", Sent::Taken)], "Writing"),
        ("an answer comes, a note", vec![first(), words(false), Body::Note("Its memory is short.".into())], "Writing"),
        ("an answer pauses", vec![first(), words(true)], "Thinking"),
        ("it thinks, words wait", vec![first(), thought(None), waits()], "Thinking"),
        ("it has thought", vec![first(), thought(Some(400))], "Thinking"),
        ("a command runs, words wait", vec![first(), calls(Tool::Run, "npm test", running, false), waits()], "Working"),
        ("a command is over", vec![first(), calls(Tool::Run, "npm test", done, false)], "Working"),
        ("a command runs behind", vec![first(), calls(Tool::Run, "npm run dev", running, true)], "Thinking"),
        (
            "a tool nobody knows runs",
            vec![first(), calls(Tool::Other("frobnicate".into()), "", running, false), waits()],
            "Working",
        ),
        ("a helper works", vec![first(), calls(Tool::Agent, "Tests", running, false), waits()], "Waiting for Tests"),
        (
            "a helper works behind",
            vec![first(), calls(Tool::Agent, "Tests", running, true), waits()],
            "Waiting for Tests",
        ),
        (
            "a helper works behind, and it does something itself",
            vec![first(), calls(Tool::Agent, "Tests", running, true), calls(Tool::Read, "pay.ts", done, false)],
            "Working",
        ),
        ("something newer than this window", vec![first(), Body::Unknown(serde_json::json!({"new": 1}))], "Thinking"),
    ];
    let mut wrong = vec![];
    for (case, items, should) in cases {
        let mut w = World::new(1);
        let t = w.thread(0, "Uploads");
        let run = Some(RunId(w.all[0].id()));
        w.all[0].change(t, |it| (it.mark, it.line) = (Mark::Working { work: Work::Think }, "Working".into()));
        for body in items {
            w.all[0].now += 1_000;
            let run = run.filter(|_| !matches!(&body, Body::Said(it) if it.sent == Sent::Waiting));
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
        }
        w.rest();
        let says = w.app.desk.at_work(t).map(|it| it.1).unwrap_or_default();
        if says != should {
            wrong.push(format!("{case}: {says:?}, not {should:?}"));
        }
    }
    // The engine says it of the session: in the talk nothing stands for it until it is over.
    for ended in [true, false] {
        let mut w = World::new(1);
        let t = w.thread(0, "Uploads");
        let run = Some(RunId(w.all[0].id()));
        w.all[0]
            .change(t, |it| (it.mark, it.line) = (Mark::Working { work: Work::Think }, "Shortening its memory".into()));
        let mut all = vec![first(), words(true)];
        all.extend(ended.then(|| Body::Ended(Ended { why: Why::Done, ..Ended::default() })));
        for body in all {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
        }
        w.rest();
        let says = w.app.desk.at_work(t).map(|it| it.1).unwrap_or_default();
        if says != "Compacting memory" {
            wrong.push(format!("it shortens, turn over {ended}: {says:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// Of a thought without words and of a request that is sent again only the engine tells: nothing in the talk stands for them.
/// Whatever does stand there says more.
#[test]
fn that_it_thinks_without_words_is_said() {
    let work = |work| Mark::Working { work };
    for line in ["Thinking", "Looking at the project", "The model didn't respond. Trying again"] {
        let mut w = World::new(1);
        let t = w.thread(0, "Uploads");
        let run = Some(RunId(w.all[0].id()));
        let said = Body::Said(Said {
            by: Who::Me,
            text: "One".into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        });
        let item = w.all[0].item(t, run, said);
        w.all[0].write(vec![], vec![item]);
        w.all[0].change(t, |it| (it.mark, it.line) = (work(Work::Think), line.into()));
        w.rest();
        assert_eq!(w.app.desk.at_work(t).unwrap().1, line);
        let runs = Body::Call(Call {
            tool: Tool::Run,
            target: "npm test".into(),
            state: CallState::Running,
            ..Call::default()
        });
        let item = w.all[0].item(t, run, runs);
        w.all[0].write(vec![], vec![item]);
        w.rest();
        assert_eq!(w.app.desk.at_work(t).unwrap().1, "Working", "after {line}");
    }
}

/// For how long nothing came is known of a command that printed and of a thought. Where that is as old as the work itself
/// its own time says it.
#[test]
fn how_long_nothing_came_is_known() {
    let min = 60_000;
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let began = w.all[0].now;
    let runs = |said| {
        Body::Call(Call {
            tool: Tool::Run,
            target: "npm test".into(),
            out: "one".into(),
            said,
            state: CallState::Running,
            ..Call::default()
        })
    };
    let item = w.all[0].item(t, run, runs(None));
    w.all[0].write(vec![], vec![item]);
    let item = w.all[0].file.items[&t][0].clone();
    w.all[0].change(t, |it| (it.mark, it.line) = (Mark::Working { work: Work::Run }, "Running npm test".into()));
    w.rest();
    assert_eq!(w.app.desk.heard(t), None, "it has printed nothing");
    for (said, heard) in [(began + 1_000, None), (began + 7 * min, Some(began + 7 * min))] {
        w.all[0].write(vec![], vec![Item { body: runs(Some(said)), ..item.clone() }]);
        w.rest();
        assert_eq!(w.app.desk.heard(t), heard);
    }
    let over = Body::Call(Call {
        state: CallState::Done,
        took: Some(8 * min),
        ..call_of(&Item { body: runs(None), ..item.clone() })
    });
    w.all[0].write(vec![], vec![Item { body: over, ..item }]);
    w.all[0].change(t, |it| {
        (it.mark, it.line, it.did) = (Mark::Working { work: Work::Think }, "Thinking".into(), Some(began + 12 * min))
    });
    w.rest();
    assert_eq!((w.app.desk.at_work(t).unwrap().1, w.app.desk.heard(t)), ("Thinking".into(), Some(began + 12 * min)));
}

/// Forty help. Its line in the list has one word for them: who needs the person, else who failed, else how many work.
#[test]
fn the_line_of_a_swarm_says_in_one_word_who_needs_the_person_or_failed() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let space = w.all[0].spaces()[0];
    w.all[0].change(t, |it| {
        (it.mark, it.line) = (Mark::Working { work: Work::Think }, "Working".into());
        it.times.note(&it.mark, it.made);
    });
    let all: Vec<_> = (0..40)
        .map(|n| {
            let id = w.all[0].thread(space, &format!("Shop {n}"));
            w.all[0].change(id, |it| {
                (it.from, it.inside, it.mark, it.line) =
                    (Some(t), true, Mark::Working { work: Work::Run }, format!("Running {n}"))
            });
            id
        })
        .collect();
    w.rest();
    let says = |w: &World| (w.app.desk.who_helps(t), w.app.desk.entry(t).unwrap().line);
    assert_eq!(
        says(&w),
        ("40 helpers".into(), "40 helpers working".into()),
        "what the newest of so many does changes all the time"
    );
    w.all[0].change(all[3], |it| it.fails("The till is shut.".into()));
    w.all[0].change(all[30], |it| it.fails("The till is shut.".into()));
    w.rest();
    assert_eq!(says(&w).0, "2 failed");
    w.all[0].change(all[17], |it| it.mark = Mark::Asks);
    w.rest();
    assert_eq!(says(&w).0, "1 needs you");
    w.all[0].change(all[17], |it| it.mark = Mark::Working { work: Work::Think });
    w.all[0].change(all[3], |it| it.settle(true));
    w.all[0].change(all[30], |it| it.settle(true));
    w.rest();
    assert_eq!(says(&w).0, "38 helpers", "the person has decided");
}

/// It says something: what it did before that is one line from then on.
fn speaks(w: &mut World, t: ThingId, run: Option<RunId>) -> Item {
    let item = w.all[0].item(t, run, Body::Words { text: "So it is.".into(), done: true });
    w.all[0].write(vec![], vec![item]);
    w.rest();
    w.all[0].file.items[&t].last().unwrap().clone()
}

/// Words that came to nothing: the work before them goes on.
fn unsaid(w: &mut World, item: Item) {
    w.all[0].write(vec![], vec![Item { body: Body::Words { text: String::new(), done: true }, ..item }]);
    w.rest();
}

/// The steps that stand in the talk, as one reads them.
fn steps(w: &World, t: ThingId) -> Vec<String> {
    let step = |is: Is| {
        let Is::Work(l) = is else { return None };
        let times = if l.times > 1 { format!(", {} times", l.times) } else { String::new() };
        Some(format!("{} {}{times}", l.verb, l.thing).trim().into())
    };
    w.rows(t).into_iter().filter_map(step).collect()
}

/// Opens each quiet line of work, as a press does.
fn opens_all(w: &mut World, t: ThingId) {
    let shut = |at: &usize| {
        matches!(w.app.desk.row(t, *at).unwrap().is, Is::Quiet { open: false, .. } | Is::Head { open: false, .. })
    };
    let ids: Vec<_> = (0..w.app.desk.rows(t)).filter(shut).map(|at| w.app.desk.row(t, at).unwrap().id).collect();
    ids.into_iter().for_each(|id| w.app.desk.unfold(t, id));
    w.act();
}

/// A step as its line says it, and what came of it.
fn did_of(row: &Is) -> Option<String> {
    let Is::Live { it, .. } = row else { return None };
    let came = if it.wrong.is_empty() { &it.came } else { &it.wrong };
    Some(if came.is_empty() { it.says.clone() } else { format!("{}: {came}", it.says) })
}

/// What it does, as the talk says it.
fn goes(w: &World, t: ThingId) -> Vec<String> {
    let lines = w.rows(t).into_iter().filter_map(|is| if let Is::Live { it, .. } = is { Some(it) } else { None });
    lines.map(|it| format!("{} {}", it.who, it.says).trim().to_owned()).collect()
}

/// While it works each step has its line between its words. Done, all of it is behind one line over the last words, and a press
/// shows it again.
#[test]
fn what_it_did_is_told_in_full_and_put_away_when_it_is_done() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let add = |w: &mut World, body| {
        w.all[0].now += 1_000;
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    };
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let ended = |why| Body::Ended(Ended { why, took: 9_000, ..Ended::default() });
    add(&mut w, words("I look."));
    for file in ["a.ts", "b.ts", "a.ts"] {
        add(&mut w, call(Tool::Read, file, None));
    }
    add(&mut w, words("It is in send.ts."));
    add(&mut w, call(Tool::Write, "src/send.ts", changed(40, 17)));
    let mut failed = call(Tool::Run, "npm test", None);
    if let Body::Call(call) = &mut failed {
        call.state = CallState::Failed;
    }
    add(&mut w, failed);
    add(&mut w, words("Six times smaller."));
    let quiet = |w: &World| {
        let says = |is: Is| if let Is::Quiet { says, .. } = is { Some(says.to_owned()) } else { None };
        w.rows(t).into_iter().filter_map(says).collect::<Vec<_>>()
    };
    assert_eq!(
        (quiet(&w), w.rows(t).len()),
        (vec![], 5),
        "the line that counts comes with the fourth step (#755, number 182)"
    );
    // The first and the last that stand together know that they are.
    let head = w.app.desk.row(t, 0).unwrap().id;
    w.app.desk.unfold(t, head);
    w.act();
    let ends = |w: &World| (0..w.app.desk.rows(t)).map(|at| w.app.desk.step(t, at)).collect::<Vec<_>>();
    let (first, last) = (Some([true, false]), Some([false, true]));
    assert_eq!(ends(&w), [None, Some([true, true]), None, first, last, None], "three reads are one line there");
    // A press opens one step, and only that one is drawn again.
    w.app.shows.clear();
    w.app.desk.unfold(t, w.app.desk.row(t, 4).unwrap().id);
    w.act();
    assert_eq!(w.app.shows, [Show::Rows { thing: t, splice: Splice { at: 4, gone: 1, new: 1 } }]);
    assert!(matches!(&w.rows(t)[4], Is::Live { it, .. } if it.open.is_some()));
    w.app.desk.unfold(t, w.app.desk.row(t, 4).unwrap().id);
    w.app.desk.unfold(t, head);

    add(&mut w, ended(Why::Done));
    let card = nova_desk::File { path: "src/send.ts".into(), added: 40, removed: 17, new: false };
    let away =
        // Once it is open the head of that part says it, and not both (#755, number 182).
        |open| Is::Fold {
            took: 9_000,
            about: "Ran tests, edited send.ts, read 2 files",
            failed: if open { "" } else { "1 failed" },
            open,
        };
    let last = Is::Words { text: "Six times smaller.", live: false };
    assert_eq!(w.rows(t), [away(false), last, Is::Files(&[card])], "what failed is said in its line (99, #743)");
    let id = w.app.desk.row(t, 0).unwrap().id;
    w.app.desk.unfold(t, id);
    w.act();
    // Who opens it finds the heads that stood there, with the same words (#755, number 182).
    let head = |says, wrong, figure| Is::Head { says, works: false, wrong, figure, changes: None, open: false };
    assert_eq!(w.rows(t)[..2], [away(true), head("I look.", false, "2 files read")]);
    // "A press opens the chapters, each shut, and a press on one opens it" (99, #743).
    let Is::Head { says: "It is in send.ts.", wrong: true, figure: "1 failed", open: false, .. } = w.rows(t)[2] else {
        panic!("{:?}", w.rows(t))
    };
    w.app.desk.unfold(t, w.app.desk.row(t, 2).unwrap().id);
    w.act();
    let did: Vec<_> = w.rows(t).iter().filter_map(did_of).collect();
    assert_eq!(did, ["Edit send.ts", "Run tests: failed"]);
    w.app.desk.unfold(t, id);
    w.act();
    assert_eq!(w.rows(t).len(), 3);

    // One that was stopped is over as well, and says so.
    add(&mut w, call(Tool::Read, "c.ts", None));
    add(&mut w, words("I would"));
    add(&mut w, ended(Why::Stopped));
    let rows = w.rows(t);
    assert!(matches!(&rows[3..], [Is::Fold { about: "Read c.ts", .. }, Is::Words { .. }, Is::Over(..)]), "{rows:?}");
    // Work behind the only words is put away behind them, and the words stay.
    add(&mut w, words("Good."));
    add(&mut w, call(Tool::Read, "d.ts", None));
    add(&mut w, ended(Why::Done));
    let rows = w.rows(t);
    assert!(matches!(&rows[6..], [Is::Words { text: "Good.", .. }, Is::Fold { took: 9_000, .. }]), "{rows:?}");
}

/// Whoever is at work in one thread, and what its rows say: how deep, and of the line of activity its words and lines.
struct Works(World, ThingId, Option<RunId>);

impl Works {
    fn new() -> Self {
        let mut w = World::new(1);
        let (t, run) = (w.thread(0, "Uploads"), Some(RunId(w.all[0].id())));
        Self(w, t, run)
    }

    fn add(&mut self, body: Body) -> Item {
        let Self(w, t, run) = self;
        w.all[0].now += 1_000;
        w.app.now += 1_000;
        let item = w.all[0].item(*t, *run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
        w.all[0].file.items[t].last().unwrap().clone()
    }

    fn ends(&mut self, item: &Item, state: CallState) {
        let mut item = item.clone();
        if let Body::Call(call) = &mut item.body {
            (call.state, call.took) = (state, Some(900));
        }
        self.0.all[0].write(vec![], vec![item]);
        self.0.rest();
    }

    fn says(&mut self, text: &str) {
        self.add(Body::Words { text: text.into(), done: true });
    }

    fn press(&mut self, at: usize) {
        let id = self.0.app.desk.row(self.1, at).unwrap().id;
        self.0.app.desk.unfold(self.1, id);
        self.0.act();
    }

    fn sees(&self) -> Vec<String> {
        let desk = &self.0.app.desk;
        let lines = |it: Option<Changes>| it.map_or(String::new(), |it| format!(" +{} -{}", it.added, it.removed));
        let row = |at| {
            let row = desk.row(self.1, at).unwrap();
            let says = match row.is {
                Is::Rest { about, open, .. } => format!("{}{about}", if open { "v " } else { "> " }),
                Is::Live { it, .. } => format!("{} {}", it.who, it.says).trim().to_owned(),
                Is::Quiet { says, figure, open, .. } => {
                    format!("{}{says} {figure}", if open { "v " } else { "> " }).trim_end().to_owned()
                }
                Is::Thinks { text, .. } => format!("thinks {text}"),
                Is::Work(it) => {
                    let more = if it.live { "..." } else { "" };
                    format!("{} {}{more}", it.verb, it.thing).trim().to_owned()
                }
                Is::Words { text, .. } | Is::Head { says: text, .. } => format!("\"{text}\""),
                Is::Passed { all, open } => {
                    let one = |it: &nova_desk::Talk| {
                        format!("{}: {} ({})", desk.name_then(it.other, ""), it.newest.line, it.many)
                    };
                    let all = all.iter().map(one).collect::<Vec<_>>().join(" / ");
                    format!("{}{all}", if open { "v " } else { "> " })
                }
                it => format!("{it:?}"),
            };
            format!("{}{says}", "  ".repeat(usize::from(row.inside.saturating_sub(1))))
        };
        (0..desk.rows(self.1)).map(row).collect()
    }
}

fn runs(tool: Tool, target: &str) -> Body {
    let Body::Call(call) = call(tool, target, None) else { unreachable!() };
    Body::Call(Call { state: CallState::Running, ..call })
}

/// "Everything that happens streams" (the owner, #730): each step has the line under the one that counts while it runs, and until the
/// next one is there. Until 0.0.11 each stayed to the end of the turn. Now "after a step is done it should be folded" (99, #743).
#[test]
fn every_step_has_the_line_and_goes_into_the_one_that_counts() {
    let mut w = Works::new();
    w.says("I look.");
    for n in 0..15 {
        w.add(call(Tool::Write, &format!("{n}.ts"), changed(1, 0)));
        // One alone says what its own line said.
        let before = match n {
            0..3 => vec![],
            3 => vec!["  > Edit 0.ts".into()],
            n => vec![format!("  > Changed {} files", n - 2)],
        };
        let last = (n.max(2) - 2..=n).map(|n| format!("  Edit {n}.ts")).collect();
        assert_eq!(w.sees(), [vec!["\"I look.\"".to_owned()], before, last].concat());
    }
    let now = w.add(runs(Tool::Run, "npm test"));
    let all = ["\"I look.\"", "  > Changed 13 files", "  Edit 13.ts", "  Edit 14.ts", "  Run tests"];
    assert_eq!(w.sees(), all);
    w.ends(&now, CallState::Done);
    assert_eq!(w.sees(), all, "nothing moves with its end");
    w.add(call(Tool::Run, "npm test", None));
    assert_eq!(w.sees(), [all[0], "  > Changed 14 files", all[3], all[4], all[4]]);
}

/// What a command says stands under its step while it runs, and under one that failed why. What was read or changed, and what went
/// well, has no lines: what came of it stands at the right (#755, number 182).
#[test]
fn only_what_runs_or_failed_has_lines_under_it() {
    let mut w = Works::new();
    let says = |w: &mut Works, tool, of: &str, out: &str, state| {
        let Body::Call(call) = call(tool, of, None) else { unreachable!() };
        w.add(Body::Call(Call { out: out.into(), state, ..call }))
    };
    let open = |w: &Works| -> Vec<(String, Vec<String>)> {
        let one = |it: &Is| match it {
            Is::Live { it, .. } if !it.last.is_empty() => Some((it.says.clone(), it.last.clone())),
            _ => None,
        };
        w.0.rows(w.1).iter().filter_map(one).collect()
    };
    let tests = |all: &[&str]| ("Run tests".to_owned(), all.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>());
    let run = says(&mut w, Tool::Run, "npm test", "1\n2\n3\n\n4\n5\n6\n7", CallState::Running);
    assert_eq!(open(&w), [tests(&["7"])], "its newest line");
    w.ends(&run, CallState::Done);
    assert_eq!(open(&w), []);
    w.ends(&run, CallState::Failed);
    let why = tests(&["4", "5", "6", "7"]);
    assert_eq!(open(&w), [why.clone()], "its last lines, as many as a phone gets");
    says(&mut w, Tool::Read, "a.ts", "All of a.ts", CallState::Done);
    says(&mut w, Tool::Write, "a.ts", "@@ 1\n one\n+two\n-three", CallState::Done);
    assert_eq!(open(&w), [why], "and it stays as long as its line is in sight");
}

/// A press on the line of a step shows all of it, and the next one puts it back as it was. It stays open while more comes.
#[test]
fn a_press_on_a_step_shows_all_of_it_and_the_next_is_as_before() {
    let mut w = Works::new();
    for n in 0..12 {
        w.add(call(Tool::Write, &format!("{n}.ts"), changed(1, 0)));
    }
    let open = |w: &Works| -> Vec<String> {
        let one =
            |it: &Is| if let Is::Live { it, .. } = it { it.open.as_ref().map(|it| it.whole.clone()) } else { None };
        w.0.rows(w.1).iter().filter_map(one).collect()
    };
    w.press(1);
    assert_eq!((open(&w), w.sees().len()), (vec!["9.ts".to_owned()], 4));
    for n in 0..3 {
        w.add(call(Tool::Write, &format!("more{n}.ts"), None));
    }
    // What one opened by hand stays (99, #743), and what came after it goes on.
    assert_eq!((open(&w), w.sees().len()), (vec!["9.ts".to_owned()], 5), "{:?}", w.sees());
    let at = w.0.rows(w.1).iter().position(|it| matches!(it, Is::Live { it, .. } if it.open.is_some())).unwrap();
    w.press(at);
    assert!(open(&w).is_empty());
}

/// What it did last stays also when it speaks, until it does something else. With its end all of it is one line.
#[test]
fn what_it_did_stays_when_it_speaks_and_is_one_line_once_it_is_done() {
    let mut w = Works::new();
    for n in 0..8 {
        w.add(call(Tool::Write, &format!("{n}.ts"), changed(1, 0)));
    }
    let steps = w.sees();
    assert_eq!(steps, ["  > Changed 5 files", "  Edit 5.ts", "  Edit 6.ts", "  Edit 7.ts"]);
    w.says("I see.");
    assert_eq!(w.sees(), [&steps[..], &["\"I see.\"".into()]].concat());
    w.add(call(Tool::Write, "a.ts", None));
    w.add(call(Tool::Read, "b.ts", None));
    assert_eq!(w.sees(), ["  > Changed 8 files", "\"I see.\"", "  Edit a.ts", "  Read b.ts"]);
    w.says("Mended.");
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    assert!(
        matches!(w.0.rows(w.1)[..], [Is::Fold { took: 9_000, .. }, Is::Words { .. }, Is::Files(_)]),
        "{:?}",
        w.sees()
    );
}

/// Thoughts in a row stand under each other as they came, and an empty one is none.
#[test]
fn an_empty_thought_between_others_has_no_line() {
    let mut w = Works::new();
    w.add(call(Tool::Read, "a.ts", None));
    for (text, took) in [("First this.", 2_000), ("", 500), ("Then that.", 3_000)] {
        w.add(Body::Thought { text: text.into(), took: Some(took) });
    }
    w.add(call(Tool::Read, "b.ts", None));
    w.says("So.");
    shut(&mut w, Why::Done);
    w.press(0);
    let all = ["  Read a.ts", "  thinks First this.", "  thinks Then that.", "  Read b.ts", "\"So.\""];
    assert_eq!(w.sees()[1..], all);
}

/// A helper that is done is a step like the others: the run goes on around it.
#[test]
fn a_helper_that_ends_does_not_cut_a_run_in_two() {
    let mut w = Works::new();
    w.add(call(Tool::Read, "a.ts", None));
    w.add(call(Tool::Read, "b.ts", None));
    let helper = w.add(runs(Tool::Agent, "Check the prices"));
    w.ends(&helper, CallState::Done);
    w.add(call(Tool::Read, "c.ts", None));
    w.add(call(Tool::Read, "d.ts", None));
    w.add(runs(Tool::Run, "npm test"));
    opens_all(&mut w.0, w.1);
    let steps = ["  Read a.ts", "  Read b.ts", "  Asked Check the prices", "  Read c.ts", "  Read d.ts"];
    assert_eq!(w.sees()[1..6], steps, "each where it was done");
}

/// Between two sentences one line counts what is done, the last step stands under it, and a press on that shows what it did.
#[test]
fn work_that_stands_together_is_a_line_for_each_step() {
    let mut w = Works::new();
    w.says("I look.");
    let one = w.add(runs(Tool::Read, "src/a.ts"));
    assert_eq!(w.sees()[1..], ["  Read a.ts"]);
    w.ends(&one, CallState::Done);
    assert_eq!(w.sees()[1..], ["  Read a.ts"], "nothing moves when it is over");
    w.add(call(Tool::Search, "order", None));
    let build = w.add(runs(Tool::Run, "npm run build"));
    w.ends(&build, CallState::Done);
    for n in 0..37 {
        let tool = [Tool::Read, Tool::Run, Tool::Search][n % 3].clone();
        let it = w.add(runs(tool, &format!("it {n}")));
        assert_eq!(w.sees().len(), 5, "after {n}");
        w.ends(&it, CallState::Done);
    }
    w.add(call(Tool::Write, "pay.ts", changed(4, 1)));
    w.says("Now I mend it.");
    let all = w.sees();
    assert_eq!(all.len(), 6);
    assert_eq!(
        all[1..5],
        [
            "  > Read 13 files, searched 12 times, ran 13 commands",
            "  Search for it 35",
            "  Read it 36",
            "  Edit pay.ts"
        ]
    );
    let open = |w: &Works| matches!(&w.0.rows(w.1)[4], Is::Live { it, .. } if it.open.is_some());
    w.press(4);
    assert!(open(&w));
    w.press(4);
    assert!(!open(&w));
    assert_eq!(w.sees(), all);
}

/// Who reads further up and leaves finds what they read when they come back, as if they had stayed (130). Who read the end finds
/// the work folded.
#[test]
fn the_work_that_somebody_was_reading_stands_when_they_come_back() {
    for above in [true, false] {
        let mut w = World::new(1);
        let (t, other) = (w.thread(0, "Till"), w.thread(0, "Other"));
        w.app.desk.go(View::Thing(t));
        w.act();
        w.app.desk.typed(t, "Mend it");
        w.app.desk.send(t, None);
        w.rest();
        let run = Some(RunId(w.all[0].id()));
        let add = |w: &mut World, body| {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
            w.rest();
        };
        add(&mut w, call(Tool::Write, "a.ts", None));
        add(&mut w, call(Tool::Write, "b.ts", None));
        // The window says from where on it is read, which row is on top, and whether that is further up.
        let from = w.app.desk.stands_from(t, 1).unwrap();
        w.app.desk.stand(t, from.min(1));
        w.app.desk.reads_above(t, above);
        w.app.desk.hand_at(t, if above { Hand::Above } else { Hand::Away });
        w.app.desk.on_top(t, 1);
        w.rest();
        let read = w.app.desk.row_ids(t).nth(1).unwrap().0;
        w.app.desk.go(View::Thing(other));
        w.rest();
        add(&mut w, call(Tool::Write, "c.ts", None));
        add(&mut w, Body::Words { text: "It is mended.".into(), done: true });
        add(&mut w, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
        w.app.desk.go(View::Thing(t));
        w.rest();
        let folds = w.rows(t).iter().filter(|it| matches!(it, Is::Fold { .. })).count();
        let stands = w.app.desk.row_ids(t).any(|it| it.0 == read);
        assert_eq!((folds, stands), if above { (0, true) } else { (1, false) }, "{above}: {:?}", w.rows(t));
    }
}

/// "Nothing folds after finishing" was wrong (99, #743). Until 0.0.11 it folded with the next message; now the window can put it away
/// with its end, and it is folded for whoever comes back later.
#[test]
fn what_it_did_goes_into_its_line_with_its_end() {
    let mut w = World::new(1);
    let t = w.thread(0, "Till");
    let other = w.thread(0, "Other");
    w.app.desk.go(View::Thing(t));
    w.act();
    w.app.desk.typed(t, "Mend it");
    w.app.desk.send(t, None);
    w.rest();
    let run = Some(RunId(w.all[0].id()));
    let add = |w: &mut World, run, body| {
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
        // The window says from where on it is read, and at its end that nobody reads further up.
        for from in [w.app.desk.stands_from(t, w.app.desk.rows(t) - 1), w.app.desk.ends_from(t)].into_iter().flatten() {
            w.app.desk.stand(t, from);
            w.act();
        }
    };
    let ended = || Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
    let answers = |w: &mut World, run| {
        for file in ["a.ts", "b.ts"] {
            add(w, run, call(Tool::Write, file, None));
        }
        add(w, run, Body::Words { text: "It is mended.".into(), done: true });
        add(w, run, ended());
    };
    answers(&mut w, run);
    let folds = |w: &World| w.rows(t).iter().filter(|it| matches!(it, Is::Fold { .. })).count();
    assert_eq!((folds(&w), goes(&w, t).len()), (1, 0), "{:?}", w.rows(t));
    w.app.desk.typed(t, "And the tea");
    w.app.desk.send(t, None);
    // As the window does with a press on Send.
    w.app.desk.stand(t, u64::MAX);
    w.rest();
    assert_eq!((folds(&w), goes(&w, t).len()), (1, 0), "{:?}", w.rows(t));
    let run = Some(RunId(w.all[0].id()));
    answers(&mut w, run);
    assert_eq!((folds(&w), goes(&w, t).len()), (2, 0), "{:?}", w.rows(t));
    w.app.desk.go(View::Thing(other));
    w.act();
    w.app.desk.go(View::Thing(t));
    w.act();
    w.rest();
    assert_eq!((folds(&w), goes(&w, t).len()), (2, 0), "whoever comes back later: {:?}", w.rows(t));
}

/// What a person opened stays open while more comes, and when the work moves on.
#[test]
fn what_one_opened_in_the_activity_stays_open_while_more_comes() {
    let mut w = Works::new();
    for n in 0..7 {
        w.add(call(Tool::Write, &format!("{n}.ts"), changed(1, 0)));
    }
    w.press(1);
    let open = |w: &Works| w.0.rows(w.1).iter().position(|it| matches!(it, Is::Live { it, .. } if it.open.is_some()));
    assert!(open(&w).is_some());
    w.add(call(Tool::Read, "7.ts", None));
    w.add(call(Tool::Run, "npm test", None));
    assert!(open(&w).is_some(), "{:?}", w.sees());
    w.says("I see.");
    w.press(open(&w).unwrap());
    assert!(open(&w).is_none());
}

/// While it goes on what failed is one of its steps, which says so for good and shows why until the same goes well. Once the turn is
/// over what nothing put right has a line of its own, also when the agent says that all is well. A search that found nothing
/// did not fail.
#[test]
fn what_failed_is_said_when_nothing_put_it_right() {
    for right in [false, true] {
        let mut w = Works::new();
        let ran = |w: &mut Works, target: &str, state, result: &str| {
            let Body::Call(call) = runs(Tool::Run, target) else { unreachable!() };
            w.add(Body::Call(Call { state, result: result.into(), ..call }));
        };
        let wrong = |w: &Works| {
            let rows = w.0.rows(w.1);
            let lines = rows.iter().filter_map(|it| if let Is::Live { it, .. } = it { Some(it) } else { None });
            lines.map(|it| format!("{}: {}", it.says, it.wrong)).collect::<Vec<_>>()
        };
        // What it said stands under it for as long.
        let broken = |w: &Works| -> Vec<bool> {
            let rows = w.0.rows(w.1);
            rows.iter().filter_map(|it| if let Is::Live { it, .. } = it { Some(it.broken) } else { None }).collect()
        };
        ran(&mut w, "npm test", CallState::Failed, "2 failed");
        ran(&mut w, "rg nothing", CallState::Failed, "exit 1");
        opens_all(&mut w.0, w.1);
        assert_eq!(wrong(&w), ["Run tests: 2 failed", "Search the project: "]);
        if right {
            ran(&mut w, "npm test -- pay", CallState::Done, "3 passed");
            opens_all(&mut w.0, w.1);
            assert_eq!(broken(&w), [true, false, false], "a part of them is not all");
            ran(&mut w, "npm test -- --verbose", CallState::Done, "14 passed");
            opens_all(&mut w.0, w.1);
            assert_eq!(broken(&w), [false; 4]);
            assert_eq!(wrong(&w)[0], "Run tests: 2 failed", "red in its line for good (#730)");
        }
        w.says("All is well.");
        assert_eq!(broken(&w).contains(&true), !right);
        w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
        let broken: Vec<_> = if right { vec![] } else { vec!["Ran tests, searched: 2 failed".to_owned()] };
        assert_eq!((reds(&w.0, w.1), w.sees().len()), (broken, 2), "{:?}", w.sees());
        if !right {
            w.press(0);
            assert_eq!(wrong(&w)[0], "Run tests: 2 failed", "the step says it, as it did while it worked");
        }
    }
}

/// A step is said by what it is for, when its agent said so. A question, a helper or a sentence parts the work.
#[test]
fn a_step_is_said_by_its_purpose() {
    let mut w = Works::new();
    let long =
        "cd /home/shop && git -C /home/shop/till show origin/pr/16:tests/orders-shown-by-id.test.ts > /tmp/a.log 2>&1";
    let with = |target: &str, why: &str| {
        let Body::Call(call) = call(Tool::Run, target, None) else { unreachable!() };
        Body::Call(Call { why: why.into(), ..call })
    };
    // Each part stands, and none is folded for the next.
    w.0.app.desk.hand_at(w.1, Hand::Above);
    w.add(with(long, "Show the tests of the branch"));
    w.says("One.");
    w.add(with(long, ""));
    w.says("Two.");
    // It was only so for a long command. OMP says it of every step, and one reads that without knowing the command.
    w.add(with("cd a && npm test 2>&1", "Run the tests"));
    w.says("Three.");
    let Body::Call(read) = call(Tool::Read, "src/prices.rs", None) else { unreachable!() };
    w.add(Body::Call(Call { why: "Looking for the price rules".into(), ..read }));
    w.says("Four.");
    w.add(Body::Thought { text: "Hm.".into(), took: Some(9_000) });
    w.add(call(Tool::Read, "a.ts", None));
    assert_eq!(
        w.sees(),
        [
            "  Show the tests of the branch",
            "\"One.\"",
            // Without the way into its folder and into a log.
            "  git show origin/pr/16:tests/orders-shown-by-id.test.ts",
            "\"Two.\"",
            "  Run the tests",
            "\"Three.\"",
            "  Looking for the price rules",
            "\"Four.\"",
            "  thinks Hm.",
            "  Read a.ts"
        ],
        "a command is said by what it is for, or by what it is"
    );
    w.press(0);
    w.press(6);
    let whole = |at: usize| match w.0.rows(w.1).swap_remove(at) {
        Is::Live { it, .. } => it.open.as_ref().unwrap().whole.clone(),
        it => panic!("{it:?}"),
    };
    assert_eq!(whole(0), long, "a press shows all of it");
    assert_eq!(whole(6), "src/prices.rs", "and which file it was");
    let old = r#"{"tool":"run","target":"npm test","result":"","state":"done","took":null,"changes":null}"#;
    assert_eq!(
        serde_json::from_str::<Call>(old).unwrap(),
        Call { tool: Tool::Run, target: "npm test".into(), state: CallState::Done, ..Call::default() },
        "an older record reads the same"
    );
}

/// The line over the box says that it works, and no step: that stands in the talk, and is said once (#755, number 182).
#[test]
fn the_line_over_the_box_says_no_step_that_stands_in_the_talk() {
    let mut w = Works::new();
    let thing = w.1;
    w.0.all[0].change(thing, |t| t.mark = Mark::Working { work: Work::Think });
    let now = |w: &Works| w.0.app.desk.at_work(w.1).map(|it| it.1).unwrap_or_default();
    let step = |why: &str| {
        let Body::Call(call) = runs(Tool::Read, "src/prices.rs") else { unreachable!() };
        Body::Call(Call { why: why.into(), ..call })
    };
    let one = w.add(step("Looking for the price rules"));
    assert_eq!(now(&w), "Working");
    w.ends(&one, CallState::Done);
    assert_eq!(now(&w), "Working");
    let two = w.add(step("Rounding all prices"));
    assert_eq!(now(&w), "Working");
    w.ends(&two, CallState::Done);
    // Who reads further up does not see that step, unless it is the one that they opened.
    let three = w.add(runs(Tool::Run, "npm test"));
    w.0.app.desk.hand_at(thing, Hand::Above);
    assert_eq!(now(&w), "Run tests");
    w.0.app.desk.unfold(thing, RowId { item: three.id, part: Part::Live });
    assert_eq!(now(&w), "Working", "it is open there");
    w.0.app.desk.unfold(thing, RowId { item: three.id, part: Part::Live });
    assert_eq!(now(&w), "Run tests");
    w.ends(&three, CallState::Done);
    // Never the name of another session, which would stand there for one picture (#753, number 204). Its line in the talk has it.
    w.add(Body::Did(tools::Did {
        what: tools::What::Told,
        thing: None,
        name: "Lead Orchestrator".into(),
        no: None,
        picture: None,
        sign_in: None,
        set: None,
        drew: None,
        said: None,
        sorted: None,
        leads: None,
        shown: false,
        url: None,
    }));
    assert_eq!(now(&w), "Sending a message");
    w.0.app.desk.hand_at(thing, Hand::Away);
    assert_eq!(now(&w), "Working");
    w.add(Body::Thought { text: "Hm.".into(), took: None });
    assert_eq!(now(&w), words::THINKING);
}

/// Its model gave no answer, and its program asks it again. What the last step was for says nothing of that, and one that
/// runs says more.
#[test]
fn why_it_tries_again_is_said_when_nothing_runs() {
    let mut w = Works::new();
    let (thing, line) = (w.1, "Overloaded. Trying again, 2 of 10");
    w.0.all[0].change(thing, |t| (t.mark, t.line) = (Mark::Working { work: Work::Think }, line.into()));
    let says = |w: &Works| w.0.app.desk.at_work(w.1).map(|it| it.1).unwrap_or_default();
    let Body::Call(call) = runs(Tool::Read, "src/prices.rs") else { unreachable!() };
    let step = w.add(Body::Call(Call { why: "Looking for the price rules".into(), ..call }));
    assert_eq!(says(&w), "Working");
    w.ends(&step, CallState::Done);
    assert_eq!((&*says(&w), &*w.0.app.desk.entry(thing).unwrap().line), (line, line));
    for (ms, says) in [
        (-8_000, "Overloaded. Again in 8 s, 2 of 10"),
        (-125_000, "Overloaded. Again in 2 min 5 s, 2 of 10"),
        (0, line),
        (9_000, line),
    ] {
        assert_eq!(words::tries_in(line, ms), says);
    }
}

/// Put away with its turn its work is said in one line, what counts first. It stands over the answer now,
/// and how long it took under it (#730), so no command stands in it as it was typed.
#[test]
fn a_turn_that_is_over_counts_its_work() {
    let mut w = Works::new();
    w.says("I look at the till.");
    for n in 0..3 {
        w.add(call(Tool::Run, &format!("make {n}"), None));
        w.add(call(Tool::Read, &format!("{n}.ts"), None));
    }
    w.says("It is mended.");
    assert_eq!(w.sees()[1], "  > Ran 2 commands, read 1 file", "{:?}", w.sees());
    assert_eq!(w.sees().len(), 6, "one line that counts, and the last three: {:?}", w.sees());
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    assert!(matches!(w.0.rows(w.1)[0], Is::Fold { about: "Read 3 files and 3 more steps", .. }), "{:?}", w.sees());
}

/// How often a picture is made again does not grow with the work: the newest is made, and the line of those before it.
#[test]
fn three_hundred_steps_redraw_no_more_than_the_newest() {
    let mut w = Works::new();
    let mut most = [0, 0];
    let mut took = [0.0, 0.0];
    for n in 0..300 {
        let old: HashMap<_, _> = w.0.app.desk.row_ids(w.1).collect();
        let began = std::time::Instant::now();
        let it = w.add(runs([Tool::Read, Tool::Run][n % 2].clone(), &format!("it {n}")));
        w.ends(&it, CallState::Done);
        let half = usize::from(n >= 150);
        let new = w.0.app.desk.row_ids(w.1).filter(|(id, version)| old.get(id) != Some(version)).count();
        took[half] += began.elapsed().as_secs_f64() * 1000.0 / 150.0;
        if n >= 7 {
            most[half] = most[half].max(new);
        }
    }
    println!("ms for a step: {took:.3?}");
    assert_eq!((most, w.sees().len()), ([2, 2], 4));
}

/// Of the second reader: a command that failed and that nothing put right, and then five that went well. Whether one still sees it
/// while it goes on, and after each end of a turn.
#[test]
fn reader_a_failure_that_nothing_put_right_stays_in_sight() {
    let mut unseen = vec![];
    for why in [None, Some(Why::Done), Some(Why::Stopped), Some(Why::Failed("It broke.".into()))] {
        let mut w = Works::new();
        let it = w.add(runs(Tool::Run, "npm run deploy"));
        let mut bad = it.clone();
        if let Body::Call(call) = &mut bad.body {
            (call.state, call.result) = (CallState::Failed, "exit 2".into());
        }
        w.0.all[0].write(vec![], vec![bad]);
        w.0.rest();
        for of in ["git status", "rg a", "cargo build", "ls", "npm ci"] {
            let it = w.add(runs(Tool::Run, of));
            w.ends(&it, CallState::Done);
        }
        if let Some(why) = why.clone() {
            w.says("That is all.");
            w.add(Body::Ended(Ended { why, took: 9_000, ..Ended::default() }));
        }
        let desk = &w.0.app.desk;
        let red = (0..desk.rows(w.1)).any(|at| match desk.row(w.1, at).unwrap().is {
            Is::Quiet { wrong, figure, .. } => wrong || figure.contains("exit 2") || figure.contains("failed"),
            Is::Fold { failed, .. } => !failed.is_empty(),
            Is::Head { wrong, .. } => wrong,
            Is::Live { it, .. } => !it.wrong.is_empty(),
            Is::Work(it) => it.wrong.is_some(),
            _ => false,
        });
        if !red {
            let rows: Vec<_> = (0..desk.rows(w.1)).map(|at| format!("{:?}", desk.row(w.1, at).unwrap().is)).collect();
            unseen.push(format!("{why:?}: {rows:#?}"));
        }
    }
    assert!(unseen.is_empty(), "{}", unseen.join("\n"));
}

/// What is red in the talk, each row that is and what it says of that.
fn reds(w: &World, t: ThingId) -> Vec<String> {
    let one = |at| {
        let row = w.app.desk.row(t, at).unwrap();
        let still = row.wrong;
        match row.is {
            Is::Quiet { says, figure, wrong: true, .. } => vec![format!("{says}: {figure}")],
            // What is folded says what failed in it (99, #743).
            Is::Fold { about, failed, .. } if !failed.is_empty() => vec![format!("{about}: {failed}")],
            Is::Head { says, figure, wrong: true, open: false, .. } => vec![format!("{says}: {figure}")],
            Is::Live { it, .. } if it.broken => vec![format!("{}: {}", it.says, it.wrong)],
            Is::Work(it) if still && it.wrong.is_some() => vec![format!("{}: {}", it.thing, words::FAILED)],
            _ => vec![],
        }
    };
    (0..w.app.desk.rows(t)).flat_map(one).collect()
}

/// It is said in the line of its step, and is over in its place once the same went well, also when words stand between the two.
#[test]
fn a_failure_moves_nothing_and_goes_only_when_the_same_goes_well() {
    let mut w = Works::new();
    let ends = |w: &mut Works, of: &str, state, result: &str| {
        let mut it = w.add(runs(Tool::Run, of));
        let high = w.sees().len();
        if let Body::Call(call) = &mut it.body {
            (call.state, call.result) = (state, result.into());
        }
        w.0.all[0].write(vec![], vec![it]);
        w.0.rest();
        let same = w.sees().len() == high;
        assert!(same || state == CallState::Done && w.sees().len() < high, "{of}: nothing moves");
    };
    let (done, failed) = (CallState::Done, CallState::Failed);
    ends(&mut w, "ls", done, "");
    ends(&mut w, "node scripts/deploy.mjs", failed, "exit 2");
    assert_eq!(reds(&w.0, w.1), ["node scripts/deploy.mjs: exit 2"]);
    ends(&mut w, "node scripts/list.mjs", done, "");
    assert_eq!(reds(&w.0, w.1), ["node scripts/deploy.mjs: exit 2"], "another one puts nothing right");
    for of in ["npm test", "rg a", "git status"] {
        ends(&mut w, of, done, "");
    }
    w.add(call(Tool::Read, "a.ts", None));
    w.add(call(Tool::Read, "b.ts", None));
    // Until 0.0.11 it stood for itself. Now it is folded too, "with its red sign and "1 failed" in the line" (99, #743).
    let first = "Ran 5 commands: 1 failed";
    assert_eq!(reds(&w.0, w.1), [first]);
    w.says("I look why.");
    assert_eq!(reds(&w.0, w.1), [first], "it stays where it was, also when it speaks (#730)");
    ends(&mut w, "npm run build", failed, "exit 1");
    // How the last of them ended is not how the build did.
    ends(&mut w, "npm run build | tail -5", done, "");
    let first = "Ran 6 commands, read 2 files: 1 failed";
    assert_eq!(reds(&w.0, w.1), [first, "Build the project: exit 1"]);
    ends(&mut w, "npm run build -- --mode test", done, "");
    ends(&mut w, "npm run build --silent", done, "");
    assert_eq!(reds(&w.0, w.1), [first]);
    let no = w.add(runs(Tool::Run, "node scripts/deploy.mjs --verbose"));
    w.ends(&no, CallState::Refused);
    assert_eq!(reds(&w.0, w.1)[0], first, "what never ran puts nothing right");
    ends(&mut w, "node scripts/deploy.mjs --verbose", done, "");
    assert!(!reds(&w.0, w.1).contains(&first.to_owned()), "{:?}", reds(&w.0, w.1));
}

/// A turn that is stopped, breaks or is cut off while a failure stands there, seen as it goes and by a window that opens later.
#[test]
fn a_failure_is_red_however_the_turn_ends_and_after_a_restart() {
    for why in [None, Some(Why::Stopped), Some(Why::CutOff), Some(Why::Failed("It broke.".into())), Some(Why::Done)] {
        let mut w = Works::new();
        let mut it = w.add(runs(Tool::Run, "npm run deploy"));
        if let Body::Call(call) = &mut it.body {
            (call.state, call.result) = (CallState::Failed, "exit 2".into());
        }
        w.0.all[0].write(vec![], vec![it]);
        w.0.rest();
        for of in ["rg a", "npm ci", "git status", "npm test"] {
            let it = w.add(runs(Tool::Run, of));
            w.ends(&it, CallState::Done);
        }
        let last = w.add(runs(Tool::Run, "npm run build"));
        if let Some(why) = why.clone() {
            w.ends(&last, CallState::CutOff);
            w.add(Body::Ended(Ended { why, took: 9_000, ..Ended::default() }));
        }
        let before = (reds(&w.0, w.1), w.sees());
        assert_eq!(before.0.len(), 1, "{why:?}: {before:?}");
        // While it goes on it is in the line that counts, and that says so (99, #743).
        assert!(before.0[0].ends_with(": 1 failed"), "{before:?}");
        w.0.app = App::new(1, 1);
        w.0.rest();
        w.0.app.desk.go(View::Thing(w.1));
        w.0.rest();
        w.0.app.desk.stand(w.1, if why == Some(Why::Done) { 0 } else { u64::MAX });
        w.0.act();
        assert_eq!(reds(&w.0, w.1), before.0, "{why:?}: {:?}", w.sees());
    }
}

/// Whoever only looked for something that is not there did not fail: nothing is broken, and nothing can put it right later. It
/// is quiet as it goes and once the turn is over, does not say that it was read, and a press says why. What did not open failed.
#[test]
fn a_look_for_what_is_not_there_is_no_failure() {
    let did = |what, no: &str| {
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what,
            thing: None,
            name: "98516e".into(),
            no: Some(no.into()),
            picture: None,
            set: None,
            said: None,
        })
    };
    let gone = "There is no page 98516e that you reach.";
    for (what, no, wrong) in [
        (tools::What::Read, gone, false),
        (tools::What::Looked, gone, false),
        (tools::What::Read, "It didn't respond in time.", true),
        (tools::What::Opened, gone, true),
    ] {
        let mut w = Works::new();
        w.add(did(what, no));
        w.says("I look elsewhere.");
        assert_eq!(!reds(&w.0, w.1).is_empty(), wrong, "{what:?}, {no}: {:?}", w.sees());
        w.press(0);
        {
            let rows = w.0.rows(w.1);
            let Is::Live { it, .. } = &rows[0] else { panic!("{rows:?}") };
            assert_eq!(it.open.as_ref().unwrap().out, no);
            assert!(it.wrong.is_empty() != wrong && it.came.is_empty() == wrong, "{it:?}");
        }
        w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
        assert!(wrong || !w.sees().concat().contains("Read something"), "{:?}", w.sees());
        assert_eq!(!reds(&w.0, w.1).is_empty(), wrong, "over, {what:?}, {no}: {:?}", w.sees());
    }
}

/// One that helps fails while another one gets to its end: it is red at once, and stays so when the turn is over.
#[test]
fn a_helper_that_failed_is_seen_while_another_goes_well() {
    let mut w = Works::new();
    let asks = |what: &str| {
        let call = Call { tool: Tool::Agent, target: what.into(), state: CallState::Running, ..Call::default() };
        Body::Call(call)
    };
    let (one, two) = (w.add(asks("Check the till")), w.add(asks("Check the shop")));
    w.ends(&one, CallState::Failed);
    w.ends(&two, CallState::Done);
    let says = |w: &Works| {
        let about = |it: &Is| if let Is::Rest { about, .. } = it { about.contains("1 failed") } else { false };
        w.0.rows(w.1).iter().any(about) || reds(&w.0, w.1).iter().any(|it| it.contains("till") || it.contains("helper"))
    };
    assert!(says(&w), "{:?}", w.sees());
    w.says("The shop is good.");
    assert!(says(&w), "{:?}", w.sees());
    w.add(runs(Tool::Run, "npm test"));
    assert!(says(&w), "{:?}", w.sees());
    w.add(Body::Ended(Ended { why: Why::Stopped, took: 9_000, ..Ended::default() }));
    assert!(says(&w), "{:?}", w.sees());
}

/// Of the second reader: what one more step costs in a turn of many, and what it costs to open that turn. It is counted in
/// `chat::tests::a_turn_of_a_thousand_steps_reads_each_of_them_when_it_changes_and_never_again`; here is how long it takes.
#[test]
#[ignore = "a measurement"]
fn reader_a_turn_of_a_thousand_steps_is_as_quick_at_its_end_as_at_its_beginning() {
    let mut w = Works::new();
    const STEPS: usize = 1000;
    let mut took = [0.0; 4];
    let of = |n: usize| match n % 4 {
        0 => (Tool::Read, format!("src/{n}.ts")),
        1 => (Tool::Run, format!("node a.mjs {n}")),
        2 => (Tool::Other("mcp__linear__get_issue".into()), format!("Issue {n}")),
        _ => (Tool::Run, "npm test".into()),
    };
    for n in 0..STEPS {
        let (tool, target) = of(n);
        let began = std::time::Instant::now();
        let it = w.add(runs(tool, &target));
        w.ends(&it, CallState::Done);
        took[n * 4 / STEPS] += began.elapsed().as_secs_f64() * 4000.0 / STEPS as f64;
    }
    w.says("It is done.");
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    let began = std::time::Instant::now();
    w.press(0);
    println!("READER ms for a step: {took:.2?}, to open it {:.1?}, rows {}", began.elapsed(), w.sees().len());
}

/// What one agent says to another is one line in the talk of either, and the answer is one for each that answered. A line
/// that waits says so until its answer is here.
#[test]
fn what_agents_say_to_each_other_is_one_line_in_both_talks() {
    use nova_desk::Arrived;
    use nova_model::{Answered, Sending};
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "Till"), w.thread(0, "Prices"));
    w.app.desk.go(View::Thing(a));
    w.act();
    let ids: Vec<ItemId> = (0..2).map(|_| ItemId(w.all[0].id())).collect();
    let told = |id, line: &str, waits| {
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: tools::What::Asked,
            thing: Some(b),
            name: "Prices".into(),
            no: None,
            picture: None,
            set: None,
            said: Some(Sending { id, line: line.into(), waits }),
        })
    };
    w.all[0].add(a, Body::Words { text: "I ask.".into(), done: true });
    let asked = w.all[0].item(a, None, told(ids[0], "Is the gift price rounded?", true));
    let id = asked.id;
    w.all[0].write(vec![], vec![asked]);
    w.all[0].add(a, told(ids[1], "The same again", false));
    w.rest();
    // The row of a talk with another session, with what was said last, how much that was and whether an answer is waited for.
    let all = |w: &World, thing| -> Vec<(ThingId, String, usize, bool)> {
        w.rows(thing)
            .into_iter()
            .filter_map(|it| if let Is::Passed { all, .. } = it { Some(all) } else { None })
            .flatten()
            .map(|it| (it.other, it.newest.line.to_string(), it.many, it.waits.is_some()))
            .collect()
    };
    assert_eq!(
        all(&w, a),
        [(b, "Is the gift price rounded?".into(), 1, true), (b, "The same again".into(), 1, false)],
        "each that was sent has its own line"
    );
    let answers = vec![
        Answered { to: ids[0], from: b, last: None, why: Some(Why::Done), line: "Yes, in cart.ts".into() },
        Answered { to: ids[1], from: b, last: None, why: None, line: "Gone".into() },
    ];
    w.all[0].add(
        a,
        Body::Said(Said {
            by: Who::Agent(a),
            text: "Prices is done. It says: ...".into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers,
            left_out: false,
            chosen: vec![],
        }),
    );
    let mut asked = w.all[0].file.items[&a].iter().find(|it| it.id == id).unwrap().clone();
    asked.body = told(ids[0], "Is the gift price rounded?", false);
    w.all[0].write(vec![], vec![asked]);
    w.rest();
    assert_eq!(
        all(&w, a),
        [(b, "Yes, in cart.ts".into(), 2, false), (b, "Gone".into(), 2, false)],
        "each answer is under what it answers, also when both come in one message, and nothing is waited for"
    );
    // Open it has both, in their order.
    let row = (0..).map(|at| w.app.desk.row(a, at).unwrap()).find(|it| matches!(it.is, Is::Passed { .. })).unwrap().id;
    w.app.desk.unfold(a, row);
    w.act();
    let rows = w.rows(a);
    let open =
        rows.iter().find_map(|it| if let Is::Passed { all, open: true } = it { Some(&all[0].all) } else { None });
    assert_eq!(
        open.unwrap().iter().map(|it| (it.0.answer, &*it.0.line)).collect::<Vec<_>>(),
        [(false, "Is the gift price rounded?"), (true, "Yes, in cart.ts")]
    );
    // The other talk. What it was told first is its order, and stands there in full.
    let said = |text: &str| {
        Body::Said(Said {
            by: Who::Agent(a),
            text: text.into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    w.app.desk.go(View::Thing(b));
    w.all[0].add(b, said("Check all prices"));
    w.all[0].add(b, said("**Is the gift price rounded?**\nLook in cart.ts"));
    w.rest();
    assert_eq!(all(&w, b), [(a, "Is the gift price rounded?".into(), 1, false)]);
    assert!(matches!(&w.rows(b)[0], Is::Said(it) if it.text == "Check all prices"));
    let id = w.app.desk.row(b, 1).unwrap().id;
    w.app.desk.unfold(b, id);
    w.act();
    assert!(
        matches!(&w.rows(b)[1], Is::Passed { all, open: true } if all[0].all[0].1.contains("Look in cart.ts")),
        "all of its words"
    );
    // One that nobody heard yet is in the same row. The person cancels it: nothing of it comes into their box.
    let late = Body::Said(Said {
        by: Who::Agent(a),
        text: "And look in till.ts".into(),
        files: vec![],
        pick: None,
        sent: Sent::Waiting,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    });
    let id = w.all[0].add(b, late);
    w.rest();
    let last = |w: &World| {
        if let Is::Passed { all, .. } = &w.rows(b)[1] {
            (all[0].newest.is, all[0].late.first().map(|it| it.id), all[0].newest.stands(), all[0].many)
        } else {
            panic!("{:?}", w.rows(b))
        }
    };
    assert_eq!(last(&w), (Arrived::Late, Some(id), "Not delivered yet", 2));
    assert_eq!(w.app.desk.follows_at(b), None, "beside Cancel stands no second button");
    w.app.desk.take_back(b, id);
    w.act();
    w.rest();
    assert_eq!(last(&w), (Arrived::Cancelled, None, "Canceled", 2));
    let row = w.app.desk.row(b, 1).unwrap().id.item;
    assert_eq!(w.app.desk.follows_at(b), Some(row), "it stands in the row that says the last one, whoever began that");
    assert_ne!(row, id);
    assert_eq!(w.app.desk.paper(b).text, "", "they are no words of the person");
}

/// A message stands where it came, so that it is in sight: a second one of the same session in the same turn is no change of a
/// line far up. What comes right after another one, with nothing but steps between, is counted in the line of that.
#[test]
fn a_message_of_another_session_stands_where_it_came() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "Till"), w.thread(0, "Prices"));
    w.app.desk.go(View::Thing(a));
    w.act();
    let said = |text: &str| {
        Body::Said(Said {
            by: Who::Agent(b),
            text: text.into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    for body in [
        words("I begin."),
        said("The first"),
        words("I go on."),
        said("The second"),
        said("The third"),
        words("Still at it."),
    ] {
        w.all[0].add(a, body);
    }
    w.rest();
    let rows: Vec<_> = w
        .rows(a)
        .into_iter()
        .filter_map(|it| match it {
            Is::Words { text, .. } => Some(text.to_string()),
            Is::Passed { all, .. } => Some(format!("{} {}", all[0].newest.line, all[0].many)),
            _ => None,
        })
        .collect();
    assert_eq!(rows, ["I begin.", "The first 1", "I go on.", "The third 2", "Still at it."]);
}

/// A question waits until its own answer is here, an answer is there with all of its words, and each message that nobody heard
/// yet can be cancelled by itself, also one of a helper whose row says all else.
#[test]
fn an_answer_ends_its_question_and_stands_whole_and_what_waits_can_be_cancelled_one_by_one() {
    use nova_model::{Answered, Sending, tools::short};
    let mut w = World::new(1);
    let (a, b, c) = (w.thread(0, "Checkout"), w.thread(0, "Till"), w.thread(0, "Prices"));
    w.app.desk.go(View::Thing(a));
    w.act();
    let step = |what, thing, id, line: &str, waits| {
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what,
            thing: Some(thing),
            name: "Till".into(),
            no: None,
            picture: None,
            set: None,
            said: Some(Sending { id, line: line.into(), waits }),
        })
    };
    let said = |by, text: String, sent, answers| {
        Body::Said(Said {
            by: Who::Agent(by),
            text,
            files: vec![],
            pick: None,
            sent,
            answers,
            left_out: false,
            chosen: vec![],
        })
    };
    let row = |w: &World, of: ThingId| {
        let rows =
            w.rows(a).into_iter().filter_map(|it| if let Is::Passed { all, .. } = it { Some(all) } else { None });
        // All of its rows together: it can have one wherever something came.
        rows.flatten().filter(|it| it.other == of).fold(None, |all, it| {
            let (waits, mut late, mut whole) = all.unwrap_or((None, vec![], vec![]));
            late.extend(it.late.iter().map(|it| it.id));
            whole.extend(it.all.iter().map(|it| it.1.to_owned()));
            Some((it.waits.or(waits), late, whole))
        })
    };
    let ids: Vec<ItemId> = (0..3).map(|_| ItemId(w.all[0].id())).collect();
    w.all[0].add(a, Body::Words { text: "I ask.".into(), done: true });
    w.all[0].add(a, step(tools::What::Asked, b, ids[0], "Where does it round?", true));
    w.all[0].now += 5_000;
    w.all[0].add(a, step(tools::What::Asked, c, ids[1], "And the gifts?", true));
    w.rest();
    assert!(row(&w, b).unwrap().0.is_some() && row(&w, c).unwrap().0.is_some(), "both wait");
    // Both answers come in one message, and a third question is still open.
    let text = format!(
        "{} \"Till\" is done. It says:\n\npong\n\nDetails of it.\n\n{} \"Prices\" is done. It said nothing.",
        short(b.0),
        short(c.0)
    );
    let answer = |to, from, line: &str| Answered { to, from, last: None, why: Some(Why::Done), line: line.into() };
    w.all[0].add(a, said(a, text, Sent::Taken, vec![answer(ids[0], b, "pong"), answer(ids[1], c, "")]));
    w.all[0].now += 5_000;
    let third = w.all[0].now;
    w.all[0].add(a, step(tools::What::Asked, c, ids[2], "Are you there?", true));
    w.rest();
    assert_eq!((row(&w, b).unwrap().0, row(&w, c).unwrap().0), (None, Some(third)));
    let first =
        (0..).map(|at| w.app.desk.row(a, at).unwrap()).find(|it| matches!(it.is, Is::Passed { .. })).unwrap().id;
    w.app.desk.unfold(a, first);
    w.act();
    let whole = |w: &World, of| row(w, of).unwrap().2;
    assert!(whole(&w, b).contains(&"pong\n\nDetails of it.".to_owned()), "{:?}", whole(&w, b));
    let its = |it: &Is| matches!(it, Is::Passed { all, .. } if all[0].other == c);
    let other = (0..).map(|at| w.app.desk.row(a, at).unwrap()).find(|it| its(&it.is)).unwrap().id;
    w.app.desk.unfold(a, other);
    w.act();
    assert_eq!(whole(&w, c)[1], "is done. It said nothing.", "without its name, that is in the row");
    // Two of the same one that nobody heard yet.
    let late: Vec<_> =
        ["Wait with it.", "No, go on."].map(|it| w.all[0].add(a, said(b, it.into(), Sent::Waiting, vec![]))).into();
    w.rest();
    assert_eq!(row(&w, b).unwrap().1, late);
    w.app.desk.take_back(a, late[0]);
    w.act();
    w.rest();
    assert_eq!(row(&w, b).unwrap().1, late[1..]);
    // A helper has its own row. What it says and nobody heard yet stands beside that, and goes there once it was heard.
    let d = w.thread(0, "Letters");
    w.app.desk.go(View::Thing(a));
    let order = ItemId(w.all[0].id());
    w.all[0].add(a, step(tools::What::Helper, d, order, "Look at the letters", false));
    let id = w.all[0].add(a, said(d, "May I?".into(), Sent::Waiting, vec![]));
    w.rest();
    assert_eq!(row(&w, d).unwrap().1, [id]);
    let mut heard = w.all[0].file.items[&a].iter().find(|it| it.id == id).unwrap().clone();
    heard.body = said(d, "May I?".into(), Sent::Taken, vec![]);
    w.all[0].write(vec![], vec![heard]);
    w.rest();
    assert_eq!(row(&w, d), None);
}

/// What happened to its memory while it rested is no work of the turn that comes, however often that was.
#[test]
fn a_memory_compacted_more_than_once_between_two_turns_is_no_work_of_the_next() {
    let compacted = || Body::Compacted(Default::default());
    let failed = Body::Note("Couldn't compact memory: There is too little in it.".into());
    for between in [vec![compacted(), compacted()], vec![failed, compacted()]] {
        let mut w = World::new(1);
        let t = w.thread(0, "Orders");
        let turn = |text: &str| {
            let (by, text, sent) = (Who::Me, text.into(), Sent::Taken);
            let (files, answers, chosen) = (vec![], vec![], vec![]);
            [
                Body::Said(Said { by, text, files, pick: None, sent, answers, left_out: false, chosen }),
                call(Tool::Read, "a.ts", None),
                Body::Words { text: "Good.".into(), done: true },
                Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }),
            ]
        };
        for body in turn("Look at it.").into_iter().chain(between).chain(turn("And the export.")) {
            w.all[0].add(t, body);
        }
        w.rest();
        w.app.desk.stand(t, u64::MAX);
        w.act();
        let rows = w.rows(t);
        let said = rows.iter().rposition(|it| matches!(it, Is::Said(_))).unwrap();
        let (before, after) = rows.split_at(said);
        let folds = |rows: &[Is]| rows.iter().filter(|it| matches!(it, Is::Fold { .. })).count();
        assert_eq!((folds(before), folds(after)), (1, 1), "{rows:?}");
        let compacted = before.iter().filter(|it| matches!(it, Is::Work(it) if it.is_compacted())).count();
        let notes = before.iter().filter(|it| matches!(it, Is::End(it) if it.contains("Couldn't compact"))).count();
        assert_eq!(compacted + notes, 2, "{rows:?}");
    }
}

/// Two hundred messages in an hour, while it works: they are one row, no piece of work begins with one, and each is found.
#[test]
fn whatever_another_session_writes_the_work_goes_on_as_one() {
    let mut w = World::new(1);
    let (a, b, c) = (w.thread(0, "Checkout"), w.thread(0, "Prices"), w.thread(0, "Till"));
    w.app.desk.go(View::Thing(a));
    w.act();
    let step = |n: usize| {
        let (target, state) = (format!("src/part{n}.ts"), CallState::Done);
        Body::Call(Call { tool: Tool::Write, target, state, ..Call::default() })
    };
    let said = |by: ThingId, n: usize| {
        let (by, text, sent) = (Who::Agent(by), format!("Word {n}\nand more of it"), Sent::Taken);
        Body::Said(Said { by, text, files: vec![], pick: None, sent, answers: vec![], left_out: false, chosen: vec![] })
    };
    w.all[0].add(a, Body::Words { text: "I look at it.".into(), done: true });
    for n in 0..20 {
        w.all[0].add(a, step(n));
    }
    w.rest();
    let had = w.rows(a).len();
    let ids: Vec<(ThingId, ItemId)> = (0..200)
        .map(|n| {
            w.all[0].now += 18_000;
            let by = if n % 5 == 3 { c } else { b };
            let id = w.all[0].add(a, said(by, n));
            w.all[0].add(a, step(20 + n));
            if n % 60 == 7 {
                w.all[0].add(a, Body::Compacted(Default::default()));
            }
            w.rest();
            (by, id)
        })
        .collect();
    let talks = |w: &World| -> Vec<(ThingId, String, usize)> {
        let rows =
            w.rows(a).into_iter().filter_map(|it| if let Is::Passed { all, .. } = it { Some(all) } else { None });
        rows.flatten().map(|it| (it.other, it.newest.line.to_string(), it.many)).collect()
    };
    let all = [(b, "Word 199".to_owned(), 160), (c, "Word 198".into(), 40)];
    // The last three of its steps stand under the line of those before them (99, #743), and all that was said is one row with the note.
    assert_eq!((w.rows(a).len(), talks(&w)), (had + 2, all.to_vec()));
    // Where the words of one are, whichever that is, with all of them.
    for (by, id) in ids.iter().step_by(23) {
        let row = w.found(a, *id).unwrap();
        assert!(matches!(&w.rows(a)[row], Is::Passed { all, .. } if all[0].other == *by), "{row}");
    }
    // The same rows as a window has that sees it for the first time, also once the turn is over and put away.
    w.all[0].add(a, Body::Words { text: "Done.".into(), done: true });
    w.all[0].add(a, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.rest();
    w.app.desk.stand(a, u64::MAX);
    w.act();
    let is = |w: &World| w.rows(a).iter().map(|it| format!("{it:?}")).collect::<Vec<_>>();
    let mine = is(&w);
    assert_eq!(talks(&w), all);
    assert_eq!(w.rows(a).iter().filter(|it| matches!(it, Is::Fold { .. })).count(), 1, "{mine:?}");
    w.app.link_anew(&mut w.all, 0);
    w.rest();
    assert_eq!(is(&w), mine);
}

/// What this session said to another one, or could not.
fn asked(other: ThingId, line: &str, no: Option<&str>) -> Body {
    let what = tools::What::Asked;
    let said = Some(nova_model::Sending { id: ItemId::new(), line: line.into(), waits: false });
    let did = serde_json::json!({"what": what, "thing": other, "name": "Till", "no": no, "said": said});
    Body::Did(serde_json::from_value(did).unwrap())
}

fn letter(by: ThingId, text: &str, sent: Sent) -> Body {
    let by = Who::Agent(by);
    Body::Said(Said {
        by,
        text: text.into(),
        files: vec![],
        pick: None,
        sent,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

/// A message comes in the middle of steps: they go on as one piece, while it works, once it is over and when that is opened, and
/// so it is in a window that sees the talk for the first time.
#[test]
fn a_message_in_the_middle_of_steps_parts_them_nowhere() {
    let talk = |with: bool| {
        let mut w = Works::new();
        let till = w.0.thread(0, "Till");
        w.0.app.desk.go(View::Thing(w.1));
        w.0.act();
        let mut all = vec![];
        let mut see =
            |w: &Works| all.push(w.sees().into_iter().filter(|it| !it.contains("Till: ")).collect::<Vec<_>>());
        w.says("I look at the prices.");
        for n in 0..5 {
            w.add(call(Tool::Read, &format!("{n}.ts"), None));
            if with && n % 2 == 1 {
                w.add(letter(till, &format!("Word {n}"), Sent::Taken));
            }
            see(&w);
        }
        if with {
            assert_eq!(w.sees()[1], "> Till: Word 3 (2)", "right before the work it came into");
        }
        w.says("Now I round once.");
        w.add(call(Tool::Write, "pay.ts", changed(4, 1)));
        if with {
            w.add(letter(till, "And one more", Sent::Taken));
        }
        w.add(call(Tool::Run, "npm test", None));
        see(&w);
        w.says("Done.");
        w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
        w.0.app.desk.stand(w.1, u64::MAX);
        w.0.act();
        see(&w);
        let fold = w.0.rows(w.1).iter().position(|it| matches!(it, Is::Fold { .. })).unwrap();
        w.press(fold);
        see(&w);
        if with {
            let came: Vec<_> = w.sees().into_iter().filter(|it| it.contains("Till: ")).collect();
            assert!(came.len() == 2 && came[1].contains("And one more"), "each where it came: {:?}", w.sees());
        }
        let mine = w.sees();
        w.0.app.link_anew(&mut w.0.all, 0);
        w.0.rest();
        assert_eq!(w.sees(), mine, "after a restart it is the same");
        all
    };
    assert_eq!(talk(true), talk(false));
}

/// A turn begins with a message to another session: that has its row, and the steps behind it theirs, while it works and after.
#[test]
fn a_message_before_the_first_step_is_none_of_the_steps() {
    let mut w = Works::new();
    let till = w.0.thread(0, "Till");
    w.0.app.desk.go(View::Thing(w.1));
    w.0.act();
    w.add(asked(till, "Is it rounded?", None));
    for n in 0..3 {
        w.add(call(Tool::Read, &format!("{n}.ts"), None));
    }
    let reads = ["> Till: Is it rounded? (1)", "  Read 0.ts", "  Read 1.ts", "  Read 2.ts"];
    assert_eq!(w.sees(), reads);
    w.says("Done.");
    assert_eq!(w.sees(), [&reads[..], &["\"Done.\""]].concat());
    shut(&mut w, Why::Done);
    let fold = "Fold { took: 9000, about: \"Read 3 files\", failed: \"\", open: false }";
    assert_eq!(w.sees(), ["> Till: Is it rounded? (1)", fold, "\"Done.\""]);
}

/// One that never came stands whole, with the way to send it again, and in no row.
#[test]
fn a_message_that_was_not_sent_stands_whole() {
    let mut w = Works::new();
    let till = w.0.thread(0, "Till");
    w.0.app.desk.go(View::Thing(w.1));
    w.0.act();
    w.says("I look.");
    for sent in [Sent::NotSent, Sent::Unsure] {
        w.add(letter(till, "Is it rounded?", sent));
    }
    let all = w.0.rows(w.1);
    assert_eq!(all.iter().filter(|it| matches!(it, Is::Said { .. })).count(), 2, "{all:?}");
}

/// The name of a message that is not here is no reason to go through the whole talk for it.
#[test]
fn a_message_that_is_not_here_is_not_looked_for_further_up() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "Till"), w.thread(0, "Prices"));
    for n in 0..900 {
        w.all[0].add(b, Body::Words { text: format!("Line {n}"), done: true });
        if n == 880 {
            w.all[0].add(b, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
        }
    }
    // A window that opens later has only the end of it.
    w.app = App::new(1, 1);
    w.rest();
    w.app.desk.go(View::Thing(b));
    w.act();
    w.rest();
    let had = w.rows(b).len();
    assert!(w.app.desk.around(b).older, "more of it is further up");
    w.app.desk.go(View::Thing(a));
    w.act();
    w.app.desk.go_to_talk((b, Some(ItemId(w.all[0].id()))));
    w.act();
    w.rest();
    assert_eq!((w.app.desk.front(), w.rows(b).len()), (View::Thing(b), had));
}

/// Two things that it said before one piece of work are one chapter, also when a message came between them.
#[test]
fn a_message_begins_no_chapter_of_the_work() {
    let talk = |with: bool| {
        let mut w = Works::new();
        let till = w.0.thread(0, "Till");
        w.0.app.desk.go(View::Thing(w.1));
        w.0.act();
        w.says("I look at the reader.");
        w.add(call(Tool::Read, "a.ts", None));
        w.says("There it is.");
        if with {
            w.add(letter(till, "Is it rounded?", Sent::Taken));
        }
        w.says("Now I mend it.");
        w.add(call(Tool::Write, "pay.ts", changed(4, 1)));
        w.says("Done.");
        shut(&mut w, Why::Done);
        let fold = w.0.rows(w.1).iter().position(|it| matches!(it, Is::Fold { .. })).unwrap();
        w.press(fold);
        w.sees().into_iter().filter(|it| !it.contains("Till: ")).collect::<Vec<_>>()
    };
    assert_eq!(talk(true), talk(false));
}

/// What it thought goes into the next work, also when a message came between the two.
#[test]
fn a_message_does_not_hold_a_thought_back_from_its_work() {
    let talk = |with: bool| {
        let mut w = Works::new();
        let till = w.0.thread(0, "Till");
        w.0.app.desk.go(View::Thing(w.1));
        w.0.act();
        w.add(Body::Thought { text: "The rows come twice.".into(), took: Some(400) });
        w.says("I look at the reader.");
        if with {
            w.add(letter(till, "Is it rounded?", Sent::Taken));
        }
        w.add(call(Tool::Read, "b.ts", None));
        w.says("There it is.");
        let mut all = w.sees();
        shut(&mut w, Why::Stopped);
        all.extend(w.sees());
        all.retain(|it| !it.contains("Till: "));
        all
    };
    assert_eq!(talk(true), talk(false));
}

/// In Nova's own talk a message of another session is no failure, no step and no row of a talk: whom it asked stands once among
/// those who have a task of it.
#[test]
fn novas_talk_has_no_rows_of_messages() {
    let talk = |with: bool| {
        let mut w = World::new(1);
        let (nova, till) = (w.all[0].make_nova(), w.thread(0, "Till"));
        w.app.desk.go(View::Thing(nova));
        w.act();
        let run = Some(RunId(w.all[0].id()));
        let mut all = vec![call(Tool::Read, "a.ts", None), Body::Words { text: "Half".into(), done: true }];
        if with {
            all.insert(1, asked(till, "Is it rounded?", None));
        }
        all.push(Body::Ended(Ended { why: Why::Done, took: 60_000, ..Ended::default() }));
        for body in all {
            w.all[0].now += 20_000;
            let item = w.all[0].item(nova, run, body);
            w.all[0].write(vec![], vec![item]);
            w.rest();
        }
        w.rows(nova).iter().map(|it| format!("{it:?}")).collect::<Vec<_>>()
    };
    let says = |steps| {
        let fold = format!("Fold {{ took: 60000, about: \"{steps}\", failed: \"\", open: false }}");
        vec!["Words { text: \"Half\", live: false }".to_owned(), fold]
    };
    let tasks = [vec!["Job { away: false, open: true }".to_owned()], says("1 step")].concat();
    assert_eq!((talk(false), talk(true)), (says("1 step"), tasks));
}

/// The same message stands in both talks. From either one goes to it in the other, and from all messages to its very words.
#[test]
fn a_message_is_found_in_the_talk_of_who_said_it_and_of_who_got_it() {
    use nova_model::Answered;
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "Till"), w.thread(0, "Prices"));
    w.all[0].add(a, Body::Words { text: "I ask.".into(), done: true });
    let ask = asked(b, "Is it rounded?", None);
    let Body::Did(did) = &ask else { panic!() };
    let said = did.said.as_ref().unwrap().id;
    let own = w.all[0].add(a, ask.clone());
    // What a session is asked first of all stands there whole: that is no talk yet.
    w.all[0].add(b, Body::Words { text: "I look at them.".into(), done: true });
    let mut got = w.all[0].item(b, None, letter(a, "Is it rounded?\n\nAnd up or down?", Sent::Taken));
    got.id = said;
    w.all[0].write(vec![], vec![got]);
    w.rest();
    for (thing, item) in [(a, own), (b, said)] {
        w.app.shows.clear();
        w.app.desk.go_to_talk((thing, Some(said)));
        w.act();
        w.rest();
        let at = w.app.shows.iter().find_map(|it| if let Show::At { row, .. } = it { Some(*row) } else { None });
        assert_eq!((w.app.desk.front(), at), (View::Thing(thing), Some(1)), "{:?}", w.rows(thing));
        let open = |w: &World| w.rows(thing).iter().any(|it| matches!(it, Is::Passed { open: true, .. }));
        assert!(!open(&w), "nobody opened it");
        w.app.desk.go_to_letter(a, (thing, Some(item)));
        w.act();
        w.rest();
        assert!(open(&w), "its very words are what one went for: {:?}", w.rows(thing));
    }
    // A press on the row goes to the newest one: that has its name on both sides, and an answer the place where it was said.
    let place = |w: &World, thing| {
        let rows = w.rows(thing);
        rows.iter().find_map(|it| if let Is::Passed { all, .. } = it { Some(all[0].place()) } else { None }).unwrap()
    };
    assert_eq!((place(&w, a), place(&w, b)), ((b, Some(said)), (a, Some(said))));
    let last = w.all[0].add(b, Body::Words { text: "Yes, up.".into(), done: true });
    let answer = Answered { to: said, from: b, last: Some(last), why: Some(Why::Done), line: "Yes, up.".into() };
    let Body::Said(came) = letter(a, "It says:\nYes, up.", Sent::Taken) else { panic!() };
    w.all[0].add(a, Body::Said(Said { answers: vec![answer], ..came }));
    w.app.desk.go(View::Thing(a));
    w.act();
    w.rest();
    assert_eq!(place(&w, a), (b, Some(last)));
}

/// The turn ends while its messages are open, and one of them still waits: they stay open where one reads them, and it can be
/// cancelled all the same.
#[test]
fn messages_that_are_open_stay_so_when_the_turn_ends() {
    let mut w = Works::new();
    let till = w.0.thread(0, "Till");
    w.0.app.desk.go(View::Thing(w.1));
    w.0.act();
    w.says("I look.");
    w.add(call(Tool::Read, "a.ts", None));
    w.add(letter(till, "It is in pay.ts\nline 41", Sent::Taken));
    let late = w.add(letter(till, "Leave the tea", Sent::Waiting)).id;
    w.add(call(Tool::Read, "b.ts", None));
    w.press(1);
    let open = |w: &Works| {
        w.0.rows(w.1)
            .into_iter()
            .find_map(|it| if let Is::Passed { all, open: true } = it { all.into_iter().next() } else { None })
            .map(|it| {
                (
                    it.all.iter().map(|it| it.1.to_owned()).collect::<Vec<_>>(),
                    it.late.iter().map(|it| it.id).collect::<Vec<_>>(),
                )
            })
    };
    let all = ["It is in pay.ts\nline 41".to_owned(), "Leave the tea".into()].to_vec();
    assert_eq!(open(&w), Some((all.clone(), vec![late])));
    w.says("Done.");
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.0.app.desk.stand(w.1, u64::MAX);
    w.0.act();
    assert_eq!(open(&w), Some((all.clone(), vec![late])), "{:?}", w.sees());
    let id = w.1;
    w.0.app.desk.take_back(id, late);
    w.0.act();
    w.0.rest();
    assert_eq!(open(&w), Some((all, vec![])), "it is cancelled where one reads it");
    assert_eq!(w.0.app.desk.paper(id).text, "");
}

/// One that could not be asked and was asked then is no failure, shut or opened. One that never was is.
#[test]
fn a_message_that_got_there_the_second_time_did_not_fail() {
    for again in [true, false] {
        let mut w = Works::new();
        let till = w.0.thread(0, "Till");
        w.0.app.desk.go(View::Thing(w.1));
        w.0.act();
        w.says("I ask the one at the till.");
        w.add(call(Tool::Read, "a.ts", None));
        w.add(asked(till, "Where does it round?", Some("Till is offline")));
        if again {
            w.add(asked(till, "Where does it round?", None));
        }
        w.says("Done.");
        w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
        w.0.app.desk.stand(w.1, u64::MAX);
        w.0.act();
        let red = |w: &Works| !reds(&w.0, w.1).is_empty();
        assert_eq!(red(&w), !again, "shut: {:?}", w.sees());
        let fold = w.0.rows(w.1).iter().position(|it| matches!(it, Is::Fold { .. })).unwrap();
        w.press(fold);
        assert_eq!(red(&w), !again, "opened: {:?}", w.sees());
    }
}

/// An engine from before wrote down whatever a program said. The file stays as it is, and nobody sees that.
#[test]
fn what_an_older_engine_wrote_of_a_failed_request_is_drawn_without_addresses_keys_and_accounts() {
    let mut w = Works::new();
    w.0.app.desk.go(View::Thing(w.1));
    w.0.act();
    let raw = "401 for ann@example.com at https://api.example.com/v1, key sk-live-abcdef123456";
    let is = "401 for *** at ***, key ***";
    w.add(Body::Ended(Ended { why: Why::Failed(raw.into()), took: 9_000, ..Ended::default() }));
    let id = DecisionId(w.0.all[0].id());
    let card = Decision::new(id, "trouble", "The agent could not go on", raw, w.0.app.now);
    w.0.all[0].write(vec![nova_model::Row::Decision(card)], vec![]);
    w.0.all[0].change(w.1, |it| (it.mark, it.line) = (Mark::Stopped, raw.into()));
    w.0.app.desk.stand(w.1, u64::MAX);
    w.0.act();
    w.0.rest();
    assert_eq!(w.0.app.desk.decision(id).unwrap().why, is);
    assert_eq!(w.0.app.desk.thing(w.1).unwrap().line, is);
    let sees = format!("{:?}", w.sees());
    assert!(sees.contains(is) && !sees.contains("example.com"), "{sees}");
}

/// The same for what comes only when somebody scrolls up.
#[test]
fn what_an_older_engine_wrote_is_drawn_without_addresses_in_older_pages_too() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let t = w.all[0].thread(space, "Uploads");
    let raw = "401 for ann@example.com at https://api.example.com/v1";
    let fails = Body::Ended(Ended { why: Why::Failed(raw.into()), took: 9_000, ..Ended::default() });
    let run = Some(RunId(w.all[0].id()));
    for body in [Body::Words { text: "I try.".into(), done: true }, fails] {
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
    }
    for n in 0..6 {
        let run = Some(RunId(w.all[0].id()));
        let ended = Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
        for body in [Body::Words { text: format!("Line {n}"), done: true }, ended] {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
        }
    }
    w.all[0].page = 3;
    w.app.desk.go(View::Thing(t));
    w.rest();
    while w.app.desk.around(t).older {
        w.app.desk.scrolled_up(t);
        w.rest();
    }
    let sees = format!("{:?}", w.rows(t));
    assert!(sees.contains("401 for *** at ***") && !sees.contains("example.com"), "{sees}");
}

/// The same for a line of Nova's that ends with what a program said.
#[test]
fn what_an_older_engine_noted_is_drawn_without_addresses() {
    let mut w = Works::new();
    for begins in ["Couldn't compact memory: ", "Codex couldn't start. "] {
        w.add(Body::Note(format!("{begins}401 for ann@example.com at https://api.example.com/v1")));
    }
    w.add(Body::Note("Ann wrote to ann@example.com".into()));
    let sees = format!("{:?}", w.0.rows(w.1));
    assert_eq!(sees.matches("401 for *** at ***").count(), 2, "{sees}");
    assert!(sees.contains("Ann wrote to ann@example.com"), "what the person wrote or reads stays: {sees}");
}

/// A helper failed, and so did the tests: its message stands in its row, and the step that failed has its red line beside it.
#[test]
fn what_a_helper_that_failed_says_stands_beside_the_step_that_failed() {
    let mut w = Works::new();
    let till = w.0.thread(0, "Till");
    w.0.app.desk.go(View::Thing(w.1));
    w.0.act();
    w.says("I ask the one at the till.");
    let ask = w.add(asked(till, "Where does it round?", None));
    let Body::Did(did) = &ask.body else { panic!() };
    let to = did.said.as_ref().unwrap().id;
    let Body::Call(test) = call(Tool::Run, "npm test", None) else { unreachable!() };
    w.add(Body::Call(Call { state: CallState::Failed, result: "2 failed".into(), ..test }));
    let why = Some(Why::Failed("No room left".into()));
    let answers =
        vec![nova_model::Answered { to, from: till, last: None, why, line: "went wrong: No room left".into() }];
    let text = format!("{} \"Till\" went wrong: No room left. It said nothing.", tools::short(till.0));
    let by = Who::Agent(w.1);
    w.add(Body::Said(Said {
        by,
        text,
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers,
        left_out: false,
        chosen: vec![],
    }));
    w.says("Neither works.");
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.0.app.desk.stand(w.1, u64::MAX);
    w.0.act();
    let sees = w.sees();
    let at = |what: &str| sees.iter().filter(|it| it.contains(what)).count();
    assert_eq!((at("> Till: went wrong: No room left (2)"), at("failed: \"2 failed\"")), (1, 1), "{sees:?}");
    let fold = w.0.rows(w.1).iter().position(|it| matches!(it, Is::Fold { .. })).unwrap();
    w.press(fold);
    w.press(fold + 1);
    let sees = w.sees();
    let at = |what: &str| sees.iter().filter(|it| it.contains(what)).count();
    assert_eq!((at("Till: "), at("Run tests")), (1, 1), "{sees:?}");
}

/// Opened, an answer says all that came back: why there is no more of it, and which files it changed. What the engine adds for
/// the agent alone is said by none of them.
#[test]
fn an_answer_that_is_opened_says_how_it_ended_and_nothing_that_is_for_the_agent() {
    let copies = "What they changed lies in their copies. The tool say with take: true, to: all brings all of it into the project.";
    for (came, says) in [
        ("is done. It says:\n\nIn cart.ts.", "In cart.ts."),
        ("went wrong: No room left. It says:\n\nHalf of it.", "went wrong: No room left. It says:\n\nHalf of it."),
        ("is done. It said nothing.\nFiles: cart.ts", "is done. It said nothing.\nFiles: cart.ts"),
        (
            "is done. The first part of what it says (read has the rest):\n\nOne",
            "is done. The first part of what it says (read has the rest):\n\nOne",
        ),
        ("was stopped by the person. It says:\n\nI look.", "was stopped by the person. It says:\n\nI look."),
    ] {
        let mut w = Works::new();
        let (till, prices) = (w.0.thread(0, "Till"), w.0.thread(0, "Prices"));
        w.0.app.desk.go(View::Thing(w.1));
        w.0.act();
        let answers = [prices, till].map(|from| nova_model::Answered {
            to: ItemId::new(),
            from,
            last: None,
            why: Some(Why::Done),
            line: "Done".into(),
        });
        let [one, two] = [prices, till].map(|it| tools::short(it.0));
        let text = format!("{one} \"Prices\" {came}\n\n{two} \"Till\" {came}\n\n{copies}");
        let mut body = letter(w.1, &text, Sent::Taken);
        let Body::Said(said) = &mut body else { unreachable!() };
        said.answers = answers.into();
        w.add(body);
        w.press(0);
        let rows = w.0.rows(w.1);
        let Is::Passed { all, open: true } = &rows[0] else { panic!("{rows:?}") };
        let whole: Vec<_> = all.iter().flat_map(|it| &it.all).map(|it| it.1).collect();
        assert_eq!(whole, [says, says]);
    }
}

/// Mostly an answer comes when the turn that asked is over, and begins the next one. The question waits no more then.
#[test]
fn a_question_that_was_answered_in_a_later_turn_does_not_say_that_it_waits() {
    let mut w = Works::new();
    let till = w.0.thread(0, "Till");
    w.0.app.desk.go(View::Thing(w.1));
    w.0.act();
    let ids = [ItemId::new(), ItemId::new()];
    for id in ids {
        let mut body = asked(till, "Where does it round?", None);
        let Body::Did(did) = &mut body else { unreachable!() };
        did.said = Some(nova_model::Sending { id, line: "Where does it round?".into(), waits: true });
        w.add(body);
    }
    w.says("I wait for it.");
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    let waits =
        |w: &Works| w.0.rows(w.1).iter().any(|it| matches!(it, Is::Passed { all, .. } if all[0].waits.is_some()));
    let version = |w: &Works| {
        let desk = &w.0.app.desk;
        let rows = (0..).map_while(|at| desk.row(w.1, at)).filter(|it| matches!(it.is, Is::Passed { .. }));
        rows.map(|it| it.version).collect::<Vec<_>>()
    };
    assert!(waits(&w));
    w.2 = Some(RunId(w.0.all[0].id()));
    for (to, still) in ids.into_iter().zip([true, false]) {
        let was = version(&w);
        let mut body =
            letter(w.1, &format!("{} \"Till\" is done. It says:\n\nHere.", tools::short(till.0)), Sent::Taken);
        let Body::Said(said) = &mut body else { unreachable!() };
        let (why, line) = (Some(Why::Done), "Here.".into());
        said.answers = vec![nova_model::Answered { to, from: till, last: None, why, line }];
        w.add(body);
        assert_eq!((waits(&w), version(&w) != was), (still, true), "and the window draws it again");
    }
}

/// The words of a search are for a person. A pattern of signs stands under the line.
#[test]
fn no_pattern_of_a_search_stands_in_a_line() {
    let line = |target: &str, state| {
        nova_desk::words::line(&Call { tool: Tool::Search, target: target.into(), state, ..Call::default() })
    };
    let (runs, done) = (CallState::Running, CallState::Done);
    assert_eq!(line("getApiKey", runs), "Searching the code for getApiKey");
    assert_eq!(line("gift price", done), "Searched the code for gift price");
    assert_eq!(line("round(", done), "Searched the code for round(", "a person reads that");
    for signs in [r"apiKey\.resolve|getApiKey", r"\bown\b", r"round\(", "**/*.rs", "", "\\"] {
        assert_eq!((line(signs, runs), line(signs, done)), ("Searching the code".into(), "Searched the code".into()));
    }
}

/// Several that one turn put on some work are one block in the talk: how many are done, and the last two messages that have no
/// line there. It stays when the steps are put away, then as its head alone, and opens into who helped.
#[test]
fn several_that_help_are_one_block_in_the_talk() {
    use nova_model::{Ended, Hop, Sending};
    let mut w = World::new(1);
    let a = w.thread(0, "Checkout");
    let who: Vec<ThingId> = ["Till", "Prices", "Phone"].into_iter().map(|name| w.thread(0, name)).collect();
    for it in &who {
        w.all[0].change(*it, |it| (it.from, it.mark) = (Some(a), Mark::Working { work: Work::Run }));
    }
    w.app.desk.go(View::Thing(a));
    w.act();
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let ids: Vec<ItemId> = (0..4).map(|_| ItemId(w.all[0].id())).collect();
    let starts = |n: usize| {
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: tools::What::Helper,
            thing: Some(who[n]),
            name: "Then".into(),
            no: None,
            picture: None,
            set: None,
            said: Some(Sending { id: ids[n], line: format!("Order {n}"), waits: true }),
        })
    };
    let run = Some(RunId::new());
    let add = |w: &mut World, body| {
        let it = w.all[0].item(a, run, body);
        w.all[0].write(vec![], vec![it]);
        w.rest();
    };
    add(&mut w, words("I put three on it."));
    add(&mut w, starts(0));
    assert!(matches!(&w.rows(a)[1], Is::Job { .. }), "one alone has the same block");
    add(&mut w, words("And two more."));
    add(&mut w, starts(1));
    add(&mut w, starts(2));
    let at = |w: &World| -> Vec<usize> {
        (0..w.app.desk.rows(a)).filter(|at| matches!(w.app.desk.row(a, *at).unwrap().is, Is::Job { .. })).collect()
    };
    let job = |w: &World| {
        let row = w.app.desk.row(a, at(w)[0]).unwrap();
        let Is::Job { open, .. } = row.is else { panic!() };
        let job = w.app.desk.job(a, row.id, open);
        (job.name.clone(), job.says(), job.crew.iter().map(|it| it.does.clone()).collect::<Vec<_>>())
    };
    assert_eq!((at(&w), w.rows(a).len()), (vec![1], 3), "{:?}", w.rows(a));
    assert_eq!((job(&w).0, job(&w).1, job(&w).2.len()), ("3 helpers".into(), "3 working".into(), 3));
    let version = |w: &World| w.app.desk.row(a, at(w)[0]).unwrap().version;
    let was = version(&w);
    // Two of them talk, and one is done.
    let hop = Hop {
        n: 9,
        id: ids[3],
        answer: false,
        from: who[0],
        to: who[1],
        at: w.all[0].now + 1,
        line: "Which one is right?".into(),
        sent: Sent::Taken,
        waits: true,
        item: None,
    };
    w.all[0].hops = Some(vec![hop]);
    w.all[0].now += 5;
    let now = w.all[0].now;
    w.all[0].change(who[2], |it| (it.mark, it.touched, it.part) = (Mark::Idle, now, Some("Look".into())));
    w.rest();
    assert_eq!((job(&w).0, job(&w).1, job(&w).2.len()), ("3 helpers".into(), "2 working, 1 done".into(), 3));
    assert_ne!(version(&w), was, "the window hears of it");
    assert_eq!(w.app.desk.follows(a), "1 message");
    add(&mut w, words("They are at it."));
    add(&mut w, Body::Ended(Ended::default()));
    // The answer of one stands below, so its order is not said again above it.
    let answers = vec![nova_model::Answered {
        to: ids[2],
        from: who[2],
        last: None,
        why: Some(Why::Done),
        line: "All prices are right.".into(),
    }];
    let below = |answers| {
        Body::Said(Said {
            by: Who::Agent(a),
            text: "It is done.".into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers,
            left_out: false,
            chosen: vec![],
        })
    };
    let run = Some(RunId::new());
    let it = w.all[0].item(a, run, below(answers));
    w.all[0].write(vec![], vec![it]);
    w.rest();
    assert_eq!((at(&w).len(), job(&w).2.len()), (1, 3), "two are still at it");
    // Another turn, and all of them came to an end.
    let run = Some(RunId::new());
    let it = w.all[0].item(a, run, words("Next."));
    w.all[0].write(vec![], vec![it]);
    w.all[0].change(who[0], |it| (it.mark, it.part) = (Mark::Idle, Some("Look".into())));
    w.all[0].change(who[1], |it| (it.mark, it.part) = (Mark::Stopped, Some("Look".into())));
    w.rest();
    let end = w.app.desk.rows(a) - 1;
    let from = w.app.desk.stands_from(a, end).unwrap();
    w.app.desk.stand(a, from);
    w.act();
    // One failed, so it stays open until the person begins something else (28 December).
    assert_eq!((job(&w).0, job(&w).2.len()), ("Look, 2 of 3 helpers done".into(), 3));
    assert!(job(&w).1.starts_with("1 failed"), "{:?}", job(&w));
    assert!(
        w.rows(a).iter().all(|it| !matches!(it, Is::Fold { .. })),
        "there is nothing else to open: {:?}",
        w.rows(a)
    );
    let id = w.app.desk.row(a, at(&w)[0]).unwrap().id;
    w.app.desk.unfold(a, id);
    w.act();
    assert!(job(&w).2.is_empty(), "the person folds it all the same: {:?}", job(&w));
    w.app.desk.unfold(a, id);
    w.act();
    // In the middle of a talk nobody changes place, also not the one that failed (28 December).
    assert_eq!(job(&w).2, ["Till", "Prices", "Phone"]);
}

/// "All 119 messages" stood beside five that had just begun: those were of all that the session ever started.
#[test]
fn a_block_counts_and_opens_only_what_was_said_with_those_in_it() {
    use nova_model::{Hop, Sending};
    let mut w = World::new(1);
    let a = w.thread(0, "Checkout");
    let [before, till, prices] = ["Before", "Till", "Prices"].map(|name| w.thread(0, name));
    let began = w.all[0].now;
    w.all[0].now += 100;
    let now = w.all[0].now;
    for it in [before, till, prices] {
        let made = if it == before { began } else { now };
        w.all[0].change(it, |it| (it.from, it.made) = (Some(a), made));
    }
    // Of 450 only three are between the session and the two of this block, one of them long ago.
    let hop = |n: u64| {
        let (from, to) = match n {
            110 => (a, till),
            120 => (till, a),
            130 => (till, prices),
            300 => (a, prices),
            _ => (a, before),
        };
        Hop {
            n,
            id: ItemId::new(),
            answer: n == 120,
            from,
            to,
            at: began + n as i64,
            line: format!("Line {n}"),
            sent: Sent::Taken,
            waits: false,
            item: None,
        }
    };
    w.all[0].hops = Some((1..=450).map(hop).collect());
    w.app.desk.go(View::Thing(a));
    w.act();
    let run = Some(RunId::new());
    for it in [till, prices] {
        let said = Some(Sending { id: ItemId::new(), line: "Look".into(), waits: true });
        let did = tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: tools::What::Helper,
            thing: Some(it),
            name: "Then".into(),
            no: None,
            picture: None,
            set: None,
            said,
        };
        let it = w.all[0].item(a, run, Body::Did(did));
        w.all[0].write(vec![], vec![it]);
        w.rest();
    }
    let job = |w: &World| {
        let row = (0..w.app.desk.rows(a)).map(|at| w.app.desk.row(a, at).unwrap());
        let row = row.into_iter().find(|it| matches!(it.is, Is::Job { .. })).unwrap();
        w.app.desk.job(a, row.id, true)
    };
    // The newest 200 are here, and before them may be more of theirs.
    assert_eq!((job(&w).messages.as_deref(), w.all[0].asked_hops), (Some("1+ messages"), 1));
    let among = job(&w).among;
    w.app.desk.follow_job(among);
    w.rest();
    let theirs = |w: &World| {
        let (trace, of) = (w.app.desk.trace(a).unwrap(), w.app.desk.among(a).unwrap());
        trace.letters().filter(|it| of.has(it)).map(|it| it.line.into_owned()).collect::<Vec<_>>()
    };
    assert_eq!(theirs(&w), ["Line 110", "Line 120", "Line 300"], "all of them, and no other");
    assert_eq!(job(&w).messages.as_deref(), Some("3 messages"), "so the number is right, with older ones left out");
    assert_eq!((w.app.desk.trace(a).unwrap().older, w.all[0].asked_hops), (true, 2), "only as far as their beginning");
    w.app.desk.follow_all(a);
    w.rest();
    assert!(w.app.desk.among(a).is_none(), "one press away is everybody's");
    // Over, it is the same number.
    for it in [till, prices] {
        w.all[0].change(it, |it| it.mark = Mark::Idle);
    }
    w.rest();
    assert_eq!(job(&w).messages.as_deref(), Some("3 messages"));
}

/// Two messages of one moment can have the same place. Both are there.
#[test]
fn two_messages_with_the_same_place_are_both_there() {
    use nova_model::Hop;
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "Till"), w.thread(0, "Prices"));
    w.all[0].change(b, |it| it.from = Some(a));
    let hop = |line: &str| Hop {
        n: 7,
        id: ItemId::new(),
        answer: false,
        from: a,
        to: b,
        at: 7,
        line: line.into(),
        sent: Sent::Taken,
        waits: false,
        item: None,
    };
    w.all[0].hops = Some(vec![hop("One"), hop("Two")]);
    w.app.desk.go(View::Trace(a));
    w.rest();
    let mut lines: Vec<_> = w.app.desk.trace(a).unwrap().letters().map(|it| it.line.to_string()).collect();
    lines.sort();
    assert_eq!(lines, ["One", "Two"]);
}

/// All messages of one piece of work stand beside the session that began it, the newest 200 first. They are asked for
/// again when something happens there and not otherwise, nothing of it is written down, and Back leads to them.
#[test]
fn all_messages_of_a_piece_of_work_are_followed_beside_it() {
    use nova_model::Hop;
    let mut w = World::new(1);
    let (a, b, other) = (w.thread(0, "Till"), w.thread(0, "Prices"), w.thread(0, "Garden"));
    w.all[0].change(b, |it| it.from = Some(a));
    let hop = |n: u64, id: ItemId| Hop {
        n,
        id,
        answer: n.is_multiple_of(2),
        from: if n.is_multiple_of(2) { b } else { a },
        to: if n.is_multiple_of(2) { a } else { b },
        at: n as i64 * 1_000,
        line: format!("Line {n}"),
        sent: Sent::Taken,
        waits: false,
        item: Some(id),
    };
    let ids: Vec<ItemId> = (0..=251).map(|_| ItemId(w.all[0].id())).collect();
    w.all[0].hops = Some((1..=250).map(|n| hop(n, ids[n as usize])).collect());
    let there = w.all[0].item(b, None, Body::Words { text: "Here it is".into(), done: true });
    w.all[0].hops.as_mut().unwrap()[249].item = Some(there.id);
    w.all[0].write(vec![], vec![there]);
    w.app.desk.go(View::Thing(b));
    w.act();
    w.rest();
    assert_eq!(w.all[0].asked_hops, 0, "nobody looks");
    let kept = |w: &World| w.app.soon.get("places").cloned().flatten().or_else(|| w.app.disk.get("places").cloned());
    w.app.desk.follow_all(b);
    w.act();
    w.rest();
    let trace = |w: &World| {
        let it = w.app.desk.trace(a).unwrap();
        (it.many(), it.older, it.letters().next().unwrap().line.into_owned())
    };
    assert_eq!(
        (trace(&w), w.all[0].asked_hops),
        ((200, true, "Line 51".into()), 1),
        "by its beginning, from whichever session one comes"
    );
    assert!(
        w.app.desk.tab().unwrap().panes().iter().any(|it| it.view == View::Trace(a))
            && w.app.desk.tab().unwrap().pane_of(View::Thing(b)).is_some()
    );
    assert!(!String::from_utf8(kept(&w).unwrap()).unwrap().contains("trace"), "an older window could not read it");
    assert_eq!(
        (w.app.desk.follows(b), nova_desk::words::no_answer(4_999), nova_desk::words::no_answer(5_000)),
        ("All 200+ messages".into(), "No answer yet".into(), "No answer yet, 5 s".into())
    );
    w.app.desk.older_letters(a);
    w.act();
    w.rest();
    assert_eq!((trace(&w), w.all[0].asked_hops), ((250, false, "Line 1".into()), 2));
    // Something happens elsewhere, and then in the work.
    w.all[0].add(other, Body::Words { text: "Flowers".into(), done: true });
    w.rest();
    assert_eq!(w.all[0].asked_hops, 2, "that is not its work");
    w.all[0].hops.as_mut().unwrap().push(hop(251, ids[251]));
    w.all[0].now += 5_000;
    let now = w.all[0].now;
    w.all[0].change(b, |it| it.touched = now);
    w.rest();
    assert_eq!((trace(&w), w.all[0].asked_hops), ((251, false, "Line 1".into()), 3), "what was here stays");
    // To where it was said, and back.
    let place = w.app.desk.trace(a).unwrap().letters().find(|it| it.line == "Line 250").unwrap().place;
    w.app.shows.clear();
    w.app.desk.go_to_letter(a, place);
    w.act();
    w.rest();
    assert_eq!((w.app.desk.front(), w.app.desk.came_by(b)), (View::Thing(b), Some(a)));
    assert!(w.app.shows.iter().any(|it| matches!(it, Show::At { thing, .. } if *thing == b)), "{:?}", w.app.shows);
    w.app.desk.back_to_letters();
    w.act();
    assert!(w.app.desk.tab().unwrap().pane_of(View::Trace(a)).is_some() && w.app.desk.came_by(b).is_none());
    // Followed from another session it stands there, and nowhere twice.
    w.app.desk.go(View::Thing(a));
    w.app.desk.follow_all(a);
    w.act();
    assert!(
        w.app.desk.tab().unwrap().pane_of(View::Thing(a)).is_some()
            && w.app.desk.tab().unwrap().pane_of(View::Trace(a)).is_some()
    );
    w.app.desk.go(View::Thing(b));
    w.act();
    assert!(w.app.desk.tab().unwrap().pane_of(View::Trace(a)).is_none());
    w.app.desk.go(View::Trace(a));
    w.act();
    // An engine of a time before that says so, once.
    w.all[0].hops = None;
    w.all[0].change(b, |it| it.touched = now + 1);
    w.rest();
    assert_eq!(w.app.desk.trace(a).unwrap().no.as_deref(), Some("Update Nova on Desktop."));
}

/// A command that failed says how it ended and why, and only there. Pictures of a chapter are one row in
/// it, and the last of the turn are there before it is opened.
#[test]
fn an_opened_turn_shows_what_counts_of_a_tool() {
    let mut w = World::new(1);
    let t = w.thread(0, "Till");
    let run = Some(RunId(w.all[0].id()));
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let ran = |target: &str, state, result: &str, out: &str| {
        Body::Call(Call {
            tool: Tool::Run,
            target: target.into(),
            state,
            result: result.into(),
            out: out.into(),
            ..Call::default()
        })
    };
    let seen = |name: &str, path: &str| {
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: tools::What::Looked,
            thing: None,
            name: name.into(),
            no: None,
            picture: Some(path.into()),
            set: None,
            said: None,
        })
    };
    let mut all = vec![
        words("Let me build it."),
        ran("make", CallState::Failed, "exit 1", "one\ntwo\n\nthree  \nfour\n\n"),
        ran("npm test", CallState::Failed, "2 failed", "2 failed"),
        ran("ls", CallState::Done, "4 lines", "a\nb\nc\nd"),
        words("Let me look at the till."),
    ];
    // More steps than have room, and only then a look.
    let steps = || (0..12).map(|n| ran(&format!("step{n} it"), CallState::Done, "", ""));
    all.extend(steps());
    all.extend([
        seen("The till", "/seen/1.png"),
        words("Let me look at the list."),
        seen("The list", "/seen/2.png"),
        seen("The day", "/seen/3.png"),
    ]);
    all.extend(steps());
    all.extend([
        seen("The list", "/seen/4.png"),
        words("Let me tidy up."),
        ran("rm it", CallState::Done, "", ""),
        words("Done."),
    ]);
    all.push(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    for body in all {
        w.all[0].now += 1_000;
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    }
    let press = |w: &mut World, says: &str| {
        let at = (0..w.app.desk.rows(t))
            .find(|at| matches!(w.app.desk.row(t, *at).unwrap().is, Is::Head { says: name, .. } if name == says))
            .unwrap();
        let id = w.app.desk.row(t, at).unwrap().id;
        w.app.desk.unfold(t, id);
        w.act();
    };
    let seen = |w: &World| -> Vec<(u8, Vec<String>)> {
        let rows = (0..w.app.desk.rows(t)).map(|at| w.app.desk.row(t, at).unwrap());
        rows.filter_map(|row| {
            if let Is::Work(it) = &row.is {
                Some((row.inside, it.pictures.iter().map(|it| it.0.to_owned()).collect::<Vec<_>>()))
            } else {
                None
            }
        })
        .filter(|it| !it.1.is_empty())
        .collect()
    };
    let fold = w.app.desk.row(t, 0).unwrap().id;
    w.app.desk.unfold(t, fold);
    w.act();
    for chapter in ["Let me look at the till.", "Let me look at the list."] {
        press(&mut w, chapter);
    }
    // Each has the name that it had when it came.
    let names: Vec<_> = w
        .rows(t)
        .into_iter()
        .filter_map(|it| if let Is::Work(it) = it { Some(it.pictures) } else { None })
        .flatten()
        .map(|it| it.2)
        .collect();
    assert_eq!(names, ["The till", "The list", "The day", "The list"]);
    let all = [&[1][..], &[2, 3], &[4]].map(|it| (2, it.iter().map(|n| format!("/seen/{n}.png")).collect()));
    assert_eq!(seen(&w), all, "each stands where it came, none twice, and none behind the rest");
    assert!(
        w.rows(t).iter().any(|it| matches!(it, Is::Head { says: "Let me look at the till.", open: true, .. })),
        "{:?}",
        w.rows(t)
    );
    press(&mut w, "Let me build it.");
    opens_all(&mut w, t);
    let calls: Vec<_> = w
        .rows(t)
        .into_iter()
        .filter_map(|it| {
            if let Is::Live { it, .. } = it {
                Some((it.says.clone(), format!("{}{}", it.came, it.wrong), it.last.join("|")))
            } else {
                None
            }
        })
        .take(3)
        .collect();
    let is = |thing: &str, came: &str, last: &str| (thing.to_owned(), came.to_owned(), last.to_owned());
    assert_eq!(calls, [is("make", "exit 1", "one|two|three|four"), is("Run tests", "2 failed", ""), is("ls", "", "")]);
    // Opened it has all of it, once.
    let at = (0..w.app.desk.rows(t))
        .find(|at| matches!(w.app.desk.row(t, *at).unwrap().is, Is::Live { it, .. } if it.says == "make"))
        .unwrap();
    let id = w.app.desk.row(t, at).unwrap().id;
    w.app.desk.unfold(t, id);
    w.act();
    assert!(
        matches!(w.app.desk.row(t, at).unwrap().is, Is::Live { it, .. } if it.last.is_empty() && it.open.as_ref().unwrap().out.contains("one"))
    );
}

/// A turn that is over, opened: one line for each thing that it set out to do, and what counts most of it.
#[test]
fn an_opened_turn_is_told_by_its_chapters() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let ran = |target: &str, state, result: &str| {
        Body::Call(Call { tool: Tool::Run, target: target.into(), state, result: result.into(), ..Call::default() })
    };
    let (done, failed) = (CallState::Done, CallState::Failed);
    let thought = |text: &str| Body::Thought { text: text.into(), took: Some(4_000) };
    let mut all = vec![
        thought("Where?"),
        words("I will look at where the order is sent first."),
        call(Tool::Read, "a.ts", None),
        call(Tool::Read, "b.ts", None),
        thought("Hm."),
        ran("npm test", failed, "2 failed"),
        ran("npm test", failed, "2 failed"),
        ran("make", failed, "1 failed"),
        ran("make", done, "exit 0"),
        words("They call it twice. Now I'll count a press once."),
        call(Tool::Write, "pay.ts", changed(42, 9)),
        words("Let me try it on a phone."),
        ran("adb install app", failed, "1 failed"),
        words("Let me run all tests."),
        ran("npm test", done, "14 passed"),
        ran("npm run build", CallState::CutOff, ""),
        words("Done."),
        Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }),
    ];
    for body in all.drain(..) {
        w.all[0].now += 1_000;
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    }
    let press = |w: &mut World, at: usize| {
        let id = w.app.desk.row(t, at).unwrap().id;
        w.app.desk.unfold(t, id);
        w.act();
    };
    let told = |w: &World| {
        let one = |row: nova_desk::Row| match row.is {
            Is::Head { says: name, wrong, figure, changes, .. } => {
                let lines = changes.map(|it| words::lines(it.added, it.removed)).unwrap_or_default();
                format!("{}{} {name}: {figure}{lines}", row.inside, if wrong { "x" } else { "" })
            }
            Is::Quiet { says, .. } => format!("{} {says}", row.inside),
            Is::Work(it) => format!("{} {} {}: {}", row.inside, it.verb, it.thing, it.result),
            Is::Thinks { text, .. } => format!("{} thinks {text}", row.inside),
            Is::Live { it, .. } => {
                let lines = it.changes.map(|it| words::lines(it.added, it.removed)).unwrap_or_default();
                format!("{} {}: {}{}{lines}", row.inside, it.says, it.came, it.wrong)
            }
            Is::Words { text, .. } => format!("{} {text}", row.inside),
            Is::Fold { .. } => "fold".into(),
            other => panic!("{other:?}"),
        };
        (0..w.app.desk.rows(t))
            .map(|at| w.app.desk.row(t, at).unwrap())
            .filter(|row| !matches!(row.is, Is::Files(_)))
            .map(one)
            .collect::<Vec<_>>()
    };
    press(&mut w, 0);
    // The heads that stood there, with the same words and each shut (#755, number 182). Until 0.0.14 they were worded anew.
    let chapters = [
        "fold",
        // It thought before it said the first of them, and that stood there, too.
        "2 thinks Where?",
        "0 I will look at where the order is sent first.: 2 files read",
        "0 They call it twice. Now I'll count a press once.: +42 -9",
        "0x Let me try it on a phone.: 1 failed",
        "0 Let me run all tests.: 14 passed",
        "0 Done.",
    ];
    assert_eq!(told(&w), chapters);
    press(&mut w, 3);
    assert_eq!(told(&w)[4..5], ["2 Edit pay.ts: +42 -9"]);
    press(&mut w, 3);
    // Only this one opens, and has each step as it stood, one line for each.
    press(&mut w, 2);
    let steps = [
        "2 Read a.ts: ",
        "2 Read b.ts: ",
        "2 thinks Hm.",
        "2 Run tests: 2 failed",
        "2 Run tests: 2 failed",
        "2 make: 1 failed",
        "2 make: ",
    ];
    assert_eq!(told(&w), [&chapters[..3], &steps, &chapters[3..]].concat());
    assert!(matches!(&w.rows(t)[8], Is::Live { it, .. } if !it.broken), "it went well in the end");
    // The head closes it.
    press(&mut w, 0);
    assert_eq!(told(&w), ["fold", "0 Done."]);
    press(&mut w, 0);
    assert_eq!(told(&w), chapters);
}

/// What the person decided stands in a turn that was opened, between the chapters and not in one, and in what is still
/// told in full right under the steps before it. Words behind it, or behind those that were asked to help, begin a chapter.
#[test]
fn what_was_decided_stands_between_the_chapters() {
    let mut w = World::new(1);
    let t = w.thread(0, "Till");
    let who: Vec<ThingId> = ["Door", "Garden"].into_iter().map(|name| w.thread(0, name)).collect();
    w.app.desk.go(View::Thing(t));
    w.act();
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let starts = |id: ItemId, n: usize| {
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: tools::What::Helper,
            thing: Some(who[n]),
            name: "Then".into(),
            no: None,
            picture: None,
            set: None,
            said: Some(nova_model::Sending { id, line: "Look".into(), waits: false }),
        })
    };
    let kind = AskKind::Choice {
        options: ["Lock it", "Count one"].map(|it| Choice { label: it.into(), note: String::new() }).to_vec(),
        many: false,
        free: true,
    };
    let ask = Ask {
        id: AskId(w.all[0].id()),
        kind,
        text: "Which way?".into(),
        why: String::new(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: nova_model::Wants::Word,
        state: AskState::Answered(Answer::Picked(vec![0])),
    };
    let ids = [0; 2].map(|_| ItemId(w.all[0].id()));
    let run = Some(RunId(w.all[0].id()));
    let all = [
        words("I will look at where it charges."),
        call(Tool::Read, "a.ts", None),
        Body::Ask(ask),
        words("Two helpers look at the others."),
        starts(ids[0], 0),
        starts(ids[1], 1),
        words("Now I'll lock the button."),
        call(Tool::Write, "pay.ts", changed(4, 1)),
        words("Done."),
        Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }),
    ];
    let items: Vec<_> = all.into_iter().map(|body| w.all[0].item(t, run, body)).collect();
    w.all[0].write(vec![], items);
    w.app.desk.stand(t, 1);
    w.rest();
    // What it did before is folded, and what the person decided stands.
    assert!(matches!(&w.rows(t)[1], Is::Ask(it) if !it.open), "{:?}", w.rows(t));
    let head = w.app.desk.row(t, 0).unwrap().id;
    w.app.desk.unfold(t, head);
    w.act();
    assert_eq!(
        (w.app.desk.step(t, 1), w.app.desk.step(t, 2)),
        (Some([true, false]), Some([false, true])),
        "it closes the steps before it"
    );
    w.app.desk.unfold(t, head);
    w.app.desk.stand(t, u64::MAX);
    w.act();
    let id = w.app.desk.row(t, 0).unwrap().id;
    w.app.desk.unfold(t, id);
    w.act();
    let told: Vec<_> = w
        .rows(t)
        .into_iter()
        .map(|is| match is {
            Is::Head { says, figure, .. } => format!("{says}: {figure}"),
            Is::Ask(it) => format!("{} {}", it.text, it.answer.unwrap_or_default()),
            Is::Job { .. } => "both".into(),
            Is::Fold { .. } => "fold".into(),
            Is::Words { text, .. } => text.into(),
            Is::Files(_) => "files".into(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        told,
        [
            "fold",
            "I will look at where it charges.: 1 file read",
            "Which way? Lock it",
            "Two helpers look at the others.: ",
            "both",
            "Now I'll lock the button.: ",
            "Done.",
            "files"
        ]
    );
}

/// What runs on behind stands over the box, so the talk does not say it as well, also when the turn is over. Its line comes
/// with what came of it.
#[test]
fn what_runs_on_behind_is_said_once() {
    let mut w = World::new(1);
    let t = w.thread(0, "Till");
    w.app.desk.go(View::Thing(t));
    w.act();
    let run = Some(RunId(w.all[0].id()));
    let dev = |state| {
        Body::Call(Call { tool: Tool::Run, target: "npm run dev".into(), state, behind: true, ..Call::default() })
    };
    let ended = Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
    let all = [
        call(Tool::Read, "a.ts", None),
        dev(CallState::Running),
        Body::Words { text: "It runs.".into(), done: true },
        ended,
    ];
    let items: Vec<_> = all.into_iter().map(|body| w.all[0].item(t, run, body)).collect();
    // The engine writes its end where it began.
    let mut runs = Item { n: 2, ..items[1].clone() };
    w.all[0].write(vec![], items);
    w.app.desk.stand(t, 1);
    w.rest();
    assert_eq!(w.app.desk.helping(t).len(), 1);
    assert_eq!(goes(&w, t), ["Read a.ts"]);
    runs.body = dev(CallState::Done);
    w.all[0].write(vec![], vec![runs]);
    w.rest();
    opens_all(&mut w, t);
    let did: Vec<_> = w.rows(t).iter().filter_map(did_of).collect();
    assert_eq!(did, ["Read a.ts", "npm run dev"], "nothing goes on any more");
}

/// A thought stands with all of its words where it was thought, also with the headline that its program gave to it, and is in
/// the work of its turn once that is put away.
#[test]
fn a_thought_says_what_it_is_about() {
    let mut w = Works::new();
    let thought = |text: &str| Body::Thought { text: text.into(), took: Some(8_000) };
    w.add(thought("**A lock that opens again**\n\nAlso when the bank says no."));
    assert_eq!(w.sees().len(), 1, "it stays where it was thought (#730)");
    w.add(call(Tool::Read, "a.ts", None));
    w.add(call(Tool::Run, "npm test", None));
    assert_eq!(w.sees(), ["  Read a.ts", "  Run tests"]);
    w.add(thought("**The test is faster**\n\nSo it has to be there at once."));
    w.add(call(Tool::Read, "b.ts", None));
    w.add(thought("No headline. Or is there?"));
    w.says("So.");
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.press(0);
    let rows = w.0.rows(w.1);
    let thinks = rows.iter().filter_map(|it| if let Is::Thinks { text, .. } = it { Some(text.clone()) } else { None });
    let all = thinks.collect::<String>();
    let about = ["A lock that opens again", "The test is faster", "No headline."];
    assert!(about.iter().all(|it| all.contains(it)), "{all}");
}

/// Each stands where it was thought. One without a word in it is nothing, and none has a hole in it.
#[test]
fn each_thought_stands_in_its_moment() {
    let mut w = Works::new();
    let thought = |text: &str| Body::Thought { text: text.into(), took: Some(8_000) };
    w.add(thought(
        "The rows come twice, so `cam` is asked for **twice**. I look at who asks.\n\n\n\n\nThen the till.\n\n",
    ));
    w.add(call(Tool::Read, "a.ts", None));
    w.add(thought("\n\n"));
    w.add(thought("**The test is faster**\n\nSo it has to be there at once."));
    w.add(call(Tool::Run, "npm test", None));
    w.says("It is the till.");
    let told = [
        "  thinks The rows come twice, so `cam` is asked for **twice**. I look at who asks.\n\nThen the till.",
        "  Read a.ts",
        "  thinks **The test is faster**\n\nSo it has to be there at once.",
        "  Run tests",
        "\"It is the till.\"",
    ];
    assert_eq!(w.sees(), [told[1], told[3], told[4]]);
    // Its turn is over, and who opens that finds all of them.
    shut(&mut w, Why::Done);
    w.press(0);
    assert_eq!(w.sees()[1..], told);
}

/// Also when all it did was one thing, or nothing, one can read what it thought once it has spoken.
#[test]
fn a_thought_with_little_work_is_not_lost() {
    for step in [true, false] {
        let mut w = Works::new();
        w.add(Body::Thought { text: "Who asks twice? I look.".into(), took: Some(2_000) });
        if step {
            w.add(call(Tool::Read, "a.ts", None));
        }
        w.says("The list.");
        assert_eq!(w.sees(), [if step { "  Read a.ts" } else { "  thinks Who asks twice? I look." }, "\"The list.\""]);
        w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
        w.press(0);
        opens_all(&mut w.0, w.1);
        assert!(w.sees().concat().contains("Who asks twice?"), "{:?}", w.sees());
    }
}

/// What comes stands under what was there: a helper that is done stands under the steps before it, and what is done next under
/// the helper.
#[test]
fn a_helper_that_is_done_stands_between_the_steps_before_and_after_it() {
    let mut w = Works::new();
    let helper =
        |state| Body::Call(Call { tool: Tool::Agent, target: "Who else rounds".into(), state, ..Call::default() });
    w.says("I look.");
    w.add(call(Tool::Read, "till.ts", None));
    w.add(call(Tool::Read, "receipt.ts", None));
    let sent = w.add(helper(CallState::Running));
    w.ends(&sent, CallState::Done);
    let kinds = |w: &Works| -> Vec<String> {
        let says = |it: Is| match it {
            Is::Live { it, .. } => it.says.clone(),
            Is::Work(it) => it.thing.to_string(),
            _ => "words".into(),
        };
        w.0.rows(w.1).into_iter().map(says).collect()
    };
    w.add(call(Tool::Read, "basket.ts", None));
    w.says("So it is.");
    let all = ["words", "words", "Read till.ts", "Read receipt.ts", "Who else rounds", "Read basket.ts", "words"];
    assert_eq!(kinds(&w), [&all[..2], &all[3..]].concat(), "the line that counts stands over the last three");
    opens_all(&mut w.0, w.1);
    // It had one step alone, and that stands in its place.
    assert_eq!(kinds(&w), all[1..]);
}

/// One that helps did not do what another one was asked. Opened each of them has its own line, also one that failed.
#[test]
fn another_helper_does_not_put_right_what_one_of_them_failed_at() {
    let mut w = Works::new();
    for (what, state) in [("Till", CallState::Failed), ("Prices", CallState::Done), ("Receipt", CallState::Failed)] {
        w.add(Body::Call(Call { tool: Tool::Agent, target: what.into(), state, ..Call::default() }));
    }
    w.says("That is all.");
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.0.app.desk.stand(w.1, u64::MAX);
    w.0.act();
    assert_eq!(reds(&w.0, w.1), ["Asked 3 helpers: 2 failed"], "shut it says both");
    w.press(0);
    w.press(1);
    let own = |it: &Is| if let Is::Work(it) = it { Some((it.thing.to_string(), it.wrong.is_some())) } else { None };
    let lines: Vec<_> = w.0.rows(w.1).iter().filter_map(own).collect();
    assert_eq!(lines, [("Till".into(), true), ("Prices".into(), false), ("Receipt".into(), true)]);
}

/// Forty thoughts between forty steps: the last step stands, and all before it is one line (99, #743).
/// A press shows all of it, in the order in which it came, and so does one on the line of the turn that is over.
#[test]
fn forty_steps_and_their_thoughts_are_a_few_lines() {
    let mut w = Works::new();
    for n in 0..40 {
        w.add(Body::Thought { text: format!("Look at part {n}. It is long."), took: Some(1_000) });
        let (tool, of) =
            if n % 2 == 0 { (Tool::Read, format!("{n}.ts")) } else { (Tool::Run, format!("npm test {n}")) };
        w.add(call(tool, &of, None));
    }
    let mut all: Vec<_> = (0..40)
        .flat_map(|n| {
            let did = if n % 2 == 0 { format!("  Read {n}.ts") } else { "  Run tests".into() };
            [format!("  thinks Look at part {n}. It is long."), did]
        })
        .collect();
    let shut =
        [&["  > Read 19 files, ran 18 commands".to_owned()][..], &[all[75].clone(), all[77].clone(), all[79].clone()]]
            .concat();
    assert_eq!(w.sees(), shut);
    w.press(0);
    let steps = all.clone();
    all.insert(0, "  v Read 19 files, ran 18 commands".into());
    assert_eq!(w.sees(), all);
    w.press(0);
    assert_eq!(w.sees(), shut);
    w.says("So it is.");
    all = [&shut[..], &["\"So it is.\"".into()]].concat();
    assert_eq!(w.sees(), all);
    w.add(Body::Ended(Ended { why: Why::Done, took: 90_000, ..Ended::default() }));
    w.0.all[0].change(w.1, |t| t.mark = Mark::Seen);
    w.0.app.desk.stand(w.1, u64::MAX);
    w.0.rest();
    assert!(
        matches!(w.0.rows(w.1)[0], Is::Fold { about: "Ran tests 20 times, read 20 files", .. }),
        "{:?}",
        w.0.rows(w.1)
    );
    w.press(0);
    assert_eq!((w.sees().len(), &w.sees()[1..81]), (82, &steps[..]), "each where it stood");
}

/// Claude Code tells first that it thinks this, and a moment later that it said it to the person. From then on nothing is
/// different from words that came as words: not while it works, not when it is over, and not when that is opened.
#[test]
fn a_thought_that_was_said_stands_as_words_do() {
    let thought = |text: &str, took| Body::Thought { text: text.into(), took };
    let told = |late: bool| {
        let (mut w, mut seen) = (Works::new(), vec![]);
        w.add(call(Tool::Read, "a.ts", None));
        w.add(call(Tool::Read, "b.ts", None));
        w.add(thought("They ask what we do.", Some(400)));
        let words = Body::Words { text: "We work on the till.".into(), done: true };
        if late {
            let item = w.add(thought("We work on the till.", None));
            assert!(w.0.app.desk.thinks(w.1).is_some_and(|it| it.live && it.text == "We work on the till."));
            w.0.all[0].write(vec![], vec![Item { body: words, ..item }]);
            w.0.rest();
        } else {
            w.add(words);
        }
        assert!(w.0.app.desk.thinks(w.1).is_none(), "it speaks to the person");
        seen.push(w.sees());
        w.add(call(Tool::Run, "npm test", None));
        w.add(thought("And now?", Some(1)));
        seen.push(w.sees());
        w.says("Done.");
        w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
        seen.push(w.sees());
        let folds = |at: &usize| matches!(w.0.app.desk.row(w.1, *at).unwrap().is, Is::Fold { .. });
        let fold = (0..w.0.app.desk.rows(w.1)).find(folds).unwrap();
        w.press(fold);
        seen.push(w.sees());
        seen
    };
    let seen = told(true);
    assert_eq!(seen, told(false));
    assert_eq!(seen[0].last().unwrap(), "\"We work on the till.\"");
}

/// What it thinks now is said over the box while it comes, and what the person says ends none that still goes on. Its line stands
/// in the talk from its first word on, and is the same one when it is over.
#[test]
fn a_thought_goes_on_only_while_it_comes_and_has_one_line() {
    let mut w = Works::new();
    let now = |w: &Works| w.0.app.desk.thinks(w.1).map(|it| (it.text.to_owned(), it.live));
    let thought = |text: &str, took| Body::Thought { text: text.into(), took };
    let said = |text: &str, sent| {
        let (text, by) = (text.into(), Who::Me);
        Body::Said(Said { by, text, files: vec![], pick: None, sent, answers: vec![], left_out: false, chosen: vec![] })
    };
    assert_eq!(now(&w), None);
    w.add(thought("", None));
    assert_eq!(now(&w), None, "a sign that it thinks says no word");
    let first = w.add(thought("Who asks twice?", None));
    w.add(said("And the tea", Sent::Taken));
    assert_eq!(now(&w), Some(("Who asks twice?".into(), true)));
    let line = w.0.app.desk.row_ids(w.1).next().map(|it| it.0);
    assert!(matches!(w.0.rows(w.1)[0], Is::Thinks { live: true, .. }), "{:?}", w.sees());
    // Its program ends it before it does something.
    w.0.all[0].write(vec![], vec![Item { body: thought("Who asks twice?", Some(2_000)), ..first }]);
    w.0.rest();
    assert_eq!((now(&w), &*w.sees()[0]), (None, "  thinks Who asks twice?"));
    assert!(matches!(w.0.rows(w.1)[0], Is::Thinks { live: false, .. }), "{:?}", w.sees());
    assert_eq!(w.0.app.desk.row_ids(w.1).next().map(|it| it.0), line);
    w.add(thought("The list does.", None));
    w.add(said("And the milk", Sent::Waiting));
    assert_eq!(now(&w), Some(("The list does.".into(), true)), "what waits stands behind it");
    w.add(runs(Tool::Run, "npm test"));
    assert_eq!(now(&w), None, "it does something");
    w.says("It is the list.");
    assert_eq!(now(&w), None);
    w.add(thought("Nothing more.", Some(1)));
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    assert_eq!(now(&w), None);
}

/// "Every step stays, and everything that happens streams" (the owner, #730): every
/// thought stands where it was thought, between the steps, the words and the helpers, and no later one moves it.
#[test]
fn every_thought_stands_where_it_was_thought() {
    for script in [
        "t1 s1 s2",
        "t1 s1 s2 w1",
        "s1 t1 w1",
        "t1 w1 s1",
        "t1 w1 t2 w2 s1 w3",
        "s1 h1 t1 w1 s2 w2",
        "t1 h1 s1",
        "t1 h1 s1 w1",
        "t1 w1",
        "s1 h1 t1 w1",
        "t1 t2 s1 t3",
    ] {
        let mut w = Works::new();
        // Nothing is folded, so that all of it is in sight.
        w.0.app.desk.hand_at(w.1, Hand::Above);
        let mut all = vec![];
        for step in script.split(' ') {
            let name = step.to_owned();
            match step.as_bytes()[0] {
                b't' => _ = w.add(Body::Thought { text: format!("{name}."), took: Some(900) }),
                b's' => _ = w.add(call(Tool::Write, &name, None)),
                b'h' => _ = w.add(call(Tool::Agent, &name, None)),
                _ => w.says(&name),
            }
            all.push(match step.as_bytes()[0] {
                b't' => format!("  thinks {name}."),
                b's' => format!("  Edit {name}"),
                b'h' => format!("  Asked {name}"),
                _ => format!("\"{name}\""),
            });
            assert_eq!(w.sees(), all, "{script}, at {step}");
        }
    }
    // One that was opened stays open, and goes with its turn.
    let mut w = Works::new();
    w.add(Body::Thought { text: "t1.".into(), took: Some(900) });
    w.press(0);
    w.add(call(Tool::Read, "s1", None));
    w.says("w1");
    assert!(matches!(w.0.rows(w.1)[0], Is::Thinks { open: true, .. }), "{:?}", w.sees());
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    assert!(matches!(w.0.rows(w.1)[0], Is::Fold { about: "Read s1", .. }), "{:?}", w.sees());
}

/// A thought changes nothing of the step beside it. "The thought has one place. The next one takes its turn there" (99, #743).
#[test]
fn a_single_step_stays_as_it_was_when_a_thought_joins_it() {
    let thought = |text: &str| Body::Thought { text: text.into(), took: Some(900) };
    for before in [true, false] {
        let mut w = Works::new();
        if before {
            w.add(thought("t1."));
        }
        w.add(call(Tool::Run, "rg one", None));
        if !before {
            w.add(thought("t1."));
        }
        let all = if before { &["  Search the project"][..] } else { &["  Search the project", "  thinks t1."] };
        assert_eq!(w.sees(), all);
        w.says("w1");
        assert_eq!(w.sees(), [&all[..], &["\"w1\""]].concat());
    }
}

/// A look is in front of its agent until that says what it does next. What the person has to do there keeps it there.
#[test]
fn what_an_agent_looked_at_is_behind_it_once_it_goes_on() {
    let mut w = World::new(1);
    let t = w.thread(0, "Till");
    w.app.desk.go(View::Thing(t));
    w.act();
    let run = Some(RunId(w.all[0].id()));
    let look = || {
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: tools::What::Looked,
            thing: None,
            name: "The till".into(),
            no: None,
            picture: Some("a.png".into()),
            set: None,
            said: None,
        })
    };
    let add = |w: &mut World, body| {
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
        w.rows(t)
            .into_iter()
            .filter_map(|it| if let Is::Work(it) = it { it.looks } else { None })
            .map(|it| it[1])
            .collect::<Vec<_>>()
    };
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    assert_eq!(add(&mut w, look()), [true]);
    assert_eq!(
        add(&mut w, call(Tool::Run, "curl localhost", None)),
        Vec::<bool>::new(),
        "it is a step as the others are, and in the line that counts with the next (99, #743)"
    );
    assert_eq!(add(&mut w, words("Now the report.")), Vec::<bool>::new());
    assert_eq!(add(&mut w, look()), [true], "what it saw before is folded with its part");
    add(&mut w, words("Sign in there, please."));
    w.asks(0, t, "Are you in?");
    w.rest();
    assert_eq!(add(&mut w, call(Tool::Read, "a.ts", None)), Vec::<bool>::new(), "and so is this one with the next");
}

/// While it goes through a page the picture of that is not here yet, and still the look has its place: there it is large.
#[test]
fn a_look_whose_picture_is_still_to_come_has_its_place() {
    for before in [false, true] {
        let mut w = World::new(1);
        let t = w.thread(0, "Till");
        w.app.desk.go(View::Thing(t));
        w.act();
        let look = |picture: &str| {
            Body::Did(tools::Did {
                sign_in: None,
                drew: None,
                sorted: None,
                leads: None,
                shown: false,
                url: None,
                what: tools::What::Looked,
                thing: None,
                name: "The till".into(),
                no: None,
                picture: Some(picture.into()),
                set: None,
                said: None,
            })
        };
        let mut all = vec![Body::Words { text: "I look into it.".into(), done: true }];
        if before {
            all.push(call(Tool::Read, "a.ts", None));
        }
        all.push(look(""));
        for body in all {
            w.all[0].add(t, body);
        }
        w.rest();
        let looks = |w: &World| -> Vec<_> {
            w.rows(t).into_iter().filter_map(|it| if let Is::Work(it) = it { it.looks } else { None }).collect()
        };
        assert_eq!(looks(&w), [[true, true]], "after a step: {before}, {:?}", w.rows(t));
        w.all[0].add(t, look("a.png"));
        w.rest();
        assert_eq!(looks(&w), [[false, true]], "one place for both, after a step: {before}");
        let says = format!(
            "{:?}",
            w.rows(t).iter().filter(|it| matches!(it, Is::Live { .. } | Is::Quiet { .. })).collect::<Vec<_>>()
        );
        assert!(!says.contains("Look"), "the row under its picture says it: {says}");
        assert_eq!(says.contains("a.ts"), before, "{says}");
    }
}

/// macOS did not let it. Only the person can change that, so its row stands there by itself and leads to where they do: while
/// it goes on, once it speaks, and in a turn that is over and opened.
#[test]
fn what_only_the_person_can_allow_has_a_row_of_its_own() {
    let mut w = Works::new();
    let ran = |result: &str| Call {
        tool: Tool::Other("Computer".into()),
        target: "Calendar".into(),
        state: CallState::Failed,
        result: result.into(),
        ..Call::default()
    };
    w.add(call(Tool::Read, "a.ts", None));
    w.add(Body::Call(ran(nova_model::NOT_LET)));
    let own = |w: &Works| {
        w.0.rows(w.1)
            .iter()
            .filter(|it| matches!(it, Is::Work(it) if it.result == words::of_note(nova_model::NOT_LET)))
            .count()
    };
    assert_eq!(own(&w), 1, "{:?}", w.sees());
    w.says("I ask for it.");
    assert_eq!(own(&w), 1, "{:?}", w.sees());
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    let t = w.1;
    w.0.app.desk.stand(t, u64::MAX);
    w.0.rest();
    w.press(0);
    assert_eq!(own(&w), 1, "{:?}", w.sees());
}

/// It said nothing: all of its steps are one line, and a press shows them.
#[test]
fn a_turn_without_words_is_told_by_the_kinds_of_its_steps() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let mut all = vec![];
    for n in 0..6 {
        all.extend([call(Tool::Read, &format!("a{n}.ts"), None), call(Tool::Read, &format!("b{n}.ts"), None)]);
        all.extend([call(Tool::Run, &format!("make {n}"), None), call(Tool::Run, &format!("test {n}"), None)]);
    }
    all.extend([
        Body::Words { text: "Done.".into(), done: true },
        Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }),
    ]);
    for body in all {
        w.all[0].now += 1_000;
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    }
    let id = w.app.desk.row(t, 0).unwrap().id;
    w.app.desk.unfold(t, id);
    w.act();
    assert!(matches!(w.rows(t)[0], Is::Fold { about: "Read 12 files and 12 more steps", .. }), "{:?}", w.rows(t)[0]);
    assert_eq!(w.rows(t).len(), 26, "one press, and each step is there as it stood");
}

/// Everything before the last words of an answer is behind one line: what it did with Nova's own tools too, what it heard
/// meanwhile, and work behind its words. What the person said in between stays where they said it.
#[test]
fn a_turn_has_one_line_for_all_that_was_done_in_it() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let did = |what, name: &str| {
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what,
            thing: None,
            name: name.into(),
            no: None,
            picture: None,
            set: None,
            said: None,
        })
    };
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let said = |by, text: &str| {
        Body::Said(Said {
            by,
            text: text.into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    let all = [
        said(Who::Me, "Look at it."),
        words("I look."),
        call(Tool::Read, "/Users/somebody/Library/Application Support/nova/notes.md", None),
        did(tools::What::Read, "/Users/somebody/Library/Application Support/nova/it.html"),
        did(tools::What::Opened, "it.html"),
        words("Half of it is there."),
        said(Who::Agent(t), "49f265 \"Add tea\" is done. It says: Good."),
        said(Who::Me, "Go on."),
        call(
            Tool::Run,
            "cat '/Users/somebody/Library/Application Support/nova/a.md' /etc/hosts C:\\work\\shop\\b.md | wc",
            None,
        ),
        did(tools::What::Ran, "it.html"),
        words("All of it."),
        call(Tool::Read, "d.ts", None),
        Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }),
    ];
    for body in all {
        w.all[0].now += 1_000;
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    }
    let rows = w.rows(t);
    let [Is::Said(_), Is::Fold { took: 9_000, .. }, Is::Said(on), Is::Words { text: "All of it.", .. }] = &rows[..]
    else {
        panic!("{rows:?}")
    };
    assert_eq!(on.text, "Go on.");
    let line = w.app.desk.row(t, 1).unwrap().id;
    w.app.desk.unfold(t, line);
    w.act();
    let chapters: Vec<_> =
        w.app.desk.row_ids(t).map(|it| it.0).filter(|it| it.part == nova_desk::Part::Chapter).collect();
    assert_eq!((chapters.len(), w.rows(t).len()), (2, 8));
    let shut = |at: &usize| matches!(w.app.desk.row(t, *at).unwrap().is, Is::Head { open: false, .. });
    let shut: Vec<_> = (0..w.app.desk.rows(t)).filter(shut).map(|at| w.app.desk.row(t, at).unwrap().id).collect();
    shut.into_iter().for_each(|it| w.app.desk.unfold(t, it));
    w.act();
    opens_all(&mut w, t);
    let told = [
        "Read notes.md",
        "Read it.html",
        "Open it.html",
        "Reply from Add tea",
        "cat 'a.md' /etc/hosts b.md | wc",
        "Work on it.html",
        "Read d.ts",
    ];
    let says = |is: &Is| match is {
        Is::Work(it) => Some(format!("{} {}", it.verb, it.thing)),
        it => did_of(it),
    };
    let all: Vec<_> = w.rows(t).iter().filter_map(says).collect();
    assert_eq!((all, w.rows(t).len()), (told.map(String::from).to_vec(), 14));
}

/// "Opened https://realtimeagents.org/skydive-index/ and 1 more", with "failed" behind each: they are pages with names, and
/// one that did not open says so, and why.
#[test]
fn what_an_agent_opened_is_one_line_with_the_names_and_says_what_did_not_open() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let page = |w: &mut World, name: &str| {
        let id = ThingId(w.all[0].id());
        let space = w.app.desk.thing(t).unwrap().workspace;
        let kind = Kind::Page { url: format!("https://{name}/"), profile: nova_model::Profile::Agents };
        let mut thing = Thing::new(id, space, kind, name.into(), w.all[0].now);
        thing.from = Some(t);
        w.all[0].put(thing);
        w.rest();
        id
    };
    let add = |w: &mut World, thing, name: &str, no: Option<&str>| {
        w.all[0].now += 1_000;
        let (name, no) = (name.into(), no.map(Into::into));
        let what = tools::What::Opened;
        let did = tools::Did {
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what,
            thing,
            name,
            no,
            picture: None,
            sign_in: None,
            set: None,
            said: None,
        };
        let item = w.all[0].item(t, run, Body::Did(did));
        w.all[0].write(vec![], vec![item]);
        w.rest();
    };
    let lines = |w: &World| {
        let one = |is| match is {
            Is::Rest { about, .. } => Some(about.to_owned()),
            Is::Live { it, .. } => Some(it.says.clone()),
            Is::Quiet { says, figure, .. } => Some(format!("{says} {figure}").trim().to_owned()),
            Is::Work(it) => {
                Some(format!("{} {} {}", it.verb, it.thing, it.came().unwrap_or_default()).trim().to_owned())
            }
            _ => None,
        };
        w.rows(t).into_iter().filter_map(one).collect::<Vec<_>>()
    };
    const FULL: &str = "12 pages and terminals that you opened are still open. Use one of them.";
    let prices = page(&mut w, "shop.example/prices");
    add(&mut w, Some(prices), "shop.example/prices", None);
    assert_eq!(lines(&w), ["Open shop.example/prices"]);
    w.all[0].change(prices, |it| it.name = "Prices".into());
    w.rest();
    assert_eq!(lines(&w), ["Open Prices"], "it has its title since");
    let docs = page(&mut w, "docs.example");
    add(&mut w, Some(docs), "docs.example", None);
    assert_eq!(lines(&w), ["Open Prices", "Open docs.example"], "each has its name");
    for n in 1..=4 {
        let name = format!("more.example/{n}");
        let id = page(&mut w, &name);
        add(&mut w, Some(id), &name, None);
    }
    add(&mut w, None, "https://www.realtimeagents.org/skydive-index/", Some(FULL));
    // It waits until one of those before it has stood for a second.
    w.app.now += 1_000;
    w.rest();
    let rows = w.rows(t);
    let did = did_of(rows.last().unwrap()).unwrap();
    assert!(did.starts_with("Open ") && did.ends_with(": too many open"), "{did}");
    drop(rows);
    // What the agent was told stands under it, and not in the line.
    let last = w.app.desk.rows(t) - 1;
    let line = w.app.desk.row(t, last).unwrap().id;
    w.app.desk.unfold(t, line);
    w.act();
    let Is::Live { it, .. } = &w.rows(t)[last] else { panic!("{:?}", w.rows(t)) };
    assert_eq!(it.open.as_ref().unwrap().out, FULL);
    w.app.desk.unfold(t, line);
    speaks(&mut w, t, run);
    let ended = Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
    let item = w.all[0].item(t, run, ended);
    w.all[0].write(vec![], vec![item]);
    w.rest();
    let Is::Fold { about, .. } = w.rows(t)[0] else { panic!("{:?}", w.rows(t)) };
    assert_eq!(about, "Opened Prices, docs.example and 4 more", "put away it is one line with the names");
}

/// A drawing is told by what came onto it. How many lines its file has now says nothing, nor does how that file ends.
#[test]
fn what_was_drawn_is_told_and_not_the_lines_of_its_file() {
    let mut w = World::new(1);
    let t = w.thread(0, "Launch plan");
    let run = Some(RunId(w.all[0].id()));
    let line = |w: &World| {
        w.rows(t).into_iter().find_map(|it| match it {
            Is::Work(it) => Some((format!("{} {}", it.verb, it.thing), it.changes)),
            Is::Rest { about, .. } => Some((about.to_owned(), None)),
            Is::Quiet { says, .. } => Some((says.to_owned(), None)),
            Is::Live { it, .. } => Some((it.says.clone(), None)),
            _ => None,
        })
    };
    let add = |w: &mut World, body: Body| {
        w.all[0].now += 1_000;
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    };
    let drew = |name: &str, count: usize| {
        let shapes = (0..count).map(|it| format!("a{it}")).collect();
        let drew = tools::Drew { did: tools::Drawn::Added, name: name.into(), shapes, went: None, unseen: false };
        let (what, name) = (tools::What::Drew, "Launch".into());
        Body::Did(tools::Did {
            sign_in: None,
            drew: Some(drew),
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what,
            thing: None,
            name,
            no: None,
            picture: None,
            set: None,
            said: None,
        })
    };
    add(&mut w, drew("Supplier, Review and 2 arrows", 4));
    // Several of them are a number, for all of their words would be a list that nobody reads.
    assert_eq!(line(&w), Some(("Draw 4 shapes on Launch".into(), None)));
    add(&mut w, drew("Orders", 1));
    speaks(&mut w, t, run);
    add(&mut w, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    assert!(matches!(w.rows(t)[0], Is::Fold { about: "Drew 5 shapes on Launch", .. }), "{:?}", w.rows(t));
    let t = w.thread(0, "One");
    let Body::Did(one) = drew("Orders", 1) else { unreachable!() };
    let item = w.all[0].item(t, run, Body::Did(one.clone()));
    w.all[0].write(vec![], vec![item]);
    w.rest();
    speaks(&mut w, t, run);
    let step = |w: &World, t| did_of(&w.rows(t)[0]).expect("one step");
    assert_eq!(step(&w, t), "Draw Orders on Launch");
    // I had closed that drawing, so nobody else tells me.
    let t = w.thread(0, "Closed");
    let mut new = one.clone();
    new.drew.as_mut().unwrap().unseen = true;
    let item = w.all[0].item(t, run, Body::Did(new));
    w.all[0].write(vec![], vec![item]);
    w.rest();
    speaks(&mut w, t, run);
    assert_eq!(step(&w, t), "Draw Orders on Launch: changed since you closed it");
    // When nothing came of it, the line says so, and why.
    for (no, why) in [
        ("It did not answer in time. Read it before you go on.", "took too long"),
        ("Nothing was drawn. Step 2: There is no shape a.", "invalid step"),
    ] {
        let t = w.thread(0, "Not done");
        let did = tools::Did { drew: None, no: Some(no.into()), ..one.clone() };
        let item = w.all[0].item(t, run, Body::Did(did));
        w.all[0].write(vec![], vec![item]);
        w.rest();
        speaks(&mut w, t, run);
        assert_eq!(step(&w, t), format!("Draw on Launch: {why}"));
    }

    let t = w.thread(0, "By hand");
    let changes = Changes { files: 1, added: 1, removed: 1 };
    let item = w.all[0].item(t, run, call(Tool::Write, "/shop/Launch.canvas.stx", Some(changes)));
    w.all[0].write(vec![], vec![item]);
    w.rest();
    speaks(&mut w, t, run);
    let rows = w.rows(t);
    let Is::Live { it, .. } = &rows[0] else { panic!("one step") };
    assert_eq!((&*it.says, it.changes), ("Edit Launch", None));
}

/// What was cleared for it comes back with a press on its line, so that is not put away among the other steps.
#[test]
fn a_line_that_can_bring_something_back_stays_in_sight() {
    let mut w = World::new(1);
    let t = w.thread(0, "Launch plan");
    let run = Some(RunId(w.all[0].id()));
    for (name, went) in [("Supplier", None), ("Shop", Some(w.all[0].id())), ("Orders", None)] {
        let drew = tools::Drew { name: name.into(), shapes: vec!["a1".into()], went, ..Default::default() };
        let did = tools::Did {
            sign_in: None,
            leads: None,
            shown: false,
            url: None,
            drew: Some(drew),
            sorted: None,
            what: tools::What::Drew,
            thing: None,
            name: "Launch".into(),
            no: None,
            picture: None,
            set: None,
            said: None,
        };
        w.all[0].now += 1_000;
        let item = w.all[0].item(t, run, Body::Did(did));
        w.all[0].write(vec![], vec![item]);
        w.rest();
    }
    let rows = w.rows(t);
    let brings = |it: &&Is| matches!(it, Is::Work(it) if it.drew.is_some_and(|it| it.went.is_some()));
    assert_eq!(rows.iter().filter(brings).count(), 1, "{rows:?}");
}

/// Neither says that it opened.
#[test]
fn a_line_of_pages_that_did_not_open_says_so() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    for name in ["https://a.example/", "https://b.example/"] {
        w.all[0].now += 1_000;
        let no = Some("This could not be opened.".into());
        let what = tools::What::Opened;
        let did = tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what,
            thing: None,
            name: name.into(),
            no,
            picture: None,
            set: None,
            said: None,
        };
        let item = w.all[0].item(t, run, Body::Did(did));
        w.all[0].write(vec![], vec![item]);
        w.rest();
    }
    speaks(&mut w, t, run);
    opens_all(&mut w, t);
    let did: Vec<_> = w.rows(t).iter().filter_map(did_of).collect();
    assert_eq!(did, ["Open a.example: failed", "Open b.example: failed"]);
}

/// Who opens a turn finds what stood there: each step in its place, also one that was done before (#755, number 182). Until 0.0.14 what
/// repeats was one row.
#[test]
fn what_is_done_again_stands_in_each_place_where_it_was_done() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let add = |w: &mut World, body| {
        w.all[0].now += 1_000;
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    };
    let did = |name: &str| {
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: tools::What::Ran,
            thing: None,
            name: name.into(),
            no: None,
            picture: None,
            set: None,
            said: None,
        })
    };
    let thought = |text: &str, took| Body::Thought { text: text.into(), took: Some(took) };
    let calls = |tool, target: &str, state, out: &str, changes| {
        let (target, out) = (target.into(), out.into());
        Body::Call(Call { tool, target, out, state, changes, ..Call::default() })
    };
    let (done, failed) = (CallState::Done, CallState::Failed);
    w.all[0].change(t, |t| t.mark = Mark::Working { work: Work::Run });
    add(&mut w, did("Nova"));
    add(&mut w, thought("Where is it?", 4_600));
    add(&mut w, calls(Tool::Write, "src/pay.ts", done, "+one", changed(4, 0)));
    add(&mut w, calls(Tool::Run, "npm test", failed, "1 failed", None));
    let high = w.rows(t).len();
    add(&mut w, did("Nova"));
    // It waits until the first of them has stood for a second.
    assert_eq!(w.rows(t).len(), high);
    w.app.now += 1_000;
    w.app.desk.time(w.app.now);
    assert_eq!(w.rows(t).len(), high + 1, "one line that counts, and the last three");
    add(&mut w, thought("There it is.", 8_000));
    add(&mut w, Body::Words { text: String::new(), done: true });
    add(&mut w, calls(Tool::Write, "src/pay.ts", done, "+two", changed(1, 2)));
    add(&mut w, calls(Tool::Run, "npm test", done, "12 passed", None));
    add(&mut w, did("Nova"));
    add(&mut w, Body::Words { text: "One more look.".into(), done: true });
    assert_eq!(w.rows(t).len(), 5, "and words that say nothing have no row: {:?}", w.rows(t));
    add(&mut w, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.app.desk.unfold(t, w.app.desk.row(t, 0).unwrap().id);
    w.act();
    opens_all(&mut w, t);
    let rows = w.rows(t);
    let did: Vec<_> = rows.iter().filter_map(did_of).collect();
    let told = ["Work on Nova", "Edit pay.ts", "Run tests: failed"];
    let then = ["Work on Nova", "Edit pay.ts", "Run tests", "Work on Nova"];
    assert_eq!(did, [&told[..], &then].concat());
    // The card under the answer has both changes of the file in one.
    let Some(Is::Files(files)) = rows.last() else { panic!("{rows:?}") };
    assert_eq!((files.len(), files[0].added, files[0].removed), (1, 5, 2));
}

/// Whom it asks within its own program is one line, with how that one stands: while the turn runs, and behind it as long as
/// it goes on. A press puts its talk beside this one, once.
#[test]
fn a_helper_of_its_own_program_is_one_line_and_opens_beside() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let space = w.all[0].spaces()[0];
    let helper = w.all[0].thread(space, "Tests");
    w.all[0].change(helper, |it| (it.from, it.inside, it.mark) = (Some(t), true, Mark::Working { work: Work::Run }));
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
    let run = Some(RunId(w.all[0].id()));
    let add = |w: &mut World, body: Body| {
        w.all[0].now += 1_000;
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    };
    let asks = |target: &str, tool, behind, helper| {
        Body::Call(Call { tool, target: target.into(), behind, helper, ..Call::default() })
    };
    add(&mut w, asks("Looks at the tests", Tool::Agent, false, Some(helper)));
    add(&mut w, asks("Writes the letter", Tool::Agent, true, None));
    add(&mut w, asks("npm run dev", Tool::Run, true, None));
    let says = |w: &World| {
        let all = w.app.desk.helping(t).into_iter().map(|it| (it.does, it.thing, it.took, it.asks));
        all.collect::<Vec<_>>()
    };
    let is = |does: &str, thing, took, asks| (does.to_owned(), thing, took, asks);
    let behind = [is("Writes the letter", None, None, false), is("npm run dev", None, None, false)];
    assert_eq!(says(&w), [&[is("Looks at the tests", Some(helper), None, false)][..], &behind].concat(), "each once");
    w.all[0].change(helper, |it| it.mark = Mark::Asks);
    w.rest();
    assert!(says(&w)[0].3, "it waits for the person");

    w.app.desk.look_beside(t, helper);
    w.act();
    assert_eq!(
        (w.tools(), w.app.desk.tab().unwrap().front()),
        (vec![vec![View::Thing(helper)]], View::Thing(helper)),
        "beside it, and with the keyboard"
    );
    assert_eq!(w.opens(helper), 1, "and its talk is here");
    w.app.desk.look_beside(t, helper);
    w.act();
    assert_eq!(w.tools(), [[View::Thing(helper)]], "a second press opens no second one");

    let first = w.all[0].file.items[&t][0].clone();
    let done = Body::Call(Call { state: CallState::Done, took: Some(4_000), ..call_of(&first) });
    w.all[0].write(vec![], vec![Item { body: done, ..first }]);
    w.rest();
    assert_eq!(says(&w)[0].2, Some(4_000), "done, it stands there until the turn is over");
    // They share a line, which opens into one for each.
    let at = w
        .rows(t)
        .iter()
        .position(|it| matches!(it, Is::Rest { about: "Started helpers", .. }))
        .expect("who was sent has a line");
    let line = w.app.desk.row_ids(t).nth(at).unwrap().0;
    w.app.desk.unfold(t, line);
    let row = w.rows(t).into_iter().find_map(|it| if let Is::Work(line) = it { Some(line.to) } else { None });
    assert_eq!(row, Some(Some(View::Thing(helper))), "its row leads there too");
    w.app.desk.unfold(t, line);
    add(&mut w, Body::Words { text: "I go on when they are done.".into(), done: true });
    add(&mut w, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.all[0].change(t, |it| it.mark = Mark::Seen);
    w.rest();
    assert_eq!(says(&w), behind, "what goes on behind it still does");
    // The command can be stopped by itself, and says that it was told so.
    let runs = |w: &World| w.app.desk.helping(t).into_iter().map(|it| it.runs).collect::<Vec<_>>();
    let [None, Some((call, false))] = runs(&w)[..] else { panic!("{:?}", runs(&w)) };
    w.app.desk.stop_call(t, call);
    w.rest();
    assert_eq!(runs(&w), [None, Some((call, true))]);
}

/// Of a long talk only the end is loaded. A helper that was sent before that is at work all the same.
#[test]
fn a_helper_whose_call_is_not_loaded_counts_too() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let space = w.all[0].spaces()[0];
    let [works, rests] = ["Tests", "Prices"].map(|name| w.all[0].thread(space, name));
    w.all[0].change(works, |it| (it.from, it.inside, it.mark) = (Some(t), true, Mark::Working { work: Work::Run }));
    w.all[0].change(rests, |it| (it.from, it.inside, it.mark) = (Some(t), true, Mark::Seen));
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
    w.rest();
    assert_eq!(w.app.desk.helping(t).into_iter().map(|it| it.thing).collect::<Vec<_>>(), [Some(works)]);
}

/// It asked two and waits for them: that is said, over the box and in the list, with what the newest of them does. When it
/// has something in hand itself it says that.
#[test]
fn a_session_whose_helpers_work_says_so() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let space = w.all[0].spaces()[0];
    let run = Some(RunId(w.all[0].id()));
    w.all[0].change(t, |it| (it.mark, it.line) = (Mark::Working { work: Work::Think }, "Waiting for the model".into()));
    let helpers = ["Tests", "Prices"].map(|name| {
        let id = w.all[0].thread(space, name);
        w.all[0].now += 1_000;
        let now = w.all[0].now;
        w.all[0].change(id, |it| {
            (it.from, it.inside, it.touched, it.steps, it.mark, it.line) =
                (Some(t), true, now, 4, Mark::Working { work: Work::Run }, format!("Running {name}"))
        });
        // Behind, as Claude Code starts them: then its turn does not wait for the call.
        let item = w.all[0].item(
            t,
            run,
            Body::Call(Call {
                tool: Tool::Agent,
                target: name.into(),
                behind: true,
                helper: Some(id),
                ..Call::default()
            }),
        );
        w.all[0].write(vec![], vec![item]);
        id
    });
    w.rest();
    let says = |w: &World| (w.app.desk.at_work(t).unwrap().1, w.app.desk.entry(t).unwrap().line);
    assert_eq!(says(&w), ("Waiting for 2 helpers".into(), "2 helpers working. Running Prices".into()));
    let one = w.app.desk.helping(t).into_iter().find(|it| it.thing == Some(helpers[1])).unwrap();
    assert_eq!((&*one.line, one.steps, one.busy, one.heard.is_some()), ("Running Prices", 4, true, true));
    let item = w.all[0].item(t, run, call(Tool::Run, "npm test", None));
    let runs = Body::Call(Call { state: CallState::Running, ..call_of(&item) });
    w.all[0].write(vec![], vec![Item { body: runs, ..item }]);
    w.all[0].change(t, |it| (it.mark, it.line) = (Mark::Working { work: Work::Run }, "Running npm test".into()));
    w.rest();
    assert_eq!(says(&w), ("Working".into(), "Running npm test".into()));
}

/// Its turn is over and those that it sent go on: it waits for them, and the line says for whom until the last one is done.
#[test]
fn a_session_at_rest_still_says_for_whom_it_waits() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let (space, run) = (w.all[0].spaces()[0], Some(RunId(w.all[0].id())));
    let said = w.all[0].item(
        t,
        run,
        Body::Said(Said {
            by: Who::Me,
            text: "Go".into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        }),
    );
    w.all[0].write(vec![], vec![said]);
    let helpers = ["Schema", "Prices", "Letters"].map(|name| {
        w.all[0].now += 1_000;
        let id = w.all[0].thread(space, name);
        w.all[0].change(id, |it| (it.from, it.mark) = (Some(t), Mark::Working { work: Work::Run }));
        id
    });
    let end = w.all[0].item(t, run, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.all[0].write(vec![], vec![end]);
    w.all[0].change(t, |it| it.mark = Mark::Idle);
    w.rest();
    let says = |w: &World| w.app.desk.at_work(t).map(|it| it.1);
    assert_eq!((says(&w), w.app.desk.helping(t).len()), (Some("Waiting for 3 helpers".into()), 3));
    for (n, left) in [Some("Waiting for 2 helpers"), Some("Waiting for Letters"), None].into_iter().enumerate() {
        w.all[0].change(helpers[n], |it| it.mark = Mark::Idle);
        w.rest();
        assert_eq!(
            (says(&w).as_deref(), w.app.desk.helping(t).len()),
            (left, if n < 2 { 3 } else { 0 }),
            "who is done stands there as long as others go on"
        );
    }
}

/// Nothing is said while something came lately. Then it is told calmly, and a step that takes long is no silence.
#[test]
fn a_helper_that_is_quiet_says_since_when() {
    let min = 60_000;
    assert_eq!([2, 6, 75].map(|n| words::quiet(n * min)), ["", "No activity for 6 min", "No activity for 1 h"]);
    assert_eq!([2, 25].map(|n| words::runs_for(n * min)), ["", " for 25 min"]);
}

/// What a helper changed in its own copy waits in its line, also when the turn is over and in its own talk, until the person
/// says what comes of it.
#[test]
fn a_helper_with_its_own_copy_waits_in_its_line_for_the_person() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let space = w.all[0].spaces()[0];
    let helper = w.all[0].thread(space, "Tests");
    let works = Mark::Working { work: Work::Run };
    let copy = Copied { is: Copying::There, size: 91_000_000, no_env: true, ..Copied::default() };
    w.all[0].change(t, |it| it.mark = works);
    w.all[0].change(helper, |it| (it.from, it.mark, it.copy) = (Some(t), works, Some(copy.clone().into())));
    w.rest();
    let says = |w: &World, of| {
        let all = w
            .app
            .desk
            .helping(of)
            .into_iter()
            .filter_map(|it| Some((it.asks, words::copied(it.copy.as_ref()?, it.took.is_none(), it.no_env))));
        all.collect::<Vec<_>>()
    };
    assert_eq!(says(&w, t), [(false, String::new())], "nothing that one needs to know yet");
    w.all[0].change(helper, |it| it.mark = Mark::Stopped);
    w.rest();
    assert_eq!(says(&w, t), [(false, "the project's .env is missing".into())], "that may be why");

    let done = Copied { changed: 3, ..copy };
    let waits = [(false, "3 files changed".to_owned())];
    w.all[0].change(helper, |it| (it.mark, it.copy) = (Mark::Fresh, Some(done.clone().into())));
    w.all[0].change(t, |it| it.mark = Mark::Seen);
    w.app.desk.look_beside(t, helper);
    w.act();
    w.rest();
    assert_eq!((says(&w, t), says(&w, helper)), (waits.to_vec(), waits.to_vec()));

    let why = "Its changes conflict with the project in pay.ts";
    w.app.shows.clear();
    w.all[0].change(helper, |it| it.copy = Some(Copied { stuck: Some(why.into()), ..done.clone() }.into()));
    w.rest();
    assert_eq!(says(&w, t), [(true, why.to_owned())], "only the person can go on");
    assert!(
        [t, helper].iter().all(|it| w.app.shows.contains(&Show::Box(*it))),
        "drawn again in both: {:?}",
        w.app.shows
    );

    w.app.desk.take_copy(helper, true);
    assert_eq!(says(&w, t), [(false, "applying to the project".to_owned())], "at once, before the computer did it");
    w.act();
    w.rest();
    let now = w.all[0].now;
    let taken = Copied { is: Copying::Taken, taken: Some(now), left: vec![], ..done };
    w.all[0].change(helper, |it| it.copy = Some(taken.into()));
    w.rest();
    assert_eq!(says(&w, t), [(false, "3 files applied".to_owned())]);
    w.app.desk.take_copy(helper, false);
    assert_eq!(says(&w, t), [(false, "removing from the project".to_owned())], "one press takes it back");
}

/// It can have waited for the check of another goal, and that is no time of its own.
#[test]
fn the_check_of_a_goal_says_since_when_it_runs() {
    use nova_model::{Goal, Stage};
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let checks = "Checking progress";
    w.all[0].change(t, |it| {
        (it.mark, it.line) = (Mark::Working { work: Work::Run }, checks.into());
        it.goal = Some(Goal { is: Stage::Works, ..Goal::new("it is fast".into()) });
    });
    w.rest();
    let touched = w.app.desk.thing(t).unwrap().touched;
    assert_eq!(w.app.desk.at_work(t), Some((touched, checks.into())));
    w.all[0].change(t, |it| it.goal.as_mut().unwrap().since = Some(touched + 540_000));
    w.rest();
    assert_eq!(w.app.desk.at_work(t), Some((touched + 540_000, checks.into())));
}

#[test]
fn a_finished_goal_stands_before_the_helpers_and_a_running_one_offers_nothing() {
    use nova_model::{Goal, Stage};
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let space = w.all[0].spaces()[0];
    let helper = w.all[0].thread(space, "Tests");
    for id in [t, helper] {
        w.all[0].change(id, |it| {
            it.mark = Mark::Fresh;
            it.copy = Some(Copied { is: Copying::There, changed: 1, ..Copied::default() }.into());
        });
    }
    w.all[0].change(helper, |it| (it.from, it.made) = (Some(t), it.made - 100));
    w.all[0].change(t, |it| it.goal = Some(Goal { is: Stage::Works, ..Goal::new("Uploads".into()) }));
    w.rest();
    assert!(w.app.desk.helping(t).iter().all(|it| it.thing != Some(t)));
    w.all[0].change(t, |it| it.goal.as_mut().unwrap().is = Stage::Done);
    w.rest();
    let rows = w.app.desk.helping(t);
    assert_eq!(rows.iter().map(|it| it.thing).collect::<Vec<_>>(), [Some(t), Some(helper)]);
    assert!(rows[0].does.starts_with("Reached") && rows[0].waits());
}

fn call_of(item: &Item) -> Call {
    if let Body::Call(call) = &item.body { call.clone() } else { panic!("{item:?}") }
}

/// Whoever points at an answer hears when it came, how long it took, its tokens and who gave it. Only at the last words of a
/// turn that is over.
#[test]
fn an_answer_says_what_it_took_and_who_gave_it() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let put = |w: &mut World, body| {
        w.all[0].now += 1_000;
        w.all[0].add(t, body);
        w.rest();
    };
    put(&mut w, words("I look."));
    put(&mut w, words("It is there."));
    assert_eq!([0, 1].map(|at| w.app.desk.told(t, at)), [None, None], "not while more can come");
    let spent = Spent { input: Some(12_000), output: Some(300), cached: Some(9_000), ..Spent::default() };
    let model = Some("claude-sonnet-5-6".into());
    put(&mut w, Body::Ended(Ended { why: Why::Done, took: 42_000, spent: Some(spent), model, ..Ended::default() }));
    let told = Told {
        at: w.all[0].now,
        took: 42_000,
        wrote: Some(300),
        read: Some(3_000),
        model: Some("Sonnet 5.6".into()),
        newest: true,
        says_took: false,
        end: None,
    };
    assert_eq!([0, 1].map(|at| w.app.desk.told(t, at)), [None, Some(told)]);
    // What it changed stands right under its words, and this under that.
    put(&mut w, call(Tool::Write, "send.md", Some(Changes { files: 1, added: 1, removed: 0 })));
    put(&mut w, words("Mended."));
    put(&mut w, Body::Ended(Ended { why: Why::Done, took: 7_000, ..Ended::default() }));
    let last = w.rows(t).len() - 1;
    assert!(matches!(w.rows(t)[last], Is::Files(_)));
    assert_eq!([last - 1, last].map(|at| w.app.desk.told(t, at).map(|it| it.took)), [None, Some(7_000)]);
    let ends = |w: &World, at| w.app.desk.told(t, at).map(|it| (it.newest, it.says_took, it.end.map(|it| it.says)));
    assert_eq!(
        [1, last].map(|at| ends(&w, at)),
        [Some((false, false, None)), Some((true, true, Some("Done".into())))],
        "only what had steps says how it ended"
    );
    put(&mut w, words("One more."));
    put(&mut w, Body::Ended(Ended { why: Why::Stopped, took: 1_000, ..Ended::default() }));
    // The row under it says how it ended, and has the rest of it in the same line (decided 64).
    assert!(matches!(w.rows(t)[last + 2], Is::End(_)));
    assert_eq!(w.app.desk.told(t, last + 1), None);
    let bare = w.app.desk.told(t, last + 2).unwrap();
    assert_eq!((bare.wrote, bare.read, bare.model), (None, None, None), "nobody makes one up");
    assert_eq!((bare.says_took, bare.end), (true, None), "that row does");
}

/// "Done in 27 s" with its sign stands at the end of work. A short answer keeps its quiet line, also when it was thought over
/// or stopped (decided 56).
#[test]
fn only_work_has_a_sign_at_its_end() {
    let words = || Body::Words { text: "It is there.".into(), done: true };
    let thinks = || Body::Thought { text: "Where would it be?".into(), took: Some(2_000) };
    let looks = || call(Tool::Read, "send.ts", None);
    let ends = |all: Vec<Body>, why| {
        let mut w = World::new(1);
        let t = w.thread(0, "Uploads");
        for body in all.into_iter().chain([Body::Ended(Ended { why, took: 9_000, ..Ended::default() })]) {
            w.all[0].add(t, body);
        }
        w.rest();
        let rows = w.rows(t).len();
        let told = (0..rows).filter_map(|at| w.app.desk.told(t, at)?.end).map(|it| it.says).next();
        let row = match w.rows(t).pop() {
            Some(Is::Over(end, _)) => Some((true, end.says)),
            Some(Is::End(says)) => Some((false, says)),
            _ => None,
        };
        (told, row)
    };
    assert_eq!(ends(vec![words()], Why::Done), (None, None));
    assert_eq!(ends(vec![thinks(), words()], Why::Done), (None, None), "to think is no work that one sees");
    assert_eq!(ends(vec![looks(), words()], Why::Done), (Some("Done".into()), None));
    assert_eq!(ends(vec![words()], Why::Stopped), (None, Some((false, "Stopped after 9 s".into()))));
    assert_eq!(ends(vec![looks(), words()], Why::Stopped), (None, Some((true, "Stopped".into()))));
    // Whoever puts others to work did something, also when they are several and stand there as one block.
    let helper = |n: u128| {
        let said = nova_model::Sending { id: ItemId(uuid::Uuid::from_u128(n)), line: "Do it".into(), waits: true };
        Body::Did(tools::Did {
            sign_in: None,
            what: tools::What::Helper,
            thing: Some(ThingId(uuid::Uuid::from_u128(n + 900))),
            name: format!("Helper {n}"),
            no: None,
            picture: None,
            set: None,
            drew: None,
            said: Some(said),
            sorted: None,
            leads: None,
            shown: false,
            url: None,
        })
    };
    assert_eq!(ends(vec![helper(1), words()], Why::Done), (Some("Done".into()), None), "one helper");
    assert_eq!(ends(vec![helper(1), helper(2), words()], Why::Done), (Some("Done in 9 s".into()), None), "two");
    // What went wrong is never quiet.
    assert_eq!(ends(vec![words()], Why::Failed("No room.".into())).1, Some((true, "Failed after 9 s".into())));
}

/// With its end the turn goes into its line, which says what it did. How long that took stays under the answer.
#[test]
fn what_stands_under_an_answer_stays_when_its_turn_goes_into_its_line() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.app.desk.stand(t, 1);
    w.all[0].add(t, call(Tool::Read, "send.ts", None));
    w.all[0].add(t, Body::Words { text: "It is there.".into(), done: true });
    w.all[0].add(t, Body::Ended(Ended { why: Why::Done, took: 42_000, ..Ended::default() }));
    w.rest();
    let under = |w: &World| {
        let last = w.rows(t).iter().position(|it| matches!(it, Is::Words { .. })).unwrap();
        w.app.desk.told(t, last).unwrap().end.map(|it| it.says)
    };
    let folds = |w: &World| w.rows(t).iter().any(|it| matches!(it, Is::Fold { .. }));
    // Until 0.0.11 it stood until the person went on. "Nothing folds after finishing" (99, #743): the window can put it away now.
    assert_eq!((under(&w).as_deref(), folds(&w)), (Some("Done"), false), "all of it is in sight");
    let from = w.app.desk.ends_from(t).unwrap();
    w.app.desk.stand(t, from);
    w.act();
    assert_eq!((under(&w).as_deref(), folds(&w)), (Some("Done"), true));
}

/// Copy gives the answer as its agent wrote it: what it said after its last step, and nothing it said on the way.
#[test]
fn an_answer_is_copied_whole_and_as_it_was_written() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let ends = || Body::Ended(Ended { why: Why::Done, took: 7_000, ..Ended::default() });
    let edit = || call(Tool::Write, "send.ts", Some(Changes { files: 1, added: 1, removed: 0 }));
    for body in [
        words("Of before."),
        ends(),
        words("I look."),
        edit(),
        words("## Mended\n\n- **once**"),
        words(" "),
        words("```text\nok\n```\n"),
        ends(),
    ] {
        w.all[0].now += 1_000;
        w.all[0].add(t, body);
    }
    w.rest();
    let copied = |at: usize| w.app.desk.whole_answer(t, w.app.desk.row(t, at).unwrap().id.item);
    let told: Vec<_> = (0..w.rows(t).len()).filter(|at| w.app.desk.told(t, *at).is_some()).map(copied).collect();
    assert_eq!(told, [Some("Of before.".into()), Some("## Mended\n\n- **once**\n\n```text\nok\n```".into())]);
}

#[test]
fn citation_copy_keeps_the_answer_and_its_examples_without_machine_fields() {
    let mut w = World::new(1);
    let home = w.thread(0, "Reports");
    let folder = w.all[0].spaces()[0];
    let helper = w.all[0].thread(folder, "Ledger");
    w.all[0].change(helper, |it| it.from = Some(home));
    let id = nova_model::tools::short(helper.0);
    let file = r#":codex-file-citation{path="/work/May #2.xlsx" artifact_kind="workbook" purpose="output"}"#;
    let entity = "\u{e200}entity\u{e202}[\"city\",\"Porto\"]\u{e201}";
    let note = "\u{e200}cite\u{e202}turn0search3\u{e201}";
    let text = format!("## {entity}\n\n{id} saved {file}{note}. See [details](nova:{id}) and [notes](docs/notes.md).");
    let example = format!("`git show {id}`, ``{file}``\n\n```md\n{file} {id}\n```");
    let end = w.all[0].add(home, Body::Words { text: text.clone(), done: true });
    w.all[0].add(home, Body::Words { text: example.clone(), done: true });
    w.all[0].add(home, Body::Ended(Ended { why: Why::Done, ..Ended::default() }));
    w.rest();
    let expected =
        format!("## Porto\n\nLedger saved /work/May #2.xlsx. See details and [notes](docs/notes.md).\n\n{example}");
    assert_eq!(w.app.desk.whole_answer(home, end), Some(expected));
    assert!(matches!(&w.all[0].file.items[&home][0].body, Body::Words { text: raw, .. } if raw == &text));
}

/// It never ran, so no word says that it did, and nothing went wrong.
#[test]
fn what_was_not_allowed_is_told_as_that() {
    let mut w = World::new(1);
    let refused = || {
        let mut it = call(Tool::Run, "rm -r old", None);
        if let Body::Call(call) = &mut it {
            call.state = CallState::Refused;
        }
        it
    };
    let words = || Body::Words { text: "I leave it.".into(), done: true };
    let ended = |why| Body::Ended(Ended { why, took: 9_000, ..Ended::default() });
    for (n, (all, about)) in [
        (vec![refused(), words()], "1 step not allowed"),
        (vec![call(Tool::Run, "ls", None), refused(), words()], "1 step not allowed and 1 more step"),
    ]
    .into_iter()
    .enumerate()
    {
        let t = w.thread(0, &format!("Clean up {n}"));
        let run = Some(RunId(w.all[0].id()));
        for body in all {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
            w.rest();
        }
        let wrong = |it: &Is| matches!(it, Is::Quiet { says: "1 step not allowed", wrong: true, .. });
        assert!(w.rows(t).iter().any(wrong), "{:?}", w.rows(t));
        opens_all(&mut w, t);
        assert_eq!(steps(&w, t), ["Not allowed rm -r old"]);
        assert_eq!(goes(&w, t).len(), n, "behind what ran before it");
        assert!(!w.rows(t).iter().any(|row| matches!(row, Is::Work(line) if line.wrong.is_some())));
        let item = w.all[0].item(t, run, ended(Why::Done));
        w.all[0].write(vec![], vec![item]);
        w.rest();
        assert!(matches!(&w.rows(t)[0], Is::Fold { about: it, .. } if *it == about), "{:?}", w.rows(t));
    }
}

/// Nobody refused it: the page that it wanted stands in Nova, and that is what the line says.
#[test]
fn what_went_to_novas_browser_is_not_told_as_a_no() {
    let mut w = World::new(1);
    let kept = || {
        let mut it = call(Tool::Other("Chrome".into()), "https://a.test/prices", None);
        if let Body::Call(call) = &mut it {
            (call.state, call.result) = (CallState::Refused, nova_model::IN_NOVA.into());
        }
        it
    };
    for (n, (all, about)) in [
        (vec![kept()], "Opened in Nova Chrome, https://a.test/prices"),
        (vec![kept(), call(Tool::Run, "ls", None)], "1 step"),
    ]
    .into_iter()
    .enumerate()
    {
        let t = w.thread(0, &format!("Prices {n}"));
        let run = Some(RunId(w.all[0].id()));
        for body in all {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
            w.rest();
        }
        let ended = Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
        let words = Body::Words { text: "24 euros.".into(), done: true };
        for body in [words, ended] {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
        }
        w.rest();
        assert!(matches!(&w.rows(t)[0], Is::Fold { about: it, .. } if *it == about), "{:?}", w.rows(t));
        assert!(!format!("{:?}", w.rows(t)).contains("ot allowed"), "{:?}", w.rows(t));
    }
}

/// The step says what came of a question about it. The question goes with its answer, and nobody pressed Stop when a no
/// was the end.
#[test]
fn a_no_is_said_once() {
    let step = |state| {
        let mut it = call(Tool::Run, "rm -r old", None);
        if let Body::Call(call) = &mut it {
            call.state = state;
        }
        it
    };
    let asked = |target: &str, state| {
        let kind = AskKind::Permission { tool: Tool::Run, target: target.into(), always: true };
        let (id, text) = (AskId::new(), "Allow this command?".into());
        Body::Ask(Ask {
            id,
            kind,
            text,
            why: String::new(),
            window: None,
            needs: None,
            would: None,
            helper: None,
            wants: nova_model::Wants::Word,
            state,
        })
    };
    let no = || AskState::Answered(Answer::Deny);
    let words = || Body::Words { text: "Then I leave it.".into(), done: true };
    let stopped = || Body::Ended(Ended { why: Why::Stopped, took: 9_000, ..Ended::default() });
    // How long it took is said by the line of its work (#755, number 182).
    let (refused, over) = ("1 step not allowed", "Stopped");
    for (all, told) in [
        (vec![step(CallState::Refused), asked("rm -r old", no())], vec![refused]),
        (vec![step(CallState::Refused), asked("rm -r old", no()), stopped()], vec![refused]),
        // The agent went on, and then the person did press Stop.
        (vec![step(CallState::Refused), asked("rm -r old", no()), words(), stopped()], vec![refused, "words", over]),
        (vec![step(CallState::Done), asked("rm -r old", AskState::Answered(Answer::Allow))], vec!["rm -r old"]),
        // No step says it, or not yet.
        (vec![step(CallState::Done), asked("rm -r new", no())], vec!["rm -r old", "Not allowed"]),
        (vec![step(CallState::Done), asked("rm -r old", AskState::Open)], vec!["rm -r old", "open"]),
    ] {
        let mut w = World::new(1);
        let t = w.thread(0, "Clean up");
        let run = Some(RunId(w.all[0].id()));
        for body in all {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
            w.rest();
        }
        let rows = w.rows(t).into_iter().map(|row| match row {
            Is::Work(line) => format!("{} {}", line.verb, line.thing),
            Is::Quiet { says, .. } => says.to_owned(),
            Is::Fold { about, .. } => about.to_owned(),
            Is::Live { it, .. } => it.says.clone(),
            Is::Ask(it) => it.answer.unwrap_or_else(|| "open".into()),
            Is::End(words) => words,
            Is::Over(end, _) => end.says,
            _ => "words".into(),
        });
        assert_eq!(rows.collect::<Vec<_>>(), told);
    }
}

/// Somebody reads this talk, and this row is the first that they see.
fn reads(w: &mut World, t: ThingId, row: usize) {
    if let Some(from) = w.app.desk.stands_from(t, row) {
        w.app.desk.stand(t, from);
    }
    w.act();
}

/// The window asks from where on the steps stand, and says so with the next picture. A turn that ended between the two was put
/// away already, and is not taken back out: a press on "Worked for" made that line go, and the page went to its end.
#[test]
fn a_turn_that_ends_while_one_begins_to_look_stays_put_away() {
    let mut w = World::new(1);
    let t = w.thread(0, "Till");
    w.app.desk.go(View::Thing(t));
    w.act();
    let run = Some(RunId(w.all[0].id()));
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let all = [words("I will look at the till."), call(Tool::Read, "a.ts", None), words("It is mended.")];
    let items: Vec<_> = all.into_iter().map(|body| w.all[0].item(t, run, body)).collect();
    w.all[0].write(vec![], items);
    w.rest();
    let from = w.app.desk.stands_from(t, 0).expect("nobody looked before");
    let ended = w.all[0].item(t, run, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.all[0].write(vec![], vec![ended]);
    w.rest();
    let folds = |w: &World| {
        let is = |it: &Is| if let Is::Fold { open, .. } = it { Some(*open) } else { None };
        w.rows(t).iter().filter_map(is).collect::<Vec<_>>()
    };
    assert_eq!(folds(&w), [false]);
    // The window measures more than once for one picture, and each time it asks.
    for _ in 0..2 {
        w.app.desk.stand(t, from);
        w.act();
    }
    let fold =
        (0..w.app.desk.rows(t)).filter_map(|at| w.app.desk.row(t, at)).find(|it| matches!(it.is, Is::Fold { .. }));
    w.app.desk.unfold(t, fold.expect("its line").id);
    w.act();
    assert_eq!(folds(&w), [true], "the line that was pressed is there and open");
}

/// The person says the next thing.
fn goes_on() -> Body {
    Body::Said(Said {
        by: Who::Me,
        text: "And the tea".into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

/// The end of a turn changes nothing in what one sees, and nothing over it either. What it did is put away once the person went on
/// and it is out of sight, or when one comes back (#730).
#[test]
fn nothing_is_put_away_under_the_eyes_of_who_reads_it() {
    let mut w = World::new(1);
    let (other, t) = (w.thread(0, "Another"), w.thread(0, "Uploads"));
    let turn = |w: &mut World| {
        let run = Some(RunId(w.all[0].id()));
        let ended = Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
        for body in [
            call(Tool::Read, "a.ts", None),
            Body::Words { text: "And b.".into(), done: true },
            call(Tool::Read, "b.ts", None),
            Body::Words { text: "Done.".into(), done: true },
            ended,
        ] {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
            w.rest();
        }
    };
    let looks = |w: &World| {
        w.rows(t)
            .iter()
            .map(|it| {
                if matches!(it, Is::Fold { open: false, .. }) {
                    "all"
                } else if matches!(it, Is::Quiet { .. } | Is::Live { .. }) {
                    "step"
                } else {
                    "words"
                }
            })
            .collect::<Vec<_>>()
    };
    turn(&mut w);
    assert_eq!(looks(&w), ["all", "words"], "nobody saw it");
    reads(&mut w, t, 0);
    turn(&mut w);
    for (row, sees) in [(0, "all of it"), (2, "its first step"), (4, "its last step")] {
        reads(&mut w, t, row);
        assert_eq!(looks(&w), ["all", "words", "step", "words", "step", "words"], "who sees {sees}");
    }
    reads(&mut w, t, 5);
    assert_eq!(looks(&w), ["all", "words", "step", "words", "step", "words"], "only its words are in sight");
    w.all[0].add(t, goes_on());
    w.rest();
    reads(&mut w, t, 6);
    assert_eq!(looks(&w), ["all", "words", "all", "words", "words"], "the person went on");
    reads(&mut w, t, 0);
    turn(&mut w);
    assert_eq!(
        looks(&w),
        ["all", "words", "all", "words", "words", "step", "words", "step", "words"],
        "what is away stays away, and the next one stands"
    );
    // A long answer is all that is in sight: what stands over it stays until the person goes on.
    let bodies = [
        goes_on(),
        call(Tool::Read, "a.ts", None),
        Body::Words { text: "Long.".into(), done: true },
        Body::Ended(Ended { why: Why::Done, ..Ended::default() }),
    ];
    for (body, rows) in bodies.into_iter().zip([10, 9, 10, 10]) {
        let item = w.all[0].item(t, Some(RunId(t.0)), body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
        assert_eq!(w.app.desk.rows(t), rows);
        reads(&mut w, t, rows - 1);
    }
    let mine = [&["all", "words"].repeat(2)[..], &["words", "all", "words", "words"]].concat();
    assert_eq!(looks(&w), [&mine[..], &["step", "words"]].concat(), "all steps are over its answer");
    for view in [View::Thing(other), View::Thing(t)] {
        w.app.desk.go(view);
        w.rest();
    }
    assert_eq!(looks(&w), [&mine[..], &["all", "words"]].concat(), "one comes back");
}

/// But nobody has read an older turn that only comes now, and it looks as the others do.
#[test]
fn older_turns_come_put_away_also_to_who_reads_further_up() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let t = w.all[0].thread(space, "Uploads");
    for _ in 0..3 {
        let run = Some(RunId(w.all[0].id()));
        let ended = Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
        for body in [call(Tool::Read, "a.ts", None), Body::Words { text: "Done.".into(), done: true }, ended] {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
        }
    }
    w.all[0].page = 3;
    w.app.desk.go(View::Thing(t));
    w.rest();
    reads(&mut w, t, 0);
    while w.app.desk.around(t).older {
        w.app.desk.scrolled_up(t);
        w.rest();
    }
    let all = w.rows(t);
    assert!(
        all.len() == 6 && all.iter().all(|it| matches!(it, Is::Fold { open: false, .. } | Is::Words { .. })),
        "{all:?}"
    );
}

/// "pay.ts +1 -1" stands under the answer, and the line of all work over it says no lines as well. Who reads the steps sees them
/// as they stood when the turn is over, too.
#[test]
fn the_lines_of_a_file_are_said_once() {
    for (files, line) in
        [(&["pay.ts"][..], "Ran tests, edited pay.ts"), (&["pay.ts", "till.ts"][..], "Ran tests, changed 2 files")]
    {
        let mut w = World::new(1);
        let t = w.thread(0, "Prices");
        let run = Some(RunId(w.all[0].id()));
        let add = |w: &mut World, body| {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
            w.rest();
        };
        add(&mut w, Body::Words { text: "I mend it.".into(), done: true });
        files.iter().for_each(|file| add(&mut w, call(Tool::Write, file, changed(1, 1))));
        add(&mut w, call(Tool::Run, "npm test", None));
        add(&mut w, Body::Words { text: "Done.".into(), done: true });
        let steps = |w: &World| w.app.desk.row_ids(t).skip(1).take(files.len() + 1).collect::<Vec<_>>();
        let was = steps(&w);
        reads(&mut w, t, 0);
        add(&mut w, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
        assert!(matches!(w.rows(t).last(), Some(Is::Files(all)) if all.len() == files.len()));
        assert_eq!(steps(&w), was, "its end draws nothing anew");
        w.app.desk.stand(t, u64::MAX);
        w.act();
        assert!(matches!(w.rows(t)[0], Is::Fold { about, .. } if about == line), "{:?}", w.rows(t));
    }
}

#[test]
fn what_a_command_wrote_stands_under_the_answer_like_what_a_step_wrote() {
    let mut w = World::new(1);
    let t = w.thread(0, "Prices");
    let run = Some(RunId(w.all[0].id()));
    let file = |path: &str, added, removed| nova_desk::File { path: path.into(), added, removed, new: false };
    let mut add = |body| {
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    };
    let (target, changes) = ("shop/a.txt".into(), Some(Changes { files: 1, added: 3, removed: 0 }));
    let (state, took, none) = (CallState::Done, Some(400), String::new);
    add(Body::Call(Call {
        tool: Tool::Write,
        target,
        result: none(),
        out: none(),
        state,
        took,
        changes,
        ..Call::default()
    }));
    add(Body::Words { text: "Done.".into(), done: true });
    let wrote = vec![Wrote { path: "prices.txt".into(), added: 1, removed: 2, new: false }];
    add(Body::Ended(Ended { why: Why::Done, took: 9_000, wrote, ..Ended::default() }));
    let rows = w.rows(t);
    assert_eq!(rows.last(), Some(&Is::Files(&[file("shop/a.txt", 3, 0), file("prices.txt", 1, 2)])), "{rows:?}");
}

#[test]
fn what_came_out_of_a_turn_stands_right_under_its_last_words() {
    let mut w = World::new(1);
    let t = w.thread(0, "Report");
    let run = Some(RunId(w.all[0].id()));
    let made = vec!["file:///shop/report.md".to_owned(), "http://localhost:3000/".to_owned()];
    let wrote = vec![Wrote { path: "report.md".into(), added: 9, removed: 0, new: false }];
    for body in [
        call(Tool::Read, "a.ts", None),
        Body::Words { text: "It is in report.md.".into(), done: true },
        Body::Ended(Ended { why: Why::Done, took: 9_000, wrote, made: made.clone(), ..Ended::default() }),
        Body::Words { text: "It is there again.".into(), done: true },
        Body::Ended(Ended { why: Why::Done, took: 9_000, made: made.clone(), ..Ended::default() }),
    ] {
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    }
    let rows = w.rows(t);
    let [_, Is::Words { .. }, Is::Made(all), Is::Files(_), Is::Words { .. }, Is::Made(_)] = &rows[..] else {
        panic!("{rows:?}")
    };
    assert_eq!(all.made, made);
    // What is told of a turn stands once, under the last of it.
    assert_eq!((0..rows.len()).filter(|i| w.app.desk.told(t, *i).is_some()).collect::<Vec<_>>(), [3, 5]);
    assert_eq!(
        made.iter().map(|it| words::made(it)).collect::<Vec<_>>(),
        [("report.md".into(), "Document"), ("localhost:3000".into(), "Page")]
    );
}

/// The five addresses that stood as five cards under one answer, as they are kept in talks of before.
#[test]
fn one_server_is_one_thing_and_what_runs_stands_before_what_one_reads() {
    let mut w = World::new(1);
    let t = w.thread(0, "Report");
    let named = [
        "127.0.0.1:4012/#project/1/training",
        "127.0.0.1:4012/#home/2",
        "localhost:4012",
        "127.0.0.1:4012",
        "127.0.0.1:4012/mcp",
    ];
    let mut made: Vec<_> = named.iter().map(|it| format!("http://{it}")).collect();
    let item = ItemId(w.all[0].id());
    let first = made[2].clone();
    let mut ended = Ended { why: Why::Done, made: made.clone(), ..Ended::default() };
    let all = w.app.desk.made(t, item, &ended);
    let [it] = &all[..] else { panic!("{all:?}") };
    assert_eq!((it.url, it.port), (&*first, Some(4012)));
    assert!(!it.name.is_empty() && !it.name.contains("4012"), "{it:?}");
    // In no project it is not called that.
    let space = w.all[0].space(words::FIRST_SPACE);
    w.all[0].change(t, |it| it.workspace = space);
    w.rest();
    assert_eq!(w.app.desk.made(t, item, &ended)[0].name, "Site");
    ended.sites = vec![Site { port: 4012, name: "Training".into() }];
    made.splice(0..0, ["song.mp3", "report.md", "shop.png"].map(|it| format!("file:///shop/{it}")));
    ended.made = made;
    let all = w.app.desk.made(t, item, &ended);
    assert_eq!(all.iter().map(|it| &*it.name).collect::<Vec<_>>(), ["Training", "shop.png", "report.md", "song.mp3"]);
}

/// One thing of a turn is what the person is to look at, and it stands first. Most often there is none.
/// What an agent shows stands there as soon as it does, the last of it alone. At the end it is what came out of the turn.
#[test]
fn what_is_shown_while_it_works_is_there_at_once_and_at_the_end_once() {
    let mut w = World::new(1);
    let t = w.thread(0, "Report");
    w.app.desk.go(View::Thing(t));
    w.act();
    let run = Some(RunId(w.all[0].id()));
    let did = |url: Option<&str>, name: &str| {
        Body::Did(tools::Did {
            what: tools::What::Opened,
            thing: None,
            name: name.into(),
            no: None,
            picture: None,
            sign_in: None,
            set: None,
            drew: None,
            said: None,
            sorted: None,
            leads: None,
            shown: url.is_some(),
            url: url.map(str::to_owned),
        })
    };
    let words = |it: &str| Body::Words { text: it.into(), done: true };
    let add = |w: &mut World, body: Body| {
        let it = w.all[0].item(t, run, body);
        let id = it.id;
        w.all[0].write(vec![], vec![it]);
        w.rest();
        id
    };
    // Where each stands, by its item, and what it is called there.
    let all = |w: &World| -> Vec<(ItemId, String, bool)> {
        let all = w
            .app
            .desk
            .talk(t)
            .filter_map(|it| if let Is::Made(ended) = it.is { Some((it.id.item, ended)) } else { None });
        all.flat_map(|(id, it)| w.app.desk.made(t, id, it).into_iter().map(move |it| (id, it.name, it.main))).collect()
    };
    add(&mut w, words("I build the page."));
    add(&mut w, did(None, "draft.html"));
    assert!(all(&w).is_empty(), "what it works on is nobody's to look at");
    let site = add(&mut w, did(Some("http://localhost:3000/"), "Bakery"));
    assert_eq!(all(&w), [(site, "Bakery".into(), true)]);
    add(&mut w, words("Now the prices."));
    let rows = |w: &World| w.app.desk.talk(t).map(|it| it.id.item).collect::<Vec<_>>();
    assert!(rows(&w).iter().position(|it| *it == site) < rows(&w).len().checked_sub(1), "the words come under it");
    let file = add(&mut w, did(Some("file:///shop/prices.html"), "prices.html"));
    assert_eq!(all(&w), [(file, "prices.html".into(), true)], "only the last of them");
    add(&mut w, words("All of it is in prices.html."));
    assert_eq!(all(&w).len(), 1);
    let made = vec!["file:///shop/prices.html".to_owned()];
    let end =
        add(&mut w, Body::Ended(Ended { why: Why::Done, shown: made.first().cloned(), made, ..Ended::default() }));
    assert_eq!(all(&w), [(end, "prices.html".into(), true)]);
    // And all of it is the same for a window that comes only now.
    assert_eq!(w.app.desk.talk(t).filter(|it| matches!(it.is, Is::Made(_))).count(), 1);
}

#[test]
fn of_all_that_came_out_one_is_the_result_or_none() {
    let mut w = World::new(1);
    let t = w.thread(0, "Report");
    let run = Some(RunId(w.all[0].id()));
    let mut result = |words: &str, made: &[&str], shown: Option<&str>| {
        let url = |it: &str| if it.contains("://") { it.to_owned() } else { format!("file:///shop/{it}") };
        let made = made.iter().map(|it| url(it)).collect();
        let ended = Ended { why: Why::Done, made, shown: shown.map(url), ..Ended::default() };
        let mut item = ItemId(w.all[0].id());
        for body in [Body::Words { text: words.into(), done: true }, Body::Ended(ended.clone())] {
            let it = w.all[0].item(t, run, body);
            item = it.id;
            w.all[0].write(vec![], vec![it]);
            w.rest();
        }
        let all = w.app.desk.made(t, item, &ended);
        assert!(all.iter().skip(1).all(|it| !it.main), "one, and the first: {all:?}");
        all.first().filter(|it| it.main).map(|it| it.url.rsplit('/').next().unwrap().to_owned())
    };
    let some = |it: &str| Some(it.to_owned());
    // What it showed on purpose, whatever that is.
    assert_eq!(result("See a1.html.", &["log.txt", "a1.html"], Some("log.txt")), some("log.txt"));
    assert_eq!(result("See a2.html.", &["a2.html"], Some("old.txt")), some("old.txt"), "older than this turn");
    // What one only reads or hears is none by itself.
    assert_eq!(result("See b.md, b.csv and b.mp3.", &["b.md", "b.csv", "b.mp3"], None), None);
    assert_eq!(result("Done.", &[], None), None);
    // What runs or is a page goes before paper, and that before a drawing, a film and a picture.
    let all = ["c.md", "c.png", "c.mp4", "c.stx", "c.pdf", "c.html"];
    for n in (2..=all.len()).rev() {
        assert_eq!(result("All of it.", &all[..n], None), some(all[n - 1]));
    }
    assert_eq!(result("It runs.", &["d.html", "http://localhost:3000/"], None), some("d.html"), "named first");
    // Of two pages the first, and of pictures the last: one says what was before and then what is now.
    assert_eq!(result("e1.html and e2.html.", &["e1.html", "e2.html"], None), some("e1.html"));
    assert_eq!(result("before.png, after.png.", &["before.png", "after.png"], None), some("after.png"));
    // A picture that stands in the words is not there once more.
    assert_eq!(result("So it looks:\n\n![The shop](out/f.png)", &["out/f.png"], None), None);
    assert_eq!(result("![It](<out/my g.png>) and g2.png", &["out/my%20g.png", "g2.png"], None), some("g2.png"));
    // A later turn made it again, and there it is the live one.
    assert_eq!(result("h.html", &["h.html"], None), some("h.html"));
    let first = w.app.desk.talk(t).filter(|it| matches!(it.is, Is::Made(it) if it.made[0].ends_with("h.html"))).count();
    assert_eq!(first, 1);
}

/// What the last words name only in a list of many files is a name among the others, and no card (#755, number 184).
#[test]
fn what_stands_only_in_a_list_of_many_is_no_result() {
    let w = World::new(1);
    let url = |it: &str| format!("file:///shop/{it}");
    let made = ["index.html", "shop.png", "plan.pdf"].map(url).to_vec();
    let first = |listed: &[&str], shown: Option<&str>| {
        let listed = listed.iter().map(|it| url(it)).collect();
        let ended = Ended { made: made.clone(), listed, shown: shown.map(url), ..Ended::default() };
        let all = w.app.desk.made(ThingId::new(), ItemId::new(), &ended);
        assert_eq!(all.len(), 3, "each of them can be opened");
        all.iter().find(|it| it.main).map(|it| it.url.rsplit('/').next().unwrap().to_owned())
    };
    assert_eq!(first(&[], None).as_deref(), Some("index.html"));
    assert_eq!(first(&["index.html"], None).as_deref(), Some("plan.pdf"), "a sentence names this one");
    assert_eq!(first(&["index.html", "shop.png", "plan.pdf"], None), None);
    assert_eq!(first(&["index.html"], Some("index.html")).as_deref(), Some("index.html"), "it showed it");
}

/// Two folders have a file of the same name, and what was only looked at has no lines.
#[test]
fn what_came_out_says_how_many_lines_this_turn_changed_in_it() {
    let mut w = World::new(1);
    let t = w.thread(0, "Report");
    let wrote = |path: &str, added, removed| Wrote { path: path.into(), added, removed, new: false };
    let ended = Ended {
        made: ["report.md", "old/report.md", "shop.png"].map(|it| format!("file:///shop/{it}")).to_vec(),
        wrote: vec![
            wrote("report.md", 12, 3),
            wrote("old/report.md", 1, 0),
            wrote("port.md", 7, 7),
            wrote("shop.png", 0, 0),
        ],
        ..Ended::default()
    };
    let all = w.app.desk.made(t, ItemId(w.all[0].id()), &ended);
    let lines = |url: &str| all.iter().find(|it| it.url.ends_with(url)).unwrap().lines;
    assert_eq!(
        [lines("/shop/report.md"), lines("/old/report.md"), lines("/shop.png")],
        [Some((12, 3)), Some((1, 0)), None]
    );
}

/// Never two that look alive of one thing: where it stood before is only a name, and that row is told so.
#[test]
fn what_a_later_turn_made_again_is_old_where_it_stood_before() {
    let mut w = World::new(1);
    let t = w.thread(0, "Report");
    let run = Some(RunId(w.all[0].id()));
    let turn = |w: &mut World, made: &[&str]| {
        let made = made.iter().map(|it| format!("file:///shop/{it}")).collect();
        for body in [
            Body::Words { text: "There.".into(), done: true },
            Body::Ended(Ended { why: Why::Done, made, ..Ended::default() }),
        ] {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
            w.rest();
        }
    };
    type Named = (String, bool, Option<String>);
    let rows = |w: &World| -> Vec<(Vec<Named>, u32)> {
        let of = |row: nova_desk::Row| {
            if let Is::Made(it) = row.is {
                Some((
                    w.app
                        .desk
                        .made(t, row.id.item, it)
                        .iter()
                        .map(|it| (it.name.clone(), it.old, it.changes()))
                        .collect(),
                    row.version,
                ))
            } else {
                None
            }
        };
        w.app.desk.talk(t).filter_map(of).collect()
    };
    turn(&mut w, &["report.md", "shop.png"]);
    turn(&mut w, &["other.md"]);
    let before = rows(&w);
    turn(&mut w, &["report.md"]);
    let after = rows(&w);
    let is = |name: &str, old, changes: Option<&str>| (name.to_owned(), old, changes.map(str::to_owned));
    assert_eq!(
        after.iter().map(|it| it.0.clone()).collect::<Vec<_>>(),
        [
            vec![is("shop.png", false, None), is("report.md", true, None)],
            vec![is("other.md", false, None)],
            vec![is("report.md", false, Some("1 change"))],
        ]
    );
    assert_ne!(before[0].1, after[0].1, "it is drawn again");
    assert_eq!(before[1].1, after[1].1, "and nothing else is");
    turn(&mut w, &["report.md"]);
    assert_eq!(rows(&w)[3].0, [is("report.md", false, Some("2 changes"))]);
    assert_eq!(rows(&w).iter().flat_map(|it| &it.0).filter(|it| it.0 == "report.md" && !it.1).count(), 1);
}

#[test]
fn streamed_words_change_one_row_and_nothing_else() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    for n in 0..50 {
        w.all[0].add(t, Body::Words { text: format!("Line {n}"), done: true });
    }
    w.all[0].add(t, Body::Words { text: "So".into(), done: false });
    w.rest();
    w.app.shows.clear();
    w.all[0].grow(t, 51, ", grün");
    w.all[0].grow(t, 51, " é");
    while w.app.step(&mut w.all, 0, &mut w.rng) {}
    w.act();
    let one = Show::Rows { thing: t, splice: Splice { at: 50, gone: 1, new: 1 } };
    assert_eq!(w.app.shows, [one.clone(), one]);
    assert_eq!(w.rows(t)[50], Is::Words { text: "So, grün é", live: true });

    // The same words a second time change nothing, and nothing has to be asked for again.
    let (item, asked) = (w.all[0].file.items[&t][50].id, w.opens(t));
    for (at, text) in [(2, ", grün"), (4, "grün"), (2, ", grün é")] {
        w.app.desk.hear(&road(0), Down::Grow { thing: t, item, at, text: text.into() });
        w.act();
        assert_eq!(w.rows(t)[50], Is::Words { text: "So, grün é", live: true });
    }
    assert_eq!(w.opens(t), asked);
}

#[test]
fn words_with_a_hole_before_them_are_asked_for_again_once() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.all[0].add(t, Body::Words { text: "So".into(), done: false });
    w.rest();
    let (item, asked) = (w.all[0].file.items[&t][0].id, w.opens(t));
    w.all[0].grow(t, 1, " it is done.");
    // The first piece is lost, and two come behind it.
    for (at, text) in [(5, " is"), (8, " done.")] {
        w.app.desk.hear(&road(0), Down::Grow { thing: t, item, at, text: text.into() });
        w.act();
        assert_eq!((w.opens(t), &w.rows(t)[0]), (asked + 1, &Is::Words { text: "So", live: true }));
    }
    w.rest();
    assert_eq!(w.rows(t)[0], Is::Words { text: "So it is done.", live: true });
}

#[test]
fn what_streams_far_above_is_right_when_i_scroll_there() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let t = w.all[0].thread(space, "Long");
    w.all[0].add(t, Body::Words { text: "One".into(), done: false });
    for n in 0..9 {
        // Of the newest turn all is asked for, however far up it begins.
        if n == 6 {
            w.all[0].add(t, Body::Ended(Ended::default()));
        }
        w.all[0].add(t, Body::Words { text: format!("Line {n}"), done: true });
    }
    w.all[0].page = 4;
    w.rest();
    w.app.desk.go(View::Thing(t));
    w.rest();
    assert_eq!((w.rows(t).len(), w.app.desk.around(t).older), (3, true));
    for _ in 0..5 {
        w.all[0].grow(t, 1, " é");
        w.rest();
    }
    assert_eq!(w.opens(t), 1);
    while w.app.desk.around(t).older {
        w.app.desk.scrolled_up(t);
        w.rest();
    }
    assert_eq!((w.rows(t).len(), &w.rows(t)[0]), (10, &Is::Words { text: "One é é é é é", live: true }));
}

#[test]
fn leaving_a_thread_at_once_and_coming_back_asks_for_it_once() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let t = w.all[0].thread(space, "Slow");
    w.all[0].add(t, Body::Words { text: "One".into(), done: true });
    w.rest();
    for view in [View::Thing(t), View::Control, View::Thing(t), View::Control] {
        w.app.desk.go(view);
        w.act();
    }
    assert_eq!((w.opens(t), w.closes(t)), (1, 0));
    w.rest();
    assert_eq!((w.opens(t), w.closes(t)), (1, 1));
    // The same when a part of it is here from before.
    for view in [View::Thing(t), View::Control, View::Thing(t), View::Control] {
        w.app.desk.go(view);
        w.act();
    }
    assert_eq!((w.opens(t), w.closes(t)), (2, 1));
    w.rest();
    assert_eq!((w.opens(t), w.closes(t)), (2, 2));
}

#[test]
fn half_an_answer_before_a_break_is_not_built_on() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let t = w.all[0].thread(space, "Slow");
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    w.all[0].add(t, words("Old"));
    w.all[0].add(t, words("Two"));
    w.rest();
    (w.all[0].part, w.all[0].page) = (1, 2);
    w.app.desk.go(View::Thing(t));
    while w.rows(t).is_empty() {
        w.act();
        w.app.step(&mut w.all, 0, &mut w.rng);
    }
    assert_eq!(w.rows(t).len(), 1);
    w.away(0);
    let mut first = w.all[0].file.items[&t][0].clone();
    first.body = words("New");
    w.all[0].write(vec![], vec![first]);
    w.all[0].add(t, words("Three"));
    w.rest();
    w.app.desk.scrolled_up(t);
    w.rest();
    let all = ["New", "Two", "Three"].map(|text| Is::Words { text, live: false });
    assert_eq!(w.rows(t), all);
}

#[test]
fn what_the_computer_never_heard_is_not_seen() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.all[0].change(t, |t| t.mark = Mark::Fresh);
    while !w.app.ups.iter().any(|up| matches!(up, Up::Do(it) if matches!(it.act, Act::Seen { .. }))) {
        w.app.step(&mut w.all, 0, &mut w.rng);
        w.act();
    }
    assert_eq!(w.app.desk.entry(t).unwrap().sign, Sign::Seen);
    w.app.desk.focus(false);
    w.app.link_anew(&mut w.all, 0);
    w.rest();
    assert_eq!(w.app.desk.entry(t).unwrap().sign, Sign::New);
}

#[test]
fn what_i_send_shows_at_once_and_waits_for_a_computer_that_is_away() {
    let mut w = World::new(2);
    let t = w.thread(1, "Uploads");
    w.away(1);
    w.app.desk.typed(t, "Make it faster");
    w.app.desk.send(t, None);
    w.act();
    let waits = "Sends when PC 1 is back online".to_owned();
    assert_eq!(said(&w.rows(t)[0]), ("Make it faster".into(), Some(waits.clone()), false, true));
    let entry = w.app.desk.entry(t).unwrap();
    assert_eq!((entry.line, entry.away), (waits, true));

    // A day later, in a new window that was killed in between.
    w.app.now += 24 * 3_600_000;
    w.app.flush();
    w.app.die();
    w.app.desk.go(View::Thing(t));
    w.act();
    assert_eq!(said(&w.rows(t)[0]).0, "Make it faster");
    w.rest();
    assert_eq!(w.all[1].file.items[&t].len(), 1);
    assert_eq!(said(&w.rows(t)[0]), ("Make it faster".into(), None, false, false));
}

/// It said "Waiting for the model" as long as the line was cut.
#[test]
fn what_was_on_its_way_when_the_line_broke_says_so_and_nothing_works() {
    let mut w = World::new(2);
    let t = w.thread(1, "Uploads");
    w.app.desk.typed(t, "Make it faster");
    w.app.desk.send(t, None);
    w.act();
    assert!(w.app.desk.at_work(t).is_some(), "it is on its way");
    w.away(1);
    let lost = "PC 1 is offline. Continues when it's back online".to_owned();
    assert_eq!(said(&w.rows(t)[0]), ("Make it faster".into(), Some(lost), false, false));
    assert_eq!(w.app.desk.at_work(t), None);
    w.rest();
    assert_eq!(said(&w.rows(t)[0]), ("Make it faster".into(), None, false, false));
    assert_eq!(w.all[1].file.items[&t].len(), 1, "once");
}

/// The net is gone here, or an older Nova is there that says no goodbye: no new line comes about, and nobody ever says why. What
/// turned went on turning, and Find said for good that it is looking.
#[test]
fn a_line_that_is_not_there_after_a_minute_ends_the_waiting_and_nobody_calls_its_computer_away() {
    let mut w = World::new(2);
    let t = w.thread(1, "Uploads");
    // The other one has said what it found.
    w.app.desk.find("uploads");
    w.rest();
    w.app.desk.hear(&road(1), Down::Bye { words: nova_model::COMING.into() });
    w.app.desk.typed(t, "Make it faster");
    w.app.desk.send(t, None);
    w.act();
    let stands = |w: &World| {
        let d = &w.app.desk;
        let it = d.computer_at(&road(1)).unwrap();
        (it.reach, it.words, d.searching(), d.not_searched(), d.absent_from(t).map(|it| it.says()))
    };
    let note = |w: &World| said(w.rows(t).last().unwrap()).1;
    w.app.now += 59_000;
    w.act();
    assert_eq!(stands(&w), (Reach::Coming, String::new(), true, None, None));
    let waits = ("Make it faster".into(), None, false, true);
    assert_eq!(said(w.rows(t).last().unwrap()), waits, "it goes with the new line, and can be taken back until then");
    assert!(w.app.desk.goes_on_without().iter().all(|it| !it.says(0).contains("PC 1")));
    let due = w.app.desk.due().expect("the window comes back for it");
    assert!(due <= w.app.now + 1_000, "{}", due - w.app.now);

    w.app.now += 1_000;
    w.act();
    let silent = "PC 1 isn't responding";
    let finds = format!("{silent}. Only its session names and last lines are searched.");
    // Its sign has the short name.
    let nick = w.app.desk.nick(1);
    let sign = Some(format!("{nick} isn't responding"));
    assert_eq!(stands(&w), (Reach::Away, "Not responding".into(), false, Some(finds), sign));
    assert_eq!(note(&w), Some("Sends when PC 1 is back online".into()));
    assert!(w.app.desk.goes_on_without().iter().any(|it| it.says(0) == format!("{silent}.")));
    assert_eq!(w.app.desk.away_from(t), "Its computer isn't responding");

    // Now it says so itself, or it is known.
    w.app.desk.hear(&road(1), Down::Bye { words: nova_model::AWAY.into() });
    assert_eq!(stands(&w).4, Some(format!("{nick} is offline")));
    w.app.link_anew(&mut w.all, 1);
    w.rest();
    assert_eq!((stands(&w).0, note(&w)), (Reach::Here, None));
    assert_eq!(w.all[1].file.items[&t].len(), 1, "once");
}

/// A computer that slept did not try in that time, and right after that it says nothing of the others yet. One that was never
/// reached since the window began has a minute as well.
#[test]
fn the_minute_for_a_line_counts_from_when_this_computer_is_awake() {
    let mut w = World::new(1);
    w.app.desk.link("new");
    w.app.desk.hear(&road(0), Down::Bye { words: nova_model::COMING.into() });
    let reach = |w: &World| [road(0), "new".into()].map(|it| w.app.desk.computer_at(&it).unwrap().reach);
    w.app.now += 30_000;
    w.act();
    w.app.now += 3 * 3_600_000;
    w.act();
    assert_eq!(reach(&w), [Reach::Coming; 2], "it slept for three hours");
    w.app.now += 5_000;
    w.act();
    w.app.now += 90_000;
    w.act();
    assert_eq!(reach(&w), [Reach::Coming; 2], "it slept for a minute and a half");
    w.app.now += 59_000;
    w.act();
    assert_eq!(reach(&w), [Reach::Coming; 2]);
    w.app.now += 1_000;
    w.act();
    assert_eq!(reach(&w), [Reach::Away; 2]);
}

/// A message waits for its turn behind something that is not over, in the list at the box. One that goes out now is in the
/// talk at once: in the list it would stand for one picture, and all would hop.
#[test]
fn only_what_waits_behind_something_says_so() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let says = |w: &mut World, text: &str| {
        w.app.desk.typed(t, text);
        w.app.desk.send(t, None);
        w.act();
        w.rest();
        match w.app.desk.said_waiting(t).last() {
            Some(it) => (it.text.to_owned(), Some("at the box".to_owned()), false, it.changes),
            None => said(w.rows(t).last().unwrap()),
        }
    };
    let waits = |text: &str| (text.to_owned(), Some("at the box".to_owned()), false, true);
    assert_eq!(says(&mut w, "One"), ("One".into(), None, false, false));
    assert_eq!(says(&mut w, "Two"), waits("Two"));
    let run = Some(RunId(w.all[0].id()));
    ["One", "Two"].map(|it| becomes(&mut w, t, it, run, Sent::Taken, None));
    for body in
        [Body::Words { text: "Good.".into(), done: true }, Body::Ended(Ended { why: Why::Done, ..Ended::default() })]
    {
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
    }
    w.rest();
    assert_eq!(says(&mut w, "Three"), ("Three".into(), None, false, false));
    let item = w.all[0].item(t, run, Body::Words { text: "I look.".into(), done: false });
    w.all[0].write(vec![], vec![item]);
    w.rest();
    assert_eq!(says(&mut w, "Four"), waits("Four"));
}

/// It says for what it waits, also when that begins or ends while it does, and goes at once when one wants that.
#[test]
fn a_message_that_waits_says_for_which_command_and_can_be_sent_now() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
    let run = Some(RunId(w.all[0].id()));
    let words = w.all[0].item(t, run, Body::Words { text: "I test it.".into(), done: true });
    let call = |state| Body::Call(Call { tool: Tool::Run, target: "npm test".into(), state, ..Call::default() });
    let test = w.all[0].item(t, run, call(CallState::Running));
    w.all[0].write(vec![], vec![words, test]);
    let test = w.all[0].file.items[&t][1].clone();
    w.rest();
    w.app.desk.typed(t, "And the docs");
    w.app.desk.send(t, None);
    w.act();
    w.rest();
    let last = |w: &World| stands(w, t);
    assert_eq!(last(&w), (Some("Waiting for npm test".into()), true, true));
    let item = w.app.desk.said_waiting(t)[0].item;
    w.app.shows.clear();
    // The command ends while it waits, and its line is drawn anew for that. That it waits is said by where it stands.
    w.all[0].write(vec![], vec![Item { body: call(CallState::Done), ..test }]);
    w.rest();
    assert_eq!(last(&w), (None, true, true));
    assert!(w.app.shows.contains(&Show::Box(t)));
    w.app.desk.send_now(t, item);
    w.act();
    w.rest();
    assert_eq!(last(&w), (None, false, false));
}

/// Each command that runs in a turn is there with what it prints, and one can end it by itself.
#[test]
fn each_command_in_a_turn_can_be_ended_by_itself() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
    let run = Some(RunId(w.all[0].id()));
    let call = |target: &str, behind, result: &str| {
        let (target, result) = (target.into(), result.into());
        Body::Call(Call { tool: Tool::Run, target, result, behind, out: "ok\n".into(), ..Call::default() })
    };
    let all = [("npm test", false), ("npm run dev", true), ("cargo build", false)]
        .map(|(is, behind)| w.all[0].item(t, run, call(is, behind, "")));
    w.all[0].write(vec![], all.to_vec());
    let first = w.all[0].file.items[&t][0].clone();
    w.rest();
    let runs =
        |w: &World| w.app.desk.commands(t).iter().map(|it| (it.is.to_owned(), it.stops, it.stays)).collect::<Vec<_>>();
    let is = |it: &str, stops, stays| (it.to_owned(), stops, stays);
    assert_eq!(runs(&w), [is("npm test", false, false), is("cargo build", false, false)]);
    w.app.desk.stop_call(t, first.id);
    w.rest();
    assert_eq!(runs(&w), [is("npm test", true, false), is("cargo build", false, false)]);
    w.all[0].write(vec![], vec![Item { body: call("npm test", false, nova_model::NOT_ENDED), ..first }]);
    w.rest();
    assert_eq!(runs(&w)[0], is("npm test", false, true));
}

/// Messages come while it works. Each stands behind the answer that was on its way, with what that made, and right over
/// its own answer, also for a window that opens later.
#[test]
fn what_is_said_while_it_works_stands_over_its_own_answer() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let says = |w: &mut World, text| {
        w.app.desk.typed(t, text);
        w.app.desk.send(t, None);
        w.act();
        w.rest();
    };
    let looks = |w: &World| {
        let one = |row: &Is| match row {
            Is::Words { text, .. } => text.to_string(),
            Is::Work(it) => format!("{} x{}", it.thing, it.times),
            Is::Live { it, .. } => it.says.clone(),
            Is::Files(all) => format!("{} file", all.len()),
            Is::Fold { .. } => "fold".into(),
            Is::Quiet { says: "Read pay.ts", .. } => "1 before".into(),
            other => said(other).0,
        };
        // What waits stands at the box, under the talk.
        let waits = w.app.desk.said_waiting(t).into_iter().map(|it| it.text.to_owned());
        w.rows(t).iter().map(one).chain(waits).collect::<Vec<_>>().join(", ")
    };
    let does = |w: &mut World, run, body| {
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    };
    let takes = |w: &mut World, text: &str| {
        let run = Some(RunId(w.all[0].id()));
        let is = |i: &&Item| matches!(&i.body, Body::Said(said) if said.text == text);
        let mut item = w.all[0].file.items[&t].iter().find(is).unwrap().clone();
        let Body::Said(said) = &mut item.body else { unreachable!() };
        (said.sent, item.run) = (Sent::Starting, run);
        w.all[0].write(vec![], vec![item]);
        w.rest();
        run
    };
    let call = |tool, target: &str, changes| {
        Body::Call(Call { tool, target: target.into(), changes, state: CallState::Done, ..Call::default() })
    };
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let ended = || Body::Ended(Ended { why: Why::Done, ..Ended::default() });

    says(&mut w, "One");
    let run = takes(&mut w, "One");
    says(&mut w, "Two");
    does(&mut w, run, call(Tool::Read, "pay.ts", None));
    says(&mut w, "Three");
    assert_eq!(looks(&w), "One, Read pay.ts, Two, Three");
    does(&mut w, run, call(Tool::Read, "pay.ts", None));
    assert_eq!(looks(&w), "One, Read pay.ts, Read pay.ts, Two, Three");
    does(&mut w, run, call(Tool::Write, "a.ts", Some(Changes { files: 1, added: 1, removed: 0 })));
    does(&mut w, run, words("Good."));
    does(&mut w, run, ended());
    assert_eq!(looks(&w), "One, fold, Good., 1 file, Two, Three");
    let run = takes(&mut w, "Two");
    assert_eq!(looks(&w), "One, fold, Good., 1 file, Two, Three", "nothing hops when it is handed over");
    does(&mut w, run, words("I look."));
    does(&mut w, run, ended());
    assert_eq!(looks(&w), "One, fold, Good., 1 file, Two, I look., Three");
    let run = takes(&mut w, "Three");
    does(&mut w, run, words("And that."));
    let all = looks(&w);
    assert_eq!(all, "One, fold, Good., 1 file, Two, I look., Three, And that.");
    w.app.die();
    w.app.desk.go(View::Thing(t));
    w.act();
    w.rest();
    assert_eq!(looks(&w), all, "the same for one that opens now");
}

/// The engine knows that its program says nothing, and the talk said "Waiting for the model" for two minutes.
#[test]
fn a_program_that_does_not_answer_is_said_over_the_box_until_something_comes() {
    const SILENT: &str = "No answer yet. Nova will wait 2 minutes";
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let working = |line: &'static str| {
        move |it: &mut Thing| (it.mark, it.line) = (Mark::Working { work: Work::Think }, line.into())
    };
    w.all[0].change(t, working("Waiting for the model"));
    let said = Body::Said(Said {
        by: Who::Me,
        text: "One".into(),
        files: vec![],
        pick: None,
        sent: Sent::Starting,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    });
    let item = w.all[0].item(t, run, said);
    w.all[0].write(vec![], vec![item]);
    w.rest();
    let says = |w: &World| w.app.desk.at_work(t).unwrap().1;
    assert_eq!(says(&w), "Waiting for the model");
    w.all[0].change(t, working(SILENT));
    w.rest();
    assert_eq!(says(&w), SILENT);
    // Words are there before its row says so.
    let item = w.all[0].item(t, run, Body::Words { text: "Here".into(), done: false });
    w.all[0].write(vec![], vec![item]);
    w.rest();
    assert_eq!(says(&w), "Writing");
}

/// One of an agent that takes words in the middle of its work, or of one that hears nothing until it is done.
fn at_work(steer: bool, take_back: bool) -> (World, ThingId, Option<RunId>) {
    let mut w = World::new(1);
    let mut all = agents();
    all.iter_mut().for_each(|it| (it.can.steer, it.can.take_back) = (steer, take_back));
    w.all[0].agents = all;
    w.app.die();
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
    let first = w.all[0].item(t, run, Body::Words { text: "I look.".into(), done: true });
    w.all[0].write(vec![], vec![first]);
    w.rest();
    (w, t, run)
}

/// Its engine says what became of the message with these words.
fn becomes(w: &mut World, t: ThingId, text: &str, run: Option<RunId>, sent: Sent, stands: Option<u64>) {
    let is = |i: &&Item| matches!(&i.body, Body::Said(said) if said.text == text);
    let mut item = w.all[0].file.items[&t].iter().find(is).unwrap().clone();
    let Body::Said(said) = &mut item.body else { unreachable!() };
    (said.sent, item.run, item.stands) = (sent, run, stands);
    w.all[0].write(vec![], vec![item]);
    w.rest();
}

fn says_to(w: &mut World, t: ThingId, text: &str) {
    w.app.desk.typed(t, text);
    w.app.desk.send(t, None);
    w.act();
}

/// Of each that nobody has read: its words, whether it stands there as one that went, and what is under it.
fn unread(w: &World, t: ThingId) -> Vec<(String, bool, Option<String>)> {
    w.app.desk.said_waiting(t).into_iter().map(|it| (it.text.into(), it.sent, it.note)).collect()
}

/// What goes into the work stands there as sent from the press on, before its engine has said anything, and over all that waits.
/// Only what one wants to wait does, and what cannot go in (number 117).
#[test]
fn what_i_say_into_the_work_is_sent_from_the_press_on() {
    let sent = |text: &str| (text.to_owned(), true, Some("Sent".to_owned()));
    let waits = |text: &str| (text.to_owned(), false, None);
    let (mut w, t, run) = at_work(true, true);
    w.app.desk.typed(t, "After that.");
    w.app.desk.send(t, Some(How::Next));
    assert_eq!(unread(&w, t), [waits("After that.")]);
    w.act();
    w.rest();
    w.app.desk.typed(t, "The other till.");
    w.app.desk.send(t, None);
    assert_eq!(unread(&w, t), [sent("The other till."), waits("After that.")], "at once");
    w.act();
    w.rest();
    assert_eq!(unread(&w, t), [sent("The other till."), waits("After that.")], "its engine has it");
    becomes(&mut w, t, "The other till.", run, Sent::Starting, Some(1));
    assert_eq!(unread(&w, t), [sent("The other till."), waits("After that.")], "its agent has it");
    // The one that waits goes in with one press.
    let item = w.app.desk.said_waiting(t)[1].item;
    w.app.desk.send_now(t, item);
    assert_eq!(unread(&w, t), [sent("The other till."), sent("After that.")]);

    let (mut w, t, _) = at_work(false, false);
    says_to(&mut w, t, "The other till.");
    w.rest();
    assert_eq!(unread(&w, t), [waits("The other till.")], "it hears nothing until it is done");
}

/// Its engine could not hand it over, so it waits, and does not say that it was sent.
#[test]
fn what_does_not_get_into_the_work_waits_a_second_later() {
    let (mut w, t, _) = at_work(true, true);
    says_to(&mut w, t, "The other till.");
    w.rest();
    assert!(unread(&w, t)[0].1);
    let due = w.app.desk.due().expect("it is looked at again");
    assert!(due <= w.app.now + 1_000, "{due}");
    w.app.now += 1_000;
    w.app.desk.time(w.app.now);
    assert_eq!(unread(&w, t), [("The other till.".to_owned(), false, None)]);
}

/// Over a slow line nothing comes back for seconds, and the message does not blink for that: only its engine says that it waits.
#[test]
fn over_a_slow_line_it_stays_as_it_went() {
    let (mut w, t, run) = at_work(true, true);
    let later = |w: &mut World, ms: Ms| {
        w.app.now += ms;
        w.app.desk.time(w.app.now);
    };
    w.app.desk.typed(t, "The other till.");
    w.app.desk.send(t, None);
    later(&mut w, 4_000);
    assert!(unread(&w, t)[0].1, "nobody said that it waits");
    w.act();
    w.rest();
    later(&mut w, 900);
    assert!(unread(&w, t)[0].1, "its engine has it since a moment");
    becomes(&mut w, t, "The other till.", run, Sent::Starting, Some(1));
    later(&mut w, 60_000);
    assert!(unread(&w, t)[0].1, "its agent has it");

    w.app.desk.typed(t, "The last till.");
    w.app.desk.send(t, None);
    later(&mut w, 10_000);
    assert!(!unread(&w, t)[1].1, "nothing at all came back");
}

/// At a computer that is away nothing goes into any work.
#[test]
fn what_i_say_to_a_computer_that_is_away_is_not_sent() {
    let (mut w, t, _) = at_work(true, true);
    w.away(0);
    says_to(&mut w, t, "The other till.");
    assert!(unread(&w, t).iter().all(|it| !it.1), "{:?}", unread(&w, t));
}

/// A long one is folded from the press on that sends it. Its computer can be away for hours, and one reads it all the same.
#[test]
fn a_message_that_has_not_arrived_opens_and_is_still_open_when_it_has() {
    for away in [false, true] {
        let mut w = World::new(1);
        let t = w.thread(0, "Prices");
        if away {
            w.away(0);
        }
        says_to(&mut w, t, "The milk.");
        let open = |w: &World| matches!(w.rows(t)[..], [Is::Said(ref it), ..] if it.open);
        let press = |w: &mut World| {
            let id = w.app.desk.row(t, 0).unwrap().id;
            w.app.shows.clear();
            w.app.desk.unfold(t, id);
            w.act();
        };
        assert!(!w.all[0].file.items.contains_key(&t) && !open(&w), "it is on its way");
        press(&mut w);
        assert!(open(&w), "away: {away}");
        let one = Splice { at: 0, gone: 1, new: 1 };
        assert!(w.app.shows.contains(&Show::Rows { thing: t, splice: one }), "it is drawn again: {:?}", w.app.shows);
        if away {
            press(&mut w);
            assert!(!open(&w), "and closes");
            press(&mut w);
        }
        w.rest();
        assert!(w.all[0].file.items.contains_key(&t), "it has arrived");
        assert!(open(&w), "away: {away}, and nobody presses twice");
        press(&mut w);
        assert!(!open(&w));
    }
}

/// What the person said last and nobody has read stands at the box since they can change it there (`tests/waits.rs`), and in
/// the talk once it was read. What it says, whether it can go now, and whether it can still be changed and taken back.
fn stands(w: &World, t: ThingId) -> (Option<String>, bool, bool) {
    if let Some(it) = w.app.desk.said_waiting(t).first() {
        return (it.note.clone(), it.now, it.changes);
    }
    let all = w.rows(t);
    let Some(Is::Said(it)) = all.iter().find(|it| matches!(it, Is::Said(_))) else { panic!("{all:?}") };
    (it.note.clone(), it.now, it.back)
}

/// From the press until it is read it stands at the box, and then in the talk where it was read.
#[test]
fn words_to_one_that_works_say_when_they_are_read_and_stand_where_they_were() {
    let (mut w, t, run) = at_work(true, true);
    assert!(!w.app.desk.paper(t).later);
    let looks = |w: &World| {
        let one = |row: &Is| if let Is::Words { text, .. } = row { text.to_string() } else { said(row).0 };
        w.rows(t).iter().map(one).collect::<Vec<_>>().join(" ")
    };
    let note = |w: &World| stands(w, t);
    says_to(&mut w, t, "The milk.");
    assert_eq!(note(&w), (Some("Sent".into()), false, true), "at once");
    w.rest();
    assert_eq!(note(&w), (Some("Sent".into()), true, true), "its engine has it");
    becomes(&mut w, t, "The milk.", run, Sent::Starting, Some(2));
    assert_eq!(note(&w), (Some("Sent".into()), false, true), "its agent has it");
    let more = |w: &mut World, text: &str| {
        let item = w.all[0].item(t, run, Body::Words { text: text.into(), done: true });
        w.all[0].write(vec![], vec![item]);
        w.rest();
    };
    more(&mut w, "Tea.");
    assert_eq!(looks(&w), "I look. Tea.", "it is not in the talk yet");
    becomes(&mut w, t, "The milk.", run, Sent::Taken, Some(3));
    more(&mut w, "Now the milk.");
    let read = (Some("Added to this turn".to_owned()), false, false);
    assert_eq!((looks(&w), note(&w)), ("I look. Tea. The milk. Now the milk.".into(), read), "it says what it did");
    w.app.die();
    w.app.desk.go(View::Thing(t));
    w.act();
    w.rest();
    assert_eq!(looks(&w), "I look. Tea. The milk. Now the milk.", "the same for one that opens now");
}

/// The turn was cut so that this is read at once. It said "You stopped it." there, and nothing under the message.
#[test]
fn a_turn_that_was_cut_for_a_message_was_not_stopped_and_the_message_says_what_it_did() {
    let (mut w, t, run) = at_work(true, false);
    says_to(&mut w, t, "The milk.");
    w.rest();
    let id = |w: &World| {
        let is = |i: &&Item| matches!(&i.body, Body::Said(said) if said.text == "The milk.");
        w.all[0].file.items[&t].iter().find(is).unwrap().id
    };
    let milk = id(&w);
    let cut = Ended { why: Why::Stopped, took: 1_000, steered: Some(milk), ..Ended::default() };
    let end = w.all[0].item(t, run, Body::Ended(cut));
    w.all[0].write(vec![], vec![end]);
    let next = Some(RunId(w.all[0].id()));
    becomes(&mut w, t, "The milk.", next, Sent::Taken, None);
    let words = w.all[0].item(t, next, Body::Words { text: "Now the milk.".into(), done: true });
    w.all[0].write(vec![], vec![words]);
    w.rest();
    let all = w.rows(t);
    assert!(!all.iter().any(|it| matches!(it, Is::End(_) | Is::Over(..))), "{all:?}");
    let said: Vec<_> = all.iter().filter(|it| matches!(it, Is::Said(_))).map(|it| said(it).1).collect();
    assert_eq!(said, [Some("Added to this turn".to_owned())]);
}

/// Its line in the list said that it waits, and beside that its own page "Waiting for the model".
#[test]
fn one_that_has_not_begun_says_on_its_page_what_the_list_says() {
    let mut w = World::new(1);
    w.app.die();
    let t = w.thread(0, "Side");
    let first = w.all[0].item(
        t,
        None,
        Body::Said(Said {
            by: Who::Me,
            text: "Look at it.".into(),
            files: vec![],
            pick: None,
            sent: Sent::Waiting,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        }),
    );
    w.all[0].write(vec![], vec![first]);
    let busy = "Waiting for free memory, 2 ahead";
    w.all[0].change(t, |it| {
        (it.mark, it.waits, it.line) = (Mark::Working { work: Work::Think }, true, busy.into());
    });
    w.rest();
    assert_eq!(w.app.desk.at_work(t).map(|it| it.1).as_deref(), Some(busy));
}

/// One hears in another program only of work that one had a reason to go away from.
#[test]
fn what_is_done_comes_over_another_program_only_when_it_took_long() {
    use nova_desk::notice::About;
    let mut w = World::new(1);
    w.app.die();
    let t = w.thread(0, "Prices");
    let reaches = |w: &mut World, took: Ms| {
        w.all[0].change(t, |it| {
            it.mark = Mark::Fresh;
            it.times.last = vec![times::Stretch { from: 1_000, until: Some(1_000 + took), waits: false }];
        });
        w.rest();
        w.app.desk.comes_over(About::Done(t))
    };
    assert!(!reaches(&mut w, 20_000));
    assert!(reaches(&mut w, 90_000));
    assert!(w.app.desk.comes_over(About::Need(Need::Asks(t))));
    w.app.desk.call_for_all_or_not();
    assert!(reaches(&mut w, 20_000));
}

/// Most programs read it only when their command has ended. So the line names that one, once it is clear that it does not
/// make way, and one can have it read now.
#[test]
fn words_that_a_command_keeps_waiting_say_for_which_and_can_be_sent_now() {
    let (mut w, t, run) = at_work(true, false);
    let call = |state, behind| {
        Body::Call(Call { tool: Tool::Run, target: "npm test".into(), state, behind, ..Call::default() })
    };
    let test = w.all[0].item(t, run, call(CallState::Running, false));
    w.all[0].write(vec![], vec![test]);
    let test = w.all[0].file.items[&t].last().unwrap().clone();
    w.rest();
    says_to(&mut w, t, "The milk.");
    w.rest();
    let note = |w: &World| stands(w, t);
    let soon = (Some("Sent".to_owned()), false, false);
    let after = (Some("Sends after npm test".to_owned()), true, false);
    becomes(&mut w, t, "The milk.", run, Sent::Starting, Some(3));
    assert_eq!(note(&w), soon, "it may still make way");
    w.app.now += 3_000;
    assert!(w.app.desk.due().is_some_and(|at| at <= w.app.now), "it says when that is clear");
    w.act();
    assert_eq!(note(&w), after);
    assert!(w.app.desk.due().is_none_or(|at| at > w.app.now), "once is enough");

    // It made way, or it ended.
    for (state, behind) in [(CallState::Running, true), (CallState::Done, false)] {
        w.all[0].write(vec![], vec![Item { body: call(state, behind), ..test.clone() }]);
        w.rest();
        assert_eq!(note(&w), soon, "{state:?}");
        w.all[0].write(vec![], vec![Item { body: call(CallState::Running, false), ..test.clone() }]);
        w.rest();
        assert_eq!(note(&w), after);
    }
    let id = w.app.desk.said_waiting(t)[0].item;
    w.app.desk.send_now(t, id);
    w.act();
    assert!(!note(&w).1, "one press is enough");
}

/// The clock of its computer is an hour ahead: three seconds are three seconds of the person all the same.
#[test]
fn what_a_command_holds_up_can_be_sent_now_by_the_clock_of_this_window() {
    let (mut w, t, run) = at_work(true, false);
    let call = Call { tool: Tool::Run, target: "npm test".into(), state: CallState::Running, ..Call::default() };
    let ahead = w.app.now + 3_600_000;
    let test = Item { at: ahead, ..w.all[0].item(t, run, Body::Call(call)) };
    w.all[0].write(vec![], vec![test]);
    w.rest();
    says_to(&mut w, t, "The milk.");
    w.rest();
    becomes(&mut w, t, "The milk.", run, Sent::Starting, Some(3));
    let now = |w: &World| stands(w, t).1;
    assert!(!now(&w));
    w.app.now += 3_000;
    w.act();
    assert!(now(&w));
}

/// One that hears nothing while it works. Also one that could take it in the middle reads such a message only at the end.
#[test]
fn words_for_the_end_of_the_turn_say_so_from_the_press_on() {
    for (hears, how) in [(false, None), (true, Some(How::Next))] {
        let (mut w, t, _) = at_work(hears, hears);
        assert_eq!(w.app.desk.paper(t).later, !hears);
        w.app.desk.typed(t, "The milk.");
        w.app.desk.send(t, how);
        w.act();
        // That it stands in the list says when: in its order, once this turn is over.
        assert_eq!(stands(&w, t), (None, false, true), "at once, hears {hears}");
        w.rest();
        assert_eq!(stands(&w, t), (None, true, true), "its engine has it, hears {hears}");
    }
}

/// The words come back into the box when it is certain that nobody read them, and never when somebody did.
#[test]
fn what_its_agent_has_comes_back_only_when_nobody_read_it() {
    for read in [false, true] {
        let (mut w, t, run) = at_work(true, true);
        says_to(&mut w, t, "The milk.");
        w.rest();
        becomes(&mut w, t, "The milk.", run, Sent::Starting, Some(2));
        w.all[0].slow_back = true;
        let id = w.app.desk.said_waiting(t)[0].item;
        w.app.desk.take_back(t, id);
        w.act();
        w.rest();
        assert_eq!(w.app.desk.paper(t).text, "", "nobody knows it yet");
        assert!(!stands(&w, t).2, "one press is enough");
        becomes(&mut w, t, "The milk.", run, if read { Sent::Taken } else { Sent::TakenBack }, Some(2));
        assert_eq!(w.app.desk.paper(t).text, if read { "" } else { "The milk." });
    }
}

/// One press is enough to start a helper again that was set aside. When that message comes back unread, it can be pressed again.
#[test]
fn who_was_set_aside_can_start_again_until_its_session_is_told() {
    for read in [false, true] {
        let (mut w, t, run) = at_work(true, true);
        let space = w.all[0].spaces()[0];
        let helper = w.all[0].thread(space, "Tests");
        w.all[0].change(helper, |it| {
            (it.from, it.inside, it.mark, it.without) = (Some(t), true, Mark::Stopped, true);
        });
        w.app.desk.go(View::Thing(t));
        w.rest();
        assert!(w.app.desk.can_start_again(helper));
        w.app.desk.again(helper);
        assert!(!w.app.desk.can_start_again(helper), "from the press on");
        w.act();
        w.rest();
        assert!(!w.app.desk.can_start_again(helper), "its engine has it");
        let sent = if read { Sent::Taken } else { Sent::TakenBack };
        becomes(&mut w, t, &nova_model::starts_again("Tests", true), run, sent, Some(2));
        assert_eq!(w.app.desk.can_start_again(helper), !read);
    }
}

/// It says so in the talk. The message is as it was, and one can want it back again.
#[test]
fn what_could_not_be_taken_back_stays_and_can_be_wanted_back_again() {
    let (mut w, t, run) = at_work(true, true);
    says_to(&mut w, t, "The milk.");
    w.rest();
    becomes(&mut w, t, "The milk.", run, Sent::Starting, Some(2));
    w.all[0].slow_back = true;
    let milk = |w: &World| (stands(w, t).0, stands(w, t).2);
    let before = milk(&w);
    assert!(before.1);
    let id = w.app.desk.said_waiting(t)[0].item;
    w.app.desk.take_back(t, id);
    w.act();
    w.rest();
    assert!(!milk(&w).1, "one press is enough");
    let is = |i: &&Item| i.id == id;
    let item = w.all[0].file.items[&t].iter().find(is).unwrap().clone();
    let note =
        Item { id: ItemId::new(), n: 0, stands: None, body: Body::Note(nova_model::NOT_BACK.into()), ..item.clone() };
    w.all[0].write(vec![], vec![item, note]);
    w.rest();
    assert_eq!((milk(&w), w.app.desk.paper(t).text), (before, ""));
    assert!(w.rows(t).iter().any(|it| matches!(it, Is::End(it) if it == "Couldn't undo this.")));
    w.app.desk.take_back(t, id);
    w.act();
    w.rest();
    becomes(&mut w, t, "The milk.", run, Sent::TakenBack, Some(2));
    assert_eq!(w.app.desk.paper(t).text, "The milk.");
}

/// Most programs cannot give back what they have. Then the agent is told to leave it out, the line says no more than that,
/// and the words are in the box all the same.
#[test]
fn an_agent_that_cannot_give_it_back_is_told_to_leave_it_out() {
    let (mut w, t, run) = at_work(true, false);
    let note = |w: &World| (stands(w, t).0.unwrap_or_default(), stands(w, t).2);
    says_to(&mut w, t, "The milk.");
    w.rest();
    becomes(&mut w, t, "The milk.", run, Sent::Starting, Some(2));
    assert!(!note(&w).1, "an engine that is too old for it offers nothing");

    w.all[0].agents.iter_mut().for_each(|it| it.can.leaves_out = true);
    w.app.die();
    w.app.desk.go(View::Thing(t));
    w.act();
    w.rest();
    assert_eq!(note(&w), ("Sent".into(), true));
    w.all[0].agents.iter_mut().for_each(|it| it.can.unseen = true);
    w.app.die();
    w.app.desk.go(View::Thing(t));
    w.act();
    w.rest();
    assert_eq!(note(&w), ("Sent".into(), true), "nobody has seen when it reads");
    w.all[0].slow_back = true;
    let id = w.app.desk.said_waiting(t)[0].item;
    w.app.desk.take_back(t, id);
    w.act();
    w.rest();
    let is = |i: &&Item| matches!(&i.body, Body::Said(said) if said.text == "The milk.");
    let mut item = w.all[0].file.items[&t].iter().find(is).unwrap().clone();
    let Body::Said(said) = &mut item.body else { unreachable!() };
    (said.sent, said.left_out) = (Sent::Taken, true);
    w.all[0].write(vec![], vec![item]);
    w.rest();
    let (says, back) = note(&w);
    assert!(says.ends_with(" was told to ignore it") && !says.starts_with("The agent"), "{says}");
    assert!(!back);
    assert_eq!(w.app.desk.paper(t).text, "The milk.");
}

/// Two in the turn and one behind it: with a stop all stand in the box in their order, above what is typed there by now.
#[test]
fn a_stop_puts_what_nobody_read_back_into_the_box() {
    let (mut w, t, run) = at_work(true, false);
    for text in ["One.", "Two.", "Three."] {
        says_to(&mut w, t, text);
        w.rest();
    }
    becomes(&mut w, t, "One.", run, Sent::Starting, Some(2));
    becomes(&mut w, t, "Two.", run, Sent::Starting, Some(3));
    w.all[0].slow_back = true;
    w.app.desk.typed(t, "Four.");
    w.app.desk.stop(t);
    w.act();
    w.rest();
    // One that waits in the engine is there at once.
    becomes(&mut w, t, "Three.", None, Sent::TakenBack, None);
    becomes(&mut w, t, "One.", run, Sent::TakenBack, Some(4));
    becomes(&mut w, t, "Two.", run, Sent::TakenBack, Some(4));
    let words = w.app.desk.paper(t).text;
    assert!(words.starts_with("One.\n\nTwo.\n\n") && words.ends_with("Four."), "{words}");
    assert_eq!(["One.", "Two.", "Four."].map(|it| words.matches(it).count()), [1; 3]);
}

/// The second goes out before the window has heard that the first is being answered.
#[test]
fn a_second_message_right_behind_the_first_goes_into_its_turn() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    for text in ["One", "Two"] {
        w.app.desk.typed(t, text);
        w.app.desk.send(t, None);
    }
    w.act();
    w.rest();
    assert_eq!(w.all[0].hows, [How::Now, How::Now]);
}

#[test]
fn a_message_that_never_left_goes_back_into_the_box() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.away(0);
    w.app.desk.typed(t, "Delete everything");
    w.app.desk.send(t, None);
    w.app.desk.typed(t, "and more");
    w.act();
    let id = w.app.desk.row(t, 0).unwrap().id.item;
    w.app.desk.take_back(t, id);
    w.act();
    assert_eq!((w.app.desk.rows(t), w.app.desk.paper(t).text), (0, "Delete everything\n\nand more"));
    w.rest();
    assert!(!w.all[0].file.items.contains_key(&t), "it must not go out any more");
}

/// What was written on lines of a change waits in the box unseen, and is read by the agent below the next words.
#[test]
fn what_i_wrote_on_a_line_goes_with_my_next_words() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let on = |lines: &str, words: &str| LineNote {
        path: "a.rs".into(),
        lines: lines.into(),
        words: words.into(),
        ..LineNote::default()
    };
    let notes = vec![on("a.rs, line 3\n+ let a = 1;", "Why one?"), on("a.rs, line 9\n- b();", " Bring it back. ")];
    assert_eq!(w.app.desk.button(t), Round::Rests);
    w.app.desk.write_on(t, notes.clone());
    assert_eq!(w.app.desk.button(t), Round::Send, "they can go alone");
    w.act();
    w.app.close_and_open(&mut w.all);
    w.app.desk.go(View::Thing(t));
    w.rest();
    assert_eq!((w.app.desk.notes(t), w.app.desk.paper(t).text), (&notes[..], ""));
    w.app.desk.typed(t, "Two things.");
    w.app.desk.send(t, None);
    assert!(w.app.desk.notes(t).is_empty());
    let all = "a.rs, line 3\n+ let a = 1;\nWhy one?\n\na.rs, line 9\n- b();\nBring it back.";
    assert_eq!(said(&w.rows(t)[0]).0, format!("Two things.\n\n{all}"));
    w.app.desk.send(t, None);
    assert_eq!(w.app.desk.rows(t), 1, "they went once");
    w.app.desk.write_on(t, notes);
    w.app.desk.send(t, None);
    // The first one begins the turn, and what is said behind it waits at the box.
    assert_eq!(w.app.desk.said_waiting(t).iter().map(|it| it.text).collect::<Vec<_>>(), [all]);
}

#[test]
fn a_message_the_host_refuses_keeps_its_words() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.app.desk.typed(t, "Please refuse this");
    w.app.desk.send(t, None);
    w.rest();
    let no = Some("Not sent. It cannot be done.".to_owned());
    assert_eq!(said(&w.rows(t)[0]), ("Please refuse this".into(), no.clone(), true, true));
    w.app.die();
    w.rest();
    w.app.desk.go(View::Thing(t));
    w.rest();
    assert_eq!(said(&w.rows(t)[0]).1, no);
    let id = w.app.desk.row(t, 0).unwrap().id.item;
    w.app.desk.take_back(t, id);
    w.rest();
    assert_eq!((w.app.desk.rows(t), w.app.desk.paper(t).text), (0, "Please refuse this"));
}

#[test]
fn the_first_message_of_all_makes_its_own_project_and_thread() {
    let mut app = App::new(1, 1);
    let (mut all, mut rng) = (vec![Engine::new("PC", 1)], Rng(1));
    // Typed before the engine even answers.
    let new = app.desk.new_tab(Strip::Agent);
    app.desk.typed(new, "Buy something 20 times");
    app.desk.send(new, None);
    app.act(&mut all);
    assert_eq!(app.desk.front(), View::Thing(new));
    assert_eq!(app.desk.entry(new).unwrap().name, "Buy something 20 times");
    all[0].agents = agents();
    app.settle(&mut all, &mut rng);
    // Nobody had said yet who can answer, so it went out when that was known, to the usual one.
    let Body::Said(said) = &all[0].file.items[&new][0].body else { panic!() };
    assert_eq!(said.pick.as_ref().unwrap().agent, "claude");
    assert_eq!(
        (app.desk.projects()[0].name, app.desk.paper(new).project),
        (words::NO_PROJECT, Some(words::NO_PROJECT))
    );
}

#[test]
fn a_message_sent_before_the_list_is_there_goes_out_once() {
    let mut w = World::new(2);
    let t = w.thread(1, "Uploads");
    w.app.flush();
    w.app.disk.retain(|name, _| !name.starts_with("host-"));
    w.app.die();
    assert_eq!(w.app.desk.front(), View::Thing(t));
    w.app.desk.typed(t, "at once");
    w.app.desk.send(t, None);
    w.act();
    assert_eq!(w.app.desk.paper(t).text, "");
    w.rest();
    assert_eq!((w.all[1].file.items[&t].len(), said(&w.rows(t)[0]).0), (1, "at once".into()));
}

/// Both machines know the program names, even when the installer only put one of them there.
fn two_catalogs() -> World {
    let mut w = World::new(2);
    let mut laptop = agents();
    laptop[1].version = None;
    laptop[1].models.clear();
    let mut desktop = agents();
    desktop[0].version = None;
    desktop[0].models.clear();
    w.all[0].agents = laptop;
    w.all[1].agents = desktop;
    w.app.desk.look_again();
    w.rest();
    w
}

#[test]
fn remote_model_a_new_tab_uses_the_computer_that_will_answer() {
    let mut w = two_catalogs();
    let d = &mut w.app.desk;
    d.begin_with(0, "claude");
    let t = d.new_tab(Strip::Agent);
    d.choose_computer(t, 1);
    assert_eq!(d.pick_of(t).unwrap().agent, "codex");
    assert!(d.wrong(t).is_none());
    d.typed(t, "please do");
    d.send(t, None);
    w.rest();
    assert!(!w.all[0].file.items.contains_key(&t));
    let Body::Said(said) = &w.all[1].file.items[&t][0].body else { panic!() };
    assert_eq!(said.pick.as_ref().unwrap().model.as_deref(), Some("gpt-6-luna"));
}

/// Nobody can answer on this computer and somebody can on the other one. The first page asked there which plan one has, under
/// the agents that worked.
#[test]
fn a_new_tab_stands_where_somebody_can_answer_when_nobody_can_here() {
    let mut w = World { app: App::here(2, 1), ..two_catalogs() };
    w.all[0].agents.iter_mut().for_each(|it| (it.version, it.models) = (None, vec![]));
    w.rest();
    let d = &mut w.app.desk;
    let t = d.new_tab(Strip::Agent);
    assert_eq!((d.host_for(t), d.nobody(t), d.could(t).is_none()), (1, false, true));
    assert_eq!(d.pick_of(t).unwrap().agent, "codex");
    // Whoever takes this computer by hand, or brings somebody here, is asked as before, and it stays so.
    d.choose_computer(t, 0);
    assert!(d.host_for(t) == 0 && d.could(t).is_some());
    let t = d.new_tab(Strip::Agent);
    d.stays_here(t);
    assert!(d.host_for(t) == 0 && d.could(t).is_some());
    // Somebody came here: it is this one again.
    w.all[0].agents = agents();
    w.app.desk.look_again();
    w.rest();
    let t = w.app.desk.new_tab(Strip::Agent);
    assert_eq!(w.app.desk.host_for(t), 0);
}

/// Told by a person at their desktop: a new tab stood on the MacBook, because a session of that was in front.
#[test]
fn a_new_tab_is_on_the_computer_where_one_sits_whatever_is_in_front() {
    let mut w = World { app: App::here(2, 1), ..World::new(2) };
    w.all.iter_mut().for_each(|it| it.agents = agents());
    w.rest();
    let far = w.thread(1, "On the MacBook");
    let page = ThingId(w.all[1].id());
    let (space, now) = (w.all[1].spaces()[0], w.all[1].now);
    let site = Kind::Page { url: "https://example.org".into(), profile: Profile::Mine };
    w.all[1].put(Thing::new(page, space, site, "Example".into(), now));
    w.rest();
    for front in [far, page] {
        for strip in [Strip::Agent, Strip::Browser] {
            let d = &mut w.app.desk;
            d.go(View::Thing(front));
            assert_eq!(d.host_of(front.0), Some(1));
            let new = d.new_tab(strip);
            assert_eq!(d.host_for(new), 0, "{strip:?}");
            assert_eq!(d.project_of(new).and_then(|it| d.host_of(it.0)).unwrap_or(0), 0, "{strip:?}: its project too");
        }
    }
    // Whoever wants the other one says so, for this one and not for the next.
    let d = &mut w.app.desk;
    let there = d.new_tab(Strip::Agent);
    d.choose_computer(there, 1);
    assert_eq!(d.host_for(there), 1);
    let here = d.new_tab(Strip::Agent);
    assert_eq!(d.host_for(here), 0);
    d.typed(here, "Make it faster");
    d.send(here, None);
    w.rest();
    assert!(w.all[0].file.items.contains_key(&here) && !w.all[1].file.items.contains_key(&here));
}

/// What one gives to a new session has to be read there, so that one begins where it lies.
#[test]
fn a_new_session_with_something_begins_where_that_lies() {
    let mut w = World { app: App::here(2, 1), ..World::new(2) };
    w.rest();
    let (here, far) = (w.thread(0, "Here"), w.thread(1, "On the MacBook"));
    for front in [here, far] {
        w.app.desk.go(View::Thing(front));
        for it in [here, far] {
            assert!(w.app.desk.begins_beside(it, None), "{it} with {front} in front");
        }
    }
    // What the Nova there opened for itself is in no project.
    let (nova, page) = (w.all[1].make_nova(), ThingId(w.all[1].id()));
    let (site, now) = (Kind::Page { url: "https://example.org".into(), profile: Profile::Mine }, w.all[1].now);
    w.all[1].put(Thing::new(page, WorkspaceId(nova.0), site, "Example".into(), now));
    w.rest();
    assert_eq!(w.app.desk.project_of(page), None);
    assert!(w.app.desk.begins_beside(page, None), "it is there all the same");
    let (near, there) = (w.all[0].spaces()[0], w.all[1].spaces()[0]);
    assert!(!w.app.desk.begins_beside(far, Some(near)) && !w.app.desk.begins_beside(here, Some(there)));
}

/// The other computer was used last and its lid closes. A new tab still stood on it, and what one wrote there waited for it.
/// Since 194 a new one is where the person sits from the start, and only who chose the other one waits for it.
#[test]
fn a_new_tab_is_on_a_computer_that_is_on_and_goes_back_when_nothing_was_written() {
    // What the person does in the tab before the other one is away, what meanwhile, and where it is then and after.
    for (case, by_hand, meanwhile, then, after) in [
        ("empty", false, &[][..], 0, 0),
        ("with words", false, &["In the meantime"][..], 0, 0),
        ("emptied again", false, &["No", ""][..], 0, 0),
        ("chosen by hand", true, &[][..], 1, 1),
        ("chosen by hand, with words", true, &["When it is back"][..], 1, 1),
    ] {
        let mut w = World { app: App::here(2, 1), ..World::new(2) };
        w.all.iter_mut().for_each(|it| it.agents = agents());
        w.rest();
        let d = &mut w.app.desk;
        let last = d.new_tab(Strip::Agent);
        d.choose_computer(last, 1);
        d.typed(last, "Make it faster");
        d.send(last, None);
        w.rest();
        let d = &mut w.app.desk;
        let t = d.new_tab(Strip::Agent);
        assert_eq!(d.host_for(t), 0, "{case}: where one sits, not on the one that was used last");
        if by_hand {
            d.choose_computer(t, 1);
        }
        w.away(1);
        let d = &mut w.app.desk;
        assert_eq!(d.host_for(t), then, "{case}");
        assert_eq!(d.project_of(t).and_then(|it| d.host_of(it.0)).unwrap_or(0), then, "{case}: its project too");
        meanwhile.iter().for_each(|words| d.typed(t, words));
        assert_eq!(d.host_for(t), then, "{case}");
        w.rest();
        let d = &mut w.app.desk;
        assert_eq!(d.host_for(t), after, "{case}: it is back");
        assert_eq!(d.paper(t).text, meanwhile.last().copied().unwrap_or_default(), "{case}");
        // A line that is being made is not away yet.
        d.link("road-1");
        assert_eq!(d.host_for(t), after, "{case}: it connects");
    }
}

#[test]
fn remote_model_the_same_program_can_offer_different_models_and_efforts() {
    let mut w = two_catalogs();
    let mut other = agents().remove(0);
    other.models = other.models.split_off(3);
    w.all[1].agents = vec![other];
    w.app.desk.look_again();
    w.rest();
    let d = &mut w.app.desk;
    let t = d.new_tab(Strip::Agent);
    d.choose_model(t);
    d.take_model(2);
    d.take_effort(4);
    d.use_for_new();
    d.typed(t, "keep this draft");
    let local = d.pick_of(t).unwrap();
    d.choose_computer(t, 1);
    let there = d.pick_of(t).unwrap();
    assert_eq!(there.model.as_deref(), Some("claude-fable-5-1"));
    // What the first computer has is not there: each has a list of its own.
    assert_eq!(d.choosing().unwrap().all.len(), 2);
    assert_eq!(d.paper(t).text, "keep this draft");
    d.take_model(1);
    let remote = d.pick_of(t).unwrap();
    assert_eq!((remote.model.as_deref(), remote.effort.as_deref()), (Some("claude-haiku-5-5-20261001"), None));
    d.use_for_new();
    d.close_models();
    // Chosen for this chat, so it stays where the other computer has it too. A new one begins with that computer's own.
    d.choose_computer(t, 0);
    assert_eq!(d.pick_of(t), Some(remote.clone()));
    w.app.close_and_open(&mut w.all);
    w.rest();
    let d = &mut w.app.desk;
    for (host, pick) in [(1, remote), (0, local)] {
        let new = d.new_tab(Strip::Agent);
        d.choose_project(new, w.all[host].spaces()[0]);
        assert_eq!(d.pick_of(new), Some(pick));
    }
}

#[test]
fn remote_follow_up_plain_and_explicit_messages_survive_offline_replay_in_order() {
    for restart in [false, true] {
        let mut w = two_catalogs();
        let t = w.thread(1, "Shop");
        let old = w.app.desk.pick_of(t).unwrap();
        let chosen = Pick { model: Some("gpt-6-astra".into()), ..old.clone() };
        w.all[1].change(t, |it| it.kind = Kind::Thread { pick: Some(old.clone()) });
        w.rest();
        w.away(1);
        w.all[1].change(t, |it| it.kind = Kind::Thread { pick: Some(chosen.clone()) });
        let d = &mut w.app.desk;
        assert_eq!(d.pick_of(t), Some(old.clone()), "the client has not heard the change");
        d.typed(t, "plain");
        d.send(t, Some(How::Next));
        d.go_on(t, "continue");
        // Choosing the exact model still shown in this window is a real choice too.
        d.choose_model(t);
        let at = d.choosing().unwrap().chosen.unwrap();
        d.take_model(at);
        d.close_models();
        assert_eq!(d.pick_of(t), Some(old.clone()));
        d.typed(t, "explicit");
        d.send(t, Some(How::Now));
        d.typed(t, "plain again");
        d.send(t, None);
        w.act();
        assert!(!w.all[1].file.items.contains_key(&t));
        if restart {
            w.app.close_and_open(&mut w.all)
        }
        w.rest();
        let sent: Vec<_> = w
            .app
            .ups
            .iter()
            .filter_map(|up| match up {
                Up::Do(Do { act: Act::Say { thing, text, pick, .. }, .. }) if *thing == t => {
                    Some((text.as_str(), pick.clone()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            sent,
            [("plain", None), ("continue", None), ("explicit", Some(old)), ("plain again", None)],
            "restart {restart}"
        );
        assert_eq!(w.all[1].file.items[&t].len(), 4);
        assert!(!w.all[0].file.items.contains_key(&t));
    }
}

#[test]
fn remote_follow_up_a_first_message_and_an_explicit_override_still_choose_a_model() {
    let mut w = two_catalogs();
    let t = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_computer(t, 1);
    let first = w.app.desk.pick_of(t).unwrap();
    w.app.desk.typed(t, "first");
    w.app.desk.send(t, None);
    w.rest();
    let next = Pick { model: Some("gpt-6-astra".into()), ..first.clone() };
    w.app.desk.pick(t, next.clone());
    w.app.desk.typed(t, "next");
    w.app.desk.send(t, Some(How::Next));
    w.rest();
    let picks: Vec<_> = w.all[1].file.items[&t]
        .iter()
        .filter_map(|it| match &it.body {
            Body::Said(said) => Some(said.pick.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(picks, [Some(first), Some(next)]);
}

#[test]
fn remote_follow_up_a_draft_choice_does_not_rewrite_a_queued_message() {
    let mut w = two_catalogs();
    let t = w.thread(1, "Shop");
    let old = w.app.desk.pick_of(t).unwrap();
    w.all[1].change(t, |it| it.kind = Kind::Thread { pick: Some(old.clone()) });
    w.rest();
    w.away(1);
    let d = &mut w.app.desk;
    d.typed(t, "queued");
    d.send(t, None);
    d.typed(t, "draft");
    d.choose_model(t);
    let at = d.choosing().unwrap().all.iter().position(|m| m.id.as_deref() == Some("gpt-6-astra")).unwrap();
    d.take_model(at);
    d.close_models();
    w.rest();
    assert_eq!(w.app.desk.pick_of(t).unwrap().model.as_deref(), Some("gpt-6-astra"));
    assert_eq!(w.app.desk.paper(t).text, "draft");
    let Body::Said(said) = &w.all[1].file.items[&t][0].body else { panic!() };
    assert_eq!((&*said.text, &said.pick), ("queued", &None));
}

#[test]
fn remote_model_a_refusal_keeps_the_model_and_the_next_press_corrects_it() {
    let mut w = two_catalogs();
    let t = w.thread(1, "Pay");
    let old = w.app.desk.pick_of(t).unwrap();
    w.all[1].change(t, |it| it.kind = Kind::Thread { pick: Some(old.clone()) });
    w.rest();
    let chosen = Pick { model: Some("gpt-6-astra".into()), ..old.clone() };
    w.app.desk.pick(t, chosen.clone());
    w.app.desk.typed(t, "Please refuse this");
    w.app.desk.send(t, None);
    w.rest();
    assert_eq!(w.app.desk.pick_of(t), Some(chosen));
    let id = w.app.desk.row(t, 0).unwrap().id.item;
    w.app.desk.pick(t, old.clone());
    w.app.desk.send_again(t, id);
    w.act();
    assert!(
        w.app
            .ups
            .iter()
            .rev()
            .find_map(|up| match up {
                Up::Do(Do { act: Act::Say { item, pick, .. }, .. }) if *item == id => Some(pick.as_ref() == Some(&old)),
                _ => None,
            })
            .unwrap()
    );
}
/// Both are there and signed in; the first one can be slow to say so.
fn slow_first(slow: bool) -> Vec<AgentInfo> {
    let mut all = agents();
    all.iter_mut().for_each(|it| (it.version, it.says_who) = (Some("1.0".into()), true));
    if slow {
        (all[0].signed_in, all[0].models, all[0].label) = (None, vec![], "claude".into());
    }
    all
}

fn first_of_all(w: &mut World, all: Vec<AgentInfo>) -> ThingId {
    w.all[0].agents = all;
    w.app.disk.clear();
    w.app.die();
    w.rest();
    let new = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.typed(new, "at once");
    new
}

/// Who a message was sent to, once it has left the window.
fn went_to(w: &World, thing: ThingId) -> Option<String> {
    let Body::Said(said) = &w.all[0].file.items.get(&thing)?.first()?.body else { panic!() };
    said.pick.clone().map(|it| it.agent)
}

/// Claude Code needed more than 15 s on a full computer, and two messages went to an account that nobody chose.
#[test]
fn a_message_waits_for_the_first_agent_and_goes_to_no_other_that_was_quicker() {
    let mut w = World::new(1);
    let t = first_of_all(&mut w, slow_first(true));
    assert!(w.app.desk.pick_of(t).is_none() && w.app.desk.looks_for_agents(t), "{:?}", w.app.desk.pick_of(t));
    w.app.desk.send(t, None);
    w.rest();
    assert_eq!((went_to(&w, t), said(&w.rows(t)[0]).0), (None, "at once".into()), "it waits in line");
    w.all[0].agents = slow_first(false);
    w.app.desk.look_again();
    w.rest();
    assert_eq!(went_to(&w, t).as_deref(), Some("claude"));
    assert_eq!(w.all[0].file.items[&t].len(), 1);
}

/// The first message of a new Nova, and the first agent says nothing for ten seconds. Then the person is asked.
fn asked_who(all: Vec<AgentInfo>) -> (World, ThingId) {
    let mut w = World::new(1);
    let t = first_of_all(&mut w, all);
    w.app.desk.send(t, None);
    w.app.now += 9_000;
    w.rest();
    assert_eq!((w.app.desk.asks_who(), w.app.desk.looks_for_agents(t)), (None, true));
    w.app.now += 1_000;
    w.rest();
    assert_eq!((w.app.desk.asks_who(), w.app.desk.looks_for_agents(t)), (Some(t), false));
    w.app.desk.choose_model(t);
    let line = "Claude Code isn't responding. Choose another agent.";
    assert_eq!(w.app.desk.choosing().unwrap().asks.as_deref(), Some(line));
    w.app.now += 600_000;
    w.rest();
    assert_eq!((went_to(&w, t), said(&w.rows(t)[0]).0), (None, "at once".into()), "nobody chose, so nobody has it");
    (w, t)
}

fn press_model(w: &mut World, agent: &str) {
    let at = w.app.desk.choosing().unwrap().all.iter().position(|m| m.agent == agent).unwrap();
    w.app.desk.take_model(at);
    w.rest();
}

#[test]
fn when_the_first_agent_never_answers_the_message_goes_to_the_one_the_person_presses() {
    let (mut w, t) = asked_who(slow_first(true));
    press_model(&mut w, "codex");
    let pick = w.app.desk.pick_of(t).unwrap();
    assert_eq!((went_to(&w, t).as_deref(), pick.effort.as_deref()), (Some("codex"), Some("high")), "in the middle");
    assert_eq!(w.app.desk.asks_who(), None);
    // The other one has said it now, but a message has gone, and only the person changes who answers.
    w.all[0].agents = slow_first(false);
    w.app.desk.look_again();
    w.rest();
    assert_eq!(w.all[0].file.items[&t].len(), 1, "once");
    let next = w.app.desk.new_tab(Strip::Agent);
    assert_eq!([t, next].map(|it| w.app.desk.pick_of(it).unwrap().agent), ["codex", "codex"]);
    w.app.close_and_open(&mut w.all);
    w.rest();
    let later = w.app.desk.new_tab(Strip::Agent);
    assert_eq!(w.app.desk.pick_of(later).unwrap().agent, "codex", "also tomorrow");
}

/// The seven that Nova runs, each with two models.
fn all_seven() -> Vec<AgentInfo> {
    let one = |(name, label): (&str, &str)| {
        let mut it = agents().remove(0);
        (it.name, it.label, it.listed) = (name.into(), label.into(), Listed::Program);
        it.can.own_first = name == "claude";
        it.models.truncate(2);
        for (at, model) in it.models.iter_mut().enumerate() {
            (model.id, model.label) = (format!("{name}-{at}"), format!("{label} {at}"));
        }
        it
    };
    [
        ("claude", "Claude Code"),
        ("codex", "Codex"),
        ("antigravity", "Antigravity"),
        ("grok", "Grok Build"),
        ("omp", "OMP"),
        ("devin", "Devin"),
        ("opencode", "OpenCode"),
    ]
    .map(one)
    .into()
}

fn with_seven() -> World {
    let mut w = World::new(1);
    w.all[0].agents = all_seven();
    w.app = App::here(1, 0);
    w.rest();
    w
}

fn chooses(w: &mut World, thing: ThingId, agent: &str, at: usize) -> Pick {
    let d = &mut w.app.desk;
    d.choose_model(thing);
    let id = format!("{agent}-{at}");
    let i = d.choosing().unwrap().all.iter().position(|it| it.id.as_deref() == Some(&*id)).unwrap();
    d.take_model(i);
    d.close_models();
    d.pick_of(thing).unwrap()
}

fn begins_a_chat(w: &mut World) -> (ThingId, Pick) {
    let new = w.app.desk.new_tab(Strip::Agent);
    (new, w.app.desk.pick_of(new).unwrap())
}

#[test]
fn a_model_chosen_in_a_chat_is_for_that_chat_and_a_new_one_begins_with_my_own() {
    for agent in all_seven().iter().map(|it| &*it.name) {
        for sends in [false, true] {
            let mut w = with_seven();
            w.app.desk.begin_with(0, "claude");
            let (chat, own) = begins_a_chat(&mut w);
            let other = chooses(&mut w, chat, agent, 1);
            assert_ne!(own, other);
            // An empty tab goes when another one is opened.
            w.app.desk.typed(chat, "Hello");
            assert_eq!(begins_a_chat(&mut w).1, own, "{agent}: chosen in another chat");
            if sends {
                w.app.desk.send(chat, None);
                w.rest();
                assert_eq!(went_to(&w, chat).as_deref(), Some(agent));
            }
            assert_eq!(w.app.desk.pick_of(chat), Some(other.clone()), "{agent}: that chat has what I chose there");
            assert_eq!(begins_a_chat(&mut w).1, own, "{agent}: sent: {sends}");
            w.app.close_and_open(&mut w.all);
            w.rest();
            assert_eq!(begins_a_chat(&mut w).1, own, "{agent}: also tomorrow");
        }
    }
}

/// The tab that stays when its session begins behind it is a new chat, too.
#[test]
fn the_new_tab_that_stays_begins_with_my_own_model_too() {
    let mut w = with_seven();
    w.app.desk.begin_with(0, "claude");
    let (chat, own) = begins_a_chat(&mut w);
    chooses(&mut w, chat, "codex", 1);
    w.app.desk.typed(chat, "Hello");
    w.app.desk.begins_behind(chat, true);
    w.app.desk.send(chat, None);
    let View::New(next) = w.app.desk.front() else { panic!("{:?}", w.app.desk.front()) };
    assert_ne!(next, chat);
    assert_eq!(w.app.desk.pick_of(next), Some(own));
}

#[test]
fn one_press_in_the_open_list_makes_it_my_own_for_new_chats() {
    let mut w = with_seven();
    w.app.desk.begin_with(0, "claude");
    for agent in all_seven().iter().map(|it| &*it.name) {
        let (chat, _) = begins_a_chat(&mut w);
        let own = chooses(&mut w, chat, agent, 1);
        let d = &mut w.app.desk;
        d.choose_model(chat);
        assert_eq!(d.for_new().as_ref(), Some(&own), "{agent}");
        d.use_for_new();
        assert_eq!(d.for_new(), None, "{agent}: it is");
        assert_eq!(begins_a_chat(&mut w).1, own);
        // The effort is part of it.
        let d = &mut w.app.desk;
        d.choose_model(chat);
        d.take_effort(0);
        assert_eq!(d.for_new().unwrap().effort.as_deref(), Some("low"));
        d.close_models();
        assert_eq!(d.for_new(), None);
        let named = w.app.desk.pick_name(chat, &own);
        let row = w.app.desk.setting("begins-with").unwrap();
        assert_eq!(row.now, format!("{} {}", named.0, own.effort.clone().unwrap()), "the settings show the same");
        w.app.close_and_open(&mut w.all);
        w.rest();
        assert_eq!(begins_a_chat(&mut w).1, own, "{agent}: also tomorrow");
    }
}

/// Nobody said yet which one is theirs: the one that has the first message is, and not one that was only tried.
#[test]
fn the_first_message_on_a_computer_says_which_model_is_mine() {
    let mut w = with_seven();
    let (chat, _) = begins_a_chat(&mut w);
    chooses(&mut w, chat, "grok", 0);
    let own = chooses(&mut w, chat, "codex", 1);
    w.app.desk.typed(chat, "Hello");
    w.app.desk.send(chat, None);
    w.rest();
    let (next, begins) = begins_a_chat(&mut w);
    assert_eq!(begins, own);
    chooses(&mut w, next, "devin", 0);
    w.app.desk.typed(next, "Hello");
    w.app.desk.send(next, None);
    w.rest();
    assert_eq!(begins_a_chat(&mut w).1, own, "only the first one");
}

#[test]
fn my_own_model_that_cannot_answer_now_says_so_in_a_new_chat_and_stays_mine() {
    for (agent, label) in all_seven().iter().map(|it| (&*it.name, &*it.label)) {
        let says = |w: &mut World| {
            let (chat, pick) = begins_a_chat(w);
            assert_eq!(pick.agent, agent);
            w.app.desk.wrong(chat).map(|it| (it.says, it.press))
        };
        let mut w = with_seven();
        w.app.desk.begin_with(0, agent);
        assert_eq!(says(&mut w), None);
        // Its plan is used up. The hour is that of the plan.
        let now = w.app.desk.now();
        let used = |percent| Used {
            agent: agent.into(),
            at: now,
            spans: vec![Span { minutes: Some(300), model: String::new(), percent, until: Some(now + 3_600_000) }],
            ..Used::default()
        };
        w.app.desk.hear(HERE, Down::Plans(vec![used(99)]));
        assert_eq!(says(&mut w), None, "{agent}: there is something left");
        w.app.desk.hear(HERE, Down::Plans(vec![used(100)]));
        let (line, press) = says(&mut w).unwrap_or_else(|| panic!("{agent}: nothing says it"));
        assert!(line.starts_with(&format!("{label} limit reached until ")), "{line}");
        assert_eq!(press, "Choose another");
        w.app.now += 3_600_000;
        w.rest();
        assert_eq!(says(&mut w), None, "{agent}: the hour has come");
        for gone in [false, true] {
            let all = &mut w.all[0].agents;
            let at = all.iter().position(|it| it.name == agent).unwrap();
            if gone {
                drop(all.remove(at))
            } else {
                all[at].signed_in = Some(false)
            }
            w.app.desk.look_again();
            w.rest();
            let (line, _) = says(&mut w).unwrap_or_else(|| panic!("{agent}: nothing says it, gone: {gone}"));
            let why = if gone { "isn't installed on" } else { "isn't signed in" };
            let empty = format!("{label} needs an account or model");
            assert!(line.starts_with(&format!("{label} {why}")) || line == empty, "{line}");
        }
    }
}

/// A chat that has its first answer, or an empty tab with a word in the box.
fn chat_with(w: &mut World, begun: bool) -> ThingId {
    let chat = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.typed(chat, "Hello");
    if begun {
        w.app.desk.send(chat, None);
        w.rest();
        assert!(w.app.desk.thing(chat).is_some());
    }
    chat
}

/// What was chosen in this chat is drawn at once, stands in no other one, and is so after a restart.
fn only_there(w: &mut World, chat: ThingId, chosen: &Pick, own: &Pick, how: &str) {
    w.act();
    let shows = &w.app.shows;
    assert!(shows.contains(&Show::Box(chat)) || shows.contains(&Show::Thing(chat)), "{how}: not drawn: {shows:?}");
    w.rest();
    for tomorrow in [false, true] {
        if tomorrow {
            w.app.close_and_open(&mut w.all);
            w.rest();
        }
        assert_eq!(w.app.desk.pick_of(chat).as_ref(), Some(chosen), "{how}: this chat, tomorrow: {tomorrow}");
        assert_eq!(begins_a_chat(w).1, *own, "{how}: a new one, tomorrow: {tomorrow}");
    }
}

fn of(agent: &str, at: usize, effort: &str) -> Pick {
    Pick { agent: agent.into(), model: Some(format!("{agent}-{at}")), effort: Some(effort.into()) }
}

/// Each way to say who answers in a chat, with each agent, before its first message and after it: the program, the model and
/// how long it thinks.
#[test]
fn whatever_way_a_model_is_chosen_in_a_chat_it_is_for_that_chat() {
    let list = |w: &mut World, chat: ThingId, agent: &str| {
        chooses(w, chat, agent, 1);
        w.app.desk.choose_model(chat);
        w.app.desk.take_effort(0);
        w.app.desk.close_models();
    };
    let keys = |w: &mut World, chat: ThingId, agent: &str| {
        let d = &mut w.app.desk;
        d.choose_model(chat);
        d.find_model(
            &d.choosing().unwrap().all.iter().find(|it| it.id == of(agent, 1, "").model).unwrap().name.clone(),
        );
        d.move_model(Move::Enter);
        d.choose_model(chat);
        (0..5).for_each(|_| _ = d.move_model(Move::Left));
        d.close_models();
    };
    let told = |w: &mut World, chat: ThingId, agent: &str| {
        let (ok, says) = w.nova_does(Deed::Model, Some(chat), None, &format!("{agent}-1 low"));
        assert!(ok, "{says}");
    };
    type Way<'a> = &'a dyn Fn(&mut World, ThingId, &str);
    let ways: [(&str, Way); 3] = [("the list", &list), ("the keys", &keys), ("a command", &told)];
    for agent in all_seven().iter().map(|it| &*it.name) {
        for (name, chooses) in ways {
            for begun in [false, true] {
                let mut w = with_seven();
                w.app.desk.begin_with(0, "claude");
                let own = begins_a_chat(&mut w).1;
                let (chat, other) = (chat_with(&mut w, begun), chat_with(&mut w, true));
                w.app.shows.clear();
                chooses(&mut w, chat, agent);
                let how = format!("{agent}, {name}, begun: {begun}");
                only_there(&mut w, chat, &of(agent, 1, "low"), &own, &how);
                assert_eq!(w.app.desk.pick_of(other).as_ref(), Some(&own), "{how}: another chat");
            }
        }
    }
}

/// "Use ..." over the box of a chat whose model its maker took away. New chats begin with my own one until I say another.
#[test]
fn the_one_that_comes_after_a_retired_model_is_for_that_chat() {
    for agent in all_seven().iter().map(|it| &*it.name) {
        for begun in [false, true] {
            let mut w = with_seven();
            w.app.desk.begin_with(0, agent);
            let own = begins_a_chat(&mut w).1;
            assert_eq!(own, of(agent, 0, "high"));
            let chat = chat_with(&mut w, begun);
            let at = w.app.now - 1;
            let it = w.all[0].agents.iter_mut().find(|it| it.name == agent).unwrap();
            let gone = it.models.remove(0);
            it.retires = vec![Retires { model: gone.id, label: gone.label, at, then: format!("{agent}-1") }];
            w.app.desk.look_again();
            w.rest();
            let next = w.app.desk.retired(chat).unwrap_or_else(|| panic!("{agent}: nothing says it")).2;
            w.app.shows.clear();
            w.app.desk.pick(chat, next);
            only_there(&mut w, chat, &of(agent, 1, "high"), &own, &format!("{agent}, begun: {begun}"));
            assert_eq!(w.app.desk.retired(chat), None);
            let new = begins_a_chat(&mut w).0;
            assert!(w.app.desk.retired(new).is_some(), "{agent}: a new one says it, too");
            assert_eq!(w.app.desk.wrong(new), None, "{agent}: once");
        }
    }
}

/// Nobody says when it went or what comes after it. The box does not leave that to the first message.
#[test]
fn my_own_model_that_its_program_has_no_more_is_said_in_a_new_chat() {
    for (agent, label) in all_seven().iter().map(|it| (&*it.name, &*it.label)) {
        let mut w = with_seven();
        w.app.desk.begin_with(0, agent);
        let own = begins_a_chat(&mut w).1;
        w.all[0].agents.iter_mut().find(|it| it.name == agent).unwrap().models.remove(0);
        w.app.desk.look_again();
        w.rest();
        let (new, pick) = begins_a_chat(&mut w);
        assert_eq!(pick, own, "{agent}: no other one in silence");
        let wrong = w.app.desk.wrong(new).unwrap_or_else(|| panic!("{agent}: nothing says it"));
        // Without a list that has it only its id is left: "claude-0" is "0". That it is gone for good nobody said.
        let says = wrong.says.strip_prefix(&format!("{label} doesn't offer "));
        assert!(says.is_some_and(|it| it.ends_with(" right now")), "{}", wrong.says);
        assert_eq!(wrong.press, "Choose another");
        chooses(&mut w, new, agent, 1);
        assert_eq!(w.app.desk.wrong(new), None);
    }
}

/// Of the second reader. Claude Code lists "default" only as long as no other line is the same model (`models` in claude.rs),
/// and takes that word always. It was mine, then the program got a line of its own for it: nothing went away.
#[test]
fn reader_my_default_model_is_still_offered_when_it_gets_a_line_of_its_own() {
    let mut w = with_seven();
    let model = |id: &str, label: &str, is: &str| nova_model::ModelInfo {
        id: id.into(),
        label: label.into(),
        efforts: vec!["low".into(), "high".into()],
        usual: None,
        is: Some(is.into()),
    };
    let sonnet = || model("sonnet", "Sonnet 5.6", "claude-sonnet-5-6");
    w.all[0].agents[0].models = vec![model("default", "Default", "claude-opus-5-6"), sonnet()];
    w.app.desk.look_again();
    w.rest();
    w.app.desk.begin_with(0, "claude");
    assert_eq!(begins_a_chat(&mut w).1.model.as_deref(), Some("default"));
    w.all[0].agents[0].models = vec![model("opus", "Opus 5.6", "claude-opus-5-6"), sonnet()];
    w.app.desk.look_again();
    w.rest();
    let (new, _) = begins_a_chat(&mut w);
    assert_eq!(w.app.desk.wrong(new).map(|it| it.says), None);
}

/// Of the second reader, to the question of the lead: a list without my model says a line, and the message goes all the same,
/// with my model.
#[test]
fn reader_a_model_that_is_not_in_the_list_holds_no_message_back() {
    for agent in all_seven().iter().map(|it| &*it.name) {
        let mut w = with_seven();
        w.app.desk.begin_with(0, agent);
        let own = begins_a_chat(&mut w).1;
        w.all[0].agents.iter_mut().find(|it| it.name == agent).unwrap().models.remove(0);
        w.app.desk.look_again();
        w.rest();
        let chat = w.app.desk.new_tab(Strip::Agent);
        assert!(w.app.desk.wrong(chat).is_some());
        w.app.desk.typed(chat, "Hello");
        w.app.desk.send(chat, None);
        w.rest();
        assert!(w.app.desk.thing(chat).is_some(), "{agent}: it never went");
        assert_eq!(w.app.desk.pick_of(chat), Some(own), "{agent}");
        assert_eq!(w.app.desk.wrong(chat), None, "{agent}");
    }
}

/// Of the second reader. A look that came back with no list at all, or an older engine without one, says nothing.
#[test]
fn reader_no_list_at_all_says_nothing_about_my_model() {
    let mut w = with_seven();
    w.app.desk.begin_with(0, "opencode");
    w.all[0].agents.iter_mut().for_each(|it| it.models.clear());
    w.app.desk.look_again();
    w.rest();
    let (new, _) = begins_a_chat(&mut w);
    assert_eq!(w.app.desk.wrong(new), None);
}

/// "default" is the word for "without a choice", so it is always there. Its program lists it only as long as no other line is
/// the same model. Claude Code puts what it takes by itself first: that line is the one of whoever has "default". What the
/// others take is not known, so no line is called the chosen one.
#[test]
fn whoever_has_the_default_has_the_line_of_that_same_model() {
    for it in all_seven() {
        let agent = &*it.name;
        let claude = agent == "claude";
        let mut w = with_seven();
        let model = |id: &str, label: &str| nova_model::ModelInfo {
            id: id.into(),
            label: label.into(),
            efforts: vec!["low".into(), "medium".into(), "high".into()],
            usual: None,
            is: None,
        };
        let lists = |w: &mut World, first: nova_model::ModelInfo| {
            let it = w.all[0].agents.iter_mut().find(|it| it.name == agent).unwrap();
            it.models = vec![first, model("other", "Other 1")];
            w.app.desk.look_again();
            w.rest();
        };
        lists(&mut w, model("default", "Default"));
        w.app.desk.begin_with(0, agent);
        let begun = chat_with(&mut w, true);
        let own = begins_a_chat(&mut w).1;
        assert_eq!(own.model.as_deref(), Some("default"));
        lists(&mut w, model("best", "Best 2"));
        for tomorrow in [false, true] {
            if tomorrow {
                w.app.close_and_open(&mut w.all);
                w.rest();
            }
            let new = begins_a_chat(&mut w).0;
            for chat in [new, begun] {
                let d = &mut w.app.desk;
                assert_eq!(d.wrong(chat), None, "{agent}, tomorrow: {tomorrow}");
                let name = if claude { "Best 2" } else { &*it.label };
                assert_eq!(d.pick_words(chat), (name.into(), "Medium".into()), "{agent}, tomorrow: {tomorrow}");
                d.choose_model(chat);
                let c = d.choosing().unwrap();
                let line = c.chosen.map(|i| (&*c.all[i].agent, &*c.all[i].name));
                assert_eq!(line, claude.then_some((agent, "Best 2")));
                assert!(!claude || c.efforts()[c.effort] == "medium");
                assert_eq!(d.for_new(), None, "{agent}: new chats begin with it already");
                d.close_models();
                assert_eq!(d.pick_of(chat).as_ref(), Some(&own), "{agent}: to look changes nothing");
            }
        }
    }
}

/// Grok Build has a line "default", which it calls "Auto". Without that, "low" chooses no model that nobody named.
#[test]
fn only_an_effort_names_no_model_where_it_is_not_known() {
    let mut w = with_seven();
    let model = |id: &str| third_model(id, id, &["low", "high"]);
    third_lists(&mut w, "grok", vec![model("default"), model("dear")]);
    w.app.desk.begin_with(0, "grok");
    third_lists(&mut w, "grok", vec![model("dear"), model("dearest")]);
    let chat = chat_with(&mut w, true);
    let was = w.app.desk.pick_words(chat);
    let (ok, says) = w.nova_does(Deed::Model, Some(chat), None, "low");
    let pick = w.app.desk.pick_of(chat).unwrap();
    assert!(ok && w.app.desk.pick_words(chat) == (was.0, "Low".into()), "{says}: {pick:?}");
    assert_eq!((pick.model.as_deref(), pick.effort.as_deref()), (Some("default"), Some("low")));
}

/// Whoever has no effort in their model and turns one has another than that of their own.
#[test]
fn an_effort_that_my_own_model_does_not_say_can_be_made_mine() {
    let mut w = with_seven();
    third_lists(&mut w, "claude", vec![third_model("opus", "Opus 5.6", &[])]);
    w.app.desk.begin_with(0, "claude");
    third_lists(&mut w, "claude", vec![third_model("opus", "Opus 5.6", &["low", "medium", "high"])]);
    let (new, _) = begins_a_chat(&mut w);
    let d = &mut w.app.desk;
    d.choose_model(new);
    assert_eq!(d.for_new(), None);
    d.take_effort(2);
    assert_eq!(d.for_new().and_then(|it| it.effort).as_deref(), Some("high"));
}

fn third_model(id: &str, label: &str, efforts: &[&str]) -> nova_model::ModelInfo {
    let efforts = efforts.iter().map(|it| (*it).to_owned()).collect();
    nova_model::ModelInfo { id: id.into(), label: label.into(), efforts, usual: None, is: None }
}

fn third_lists(w: &mut World, agent: &str, models: Vec<nova_model::ModelInfo>) {
    let it = w.all[0].agents.iter_mut().find(|it| it.name == agent).unwrap();
    it.models = models;
    w.app.desk.look_again();
    w.rest();
}

fn third_full(w: &mut World, agent: &str, model: &str) {
    let now = w.app.desk.now();
    let spans = vec![Span { minutes: Some(300), model: model.into(), percent: 100, until: Some(now + 3_600_000) }];
    w.app.desk.hear(HERE, Down::Plans(vec![Used { agent: agent.into(), at: now, spans, ..Used::default() }]));
}

/// Of the third reader. Antigravity counts in groups, "Claude and GPT" (`antigravity` in limits.rs).
#[test]
fn reader3_a_group_that_is_used_up_is_said_for_each_model_in_it() {
    let mut w = with_seven();
    third_lists(&mut w, "antigravity", vec![third_model("claude-neon-7", "Claude Neon 7", &["low", "high"])]);
    w.app.desk.begin_with(0, "antigravity");
    third_full(&mut w, "antigravity", "Claude and GPT");
    let (new, _) = begins_a_chat(&mut w);
    let says = w.app.desk.wrong(new).map(|it| it.says);
    assert!(says.as_ref().is_some_and(|it| it.contains("limit reached until")), "{says:?}");
}

/// Of the third reader. Whoever has "default" has the first line of the list, also where that model alone is used up.
#[test]
fn reader3_default_is_at_the_limit_of_the_model_that_it_is() {
    let mut w = with_seven();
    let (low, sonnet) = (["low", "high"], || third_model("sonnet", "Sonnet 5.6", &["low", "high"]));
    third_lists(&mut w, "claude", vec![third_model("default", "Default", &low), sonnet()]);
    w.app.desk.begin_with(0, "claude");
    third_lists(&mut w, "claude", vec![third_model("opus", "Opus 5.6", &low), sonnet()]);
    third_full(&mut w, "claude", "Opus");
    let (new, pick) = begins_a_chat(&mut w);
    assert_eq!((pick.model.as_deref(), &*w.app.desk.pick_words(new).0), (Some("default"), "Opus 5.6"));
    let says = w.app.desk.wrong(new).map(|it| it.says);
    assert!(says.as_ref().is_some_and(|it| it.contains("limit reached until")), "{says:?}");
}

/// Of the third reader. "Think low" is about the model that the box names.
#[test]
fn reader3_only_an_effort_keeps_the_model_of_whoever_has_the_default() {
    let mut w = with_seven();
    let sonnet = || third_model("sonnet", "Sonnet 5.6", &["low", "high"]);
    third_lists(&mut w, "claude", vec![third_model("default", "Default (recommended)", &["low", "high"]), sonnet()]);
    w.app.desk.begin_with(0, "claude");
    third_lists(&mut w, "claude", vec![third_model("opus[1m]", "Opus 5.6 (1M context)", &["low", "high"]), sonnet()]);
    let chat = chat_with(&mut w, true);
    let was = w.app.desk.pick_words(chat);
    let (ok, says) = w.nova_does(Deed::Model, Some(chat), None, "low");
    let is = w.app.desk.pick_words(chat);
    assert!(ok && is == (was.0.clone(), "Low".into()), "it was {was:?}, and is {is:?}: {says}");
    // And in the settings, where it is no model that went away.
    assert!(w.app.desk.set("begins-with", "low"));
    assert_eq!(w.app.desk.new_sessions_begin_with(), Some((was.0.clone(), "Low".into())));
    let new = begins_a_chat(&mut w).0;
    assert_eq!(w.app.desk.pick_words(new), (was.0, "Low".into()));
}

/// Of the third reader. The list opens with an effort that the box does not say, and offers the person's own as another one.
#[test]
fn reader3_the_effort_in_the_open_list_is_that_of_the_box() {
    let mut w = with_seven();
    let sonnet = || third_model("sonnet", "Sonnet 5.6", &["low", "medium", "high"]);
    third_lists(&mut w, "claude", vec![third_model("default", "Default", &[]), sonnet()]);
    w.app.desk.begin_with(0, "claude");
    third_lists(&mut w, "claude", vec![third_model("opus", "Opus 5.6", &["low", "medium", "high"]), sonnet()]);
    let (new, _) = begins_a_chat(&mut w);
    let says = w.app.desk.pick_words(new);
    let d = &mut w.app.desk;
    d.choose_model(new);
    let c = d.choosing().unwrap();
    let opens = c.efforts().get(c.effort).cloned();
    assert_eq!(d.for_new(), None, "new chats begin with it. The box: {says:?}, the list: {opens:?}");
}

/// Of the third reader. Another sign-in has the same model without the long memory. The line must not deny what the list shows.
#[test]
fn reader3_the_line_never_denies_a_model_that_stands_in_the_list() {
    let mut w = with_seven();
    let sonnet = || third_model("sonnet", "Sonnet 5.6", &["low", "high"]);
    third_lists(&mut w, "claude", vec![third_model("opus[1m]", "Opus 5.6 (1M context)", &["low", "high"]), sonnet()]);
    w.app.desk.begin_with(0, "claude");
    third_lists(&mut w, "claude", vec![third_model("opus", "Opus 5.6", &["low", "high"]), sonnet()]);
    let (new, _) = begins_a_chat(&mut w);
    let (says, box_) = (w.app.desk.wrong(new).map(|it| it.says), w.app.desk.pick_words(new));
    w.app.desk.choose_model(new);
    let lists: Vec<_> = w.app.desk.choosing().unwrap().all.iter().take(2).map(|it| it.name.clone()).collect();
    assert_ne!(says.as_deref(), Some("Claude Code does not list Opus now"), "the box: {box_:?}, the list: {lists:?}");
}

/// "No longer offers" is only for what its maker retired, here without one that comes after it.
#[test]
fn a_model_that_its_maker_retired_is_no_longer_offered() {
    for (agent, label) in all_seven().iter().map(|it| (&*it.name, &*it.label)) {
        let mut w = with_seven();
        w.app.desk.begin_with(0, agent);
        let at = w.app.now - 1;
        let it = w.all[0].agents.iter_mut().find(|it| it.name == agent).unwrap();
        let gone = it.models.remove(0);
        it.retires = vec![Retires { model: gone.id, label: gone.label, at, then: String::new() }];
        // The maker says it for every project, so it does not matter whose list this is.
        it.listed = Listed::Unknown;
        w.app.desk.look_again();
        w.rest();
        let new = begins_a_chat(&mut w).0;
        let says = w.app.desk.wrong(new).unwrap().says;
        assert!(says.starts_with(&format!("{label} no longer offers ")), "{says}");
    }
}

/// Some name their models only in a talk, and in another project they can name others. Such a list says nothing here.
#[test]
fn a_list_of_another_project_says_nothing_about_my_model() {
    for agent in all_seven().iter().map(|it| &*it.name) {
        let mut w = with_seven();
        w.app.desk.begin_with(0, agent);
        let project = w.all[0].spaces()[0];
        let mut says = |listed| {
            let it = w.all[0].agents.iter_mut().find(|it| it.name == agent).unwrap();
            it.models.retain(|it| !it.id.ends_with("-0"));
            it.listed = listed;
            w.app.desk.look_again();
            w.rest();
            let new = begins_a_chat(&mut w).0;
            w.app.desk.choose_project(new, project);
            w.app.desk.wrong(new).is_some()
        };
        let all = [Listed::Unknown, Listed::In(WorkspaceId::new()), Listed::In(project), Listed::Program];
        assert_eq!(all.map(&mut says), [false, false, true, true], "{agent}");
    }
}

/// The settings say it for new chats, with its model and how long it thinks. A chat that has one keeps it.
#[test]
fn what_i_choose_in_the_settings_is_for_new_chats_and_leaves_the_others() {
    for agent in all_seven().iter().map(|it| &*it.name) {
        let mut w = with_seven();
        w.app.desk.begin_with(0, "codex");
        let was = begins_a_chat(&mut w).1;
        let (begun, chosen) = (chat_with(&mut w, true), chat_with(&mut w, false));
        let there = chooses(&mut w, chosen, "grok", 1);
        w.app.shows.clear();
        assert!(w.app.desk.set("begins-with", &format!("{agent}-1 low")));
        w.act();
        assert!([Show::Tabs, Show::Control].iter().all(|it| w.app.shows.contains(it)), "{agent}: not drawn");
        for tomorrow in [false, true] {
            if tomorrow {
                w.app.close_and_open(&mut w.all);
                w.rest();
            }
            assert_eq!(begins_a_chat(&mut w).1, of(agent, 1, "low"), "{agent}, tomorrow: {tomorrow}");
            assert_eq!(w.app.desk.pick_of(begun).as_ref(), Some(&was), "{agent}, tomorrow: {tomorrow}");
            assert_eq!(w.app.desk.pick_of(chosen).as_ref(), Some(&there), "{agent}, tomorrow: {tomorrow}");
        }
        // Only the program: then with what it begins with by itself.
        w.app.desk.begin_with(0, agent);
        assert_eq!(begins_a_chat(&mut w).1, of(agent, 0, "high"));
    }
}

/// What one takes in the list that the settings open, which is the list of the box.
fn takes_for_new(d: &mut Desk, agent: &str, n: usize, step: usize) {
    d.choose_model_for_new();
    let is = |it: &nova_desk::Model| it.id == of(agent, n, "").model;
    let at = d.choosing().unwrap().all.iter().position(is).unwrap();
    d.take_model(at);
    d.take_effort(step);
    d.close_models();
}

/// 59: "It should be literally the exact same one that should persist for when you choose a model that new chats start with."
#[test]
fn the_settings_choose_the_model_of_new_sessions_in_the_list_of_the_box() {
    for agent in all_seven().iter().map(|it| &*it.name) {
        let mut w = with_seven();
        w.app.desk.begin_with(0, "codex");
        let begun = chat_with(&mut w, false);
        let there = chooses(&mut w, begun, "grok", 1);
        let new = begins_a_chat(&mut w).0;
        let d = &mut w.app.desk;
        d.choose_model(new);
        let of_box = d.choosing().unwrap().clone();
        d.choose_model_for_new();
        let c = d.choosing().unwrap();
        assert!(c.is_for_new() && !of_box.is_for_new());
        assert_eq!(
            (c.rows(), &c.all, &c.providers, c.chosen, c.effort),
            (of_box.rows(), &of_box.all, &of_box.providers, of_box.chosen, of_box.effort)
        );
        d.close_models();
        w.act();

        w.app.shows.clear();
        takes_for_new(&mut w.app.desk, agent, 1, 0);
        w.act();
        assert!([Show::Tabs, Show::Control].iter().all(|it| w.app.shows.contains(it)), "{agent}: not drawn");
        assert_eq!(w.app.desk.for_new(), None, "{agent}: nothing to say of it");
        for tomorrow in [false, true] {
            if tomorrow {
                w.app.close_and_open(&mut w.all);
                w.rest();
            }
            assert_eq!(begins_a_chat(&mut w).1, of(agent, 1, "low"), "{agent}, tomorrow: {tomorrow}");
            assert_eq!(w.app.desk.pick_of(begun).as_ref(), Some(&there), "{agent}, tomorrow: {tomorrow}");
            let says = w.app.desk.pick_words(ThingId::default());
            let (name, effort) = w.app.desk.new_sessions_begin_with().unwrap();
            assert_eq!((&name, &effort), (&says.0, &"Low".to_owned()), "{agent}, tomorrow: {tomorrow}");
        }
    }
}

/// One line, and no second one for the model.
#[test]
fn one_line_of_the_settings_says_what_new_sessions_begin_with() {
    let mut w = with_seven();
    w.app.desk.begin_with(0, "codex");
    let its: Vec<_> = w.app.desk.settings().into_iter().filter(|it| it.head == "Agents").map(|it| it.name).collect();
    assert_eq!(
        its.iter().filter(|it| it.contains("odel") || it.contains("new")).collect::<Vec<_>>(),
        [&"Agent for new sessions"]
    );
    assert_eq!(w.app.desk.setting("default-model").map(|it| it.name), None);
    // Also with the first model of its program, which was the name of the program alone.
    assert_eq!(w.app.desk.new_sessions_begin_with(), Some(("Codex 0".into(), "High".into())));
}

#[test]
fn the_model_of_new_sessions_is_local_and_comes_back_when_it_was_away() {
    let mut w = World::new(2);
    w.all.iter_mut().for_each(|it| it.agents = all_seven());
    w.app = App::here(2, 0);
    w.rest();
    w.app.desk.begin_with(0, "codex");
    w.app.desk.begin_with(1, "claude");
    let existing = chat_with(&mut w, true);
    let manual = chat_with(&mut w, false);
    let chosen = chooses(&mut w, manual, "grok", 1);

    takes_for_new(&mut w.app.desk, "codex", 1, 1);
    w.rest();
    w.app.close_and_open(&mut w.all);
    w.rest();

    assert_eq!(w.app.desk.new_sessions_begin_with().unwrap().0, "Codex 1");
    let (new, pick) = begins_a_chat(&mut w);
    assert_eq!((pick.agent.as_str(), pick.model.as_deref()), ("codex", Some("codex-1")));
    w.app.desk.typed(new, "Hello");
    w.app.desk.send(new, None);
    w.rest();
    assert!(matches!(&w.app.desk.thing(new).unwrap().kind, Kind::Thread { pick: Some(sent) } if *sent == pick));
    assert_eq!(w.app.desk.pick_of(existing), Some(of("codex", 0, "high")));
    assert_eq!(w.app.desk.pick_of(manual), Some(chosen));
    let remote = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_project(remote, w.all[1].spaces()[0]);
    assert_eq!(w.app.desk.pick_of(remote), Some(of("claude", 0, "high")));

    let codex = w.all[0].agents.iter().position(|it| it.name == "codex").unwrap();
    let removed = w.all[0].agents[codex].models.pop().unwrap();
    w.app.desk.look_again();
    w.rest();
    assert!(w.app.desk.new_sessions_begin_with().unwrap().0.contains("unavailable"));
    let local = w.page_in(w.all[0].spaces()[0]);
    assert_eq!(w.app.desk.pick_of(local), Some(of("codex", 0, "high")));
    assert_eq!(w.app.desk.pick_of(new), Some(pick.clone()));

    w.all[0].agents[codex].models.push(removed);
    w.app.desk.look_again();
    w.rest();
    assert_eq!(begins_a_chat(&mut w).1, pick);
}

/// Whoever wants a model of the other computer chooses that computer first. What is mine on either one stays.
#[test]
fn a_model_of_my_other_computer_is_for_that_chat_and_each_computer_keeps_my_own() {
    for agent in all_seven().iter().map(|it| &*it.name) {
        let mut w = World::new(2);
        w.all.iter_mut().for_each(|it| it.agents = all_seven());
        w.app.desk.look_again();
        w.rest();
        w.app.desk.begin_with(0, "claude");
        w.app.desk.begin_with(1, "devin");
        let chat = chat_with(&mut w, false);
        w.app.shows.clear();
        let d = &mut w.app.desk;
        d.choose_computer(chat, 1);
        d.choose_model(chat);
        let is = |it: &nova_desk::Model| it.id == of(agent, 1, "").model;
        let at = d.choosing().unwrap().all.iter().position(is).unwrap();
        d.take_model(at);
        d.take_effort(0);
        d.close_models();
        w.act();
        assert!(w.app.shows.contains(&Show::Box(chat)), "{agent}: not drawn");
        for tomorrow in [false, true] {
            if tomorrow {
                w.app.close_and_open(&mut w.all);
                w.rest();
            }
            assert_eq!(w.app.desk.host_for(chat), 1, "{agent}, tomorrow: {tomorrow}");
            assert_eq!(w.app.desk.pick_of(chat), Some(of(agent, 1, "low")), "{agent}, tomorrow: {tomorrow}");
            for (computer, own) in [(0, "claude"), (1, "devin")] {
                let new = w.app.desk.new_tab(Strip::Agent);
                w.app.desk.choose_project(new, w.all[computer].spaces()[0]);
                assert_eq!(w.app.desk.pick_of(new), Some(of(own, 0, "high")), "{agent}, tomorrow: {tomorrow}");
            }
        }
    }
}

/// Two chats side by side: each has its own, and a third one beside them begins with mine.
#[test]
fn in_a_split_view_a_model_is_for_the_half_it_was_chosen_in() {
    for agent in all_seven().iter().map(|it| &*it.name) {
        let mut w = with_seven();
        w.app.desk.begin_with(0, "claude");
        let own = begins_a_chat(&mut w).1;
        let left = chat_with(&mut w, true);
        let first = chooses(&mut w, left, "grok", 1);
        let right = w.app.desk.split(Side::Right).unwrap();
        assert_eq!(w.app.desk.pick_of(right).as_ref(), Some(&own), "{agent}: not that of the chat beside it");
        w.app.desk.typed(right, "Hello");
        w.app.shows.clear();
        chooses(&mut w, right, agent, 1);
        w.app.desk.choose_model(right);
        w.app.desk.take_effort(0);
        w.app.desk.close_models();
        w.act();
        assert!(w.app.shows.contains(&Show::Box(right)), "{agent}: not drawn");
        let below = w.app.desk.split(Side::Down).unwrap();
        assert_eq!(w.app.desk.pick_of(below).as_ref(), Some(&own), "{agent}: the third");
        w.app.close_and_open(&mut w.all);
        w.rest();
        let now = [left, right].map(|it| w.app.desk.pick_of(it).unwrap());
        assert_eq!(now, [first, of(agent, 1, "low")], "{agent}: tomorrow");
        assert_eq!(begins_a_chat(&mut w).1, own, "{agent}");
    }
}

#[test]
fn when_the_first_agent_answers_before_the_press_it_has_the_message_and_nobody_is_asked_any_more() {
    let (mut w, t) = asked_who(slow_first(true));
    w.all[0].agents = slow_first(false);
    // Nobody does anything: it is asked again by itself.
    w.app.now += 10_000;
    w.rest();
    assert_eq!((went_to(&w, t).as_deref(), w.app.desk.asks_who()), (Some("claude"), None));
    assert_eq!(w.app.desk.choosing().unwrap().asks, None);
    // Its message has gone, so it stays the one, also when it is signed out tomorrow and another one is ready.
    w.all[0].agents[0].signed_in = Some(false);
    w.app.desk.look_again();
    w.rest();
    assert_eq!(w.app.desk.pick_of(t).unwrap().agent, "claude");
    press_model(&mut w, "codex");
    assert_eq!(w.all[0].file.items[&t].len(), 1, "once");
}

#[test]
fn only_one_that_stands_before_is_waited_for_and_one_alone_too() {
    // The second one is slow, and one that is signed out has said how it is.
    let mut w = World::new(1);
    let mut all = slow_first(true);
    all.reverse();
    let mut out = all[0].clone();
    (out.name, out.signed_in) = ("out".into(), Some(false));
    all.insert(0, out);
    let t = first_of_all(&mut w, all);
    assert_eq!(w.app.desk.pick_of(t).unwrap().agent, "codex");
    // Nobody else is there: also that one gets nothing before it answers or the person says so.
    let (mut w, t) = asked_who(slow_first(true)[..1].to_vec());
    press_model(&mut w, "claude");
    assert_eq!(went_to(&w, t).as_deref(), Some("claude"));
}

/// Somebody opens the list right after the start, and Claude Code says its models a moment later.
#[test]
fn the_open_list_takes_in_a_slow_agent_and_is_otherwise_as_i_left_it() {
    let mut w = World::new(1);
    let t = first_of_all(&mut w, slow_first(true));
    w.app.desk.choose_model(t);
    let named = |w: &World, name: &str| w.app.desk.choosing().unwrap().all.iter().position(|m| m.name == name);
    assert_eq!((named(&w, "Opus 5.6"), w.app.desk.choosing().unwrap().find.as_str()), (None, ""));
    w.app.desk.light_model(named(&w, "Sol 6.1"));
    w.all[0].agents = slow_first(false);
    w.app.desk.look_again();
    w.rest();
    let c = w.app.desk.choosing().unwrap().clone();
    assert!(named(&w, "Opus 5.6").is_some(), "it is still the list from before: {:?}", c.all);
    assert_eq!(c.lit, named(&w, "Sol 6.1"), "Enter still takes the one that was lit");
    let line = |row| if let InList::More(group) = row { Some(group) } else { None };
    let group = c.rows().into_iter().find_map(line).unwrap();
    w.app.desk.unfold_models(group);
    // The other one has a model less meanwhile, so the list is made anew.
    let was = c.head(group).to_owned();
    w.all[0].agents[1].models.pop();
    w.app.desk.look_again();
    w.rest();
    let c = w.app.desk.choosing().unwrap();
    assert!((0..2).any(|of| c.head(of) == was && c.is_unfolded(of)), "its line is still open");
}

/// It said all of it a minute ago, and is slow this time.
#[test]
fn one_that_is_slow_is_as_it_was_before() {
    let mut w = World::new(1);
    let t = first_of_all(&mut w, slow_first(false));
    w.all[0].agents = slow_first(true);
    w.app.desk.look_again();
    w.rest();
    assert_eq!(w.app.desk.paper(t).model, "Opus 5.6");
    assert!(!w.app.desk.looks_for_agents(t));
}

/// What the computers heard of an agent that is to start before there is a thread. Nothing: it is not needed any more.
fn soon(w: &World) -> Vec<Option<(ThingId, String)>> {
    let said = |up: &Up| if let Up::Soon(soon) = up { Some(soon.clone()) } else { None };
    w.app.ups.iter().filter_map(said).map(|it| it.map(|it| (it.thing, it.pick.agent))).collect()
}

/// Its program went while nobody looked, and began only at Enter. Now it hears of it with the first letters, as in a new tab.
#[test]
fn the_agent_of_a_session_comes_back_with_the_first_letters() {
    let mut w = World::new(1);
    w.all[0].agents = agents();
    w.app.die();
    w.rest();
    let old = w.thread(0, "a");
    let its = Pick { agent: "codex".into(), model: None, effort: None };
    w.all[0].change(old, |it| it.kind = Kind::Thread { pick: Some(its.clone()) });
    w.rest();
    assert_eq!(soon(&w), [], "one only looks at it");
    for text in ["G", "Go", "Go on"] {
        w.app.desk.typed(old, text);
        w.app.now += 5_000;
        w.act();
    }
    let it = Some((old, "codex".to_owned()));
    assert_eq!(soon(&w), std::slice::from_ref(&it), "said once");
    w.app.now += 30_000;
    w.act();
    w.app.desk.typed(old, "Go on with");
    w.act();
    assert_eq!(soon(&w), [it.clone(), it.clone()], "somebody still writes");
    let said = w.app.ups.len();
    w.app.desk.send(old, None);
    w.rest();
    assert!(w.app.ups[said..].iter().all(|up| !matches!(up, Up::Soon(_))), "its message says it all");
    // Its tab is closed with words in the box.
    w.app.now += 30_000;
    w.app.desk.typed(old, "And");
    w.act();
    let count = soon(&w).len();
    w.press("Ctrl+w");
    w.act();
    assert_eq!(soon(&w)[count..], [None]);
}

/// Two talks that stand in no tab: that of a helper in the place of the list, and Nova's on the glass. There each letter said it
/// and took it back, so its agent began and ended with each.
#[test]
fn the_agent_of_a_talk_without_a_tab_is_asked_for_once_too() {
    let mut w = World::new(1);
    w.all[0].agents = agents();
    w.app.die();
    w.rest();
    let nova = w.all[0].make_nova();
    let t = w.thread(0, "The letter");
    let helper = w.thread_behind("Till");
    let its = Kind::Thread { pick: Some(Pick { agent: "codex".into(), model: None, effort: None }) };
    w.all[0].change(helper, |it| (it.from, it.mark, it.kind) = (Some(t), Mark::Seen, its.clone()));
    w.all[0].change(nova, |it| it.kind = its.clone());
    w.rest();
    w.app.desk.go(View::Thing(t));
    w.app.desk.view_beside(t, View::Helpers(t));
    w.app.desk.looks_at_helper(t, Some(helper));
    w.rest();
    let types = |w: &mut World, it: ThingId| {
        let count = soon(w).len();
        for text in ["G", "Go", "Go on"] {
            w.app.desk.typed(it, text);
            w.act();
        }
        soon(w).split_off(count)
    };
    assert_eq!(types(&mut w, helper), [Some((helper, "codex".to_owned()))]);
    let count = soon(&w).len();
    w.app.desk.looks_at_helper(t, None);
    w.act();
    assert_eq!(soon(&w)[count..], [None], "one looks at the list again");
    w.app.desk.reach(true);
    w.rest();
    assert_eq!(types(&mut w, nova), [Some((nova, "codex".to_owned()))]);
    w.app.desk.reach(false);
    w.act();
    assert_eq!(soon(&w).last(), Some(&None), "it is put away");
}

/// A file that is dropped into the box is a beginning, too. A draft from before is none, whatever is looked at or chosen.
#[test]
fn what_lies_in_the_box_from_before_brings_no_agent_back() {
    let mut w = World::new(1);
    w.all[0].agents = agents();
    w.app.die();
    w.rest();
    let old = w.thread(0, "a");
    let its = Pick { agent: "codex".into(), model: None, effort: None };
    w.all[0].change(old, |it| it.kind = Kind::Thread { pick: Some(its.clone()) });
    w.rest();
    w.app.desk.typed(old, "Go on");
    w.act();
    w.press("Ctrl+w");
    w.app.now += 60_000;
    w.act();
    let count = soon(&w).len();
    w.app.desk.go(View::Thing(old));
    w.app.desk.typed(old, "Go on");
    w.act();
    w.app.desk.pick(old, Pick { effort: Some("high".into()), ..its.clone() });
    w.act();
    assert_eq!(soon(&w)[count..], [], "nobody wrote anything");
    w.app.desk.typed(old, "");
    w.act();
    assert_eq!(soon(&w)[count..], []);
    w.app.desk.attach(old, vec!["/shop/plan.pdf".into()]);
    w.act();
    assert_eq!(soon(&w)[count..], [Some((old, "codex".to_owned()))]);
    w.app.now += 60_000;
    w.app.desk.attach(old, vec![]);
    w.act();
    assert_eq!(soon(&w).len(), count + 1, "one that is taken out is none");
}

/// The first word of a new talk took twice as long as that of one that goes on: its program had to start first.
#[test]
fn the_agent_of_a_new_tab_starts_with_the_first_letters() {
    let mut w = World::new(1);
    w.all[0].agents = agents();
    w.app.die();
    w.rest();
    w.thread(0, "a");
    let t = w.app.desk.new_tab(Strip::Agent);
    w.act();
    assert_eq!(soon(&w), [], "nobody writes in a new tab");
    for text in ["L", "Lo", "Look"] {
        w.app.desk.typed(t, text);
        w.app.now += 5_000;
        w.act();
    }
    let who = w.app.desk.pick_of(t).unwrap().agent;
    let it = Some((t, who.clone()));
    assert_eq!(soon(&w), std::slice::from_ref(&it), "said once");
    w.app.now += 30_000;
    w.act();
    w.app.desk.typed(t, "Look at");
    w.act();
    assert_eq!(soon(&w), [it.clone(), it.clone()], "somebody still writes");
    let said = w.app.ups.len();
    w.app.desk.send(t, None);
    w.rest();
    assert!(w.app.ups[said..].iter().all(|up| !matches!(up, Up::Soon(_))), "its message says it all");
    assert_eq!(went_to(&w, t), Some(who));
}

#[test]
fn another_choice_starts_another_agent_and_a_closed_tab_or_an_address_none() {
    let mut w = World::new(2);
    for c in &mut w.all {
        c.agents = agents();
    }
    w.app.die();
    w.rest();
    let t = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.typed(t, "Look");
    w.act();
    let who = w.app.desk.pick_of(t).unwrap().agent;
    let other = agents().into_iter().find(|a| a.name != who).unwrap().name;
    w.app.desk.choose_model(t);
    let at = w.app.desk.choosing().unwrap().all.iter().position(|m| m.agent == other).unwrap();
    w.app.desk.take_model(at);
    w.act();
    let (one, two) = (Some((t, who)), Some((t, other)));
    assert_eq!(soon(&w), [one.clone(), two.clone()]);
    // On another computer: that one starts it, and the first one hears that it is over.
    let far = w.all[1].spaces()[0];
    w.app.desk.choose_project(t, far);
    w.act();
    assert_eq!(soon(&w), [one.clone(), two.clone(), None, two.clone()]);
    w.app.desk.typed(t, "stripe.example");
    w.act();
    assert_eq!(soon(&w)[4..], [None], "that is a page");
    w.app.desk.typed(t, "stripe.example is slow");
    w.act();
    assert_eq!(soon(&w)[5..], std::slice::from_ref(&two)[..]);
    w.press("Ctrl+w");
    w.act();
    assert_eq!(soon(&w)[6..], [None], "the tab is closed");
}

#[test]
fn a_new_thread_before_the_list_is_there_does_not_make_a_second_home() {
    let mut w = World::new(1);
    w.app.disk.clear();
    w.app.die();
    let new = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.typed(new, "at once");
    w.app.desk.send(new, None);
    w.act();
    assert_eq!(said(&w.rows(new)[0]).0, "at once");
    w.rest();
    assert_eq!((w.app.desk.projects().len(), w.tabs()), (1, [vec!["at once"], vec![]]));

    // Two of them, and no workspace anywhere: they share the one that is made.
    let mut w = World::new(0);
    w.all.push(Engine::new("PC", 7));
    (w.all[0].calm, w.all[0].part) = (true, 1000);
    w.app = App::new(1, 1);
    for text in ["one", "two"] {
        let new = w.app.desk.new_tab(Strip::Agent);
        w.app.desk.typed(new, text);
        w.app.desk.send(new, None);
    }
    w.rest();
    assert_eq!((w.app.desk.projects().len(), w.tabs()), (1, [vec!["one", "two"], vec![]]));
}

#[test]
fn a_list_from_last_time_is_not_the_whole_list() {
    let mut w = World::new(0);
    let mut c = Engine::new("PC", 7);
    (c.calm, c.part) = (true, 1000);
    w.all.push(c);
    w.app = App::new(1, 1);
    w.rest();
    w.app.close_and_open(&mut w.all);
    // Made while the window was closed.
    w.all[0].space("Shop");
    let new = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.typed(new, "at once");
    w.app.desk.send(new, None);
    w.rest();
    assert_eq!((w.app.desk.projects().len(), w.tabs()), (1, [vec!["at once"], vec![]]));
}

#[test]
fn a_press_makes_a_new_tab_unless_an_empty_one_is_in_front_and_that_makes_room_for_what_i_open() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    for _ in 0..3 {
        w.press("Ctrl+t");
        w.act();
    }
    assert_eq!(w.tabs()[0], ["Uploads", words::NEW]);
    // Also when it filled the room.
    w.app.desk.fill(w.app.desk.tab().unwrap().at);
    w.press("Ctrl+t");
    w.act();
    assert_eq!((w.tabs()[0].len(), w.panes().len()), (2, 1));
    // What I open takes the place of the empty one I am in.
    let shop = w.all[0].spaces()[0];
    let other = w.all[0].thread(shop, "Other");
    w.rest();
    w.app.desk.go(View::Thing(other));
    w.act();
    assert_eq!(w.tabs()[0], ["Uploads", "Other"]);
    // Not when something is typed there.
    w.press("Ctrl+t");
    let new = w.app.desk.front().thing().unwrap();
    w.app.desk.typed(new, "half a thought");
    w.app.desk.go(View::Thing(t));
    w.act();
    assert_eq!(w.tabs()[0], ["Uploads", "Other", words::NEW]);
    // The next start has none that was left empty, but for the one in front.
    w.press("Ctrl+t");
    let front = w.app.desk.front();
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(w.tabs()[0], ["Uploads", "Other", words::NEW, words::NEW]);
    assert_eq!((w.app.desk.front(), w.app.desk.paper(new).text), (front, "half a thought"));
    // An empty one that is closed is gone, and one with words comes back with them.
    w.press("Ctrl+w");
    w.app.desk.go(View::New(new));
    w.press("Ctrl+w");
    assert_eq!(w.tabs()[0], ["Uploads", "Other"]);
    w.press("Ctrl+Shift+t");
    assert_eq!((w.app.desk.front(), w.app.desk.paper(new).text), (View::New(new), "half a thought"));
}

#[test]
fn what_is_closed_leads_back_to_where_i_was() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    // From an empty tab to the page Usage: it is only looked at, and the tab is still there.
    w.press("Ctrl+t");
    let new = w.app.desk.front();
    w.app.desk.go(View::Usage);
    assert_eq!(w.tabs()[0].len(), 3);
    w.press("Ctrl+w");
    assert_eq!((w.app.desk.front(), w.tabs()[0].len()), (new, 2));
    // From the command centre, too, and after one of the tabs it is that tab.
    w.app.desk.go(View::Control);
    w.app.desk.go(View::Usage);
    w.press("Ctrl+w");
    assert_eq!(w.app.desk.front(), View::Control);
    w.press("Ctrl+Tab");
    assert_eq!(w.app.desk.front(), new, "the keys go through the tabs only");
    w.app.desk.go(View::Thing(t));
    w.app.desk.go(View::Usage);
    w.app.close_and_open(&mut w.all);
    w.press("Ctrl+w");
    assert_eq!(w.app.desk.front(), View::Thing(t), "also tomorrow");
}

#[test]
fn the_settings_lie_over_what_is_open_and_go_when_i_go_somewhere_else() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.app.desk.go(View::Thing(t));
    let over = |w: &World| (w.app.desk.over(), w.app.desk.front());
    for closes in ["Escape", "Ctrl+,", "Ctrl+w"] {
        w.press("Ctrl+,");
        w.act();
        assert_eq!(over(&w), (Over::Settings, View::Thing(t)));
        w.press(closes);
        w.act();
        assert_eq!(over(&w), (Over::Nothing, View::Thing(t)), "{closes}");
    }
    w.press("Ctrl+,");
    w.press("Ctrl+t");
    w.act();
    assert_eq!(w.app.desk.over(), Over::Nothing);
    // Also to where I am, for that is behind them.
    w.app.desk.go(View::Usage);
    w.press("Ctrl+,");
    w.press("Ctrl+Shift+u");
    assert_eq!(over(&w), (Over::Nothing, View::Usage));
}

#[test]
fn a_link_to_a_file_is_read_as_agents_write_them() {
    for (link, path, line) in [
        ("src/pay.ts", "src/pay.ts", None),
        ("src/pay.ts:12", "src/pay.ts", Some(12)),
        ("src/pay.ts:12:3", "src/pay.ts", Some(12)),
        ("src/pay.ts:12-40", "src/pay.ts", Some(12)),
        ("src/pay.ts#L12-L40", "src/pay.ts", Some(12)),
        ("/Users/kim/shop/a%20b.ts", "/Users/kim/shop/a b.ts", None),
        ("file:///Users/kim/shop/100%.ts", "/Users/kim/shop/100%.ts", None),
        ("file:///C:/shop/pay.ts:7", "C:/shop/pay.ts", Some(7)),
        (r"C:\shop\pay.ts", "C:/shop/pay.ts", None),
    ] {
        assert_eq!(words::file_link(link), (path.to_owned(), line), "{link}");
    }
}

#[test]
fn citation_files_keep_hashes_except_for_complete_line_anchors() {
    for (link, path, line) in [
        ("May #2.xlsx", "May #2.xlsx", None),
        ("May#2.xlsx", "May#2.xlsx", None),
        ("a#b/May#2.xlsx#12", "a#b/May#2.xlsx", Some(12)),
        ("May#2.xlsx#L12-L40", "May#2.xlsx", Some(12)),
        ("src/pay.ts#L7", "src/pay.ts", Some(7)),
        ("src/pay.ts#12", "src/pay.ts", Some(12)),
        ("src/pay.ts#12notes", "src/pay.ts#12notes", None),
        ("src/pay.ts#Log", "src/pay.ts#Log", None),
        ("a%23L12.xlsx:8:2", "a#L12.xlsx", Some(8)),
        ("file:///a%23b.md%23L5", "/a#b.md#L5", None),
        ("/a:7.xlsx", "/a:7.xlsx", None),
    ] {
        assert_eq!(words::file_link(link), (path.into(), line), "{link}");
    }
    assert!(words::is_file("May#2.xlsx") && words::is_file("May%20#2.xlsx"));
    assert!(!words::is_file("https://host/May#2.xlsx") && !words::is_file("git show file.rs"));
}

#[test]
fn citation_files_read_quoted_paths_without_confusing_schemes_or_other_fields() {
    for (fields, path) in [
        (r#"path="/work/Report 10:30.xlsx""#, "/work/Report 10:30.xlsx"),
        (r#"path="12\" pipe.xlsx""#, "12\" pipe.xlsx"),
        (r#"note="A \"quote\" and }" path="/work/May #2.xlsx""#, "/work/May #2.xlsx"),
        (r#"path='docs/it\'s #3.md'"#, "docs/it's #3.md"),
        (r#"path="C:\\work\\May #2.xlsx""#, "C:/work/May #2.xlsx"),
        (r#"path="src/Report:May.xlsx""#, "src/Report:May.xlsx"),
    ] {
        let raw = format!(":codex-file-citation{{{fields} artifact_kind=\"workbook\" purpose=\"output\"}}");
        for (at, _) in raw.char_indices() {
            assert_eq!(words::citations(&raw[..at], true), "", "{raw} cut at {at}");
        }
        let md = words::citations(&raw, false);
        let target = md.split_once("](").and_then(|(_, to)| to.strip_suffix(')')).unwrap_or_else(|| panic!("{md}"));
        assert!(words::is_file(target) && !target.contains('"'), "{md}");
        assert_eq!(words::file_link(target), (path.into(), None), "{md}");
    }
    for path in ["https://host/one.md", "javascript:alert(1)", "data:text/x.md", "//share/a.md", "file:///work/a.md"] {
        let raw = format!(":codex-file-citation{{path=\"{path}\"}}");
        assert_eq!(words::citations(&raw, false), raw);
    }
}

/// What an agent writes for the app of its maker is what it means here, in the talk and in the line of its session.
#[test]
fn what_an_agent_signals_to_its_makers_app_is_never_seen_as_it_is_written() {
    let next = r#":codex-followup[Print "it" 100%]{prompt="Print d26ac5 (100%) in \"A [4]\", & é."}"#;
    let comment = r#"::code-comment{title="Never ends" body="It tries `dial` for ever." file="src/net/my dial.ts" start="42" end="48"}"#;
    for (written, is) in [
        (
            r#"::browser-complete{title="Checked the shop in Finder"}"#,
            "[It says: Checked the shop in Finder](nova:did/page)",
        ),
        (r#"::git-push{cwd="/work" branch="main"}"#, "[It says: Pushed main](nova:did/change)"),
        (
            r#"::git-create-pr{cwd="/w" branch="b" url="https://a.test/1"}"#,
            "[It says: Opened a pull request](https://a.test/1)",
        ),
        (comment, "[my dial.ts:42](src/net/my%20dial.ts:42) **Never ends** It tries `dial` for ever."),
        (r#"::code-comment{body="No." file="javascript:alert(1)"}"#, "No."),
        (r#"::archive{reason="over"}"#, ""),
        // What belongs to it is missing, and that is said.
        (r#"::code-comment{file="src/a.ts" start="4"}"#, "[It left a comment without words](nova:did/lacks)"),
        (r#":codex-followup[Print it]{}"#, "[It suggested a next step without any text](nova:did/lacks)"),
        (r#"::browser-complete{}"#, "[Viewed something, without saying what](nova:did/lacks)"),
        ("std::fs{a=1}", "std::fs{a=1}"),
    ] {
        assert_eq!(words::citations(written, false), is);
        assert_eq!(words::citations(&format!("Good.\n\n{written}"), true), format!("Good.\n\n{is}"));
    }
    let link = words::citations(next, false);
    let (says, to) = link.strip_prefix('[').unwrap().strip_suffix(')').unwrap().split_once("](").unwrap();
    assert!(says.starts_with("Print") && !to.contains([' ', '"', '(', ')', '[']), "{link}");
    assert_eq!(words::offered(to).as_deref(), Some(r#"Print d26ac5 (100%) in "A [4]", & é."#));
    assert_eq!(words::offered("https://a.test"), None);
    assert_eq!(words::helpers_by_name(&link, |_| Some(("Nobody".into(), 1))), link, "no name comes into it");

    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let over = "::archive{reason=\"over\"}";
    assert_eq!(nova_model::plain_line("::git-commit{cwd=\"/work\"}\n\nIt is there."), "It says: Committed the changes");
    assert_eq!(nova_model::plain_line(&format!("{over}\nIt is there.")), "It is there.");
    let rows = w.rows(t).len();
    w.all[0].add(t, Body::Words { text: over.into(), done: true });
    w.rest();
    assert_eq!(w.rows(t).len(), rows, "nothing is no answer");
}

/// Five steps read the same talk five times, nearly all of it from the cache. "918k tokens" for twenty seconds was that.
#[test]
fn what_an_answer_took_counts_only_what_was_written_and_what_was_new() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    // As claude and codex count: what came from the cache is within what was read.
    let steps = [(182_000, 170_000), (183_000, 182_000), (184_000, 183_000), (184_400, 184_000), (185_000, 184_400)];
    let (input, cached) = steps.iter().fold((0, 0), |sum, it| (sum.0 + it.0, sum.1 + it.1));
    let mut took = |cached| {
        let spent = Spent { input: Some(input), output: Some(1_900), cached, ..Spent::default() };
        w.all[0].add(t, Body::Words { text: "It is there.".into(), done: true });
        w.all[0].add(t, Body::Ended(Ended { why: Why::Done, took: 20_000, spent: Some(spent), ..Ended::default() }));
        w.rest();
        let told = w.app.desk.told(t, w.rows(t).len() - 1).unwrap();
        words::used(told.wrote, told.read)
    };
    assert_eq!(took(Some(cached)).unwrap(), "1.9k tokens written, 15k read");
    assert_eq!(took(None).unwrap(), "1.9k tokens written", "how much of it was new was not said");
    assert_eq!((words::used(None, Some(12)).unwrap(), words::used(Some(0), None)), ("12 tokens read".into(), None));
}

#[test]
fn the_button_is_a_ring_from_send_until_the_agent_gives_a_sign() {
    let mut w = World::new(1);
    let thing = w.thread(0, "Uploads");
    assert_eq!(w.app.desk.button(thing), Round::Rests);
    w.app.desk.typed(thing, "try it");
    assert_eq!(w.app.desk.button(thing), Round::Send);
    w.app.desk.send(thing, None);
    assert_eq!(w.app.desk.button(thing), Round::Waits, "at once, before the computer has heard it");
    w.rest();
    w.all[0].change(thing, |t| t.mark = Mark::Working { work: Work::Think });
    w.rest();
    assert_eq!(w.app.desk.button(thing), Round::Waits, "it works and has said nothing");
    // At the limit of its plan nobody looks at it, and that can be so for days.
    let limit = nova_model::AtLimit { until: Some(w.app.now + 3_600_000) };
    w.all[0].change(thing, |t| (t.waits, t.limit) = (true, Some(limit)));
    w.rest();
    assert_eq!(w.app.desk.button(thing), Round::Stop, "it takes the message back, and nothing turns");
    w.all[0].change(thing, |t| (t.waits, t.limit) = (false, None));
    w.rest();
    assert_eq!(w.app.desk.button(thing), Round::Waits);
    w.app.desk.typed(thing, "and this");
    assert_eq!(w.app.desk.button(thing), Round::Send, "more can be said all the time");
    w.app.desk.typed(thing, "");
    let item = w.all[0].item(thing, None, Body::Words { text: "I ".into(), done: false });
    w.all[0].write(vec![], vec![item]);
    w.rest();
    assert_eq!(w.app.desk.button(thing), Round::Stop);
    w.app.desk.stop(thing);
    assert_eq!(w.app.desk.button(thing), Round::Stopping);
}

/// A computer says first that it has the message, and a moment later that the session works. Between the two the arrow to send
/// stood there for one picture, and the line over the box was gone.
#[test]
fn the_button_and_the_line_stay_when_the_message_is_there_before_its_session_works() {
    for begins in [true, false] {
        let mut w = World::new(1);
        let (other, thing) = (w.thread(0, "Till"), w.thread(0, "Uploads"));
        w.rest();
        let stands = |w: &World| (w.app.desk.button(thing), w.app.desk.at_work(thing).map(|it| it.1));
        w.app.desk.typed(thing, "try it");
        w.app.desk.send(thing, None);
        w.act();
        let sent = stands(&w);
        assert_eq!(sent, (Round::Waits, Some(words::WAITS.into())));
        let [mut old, mut row] = [other, thing].map(|id| w.app.desk.thing(id).unwrap().clone());
        let rev = row.rev.max(old.rev) + 10;
        let said = Said {
            by: Who::Me,
            text: "try it".into(),
            files: vec![],
            pick: None,
            sent: Sent::Waiting,
            answers: vec![],
            left_out: false,
            chosen: Default::default(),
        };
        let (id, at, body) = (w.app.said["try it"], w.all[0].now, Body::Said(said));
        let item = Item { id, thing, n: 1, rev, at, run: None, stands: None, body };
        let desk = |w: &mut World, down| w.app.desk.hear(&road(0), down);
        desk(&mut w, Down::Items { thing, rev, items: vec![item], older: None, anew: false });
        assert_eq!(stands(&w), sent, "it has the message");
        (old.rev, old.line) = (rev - 1, "Counts the till".into());
        desk(&mut w, Down::Rows { rev: rev - 1, rows: vec![Fact::Thing(old)], anew: false });
        assert_eq!(stands(&w), sent, "what was written before it says nothing of it");
        row.rev = rev;
        if begins {
            (row.mark, row.line) = (Mark::Working { work: Work::Think }, words::WAITS.into());
        }
        desk(&mut w, Down::Rows { rev, rows: vec![Fact::Thing(row)], anew: false });
        assert_eq!(stands(&w), if begins { sent } else { (Round::Rests, None) }, "its session is what counts then");
    }
}

/// Stop came before its program had begun, so the message never went. The talk and the list say so in one breath, and the
/// computer's word that it has the message comes last. Then the window waited for an answer that nobody would ever give.
#[test]
fn nothing_waits_for_an_answer_to_a_message_that_never_went() {
    for (at, words_last) in [(0, true), (0, false), (1, true), (1, false)] {
        let mut w = World::new(2);
        let thing = w.thread(at, "Uploads");
        w.rest();
        w.app.desk.take();
        w.app.desk.typed(thing, "try it");
        w.app.desk.send(thing, None);
        let does = |out| if let Out::Say { up: Up::Do(it), .. } = out { Some(it) } else { None };
        let sent = w.app.desk.take().into_iter().filter_map(does).find(|it| matches!(it.act, Act::Say { .. })).unwrap();
        let Act::Say { item: id, .. } = sent.act else { unreachable!() };
        let mut row = w.app.desk.thing(thing).unwrap().clone();
        let rev = row.rev + 10;
        (row.rev, row.mark) = (rev, Mark::Idle);
        let said = Said {
            by: Who::Me,
            text: "try it".into(),
            files: vec![],
            pick: None,
            sent: Sent::NotSent,
            answers: vec![],
            left_out: false,
            chosen: Default::default(),
        };
        let item = Item { id, thing, n: 1, rev, at: w.all[at].now, run: None, stands: None, body: Body::Said(said) };
        let mut all = vec![
            Down::Items { thing, rev, items: vec![item], older: None, anew: false },
            Down::Rows { rev, rows: vec![Fact::Thing(row)], anew: false },
        ];
        all.insert(if words_last { 2 } else { 0 }, Down::Done { id: sent.id, outcome: Outcome::Ok });
        all.into_iter().for_each(|down| w.app.desk.hear(&road(at), down));
        let stands = (w.app.desk.button(thing), w.app.desk.at_work(thing).map(|it| it.1));
        assert_eq!(stands, (Round::Rests, None), "on computer {at}, its word came last: {words_last}");
    }
}

/// The list can say that a new session works before its talk has the first message, and the other way round.
#[test]
fn the_line_at_the_box_stays_while_the_first_message_becomes_a_session() {
    for row_first in [true, false] {
        let mut w = World::new(1);
        let other = w.thread(0, "Uploads");
        let mut row = w.app.desk.thing(other).unwrap().clone();
        let thing = w.app.desk.new_tab(Strip::Agent);
        w.rest();
        let stands = |w: &World| (w.app.desk.button(thing), w.app.desk.at_work(thing).map(|it| it.1));
        w.app.desk.typed(thing, "try it");
        w.app.desk.send(thing, None);
        w.act();
        let sent = stands(&w);
        assert_eq!(sent, (Round::Waits, Some(words::WAITS.into())));
        let rev = row.rev + 10;
        (row.id, row.rev, row.mark, row.line) = (thing, rev, Mark::Working { work: Work::Think }, words::WAITS.into());
        let said = Said {
            by: Who::Me,
            text: "try it".into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: Default::default(),
        };
        let (id, at, body) = (w.app.said["try it"], w.all[0].now, Body::Said(said));
        let item = Item { id, thing, n: 0, rev, at, run: None, stands: None, body };
        let row = Down::Rows { rev, rows: vec![Fact::Thing(row)], anew: false };
        let item = Down::Items { thing, rev, items: vec![item], older: None, anew: true };
        let mut all = vec![("its row", row), ("its message", item)];
        if !row_first {
            all.reverse();
        }
        for (what, down) in all {
            w.app.desk.hear(&road(0), down);
            assert_eq!(stands(&w), sent, "{what} came, and the row was first: {row_first}");
        }
    }
}

#[test]
fn a_path_is_shown_short_and_without_the_home_folder() {
    let short = words::short_path;
    assert_eq!(short(r"C:\Users\somebody\shop\report.md"), "~/shop/report.md", "as Windows writes it");
    assert_eq!(short("src/pay.ts"), "src/pay.ts");
    assert_eq!(short("/Users/kim/shop/pay.ts"), "~/shop/pay.ts");
    assert_eq!(short("C:/Users/kim/shop/pay.ts"), "~/shop/pay.ts");
    let long = short("/home/kim/shop/packages/server/src/payments/providers/stripe/webhook.ts");
    assert_eq!(long.chars().count(), 48, "{long}");
    assert!(long.starts_with("~/shop/") && long.ends_with("/stripe/webhook.ts"), "{long}");
    assert_eq!(short(&"ü".repeat(200)).chars().count(), 48);
}

#[test]
fn words_are_looked_for_with_what_the_person_chose_also_after_a_restart() {
    let mut w = World::new(1);
    let finds = |w: &World| w.app.desk.search(" sea & salt ").unwrap();
    assert_eq!(w.app.desk.searches().0, "Google", "as long as nobody chose");
    // A new tab among the pages.
    assert!(w.app.desk.search_with("https://duckduckgo.com/?q=%s"));
    let new = w.app.desk.new_tab(Strip::Browser);
    w.app.desk.typed(new, "sea & salt");
    w.app.desk.send(new, None);
    w.rest();
    let kind = w.all[0].things().into_iter().find(|t| t.id == new).unwrap().kind;
    let url = "https://duckduckgo.com/?q=sea%20%26%20salt".to_owned();
    assert_eq!(kind, Kind::Page { url, profile: Profile::Mine });
    // One of their own, and what is none changes nothing.
    assert!(w.app.desk.search_with(" www.find.example/in?all=%s&more=1 "));
    let own = ("https://www.find.example/in?all=sea%20%26%20salt&more=1".to_owned(), "sea & salt".to_owned());
    let file = format!("file://{}?q=%s", std::env::current_exe().unwrap().display());
    for no in ["", "%s", "find", "https://find.example/", &file, "https://%s", "ftp://find.example/%s", "say %s"] {
        assert!(!w.app.desk.search_with(no), "{no}");
    }
    assert_eq!((finds(&w), w.app.desk.searches().0), (own.clone(), "find.example".into()));
    assert_eq!(w.app.desk.search(" \n"), None);
    w.app.close_and_open(&mut w.all);
    assert_eq!(finds(&w), own);
}

#[test]
fn what_was_looked_for_is_known_as_that_on_every_way_to_search() {
    let mut w = World::new(1);
    let place = "https://news.example/today?page=2";
    for (name, way) in nova_desk::search::WAYS {
        let (found, _) = w.app.desk.search("something private").unwrap();
        assert!(w.app.desk.looked_for(&way.replace("%s", "private")), "{name}, chosen or not");
        assert!(w.app.desk.looked_for(&found) && !w.app.desk.looked_for(place));
    }
    // The site itself is a place, and what it finds next often stands behind something else.
    assert!(!w.app.desk.looked_for("https://duckduckgo.com/"));
    assert!(w.app.desk.looked_for("https://duckduckgo.com/?t=h_&q=private&ia=web"));
    for own in ["https://find.example/in/%s", "http://localhost:8080/find?q=%s"] {
        assert!(!w.app.desk.looked_for(&own.replace("%s", "private")));
        assert!(w.app.desk.search_with(own));
        assert!(w.app.desk.looked_for(&own.replace("%s", "private")) && !w.app.desk.looked_for(place));
    }
}

/// It stays where its new tab stood, and that is before the first page (decided 116).
#[test]
fn a_new_page_stands_before_the_pages_that_are_there() {
    let mut w = World::new(1);
    for site in ["one", "two", "three"] {
        w.press("Ctrl+t");
        let new = w.app.desk.front().thing().unwrap();
        w.app.desk.typed(new, &format!("{site}.example/a"));
        w.app.desk.send(new, None);
        w.rest();
    }
    assert_eq!(w.tabs()[1], ["three.example", "two.example", "one.example"]);
}

#[test]
fn a_third_column_that_goes_leaves_the_two_as_i_pulled_them() {
    let mut w = World::new(1);
    let t = w.thread(0, "a");
    w.app.desk.go(View::Thing(t));
    w.app.desk.open_tool(w.pane(View::Thing(t)), Opens::Changes);
    let pulled = w.app.desk.tab().unwrap().dividers()[0].id;
    w.app.desk.share(pulled, 0.6);
    let two = w.panes();
    for (side, at) in [("Ctrl+d", View::Thing(t)), ("Ctrl+d", View::Changes(t))] {
        w.app.desk.focus_pane(w.pane(at));
        w.press(side);
        assert_eq!(w.panes().iter().map(|p| p.1[2]).collect::<Vec<_>>(), [33, 33, 33]);
        w.press("Ctrl+w");
        assert_eq!(w.panes(), two, "beside {at:?}");
    }
    // What I pull while there are three counts.
    w.press("Ctrl+d");
    w.app.desk.share(pulled, 0.5);
    w.press("Ctrl+w");
    assert_eq!(w.panes()[0].1[2], 50);
}

/// It comes with each movement of a hand, so only the places of the panes are drawn again. With anything else it is as before.
#[test]
fn an_edge_that_is_pulled_changes_only_the_edge() {
    let mut w = World::new(1);
    let t = w.thread(0, "a");
    w.app.desk.go(View::Thing(t));
    w.press("Ctrl+d");
    let edge = w.app.desk.tab().unwrap().dividers()[0].id;
    let shows = |desk: &mut nova_desk::Desk| {
        let all =
            desk.take().into_iter().filter_map(|it| if let nova_desk::Out::Show(it) = it { Some(it) } else { None });
        all.filter(|it| matches!(it, Show::Edge | Show::Tabs)).collect::<Vec<_>>()
    };
    let desk = &mut w.app.desk;
    shows(desk);
    [0.6, 0.62].into_iter().for_each(|it| desk.share(edge, it));
    assert_eq!(shows(desk), [Show::Edge]);
    desk.share(edge, 0.62);
    assert_eq!(shows(desk), []);
    desk.share(edge, 0.7);
    desk.make_slim(true);
    assert!(shows(desk).contains(&Show::Tabs));
}

#[test]
fn an_address_opens_a_page_and_words_start_an_agent_or_are_looked_for() {
    let mut w = World::new(1);
    let type_in = |w: &mut World, strip, text: &str| {
        let new = w.app.desk.new_tab(strip);
        w.app.desk.typed(new, text);
        w.app.desk.send(new, None);
        w.rest();
        new
    };
    // The strip has a plus on each side, and the key is for the left one.
    w.press("Ctrl+t");
    w.app.desk.new_tab(Strip::Browser);
    assert_eq!(w.tabs(), [[words::NEW], [words::NEW]]);
    w.press("Ctrl+w");
    w.press("Ctrl+w");
    assert_eq!(w.tabs(), [vec![words::NEW], vec![]]);
    let page = type_in(&mut w, Strip::Agent, "www.stripe.example/pay");
    let talk = type_in(&mut w, Strip::Agent, "Look at stripe.example");
    let here = type_in(&mut w, Strip::Browser, "localhost:3000");
    assert_eq!(w.tabs(), [vec!["Look at stripe.example"], vec!["stripe.example", "localhost:3000"]]);
    let kinds = [page, talk, here].map(|id| w.all[0].things().into_iter().find(|t| t.id == id).unwrap().kind);
    let mine = |url: &str| Kind::Page { url: url.into(), profile: Profile::Mine };
    assert_eq!(
        kinds,
        [mine("https://www.stripe.example/pay"), Kind::Thread { pick: None }, mine("http://localhost:3000")]
    );
    assert_eq!((w.app.desk.paper(page).text, w.all[0].file.items.contains_key(&page)), ("", false));
    // Among the pages words are looked for.
    let found = type_in(&mut w, Strip::Browser, " sea & salt ");
    let kind = w.all[0].things().into_iter().find(|t| t.id == found).unwrap().kind;
    assert_eq!(kind, mine("https://www.google.com/search?q=sea%20%26%20salt"));
    w.app.desk.settle(found, true);
    w.rest();
    // Where a file lies says who one is and what one works on. When it is not there nobody on the net is asked for it.
    for gone in ["file:///no/such/map.html", "/no/such/map.html", "~/no-such-map.html", r"C:\no\such\map.html"] {
        assert_eq!(w.app.desk.search(gone), None, "{gone}");
    }
    assert!(w.app.desk.search("and/or").is_some() && w.app.desk.search("c: drive").is_some());
    let before = w.all[0].things().len();
    let typed = type_in(&mut w, Strip::Browser, "file:///no/such/map.html");
    assert_eq!((w.all[0].things().len(), w.app.desk.paper(typed).text), (before, "file:///no/such/map.html"));
    w.press("Ctrl+w");
    // A page that a page opens stands beside it on the strip, with the same sign-ins.
    let opened = w.app.desk.page_from(page, "https://bank.example/pay".into(), "bank.example", false).unwrap();
    w.rest();
    assert_eq!(w.tabs()[1], ["stripe.example", "bank.example", "localhost:3000"]);
    let project = |id| w.app.desk.entry(id).unwrap().project.to_owned();
    assert_eq!(project(opened), project(page));
    w.app.desk.went(opened, "https://bank.example/done", "Paid");
    w.rest();
    assert_eq!(w.tabs()[1], ["stripe.example", "Paid", "localhost:3000"]);
    let kind = w.all[0].things().into_iter().find(|t| t.id == opened).unwrap().kind;
    assert_eq!(kind, mine("https://bank.example/done"));
    w.app.desk.settle(opened, true);
    w.rest();
    // A terminal stands with the agents.
    let new = w.app.desk.new_tab(Strip::Browser);
    w.app.desk.start(new, Kind::Terminal { shell: None }, "server");
    w.rest();
    assert_eq!(w.tabs()[0], ["Look at stripe.example", "server"]);

    for text in [
        "hello",
        "Why?",
        "e.g.",
        "a@b.example",
        "1.5",
        "see main.rs",
        "http://",
        "note: done",
        "3.",
        "",
        "next.js",
        "Node.js",
        "a.b",
    ] {
        assert_eq!(words::address(text), None, "{text}");
    }
    for text in
        ["nova.example", "http://pc", "https://a.example:8443/x?y=1#z", "127.0.0.1:80", " a-b.example ", "Nova.COM/x"]
    {
        assert!(words::address(text).is_some(), "{text}");
    }
}

#[test]
fn a_new_thread_takes_over_the_project_of_where_i_was() {
    let mut w = World::new(1);
    let launch = w.all[0].space("Launch");
    let there = w.all[0].thread(launch, "there");
    let here = w.thread(0, "here");
    let asks = |w: &mut World, new, text: &str| {
        w.app.desk.typed(new, text);
        let project = w.app.desk.paper(new).project.unwrap().to_owned();
        w.app.desk.send(new, None);
        w.rest();
        assert_eq!(w.app.desk.entry(new).unwrap().project, project);
        project
    };
    let new = w.app.desk.new_tab(Strip::Agent);
    assert_eq!(asks(&mut w, new, "one"), "Shop");
    w.app.desk.go(View::Thing(there));
    let new = w.app.desk.new_tab(Strip::Agent);
    assert_eq!(asks(&mut w, new, "two"), "Launch");
    // Beside another one: the same as that one, and what I choose counts more.
    w.app.desk.go(View::Thing(here));
    let new = w.app.desk.split(Side::Right).unwrap();
    assert_eq!(asks(&mut w, new, "three"), "Shop");
    let new = w.app.desk.split(Side::Right).unwrap();
    w.app.desk.choose_project(new, launch);
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(asks(&mut w, new, "four"), "Launch");
}

#[test]
fn how_full_its_memory_is_comes_from_the_last_turn_that_says_so() {
    let mut w = World::new(1);
    let t = w.thread(0, "a");
    assert_eq!(w.app.desk.around(t).memory, None);
    let spent = |memory| Spent { memory, ..Spent::default() };
    for (memory, says) in [(Some((10, 200)), (10, 200)), (Some((54, 200)), (54, 200)), (None, (54, 200))] {
        w.all[0].add(t, Body::Ended(Ended { why: Why::Done, took: 1, spent: Some(spent(memory)), ..Ended::default() }));
        w.rest();
        assert_eq!(w.app.desk.around(t).memory.map(|it| (it.used, it.all)), Some(says));
    }
}

#[test]
fn its_row_says_how_full_it_is_and_shorten_now_is_there_when_it_would_do_something() {
    let mut w = World::new(1);
    let mut all = agents();
    all[0].can.shorten = true;
    w.all[0].agents = all;
    w.app.close_and_open(&mut w.all);
    w.rest();
    let t = w.thread(0, "a");
    let fill = Fill { used: 90, all: 200, shortened: 2, ..Fill::default() };
    let spent = Spent { memory: Some((54, 200)), ..Spent::default() };
    w.all[0].add(t, Body::Ended(Ended { why: Why::Done, took: 1, spent: Some(spent), ..Ended::default() }));
    let mut is = |fill, agent: &str, mark| {
        let kind = Kind::Thread { pick: Some(Pick { agent: agent.into(), model: None, effort: None }) };
        w.all[0].change(t, |thing| (thing.fill, thing.kind, thing.mark) = (fill, kind, mark));
        w.rest();
        (w.app.desk.around(t).memory, w.app.desk.can_shorten(t))
    };
    let work = Mark::Working { work: Work::Think };
    let before = Fill { used: 54, all: 200, ..Fill::default() };
    assert_eq!(is(None, "claude", Mark::Seen), (Some(before), false), "of an older engine");
    assert_eq!(is(Some(fill), "claude", work), (Some(fill), false), "it is at work");
    assert_eq!(is(Some(fill), "codex", Mark::Seen), (Some(fill), false), "its program cannot");
    assert_eq!(is(Some(fill), "claude", Mark::Seen), (Some(fill), true));
    w.app.desk.shorten(t);
    w.rest();
    let shorter = Some(Fill { used: 9, shortened: 3, ..fill });
    assert_eq!(w.app.desk.around(t).memory, shorter);
    w.away(0);
    assert!(!w.app.desk.can_shorten(t), "nobody there would do it");
    w.app.desk.shorten(t);
    w.act();
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(w.app.desk.around(t).memory, shorter, "nothing of it waited for later");
}

#[test]
fn a_computer_is_here_when_its_whole_list_is() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    for n in 1..6 {
        w.all[0].thread(space, &format!("Session {n}"));
    }
    w.all[0].part = 2;
    w.app.disk.clear();
    w.app.die();
    let mut seen = vec![];
    while w.app.step(&mut w.all, 0, &mut w.rng) {
        w.act();
        seen.push((w.app.desk.computers()[0].reach, w.names().len()));
    }
    assert!(seen.contains(&(Reach::Coming, 1)) && seen.ends_with(&[(Reach::Here, 5)]), "{seen:?}");
    assert!(seen.iter().all(|(reach, count)| *reach == Reach::Coming || *count == 5), "{seen:?}");
}

#[test]
fn a_new_thread_stays_in_front_of_me_after_a_kill() {
    let mut w = World::new(1);
    w.all[0].agents = agents();
    w.app.close_and_open(&mut w.all);
    w.rest();
    let new = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.typed(new, "first");
    w.act();
    w.app.flush();
    let empty_page = w.app.disk.get("places").cloned();
    w.app.desk.send(new, None);
    w.act();
    while w.all[0].taken.is_empty() {
        w.app.step(&mut w.all, 0, &mut w.rng);
    }
    // The host has it, and the window is killed before it hears that. It asks again, and "done" comes before the list.
    w.app.die();
    w.app.desk.go(View::Thing(new));
    w.app.desk.typed(new, "more");
    w.act();
    while w.app.step(&mut w.all, 0, &mut w.rng) {
        w.act();
        assert_eq!((w.app.desk.front(), w.app.desk.paper(new).text), (View::Thing(new), "more"));
        assert_eq!(said(&w.rows(new)[0]).0, "first");
    }

    // Killed when its tab was still an empty page on the disk: the thread is made once more, and that is no trouble.
    w.app.flush();
    w.app.disk.extend(empty_page.map(|bytes| ("places".into(), bytes)));
    w.app.disk.retain(|name, _| !name.starts_with("host-"));
    w.app.die();
    assert_eq!(w.app.desk.front(), View::New(new));
    w.app.desk.typed(new, "second");
    w.app.desk.send(new, None);
    w.rest();
    let said = w.rows(new).len() + w.app.desk.said_waiting(new).len();
    assert_eq!((said, w.app.desk.front(), &*w.app.notes), (2, View::Thing(new), &[][..]));
}

#[test]
fn a_new_thread_goes_to_the_computer_that_has_its_workspace() {
    let mut w = World::new(2);
    let there = w.all[1].spaces()[0];
    let new = w.page_in(there);
    w.rest();
    w.app.flush();
    // The window knows its tabs, and no computer yet.
    w.app.disk.retain(|name, _| !name.starts_with("host-"));
    w.app.die();
    w.app.desk.typed(new, "at once");
    w.app.desk.send(new, None);
    w.rest();
    assert_eq!((w.all[0].things().len(), w.all[1].things().len()), (0, 1));
    assert_eq!((w.all[1].things()[0].workspace, &*w.app.notes), (there, &[][..]));

    // Killed again and again with the tab still an empty page on the disk, before and after the answer.
    w.app.disk.retain(|name, _| name == "places");
    let new = w.page_in(there);
    w.act();
    w.app.flush();
    let empty_page = w.app.disk["places"].clone();
    for (count, text) in [(1, "one"), (2, "two"), (3, "three")] {
        w.app.desk.typed(new, text);
        w.app.desk.send(new, None);
        w.act();
        if count > 1 {
            w.rest();
            w.app.flush();
            assert_eq!((w.all[0].things().len(), w.all[1].file.items[&new].len()), (0, count));
        }
        w.app.disk.retain(|name, _| name.starts_with("slip-"));
        w.app.disk.insert("places".into(), empty_page.clone());
        w.app.die();
    }
}

#[test]
fn a_new_thread_goes_into_the_project_i_came_from_and_never_to_another_computer() {
    // Since 194 the computer where one sits comes first. Of it the project is another one than the usual.
    for from in [0, 1] {
        let mut w = World { app: App::here(2, 1), ..World::new(2) };
        w.rest();
        let usual = w.all[0].spaces()[0];
        let shop = w.all[0].space("Shop");
        let (near, far) = (w.all[0].thread(shop, "Cart"), w.all[1].spaces()[0]);
        let far = w.all[1].thread(far, "Uploads");
        w.rest();
        w.app.desk.go(View::Thing([near, far][from]));
        let new = w.app.desk.new_tab(Strip::Agent);
        w.act();
        w.app.flush();
        // Only the tabs are left.
        w.app.disk.retain(|name, _| name == "places");
        w.app.die();
        w.app.desk.typed(new, "at once");
        w.app.desk.send(new, None);
        w.rest();
        assert_eq!((w.all[0].things().len(), w.all[1].things().len()), (2, 1), "from {from}");
        assert_eq!(w.app.desk.thing(new).unwrap().workspace, [shop, usual][from], "from {from}");
        assert_eq!(said(&w.rows(new)[0]).0, "at once");
    }
}

#[test]
fn a_thread_i_only_settled_is_not_an_empty_page_after_a_kill() {
    let mut w = World::new(2);
    let (here, there) = (w.all[0].spaces()[0], w.all[1].spaces()[0]);
    let new = w.page_in(here);
    w.act();
    w.app.flush();
    let empty_page = w.app.disk["places"].clone();
    w.app.desk.typed(new, "one");
    w.app.desk.send(new, None);
    w.rest();
    w.app.flush();
    w.app.desk.settle(new, true);
    w.act();
    // Killed with only this written down, and the tabs of before.
    w.app.disk.retain(|name, _| name.starts_with("slip-"));
    w.app.disk.insert("places".into(), empty_page);
    w.app.die();
    w.app.desk.choose_project(new, there);
    w.app.desk.typed(new, "two");
    w.app.desk.send(new, None);
    w.rest();
    assert_eq!((w.all[0].things().len(), w.all[1].things().len()), (1, 0));
    assert_eq!(w.all[0].file.items[&new].len(), 2);
}

#[test]
fn a_page_i_sent_from_is_a_thread_even_if_its_tab_is_from_before() {
    let mut w = World::new(2);
    let there = w.all[1].spaces()[0];
    let new = w.page_in(there);
    w.act();
    w.app.flush();
    let empty_page = w.app.disk["places"].clone();
    w.app.desk.typed(new, "one");
    w.app.desk.send(new, None);
    w.act();
    // Killed when the thread is made, and the message has no answer yet.
    let slip = |w: &World| String::from_utf8_lossy(&w.app.disk[&format!("slip-{new}")]).into_owned();
    while slip(&w).contains("\"make\"") {
        w.app.step(&mut w.all, 1, &mut w.rng);
        w.act();
        w.app.flush();
    }
    assert!(slip(&w).contains("\"say\""));
    w.app.disk.retain(|name, _| name.starts_with("slip-"));
    w.app.disk.insert("places".into(), empty_page);
    w.app.die();
    assert_eq!(w.app.desk.front(), View::Thing(new));
    w.app.desk.typed(new, "two");
    w.app.desk.send(new, None);
    w.rest();
    assert_eq!((w.all[0].things().len(), w.all[1].file.items[&new].len()), (0, 2));
}

#[test]
fn a_thread_that_waited_for_its_workspace_goes_out_behind_it() {
    let mut w = World::new(0);
    w.all.push(Engine::new("PC", 7));
    (w.all[0].calm, w.all[0].part) = (true, 1000);
    w.app = App::new(1, 1);
    let new = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.typed(new, "at once");
    w.app.desk.send(new, None);
    let making = |up: &Up| matches!(up, Up::Do(it) if matches!(it.act, Act::MakeWorkspace { .. }));
    while !w.app.ups.iter().any(making) {
        w.app.step(&mut w.all, 0, &mut w.rng);
        w.act();
    }
    // Killed with both on their way. Everything is said again, in order.
    w.app.die();
    w.rest();
    assert_eq!((w.names(), &*w.app.notes), (vec!["at once"], &[][..]));
}

#[test]
fn a_message_waits_until_it_is_known_where_its_thread_lives() {
    let mut w = World::new(2);
    let t = w.thread(1, "Uploads");
    for away in [false, true] {
        w.app.flush();
        w.app.disk.retain(|name, _| !name.starts_with("host-"));
        w.app.die();
        w.app.desk.typed(t, "at once");
        w.app.desk.send(t, None);
        w.act();
        // The other computer is there long before this one.
        while w.app.desk.computers()[0].reach != Reach::Here || w.app.step(&mut w.all[..1], 0, &mut w.rng) {
            w.app.step(&mut w.all[..1], 0, &mut w.rng);
            w.app.act(&mut w.all);
        }
        if away {
            w.app.desk.hear(&road(1), Down::Bye { words: "It is not answering.".into() });
            assert_eq!(w.app.desk.computers()[1].reach, Reach::Away);
        }
        w.rest();
        assert_eq!((w.all[1].file.items[&t].len(), &*w.app.notes), (1 + usize::from(away), &[][..]));
    }
}

#[test]
fn only_the_computer_that_has_a_thread_can_say_that_it_is_gone() {
    let mut w = World::new(2);
    let t = w.thread(1, "Uploads");
    w.app.desk.hear(&road(0), Down::Rows { rev: 99, rows: vec![Fact::Gone(Gone::Thing(t))], anew: false });
    w.rest();
    assert_eq!((w.app.desk.front(), w.tabs()), (View::Thing(t), [vec!["Uploads"], vec![]]));
}

#[test]
fn a_thread_i_am_deleting_is_still_in_the_list_of_last_time() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.app.desk.delete(t);
    w.act();
    let mut other = w.all[0].things()[0].clone();
    (other.id, other.name) = (ThingId(w.all[0].id()), "Another".into());
    w.app.desk.hear(&road(0), Down::Rows { rev: w.all[0].file.rev, rows: vec![Fact::Thing(other)], anew: false });
    assert_eq!(w.app.desk.entry(t), None);
    // Nobody knows yet whether the computer does it.
    w.app.desk.leave();
    w.act();
    w.app.flush();
    let kept: String =
        w.app.disk.iter().filter(|(n, _)| n.starts_with("host-")).map(|(_, b)| String::from_utf8_lossy(b)).collect();
    assert!(kept.contains("Another") && kept.contains("Uploads"));
}

#[test]
fn what_i_changed_never_looks_undone_after_a_kill() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.app.desk.go(View::Control);
    w.rest();
    // The list of last time, with the old name in it.
    w.app.close_and_open(&mut w.all);
    w.rest();
    w.app.desk.rename(t, "By me");
    w.act();
    while w.all[0].things()[0].name != "By me" {
        w.app.step(&mut w.all, 0, &mut w.rng);
    }
    w.app.die();
    while w.app.step(&mut w.all, 0, &mut w.rng) {
        w.act();
        assert_eq!(w.app.desk.entry(t).unwrap().name, "By me");
    }
}

#[test]
fn a_thread_deleted_elsewhere_gives_back_what_was_typed_for_it() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.app.desk.typed(t, "half a thought");
    w.rest();
    w.all[0].write(vec![Fact::Gone(Gone::Thing(t))], vec![]);
    w.rest();
    assert!(matches!(w.app.desk.front(), View::New(_)) && w.app.desk.needs() == [Need::Typed(t)]);
    w.app.desk.rescue(t);
    w.rest();
    let View::New(new) = w.app.desk.front() else { panic!("not on a new page") };
    assert_eq!((w.app.desk.paper(new).text, w.app.desk.needs().len()), ("half a thought", 0));
}

/// A chip that no word names is one still, wherever the words go.
#[test]
fn a_session_that_lay_in_the_box_as_a_chip_comes_back_with_the_words() {
    let mut w = World::new(1);
    let (t, other) = (w.thread(0, "Uploads"), w.thread(0, "Harbour"));
    w.app.desk.typed(t, "half a thought");
    w.app.desk.add_chip(t, other);
    w.app.desk.add_chip(t, other);
    w.app.desk.add_chip(t, t);
    w.rest();
    let calls = |w: &World, it: ThingId| {
        let files = w.app.desk.paper(it).files;
        files.iter().map(|it| w.app.desk.is_called(it)).collect::<Vec<_>>()
    };
    assert_eq!(calls(&w, t), ["Harbour"], "once, and never itself");
    w.all[0].write(vec![Fact::Gone(Gone::Thing(t))], vec![]);
    w.rest();
    w.app.desk.rescue(t);
    w.rest();
    let View::New(new) = w.app.desk.front() else { panic!("not on a new page") };
    assert_eq!((w.app.desk.paper(new).text, calls(&w, new)), ("half a thought", vec!["Harbour".to_owned()]));
}

#[test]
fn letters_that_only_found_the_way_are_no_draft() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.rest();
    // Beside a session and as a tab of its own.
    for beside in [true, false] {
        w.app.desk.go(View::Thing(t));
        let new = if beside { w.app.desk.split(Side::Right).unwrap() } else { w.app.desk.new_tab(Strip::Agent) };
        w.app.desk.typed(new, "uplo");
        w.app.desk.leaves(new);
        w.app.desk.go(View::Thing(t));
        w.rest();
        assert_eq!((w.app.desk.needs(), w.app.desk.paper(new).text), (&[][..], ""), "beside: {beside}");
        assert!(!w.app.desk.has_tab(View::New(new)));
    }
}

#[test]
fn a_half_that_i_close_keeps_my_words_without_asking_for_me() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.app.desk.go(View::Thing(t));
    w.rest();
    let new = w.app.desk.split(Side::Right).unwrap();
    w.app.desk.typed(new, "half a thought");
    let pane = w.app.desk.tab().unwrap().at;
    w.app.desk.close_pane(pane);
    w.rest();
    assert!(!w.app.desk.has_tab(View::New(new)) && w.app.desk.needs().is_empty());
    // As every tab that was closed, also after a new start.
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert!(w.app.desk.needs().is_empty());
    w.app.desk.run(Command::Reopen);
    assert_eq!((w.app.desk.front(), w.app.desk.paper(new).text), (View::New(new), "half a thought"));
}

#[test]
fn an_old_copy_of_the_file_takes_everything_newer_with_it() {
    let mut w = World::new(1);
    let t = w.thread(0, "One");
    w.all[0].add(t, Body::Words { text: "kept".into(), done: true });
    w.all[0].back_up();
    w.all[0].add(t, Body::Words { text: "lost".into(), done: true });
    let space = w.all[0].spaces()[0];
    w.all[0].thread(space, "Two");
    w.rest();
    assert_eq!((w.names(), w.rows(t).len()), (vec!["Two"], 2));
    w.all[0].go_back();
    w.rest();
    assert_eq!((w.tabs(), w.names().len(), w.rows(t).len()), ([vec!["One"], vec![]], 0, 1));
}

#[test]
fn what_changes_after_an_old_copy_is_not_missed() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    for text in ["One", "Two", "Three"] {
        w.all[0].add(t, words(text));
    }
    w.all[0].back_up();
    // A start leaves room in the numbers, so what is lost has higher ones than what comes after the old copy.
    w.all[0].restart();
    for n in 0..20 {
        w.all[0].add(t, words(&format!("Lost {n}")));
    }
    w.rest();
    w.all[0].part = 1;
    w.all[0].go_back();
    w.rest();
    assert_eq!(w.rows(t).len(), 3);
    // It changes far above the newest: once while the line is broken, once while the person is somewhere else.
    w.all[0].page = 1;
    let change = |w: &mut World, text: &str| {
        let mut first = w.all[0].file.items[&t][0].clone();
        first.body = words(text);
        w.all[0].write(vec![], vec![first]);
    };
    w.away(0);
    change(&mut w, "New");
    w.rest();
    assert_eq!(w.rows(t), ["New", "Two", "Three"].map(|text| Is::Words { text, live: false }));
    w.app.desk.go(View::Control);
    w.rest();
    change(&mut w, "Newer");
    w.app.desk.go(View::Thing(t));
    w.rest();
    assert_eq!(w.rows(t), ["Newer", "Two", "Three"].map(|text| Is::Words { text, live: false }));
}

#[test]
fn half_an_answer_from_before_an_old_copy_leaves_nothing_behind() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let space = w.all[0].spaces()[0];
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    w.all[0].add(t, words("Kept"));
    for of_the_list in [false, true] {
        w.rest();
        w.all[0].back_up();
        w.away(0);
        if of_the_list {
            for n in 1..4 {
                w.all[0].thread(space, &format!("Lost {n}"));
            }
        } else {
            for n in 1..4 {
                w.all[0].add(t, words(&format!("Lost {n}")));
            }
        }
        w.all[0].part = 1;
        // The line breaks when a part of it is here, and then the old file is put back.
        while w.names().is_empty() && w.rows(t).len() < 2 {
            assert!(w.app.step(&mut w.all, 0, &mut w.rng));
            w.act();
        }
        w.away(0);
        w.all[0].go_back();
        w.rest();
        assert_eq!((w.names().len(), w.rows(t).len()), (0, 1), "the list: {of_the_list}");
    }
}

#[test]
fn only_the_owner_can_accept_or_refuse_an_edit() {
    let no = Outcome::No(No { code: NoCode::Failed, words: "No room".into() });
    for outcome in [Outcome::Ok, no.clone()] {
        let mut w = World::new(2);
        let t = w.thread(0, "Before");
        let d = &mut w.app.desk;
        d.rename(t, "After");
        let id = d
            .take()
            .into_iter()
            .find_map(|out| match out {
                Out::Say { up: Up::Do(it), .. } if matches!(it.act, Act::Rename { .. }) => Some(it.id),
                _ => None,
            })
            .unwrap();
        d.hear(&road(1), Down::Done { id, outcome });
        d.take();
        assert_eq!(d.thing(t).unwrap().name, "After");
        // The owner can still refuse. A stray refusal must not even queue a second send.
        d.pin(t, true);
        assert!(!d.take().iter().any(|out| matches!(out, Out::Say { up: Up::Do(it), .. } if it.id == id)));
        d.hear(&road(0), Down::Done { id, outcome: no.clone() });
        d.take();
        assert_eq!(d.thing(t).unwrap().name, "Before");
    }
}

#[test]
fn a_replacement_cannot_take_the_outgoing_queue() {
    let mut w = World::new(2);
    let t = w.thread(0, "Before");
    let here = road(0);
    let welcome =
        |c: &Engine| Down::Welcome { protocol: PROTOCOL, host: c.me.clone(), start: c.start, nova: ThingId(c.me.id.0) };
    let d = &mut w.app.desk;
    d.rename(t, "After");
    d.let_agents(0, Rights::Reads);
    d.make_project(1, "Elsewhere", None);
    // The application has not yet taken any of these.
    d.hear(&here, welcome(&Engine::new("Replacement", 90)));
    let says = |d: &mut Desk, at| {
        d.take()
            .into_iter()
            .filter_map(|out| match out {
                Out::Say { road: to, up: Up::Do(it) } if to == road(at) => Some(it.act),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let mut other = false;
    for out in d.take() {
        if let Out::Say { road: to, up } = out {
            if to == here {
                assert!(!matches!(up, Up::Do(_) | Up::Open { .. } | Up::Close { .. }), "{up:?}");
            } else {
                other |= matches!(up, Up::Do(Do { act: Act::MakeWorkspace { .. }, .. }));
            }
        }
    }
    assert!(other);
    d.hear(&here, welcome(&w.all[0]));
    let sent = says(d, 0);
    assert_eq!(sent.iter().filter(|a| matches!(a, Act::Rename { .. })).count(), 1);
    assert_eq!(sent.iter().filter(|a| matches!(a, Act::Rights(Rights::Reads))).count(), 1);
    d.hear(&here, welcome(&w.all[0]));
    assert!(says(d, 0).is_empty(), "the link already has them");
}

// Only the owner can say the target is missing.
fn round_trip(change: impl Fn(&mut Desk, ThingId)) -> (World, ThingId) {
    let mut w = World::new(1);
    let t = w.thread(0, "Before");
    change(&mut w.app.desk, t);
    w.act();
    w.away(0);
    let mut other = Engine::new("Replacement", 90);
    other.calm = true;
    std::mem::swap(&mut w.all[0], &mut other);
    w.rest();
    assert!(w.all[0].things().iter().all(|it| it.id != t));
    w.away(0);
    w.all[0] = other;
    w.rest();
    (w, t)
}

#[test]
fn a_replacement_cannot_cancel_what_i_changed() {
    type Does = fn(&mut Desk, ThingId);
    type Stands = fn(&Thing) -> bool;
    let all: [(&str, Does, Stands); 4] = [
        ("renamed", |d, t| d.rename(t, "After"), |it| it.name == "After"),
        ("pinned", |d, t| d.pin(t, true), |it| it.pinned),
        ("in a group", |d, t| d.put_in_group(t, Some("Reading")), |it| it.group.as_deref() == Some("Reading")),
        ("settled", |d, t| d.settle(t, true), |it| it.settled),
    ];
    for (what, does, is) in all {
        let (w, t) = round_trip(does);
        assert!(w.all[0].things().iter().any(|it| it.id == t && is(it)), "{what}");
    }
}

#[test]
fn a_replacement_leaves_line_notes_in_the_box() {
    let note = LineNote { words: "Keep this".into(), ..LineNote::default() };
    let (mut w, t) = round_trip(|d, t| d.write_on(t, vec![note.clone()]));
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(w.app.desk.notes(t), [note]);
}

#[test]
fn a_replacement_cannot_answer_for_a_goal_on_the_original_computer() {
    let ask = AskId::new();
    let (w, _) = round_trip(|d, t| d.begin_goal(t, ask, "cargo test".into(), 5, 10));
    let goals = w
        .app
        .ups
        .iter()
        .filter_map(|up| match up {
            Up::Do(it) if matches!(it.act, Act::Goal { ask: id, .. } if id == ask) => Some(it.id),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(goals.len(), 2);
    assert_eq!(goals[0], goals[1]);
}

/// When its computer goes away, who helps there stays in sight with the name of that computer and since when. How many they
/// are stands in the list, so a second one is told there as well.
#[test]
fn helpers_on_a_computer_that_is_away_stay_as_they_were_last_seen() {
    let mut w = World::new(2);
    let t = w.thread(1, "The letter");
    let space = w.all[1].spaces()[0];
    let works = Mark::Working { work: Work::Run };
    w.all[1].change(t, |it| it.mark = works);
    let one = |w: &mut World, name: &str| {
        let it = ThingId(w.all[1].id());
        w.app.shows.clear();
        // It begins at work.
        let new = Thing::new(it, space, Kind::Thread { pick: None }, name.into(), w.all[1].now);
        w.all[1].put(Thing { from: Some(t), inside: true, mark: works, ..new });
        w.rest();
        assert!(w.app.shows.contains(&Show::Thing(t)), "the list does not hear of {name}: {:?}", w.app.shows);
    };
    one(&mut w, "Till");
    one(&mut w, "Letter");
    let says = |w: &World| w.app.desk.helping(t).into_iter().map(|it| (it.does, it.away)).collect::<Vec<_>>();
    assert_eq!(says(&w), [("Till".into(), None), ("Letter".into(), None)]);
    w.away(1);
    let all = says(&w);
    assert!(
        all.len() == 2
            && all.iter().all(|it| it.1.as_ref().is_some_and(|it| it.says() == "Desktop 2 is offline" && it.seen > 0)),
        "{all:?}"
    );
}

/// Every place has the same words for a computer that is away: who, since when, and what that means for what one sends.
#[test]
fn a_computer_that_is_away_is_told_in_one_sentence() {
    let (mut w, t) = two(false);
    assert_eq!(w.app.desk.absent_from(t), None);
    w.app.desk.hear(&road(1), Down::Bye { words: nova_model::AWAY.into() });
    let it = w.app.desk.absent_from(t).unwrap();
    assert_eq!(Some(&it), w.app.desk.absent_at(&road(1)).as_ref());
    assert_eq!((&*it.nick, it.seen), ("Desktop 2", w.app.desk.computer_at(&road(1)).unwrap().seen));
    assert_eq!(it.tells(0), "Desktop 2 is offline. Messages will be sent when it's back online");
    assert_eq!(
        it.tells(5 * 60_000),
        "Desktop 2 is offline, last seen 5 min ago. Messages will be sent when it's back online"
    );
    // One that answers and lets nobody in has said why.
    w.app.desk.hear(&road(1), Down::Bye { words: "It is not open to you.".into() });
    assert_eq!(w.app.desk.absent_from(t).unwrap().tells(0), "Desktop 2 is offline. It is not open to you");
}

/// An engine says "this computer" and means its own. Read at another one that was the wrong one: the Laptop said of the Desk
/// "Nova was stopped on this computer".
#[test]
fn what_another_computer_says_of_itself_is_not_said_of_this_one() {
    for (at, stopped, lacks, offline) in [
        (0, "Nova was stopped on this computer", "Codex isn't installed on this computer", "Is this computer online?"),
        (1, "Nova was stopped there", "Codex isn't installed on Desktop 2", "Is Desktop 2 online?"),
    ] {
        let mut w = World { app: App::here(2, 1), ..World::new(2) };
        w.rest();
        let t = w.thread(at, "Refunds");
        let offline_says = "No connection to the model. Is this computer online?";

        // What stands still there, and why.
        let id = DecisionId(w.all[at].id());
        let it = Decision::new(id, "trouble", "Codex isn't installed on this computer", offline_says, w.app.now);
        // What a person or an agent wrote stays as it was written.
        let asks = DecisionId(w.all[at].id());
        let asked = Decision::new(asks, "agent", "Is it on this computer?", "", w.app.now);
        w.all[at].write(vec![nova_model::Row::Decision(it), nova_model::Row::Decision(asked)], vec![]);
        w.rest();
        let it = w.app.desk.decision(id).unwrap();
        assert!(it.title == lacks && it.why.ends_with(offline), "{it:?}");
        assert_eq!(w.app.desk.decision(asks).unwrap().title, "Is it on this computer?");

        // What it refuses.
        w.app.desk.take();
        let id = w.app.desk.signs_out(at, "claude").unwrap();
        let no = No { code: NoCode::Invalid, words: "Codex isn't installed on this computer".into() };
        let road = w.app.road(at);
        w.app.desk.hear(&road, Down::Done { id, outcome: Outcome::No(no) });
        assert_eq!(w.app.desk.signed_out(), [(id, Err(lacks.to_owned()))]);

        // And why it went.
        w.app.desk.hear(&road, Down::Bye { words: "Nova was stopped on this computer. Restart to go on.".into() });
        let says = w.app.desk.absent_from(t).unwrap().tells(0);
        assert!(says.ends_with(&format!("{stopped}. Restart to go on")), "{says}");
    }
}

/// Each kind asks where the person is, once, and says whether that is in Nova.
#[test]
fn whatever_calls_asks_first_where_the_person_is() {
    let mut w = World::new(2);
    let both = [w.thread(1, "The letter"), w.thread(0, "The till")];
    w.app = App::here(2, 0);
    w.rest();
    assert_eq!((w.app.desk.came_unasked(), w.app.desk.asks_who_tells(0, true)), (false, None), "nothing came");
    for (t, on) in both.into_iter().zip([1, 0]) {
        w.all[on].change(t, |it| it.mark = Mark::Asks);
        w.rest();
        let of = nova_desk::notice::About::Need(nova_desk::Need::Asks(t));
        let it = w.app.desk.tells().into_iter().find(|it| it.0 == of).unwrap();
        assert_eq!((w.app.desk.tells_here(it), w.app.desk.came_unasked()), (None, true));
        w.app.desk.take();
        w.app.desk.asks_who_tells(7, true);
        let asked = |out: &Out| match out {
            Out::Say {
                up: Up::Get { get: Get::Inbox(nova_model::brain::AskBrain::Tells { idle, front, .. }), .. },
                ..
            } => Some((*idle, *front)),
            _ => None,
        };
        assert_eq!(w.app.desk.take().iter().filter_map(asked).collect::<Vec<_>>(), [(7, true)]);
        assert!(!w.app.desk.came_unasked());
    }
}

/// Who only reads in a room of somebody else sends nothing, so nothing of theirs waits.
#[test]
fn who_only_reads_in_a_room_is_not_told_that_something_waits() {
    let (mut w, t) = guest();
    w.app.desk.hear(&road(1), Down::Bye { words: nova_model::AWAY.into() });
    let it = w.app.desk.absent_from(t).unwrap();
    assert!(!it.waits && it.tells(0) == format!("{} is offline", it.nick), "{it:?}");
}

/// And who writes there is.
#[test]
fn who_writes_in_a_room_is_told_that_it_waits() {
    use nova_model::rooms::{Guest, May, Person, Room, See};
    let who = |n: u128, name: &str| Person { id: PersonId(uuid::Uuid::from_u128(n)), name: name.into() };
    for (may, waits) in [(May::Read, false), (May::Write, true), (May::Ask, true)] {
        let (mut w, t) = guest();
        let guests = vec![Guest { workspace: false, who: who(2, "Guest"), may, see: See::All, came: 1 }];
        let (id, owner, me) = (RoomId::of(t), who(1, "Owner"), Some(guests[0].who.id));
        let room = Room { id, rev: 0, thing: t, owner, guests, shared: vec![], agents: None, open: vec![], me };
        w.all[1].write(vec![nova_model::Row::Room(room)], vec![]);
        w.rest();
        w.app.desk.hear(&road(1), Down::Bye { words: nova_model::AWAY.into() });
        assert_eq!(w.app.desk.absent_from(t).unwrap().waits, waits, "{may:?}");
    }
}

/// One sits at this computer, so of it only the engine can be gone.
#[test]
fn the_computer_one_sits_at_is_never_away() {
    let mut d = Desk::open([], 1_750_000_000_000, [1; 16]);
    d.link(HERE);
    d.hear(HERE, Down::Bye { words: nova_model::AWAY.into() });
    let it = d.absent_at(HERE).unwrap();
    assert!(it.engine && it.says() == words::ENGINE_AWAY, "{it:?}");
}

/// The list stands there until the person goes to one, and from then on only they change that. What is typed for one waits
/// there. A talk that stands in the place of the list is loaded and read as any other, and those in the list are not.
#[test]
fn whom_one_looks_at_in_the_list_only_the_person_changes() {
    let mut w = World::new(1);
    let t = w.thread(0, "The letter");
    let [till, stock, mail] = ["Till", "Stock", "Mail"].map(|name| {
        let it = w.thread_behind(name);
        w.all[0].change(it, |it| (it.from, it.mark) = (Some(t), Mark::Fresh));
        it
    });
    w.rest();
    w.app.desk.focus(true);
    w.app.desk.go(View::Thing(t));
    w.app.desk.view_beside(t, View::Helpers(t));
    let seen = |w: &mut World| {
        w.act();
        w.rest();
        [till, stock, mail].map(|it| w.app.desk.thing(it).unwrap().mark == Mark::Seen)
    };
    assert_eq!((seen(&mut w), w.app.desk.looked_at(t)), ([false; 3], None), "the list stands there");
    w.app.desk.looks_at_helper(t, Some(till));
    assert_eq!(seen(&mut w), [true, false, false]);
    assert!(w.app.desk.around(till).loaded);
    w.app.desk.typed(till, "Yes, and");
    w.asks(0, mail, "Which mail?");
    w.all[0].change(stock, |it| it.mark = Mark::Stopped);
    w.rest();
    assert_eq!(w.app.desk.looked_at(t), Some(till));
    w.app.desk.looks_at_helper(t, Some(stock));
    w.app.desk.typed(stock, "The bl");
    w.app.desk.looks_at_helper(t, None);
    assert_eq!([stock, till].map(|it| w.app.desk.paper(it).text.to_owned()), ["The bl", "Yes, and"]);
    w.app.desk.looks_at_helper(t, Some(till));
    w.all[0].delete(till);
    w.rest();
    assert_eq!(w.app.desk.looked_at(t), None, "one that is gone is not looked at");
}

/// Who needs the person is first, those at work stand as they were sent, and those that are over are last, as they were sent, too.
/// Each says in one word what it does.
#[test]
fn the_list_of_helpers_has_one_order_and_one_word_for_each() {
    let mut w = World::new(1);
    let t = w.thread(0, "The letter");
    let works = |work| Mark::Working { work };
    let all = [
        ("Old", Mark::Seen, "Fine.", "Done"),
        ("Till", works(Work::Think), "", "Thinking"),
        ("Bank", Mark::Stopped, "No answer", "Failed"),
        ("Stock", works(Work::Read), "Reading stock.ts", "Reading"),
        ("Mail", works(Work::Write), "Editing mail.ts", "Writing"),
        ("Shop", works(Work::Run), "Running cargo test", "Testing"),
        ("Page", works(Work::Run), "Running cat test.txt", "Working"),
        ("Phone", works(Work::Think), "", "Waiting"),
        ("Letter", Mark::Asks, "", "Needs you"),
    ];
    for (name, mark, line, says) in all {
        w.all[0].now += 1_000;
        let it = w.thread_behind(name);
        w.all[0].change(it, |it| {
            (it.from, it.mark, it.line, it.waits) = (Some(t), mark, line.into(), says == "Waiting");
        });
    }
    w.rest();
    let d = &w.app.desk;
    let list: Vec<_> = d.helpers_in_order(t).into_iter().map(|it| (d.word_of(&it), it.does)).collect();
    let order = ["Letter", "Bank", "Till", "Stock", "Mail", "Shop", "Page", "Phone", "Old"];
    let says = |name: &str| all.iter().find(|it| it.0 == name).unwrap().3;
    assert_eq!(list, order.map(|it| (says(it), it.to_owned())));
    // Once that is decided it is over like the others.
    let bank = d.helpers_of(t).into_iter().find(|it| it.does == "Bank").unwrap().thing.unwrap();
    w.app.desk.settle(bank, true);
    let last = w.app.desk.helpers_in_order(t).pop().unwrap();
    assert_eq!((w.app.desk.word_of(&last), &*last.does), ("Dismissed", "Bank"));
}

/// "Helpers in the talk that are done still say what they did last ("Editing letter.md")" (#730). The call that sent it is over
/// before its own row knows that.
#[test]
fn a_helper_that_is_done_does_not_say_what_it_did_last() {
    for (out, says) in [("", ""), ("The letter is written.", "The letter is written.")] {
        let mut w = World::new(1);
        let t = w.thread(0, "The letter");
        let it = w.thread_behind("Letter");
        w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Think });
        w.all[0].change(it, |it| {
            (it.from, it.inside, it.mark) = (Some(t), true, Mark::Working { work: Work::Write });
            it.line = "Editing letter.md".into();
        });
        let run = Some(RunId(w.all[0].id()));
        for state in [CallState::Running, CallState::Done] {
            let over = state == CallState::Done;
            let out = if over { out.into() } else { String::new() };
            let call =
                Call { tool: Tool::Agent, target: "Letter".into(), helper: Some(it), state, out, ..Call::default() };
            let item = w.all[0].item(t, run, Body::Call(call));
            w.all[0].write(vec![], vec![item]);
            w.app.desk.go(View::Thing(t));
            w.rest();
            let all = w.app.desk.helping(t);
            let one = all.last().unwrap();
            assert_eq!(one.took.is_some(), over);
            assert_eq!(one.line, if over { says } else { "Editing letter.md" });
        }
    }
}

/// One goes on without a helper that failed. In the picture of that press it is no failure any more: not in the list, not over the
/// box, not in the block of the talk and not in a count, whoever started it. The same is there after a restart.
#[test]
fn a_helper_that_one_goes_on_without_is_no_failure_anywhere() {
    for inside in [false, true] {
        let mut w = World::new(1);
        let t = w.thread(0, "The letter");
        let [till, bank] = ["Till", "Bank"].map(|name| {
            w.all[0].now += 1_000;
            let it = w.thread_behind(name);
            w.all[0].change(it, |it| {
                (it.from, it.inside, it.mark, it.line) = (Some(t), inside, Mark::Stopped, "No answer".into());
            });
            it
        });
        for it in [till, bank] {
            let did = tools::Did {
                sign_in: None,
                drew: None,
                sorted: None,
                leads: None,
                shown: false,
                url: None,
                what: tools::What::Helper,
                thing: Some(it),
                name: "One".into(),
                no: None,
                picture: None,
                set: None,
                said: Some(nova_model::Sending { id: ItemId::new(), line: "Look".into(), waits: true }),
            };
            w.all[0].add(t, Body::Did(did));
        }
        w.app.desk.go(View::Thing(t));
        w.rest();
        let list = |w: &World| {
            let d = &w.app.desk;
            d.helpers_in_order(t).into_iter().map(|it| (it.does.clone(), d.word_of(&it))).collect::<Vec<_>>()
        };
        let over = |w: &World| w.app.desk.helping(t).into_iter().map(|it| it.thing).collect::<Vec<_>>();
        let block = |w: &World| {
            let d = &w.app.desk;
            let row = (0..d.rows(t)).filter_map(|at| d.row(t, at)).find(|it| matches!(it.is, Is::Job { .. })).unwrap();
            let job = d.job(t, row.id, true);
            let next = job.crew.iter().map(|it| it.next(t).len()).collect::<Vec<_>>();
            (job.ends.failed, job.ends.done(), next)
        };
        assert_eq!(list(&w), [("Till".into(), "Failed"), ("Bank".into(), "Failed")]);
        assert_eq!(block(&w), (2, 0, vec![2, 2]));

        w.app.shows.clear();
        w.app.desk.settle(till, true);
        // The press alone: its engine has not heard of it yet.
        let now = |w: &World, when: &str| {
            assert_eq!(list(w), [("Bank".into(), "Failed"), ("Till".into(), "Dismissed")], "{inside} {when}");
            assert!(!over(w).contains(&Some(till)), "{inside} {when}");
            let sign = |id| w.app.desk.entry(id).unwrap().sign;
            assert_eq!((sign(till), sign(bank)), (Sign::None, Sign::Stopped), "{inside} {when}: its tab");
            assert_eq!(block(w), (1, 0, vec![0, 2]), "{inside} {when}");
        };
        now(&w, "at once");
        w.act();
        assert!(w.app.shows.contains(&Show::Thing(t)), "{inside}: its session is not drawn again: {:?}", w.app.shows);
        w.rest();
        now(&w, "when the engine has it");
        w.app.close_and_open(&mut w.all);
        w.app.desk.go(View::Thing(t));
        w.rest();
        now(&w, "after a restart");

        // Who works again is one like the others.
        w.all[0]
            .change(till, |it| (it.mark, it.settled, it.without) = (Mark::Working { work: Work::Think }, false, false));
        w.rest();
        assert_eq!(list(&w), [("Bank".into(), "Failed"), ("Till".into(), "Thinking")]);
    }
}

/// The calls of a program say how each helper ended. Of one that somebody goes on without the line over them counts no failure,
/// and its own line has none.
#[test]
fn the_line_over_helpers_counts_no_failure_that_is_decided() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let all = ["Till", "Bank"].map(|name| {
        let it = w.thread_behind(name);
        w.all[0].change(it, |it| (it.from, it.inside, it.mark) = (Some(t), true, Mark::Stopped));
        let call = Call {
            tool: Tool::Agent,
            target: name.into(),
            helper: Some(it),
            state: CallState::Failed,
            out: "No answer".into(),
            ..Call::default()
        };
        let item = w.all[0].item(t, run, Body::Call(call));
        w.all[0].write(vec![], vec![item]);
        it
    });
    // While nothing is said behind them they are the work that goes on.
    let says = w.all[0].item(t, run, Body::Words { text: "That is all.".into(), done: true });
    w.all[0].write(vec![], vec![says]);
    w.app.desk.go(View::Thing(t));
    w.rest();
    let line = |w: &World| {
        let at = |it: &Is| if let Is::Rest { about, .. } = it { Some(about.to_string()) } else { None };
        w.rows(t).iter().find_map(at).unwrap()
    };
    assert_eq!(line(&w), "0 of 2 helpers done, 2 failed");
    let id = w.app.desk.row_ids(t).next().unwrap().0;
    w.app.desk.unfold(t, id);
    w.app.desk.settle(all[0], true);
    for when in ["at once", "when the engine has it"] {
        w.act();
        assert_eq!(line(&w), "0 of 2 helpers done, 1 failed, 1 dismissed", "{when}");
        let of = |it| if let Is::Work(it) = it { Some((it.wrong.is_some(), it.result.to_owned())) } else { None };
        let each: Vec<_> = w.rows(t).into_iter().filter_map(of).collect();
        assert_eq!(each, [(false, "Dismissed".into()), (true, String::new())], "{when}");
        w.rest();
    }
}

/// The turn is over and put away, and its line says what failed. Of one that is set aside it says that no more, and opened it says so.
#[test]
fn a_helper_that_is_set_aside_after_the_turn_is_no_failure_any_more() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    let mut all = vec![];
    for name in ["Till", "Bank", "Phone"] {
        let bad = name != "Phone";
        let it = w.thread_behind(name);
        let mark = if bad { Mark::Stopped } else { Mark::Idle };
        w.all[0].change(it, |it| (it.from, it.inside, it.mark) = (Some(t), true, mark));
        let state = if bad { CallState::Failed } else { CallState::Done };
        let call = Call { tool: Tool::Agent, target: name.into(), helper: Some(it), state, ..Call::default() };
        let item = w.all[0].item(t, run, Body::Call(call));
        w.all[0].write(vec![], vec![item]);
        all.push(it);
    }
    let ends = Ended { why: Why::Done, took: 9_000, ..Ended::default() };
    for body in [Body::Words { text: "That is all.".into(), done: true }, Body::Ended(ends)] {
        let item = w.all[0].item(t, run, body);
        w.all[0].write(vec![], vec![item]);
    }
    w.app.desk.go(View::Thing(t));
    w.app.desk.stand(t, u64::MAX);
    w.rest();
    let lines = |w: &World| {
        let one = |it: Is| match it {
            Is::Quiet { says, figure, wrong, .. } => Some((says.to_owned(), figure.to_owned(), wrong)),
            Is::Work(it) => Some((format!("{} {}", it.verb, it.thing), it.result.to_owned(), it.wrong.is_some())),
            _ => None,
        };
        w.rows(t).into_iter().filter_map(one).collect::<Vec<_>>()
    };
    let line = |says: &str, figure: &str, wrong| (says.to_owned(), figure.to_owned(), wrong);
    let ids = |w: &World| w.app.desk.row_ids(t).map(|it| it.0).collect::<Vec<_>>();
    assert_eq!(reds(&w, t), ["Asked 3 helpers: 2 failed"]);
    let stood = ids(&w).len();
    // One of two: the other one still failed. And the last one: nothing under it moves.
    for (one, red) in [(all[0], &["Asked 3 helpers: 1 failed"][..]), (all[1], &[])] {
        w.app.desk.settle(one, true);
        for when in ["at once", "when the engine has it"] {
            w.act();
            assert_eq!(
                (reds(&w, t), ids(&w).len()),
                (red.iter().map(|it| (*it).to_owned()).collect(), stood),
                "{when}"
            );
            w.rest();
        }
    }
    // The whole turn opens into each of them.
    let fold = ids(&w)[w.rows(t).iter().position(|it| matches!(it, Is::Fold { .. })).unwrap()];
    w.app.desk.unfold(t, fold);
    w.act();
    // They share a line there, as they did while they worked.
    let who = ids(&w)[w.rows(t).iter().position(|it| matches!(it, Is::Rest { .. })).unwrap()];
    w.app.desk.unfold(t, who);
    w.act();
    let each = [("Asked Till", "Dismissed"), ("Asked Bank", "Dismissed"), ("Asked Phone", "")];
    assert_eq!(lines(&w), each.map(|it| line(it.0, it.1, false)));
    // One that works again and fails is a failure like any other.
    w.app.desk.unfold(t, fold);
    w.app.desk.settle(all[0], false);
    w.rest();
    assert_eq!(reds(&w, t), ["Asked 3 helpers: 1 failed"]);
}

/// It opens by itself while they work, and folds when the window says that nobody is disturbed. What the person chose stays,
/// also after a restart.
#[test]
fn those_who_help_stand_open_while_they_work_and_fold_when_all_are_done() {
    use nova_model::Sending;
    // One block of three, which work.
    let begins = || {
        let mut w = World::new(1);
        let a = w.thread(0, "Checkout");
        let who = ["Till", "Prices", "Phone"].map(|name| w.thread(0, name));
        for it in who {
            w.all[0].change(it, |it| (it.from, it.mark) = (Some(a), Mark::Working { work: Work::Run }));
        }
        w.app.desk.go(View::Thing(a));
        w.act();
        let run = Some(RunId::new());
        for it in who {
            let said = Some(Sending { id: ItemId::new(), line: "Look".into(), waits: true });
            let (drew, sorted, no, picture, set) = (None, None, None, None, None);
            let what = tools::What::Helper;
            let did = tools::Did {
                sign_in: None,
                drew,
                sorted,
                leads: None,
                shown: false,
                url: None,
                what,
                thing: Some(it),
                name: "Then".into(),
                no,
                picture,
                set,
                said,
            };
            let it = w.all[0].item(a, run, Body::Did(did));
            w.all[0].write(vec![], vec![it]);
        }
        w.rest();
        (w, a, who)
    };
    let row = |w: &World, a| {
        let mut all = (0..w.app.desk.rows(a)).map(|at| w.app.desk.row(a, at).unwrap());
        all.find_map(|it| if let Is::Job { open, .. } = it.is { Some((it.id, open)) } else { None }).unwrap()
    };
    let ends = |w: &mut World, all: &[ThingId], mark| {
        for it in all {
            w.all[0].change(*it, |it| it.mark = mark);
        }
        w.rest();
    };
    let names = |w: &World, a| {
        let crew = w.app.desk.job(a, row(w, a).0, true).crew;
        crew.into_iter().map(|it| it.does).collect::<Vec<_>>()
    };

    let (mut w, a, who) = begins();
    let id = row(&w, a).0;
    assert!(row(&w, a).1, "open while they work");
    // Whoever asks, fails or is done keeps the place in which it was sent.
    ends(&mut w, &who[..1], Mark::Seen);
    ends(&mut w, &who[2..], Mark::Asks);
    assert_eq!(names(&w, a), ["Till", "Prices", "Phone"]);
    w.app.desk.fold_block(a, id);
    assert!(row(&w, a).1, "nobody folds it while one works or asks");
    ends(&mut w, &who, Mark::Seen);
    assert_eq!((row(&w, a).1, w.app.desk.may_fold(a, id)), (true, true), "it waits for the window");
    w.app.desk.fold_block(a, id);
    assert_eq!((row(&w, a).1, w.app.desk.may_fold(a, id)), (false, false));
    // Whom one sends on goes on in it.
    ends(&mut w, &who[..1], Mark::Working { work: Work::Run });
    assert!(row(&w, a).1);

    // The person folded it while they work, and it stays so. Opened, it stays open when all are done.
    let (mut w, a, who) = begins();
    let id = row(&w, a).0;
    w.app.desk.unfold(a, id);
    w.rest();
    assert!(!row(&w, a).1);
    ends(&mut w, &who[..1], Mark::Seen);
    assert!(!row(&w, a).1, "news of one does not open it again");
    w.app.desk.unfold(a, id);
    ends(&mut w, &who, Mark::Seen);
    assert_eq!((row(&w, a).1, w.app.desk.may_fold(a, id)), (true, false));
    let kept = w.app.desk.chosen_blocks().to_vec();
    assert_eq!(kept, [(id.item, true)]);
    w.app.desk.knows_blocks(vec![]);
    assert!(w.app.desk.may_fold(a, id), "nobody chose: it may fold");
    w.app.desk.knows_blocks(kept);
    assert!(row(&w, a).1);

    // They finish while another talk is in front: it is folded when one comes back, and nothing moves.
    let (mut w, a, who) = begins();
    let id = row(&w, a).0;
    let other = w.thread(0, "Another");
    w.app.desk.go(View::Thing(other));
    w.act();
    w.rest();
    ends(&mut w, &who, Mark::Seen);
    w.app.desk.go(View::Thing(a));
    w.act();
    w.rest();
    assert_eq!((row(&w, a).1, w.app.desk.may_fold(a, id)), (false, false));
    // And the other way round: they were sent on meanwhile, and it stands open from the first picture on.
    w.app.desk.go(View::Thing(other));
    w.act();
    w.rest();
    ends(&mut w, &who, Mark::Working { work: Work::Run });
    w.app.desk.go(View::Thing(a));
    w.act();
    assert!(row(&w, a).1);
    w.rest();

    // One that failed keeps it open until the person begins something else. One that they stopped does not.
    let (mut w, a, who) = begins();
    let id = row(&w, a).0;
    ends(&mut w, &who, Mark::Seen);
    ends(&mut w, &who[1..2], Mark::Stopped);
    assert_eq!((row(&w, a).1, w.app.desk.may_fold(a, id)), (true, false));
    w.all[0].add(a, Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.all[0].now += 1_000;
    let (files, answers) = (vec![], vec![]);
    let text = "Something else".into();
    w.all[0].add(
        a,
        Body::Said(Said {
            by: Who::Me,
            text,
            files,
            pick: None,
            sent: Sent::Taken,
            answers,
            left_out: false,
            chosen: vec![],
        }),
    );
    w.rest();
    assert_eq!((row(&w, a).1, w.app.desk.may_fold(a, id)), (true, true));
    w.app.desk.fold_block(a, id);
    assert!(!row(&w, a).1);
}

/// A talk in sight with one block of so many who help, all at work.
fn one_block(many: usize) -> (World, ThingId, Vec<ThingId>) {
    let mut w = World::new(1);
    let a = w.thread(0, "Checkout");
    let who: Vec<_> = (0..many).map(|n| w.thread(0, &format!("Part {n}"))).collect();
    for it in &who {
        w.all[0].change(*it, |it| (it.from, it.mark) = (Some(a), Mark::Working { work: Work::Run }));
    }
    w.app.desk.go(View::Thing(a));
    w.act();
    let run = Some(RunId::new());
    for it in &who {
        let said = Some(nova_model::Sending { id: ItemId::new(), line: "Look".into(), waits: true });
        let (drew, sorted, no, picture, set) = (None, None, None, None, None);
        let what = tools::What::Helper;
        let did = tools::Did {
            sign_in: None,
            drew,
            sorted,
            leads: None,
            shown: false,
            url: None,
            what,
            thing: Some(*it),
            name: "Then".into(),
            no,
            picture,
            set,
            said,
        };
        let it = w.all[0].item(a, run, Body::Did(did));
        w.all[0].write(vec![], vec![it]);
    }
    w.rest();
    (w, a, who)
}

/// Eight have a line: whoever needs the person or failed, those at work, those that are done. As they were sent.
#[test]
fn of_many_in_a_block_those_at_work_have_the_lines() {
    let (mut w, a, who) = one_block(12);
    let other = w.thread_behind("Another");
    let row = |w: &World| {
        let mut all = (0..w.app.desk.rows(a)).map(|at| w.app.desk.row(a, at).unwrap());
        all.find(|it| matches!(it.is, Is::Job { .. })).unwrap().id
    };
    let has = |w: &World| {
        let lines = w.app.desk.job(a, row(w), true).lines;
        lines.iter().map(|it| who.iter().position(|one| one == it).unwrap()).collect::<Vec<_>>()
    };
    let due = |w: &World| {
        let due = w.app.desk.next_to_leave(a).map(|it| it.1.to_vec()).unwrap_or_default();
        due.iter().map(|it| (who.iter().position(|one| *one == it.who).unwrap(), it.at_once)).collect::<Vec<_>>()
    };
    let marks = |w: &mut World, all: &[usize], mark| {
        all.iter().for_each(|n| w.all[0].change(who[*n], |it| it.mark = mark));
        w.rest();
    };
    assert_eq!((has(&w), due(&w)), ((0..8).collect(), vec![]));
    // One that is done stays until the window says so.
    marks(&mut w, &[2], Mark::Seen);
    assert_eq!((has(&w), due(&w)), ((0..8).collect(), vec![(2, false)]));
    let id = row(&w);
    w.app.desk.leave_lines(a, id, &[who[2]]);
    assert_eq!((has(&w), due(&w)), (vec![0, 1, 3, 4, 5, 6, 7, 8], vec![]));
    // One without a line that asks gets that of the last at work, and does not wait.
    marks(&mut w, &[11], Mark::Asks);
    assert_eq!(due(&w), [(8, true)]);
    w.app.desk.leave_lines(a, id, &[who[8]]);
    assert_eq!((has(&w), due(&w)), (vec![0, 1, 3, 4, 5, 6, 7, 11], vec![]));
    // Nobody waits for the lines of more than there are.
    marks(&mut w, &[0, 1, 3, 4, 5], Mark::Seen);
    assert_eq!(due(&w).len(), 5);
    let goes: Vec<_> = [0, 1, 3, 4, 5].map(|n| who[n]).into();
    w.app.desk.leave_lines(a, id, &goes);
    assert_eq!((has(&w), due(&w)), (vec![4, 5, 6, 7, 8, 9, 10, 11], vec![]));
    // Who comes back to it sees them at once, and nothing changes there then.
    w.app.desk.go(View::Thing(other));
    w.act();
    w.rest();
    marks(&mut w, &[0, 1], Mark::Working { work: Work::Run });
    w.app.desk.go(View::Thing(a));
    w.act();
    w.rest();
    assert_eq!((has(&w), due(&w)), (vec![0, 1, 6, 7, 8, 9, 10, 11], vec![]));
}

/// A helper within the program of a session asks through that session. Its line says so, and nobody else's does.
#[test]
fn only_the_line_of_the_helper_who_asks_needs_the_person() {
    let mut w = World::new(1);
    let t = w.thread(0, "The letter");
    let space = w.all[0].spaces()[0];
    let mark = Mark::Working { work: Work::Run };
    w.all[0].change(t, |it| it.mark = mark);
    let [till, stock] = ["Till", "Stock"].map(|name| {
        let it = ThingId(w.all[0].id());
        let new = Thing::new(it, space, Kind::Thread { pick: None }, name.into(), w.all[0].now);
        w.all[0].put(Thing { from: Some(t), inside: true, mark, ..new });
        it
    });
    w.app.desk.go(View::Thing(t));
    w.act();
    let run = Some(RunId::new());
    for it in [till, stock] {
        let said = Some(nova_model::Sending { id: ItemId::new(), line: "Look".into(), waits: true });
        let (drew, sorted, no, picture, set) = (None, None, None, None, None);
        let what = tools::What::Helper;
        let did = tools::Did {
            sign_in: None,
            drew,
            sorted,
            leads: None,
            shown: false,
            url: None,
            what,
            thing: Some(it),
            name: "Then".into(),
            no,
            picture,
            set,
            said,
        };
        let it = w.all[0].item(t, run, Body::Did(did));
        w.all[0].write(vec![], vec![it]);
    }
    w.rest();
    let asks = |w: &mut World, helper| {
        let ask = w.asks(0, t, "May I?");
        let mut item = w.all[0].file.items[&t].last().unwrap().clone();
        if let Body::Ask(it) = &mut item.body {
            it.helper = helper;
        }
        w.all[0].write(vec![], vec![item]);
        w.rest();
        ask
    };
    let says = |w: &World| {
        let d = &w.app.desk;
        let asks: Vec<_> = d.helping(t).into_iter().filter(|it| it.asks).filter_map(|it| it.thing).collect();
        assert_eq!([till, stock].map(|it| d.helper(it).unwrap().asks), [till, stock].map(|it| asks.contains(&it)));
        // The head of their block in the talk says as many.
        let mut rows = (0..d.rows(t)).map(|at| d.row(t, at).unwrap());
        let block = d.job(t, rows.find(|it| matches!(it.is, Is::Job { .. })).unwrap().id, true);
        assert_eq!((block.asks, block.says()), (asks.len(), format!("{} working", 2 - asks.len())));
        asks
    };
    let ask = asks(&mut w, Some(till));
    assert_eq!((says(&w), w.app.desk.asker(t, ask)), (vec![till], Some(till)));
    w.app.desk.answer(t, ask, Answer::Picked(vec![0]));
    w.act();
    w.rest();
    assert_eq!(says(&w), [], "it has its answer");
    let own = asks(&mut w, None);
    assert_eq!((says(&w), w.app.desk.asker(t, own)), (vec![], None), "the session asks for itself");
}

/// Two can have the same name. Words that are taken back go into the box of the one they were for.
#[test]
fn words_taken_back_find_their_helper_also_when_two_have_one_name() {
    let mut w = World::new(1);
    let t = w.thread(0, "The letter");
    let space = w.all[0].spaces()[0];
    let mark = Mark::Working { work: Work::Run };
    let both = [(); 2].map(|()| {
        let it = ThingId(w.all[0].id());
        let new = Thing::new(it, space, Kind::Thread { pick: None }, "Till".into(), w.all[0].now);
        w.all[0].put(Thing { from: Some(t), inside: true, mark, ..new });
        it
    });
    w.rest();
    for it in both {
        let other = both[usize::from(it == both[0])];
        w.app.desk.go(View::Thing(t));
        w.app.desk.say_to_all(&[it], "Leave out the tea");
        w.rest();
        let told = |w: &World, it| w.app.desk.waits_to_be_told(it).into_iter().map(|it| it.1).collect::<Vec<_>>();
        assert_eq!((told(&w, it), told(&w, other)), (vec!["Leave out the tea".to_owned()], vec![]));
        let item = w.app.desk.row(t, w.app.desk.rows(t) - 1).unwrap().id.item;
        w.app.desk.take_back(t, item);
        w.rest();
        assert_eq!([it, other, t].map(|it| w.app.desk.paper(it).text), ["Leave out the tea", "", ""]);
        w.app.desk.typed(it, "");
    }
}

/// A talk that stays open over night does not say in the morning that its plan opens at two.
#[test]
fn a_line_that_names_an_hour_is_another_one_once_that_is_over() {
    let mut w = World::new(1);
    let t = w.thread(0, "One");
    let until = w.app.now + 3_600_000;
    w.all[0].add(t, Body::Ended(Ended { why: Why::Limit { until: Some(until) }, ..Ended::default() }));
    w.rest();
    assert!(matches!(&w.rows(t)[..], [Is::Over(it, _)] if it.says.contains("Resets")), "{:?}", w.rows(t));
    assert_eq!(w.app.desk.due(), Some(until));
    w.app.shows.clear();
    w.app.now = until;
    w.act();
    let one = Show::Rows { thing: t, splice: Splice { at: 0, gone: 1, new: 1 } };
    assert!(w.app.shows.contains(&one), "it is drawn again: {:?}", w.app.shows);
    assert!(matches!(&w.rows(t)[..], [Is::Over(it, _)] if it.says == "Plan limit reached."), "{:?}", w.rows(t));
    assert_eq!(w.app.desk.due(), None);
}

/// Its session goes on by itself then. Right under that line the hour is not said a second time, and it is where something else came between the two.
#[test]
fn what_goes_on_when_its_plan_opens_says_the_hour_where_the_line_over_it_does_not() {
    let mut w = World::new(1);
    let t = w.thread(0, "One");
    let until = w.app.now + 3_600_000;
    let id = DecisionId(w.all[0].id());
    let mut card = Decision::new(id, "trouble", "Plan limit reached", "", w.app.now);
    (card.about, card.holds, card.until) = (Some((t, None)), true, Some(until));
    card.choices = vec![Way::new("Go on then", Does::Back), Way::new("Leave it", Does::Back)];
    card.state = Decided::Chosen { choice: 0, at: w.app.now };
    w.all[0].change(t, |t| (t.mark, t.limit) = (Mark::Stopped, Some(AtLimit { until: Some(until) })));
    w.all[0].write(vec![Fact::Decision(card)], vec![]);
    w.all[0].add(t, Body::Ended(Ended { why: Why::Limit { until: Some(until) }, ..Ended::default() }));
    w.rest();
    let at = w.app.desk.goes_on_later(t).unwrap().1.strip_prefix("Resumes automatically ").unwrap().to_owned();
    assert!(
        matches!(&w.rows(t)[..], [Is::Over(it, _)] if it.says.ends_with(&format!("Resets {at}."))),
        "{:?}",
        w.rows(t)
    );
    assert_eq!(w.app.desk.goes_on_then(t), Some((id, "Resumes automatically".into())));
    w.all[0].add(t, Body::Words { text: "One more thing".into(), done: true });
    w.rest();
    assert_eq!(w.app.desk.goes_on_then(t), Some((id, format!("Resumes automatically {at}"))), "{:?}", w.rows(t));
}

#[test]
fn the_same_place_with_another_engine_keeps_the_old_one_as_last_seen() {
    let mut w = World::new(1);
    let t = w.thread(0, "One");
    w.all[0].add(t, Body::Note("Kept.".into()));
    w.rest();
    w.all[0].begin_new();
    w.rest();
    assert_eq!(w.rows(t), [Is::End("Kept.".into())]);
    // That the new one does not have it says nothing about the thread, also when it says so late.
    let no = No { code: NoCode::Missing, words: "This no longer is.".into() };
    w.app.desk.hear(&road(0), Down::NotOpen { thing: t, no });
    assert_eq!(w.app.desk.around(t).trouble, None);
    let reach: Vec<_> = w.app.desk.computers().iter().map(|c| c.reach).collect();
    assert_eq!(reach, [Reach::Away, Reach::Here]);
    let entry = w.app.desk.entry(t).unwrap();
    assert_eq!((entry.name, entry.away), ("One", true));
}

#[test]
fn no_row_moves_while_the_pointer_is_over_the_list() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let ids: Vec<_> = ["a", "b", "c"].map(|n| (w.all[0].now += 10, w.all[0].thread(space, n)).1).to_vec();
    w.rest();
    assert_eq!(w.names(), ["c", "b", "a"]);
    w.app.desk.hold(true);
    w.all[0].change(ids[0], |t| t.touched += 1_000);
    w.all[0].now += 2_000;
    w.all[0].thread(space, "d");
    w.rest();
    assert_eq!(w.names(), ["c", "b", "a", "d"]);
    w.app.desk.hold(false);
    w.rest();
    assert_eq!(w.names(), ["d", "a", "c", "b"]);
}

/// What says "Done" while its build still runs is wrong, and so is one that says nothing.
#[test]
fn a_session_waits_as_long_as_something_it_began_still_runs() {
    use nova_model::{AtLimit, Background};
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    let runs = || Some(Background { count: 1, names: vec!["cargo build".into()], serves: false });
    let stands = |w: &World| w.app.desk.entry(a).map(|it| (it.sign, it.stands(it.sign).to_owned())).unwrap();
    let is = |sign, word: &str| (sign, word.to_owned());
    w.app.desk.focus(false);
    w.all[0].change(a, |t| (t.mark, t.background) = (Mark::Fresh, runs()));
    w.rest();
    assert_eq!(stands(&w), is(Sign::Waits, "Waiting for cargo build"));
    w.all[0].change(a, |t| t.background = None);
    w.rest();
    assert_eq!(stands(&w), is(Sign::New, "Done"), "nobody looked at it");
    // A server never ends by itself, so there is nothing to wait for.
    w.all[0].change(a, |t| t.background = runs());
    w.rest();
    assert_eq!(stands(&w).0, Sign::Waits);
    w.all[0].change(a, |t| t.background.as_mut().unwrap().serves = true);
    w.rest();
    assert_eq!(stands(&w), is(Sign::New, "Done"));
    // The same for one that helps it.
    for (helps, sign) in [(Mark::Working { work: Work::Read }, Sign::Waits), (Mark::Fresh, Sign::New)] {
        w.all[0].change(b, |t| (t.from, t.mark) = (Some(a), helps));
        w.rest();
        assert_eq!(stands(&w), is(sign, if sign == Sign::Waits { "Waiting for b" } else { "Done" }));
    }
    // "In the list: what waits says for whom or until when" (LEAD, 30 December, #730). Of several it says how many, and of a
    // command that nobody would read as a name only that it is one.
    let long = "cd /home/shop && cargo build --workspace --locked 2>&1 | tail -20";
    for (names, says) in [
        (vec!["cargo build", "npm test"], "Waiting for 2 commands"),
        (vec![long], "Waiting for a command"),
        (vec![], "Waiting for a command"),
    ] {
        let names = names.into_iter().map(String::from).collect::<Vec<_>>();
        let count = names.len().max(1);
        w.all[0].change(a, |t| t.background = Some(Background { count, names, serves: false }));
        w.rest();
        assert_eq!(stands(&w), is(Sign::Waits, says));
    }
    // What the person has to do something about wins, and so does what they did.
    let limit = Some(AtLimit { until: None });
    for (mark, limit, line, sign, word) in [
        (Mark::Asks, None, "", Sign::NeedsYou, "Needs you"),
        (Mark::Stopped, None, "", Sign::Stopped, "Failed"),
        (Mark::Stopped, limit, "", Sign::Limit, "Limit"),
        (Mark::Seen, None, nova_model::STOPPED, Sign::Seen, "Stopped"),
        (Mark::Working { work: Work::Read }, None, "", Sign::Works(Shape::Read), ""),
    ] {
        w.all[0].change(a, |t| (t.mark, t.limit, t.line, t.background) = (mark, limit, line.into(), runs()));
        w.rest();
        assert_eq!(stands(&w), is(sign, word));
    }
    // Put away it says nothing, and nobody knows it of a computer that is away.
    w.all[0].change(a, |t| (t.mark, t.line, t.settled) = (Mark::Seen, String::new(), true));
    w.rest();
    assert_eq!(stands(&w), is(Sign::Seen, ""));
    w.all[0].change(a, |t| t.settled = false);
    w.rest();
    assert_eq!(stands(&w), is(Sign::Waits, "Waiting for cargo build"));
    w.all[0].begin_new();
    w.rest();
    assert!(w.app.desk.entry(a).unwrap().away);
    assert_eq!(stands(&w), is(Sign::Seen, ""));
}

/// For whom and for how many is what is so now: a helper that itself waits for its build is no command of its session, and
/// one that ends is one less, also when nothing else of the row is new. Who helps says the same in the line of its session.
#[test]
fn what_a_session_waits_for_is_told_as_it_is_now() {
    use nova_model::Background;
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    let names = |names: &[&str]| names.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
    let runs = |all: &[&str]| Some(Background { count: all.len(), names: names(all), serves: false });
    let says = |w: &World| w.app.desk.entry(a).unwrap().waits;
    let mut changes = |w: &mut World, id: ThingId, change: &dyn Fn(&mut Thing)| {
        w.app.shows.clear();
        w.all[0].change(id, change);
        w.rest();
        assert!(w.app.shows.contains(&Show::Thing(a)), "its row is not drawn again: {:?}", w.app.shows);
    };
    changes(&mut w, a, &|t| t.mark = Mark::Fresh);
    changes(&mut w, b, &|t| (t.from, t.mark, t.background) = (Some(a), Mark::Fresh, runs(&["cargo build"])));
    assert_eq!(says(&w), "Waiting for b");
    changes(&mut w, b, &|t| t.name = "Tests".into());
    assert_eq!(says(&w), "Waiting for Tests");
    changes(&mut w, b, &|t| t.background = None);
    assert_eq!(says(&w), "");
    let all = ["cargo build", "npm test", "npm run lint"];
    for (left, is) in [(3, "Waiting for 3 commands"), (2, "Waiting for 2 commands"), (1, "Waiting for cargo build")] {
        changes(&mut w, a, &|t| t.background = runs(&all[..left]));
        assert_eq!(says(&w), is);
    }
    changes(&mut w, a, &|t| t.background = None);
    for (left, is) in [(3, "Waiting for 3 commands"), (2, "Waiting for 2 commands"), (1, "Waiting for cargo build")] {
        changes(&mut w, a, &|t| t.commands = names(&all[..left]));
        assert_eq!(says(&w), is);
    }
    changes(&mut w, a, &|t| t.commands.clear());
    for (left, is) in [(3, "Waiting for 3 commands"), (2, "Waiting for 2 commands"), (1, "Waiting for cargo build")] {
        changes(&mut w, b, &|t| t.commands = names(&all[..left]));
        let helps = w.app.desk.helping(a);
        assert_eq!(helps.iter().map(|it| &*it.line).collect::<Vec<_>>(), [is]);
    }
}

#[test]
fn what_i_look_at_is_seen_and_the_tab_shows_what_needs_me() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    w.all[0].change(a, |t| t.mark = Mark::Asks);
    w.app.desk.focus(false);
    w.all[0].change(b, |t| t.mark = Mark::Fresh);
    w.rest();
    assert_eq!(w.app.desk.entry(b).unwrap().sign, Sign::New);
    assert_eq!((w.app.desk.needs().len(), w.app.desk.needs()), (1, &[Need::Asks(a)][..]));
    w.app.desk.focus(true);
    w.rest();
    assert_eq!(w.app.desk.entry(b).unwrap().sign, Sign::Seen);
    // Threads it started that work make it three balls.
    w.all[0].change(a, |t| (t.from, t.mark) = (Some(b), Mark::Working { work: Work::Read }));
    w.all[0].change(b, |t| t.mark = Mark::Working { work: Work::Run });
    w.rest();
    assert_eq!(w.app.desk.entry(b).unwrap().sign, Sign::Works(Shape::Helpers));
    assert_eq!((w.app.desk.helpers(b), w.app.desk.helpers(a)), (1, 0));
    assert_eq!(w.app.desk.running().len(), 2);
}

#[test]
fn retrying_a_helper_keeps_saved_and_late_drafts() {
    for (inside, busy) in [(true, false), (true, true), (false, false)] {
        let mut w = World::new(1);
        let parent = w.thread(0, "Shop");
        let space = w.all[0].spaces()[0];
        let helper = w.all[0].thread(space, "Tests");
        w.all[0].change(helper, |t| (t.from, t.inside, t.mark) = (Some(parent), inside, Mark::Stopped));
        if busy {
            w.all[0].change(parent, |t| t.mark = Mark::Working { work: Work::Run });
        }
        let (thing, prefix, longer, words) = if inside {
            (parent, "Your", "Your helper", nova_model::starts_again("Tests", true))
        } else {
            (helper, "You", "You did", words::GO_ON_HELPER.to_owned())
        };
        w.rest();
        w.app.desk.go(View::Thing(thing));
        w.rest();
        w.app.desk.typed(thing, prefix);
        w.rest();
        w.app.now += 1500;
        w.all[0].now += 1500;
        w.rest();
        let saved = w.all[0].drafts(thing);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].text, prefix);

        w.app.desk.again(helper);
        w.rest();
        assert_eq!(w.all[0].taken.len(), 1);
        assert_eq!(w.all[0].drafts(thing), saved);
        assert_eq!(w.app.desk.paper(thing).text, prefix);
        let mode = if busy { How::KeepDraftNow } else { How::KeepDraftNext };
        let tags = if inside { vec![format!("{}{helper}", tools::HELPER)] } else { vec![] };
        assert!(w.app.ups.iter().any(|up| matches!(up,
            Up::Do(Do { act: Act::Say { thing: to, text, files, how, .. }, .. })
                if *to == thing && *text == words && *files == tags && *how == mode
        )));

        let replay = |c: &mut Engine| {
            let draft = DraftId::of(thing, Uuid::from_u128(42));
            let late = DoDraft {
                thing,
                draft,
                on: "Phone".into(),
                text: longer.into(),
                again: true,
                over: vec![],
                last: None,
            };
            let id = ActId(c.id());
            assert_eq!(c.act(Do { id, act: Act::Draft(late) }), Outcome::Ok);
        };
        replay(&mut w.all[0]);
        assert!(w.all[0].drafts(thing).iter().any(|it| it.text == longer));

        w.app.desk.typed(thing, &words);
        w.app.desk.send(thing, None);
        w.rest();
        assert_eq!(w.all[0].taken.len(), 2);
        assert!(w.all[0].drafts(thing).is_empty());
        replay(&mut w.all[0]);
        assert!(w.all[0].drafts(thing).is_empty());
    }
}

#[test]
fn a_late_draft_survives_go_on_but_not_next_from_the_box() {
    let mut w = World::new(1);
    let thing = w.thread(0, "Book it");
    let draft = DraftId::of(thing, Uuid::from_u128(42));
    let late =
        DoDraft { thing, draft, on: "Phone".into(), text: "I am done".into(), again: true, over: vec![], last: None };
    let replay = |c: &mut Engine| {
        let id = ActId(c.id());
        assert_eq!(c.act(Do { id, act: Act::Draft(late.clone()) }), Outcome::Ok);
    };
    w.app.desk.go_on(thing, words::GO_ON);
    w.rest();
    assert_eq!(w.all[0].taken.len(), 1);
    replay(&mut w.all[0]);
    let saved = w.all[0].drafts(thing);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].text, late.text);

    w.rest();
    w.app.desk.typed(thing, words::GO_ON);
    w.app.desk.send(thing, Some(How::Next));
    w.rest();
    assert_eq!(w.all[0].taken.len(), 2);
    assert!(w.all[0].drafts(thing).is_empty());
    replay(&mut w.all[0]);
    assert!(w.all[0].drafts(thing).is_empty());
}

#[test]
fn go_on_keeps_a_saved_draft_that_starts_the_same_way() {
    let mut w = World::new(1);
    let talk = w.thread(0, "Book it");
    let autosave = |w: &mut World| {
        w.rest();
        w.app.now += 1500;
        w.all[0].now += 1500;
        w.rest();
    };
    w.app.desk.typed(talk, "I am done");
    autosave(&mut w);
    let saved = w.all[0].drafts(talk);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].text, "I am done");

    w.app.desk.go_on(talk, words::GO_ON);
    autosave(&mut w);
    assert_eq!(w.all[0].drafts(talk), saved);
    assert_eq!(w.app.desk.paper(talk).text, "I am done");
    let mut phone = App::new(1, 2);
    phone.settle(&mut w.all, &mut w.rng);
    phone.desk.go(View::Thing(talk));
    phone.settle(&mut w.all, &mut w.rng);
    assert_eq!(phone.desk.paper(talk).text, "I am done");

    // The very same words sent from the box do use the draft.
    w.app.desk.typed(talk, words::GO_ON);
    w.app.desk.send(talk, None);
    autosave(&mut w);
    phone.settle(&mut w.all, &mut w.rng);
    assert!(w.all[0].drafts(talk).is_empty());
    assert!(phone.desk.paper(talk).text.is_empty());
}

#[test]
fn a_page_that_an_agent_works_on_is_known_until_its_turn_is_over() {
    let mut w = World::new(1);
    let talk = w.thread(0, "Book it");
    let page = |profile| Kind::Page { url: "https://site.example/".into(), profile };
    let [its, mine, put_away] = [Profile::Agents, Profile::Mine, Profile::Agents].map(|profile| {
        let id = w.thread(0, "Site");
        w.all[0].change(id, |t| (t.from, t.kind) = (Some(talk), page(profile)));
        id
    });
    w.all[0].change(put_away, |t| t.settled = true);
    w.app.desk.go(View::Thing(talk));
    w.rest();
    let known = |w: &World| w.app.desk.pages_at_work().collect::<Vec<_>>();
    assert_eq!(known(&w), []);
    w.all[0].change(talk, |t| t.mark = Mark::Working { work: Work::Think });
    w.rest();
    assert_eq!(known(&w), [its], "not {mine}, which has my sign-ins");
    // The person is done there. What they were typing is still theirs.
    w.app.desk.typed(talk, "half a thought");
    w.app.desk.go_on(talk, words::GO_ON);
    w.rest();
    assert_eq!(w.app.desk.paper(talk).text, "half a thought");
    let said = |i: &Item| matches!(&i.body, Body::Said(s) if s.text == words::GO_ON);
    assert_eq!(w.all[0].file.items[&talk].iter().filter(|i| said(i)).count(), 1);
}

/// It has no browser of its own: what it works on stands where every agent's page stands, and is there while it works.
#[test]
fn a_page_that_nova_opens_stands_in_the_window_like_that_of_every_agent() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    let space = w.all[0].spaces()[0];
    w.all[0].change(nova, |t| t.mark = Mark::Working { work: Work::Think });
    w.app.desk.go(View::Thing(nova));
    w.rest();
    let page = w.page_of(Profile::Agents, space, "site.example", Some(nova));
    w.rest();
    assert_eq!(w.app.desk.tab().unwrap().views(), [View::Thing(nova), View::Thing(page)]);
    assert_eq!(w.app.desk.pages_at_work().collect::<Vec<_>>(), [page], "a window has it while nobody looks");
}

/// What Nova starts by itself is in no project, and a tab that was opened from there asked for its page in one that does
/// not exist.
#[test]
fn a_page_from_a_session_that_nova_started_is_made_in_a_real_project() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    let space = w.all[0].spaces()[0];
    let own = w.all[0].thread(WorkspaceId(nova.0), "Sort the letters");
    w.rest();
    let site = || Kind::Page { url: "https://x.com/".into(), profile: Profile::Mine };
    let made = |w: &World, page| w.app.desk.thing(page).map(|it| it.workspace);
    w.app.desk.go(View::Thing(own));
    w.rest();
    let pane = w.pane(View::Thing(own));
    // A tab on top, one in its side, one through "new page", and a link that its agent wrote.
    let top = w.app.desk.new_tab(Strip::Browser);
    w.app.desk.start(top, site(), "x.com");
    w.rest();
    assert_eq!(made(&w, top), Some(space), "on top");
    w.app.desk.go(View::Thing(own));
    let side = w.app.desk.new_beside(pane).unwrap();
    w.app.desk.start(side, site(), "x.com");
    w.rest();
    assert_eq!(made(&w, side), Some(space), "in its side");
    w.app.desk.go(View::Thing(own));
    assert!(w.app.desk.follow(own, "https://two.example"));
    w.rest();
    assert_eq!(made(&w, w.app.desk.front().thing().unwrap()), Some(space), "a link");
    // What a page of its agent opens, while no tab shows that session.
    let page = w.page_of(Profile::Agents, WorkspaceId(nova.0), "site.example", Some(own));
    w.rest();
    let tab = w.app.desk.tab().unwrap().id;
    w.app.desk.close_tab(tab);
    w.app.desk.go(View::Control);
    let more = w.app.desk.page_from(page, "https://three.example/".into(), "three", true).unwrap();
    w.rest();
    assert_eq!(made(&w, more), Some(space), "from a page of its agent");
    // A tab from before this was mended has the wrong one written down, and works too.
    let old = w.app.desk.new_tab(Strip::Browser);
    w.app.desk.choose_project(old, WorkspaceId(nova.0));
    w.app.desk.start(old, site(), "x.com");
    w.rest();
    assert_eq!(made(&w, old), Some(space), "from before");
    // And so does a new session.
    let talk = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_project(talk, WorkspaceId(nova.0));
    w.app.desk.typed(talk, "hello");
    w.app.desk.send(talk, None);
    w.rest();
    assert_eq!(made(&w, talk), Some(space), "a session");
}

/// In the list one knows at once which sessions Nova started by itself. A helper of another one says its project.
#[test]
fn a_session_that_nova_started_says_so_in_the_list() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    let [worker, mine, helper] = ["Find a hotel", "The shop", "Its tests"].map(|name| w.thread(0, name));
    w.all[0].change(worker, |t| t.from = Some(nova));
    w.all[0].change(helper, |t| t.from = Some(mine));
    w.rest();
    let says = |id| w.app.desk.entry(id).map(|it| (it.name, it.project)).unwrap();
    assert_eq!(says(worker), ("Find a hotel", "Nova worker"));
    assert!([mine, helper].iter().all(|id| says(*id).1 != "Nova worker"));
}

#[test]
fn keys_go_through_tabs_as_they_were_used() {
    let mut w = World::new(1);
    let [a, b, c] = ["a", "b", "c"].map(|n| View::Thing(w.thread(0, n)));
    // Further back while Ctrl is held, and the same way home.
    w.press("Ctrl+tab");
    assert_eq!(w.app.desk.front(), b);
    w.press("Ctrl+tab");
    assert_eq!(w.app.desk.front(), a);
    w.press("Ctrl+Shift+tab");
    assert_eq!(w.app.desk.front(), b);
    w.app.desk.ctrl_up();
    w.press("Ctrl+tab");
    w.app.desk.ctrl_up();
    assert_eq!(w.app.desk.front(), c);
    w.press("Ctrl+1");
    assert_eq!(w.app.desk.front(), a);
    // From the command centre back to where I was, and closing goes to the last used one.
    w.press("Ctrl+0");
    assert_eq!(w.app.desk.front(), View::Control);
    w.press("Ctrl+w");
    assert_eq!(w.app.desk.front(), a);
    w.press("Ctrl+w");
    assert_eq!((w.app.desk.front(), w.tabs()), (c, [vec!["b", "c"], vec![]]));
    // Closing ends nothing: it stands under Threads.
    assert_eq!((w.names(), w.all[0].things().len()), (vec!["a"], 3));
    // Where it was.
    w.press("Ctrl+Shift+t");
    assert_eq!((w.app.desk.front(), w.tabs(), w.names().len()), (a, [vec!["a", "b", "c"], vec![]], 0));
}

#[test]
fn a_tab_is_split_again_and_again_and_comes_back_after_a_restart() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    let one = View::Thing(b);
    assert_eq!(w.panes(), [(one, [0, 0, 100, 100])]);
    w.press("Ctrl+d");
    let two = w.app.desk.front();
    w.press("Ctrl+Shift+d");
    let last = w.app.desk.front();
    let all = [(one, [0, 0, 50, 100]), (two, [50, 0, 50, 50]), (last, [50, 50, 50, 50])];
    assert_eq!(w.panes(), all);
    for (keys, to) in [("left", one), ("right", two), ("down", last), ("down", last), ("up", two)] {
        w.press(&format!("Alt+{keys}"));
        assert_eq!(w.app.desk.front(), to, "{keys}");
    }
    let lines = w.app.desk.tab().unwrap().dividers();
    assert_eq!(lines.iter().map(|d| d.down).collect::<Vec<_>>(), [false, true]);
    w.app.desk.share(lines[0].id, 0.7);
    w.app.desk.share(lines[1].id, 0.0);
    let all = [(one, [0, 0, 70, 100]), (two, [70, 0, 30, 10]), (last, [70, 10, 30, 90])];
    assert_eq!(w.panes(), all);
    w.app.desk.fill(w.pane(two));
    assert_eq!(w.panes(), [(two, [0, 0, 100, 100])]);
    assert!(w.app.desk.tab().unwrap().dividers().is_empty());
    let tabs = [vec!["a", "b"], vec![]];

    w.app.close_and_open(&mut w.all);
    w.act();
    // Before any computer has answered.
    assert_eq!((w.tabs(), w.panes()), (tabs.clone(), vec![(two, [0, 0, 100, 100])]));
    assert_eq!(w.app.desk.tabs()[1].inside, [one, two, last]);
    w.app.desk.fill(w.pane(two));
    assert_eq!((w.panes(), w.app.desk.front()), (all.to_vec(), two));
    // What stood beside takes the room.
    w.app.desk.close_pane(w.pane(two));
    assert_eq!((w.panes(), w.app.desk.front()), (vec![all[0], (last, [70, 0, 30, 100])], one));
    // What is open already comes to the front where it is.
    w.app.desk.go(View::Thing(a));
    w.app.desk.go(last);
    w.app.desk.go(one);
    assert_eq!((w.panes().len(), w.tabs()), (2, tabs));
}

#[test]
fn everything_moves() {
    let mut w = World::new(1);
    let [a, b, c] = ["a", "b", "c"].map(|n| w.thread(0, n));
    let [va, vb, vc] = [a, b, c].map(View::Thing);
    let tab = |w: &World, name: &str| w.app.desk.tabs().iter().find(|t| t.look.name == name).unwrap().id;
    // Along the strip.
    w.put(Hold::Tab(tab(&w, "c")), Onto::Strip(Some(tab(&w, "a"))));
    assert_eq!(w.tabs()[0], ["c", "a", "b"]);
    // A tab onto another one: its panes join there.
    w.app.desk.go(View::Changes(b));
    w.put(Hold::Tab(tab(&w, "b")), Onto::Tab(tab(&w, "a")));
    // The room is shared by all of them, not only by the one that it came to.
    let all = [(va, [0, 0, 33, 100]), (vb, [33, 0, 33, 100]), (View::Changes(b), [67, 0, 33, 100])];
    assert_eq!((w.panes(), w.tabs()[0].clone(), w.app.desk.front()), (all.to_vec(), vec!["c", "a"], View::Changes(b)));
    // A session to another side, with what stands in its own, and between tabs.
    w.put(Hold::Pane(w.pane(vb)), Onto::Pane(w.pane(va), Side::Up));
    assert_eq!(w.panes(), [(vb, [0, 0, 50, 50]), (View::Changes(b), [50, 0, 50, 50]), (va, [0, 50, 100, 50])]);
    let onto = tab(&w, "c");
    w.put(Hold::Pane(w.pane(va)), Onto::Tab(onto));
    assert_eq!((w.panes(), w.tabs()[0].clone()), (vec![(vc, [0, 0, 50, 100]), (va, [50, 0, 50, 100])], vec!["c", "b"]));
    // Out to a tab of its own, before another one.
    w.put(Hold::Pane(w.pane(va)), Onto::Strip(Some(onto)));
    assert_eq!((w.tabs()[0].clone(), w.panes().len()), (vec!["a", "c", "b"], 1));
    // Out of the list, onto a side of a pane.
    w.press("Ctrl+w");
    assert_eq!(w.names(), ["a"]);
    w.app.desk.go(vc);
    w.put(Hold::Thing(a), Onto::Pane(w.pane(vc), Side::Left));
    assert_eq!((w.panes(), w.names().len()), (vec![(va, [0, 0, 50, 100]), (vc, [50, 0, 50, 100])], 0));
    // On itself nothing happens.
    let (before, here) = (w.panes(), w.app.desk.tab().unwrap().id);
    for onto in [Onto::Tab(here), Onto::Pane(w.pane(va), Side::Up)] {
        w.put(Hold::Tab(here), onto);
        w.put(Hold::Pane(w.pane(va)), onto);
        w.put(Hold::Thing(a), onto);
    }
    assert_eq!(w.panes(), before);
}

/// The key is for the session, wherever in its tab the keyboard is. A page that stands alone is settled itself.
#[test]
fn with_the_keyboard_in_a_page_beside_it_the_session_is_settled() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let (alone, talk) = (w.page(space, "two.example", None), w.thread(0, "a"));
    let page = w.page(space, "one.example", Some(talk));
    let settled = |w: &World| [talk, page, alone].map(|id| w.app.desk.thing(id).unwrap().settled);
    let pane = w.app.desk.tab().unwrap().pane_of(View::Thing(page)).unwrap();
    w.app.desk.focus_pane(pane);
    assert_eq!(w.app.desk.front(), View::Thing(page));
    w.press("Ctrl+e");
    assert_eq!(settled(&w), [true, true, false], "it, with what its agent opened");
    w.app.desk.go(View::Thing(alone));
    w.press("Ctrl+e");
    assert_eq!(settled(&w), [true; 3]);
}

#[test]
fn what_is_settled_leaves_the_tabs_and_the_threads_and_a_word_brings_it_back() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    let page = w.page(space, "one.example", Some(b));
    let lists = |w: &World| {
        let names = |ids: &[ThingId]| {
            let mut all: Vec<_> = ids.iter().map(|t| w.app.desk.entry(*t).unwrap().name.to_owned()).collect();
            all.sort();
            all
        };
        (w.tabs()[0].join(" "), names(w.app.desk.threads()).join(" "), names(w.app.desk.settled()).join(" "))
    };
    assert_eq!(lists(&w), ("a b".into(), "".into(), "".into()));
    // With what its agent opened, which goes with it and is no line of its own.
    w.press("Ctrl+e");
    assert_eq!((lists(&w), w.app.desk.front()), (("a".into(), "".into(), "b".into()), View::Thing(a)));
    w.rest();
    assert_eq!(w.all[0].things().iter().filter(|t| t.settled).count(), 2);
    w.app.close_and_open(&mut w.all);
    w.act();
    assert_eq!(lists(&w), ("a".into(), "".into(), "b".into()));
    // Opened to be read it has a tab, and stands where it was put as well.
    w.app.desk.go(View::Thing(b));
    w.act();
    assert_eq!((lists(&w).0, w.app.desk.put_by()), ("a b".into(), vec![b]));
    w.app.desk.close_tab(w.app.desk.tab().unwrap().id);
    w.act();
    // It can be looked at, and is still settled after that.
    w.app.desk.go(View::Thing(b));
    w.act();
    assert_eq!(lists(&w), ("a b".into(), "".into(), "".into()));
    w.press("Ctrl+w");
    assert_eq!(lists(&w).2, "b");
    // A new word brings it back.
    w.app.desk.go(View::Thing(b));
    w.app.desk.typed(b, "One more");
    w.app.desk.send(b, None);
    w.press("Ctrl+w");
    assert_eq!(lists(&w), ("a".into(), "b".into(), "".into()));

    // One that still works goes at once too, and goes on. When it needs me it is back until I have answered.
    w.all[0].change(a, |t| t.mark = Mark::Working { work: Work::Run });
    w.rest();
    let tab = w.app.desk.tabs()[0].id;
    w.app.desk.settle(a, true);
    w.app.desk.close_tab(tab);
    w.rest();
    assert_eq!(lists(&w), (words::NEW.into(), "b".into(), "a".into()));
    w.all[0].change(a, |t| t.mark = Mark::Asks);
    w.rest();
    assert_eq!(lists(&w).1, "a b");
    w.all[0].change(a, |t| t.mark = Mark::Fresh);
    w.rest();
    assert_eq!(lists(&w), (words::NEW.into(), "b".into(), "a".into()));
    // What its agent opened is found in it.
    w.app.desk.settle(page, false);
    w.rest();
    assert_eq!(lists(&w).1, "b");
}

#[test]
fn a_session_nova_started_for_me_has_its_own_place_in_settled() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    let own = w.thread(0, "Own");
    w.all[0].change(own, |it| it.from = Some(nova));
    w.rest();
    w.app.desk.settle(own, true);
    w.rest();
    assert_eq!(w.app.desk.put_by(), [own]);
    assert_eq!(w.app.desk.many_put_by(), 1);
    w.app.desk.settle(own, false);
    w.rest();
    assert!(w.app.desk.put_by().is_empty());
    assert!(!w.app.desk.thing(own).unwrap().settled);
}

#[test]
fn settled_lists_personal_sessions_and_keeps_helpers_under_their_parent() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let page = w.page(space, "shop.example", None);
    let [parent, helper, deep, own] = ["parent", "helper", "deep", "own"].map(|name| w.thread(0, name));
    for (id, from) in [(helper, parent), (deep, helper), (own, page)] {
        w.all[0].change(id, |it| {
            it.from = Some(from);
            it.settled = true;
        });
    }
    w.rest();
    let check = |w: &World| {
        assert_eq!(w.app.desk.put_by(), [own]);
        assert_eq!(w.app.desk.many_put_by(), 1);
        assert_eq!(w.app.desk.helpers_of(parent)[0].thing, Some(helper));
        assert_eq!(w.app.desk.helpers_of(helper)[0].thing, Some(deep));
    };
    check(&w);
    let tabs: Vec<_> = w.app.desk.tabs().iter().map(|it| it.id).collect();
    for tab in tabs {
        w.app.desk.close_tab(tab);
    }
    w.rest();
    check(&w);
    assert_eq!(w.app.desk.settled(), [own]);
    w.app.desk.go(View::Thing(helper));
    w.act();
    assert_eq!(w.app.desk.front(), View::Thing(helper));
    check(&w);
}

/// Only this computer answers, until nothing more comes of it.
fn hears_only(w: &mut World, at: usize) {
    w.act();
    while w.app.step(&mut w.all, at, &mut w.rng) {
        w.act();
    }
}

/// A new window, as after an update that cannot read what the last version had on the disk of each computer.
fn begins_without_lists(w: &mut World) {
    w.app.close_and_open(&mut w.all);
    w.app.disk.retain(|name, _| !name.starts_with("host-"));
    w.app.die();
}

fn close_all(w: &mut World) {
    let tabs: Vec<_> = w.app.desk.tabs().iter().map(|it| it.id).collect();
    tabs.into_iter().for_each(|it| w.app.desk.close_tab(it));
    w.rest();
}

/// A session and its helper can be at two computers. While the one of the session has not said what it has, nobody knows whose
/// helper that is, and it stood there like a session of the person. When its session is deleted it has no other place.
#[test]
fn a_helper_stands_in_settled_by_itself_only_once_its_session_is_gone() {
    let mut w = World::new(2);
    let boss = w.thread(0, "boss");
    let [helper, deep, own] = ["helper", "deep", "own"].map(|it| w.thread(1, it));
    for (id, from) in [(helper, Some(boss)), (deep, Some(helper)), (own, None)] {
        w.all[1].change(id, |it| (it.from, it.settled) = (from, true));
    }
    close_all(&mut w);
    let stands = |w: &World| (w.app.desk.put_by(), w.app.desk.many_put_by());
    assert_eq!(stands(&w), (vec![own], 1));
    w.away(0);
    assert_eq!(stands(&w), (vec![own], 1), "its computer sleeps");
    w.app.close_and_open(&mut w.all);
    hears_only(&mut w, 1);
    assert_eq!(stands(&w), (vec![own], 1), "in a new window, with what was on the disk");
    begins_without_lists(&mut w);
    hears_only(&mut w, 1);
    assert_eq!(stands(&w), (vec![own], 1), "nobody knows yet what the other one has");
    w.rest();
    assert_eq!(stands(&w), (vec![own], 1));
    w.all[0].delete(boss);
    w.rest();
    let (mut all, many) = stands(&w);
    all.sort();
    assert_eq!((all, many), (vec![helper, own], 2), "nobody could bring it back from anywhere else");
}

/// A room of somebody else has no session of this person's helpers, and one that lets nobody in never says what it has. Nobody
/// waits for either: a settled helper whose session was deleted stood nowhere until then.
#[test]
fn a_helper_waits_for_no_room_and_for_no_computer_that_lets_nobody_in() {
    let closed = "You don't have access to this session. Ask its owner for a new invitation.";
    for (room, bye) in [(true, None), (true, Some(closed)), (false, Some(nova_model::NO_ENTRY))] {
        let (mut w, _) = two(room);
        let helper = w.thread(0, "helper");
        w.all[0].change(helper, |it| (it.from, it.settled) = (Some(ThingId::new()), true));
        close_all(&mut w);
        assert_eq!(w.app.desk.put_by(), [helper]);
        begins_without_lists(&mut w);
        hears_only(&mut w, 0);
        assert_eq!(w.app.desk.put_by(), [], "nothing is known of the other one");
        match bye {
            Some(words) => w.app.desk.hear(&road(1), Down::Bye { words: words.into() }),
            // It said who it is, and its list is still on the way.
            None => {
                while !w.app.desk.computers()[1].room {
                    assert!(w.app.step(&mut w.all, 1, &mut w.rng));
                    w.act();
                }
            }
        }
        w.act();
        assert_eq!((w.app.desk.put_by(), w.app.desk.many_put_by()), (vec![helper], 1), "{room} {bye:?}");
    }
}

/// The same moment for helpers that are not settled. After a start each stood in the list like a session of the person, until the
/// computer of its session had said what it has. One that asks stands there all the same: nothing that needs the person waits.
#[test]
fn an_open_helper_stands_in_the_list_by_itself_only_once_its_session_is_gone() {
    let mut w = World::new(2);
    let boss = w.thread(0, "boss");
    let [helper, deep, asks, pinned, own] = ["helper", "deep", "asks", "pinned", "own"].map(|it| w.thread(1, it));
    for (id, from) in [(helper, boss), (deep, helper), (asks, boss), (pinned, boss)] {
        w.all[1].change(id, |it| {
            (it.from, it.mark, it.pinned) = (Some(from), Mark::Working { work: Work::Think }, id == pinned);
        });
    }
    w.asks(1, asks, "Which one?");
    close_all(&mut w);
    let stands = |w: &World| {
        let one = |it: &Left| if let Left::One(id) = it { Some(*id) } else { None };
        w.app.desk.left().iter().filter_map(one).collect::<BTreeSet<_>>()
    };
    assert_eq!(stands(&w), [boss, own].into());
    begins_without_lists(&mut w);
    hears_only(&mut w, 1);
    assert_eq!(stands(&w), [pinned, own].into(), "nobody knows yet what the other computer has");
    assert_eq!(helpers_line(&w).map(|it| (it.1, it.2, it.3)), Some((2, 1, vec![asks])), "one that asks is seen there");
    w.rest();
    assert_eq!(stands(&w), [boss, own].into());
    w.all[0].delete(boss);
    w.rest();
    let now = stands(&w);
    assert!(now.contains(&helper) && !now.contains(&deep), "it has no other place, and its own helper stands under it");
}

/// The line at the end of the list for helpers whose session cannot be seen: what it says, how many there are, how many of them
/// need the person, and who stands under it.
fn helpers_line(w: &World) -> Option<(String, usize, u32, Vec<ThingId>)> {
    let left = w.app.desk.left();
    let at = left.iter().rposition(|it| matches!(it, Left::Group(_)))?;
    let Left::Group(n) = left[at] else { unreachable!() };
    let it = w.app.desk.group(n).filter(|it| it.name.starts_with("Helpers"))?;
    let under = left[at + 1..].iter().map(|it| if let Left::In(id) = it { *id } else { panic!("{it:?} after it") });
    Some((it.name.clone(), it.count, it.asks, under.collect()))
}

/// So long nothing happens anywhere.
fn waits(w: &mut World, ms: Ms) {
    w.app.now += ms;
    w.all.iter_mut().for_each(|it| it.now += ms);
    w.act();
}

fn stands_alone(w: &World, id: ThingId) -> bool {
    w.app.desk.left().contains(&Left::One(id))
}

/// A computer that did not answer for days had a list of then on the disk. What it began since was in no list, so each helper
/// that it sent here stood there as a session of the person.
#[test]
fn a_helper_of_a_session_that_cannot_be_seen_now_is_no_session_of_its_own() {
    let mut w = World::new(2);
    let known = w.thread(0, "known");
    let own = w.thread(1, "own");
    close_all(&mut w);
    w.away(0);
    waits(&mut w, 3 * 24 * 3_600_000);
    // It is at work there, and only the line to it is not there.
    let [there, space] = [0, 1].map(|at| w.all[at].spaces()[0]);
    let boss = w.all[0].thread(there, "boss");
    let [works, asks, deep, done] = ["works", "asks", "deep", "done"].map(|it| w.all[1].thread(space, it));
    let think = Mark::Working { work: Work::Think };
    for (id, from, mark) in
        [(works, boss, think), (asks, boss, Mark::Asks), (deep, works, think), (done, boss, Mark::Fresh)]
    {
        w.all[1].change(id, |it| (it.from, it.mark) = (Some(from), mark));
    }
    hears_only(&mut w, 1);
    let name = w.app.desk.nick(0);
    let line = |under: &[ThingId]| Some((format!("Helpers for {name}"), 3, 1, under.to_vec()));
    let is_so = |w: &World, when: &str| {
        assert_eq!(helpers_line(w), line(&[asks]), "{when}");
        let alone = [works, asks, deep, done].map(|it| stands_alone(w, it));
        assert_eq!(alone, [false; 4], "{when}");
        assert!(stands_alone(w, known) && stands_alone(w, own), "{when}: {:?}", w.app.desk.left());
    };
    is_so(&w, "while it is silent");
    w.app.close_and_open(&mut w.all);
    w.act();
    assert!(![works, asks, deep, done].into_iter().any(|it| stands_alone(&w, it)), "before anybody said a word");
    hears_only(&mut w, 1);
    is_so(&w, "in a new window");
    // It is no head that one puts elsewhere.
    assert!(!w.app.desk.heads().iter().any(|it| it.starts_with("Helpers")), "{:?}", w.app.desk.heads());
    // A press opens it there, and one of them that is looked for is seen.
    let says = helpers_line(&w).unwrap().0;
    w.app.desk.fold_group(&says);
    w.act();
    assert_eq!(helpers_line(&w).unwrap().3.into_iter().collect::<BTreeSet<_>>(), [works, asks, done].into());
    w.app.desk.fold_group(&says);
    w.act();
    is_so(&w, "folded again");
    w.app.desk.unfold_to(done);
    w.act();
    assert!(helpers_line(&w).unwrap().3.contains(&done));
    // It answers: in the same moment they stand with their session, and the line is gone.
    let mut steps = 0;
    while w.app.step(&mut w.all, 0, &mut w.rng) {
        w.act();
        steps += 1;
        assert!(![works, asks, deep, done].into_iter().any(|it| stands_alone(&w, it)), "after {steps} words of it");
        assert!(helpers_line(&w).is_none() || !stands_alone(&w, boss), "twice, after {steps} words of it");
    }
    w.rest();
    assert!(stands_alone(&w, boss) && helpers_line(&w).is_none(), "{:?}", w.app.desk.left());
    assert!(w.app.desk.waits(boss), "and its session waits for the person");
    w.all[0].delete(boss);
    w.rest();
    assert!(stands_alone(&w, works) && helpers_line(&w).is_none(), "its session is really gone");
}

/// A list that was whole after a helper began would have its session, so nobody waits for a computer that is off for good.
#[test]
fn a_helper_whose_session_was_deleted_stays_a_session_while_the_other_one_sleeps() {
    let mut w = World::new(2);
    let boss = w.thread(1, "boss");
    let helper = w.thread(1, "helper");
    w.all[1].change(helper, |it| it.from = Some(boss));
    w.all[1].delete(boss);
    w.rest();
    close_all(&mut w);
    assert!(stands_alone(&w, helper));
    waits(&mut w, 600_000);
    w.away(0);
    assert!(stands_alone(&w, helper) && helpers_line(&w).is_none(), "{:?}", w.app.desk.left());
    w.app.close_and_open(&mut w.all);
    hears_only(&mut w, 1);
    assert!(stands_alone(&w, helper) && helpers_line(&w).is_none(), "{:?}", w.app.desk.left());
}

/// A session of this computer that the person deleted is at no other one, whatever else is off. Its helper goes on as a session
/// of its own, also in the next window.
#[test]
fn a_helper_whose_session_was_deleted_here_is_not_looked_for_at_a_computer_that_is_off() {
    for off_first in [true, false] {
        let mut w = World::new(2);
        let off = |w: &mut World| {
            w.away(0);
            waits(w, if off_first { 10 * 3_600_000 } else { 1_000 });
        };
        if off_first {
            off(&mut w);
        }
        let space = w.all[1].spaces()[0];
        let [boss, helper] = ["boss", "helper"].map(|it| w.all[1].thread(space, it));
        w.all[1].change(helper, |it| (it.from, it.mark) = (Some(boss), Mark::Working { work: Work::Think }));
        hears_only(&mut w, 1);
        assert!(stands_alone(&w, boss) && !stands_alone(&w, helper));
        w.app.desk.delete(boss);
        hears_only(&mut w, 1);
        if !off_first {
            w.rest();
            off(&mut w);
        }
        let is_so = |w: &World, when: &str| {
            assert!(
                stands_alone(w, helper) && helpers_line(w).is_none(),
                "{when}, {off_first}: {:?}",
                w.app.desk.left()
            );
        };
        is_so(&w, "at once");
        w.app.close_and_open(&mut w.all);
        hears_only(&mut w, 1);
        is_so(&w, "in the next window");
        // Many that are deleted later do not push out one that is still needed.
        for n in 0..300 {
            let other = w.all[1].thread(space, &format!("other {n}"));
            hears_only(&mut w, 1);
            w.all[1].delete(other);
            hears_only(&mut w, 1);
        }
        is_so(&w, "after many others");
    }
}

/// The person settles one under that line: then it is where all settled ones are, and comes back from there.
#[test]
fn a_settled_helper_is_in_settled_whatever_computer_is_off() {
    for lists in [true, false] {
        let mut w = World::new(2);
        w.away(0);
        waits(&mut w, 10 * 3_600_000);
        let [there, space] = [0, 1].map(|at| w.all[at].spaces()[0]);
        let boss = w.all[0].thread(there, "boss");
        let [helper, other] = ["helper", "other"].map(|it| w.all[1].thread(space, it));
        for it in [helper, other] {
            w.all[1].change(it, |it| (it.from, it.mark) = (Some(boss), Mark::Fresh));
        }
        if !lists {
            begins_without_lists(&mut w);
        }
        hears_only(&mut w, 1);
        w.app.desk.hear(&road(0), Down::Bye { words: nova_model::AWAY.into() });
        w.act();
        assert_eq!(helpers_line(&w).unwrap().1, 2);
        w.app.desk.settle(helper, true);
        hears_only(&mut w, 1);
        assert_eq!((w.app.desk.put_by(), w.app.desk.many_put_by()), (vec![helper], 1), "lists: {lists}");
        assert_eq!(helpers_line(&w).unwrap().1, 1);
        assert!(w.app.desk.settled_by(helper).is_some(), "it can be opened again");
        w.app.close_and_open(&mut w.all);
        hears_only(&mut w, 1);
        w.app.desk.hear(&road(0), Down::Bye { words: nova_model::AWAY.into() });
        w.act();
        assert_eq!(w.app.desk.put_by(), [helper], "after a start, lists: {lists}");
        w.app.desk.settle(helper, false);
        hears_only(&mut w, 1);
        assert_eq!(helpers_line(&w).unwrap().1, 2);
        w.rest();
        assert!(w.app.desk.put_by().is_empty() && helpers_line(&w).is_none());
    }
}

/// What the Nova before this one kept says nothing of when a list was whole, but when that computer was there last.
#[test]
fn an_old_helper_stays_where_it_was_at_the_first_start_after_an_update() {
    let mut w = World::new(2);
    let [boss, helper] = ["boss", "helper"].map(|it| w.thread(1, it));
    w.all[1].change(helper, |it| it.from = Some(boss));
    w.all[1].delete(boss);
    w.rest();
    waits(&mut w, 600_000);
    w.away(0);
    let space = w.all[1].spaces()[0];
    w.app.close_and_open(&mut w.all);
    let old = |bytes: &mut Vec<u8>, lacks: &str| {
        let text = String::from_utf8(std::mem::take(bytes)).unwrap();
        let (first, rest) = text.split_once('\n').unwrap_or((&text, ""));
        let mut first: serde_json::Value = serde_json::from_str(first).unwrap();
        assert!(first.as_object_mut().unwrap().remove(lacks).is_some(), "{lacks} in {first}");
        *bytes = format!("{first}\n{rest}").into_bytes();
    };
    w.app.disk.iter_mut().filter(|it| it.0.starts_with("host-")).for_each(|it| old(it.1, "whole"));
    w.app.disk.iter_mut().filter(|it| it.0 == "places").for_each(|it| old(it.1, "lost"));
    w.app.die();
    hears_only(&mut w, 1);
    assert!(stands_alone(&w, helper) && helpers_line(&w).is_none(), "{:?}", w.app.desk.left());
    // One that began since can be of a session there.
    waits(&mut w, 600_000);
    let fresh = w.all[1].thread(space, "fresh");
    w.all[1].change(fresh, |it| it.from = Some(ThingId::new()));
    hears_only(&mut w, 1);
    assert_eq!(helpers_line(&w).unwrap().1, 1);
}

/// Nova begins anew while another computer does not answer: all that it had stands there, with the sign for it, and since when.
#[test]
fn what_was_there_of_a_computer_that_does_not_answer_is_there_after_a_start() {
    let mut w = World::new(2);
    let [first, second] = ["first", "second"].map(|it| w.thread(0, it));
    let put_by = w.thread(0, "put by");
    w.all[0].change(put_by, |it| it.settled = true);
    close_all(&mut w);
    waits(&mut w, 600_000);
    w.away(0);
    w.app.close_and_open(&mut w.all);
    hears_only(&mut w, 1);
    w.app.desk.hear(&road(0), Down::Bye { words: nova_model::AWAY.into() });
    w.act();
    for id in [first, second] {
        assert!(stands_alone(&w, id), "{:?}", w.app.desk.left());
        assert!(w.app.desk.absent_from(id).is_some_and(|it| it.seen > 0), "it says since when");
    }
    assert_eq!(w.app.desk.put_by(), [put_by]);
    let it = &w.app.desk.computers()[0];
    assert!((it.reach, it.now) == (Reach::Away, false) && it.seen > 0 && it.version.is_some(), "{it:?}");
    assert!(w.app.desk.computers()[1].now);
    w.rest();
    assert!(w.app.desk.computers()[0].now, "and its version is that of today");
}

/// As large as the list of somebody who has many at work: helpers of helpers, at both computers, half of them settled.
#[test]
fn of_hundreds_of_helpers_none_stands_in_settled_by_itself() {
    let mut w = World::new(2);
    let space = [0, 1].map(|at| w.all[at].spaces()[0]);
    let own: Vec<_> = (0..48).map(|n| w.all[0].thread(space[0], &format!("Session {n}"))).collect();
    let mut helpers = vec![];
    for n in 0..310 {
        let (at, from) = (usize::from(n % 3 == 0), if n % 15 == 14 { helpers[n - 7] } else { own[n % 48] });
        let id = w.all[at].thread(space[at], &format!("Helper {n}"));
        w.all[at].change(id, |it| (it.from, it.settled) = (Some(from), n % 2 == 0));
        helpers.push(id);
    }
    own[..40].iter().for_each(|it| w.all[0].change(*it, |it| it.settled = true));
    w.rest();
    let stands = |w: &World, all: &[ThingId], when: &str| {
        let there: BTreeSet<_> = w.app.desk.put_by().into_iter().collect();
        assert_eq!((there, w.app.desk.many_put_by()), (all.iter().copied().collect(), all.len()), "{when}");
    };
    stands(&w, &own[..40], "both are there");
    w.away(0);
    stands(&w, &own[..40], "the one with the sessions sleeps");
    w.app.close_and_open(&mut w.all);
    hears_only(&mut w, 1);
    stands(&w, &own[..40], "a new window, and it still sleeps");
    for first in [1, 0] {
        begins_without_lists(&mut w);
        hears_only(&mut w, first);
        stands(&w, if first == 0 { &own[..40] } else { &[] }, "nothing on the disk, and one of them answers");
        w.rest();
        stands(&w, &own[..40], "and then the other one");
    }
}

/// Its helpers came back unsettled in the same moment.
#[test]
fn who_helps_a_session_is_settled_with_it_and_comes_back_with_it() {
    let mut w = World::new(1);
    let [boss, helper, deep, pinned, other] = ["boss", "helper", "deep", "pinned", "other"].map(|it| w.thread(0, it));
    for (one, of) in [(helper, boss), (deep, helper), (pinned, boss)] {
        w.all[0].change(one, |it| it.from = Some(of));
    }
    w.all[0].change(pinned, |it| it.pinned = true);
    w.all[0].change(helper, |it| it.mark = Mark::Working { work: Work::Run });
    let tabs: Vec<_> = w.app.desk.tabs().iter().map(|it| it.id).collect();
    tabs.into_iter().for_each(|it| w.app.desk.close_tab(it));
    w.rest();
    let names = |w: &World, ids: &[ThingId]| {
        let mut all: Vec<_> = ids.iter().map(|it| w.app.desk.entry(*it).unwrap().name.to_owned()).collect();
        all.sort();
        all.join(" ")
    };
    let rows = |w: &mut World| {
        w.rest();
        let list: Vec<_> = w
            .app
            .desk
            .left()
            .iter()
            .filter_map(|it| if let Left::One(id) | Left::In(id) = it { Some(*id) } else { None })
            .collect();
        (names(w, &list), names(w, w.app.desk.settled()))
    };
    assert_eq!(rows(&mut w), ("boss other".into(), "".into()));
    w.app.desk.settle(boss, true);
    w.app.act(&mut w.all);
    let list: Vec<_> = w.app.desk.threads().to_vec();
    assert_eq!(names(&w, &list), "other pinned", "in the same moment, before the computer has answered");
    assert_eq!(rows(&mut w), ("other pinned".into(), "boss".into()));
    // Also one that was settled by itself before is no second line there.
    w.all[0].change(deep, |it| it.settled = true);
    assert_eq!(rows(&mut w).1, "boss");
    // It needs the person, and only while it does.
    w.all[0].change(helper, |it| it.mark = Mark::Asks);
    assert_eq!(rows(&mut w), ("helper other pinned".into(), "boss".into()));
    w.all[0].change(helper, |it| it.mark = Mark::Fresh);
    assert_eq!(rows(&mut w), ("other pinned".into(), "boss".into()));
    w.app.shows.clear();
    w.app.desk.settle(boss, false);
    w.act();
    assert!(w.app.shows.contains(&Show::Thing(boss)), "what is open of its helper says it too: {:?}", w.app.shows);
    assert_eq!(rows(&mut w).0, "boss other");
}

/// What fills the room has its talk beside it, narrow, and Escape puts both back.
#[test]
fn a_tool_that_fills_the_room_keeps_its_talk_beside_it() {
    let mut w = World::new(1);
    let a = View::Thing(w.thread(0, "a"));
    let pane = w.pane(a);
    w.app.desk.open_tool(pane, Opens::Terminal);
    w.act();
    let shell = w.app.desk.tab().unwrap().panes().iter().map(|p| p.view).find(|it| *it != a).unwrap();
    let was = w.panes();
    w.app.desk.fill(w.pane(shell));
    let large = [(a, [0, 0, 28, 100]), (shell, [28, 0, 72, 100])];
    assert_eq!(w.panes(), large);
    // One talks there, and it stays large.
    w.app.desk.focus_pane(w.pane(a));
    assert_eq!((w.app.desk.front(), w.panes()), (a, large.to_vec()));
    // No room for both: the talk goes, whoever has the keyboard.
    let (alone, behind) = w.app.desk.tab().unwrap().fitting(|tab| tab.panes().len() < 2);
    assert_eq!((alone.front(), alone.panes().len(), behind[0].view), (shell, 1, a));
    w.press("Escape");
    assert_eq!(w.panes(), was);
    // The talk alone can fill it as well.
    w.app.desk.fill(w.pane(a));
    assert_eq!(w.panes(), [(a, [0, 0, 100, 100])]);
}

#[test]
fn a_session_carries_its_tools() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    w.app.desk.go(View::Thing(a));
    let pane = w.pane(View::Thing(a));
    w.app.desk.open_tool(pane, Opens::Terminal);
    let shell = w.app.desk.front().thing().unwrap();
    w.rest();
    let alone = |w: &World| {
        let one = |l: &Left| if let Left::One(id) = l { Some(*id) } else { None };
        let mut all: Vec<_> = w.app.desk.left().iter().filter_map(one).collect();
        all.sort();
        all
    };
    let mut both = [a, b];
    both.sort();
    assert_eq!(alone(&w), both, "the terminal is no line of its own");
    // Closed, it is still none, and everything comes back with the session.
    let tab = w.app.desk.tab().unwrap().id;
    w.app.desk.close_tab(tab);
    w.act();
    assert_eq!(alone(&w), both);
    w.app.desk.go(View::Thing(a));
    assert_eq!((w.tools(), w.app.desk.front()), (vec![vec![View::Thing(shell)]], View::Thing(a)));
    // Also in a window that never had it open, and by the way of the terminal.
    w.app = App::new(1, 77);
    w.rest();
    w.app.desk.go(View::Thing(shell));
    assert_eq!((w.tools(), w.app.desk.front()), (vec![vec![View::Thing(shell)]], View::Thing(shell)));
    // When it needs me its session says so. A tool never gets a line: the list is for sessions.
    let tab = w.app.desk.tab().unwrap().id;
    w.app.desk.close_tab(tab);
    w.all[0].change(shell, |t| t.mark = Mark::Asks);
    w.rest();
    assert_eq!((alone(&w), w.app.desk.waits(a), w.app.desk.waits(b)), (both.to_vec(), true, false));
    w.all[0].change(shell, |t| t.mark = Mark::Seen);
    w.rest();
    // Dragged out it is a tab by itself, and beside another session it is that one's.
    w.app.desk.go(View::Thing(shell));
    w.put(Hold::Thing(shell), Onto::Strip(None));
    w.rest();
    assert_eq!((alone(&w).len(), w.tabs().concat().len()), (2, 2));
    w.app.desk.go(View::Thing(b));
    w.put(Hold::Thing(shell), Onto::Pane(w.pane(View::Thing(b)), Side::Right));
    w.rest();
    assert_eq!((alone(&w).len(), w.app.desk.thing(shell).unwrap().with), (2, Some(b)));
    // What is deleted takes it along.
    w.app.desk.delete(b);
    w.rest();
    assert!(w.app.desk.thing(shell).is_none() && w.app.desk.thing(b).is_none());
}

/// A helper within the program of a thread, also of Nova's own: in no list, and one press away from the talk it is for.
#[test]
fn a_helper_within_a_program_hangs_at_its_talk_and_opens_beside_it() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    let a = w.thread(0, "a");
    let run = Some(RunId(w.all[0].id()));
    let works = Mark::Working { work: Work::Help };
    let helper = |w: &mut World, of: ThingId| {
        let id = w.thread(0, "Count the files");
        w.all[0].change(id, |t| (t.from, t.inside, t.mark) = (Some(of), true, works));
        w.rest();
        id
    };
    let (one, of_nova) = (helper(&mut w, a), helper(&mut w, nova));
    let tabs: Vec<_> = w.app.desk.tabs().iter().map(|t| t.id).collect();
    tabs.into_iter().for_each(|tab| w.app.desk.close_tab(tab));
    let mut asked = call(Tool::Agent, "Count the files", None);
    if let Body::Call(call) = &mut asked {
        (call.state, call.helper) = (CallState::Running, Some(one));
    }
    let item = w.all[0].item(a, run, asked);
    w.all[0].write(vec![], vec![item]);
    w.all[0].change(a, |t| t.mark = works);
    w.rest();
    let desk = &w.app.desk;
    let left = desk.left();
    let listed = |id| desk.threads().contains(&id) || left.iter().any(|it| matches!(it, Left::One(t) if *t == id));
    assert_eq!((listed(one), listed(of_nova), desk.running(), desk.all_agents()), (false, false, &[a][..], vec![a]));
    // It is not laid beside the talk before somebody asks for it.
    w.app.desk.go(View::Thing(a));
    w.rest();
    assert_eq!(w.tools(), Vec::<Vec<View>>::new());
    let hang: Vec<_> = w.app.desk.helping(a).iter().map(|it| it.thing).collect();
    assert_eq!(hang, [Some(one)], "it hangs there once");
    w.app.desk.go(View::Thing(one));
    assert_eq!((w.tools(), w.tabs().concat()), (vec![vec![View::Thing(one)]], vec!["a"]));
}

#[test]
fn what_does_not_fit_goes_one_by_one_and_the_empty_first() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    w.app.desk.go(View::Thing(a));
    w.put(Hold::Thing(b), Onto::Pane(w.pane(View::Thing(a)), Side::Right));
    w.app.desk.go(View::Changes(a));
    w.app.desk.split(Side::Right);
    let changes = w.pane(View::Changes(a));
    w.app.desk.focus_pane(changes);
    let tab = w.app.desk.tab().unwrap().clone();
    let left = |columns: usize| {
        let (tab, behind) = tab.fitting(|t| t.panes().len() <= columns);
        assert_eq!(tab.panes().len() + behind.len(), 4);
        assert!(tab.panes().iter().all(|p| (p.area.w - 1.0 / columns as f32).abs() < 0.001), "all as wide");
        tab.panes().iter().map(|p| p.view).collect::<Vec<_>>()
    };
    assert_eq!(left(3), [View::Thing(a), View::Changes(a), View::Thing(b)]);
    assert_eq!(left(2), [View::Thing(a), View::Changes(a)]);
    assert_eq!(left(1), [View::Changes(a)]);
}

#[test]
fn keeping_agents_up_to_date_takes_a_press_even_when_an_agent_asks() {
    let mut w = World::new(2);
    let ids = [w.all[0].make_nova(), w.all[1].make_nova()];
    w.rest();
    for (to, before) in [("on", false), ("off", true)] {
        let set =
            tools::SetHere { id: Uuid::now_v7(), key: Some("Update agents automatically".into()), to: Some(to.into()) };
        w.app.desk.hear(&road(0), Down::SetHere(set));
        let out = w.app.desk.take();
        let asked = out
            .iter()
            .find_map(|it| match it {
                Out::Say { up: Up::Paged { answer, .. }, .. } => answer.set.as_ref(),
                _ => None,
            })
            .unwrap();
        assert!(asked.asks && asked.key == "renews" && asked.now == to, "{asked:?}");
        assert!(ids.iter().all(|id| w.app.desk.thing(*id).unwrap().renews == before));
        assert!(w.app.desk.set(&asked.key, &asked.now));
        w.rest();
        assert!(ids.iter().all(|id| w.app.desk.thing(*id).unwrap().renews != before));
    }
}

#[test]
fn which_browser_agents_use_is_set_by_the_person_on_all_computers_alike() {
    let mut w = World::new(2);
    let ids = [w.all[0].make_nova(), w.all[1].make_nova()];
    w.rest();
    let at = |w: &World| ids.map(|id| w.app.desk.thing(id).unwrap().browser);
    let it = w.app.desk.setting("agents-use").unwrap();
    assert_eq!((it.whole(), it.now.as_str(), it.about.as_str()), ("Browser for agents".to_owned(), "nova", ""));
    assert_eq!(it.all.iter().map(|it| it.1.as_str()).collect::<Vec<_>>(), ["Nova's browser", "Ask me", "Any browser"]);
    // An agent only proposes it.
    let set = tools::SetHere { id: Uuid::now_v7(), key: Some("agents-use".into()), to: Some("Any browser".into()) };
    w.app.desk.hear(&road(0), Down::SetHere(set));
    let out = w.app.desk.take();
    let asked = out.iter().find_map(|it| match it {
        Out::Say { up: Up::Paged { answer, .. }, .. } => answer.set.as_ref(),
        _ => None,
    });
    assert!(asked.is_some_and(|it| it.asks && it.now == "any"), "{asked:?}");
    assert_eq!(at(&w), [Browser::Nova; 2]);
    for (to, by) in [("any", Browser::Any), ("ask", Browser::Ask), ("nova", Browser::Nova)] {
        assert!(w.app.desk.set("agents-use", to));
        w.rest();
        assert_eq!((at(&w), w.app.desk.setting("agents-use").unwrap().now.as_str()), ([by; 2], to));
    }
    // Where two differ it shows the one that lets them the least.
    w.all[1].change(ids[1], |t| t.browser = Browser::Any);
    w.rest();
    assert_eq!(w.app.desk.browser(), Browser::Nova);
}

#[test]
fn a_single_computer_that_updates_agents_can_always_be_stopped() {
    let mut w = World::new(2);
    assert!(!w.app.desk.renews());
    let ids = [w.all[0].make_nova(), w.all[1].make_nova()];
    w.all[1].change(ids[1], |t| t.renews = true);
    w.rest();
    assert_eq!(w.app.desk.setting("renews").unwrap().now, "on");
    assert!(w.app.desk.set("renews", "off"));
    w.rest();
    assert!(ids.iter().all(|id| !w.app.desk.thing(*id).unwrap().renews));
}

#[test]
fn the_main_agent_has_a_place_of_its_own_and_is_in_no_list() {
    let mut w = World::new(2);
    let nova_key = Key { ctrl: true, cmd: false, shift: false, alt: false, name: "j" };
    // Nobody said yet which one it is: the key is taken and nothing happens.
    assert!(w.app.desk.press(nova_key));
    assert_eq!((w.app.desk.front(), w.app.desk.nova()), (View::Control, None));
    let nova = w.all[0].make_nova();
    let other = w.all[1].make_nova();
    let shop = w.thread(0, "Shop");
    let blank = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.press(nova_key);
    w.rest();
    // Nova takes the place of no tab and has none of its own.
    assert_eq!((w.app.desk.front(), w.app.desk.nova()), (View::Thing(nova), Some(nova)));
    assert_eq!(w.tabs()[0], ["Shop", words::NEW]);
    assert!(w.app.desk.tabs().iter().all(|t| !t.here));
    assert!(w.app.desk.threads().is_empty() && w.app.desk.settled().is_empty(), "{other} is one too");
    w.app.desk.typed(nova, "What is everyone working on?");
    w.app.desk.send(nova, None);
    w.rest();
    assert_eq!(said(&w.rows(nova)[0]).0, "What is everyone working on?");
    // It cannot be put away, moved or deleted.
    w.app.desk.press(Key { name: "e", ..nova_key });
    w.app.desk.delete(nova);
    w.app.desk.rename(nova, "Bob");
    w.app.desk.move_to(nova, w.all[0].spaces()[0]);
    let here = w.app.desk.tab().unwrap().at;
    let first = w.app.desk.tabs()[0].id;
    w.app.desk.put_down(Hold::Pane(here), Onto::Tab(first));
    w.app.desk.put_down(Hold::Thing(other), Onto::Strip(None));
    w.rest();
    assert_eq!((w.app.desk.front(), w.app.desk.entry(nova).unwrap().name), (View::Thing(nova), "Nova"));
    // A page beside it stands under Threads, and what is made there is made in a real project.
    let beside = w.app.desk.split(Side::Right).unwrap();
    w.app.desk.typed(beside, "Look at the numbers");
    w.app.desk.send(beside, None);
    w.rest();
    assert_eq!(w.app.desk.threads(), [beside]);
    assert_eq!(w.app.desk.entry(beside).unwrap().project, "Shop");
    // After a restart without its computer it is known at once.
    w.app.desk.close_pane(w.app.desk.tab().unwrap().at);
    w.away(0);
    w.app.close_and_open(&mut w.all);
    assert!(!w.app.desk.threads().contains(&nova) && w.tabs()[0] == ["Shop"]);
    assert_eq!(w.app.desk.front(), View::Thing(nova));
    // Closed, it does not come back as the last closed tab.
    w.app.desk.press(Key { name: "w", ..nova_key });
    assert_ne!(w.app.desk.front(), View::Thing(nova));
    w.app.desk.press(Key { name: "t", shift: true, ..nova_key });
    assert_ne!(w.app.desk.front(), View::Thing(nova));
    let _ = (shop, blank);
}

#[test]
fn one_talks_with_the_same_nova_on_every_computer() {
    let mut w = World::new(2);
    let (here, there) = (w.all[0].make_nova(), w.all[1].make_nova());
    w.rest();
    let talked = |w: &mut World, at: usize, nova: ThingId, touched: Ms| {
        w.all[at].change(nova, |it| (it.mark, it.touched) = (Mark::Seen, touched));
        w.rest();
    };
    let opens = |w: &mut World| {
        w.app.desk.go(View::Control);
        w.press("Ctrl+j");
        assert_eq!(w.app.desk.front(), View::Thing(w.app.desk.nova().unwrap()));
        w.app.desk.nova().unwrap()
    };
    assert_eq!(opens(&mut w), here, "nobody talked with any");
    // On the other computer, while the empty one is open here.
    w.app.desk.typed(here, "What");
    talked(&mut w, 1, there, 5_000);
    assert_eq!(w.app.desk.front(), View::Thing(here), "in the middle of a word");
    w.app.desk.typed(here, "");
    talked(&mut w, 1, there, 5_001);
    assert_eq!(w.app.desk.front(), View::Thing(there));
    assert_eq!(opens(&mut w), there);
    assert!(w.app.desk.threads().is_empty());
    // It cannot answer now, but one can.
    w.app.desk.go(View::Control);
    w.away(1);
    assert_eq!(opens(&mut w), here);
    talked(&mut w, 0, here, 6_000);
    w.app.link_anew(&mut w.all, 1);
    w.rest();
    assert_eq!(opens(&mut w), here, "the last talk");
    // The other talk is still to be found, and while one is in it nothing jumps.
    assert_eq!(w.app.desk.threads(), [there]);
    assert_eq!(w.app.desk.entry(there).unwrap().computer, Some("PC 1"));
    w.app.desk.go(View::Thing(there));
    w.rest();
    talked(&mut w, 0, here, 7_000);
    assert_eq!((w.app.desk.nova(), w.app.desk.threads()), (Some(there), &[here][..]));
}

#[test]
fn a_deleted_thread_leaves_what_stood_beside_it() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    w.put(Hold::Thing(a), Onto::Pane(w.pane(View::Thing(b)), Side::Left));
    w.app.desk.delete(a);
    w.rest();
    assert_eq!((w.panes(), w.app.desk.front()), (vec![(View::Thing(b), [0, 0, 100, 100])], View::Thing(b)));
    w.app.desk.delete(b);
    w.rest();
    assert!(
        matches!((w.app.desk.tabs().len(), w.app.desk.front()), (1, View::New(_))),
        "a new chat, and not the Inbox"
    );
}

/// A file that came with a letter, or a ticket: a tab that the Inbox opened. Nothing else is open, and no new chat comes.
#[test]
fn a_page_that_the_inbox_opened_closes_back_to_the_inbox() {
    let mut w = World::new(1);
    let nova = w.app.desk.nova().unwrap_or(w.app.desk.new_tab(Strip::Agent));
    let page = || Kind::Page { url: "https://linear.app/orchard/issue/APP-7".into(), profile: Profile::Mine };
    w.app.desk.go(View::Control);
    // Also when it was open already.
    for _ in 0..2 {
        w.app.desk.page_as_tab(nova, page(), "APP-7");
        w.rest();
        assert_ne!(w.app.desk.front(), View::Control);
        w.app.desk.go(View::Control);
    }
    w.app.desk.page_as_tab(nova, page(), "APP-7");
    w.rest();
    w.press("Ctrl+w");
    assert_eq!(w.app.desk.front(), View::Control);
}

/// Who closes everything wants to begin something. The Inbox is for who goes there.
#[test]
fn the_last_one_closed_leaves_a_new_chat_whichever_way_it_goes() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    for goes in ["Ctrl+w", "Ctrl+e"] {
        // Who was in the Inbox before does not come back there either.
        w.app.desk.go(View::Control);
        w.app.desk.go(View::Thing(a));
        w.press(goes);
        assert!(matches!((w.app.desk.tabs().len(), w.app.desk.front()), (1, View::New(_))), "{goes}");
        let page = w.app.desk.front();
        w.press("Ctrl+w");
        assert_eq!((w.app.desk.tabs().len(), w.app.desk.front()), (1, page), "an empty one that is alone stays");
    }
    // Something else closed it while I am in the Inbox: there I stay, until I close that as well.
    let tab = w.app.desk.tab().unwrap().id;
    w.app.desk.go(View::Control);
    w.app.desk.close_tab(tab);
    assert_eq!((w.app.desk.tabs().len(), w.app.desk.front()), (0, View::Control));
    w.press("Ctrl+w");
    assert!(matches!((w.app.desk.tabs().len(), w.app.desk.front()), (1, View::New(_))));
}

#[test]
fn the_plan_and_the_changes_stand_beside_their_thread() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    w.app.desk.go(View::Plan(a));
    // The side begins with 46 of 100, as the owner said on 25 December.
    let half = |view| vec![(View::Thing(a), [0, 0, 54, 100]), (view, [54, 0, 46, 100])];
    assert_eq!((w.panes(), w.app.desk.front()), (half(View::Plan(a)), View::Thing(a)));
    w.app.desk.go(View::Changes(a));
    // Its keys work at once.
    assert_eq!((w.panes(), w.app.desk.front()), (half(View::Changes(a)), View::Changes(a)));
}

/// Its tab was closed with them at its side. It came back with them, and they were opened beside that once more.
#[test]
fn the_changes_of_a_session_whose_tab_was_closed_with_them_are_there_once() {
    for view in [View::Changes, View::Plan, View::Windows] {
        let mut w = World::new(1);
        let (a, _) = (w.thread(0, "a"), w.thread(0, "b"));
        w.app.desk.go(view(a));
        w.app.desk.go(View::Thing(a));
        let tab = w.app.desk.tab().unwrap().id;
        w.app.desk.close_tab(tab);
        w.app.desk.go(view(a));
        assert_eq!(w.tools(), vec![vec![view(a)]]);
    }
}

/// The person put a page away while its computer was not there, and opened it again. Wherever Nova is closed while the
/// connection comes back, the late word that it is put away does not close it in front of them.
#[test]
fn a_page_that_was_put_away_and_opened_again_stays_open() {
    let road = |steps: usize| {
        let mut w = World::new(1);
        let a = w.thread(0, "a");
        let space = w.all[0].spaces()[0];
        let page = w.page(space, "one.example", Some(a));
        w.away(0);
        w.app.desk.settle(page, true);
        w.app.desk.go(View::Thing(page));
        for _ in 0..steps {
            w.act();
            w.app.step(&mut w.all, 0, &mut w.rng);
        }
        w.app.close_and_open(&mut w.all);
        w.rest();
        assert!(w.app.desk.thing(page).unwrap().settled);
        w.app.desk.front() == View::Thing(page)
    };
    let gone: Vec<_> = (0..40).filter(|steps| !road(*steps)).collect();
    assert!(gone.is_empty(), "closed in front of the person after {gone:?} steps");
}

/// What the person did with it was refused, so it is put away as before. Put away anew elsewhere, it goes.
#[test]
fn what_is_put_away_stays_open_when_a_change_of_it_is_refused() {
    let mut w = World::new(1);
    w.thread(0, "a");
    let space = w.all[0].spaces()[0];
    let id = ThingId(w.all[0].id());
    let now = w.all[0].now;
    w.all[0].put(Thing::new(id, space, Kind::Terminal { shell: None }, "Terminal".into(), now));
    w.rest();
    w.app.desk.settle(id, true);
    w.rest();
    w.app.desk.go(View::Thing(id));
    w.act();
    w.app.desk.typed(id, "refuse");
    w.app.desk.send(id, None);
    w.act();
    assert!(!w.app.desk.thing(id).unwrap().settled);
    w.rest();
    assert_eq!((w.app.desk.front(), w.app.desk.thing(id).unwrap().settled), (View::Thing(id), true));
    w.all[0].change(id, |it| it.pressed(false, 0));
    w.rest();
    w.all[0].now += 60_000;
    let now = w.all[0].now;
    w.all[0].change(id, |it| it.pressed(true, now));
    w.rest();
    assert_ne!(w.app.desk.front(), View::Thing(id));
}

#[test]
fn tools_beside_a_talk_are_tabs_of_one_pane() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    // The side begins with 46 of 100, as the owner said on 25 December.
    let half = |view| vec![(View::Thing(a), [0, 0, 54, 100]), (view, [54, 0, 46, 100])];
    // Nothing opened: no pane.
    assert_eq!((w.tools(), w.panes().len()), (vec![], 1));
    // The first one from the plus of the talk.
    w.app.desk.open_tool(w.pane(View::Thing(a)), Opens::Changes);
    assert_eq!((w.panes(), w.app.desk.front()), (half(View::Changes(a)), View::Changes(a)));
    w.app.desk.go(View::Plan(a));
    assert_eq!(w.tools(), vec![vec![View::Changes(a), View::Plan(a)]]);
    assert_eq!(w.panes(), half(View::Plan(a)));
    // Any number of a kind, from the plus of the pane, and the keyboard goes along.
    let pane = w.pane(View::Plan(a));
    w.app.desk.open_tool(pane, Opens::Terminal);
    let one = w.app.desk.front().thing().unwrap();
    // It says "Terminal" at once.
    w.app.desk.open_tool(pane, Opens::Terminal);
    let two = w.app.desk.front().thing().unwrap();
    w.rest();
    let all = [View::Changes(a), View::Plan(a), View::Thing(one), View::Thing(two)];
    assert_eq!((w.tools(), w.panes()), (vec![all.to_vec()], half(View::Thing(two))));
    assert_eq!(w.app.desk.thing(one).map(|t| t.workspace), w.app.desk.thing(a).map(|t| t.workspace));
    // What is there already comes to the front, and is there once.
    w.app.desk.open_tool(pane, Opens::Changes);
    assert_eq!((w.app.desk.front(), w.tools()[0].len()), (View::Changes(a), 4));
    // An empty page is a tool too, until an address makes something of it.
    w.app.desk.open_tool(pane, Opens::Page);
    let View::New(page) = w.app.desk.front() else { panic!() };
    assert_eq!(w.tools()[0].last(), Some(&View::New(page)));
    w.app.desk.start(page, Kind::Page { url: "https://one.example".into(), profile: Profile::Mine }, "one");
    w.rest();
    assert_eq!((w.app.desk.front(), w.tools()[0].len()), (View::Thing(page), 5));
    // The cross takes one out, wherever it stands. What stood behind it comes to the front only if it was in front.
    w.app.desk.shut_tool(View::Thing(one));
    assert_eq!((w.app.desk.front(), w.tools()[0].len()), (View::Thing(page), 4));
    w.app.desk.shut_tool(View::Thing(page));
    assert_eq!(w.app.desk.front(), View::Thing(two));
    // A terminal that is shut is put away with its session, and in no list of its own.
    assert!(w.app.desk.thing(one).is_some_and(|t| t.settled) && w.app.desk.settled().is_empty());
    for view in [View::Thing(two), View::Plan(a), View::Changes(a)] {
        assert_eq!(w.app.desk.tab().unwrap().tools(pane).len(), w.tools()[0].len());
        w.app.desk.shut_tool(view);
    }
    assert_eq!((w.tools(), w.panes()), (vec![], vec![(View::Thing(a), [0, 0, 100, 100])]));
    assert_eq!(w.app.desk.front(), View::Thing(a));
}

impl World {
    fn aside(&self, talk: ThingId) -> Option<Aside> {
        self.app.desk.aside(self.pane(View::Thing(talk)))
    }

    /// The person presses this link in what the agent of `from` says.
    fn follows(&mut self, from: ThingId, link: &str) -> ThingId {
        self.app.desk.go(View::Thing(from));
        assert!(self.app.desk.follow(from, link), "{link}");
        self.rest();
        self.app.desk.front().thing().unwrap()
    }
}

/// The owner, 25 December: links "open up in a top tab instead of side by side".
#[test]
fn what_i_open_from_a_session_stands_in_its_own_side_and_never_in_the_row_on_top() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    // It stands in the row on top already, because I opened it for myself.
    let own = w.app.desk.new_tab(Strip::Browser);
    w.app.desk.start(own, Kind::Page { url: "http://localhost:3000".into(), profile: Profile::Mine }, "localhost:3000");
    w.rest();
    let row = |w: &World| w.tabs().map(|it| it.into_iter().map(str::to_owned).collect::<Vec<_>>());
    let top = row(&w);
    let of_a = w.follows(a, "localhost:3000");
    assert_eq!((w.tools(), row(&w)), (vec![vec![View::Thing(of_a)]], top.clone()));
    // Each session has its own, and the same address again is the one that is there.
    let of_b = w.follows(b, "localhost:3000");
    assert!(of_a != own && of_b != own && of_a != of_b);
    assert_eq!(
        (w.follows(b, "http://localhost:3000/"), w.follows(a, "localhost:3000"), w.tools()[0].len()),
        (of_b, of_a, 1)
    );
    assert_eq!(row(&w), top);
    // A session that no tab shows comes with it.
    let tab = w.app.desk.tab().unwrap().id;
    w.app.desk.close_tab(tab);
    w.app.desk.go(View::Control);
    assert!(w.app.desk.follow(a, "https://two.example"));
    w.rest();
    assert_eq!((w.tools()[0].len(), w.app.desk.tabs().len()), (2, 3));
    // A page that is taken for itself is one more, on top.
    w.app.desk.page_as_tab(a, Kind::Page { url: "https://two.example".into(), profile: Profile::Mine }, "two.example");
    w.rest();
    assert_eq!((w.panes().len(), w.tabs()[1].len()), (1, 2));
    let alone = w.app.desk.front();
    w.app.desk.go(View::Thing(a));
    w.app.desk.page_as_tab(a, Kind::Page { url: "https://two.example/".into(), profile: Profile::Mine }, "two.example");
    assert_eq!((w.app.desk.front(), w.tabs()[1].len()), (alone, 2));
}

/// The main agent has no project. Its files still belong to its computer, even when a local tab has the same path.
#[test]
fn a_file_from_remote_nova_stays_on_its_computer() {
    let page = || Kind::Page { url: files::file_url("/work/May totals.xlsx"), profile: Profile::Mine };
    for top in [false, true] {
        let mut w = World::new(2);
        let local = w.thread(0, "Local");
        let there = w.all[1].make_nova();
        w.rest();
        w.app.desk.page_as_tab(local, page(), "Local copy");
        w.rest();
        let copy = w.app.desk.front();
        assert!(w.app.desk.is_here(copy.thing().unwrap()));
        w.app.desk.go(View::Thing(there));
        w.rest();
        let d = &mut w.app.desk;
        assert_eq!(d.project_of(there), None);
        assert!(!d.is_here(there));
        if top {
            d.page_as_tab(there, page(), "May totals.xlsx")
        } else {
            d.page_beside(there, page(), "May totals.xlsx")
        }
        let file = d.front().thing().unwrap();
        assert_ne!(View::Thing(file), copy);
        let made: Vec<_> = d
            .take()
            .into_iter()
            .filter_map(|out| match out {
                Out::Say { road, up: Up::Do(Do { act: Act::Make { id, workspace, .. }, .. }) } if id == file => {
                    Some((road, workspace))
                }
                _ => None,
            })
            .collect();
        assert_eq!(made, [(road(1), w.all[1].spaces()[0])], "as a tab: {top}");
        assert!(!d.is_here(file));
        assert_eq!(d.tab().unwrap().panes().len(), if top { 1 } else { 2 });
        w.rest();
    }
}

/// A guest can read a shared copy. A path in a message grants access to neither computer's files.
#[test]
fn a_path_in_somebody_elses_room_never_makes_a_file_page() {
    let (mut w, talk) = guest();
    let d = &mut w.app.desk;
    let before = (d.front(), d.tabs().len(), d.tab().unwrap().views());
    let page = || Kind::Page { url: files::file_url("/work/May totals.xlsx"), profile: Profile::Mine };
    d.page_beside(talk, page(), "May totals.xlsx");
    d.page_as_tab(talk, page(), "May totals.xlsx");
    let made: Vec<_> = d
        .take()
        .into_iter()
        .filter_map(|out| match out {
            Out::Say { road, up: Up::Do(Do { act: Act::Make { .. }, .. }) } => Some(road),
            _ => None,
        })
        .collect();
    assert!(made.is_empty(), "made a page on {made:?}");
    assert_eq!((d.front(), d.tabs().len(), d.tab().unwrap().views()), before);
}

/// A link in my session must not bring up the agent's signed-in page, even at the same address.
#[test]
fn links_reuse_a_page_only_in_the_same_profile() {
    let mut w = World::new(1);
    let a = w.thread(0, "orders");
    let space = w.all[0].spaces()[0];
    // Pages reported by a helper are put beside its session even when they ask for a tab.
    // Here the person opened a standalone tab, then followed a link to the same URL.
    let open = |w: &mut World, profile| {
        w.app.desk.page_as_tab(a, Kind::Page { url: "https://shop.example/orders/".into(), profile }, "Orders");
        w.rest();
        w.app.desk.front().thing().unwrap()
    };
    let agent = open(&mut w, Profile::Agents);
    assert_eq!(open(&mut w, Profile::Agents), agent);
    let mine = open(&mut w, Profile::Mine);
    assert_ne!(mine, agent, "my link went to the agent's tab");
    assert_eq!(open(&mut w, Profile::Agents), agent);
    assert_eq!(open(&mut w, Profile::Mine), mine);

    let side = w.page_of(Profile::Agents, space, "shop.example/orders", Some(a));
    w.app.desk.go(View::Thing(side));
    w.rest();
    let same = w.follows(a, "https://shop.example/orders");
    assert_ne!(same, side, "the agent's page beside the talk was reused");
    assert_ne!(same, mine, "my tab on top took the place of the side");
    assert_eq!(w.follows(a, "https://shop.example/orders/"), same);
}

/// The owner, 26 December: with Cmd it opens in a new tab, as everywhere else.
#[test]
fn what_opens_in_a_tab_of_its_own_opens_behind_or_in_front_and_only_once() {
    fn apart<T>(w: &mut World, front: bool, does: impl FnOnce(&mut nova_desk::Desk) -> T) {
        let was = w.app.desk.opens_in_a_tab(front);
        does(&mut w.app.desk);
        w.app.desk.opened_in_a_tab(was);
        w.rest();
    }
    let mut w = World::new(1);
    let (a, b, c) = (w.thread(0, "a"), w.thread(0, "b"), w.thread(0, "c"));
    for it in w.app.desk.tabs().iter().map(|it| it.id).collect::<Vec<_>>() {
        w.app.desk.close_tab(it);
    }
    w.app.desk.go(View::Thing(a));
    let stands = |w: &World| (w.app.desk.front(), w.panes().len(), w.app.desk.tabs().len());
    // A session, a page and somebody who helps, and each a second time.
    for _ in 0..2 {
        apart(&mut w, false, |d| d.go(View::Thing(b)));
        assert_eq!(stands(&w), (View::Thing(a), 1, 2));
    }
    for _ in 0..2 {
        apart(&mut w, false, |d| d.look_beside(a, c));
        assert_eq!(stands(&w), (View::Thing(a), 1, 3));
    }
    for _ in 0..2 {
        apart(&mut w, false, |d| assert!(d.follow(a, "https://two.example")));
        assert_eq!(stands(&w), (View::Thing(a), 1, 4));
    }
    // With Shift I am there.
    apart(&mut w, true, |d| d.go(View::Thing(b)));
    assert_eq!(stands(&w), (View::Thing(b), 1, 4));
    // What lies over the window stays, and so does an empty tab.
    let empty = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.run(Command::Find);
    let d = w.thread_behind("d");
    apart(&mut w, false, |it| it.go(View::Thing(d)));
    assert_eq!((w.app.desk.over(), stands(&w)), (Over::Find, (View::New(empty), 1, 6)));
    w.app.desk.run(Command::Escape);
    // What stands at the side of a talk comes out of it: it is never there twice. The empty tab went when it was left.
    w.app.desk.go(View::Thing(a));
    let e = w.thread_behind("e");
    w.app.desk.look_beside(a, e);
    assert_eq!(stands(&w), (View::Thing(e), 2, 5));
    w.app.desk.go(View::Thing(a));
    apart(&mut w, false, |it| it.go(View::Thing(e)));
    assert_eq!(stands(&w), (View::Thing(a), 1, 6));
    // Without Cmd it stands beside, as before.
    w.follows(a, "https://three.example");
    assert_eq!((w.panes().len(), w.app.desk.tabs().len()), (2, 6));
}

/// "When I want to close the pane, it should just close the side pane. If I open this pane it should open those tabs."
#[test]
fn a_side_is_hidden_and_shown_as_it_was_and_each_session_has_its_own() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    w.app.desk.go(View::Thing(a));
    assert_eq!(w.aside(a), Some(Aside::Empty));
    let one = View::Thing(w.follows(a, "https://one.example"));
    w.follows(a, "https://two.example");
    w.app.desk.go(one);
    let line = w.app.desk.tab().unwrap().dividers()[0].id;
    w.app.desk.share(line, 0.7);
    let (open, whole) = (w.panes(), vec![(View::Thing(a), [0, 0, 100, 100])]);
    // The keyboard goes back to the talk.
    w.app.desk.close_pane(w.pane(one));
    assert_eq!((w.panes(), w.app.desk.front(), w.aside(a)), (whole.clone(), View::Thing(a), Some(Aside::Hidden(2))));
    assert!(w.app.desk.tab().unwrap().dividers().is_empty());
    // Another session has its own, and this one is as it was left. After a restart too.
    w.app.desk.go(View::Thing(b));
    w.app.desk.go(View::Changes(b));
    w.app.desk.go(View::Thing(a));
    assert_eq!((w.panes(), w.aside(a)), (whole.clone(), Some(Aside::Hidden(2))));
    w.act();
    w.app.close_and_open(&mut w.all);
    assert_eq!((w.panes(), w.aside(a)), (whole, Some(Aside::Hidden(2))));
    w.app.desk.turn_side(w.pane(View::Thing(a)));
    assert_eq!((w.panes(), w.aside(a), w.app.desk.front()), (open.clone(), Some(Aside::Shown), View::Thing(a)));
    // What I open while it is hidden shows it.
    w.app.desk.turn_side(w.pane(View::Thing(a)));
    w.follows(a, "https://one.example");
    assert_eq!((w.panes(), w.app.desk.front()), (open, one));
    // With its last tab it goes, and the next one is as wide as I made this one.
    w.tools().concat().into_iter().for_each(|it| w.app.desk.shut_tool(it));
    assert_eq!((w.aside(a), w.panes().len()), (Some(Aside::Empty), 1));
    w.follows(a, "https://three.example");
    assert_eq!(w.panes()[0].1[2], 70);
    // Beside each other each has its own, and only that one is hidden.
    w.put(Hold::Thing(b), Onto::Pane(w.pane(w.tools()[0][0]), Side::Right));
    assert_eq!((w.tools().len(), w.aside(a), w.aside(b)), (2, Some(Aside::Shown), Some(Aside::Shown)));
    w.app.desk.turn_side(w.pane(View::Thing(b)));
    assert_eq!((w.panes().len(), w.aside(a), w.aside(b)), (3, Some(Aside::Shown), Some(Aside::Hidden(1))));
    w.app.desk.turn_side(w.pane(View::Thing(a)));
    // One that is taken away takes its side along.
    w.put(Hold::Thing(b), Onto::Strip(None));
    assert_eq!((w.panes().len(), w.aside(b)), (1, Some(Aside::Hidden(1))));
    w.app.desk.go(View::Thing(a));
    assert_eq!((w.panes().len(), w.aside(a)), (1, Some(Aside::Hidden(1))));
}

/// The agent never takes the keyboard, and what I hid stays hidden.
#[test]
fn a_side_that_i_hid_stays_hidden_while_the_agent_opens_more() {
    let mut w = World::new(1);
    let (a, space) = (w.thread(0, "a"), w.all[0].spaces()[0]);
    let first = w.page(space, "one.example", Some(a));
    assert_eq!((w.panes().len(), w.app.desk.front()), (2, View::Thing(a)), "it was empty, and opens");
    w.app.desk.turn_side(w.pane(View::Thing(a)));
    let second = w.page(space, "two.example", Some(a));
    assert_eq!((w.panes().len(), w.aside(a), w.app.desk.front()), (1, Some(Aside::Hidden(2)), View::Thing(a)));
    w.app.desk.turn_side(w.pane(View::Thing(a)));
    assert_eq!((w.panes()[1].0, w.tools()), (View::Thing(first), vec![vec![View::Thing(first), View::Thing(second)]]));
    // Nova closes one of them: it stays hidden.
    w.app.desk.turn_side(w.pane(View::Thing(a)));
    assert!(w.nova_does(Deed::Close, Some(second), None, "").0);
    assert_eq!((w.panes().len(), w.aside(a)), (1, Some(Aside::Hidden(1))));
}

fn standalone_page(w: &mut World) -> ThingId {
    let page = w.app.desk.new_tab(Strip::Browser);
    w.app.desk.start(page, Kind::Page { url: "http://localhost/".into(), profile: Profile::Mine }, "one");
    w.rest();
    assert_eq!(w.app.desk.carrier(page), None);
    assert!(w.tools().is_empty());
    page
}

#[test]
fn a_session_dragged_beside_a_standalone_page_leaves_it_independent() {
    for side in [Side::Right, Side::Left, Side::Down, Side::Up] {
        let mut w = World::new(1);
        let talk = w.thread(0, "B");
        let page = standalone_page(&mut w);
        let pane = w.pane(View::Thing(page));
        w.put(Hold::Thing(talk), Onto::Pane(pane, side));
        w.rest();
        assert_eq!(w.panes().len(), 2);
        assert_eq!(w.app.desk.talk_of(w.pane(View::Thing(talk))), Some(talk));
        assert_eq!(w.app.desk.talk_of(pane), w.app.desk.carrier(page), "{side:?}");
        assert_eq!(w.app.desk.aside(pane), None);
        assert!(w.app.desk.tools_of(talk).is_empty());
    }
}

#[test]
fn a_standalone_page_keeps_its_place_when_a_session_brings_its_own_page() {
    let mut w = World::new(1);
    let talk = w.thread(0, "B");
    let owned = w.page(w.all[0].spaces()[0], "inside.example", Some(talk));
    let page = standalone_page(&mut w);
    let pane = w.pane(View::Thing(page));
    let tab = w.app.desk.tabs().iter().find(|t| t.main == View::Thing(talk)).unwrap().id;
    w.put(Hold::Tab(tab), Onto::Pane(pane, Side::Left));
    w.rest();
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(w.panes().len(), 3);
    assert_eq!(w.app.desk.tools_of(talk), [owned]);
    assert_eq!(w.app.desk.talk_of(w.pane(View::Thing(owned))), Some(talk));
    assert_eq!(w.app.desk.talk_of(w.pane(View::Thing(page))), None);
    assert_eq!(w.tabs(), [vec![], vec!["one"]], "only the standalone page is a browser tab");
    w.put(Hold::Thing(talk), Onto::Strip(None));
    w.rest();
    assert_eq!(w.tools(), [[View::Thing(owned)]]);
    w.app.desk.go(View::Thing(page));
    assert_eq!(w.panes(), [(View::Thing(page), [0, 0, 100, 100])]);
    assert_eq!(w.app.desk.carrier(page), None);
}

#[test]
fn settling_a_standalone_page_after_a_split_leaves_the_session() {
    let mut w = World::new(1);
    let talk = w.thread(0, "B");
    let page = standalone_page(&mut w);
    let pane = w.pane(View::Thing(page));
    w.put(Hold::Thing(talk), Onto::Pane(pane, Side::Right));
    w.rest();
    w.app.desk.focus_pane(pane);
    assert_eq!(w.app.desk.front(), View::Thing(page));
    w.press("Ctrl+e");
    w.rest();
    assert_eq!([page, talk].map(|id| w.app.desk.thing(id).unwrap().settled), [true, false]);
    assert_eq!(w.app.desk.front(), View::Thing(talk));
    assert_eq!(w.tabs(), [vec!["B"], vec![]], "the session is no browser tab");
}

#[test]
fn closing_the_standalone_page_leaves_a_session_and_its_tool_among_sessions() {
    let mut w = World::new(1);
    let talk = w.thread(0, "B");
    let owned = w.page(w.all[0].spaces()[0], "inside.example", Some(talk));
    let other = standalone_page(&mut w);
    let page = standalone_page(&mut w);
    let pane = w.pane(View::Thing(page));
    w.put(Hold::Thing(talk), Onto::Pane(pane, Side::Right));
    w.rest();
    w.app.desk.focus_pane(pane);
    w.press("Ctrl+w");
    w.rest();
    assert_eq!(w.app.desk.tools_of(talk), [owned]);
    let tabs = || w.app.desk.tabs().iter().map(|t| (t.strip, t.main)).collect::<Vec<_>>();
    assert_eq!(tabs(), [(Strip::Agent, View::Thing(talk)), (Strip::Browser, View::Thing(other))]);
}

#[test]
fn a_tab_that_is_let_go_on_a_session_goes_into_its_side() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    let page = w.app.desk.new_tab(Strip::Browser);
    w.app.desk.start(page, Kind::Page { url: "https://one.example".into(), profile: Profile::Mine }, "one.example");
    w.rest();
    let tab = |w: &World| w.app.desk.tabs().iter().find(|t| t.main == View::Thing(page)).unwrap().id;
    let own = tab(&w);
    w.app.desk.go(View::Thing(a));
    w.app.desk.go(View::Changes(a));
    w.put(Hold::Tab(own), Onto::Pane(w.pane(View::Thing(a)), Side::Left));
    w.rest();
    assert_eq!((w.tools(), w.app.desk.front()), (vec![vec![View::Changes(a), View::Thing(page)]], View::Thing(page)));
    assert_eq!((w.app.desk.tabs().len(), w.app.desk.carrier(page)), (2, Some(a)));
    // Up into the row it is a tab for itself, and onto the tab of another session it is in the side of that one.
    w.put(Hold::Thing(page), Onto::Strip(None));
    w.rest();
    assert_eq!((w.app.desk.tabs().len(), w.app.desk.carrier(page)), (3, None));
    let (own, to) = (tab(&w), w.app.desk.tabs().iter().find(|t| t.main == View::Thing(b)).unwrap().id);
    w.put(Hold::Tab(own), Onto::Tab(to));
    w.rest();
    assert_eq!((w.tools(), w.app.desk.carrier(page)), (vec![vec![View::Thing(page)]], Some(b)));
}

#[test]
fn a_tool_that_is_dragged_out_leaves_the_others() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    w.app.desk.go(View::Changes(a));
    let pane = w.pane(View::Changes(a));
    w.app.desk.open_tool(pane, Opens::Terminal);
    let one = w.app.desk.front().thing().unwrap();
    w.rest();
    // To a side of its own pane it is the other half.
    w.put(Hold::Thing(one), Onto::Pane(pane, Side::Right));
    assert_eq!(w.tools(), vec![vec![View::Changes(a)], vec![View::Thing(one)]]);
    // Each half has its own plus, and one with nothing in it goes.
    w.app.desk.open_tool(w.pane(View::Changes(a)), Opens::Terminal);
    let two = w.app.desk.front();
    assert_eq!(w.tools(), vec![vec![View::Changes(a), two], vec![View::Thing(one)]]);
    w.app.desk.shut_tool(View::Changes(a));
    w.app.desk.shut_tool(two);
    assert_eq!(w.tools(), vec![vec![View::Thing(one)]]);
    w.app.desk.go(View::Changes(a));
    // On the strip it is a tab like any other.
    w.put(Hold::Thing(one), Onto::Strip(None));
    assert_eq!((w.tools(), w.app.desk.front(), w.panes().len()), (vec![], View::Thing(one), 1));
    w.app.desk.go(View::Thing(a));
    assert_eq!(w.tools(), vec![vec![View::Changes(a)]]);
    // Held by its head the pane goes with all that is in it.
    w.app.desk.go(View::Plan(a));
    w.put(Hold::Pane(w.pane(View::Changes(a))), Onto::Pane(w.pane(View::Thing(a)), Side::Left));
    assert_eq!(w.tools(), vec![vec![View::Changes(a), View::Plan(a)]]);
    assert_eq!(w.panes()[1], (View::Thing(a), [50, 0, 50, 100]));
    // All of it is there again after a restart.
    let before = (w.tools(), w.panes());
    w.app.flush();
    w.app.die();
    w.rest();
    assert_eq!((w.tools(), w.panes()), before);
}

#[test]
fn the_plus_opens_for_the_talk_at_its_left() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    let other = w.all[0].space("Another project");
    let b = w.all[0].thread(other, "b");
    w.rest();
    w.put(Hold::Thing(b), Onto::Pane(w.pane(View::Thing(a)), Side::Right));
    w.app.desk.go(View::Plan(b));
    let pane = w.pane(View::Plan(b));
    assert_eq!(w.app.desk.talk_of(pane), Some(b));
    w.app.desk.open_tool(pane, Opens::Changes);
    assert_eq!(w.app.desk.front(), View::Changes(b));
    w.app.desk.open_tool(pane, Opens::Terminal);
    let terminal = w.app.desk.front().thing().unwrap();
    w.rest();
    assert_eq!(w.app.desk.thing(terminal).map(|t| t.workspace), Some(other));
}

#[test]
fn words_among_the_tools_are_for_a_page() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    w.app.desk.open_tool(w.pane(View::Thing(a)), Opens::Page);
    let page = w.app.desk.front().thing().unwrap();
    assert!(w.app.desk.is_for_page(page) && !w.app.desk.is_for_page(a));
    w.app.desk.typed(page, "bread with seeds");
    w.app.desk.send(page, None);
    w.rest();
    assert!(matches!(w.app.desk.thing(page).map(|t| &t.kind), Some(Kind::Page { .. })));
    // A window that the page opens is the next tool, not a tab on the strip.
    let next = w.app.desk.page_from(page, "https://two.example".into(), "two", false).unwrap();
    assert_eq!((w.tools(), w.app.desk.tabs().len()), (vec![vec![View::Thing(page), View::Thing(next)]], 1));
    assert_eq!(w.app.desk.front(), View::Thing(next));
    // One that is only to be there later does not come in front.
    w.app.desk.page_from(next, "https://three.example".into(), "three", true).unwrap();
    assert_eq!((w.tools()[0].len(), w.app.desk.front()), (3, View::Thing(next)));
}

#[test]
fn ctrl_w_shuts_the_tool_that_one_is_in_and_then_the_tab() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    w.app.desk.go(View::Plan(a));
    w.app.desk.go(View::Changes(a));
    w.app.desk.run(Command::Close);
    assert_eq!((w.tools(), w.app.desk.front()), (vec![vec![View::Plan(a)]], View::Plan(a)));
    w.app.desk.run(Command::Close);
    assert_eq!((w.tools(), w.app.desk.front()), (vec![], View::Thing(a)));
    w.app.desk.run(Command::Close);
    assert_eq!(w.tabs(), [vec![words::NEW], vec![]]);
}

#[test]
fn ctrl_w_closes_the_half_that_one_is_in() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    w.app.desk.go(View::Thing(a));
    w.put(Hold::Thing(b), Onto::Pane(w.pane(View::Thing(a)), Side::Right));
    assert_eq!((w.app.desk.tabs().len(), w.app.desk.tab().unwrap().panes().len()), (1, 2));
    w.app.desk.focus_pane(w.pane(View::Thing(a)));
    w.app.desk.run(Command::Close);
    assert_eq!(
        (w.app.desk.tabs().len(), w.app.desk.front()),
        (1, View::Thing(b)),
        "the other half stays, also the later one"
    );
    w.app.desk.run(Command::Close);
    assert_eq!(w.tabs(), [vec![words::NEW], vec![]]);
    // A talk and its tools are one: with the keyboard in the talk all of it goes.
    w.app.desk.go(View::Thing(a));
    w.app.desk.go(View::Changes(a));
    w.app.desk.focus_pane(w.pane(View::Thing(a)));
    w.app.desk.run(Command::Close);
    assert_eq!(w.tabs(), [vec![words::NEW], vec![]]);
}

/// Agents stand at the left and pages at the right, and a new tab stands between them. So it has its place on either side.
#[test]
fn a_new_tab_stays_where_it_stood_whatever_it_becomes() {
    let web = |url: &str| Kind::Page { url: url.into(), profile: Profile::Mine };
    for talks in [0, 2] {
        let mut w = World::new(1);
        for name in ["a", "b"].iter().take(talks) {
            let it = w.thread(0, name);
            w.app.desk.go(View::Thing(it));
            w.app.desk.keep_tab(View::Thing(it));
        }
        for url in ["https://one.example", "https://two.example"] {
            let page = w.app.desk.new_tab(Strip::Browser);
            w.app.desk.start(page, web(url), url);
        }
        w.rest();
        for kind in [web("https://new.example"), Kind::Terminal { shell: None }] {
            let new = w.app.desk.new_tab(Strip::Agent);
            w.rest();
            let at = |w: &World, view| w.app.desk.tabs().iter().position(|it| it.main == view);
            let stood = at(&w, View::New(new));
            assert!(stood.is_some());
            w.app.desk.start(new, kind.clone(), "new");
            w.rest();
            assert_eq!(at(&w, View::Thing(new)), stood, "{kind:?} with {talks} sessions");
        }
    }
}

#[test]
fn a_half_beside_a_page_can_become_anything_and_a_page_where_it_is() {
    let mut w = World::new(1);
    let first = w.app.desk.new_tab(Strip::Browser);
    assert!(w.app.desk.is_for_page(first));
    let half = w.app.desk.split(Side::Right).unwrap();
    assert!(!w.app.desk.is_for_page(half) && w.app.desk.is_for_page(first));
    let at = w.app.desk.tab().unwrap().at;
    w.app.desk.open_tool(at, Opens::Page);
    let View::New(page) = w.app.desk.front() else { panic!() };
    assert!(w.app.desk.is_for_page(page));
    assert_eq!((w.app.desk.tabs().len(), w.panes().len(), w.app.desk.tab().unwrap().at), (1, 2, at));
    // The first page is no talk that has the other as its tool.
    w.app.desk.focus_pane(w.pane(View::New(first)));
    w.app.desk.run(Command::Close);
    assert_eq!((w.app.desk.tabs().len(), w.app.desk.front()), (1, View::New(page)));
}

/// The limit of a plan is no error. It has a place among those that work only while the person can do something about it.
#[test]
fn a_plan_at_its_limit_is_no_error_and_has_a_place_only_with_a_way_out() {
    let mut w = World::new(1);
    let mut both = agents();
    both[1].signed_in = Some(false);
    w.all[0].agents = both;
    w.app.die();
    let shop = w.all[0].spaces()[0];
    let [full, far] = ["Full", "Far"].map(|name| w.all[0].thread(shop, name));
    crowd(&mut w);
    let now = w.all[0].now;
    for (id, hours) in [(full, 2), (far, 50)] {
        w.all[0].change(id, |t| {
            (t.mark, t.limit) = (Mark::Stopped, Some(AtLimit { until: Some(now + hours * 3_600_000) }))
        });
    }
    let id = DecisionId(w.all[0].id());
    let mut it = Decision::new(id, "trouble", "Plan limit reached", "", now);
    (it.about, it.holds) = (Some((full, None)), true);
    w.all[0].write(vec![Fact::Decision(it)], vec![]);
    w.rest();
    let shows = |w: &mut World| {
        anew(w);
        ["Full", "Far"].map(|name| left(w).iter().any(|it| it.trim_start() == name))
    };
    assert_eq!(shows(&mut w), [false, false], "{:?}", left(&w));
    let says = |w: &World, id| w.app.desk.entry(id).map(|it| (it.sign, it.limit)).unwrap();
    let (sign, at) = says(&w, full);
    assert!(sign == Sign::Limit && at.as_ref().is_some_and(|it| it.contains(':')), "{at:?}");
    assert_eq!(says(&w, far), (Sign::Limit, Some("Limit".into())), "an hour in two days says nothing");
    // Two hours later it is open again, and that is something to go on with.
    w.app.now = now + 3 * 3_600_000;
    w.act();
    assert_eq!(shows(&mut w), [true, false], "{:?}", left(&w));
    // Another agent that is signed in is a way out at any time.
    w.all[0].agents = agents();
    w.app.desk.look_again();
    w.rest();
    assert_eq!(shows(&mut w), [true, true], "{:?}", left(&w));
}

/// Its message waits for the plan and goes by itself, so there is nothing to do about it. While another one that stopped there had
/// its card open, it jumped over the results and all that work, and fell down again when that card was answered. Now neither of
/// them moves.
#[test]
fn one_that_waits_for_its_plan_by_itself_keeps_its_place_beside_one_that_stopped_there() {
    let mut w = World::new(1);
    // Another one is signed in.
    w.all[0].agents = agents();
    w.app.die();
    let (shop, now) = (w.all[0].spaces()[0], w.all[0].now);
    let [stopped, waits, works] = ["Stopped", "Moving", "Works"].map(|name| w.all[0].thread(shop, name));
    let limit = Some(AtLimit { until: Some(now + 2 * 3_600_000) });
    w.all[0].change(works, |t| t.mark = WORKS);
    w.all[0].change(waits, |t| (t.mark, t.waits, t.limit) = (WORKS, true, limit));
    w.all[0].change(stopped, |t| (t.mark, t.limit) = (Mark::Stopped, limit));
    w.rest();
    // Each stands where it was begun, the newest on top (decided 88).
    let stand = |w: &World| {
        let place = |name: &&str| left(w).iter().position(|it| it.trim_start().starts_with(name));
        let mut all = ["Stopped", "Moving", "Works"];
        all.sort_by_key(place);
        all
    };
    let stood = stand(&w);
    let id = DecisionId(w.all[0].id());
    let mut it = Decision::new(id, "trouble", "Plan limit reached", "", now);
    (it.about, it.holds) = (Some((stopped, None)), true);
    w.all[0].write(vec![Fact::Decision(it)], vec![]);
    w.rest();
    assert_eq!(stand(&w), stood, "{:?}", left(&w));
}

/// Nothing else has to happen in the list for that.
#[test]
fn the_list_wakes_when_a_limit_is_over_and_a_day_before() {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    let (full, now, hour) = (w.all[0].thread(shop, "Full"), w.all[0].now, 3_600_000);
    let until = now + 26 * hour;
    w.all[0].change(full, |t| (t.mark, t.limit) = (Mark::Stopped, Some(AtLimit { until: Some(until) })));
    w.rest();
    let says = |w: &World| w.app.desk.entry(full).unwrap().limit.unwrap();
    assert_eq!((says(&w), w.app.desk.due()), ("Limit".into(), Some(now + 2 * hour)));
    for (at, hour, next) in [(now + 2 * hour, true, Some(until)), (until, false, None)] {
        w.app.desk.time(at);
        let shown = w.app.desk.take().iter().any(|it| matches!(it, Out::Show(Show::List)));
        assert_eq!((shown, says(&w).starts_with("Until "), w.app.desk.due()), (true, hour, next));
    }
}

/// Nobody knows whether it still works, so no time goes on there: the row says that, and since when.
#[test]
fn a_session_that_worked_on_a_computer_that_is_away_says_so_and_counts_nothing() {
    let mut w = World::new(1);
    let t = w.thread(0, "Bread");
    w.all[0].change(t, |t| t.mark = WORKS);
    w.rest();
    assert_eq!(w.app.desk.entry(t).unwrap().seen, None);
    w.away(0);
    let it = w.app.desk.entry(t).unwrap();
    assert_eq!((it.stands(it.sign), &*it.line, it.since), (words::AWAY, words::AWAY, None));
    assert_eq!(it.seen, Some(w.app.desk.computers()[0].seen));
}

/// Its program did not say when it opens. An agent that is signed in now is a way out all the same.
#[test]
fn a_limit_without_an_hour_has_a_place_as_soon_as_another_agent_is_there() {
    let mut w = World::new(1);
    let mut both = agents();
    both[1].signed_in = Some(false);
    w.all[0].agents = both;
    w.app.die();
    let shop = w.all[0].spaces()[0];
    let full = w.all[0].thread(shop, "Full");
    crowd(&mut w);
    w.all[0].change(full, |t| (t.mark, t.limit) = (Mark::Stopped, Some(AtLimit { until: None })));
    let (id, now) = (DecisionId(w.all[0].id()), w.all[0].now);
    let mut it = Decision::new(id, "trouble", "Plan limit reached", "", now);
    (it.about, it.holds) = (Some((full, None)), true);
    w.all[0].write(vec![Fact::Decision(it)], vec![]);
    w.rest();
    let shows = |w: &mut World| {
        anew(w);
        left(w).contains(&"  Full".into())
    };
    assert!(!shows(&mut w), "{:?}", left(&w));
    w.all[0].agents = agents();
    w.app.desk.look_again();
    w.rest();
    assert!(shows(&mut w), "{:?}", left(&w));
    // That one has nothing left either.
    let span = Span { minutes: Some(300), model: String::new(), percent: 100, until: None };
    let used =
        Used { agent: agents()[1].name.clone(), at: now, spans: vec![span], plan: String::new(), ..Used::default() };
    w.app.desk.hear(&road(0), Down::Plans(vec![used]));
    w.act();
    assert!(!shows(&mut w), "{:?}", left(&w));
    // Now the hour is known, and it passes.
    w.all[0].change(full, |t| t.limit = Some(AtLimit { until: Some(now + 3_600_000) }));
    w.rest();
    w.app.now = now + 2 * 3_600_000;
    w.act();
    assert!(shows(&mut w), "{:?}", left(&w));
}

/// Older than all others, so that nothing but how it stands gives one a place. Where it stands says when it was begun.
#[test]
fn who_asks_failed_is_done_works_waits_or_is_at_its_limit_has_a_place_before_newer_ones_that_were_read() {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    let names = ["asks", "wrong", "works", "done", "holds", "limit"];
    let all = names.map(|name| w.all[0].thread(shop, name));
    for i in 0..12 {
        let id = w.all[0].thread(shop, &format!("read{i}"));
        w.all[0].change(id, |t| t.touched += 60_000 + i * 1000);
    }
    // Each was used after the one that stands above it.
    for (i, id) in all.iter().enumerate() {
        w.all[0].change(*id, |t| {
            t.touched += i as Ms * 1000;
            match i {
                0 => t.mark = Mark::Asks,
                1 => t.mark = Mark::Stopped,
                2 => t.mark = WORKS,
                3 => t.mark = Mark::Fresh,
                4 => t.background = Some(Background { count: 1, names: vec!["cargo build".into()], serves: false }),
                _ => (t.mark, t.limit) = (Mark::Stopped, Some(AtLimit { until: None })),
            }
        });
    }
    w.rest();
    anew(&mut w);
    let list = left(&w);
    let old = ["  limit", "  holds", "  done", "  works", "  wrong", "  asks!"];
    assert_eq!(list, [&["Default 1 1", "  read11", "  read10"], &old[..], &["+Shop 10"]].concat(), "{list:?}");
}

/// Decided 88: "Rows do not jump. A new one comes on top, and what is there stays where it is." And 131: only one that asks the
/// person something, or in which they write, goes up, and no answer puts it down again.
#[test]
fn a_row_keeps_its_place_whatever_its_agent_does_and_a_new_one_is_on_top() {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    let new = |w: &mut World, name: &str| {
        w.all[0].now += 1000;
        w.all[0].thread(shop, name)
    };
    let all = ["a", "b", "c", "d"].map(|name| new(&mut w, name));
    w.app.desk.focus(true);
    w.rest();
    w.app.desk.put_in_group(all[0], Some("Launch"));
    w.app.desk.put_in_group(all[1], Some("Launch"));
    w.app.desk.fold_group("Launch");
    w.rest();
    let names =
        |w: &World| left(w).iter().map(|it| it.trim_start().trim_end_matches('!').to_owned()).collect::<Vec<_>>();
    let places = |w: &World| names(w).into_iter().filter(|it| it.len() == 1).collect::<Vec<_>>();
    // In Default and in a group of their own: the newest first.
    assert_eq!(places(&w), ["d", "c", "b", "a"], "{:?}", left(&w));
    let limit = nova_model::AtLimit { until: None };
    for id in [all[0], all[2]] {
        for (says, mark) in [
            ("it works", WORKS),
            ("it uses its tools", WORKS),
            ("it failed", Mark::Stopped),
            ("it is done", Mark::Fresh),
            ("it is read", Mark::Seen),
        ] {
            w.all[0].now += 60_000;
            let now = w.all[0].now;
            w.all[0].change(id, |t| (t.mark, t.touched) = (mark, now));
            w.rest();
            assert_eq!(places(&w), ["d", "c", "b", "a"], "{says}: {:?}", left(&w));
        }
        w.all[0].change(id, |t| (t.mark, t.limit) = (Mark::Stopped, Some(limit)));
        w.rest();
        assert_eq!(places(&w), ["d", "c", "b", "a"], "it is at its limit: {:?}", left(&w));
        // Looking at it moves none either, and so does looking elsewhere.
        for id in [id, all[3]] {
            w.app.desk.go(View::Thing(id));
            w.rest();
            assert_eq!(places(&w), ["d", "c", "b", "a"], "somebody looks: {:?}", left(&w));
        }
    }
    new(&mut w, "e");
    w.rest();
    assert_eq!(places(&w), ["e", "d", "c", "b", "a"]);
    for (id, goes) in [(all[2], ["c", "e", "d", "b", "a"]), (all[0], ["c", "e", "d", "a", "b"])] {
        for mark in [Mark::Asks, WORKS, Mark::Fresh, Mark::Seen] {
            w.all[0].now += 60_000;
            w.all[0].change(id, |t| t.mark = mark);
            w.rest();
            assert_eq!(places(&w), goes, "it asked, and now {mark:?}: {:?}", left(&w));
        }
    }
    w.all[0].now += 60_000;
    w.app.now = w.all[0].now;
    w.app.desk.go(View::Thing(all[3]));
    w.app.desk.typed(all[3], "Go on");
    w.app.desk.send(all[3], None);
    w.rest();
    assert_eq!(places(&w), ["d", "c", "e", "a", "b"], "they wrote there: {:?}", left(&w));
    // It was put away and comes back: to where it stood.
    for settled in [true, false] {
        w.app.desk.settle(all[2], settled);
        w.rest();
    }
    assert_eq!(places(&w), ["d", "c", "e", "a", "b"]);
}

/// Nine sessions in one project, and all of them have a place: as many as Default shows, and one that had one before.
fn nine_with_a_place(w: &mut World) -> Vec<ThingId> {
    let shop = w.all[0].spaces()[0];
    let new = |w: &mut World, i: usize| {
        w.all[0].now += 1000;
        w.app.now = w.all[0].now;
        w.all[0].thread(shop, &format!("s{i}"))
    };
    let all: Vec<_> = (0..9).map(|i| new(w, i)).collect();
    // The first one failed, so it got its place. That it was read since takes it from nobody.
    w.all[0].change(all[0], |t| t.mark = Mark::Stopped);
    w.rest();
    anew(w);
    w.all[0].change(all[0], |t| t.mark = Mark::Seen);
    w.rest();
    assert!(w.app.desk.is_default(all[0]), "{:?}", left(w));
    all
}

/// A press on "1 needs you" opens Default to show that one. All behind "more" stays where it is, unless it stands there itself.
#[test]
fn who_is_led_to_one_in_default_sees_the_rest_only_when_it_stands_there() {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    let all: Vec<_> = (0..14)
        .map(|i| {
            w.all[0].now += 1000;
            w.all[0].thread(shop, &format!("s{i:02}"))
        })
        .collect();
    w.app.desk.close_project(shop, true);
    w.rest();
    for (id, opens) in [(all[12], false), (all[0], true)] {
        w.app.desk.fold_default();
        w.act();
        assert_eq!(left(&w).len(), 1, "{:?}", left(&w));
        w.app.desk.unfold_to(id);
        w.act();
        assert!(w.app.desk.left().contains(&Left::One(id)), "{:?}", left(&w));
        assert_eq!(w.app.desk.has_more_default(), opens, "{:?}", left(&w));
    }
}

/// Decided 88: only when another one is begun is it looked at anew who has a place. A session that was there before is none
/// that was begun, also when it is the newest of all and comes out of its folder, or was put away and is back.
#[test]
fn work_in_the_newest_of_all_takes_no_place_from_another() {
    for brought_back in [false, true] {
        let mut w = World::new(1);
        let shop = w.all[0].spaces()[0];
        let all = nine_with_a_place(&mut w);
        // Newer than all, and it was used before them: so it stands in its folder, or is put away.
        w.all[0].now += 1000;
        let newest = w.all[0].thread(shop, "newest");
        w.all[0].change(newest, |t| {
            (t.touched, t.moment) = (1, Some(1));
            t.settle(brought_back);
        });
        w.rest();
        anew(&mut w);
        w.all[0].change(all[0], |t| t.mark = Mark::Stopped);
        w.rest();
        assert!(!w.app.desk.is_default(newest), "{:?}", left(&w));
        if brought_back {
            w.app.desk.settle(newest, false);
        }
        w.app.desk.go(View::Thing(newest));
        w.rest();
        for (id, mark) in [(newest, WORKS), (all[0], Mark::Seen), (newest, Mark::Fresh), (newest, Mark::Seen)] {
            w.all[0].now += 60_000;
            let now = w.all[0].now;
            w.all[0].change(id, |t| (t.mark, t.touched) = (mark, if id == newest { now } else { t.touched }));
            w.rest();
            assert!(w.app.desk.is_default(all[0]), "back {brought_back}, {mark:?}: {:?}", left(&w));
        }
        // One that is begun has it looked at anew.
        w.all[0].now += 1000;
        w.all[0].thread(shop, "begun");
        w.rest();
        assert!(!w.app.desk.is_default(all[0]), "{:?}", left(&w));
    }
}

/// What the person takes back is as if it had not been: also a row that had its place only because it had it before.
#[test]
fn what_is_taken_back_stands_where_it_stood_also_with_more_than_eight() {
    type Does = fn(&mut Desk, ThingId, bool);
    let ways: [(&str, Does); 3] = [
        ("settled and brought back", |d, id, on| d.settle(id, on)),
        ("pinned and not", |d, id, on| d.pin(id, on)),
        ("in a group and not", |d, id, on| d.put_in_group(id, on.then_some("Launch"))),
    ];
    for hold in [false, true] {
        for (what, does) in ways {
            let mut w = World::new(1);
            let all = nine_with_a_place(&mut w);
            let of = |w: &World| -> Vec<_> { all.iter().map(|id| w.app.desk.is_default(*id)).collect() };
            let order = |w: &World| left(w).into_iter().filter(|it| it.starts_with("  s")).collect::<Vec<_>>();
            let (had, stood) = (of(&w), order(&w));
            w.app.desk.hold(hold);
            does(&mut w.app.desk, all[0], true);
            w.rest();
            does(&mut w.app.desk, all[0], false);
            w.rest();
            w.app.desk.hold(false);
            w.rest();
            assert_eq!((of(&w), order(&w)), (had, stood), "{what}, the pointer is there: {hold}. {:?}", left(&w));
        }
    }
}

/// The clock of another computer goes ahead or is behind, and it says so. A new session is on top all the same, whoever has it,
/// and the list does not grow for that. A window that is opened then has the same order.
#[test]
fn a_new_session_is_on_top_whatever_the_clock_of_its_computer_says() {
    const HOUR: i64 = 3_600_000;
    for off in [2 * HOUR, -2 * HOUR] {
        let mut w = World::new(2);
        let spaces = [w.all[0].spaces()[0], w.all[1].spaces()[0]];
        let new = |w: &mut World, on: usize, name: &str| {
            w.all[0].now += 1000;
            w.all[1].now = w.all[0].now + off;
            w.app.now = w.all[0].now;
            let id = w.all[on].thread(spaces[on], name);
            w.rest();
            id
        };
        w.app.now = w.all[0].now;
        w.all[1].now = w.all[0].now + off;
        w.away(1);
        w.rest();
        new(&mut w, 0, "first");
        for n in 0..12 {
            let id = new(&mut w, n % 2, &format!("s{n}"));
            let one = w.app.desk.left().iter().find_map(|it| if let Left::One(id) = it { Some(*id) } else { None });
            assert_eq!(one, Some(id), "off by {off}, s{n}: {:?}", left(&w));
        }
        let many = w.app.desk.left().iter().filter(|it| matches!(it, Left::One(_))).count();
        assert_eq!(many, 8, "off by {off}: {:?}", left(&w));
    }
}

/// What they wrote there is the last moment, also as long as that computer has not heard it: it can be away for a day. Its clock
/// says nothing about that.
#[test]
fn what_they_write_to_a_computer_that_is_away_is_on_top_whatever_its_clock_says() {
    const HOUR: i64 = 3_600_000;
    for off in [0, 2 * HOUR, -2 * HOUR] {
        let mut w = World::new(2);
        let spaces = [w.all[0].spaces()[0], w.all[1].spaces()[0]];
        let tick = |w: &mut World| {
            w.all[0].now += 60_000;
            w.all[1].now = w.all[0].now + off;
            w.app.now = w.all[0].now;
        };
        tick(&mut w);
        w.away(1);
        w.rest();
        let mut all = vec![];
        for n in 0..6 {
            tick(&mut w);
            all.push(w.all[n % 2].thread(spaces[n % 2], &format!("s{n}")));
            w.rest();
        }
        assert_eq!(left(&w)[1..], ["  s5", "  s4", "  s3", "  s2", "  s1", "  s0"], "off by {off}");
        // Its computer goes away, and they write there all the same.
        w.away(1);
        tick(&mut w);
        w.act();
        w.app.desk.go(View::Thing(all[1]));
        w.app.desk.typed(all[1], "And the till?");
        w.app.desk.send(all[1], None);
        w.act();
        assert_eq!(left(&w)[1..3], ["  s1", "  s5"], "off by {off}: {:?}", left(&w));
        // After that they write in one here.
        tick(&mut w);
        w.act();
        w.app.desk.go(View::Thing(all[0]));
        w.app.desk.typed(all[0], "And the jars?");
        w.app.desk.send(all[0], None);
        w.act();
        assert_eq!(left(&w)[1..3], ["  s0", "  s1"], "off by {off}: {:?}", left(&w));
    }
}

/// Decided 88: "While the pointer is in the list no row changes its place." What comes from elsewhere waits for that. What the
/// person does themselves is there at once.
#[test]
fn what_is_new_waits_until_the_pointer_leaves_the_list() {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    let new = |w: &mut World, name: &str| {
        w.all[0].now += 1000;
        w.all[0].thread(shop, name)
    };
    let old: Vec<_> = (0..3).map(|i| new(&mut w, &format!("old{i}"))).collect();
    let all: Vec<_> = (0..9).map(|i| new(&mut w, &format!("s{i}"))).collect();
    w.rest();
    for id in &all[..2] {
        w.app.desk.put_in_group(*id, Some("Launch"));
    }
    w.app.desk.fold_group("Launch");
    w.rest();
    anew(&mut w);
    let before = left(&w);
    assert_eq!(before[9..], ["Launch 2", "    s1", "    s0", "+Shop 2"], "{before:?}");
    w.app.desk.hold(true);
    // One begins, one begins in that group, an old one asks that had no place, and one that was there is done.
    let begun = new(&mut w, "begun");
    let beside = new(&mut w, "beside");
    w.all[0].change(beside, |t| t.group = Some("Launch".into()));
    w.all[0].change(old[0], |t| t.mark = Mark::Asks);
    w.all[0].change(all[5], |t| t.mark = Mark::Fresh);
    w.rest();
    let rows = |w: &World| left(w).into_iter().filter(|it| it.starts_with("  ")).collect::<Vec<_>>();
    let (stood, heads) = (rows(&w), |w: &World| w.app.desk.left().len());
    assert_eq!((stood, heads(&w)), (before.iter().filter(|it| it.starts_with("  ")).cloned().collect(), before.len()));
    // What the person begins is in front, so it comes, and moves only what is under it.
    let mine = new(&mut w, "mine");
    w.rest();
    w.app.desk.go(View::Thing(mine));
    w.rest();
    assert_eq!(left(&w)[1..4], ["  mine", "  s8", "  s7"], "{:?}", left(&w));
    // The same for what they bring back, and what they put into a group.
    w.app.desk.settle(all[8], true);
    w.rest();
    assert_eq!(left(&w)[1..4], ["  mine", "  s7", "  s6"], "{:?}", left(&w));
    w.app.desk.settle(all[8], false);
    w.rest();
    assert_eq!(left(&w)[1..4], ["  mine", "  s8", "  s7"], "{:?}", left(&w));
    w.app.desk.put_in_group(all[7], Some("Launch"));
    w.rest();
    let at = left(&w).iter().position(|it| it.starts_with("Launch")).unwrap();
    assert_eq!(left(&w)[at + 1..at + 4], ["    s7", "    s1", "    s0"], "{:?}", left(&w));
    assert!(!left(&w).iter().any(|it| ["begun", "beside", "old0!"].contains(&it.trim_start())), "{:?}", left(&w));
    // The pointer leaves, and all of them stand where they belong.
    w.app.desk.hold(false);
    w.rest();
    assert_eq!(left(&w)[1..5], ["  mine", "  old0!", "  begun", "  s8"], "{:?}", left(&w));
    let at = left(&w).iter().position(|it| it.starts_with("Launch")).unwrap();
    assert_eq!(left(&w)[at + 1..at + 5], ["    beside", "    s7", "    s1", "    s0"], "{:?}", left(&w));
    assert!(w.app.desk.is_default(begun));
}

/// Also when all that stood there are gone meanwhile.
#[test]
fn what_is_new_waits_for_the_pointer_also_where_nobody_is_left() {
    let mut w = World::new(1);
    let one = w.thread(0, "one");
    w.rest();
    w.app.desk.hold(true);
    let new = w.thread_behind("new");
    w.all[0].change(new, |t| t.mark = WORKS);
    w.app.desk.settle(one, true);
    w.rest();
    // It is looked at once more, and once more.
    for name in ["other", "another"] {
        assert_eq!(left(&w), ["Default 0 1"], "{name}");
        w.app.desk.rename(new, name);
        w.rest();
    }
    w.app.desk.hold(false);
    w.rest();
    assert_eq!(left(&w), ["Default 0 1", "  another"]);
}

/// A press on a line of the list brings all that it promises, also with the pointer still there, and that line stays.
#[test]
fn a_press_in_the_list_brings_what_was_kept_back_also_under_the_pointer() {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    for i in 0..14 {
        w.all[0].now += 1000;
        let id = w.all[0].thread(shop, &format!("s{i:02}"));
        w.app.desk.go(View::Thing(id));
        w.all[0].change(id, |t| t.mark = WORKS);
        w.rest();
        w.all[0].change(id, |t| t.mark = Mark::Fresh);
    }
    w.app.desk.go(View::Control);
    w.rest();
    anew(&mut w);
    let few = left(&w);
    assert!(few.last().unwrap().ends_with(" more"), "{few:?}");
    w.app.desk.hold(true);
    w.app.desk.more_default();
    w.act();
    let whole = left(&w);
    assert_eq!((whole.len(), &**whole.last().unwrap()), (16, "0 more"), "{whole:?}");
    // Something happens, and the line to press again is still there.
    w.all[0].change(
        w.app.desk.left().iter().find_map(|l| if let Left::One(id) = l { Some(*id) } else { None }).unwrap(),
        |t| t.mark = Mark::Asks,
    );
    w.rest();
    assert_eq!(left(&w).last().unwrap(), "0 more", "{:?}", left(&w));
    w.app.desk.more_default();
    w.act();
    assert_eq!(left(&w).len(), few.len(), "{:?}", left(&w));
    // Folded and opened, with one that came meanwhile.
    w.app.desk.fold_default();
    w.act();
    w.all[0].now += 1000;
    let new = w.all[0].thread(shop, "new");
    w.all[0].change(new, |t| t.mark = WORKS);
    w.rest();
    w.app.desk.fold_default();
    w.act();
    assert!(left(&w)[1] == "  new" && left(&w).contains(&"6 more".into()), "{:?}", left(&w));
}

/// Who asked was shown, though it is old. That somebody answered or read it is no reason to take its row away: it stays until
/// the person says "Show less".
#[test]
fn who_was_shown_stays_shown_until_the_person_shows_less() {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    let all: Vec<_> = (0..14)
        .map(|i| {
            w.all[0].now += 1000;
            w.all[0].thread(shop, &format!("s{i:02}"))
        })
        .collect();
    // None of them stands in a folder, so the others are behind "more".
    w.app.desk.close_project(shop, true);
    w.rest();
    let newest = ["  s13", "  s12", "  s11", "  s10", "  s09", "  s08", "  s07", "  s06"];
    assert_eq!(left(&w)[1..], [&newest[..], &["6 more"]].concat(), "{:?}", left(&w));
    w.all[0].now += 1000;
    w.all[0].change(all[2], |t| t.mark = Mark::Asks);
    w.rest();
    assert_eq!(left(&w)[1..], [&["  s02!"], &newest[..], &["5 more"]].concat(), "{:?}", left(&w));
    w.all[0].change(all[2], |t| t.mark = Mark::Seen);
    w.rest();
    assert_eq!(left(&w)[1..], [&["  s02"], &newest[..], &["5 more"]].concat(), "{:?}", left(&w));
    // All of them, and then less.
    for _ in 0..2 {
        w.app.desk.more_default();
        w.act();
    }
    assert_eq!(left(&w)[1..], [&["  s02"], &newest[..7], &["6 more"]].concat(), "{:?}", left(&w));
}

/// What is done is the person's turn. Forty of them do not hide the thirteen that work: the newest five have a place, and the
/// others are behind "more". What stands still always has one.
#[test]
fn who_stands_still_five_results_and_who_works_have_a_place_and_older_results_wait_behind_more() {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    let all: Vec<_> = (0..56).map(|i| w.all[0].thread(shop, &format!("s{i:02}"))).collect();
    for (i, id) in all.iter().enumerate() {
        w.all[0].change(*id, |t| {
            t.touched += i as Ms * 1000;
            t.mark = match i {
                0 | 1 => Mark::Stopped,
                2..15 => WORKS,
                15 => Mark::Asks,
                _ => Mark::Fresh,
            };
        });
    }
    // The first one failed and waits for a word in the Inbox. The other did so once, and that was answered.
    let (id, now) = (DecisionId(w.all[0].id()), w.all[0].now);
    let mut it = Decision::new(id, "trouble", "The agent couldn't continue", "", now);
    (it.about, it.holds) = (Some((all[0], None)), true);
    w.all[0].write(vec![Fact::Decision(it)], vec![]);
    w.rest();
    anew(&mut w);
    let list = left(&w);
    let results = (51..56).rev().map(|i| format!("  s{i}"));
    let works = (0..15).rev().map(|i| format!("  s{i:02}"));
    let all: Vec<_> = results.chain(["  s15!".into()]).chain(works).collect();
    assert_eq!((&*list[0], &list[1..22], &*list[22]), ("Default 1 13", &all[..], "35 more"), "{list:?}");
}

/// A sign that is filled is the person's turn. Looking at a result leaves its row where it is, and so does looking at the next
/// one.
#[test]
fn a_result_stands_where_it_stood_before_and_after_somebody_read_it() {
    let mut w = World::new(1);
    let all = ["read", "first", "second", "works"].map(|name| w.thread(0, name));
    let [read, first, second, works] = all;
    for (i, id) in all.iter().enumerate() {
        w.all[0].change(*id, |t| t.touched += i as Ms * 1000);
    }
    w.app.desk.focus(true);
    w.all[0].change(works, |t| t.mark = WORKS);
    [first, second].iter().for_each(|id| w.all[0].change(*id, |t| t.mark = Mark::Fresh));
    w.rest();
    let shows = |w: &mut World, id: ThingId| {
        w.app.desk.go(View::Thing(id));
        w.rest();
        left(w)[1..].to_vec()
    };
    let stand = ["  works", "  second", "  first", "  read"];
    assert_eq!(left(&w)[1..], stand);
    assert_eq!(shows(&mut w, second), stand);
    assert_ne!(w.app.desk.entry(second).unwrap().sign, Sign::New, "it was read");
    assert_eq!(shows(&mut w, first), stand);
    assert_eq!(shows(&mut w, read), stand);
    // Also under the pointer, and after it.
    w.app.desk.hold(true);
    w.all[0].change(works, |t| t.mark = Mark::Fresh);
    w.all[0].change(first, |t| t.mark = WORKS);
    w.rest();
    assert_eq!(left(&w)[1..], stand);
    w.app.desk.hold(false);
    w.rest();
    assert_eq!(left(&w)[1..], stand);
}

/// By evening the strip was the list again. Eight were looked at and two were written in: three tabs.
#[test]
fn looking_at_a_session_makes_no_tab_until_the_person_does_something_there() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let all: Vec<_> = (0..8).map(|i| w.all[0].thread(space, &format!("s{i}"))).collect();
    w.rest();
    let tabs = |w: &World| w.app.desk.tabs().iter().map(|t| t.look.name.to_string()).collect::<Vec<_>>();
    for (i, id) in all.iter().enumerate() {
        w.app.desk.visit(View::Thing(*id));
        w.rest();
        assert_eq!(w.app.desk.front(), View::Thing(*id));
        if [2, 5].contains(&i) {
            w.app.desk.typed(*id, "Go on");
            w.app.desk.send(*id, None);
            w.rest();
        }
    }
    assert_eq!(tabs(&w), ["s2", "s5", "s7"]);
    // What was replaced comes back, and one that has a tab is gone to and nothing else.
    w.app.desk.run(Command::Reopen);
    w.rest();
    assert_eq!(
        (tabs(&w), w.app.desk.front()),
        (["s2", "s5", "s6", "s7"].map(String::from).to_vec(), View::Thing(all[6]))
    );
    w.app.desk.visit(View::Thing(all[2]));
    w.rest();
    assert_eq!((tabs(&w).len(), w.app.desk.front()), (4, View::Thing(all[2])));
    // The place in the strip is that of the one before. A restart changes nothing about it.
    w.app.flush();
    w.app.die();
    w.rest();
    w.app.desk.visit(View::Thing(all[0]));
    w.rest();
    assert_eq!(tabs(&w), ["s2", "s5", "s6", "s0"]);
}

/// Each of these says that it is more than a look.
#[test]
fn a_session_that_was_written_in_pinned_pulled_put_beside_or_pressed_twice_keeps_its_tab() {
    type Does = fn(&mut World, ThingId, ThingId);
    let all: [(&str, Does); 7] = [
        ("words wait in its box", |w, a, _| w.app.desk.typed(a, "Half a sen")),
        ("a file waits in its box", |w, a, _| w.app.desk.attach(a, vec!["notes.txt".into()])),
        ("pinned", |w, a, _| w.app.desk.pin(a, true)),
        ("pulled", |w, a, _| {
            let tab = w.app.desk.tabs().iter().find(|t| t.main == View::Thing(a)).unwrap().id;
            w.put(Hold::Tab(tab), Onto::Strip(None));
        }),
        ("beside", |w, _, b| {
            let pane = w.app.desk.tab().unwrap().at;
            w.put(Hold::Thing(b), Onto::Pane(pane, Side::Right));
        }),
        ("its changes beside it", |w, a, _| w.app.desk.go(View::Changes(a))),
        ("pressed twice", |w, a, _| w.app.desk.keep_tab(View::Thing(a))),
    ];
    for (what, does) in all {
        let mut w = World::new(1);
        let space = w.all[0].spaces()[0];
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|it| w.all[0].thread(space, it));
        w.rest();
        w.app.desk.visit(View::Thing(a));
        w.rest();
        does(&mut w, a, b);
        w.rest();
        for it in [c, d] {
            w.app.desk.visit(View::Thing(it));
            w.rest();
        }
        let tabs = w.app.desk.tabs();
        let mains: Vec<_> = tabs.iter().map(|t| t.main).collect();
        assert_eq!(mains, [View::Thing(a), View::Thing(d)], "{what}");
    }
}

#[test]
fn an_empty_new_tab_goes_when_it_is_left_and_one_with_words_stays() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    let count = |w: &World| w.app.desk.tabs().len();
    let new = w.app.desk.new_tab(Strip::Agent);
    w.act();
    assert_eq!(count(&w), 2);
    // From the Inbox one comes back to it.
    w.app.desk.go(View::Control);
    w.act();
    assert_eq!(count(&w), 2);
    w.app.desk.visit(View::Thing(a));
    w.act();
    assert_eq!((count(&w), w.app.desk.front()), (1, View::Thing(a)));
    assert_ne!(w.app.desk.front(), View::New(new));
    let new = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.typed(new, "Half a sen");
    w.act();
    w.app.desk.visit(View::Thing(a));
    w.act();
    assert_eq!((count(&w), &*w.app.desk.paper(new).text), (2, "Half a sen"));
}

#[test]
fn a_session_is_found_by_the_name_of_its_project() {
    let mut w = World::new(1);
    let maps = w.all[0].space("Granite maps");
    let [old, new] = ["Draw the paths", "Colour the hills"].map(|name| w.all[0].thread(maps, name));
    let named = w.thread(0, "Print the granite maps");
    w.all[0].change(new, |t| t.touched += 5000);
    w.rest();
    w.app.desk.find("granite maps");
    w.act();
    assert_eq!(w.app.desk.hits().map(|it| it.thing).collect::<Vec<_>>(), [named, new, old]);
    // Its own words do not say why it is here, so the name of its project does.
    assert_eq!(w.app.desk.hits().nth(1).unwrap().around, "Granite maps");
}

/// Whoever types looks for it, whether it is settled or not. Whoever is settled while one reads the list stays where it stands.
#[test]
fn what_is_settled_is_found_as_all_others() {
    let mut w = World::new(1);
    let [over, open, says] = ["Granite maps", "More granite maps", "Hills"].map(|name| w.thread(0, name));
    w.all[0].change(over, |t| (t.settled, t.touched) = (true, t.touched + 9000));
    w.all[0].change(says, |t| t.line = "The granite maps are drawn".into());
    w.rest();
    let hits = |w: &World| w.app.desk.hits().map(|it| it.thing).collect::<Vec<_>>();
    w.app.desk.find("granite maps");
    w.act();
    assert_eq!(hits(&w), [over, open, says], "the newest of those that are called so is first");
    w.all[0].change(open, |t| t.settled = true);
    w.rest();
    assert_eq!(hits(&w), [over, open, says], "nobody typed");
}

/// Whoever settles one looks for it at the top, however long ago it was done, and on whichever computer it is.
#[test]
fn what_was_settled_last_is_the_first_of_the_settled() {
    let mut w = World::new(2);
    let early = w.thread(0, "Done early");
    let late = w.thread(1, "Done late");
    let old = w.thread(0, "Settled before the update");
    let base = w.app.now;
    w.all[0].change(early, |t| t.touched = base - 9_000);
    w.all[1].change(late, |t| t.touched = base - 1_000);
    w.all[0].change(old, |t| (t.settled, t.touched) = (true, base - 5_000));
    w.rest();
    let later = |w: &mut World| {
        w.app.now += 1_000;
        w.all.iter_mut().for_each(|it| it.now = w.app.now);
    };
    let press = |w: &mut World, id, settled| {
        later(w);
        w.app.desk.settle(id, settled);
        // Its guess is there at once.
        w.act();
        let guess = w.app.desk.put_by();
        w.rest();
        assert_eq!(w.app.desk.put_by(), guess, "nothing jumps when the answer comes");
        guess
    };
    press(&mut w, late, true);
    assert_eq!(press(&mut w, early, true), [early, late, old]);
    assert_eq!(press(&mut w, early, true), [early, late, old], "it was settled already");
    // A helper of it ends, or a command.
    later(&mut w);
    let now = w.app.now;
    w.all[1].change(late, |t| t.touched = now);
    w.rest();
    assert_eq!(w.app.desk.put_by(), [early, late, old]);
    press(&mut w, late, false);
    assert_eq!(press(&mut w, late, true), [late, early, old], "taken out and settled again it goes to the top");
    later(&mut w);
    w.app.desk.rename(old, "Another name");
    w.rest();
    assert_eq!(w.app.desk.thing(old).unwrap().name, "Another name");
    assert_eq!(w.app.desk.put_by(), [late, early, old], "a name moves nothing");
}

/// The clocks of the computers are minutes apart, and that of another window too. The order is that of the presses all the same,
/// in the guess, in the answer and in every window.
#[test]
fn the_settled_stand_in_the_order_of_the_presses_whatever_the_clocks_say() {
    const MINUTE: Ms = 60_000;
    let mut w = World::new(2);
    let all: Vec<_> = (0..6).map(|n| w.thread(n % 2, &format!("Session {n}"))).collect();
    let mut order: Vec<ThingId> = vec![];
    for id in all {
        w.app.now += 1_000;
        (w.all[0].now, w.all[1].now) = (w.app.now + 4 * MINUTE, w.app.now - 7 * MINUTE);
        w.app.desk.settle(id, true);
        w.act();
        order.insert(0, id);
        assert_eq!(w.app.desk.put_by(), order, "the guess");
        w.rest();
        assert_eq!(w.app.desk.put_by(), order, "the answer");
    }
    // Whoever settles one at another window, whose clock is behind, finds it on top there and here.
    let mut other = App::new(2, 2);
    other.now = w.app.now - 11 * MINUTE;
    other.settle(&mut w.all, &mut w.rng);
    assert_eq!(other.desk.put_by(), order);
    let id = order.remove(4);
    for settled in [false, true] {
        other.desk.settle(id, settled);
        other.settle(&mut w.all, &mut w.rng);
    }
    order.insert(0, id);
    assert_eq!(other.desk.put_by(), order);
    w.rest();
    assert_eq!(w.app.desk.put_by(), order);
}

/// Fifty presses in one moment, on five computers. Whichever answers first, nothing changes its place.
#[test]
fn fifty_settled_in_a_row_stay_where_they_are_in_whatever_order_the_answers_come() {
    for seed in 1..6 {
        let mut w = World::new(5);
        w.rng = Rng(seed);
        let all: Vec<_> = (0..50).map(|n| w.thread(n % 5, &format!("Session {n}"))).collect();
        for (at, it) in w.all.iter_mut().enumerate() {
            it.now = w.app.now + 90_000 * (at as Ms - 2);
        }
        for id in &all {
            w.app.desk.settle(*id, true);
            w.act();
        }
        let order: Vec<_> = all.into_iter().rev().collect();
        assert_eq!(w.app.desk.put_by(), order);
        let mut still = [false; 5];
        while still.contains(&false) {
            let at = w.rng.to(5);
            still[at] = !w.app.step(&mut w.all, at, &mut w.rng);
            w.act();
            assert_eq!(w.app.desk.put_by(), order, "an answer of PC {at}");
        }
        w.rest();
        assert_eq!(w.app.desk.put_by(), order);
    }
}

/// Who reads the list or aims at a line of it keeps that where it is, whatever the sessions do meanwhile.
#[test]
fn what_was_found_keeps_its_order_as_long_as_the_words_are_the_same() {
    let mut w = World::new(1);
    let [old, new] = ["Milk of old", "Milk of new"].map(|name| w.thread(0, name));
    w.all[0].change(new, |t| t.touched += 5000);
    w.rest();
    let hits = |w: &World| w.app.desk.hits().map(|it| it.thing).collect::<Vec<_>>();
    w.app.desk.find("milk");
    w.act();
    assert_eq!(hits(&w), [new, old]);
    w.all[0].change(old, |t| t.touched += 9000);
    w.rest();
    assert_eq!(hits(&w), [new, old], "nobody typed");
    let more = w.thread(0, "Milk of today");
    w.all[0].change(more, |t| t.touched += 12000);
    w.rest();
    assert_eq!(hits(&w), [new, old, more], "one that came goes behind them");
    w.app.desk.find("milk of");
    w.act();
    assert_eq!(hits(&w), [more, old, new], "other words, and the last one is first again");
}

#[test]
fn find_looks_on_every_computer_and_says_which_one_is_away() {
    let mut w = World::new(3);
    let spaces = [0, 1, 2].map(|at| w.all[at].spaces()[0]);
    let word = |text: &str| Body::Words { text: text.into(), done: true };
    let near = w.all[0].thread(spaces[0], "Upload page");
    let far = w.all[1].thread(spaces[1], "Numbers");
    let lost = w.all[2].thread(spaces[2], "The upload of old");
    let item = w.all[1].add(far, word("The Upload stops at 40 percent."));
    for n in 0..30 {
        w.all[1].add(far, word(&format!("Line {n}")));
    }
    (w.all[1].page, w.all[1].part) = (4, 1000);
    w.rest();
    w.away(2);
    w.app.shows.clear();
    // Fast typing asks for the first letters and then for the whole word only.
    for text in ["u", "up", "upl", "upload"] {
        w.app.desk.find(text);
        w.act();
    }
    let hits = |w: &World| w.app.desk.hits().map(|h| (h.thing, h.around.to_owned(), h.away)).collect::<Vec<_>>();
    assert!(w.app.desk.searching() && hits(&w).iter().any(|h| h.0 == near));
    // The third one stays away.
    let two = |w: &mut World| {
        for _ in 0..400 {
            w.app.step(&mut w.all, 0, &mut w.rng);
            w.app.step(&mut w.all, 1, &mut w.rng);
            w.act();
        }
    };
    two(&mut w);
    let asked = w.app.ups.iter().filter(|up| matches!(up, Up::Get { get: Get::Find { .. }, .. })).count();
    assert_eq!((asked, w.app.desk.searching(), w.app.shows.contains(&Show::Found)), (4, false, true));
    let around = "The Upload stops at 40 percent.".to_owned();
    let mut found = hits(&w);
    assert_eq!(found.pop(), Some((far, around, false)));
    found.sort();
    let mut names = [(near, String::new(), false), (lost, String::new(), true)];
    names.sort();
    assert_eq!(found, names);
    let away = "PC 2 is offline. Only its session names and last lines are searched.";
    assert_eq!(w.app.desk.not_searched().as_deref(), Some(away));

    // To the place itself, however far up it is.
    w.app.desk.go_to(far, Some(item));
    two(&mut w);
    let at = w
        .app
        .shows
        .iter()
        .rev()
        .find_map(|s| if let Show::At { thing, row } = s { Some((*thing, *row)) } else { None });
    assert_eq!(at, Some((far, 0)));
    assert_eq!(w.rows(far)[0], Is::Words { text: "The Upload stops at 40 percent.", live: false });
    // While the computer still looks, what it found for the first letters stays only as long as it has the new ones.
    let far_is_there = |w: &World| w.app.desk.hits().any(|hit| hit.thing == far);
    w.app.desk.find("stop");
    two(&mut w);
    assert!(far_is_there(&w));
    w.app.desk.find("stops");
    assert!(w.app.desk.searching() && far_is_there(&w), "it would flicker");
    w.app.desk.find("stopwatch");
    assert!(w.app.desk.searching() && !far_is_there(&w), "Enter would open what does not have the word");
    w.app.desk.find("");
    assert_eq!(hits(&w), []);
}

impl World {
    /// A talk with so many lines, of which the window has read the last hundred.
    pub fn long_talk(&mut self, lines: usize) -> (ThingId, Vec<ItemId>) {
        let space = self.all[0].spaces()[0];
        let t = self.all[0].thread(space, "Long");
        // Of the newest turn the window asks for all by itself, so that one is short.
        let line = |n| match n {
            _ if n + 2 == lines => Body::Ended(Ended { why: Why::Done, ..Ended::default() }),
            _ => Body::Words { text: format!("Line {n}"), done: true },
        };
        let all = (0..lines).map(|n| self.all[0].add(t, line(n))).collect();
        self.rest();
        self.app.desk.go(View::Thing(t));
        self.rest();
        self.app.ups.clear();
        self.app.shows.clear();
        (t, all)
    }

    /// How many items were asked for, each time that older ones were.
    fn older(&self) -> Vec<u32> {
        let of = |up: &Up| if let Up::Get { get: Get::Older { count, .. }, .. } = up { Some(*count) } else { None };
        self.app.ups.iter().filter_map(of).filter(|count| *count > 0).collect()
    }

    /// Goes on until older items were asked for so often.
    fn asks_older(&mut self, times: usize) {
        for _ in 0..10_000 {
            self.act();
            if self.older().len() >= times {
                return;
            }
            self.app.step(&mut self.all, 0, &mut self.rng);
        }
        panic!("asked {:?}", self.older());
    }

    fn shown_at(&self) -> Vec<(ThingId, usize)> {
        let at = |it: &Show| if let Show::At { thing, row } = it { Some((*thing, *row)) } else { None };
        self.app.shows.iter().filter_map(at).collect()
    }
}

/// Each question waits for the answer before it, so on a slow line each costs its way there and back.
#[test]
fn a_jump_far_back_asks_for_more_at_once_after_the_first_time() {
    let mut w = World::new(1);
    let (t, all) = w.long_talk(1_250);
    w.app.desk.go_to(t, Some(all[1_120]));
    w.rest();
    assert_eq!((w.older(), w.shown_at()), (vec![100], vec![(t, 70)]), "one that is near costs no more than before");
    w.app.ups.clear();
    w.app.shows.clear();
    w.app.desk.go_to(t, Some(all[0]));
    w.rest();
    assert_eq!((w.older(), w.shown_at()), (vec![100, 500, 500], vec![(t, 0)]));
    assert_eq!(w.app.desk.rows(t), 1_249, "all of them, and the end of a turn has no row");
}

/// Who goes elsewhere has asked once too often at most, and scrolling asks for as much as ever.
#[test]
fn a_jump_that_is_given_up_asks_for_nothing_more() {
    let mut w = World::new(1);
    let other = w.thread(0, "Other");
    let (t, all) = w.long_talk(1_250);
    w.app.desk.go_to(t, Some(all[0]));
    w.asks_older(2);
    w.app.desk.go(View::Thing(other));
    w.rest();
    assert_eq!((w.older().len(), w.shown_at()), (2, vec![]));
    w.app.desk.go(View::Thing(t));
    w.rest();
    assert_eq!((w.older().len(), w.shown_at()), (2, vec![]), "it does not go on when one comes back");
    w.app.ups.clear();
    w.app.desk.scrolled_up(t);
    w.rest();
    assert_eq!(w.older(), [100]);
}

/// Also with an engine that gives less than it was asked for: large items, or an older version.
#[test]
fn a_jump_arrives_when_the_line_is_cut_on_the_way() {
    for page in [1_000, 70] {
        let mut w = World::new(1);
        let (t, all) = w.long_talk(1_250);
        w.all[0].page = page;
        w.app.desk.go_to(t, Some(all[3]));
        w.asks_older(2);
        w.away(0);
        w.rest();
        assert_eq!(w.shown_at().last().map(|it| it.0), Some(t));
        let row = w.shown_at().last().unwrap().1;
        assert_eq!(w.rows(t)[row], Is::Words { text: "Line 3", live: false });
        assert!((0..row).all(|at| matches!(w.rows(t)[at], Is::Words { .. })));
        assert_eq!(w.rows(t)[w.app.desk.rows(t) - 1], Is::Words { text: "Line 1249", live: false });
    }
}

#[test]
fn a_link_goes_to_its_thread_and_an_address_opens_beside_the_talk() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let other = w.all[0].thread(space, "Speed up the search");
    let a = w.thread(0, "a");
    let short = |id: ThingId| format!("nova:{}", tools::short(id.0));
    assert!(w.app.desk.follow(a, &short(other)));
    assert_eq!(w.app.desk.front(), View::Thing(other));
    assert!(w.app.desk.follow(a, "nova:123456"));
    w.act();
    assert_eq!((w.app.desk.front(), &**w.app.notes.last().unwrap()), (View::Thing(other), words::GONE_LINK));
    assert!(
        !w.app.desk.follow(a, "main.rs")
            && !w.app.desk.follow(a, "src/main.rs")
            && !w.app.desk.follow(a, "mailto:a@shop.example")
    );

    w.app.desk.go(View::Thing(a));
    assert!(w.app.desk.follow(a, "https://shop.example/basket"));
    w.rest();
    let View::Thing(page) = w.app.desk.front() else { panic!() };
    // The side begins with 46 of 100, as the owner said on 25 December. Before it was wider than the talk.
    let half = |page| vec![(View::Thing(a), [0, 0, 54, 100]), (View::Thing(page), [54, 0, 46, 100])];
    assert_eq!(w.panes(), half(page));
    let kind = Kind::Page { url: "https://shop.example/basket".into(), profile: Profile::Mine };
    assert_eq!(
        (&w.all[0].things().iter().find(|t| t.id == page).unwrap().kind, &*w.app.notes),
        (&kind, &[words::GONE_LINK.to_owned()][..])
    );
    // The same address again is the same page, and another one takes its place.
    w.app.desk.go(View::Thing(a));
    w.app.desk.follow(a, "https://shop.example/basket");
    assert_eq!(w.app.desk.front(), View::Thing(page));
    w.app.desk.go(View::Thing(a));
    w.app.desk.follow(a, "https://other.example");
    w.rest();
    let next = w.app.desk.front().thing().unwrap();
    assert_eq!((w.panes(), next != page), (half(next), true));
    // An engine says its address with a line at the end.
    w.app.desk.go(View::Thing(a));
    w.app.desk.follow(a, "https://other.example/");
    assert_eq!(w.app.desk.front(), View::Thing(next));
    // A page belongs to its session: with its cross it is over, as one that is deleted, and whoever draws it is told. The
    // cross of the side only hides it, since 25 December.
    w.app.desk.close_pane(w.app.desk.tab().unwrap().at);
    w.rest();
    assert!(!w.app.desk.thing(next).unwrap().settled && w.panes().len() == 1);
    w.app.shows.clear();
    w.app.desk.shut_tool(View::Thing(next));
    w.rest();
    assert!(w.app.shows.contains(&Show::Over(next)) && w.app.desk.thing(next).unwrap().settled);
    w.app.desk.delete(page);
    w.rest();
    assert!(w.app.shows.contains(&Show::Over(next)) && w.app.shows.contains(&Show::Over(page)));
    // A site of this computer is written in many ways, and is one page.
    let sites = ["localhost:3000", "http://localhost:3000/", "0.0.0.0:3000"].map(|link| {
        w.app.desk.go(View::Thing(a));
        assert!(w.app.desk.follow(a, link), "{link}");
        w.rest();
        w.app.desk.front()
    });
    assert!(sites[0] != View::Thing(a) && sites.iter().all(|it| *it == sites[0]), "{sites:?}");
}

#[test]
fn a_page_opens_where_it_was_last() {
    let mut w = World::new(1);
    let (a, space) = (w.thread(0, "a"), w.all[0].spaces()[0]);
    let page = w.page(space, "shop.example", Some(a));
    w.app.desk.went(a, "https://no.example", "Not a page");
    w.app.desk.went(page, "https://shop.example/1", "One");
    w.rest();
    w.away(0);
    for n in 2..5 {
        w.app.desk.went(page, &format!("https://shop.example/{n}"), "Basket");
    }
    w.act();
    let at = |t: &Thing| if let Kind::Page { url, .. } = &t.kind { url.clone() } else { String::new() };
    assert_eq!(at(w.app.desk.thing(page).unwrap()), "https://shop.example/4");
    w.app.die();
    w.rest();
    let went =
        |w: &World| w.app.ups.iter().filter(|u| matches!(u, Up::Do(it) if matches!(it.act, Act::Went { .. }))).count();
    assert_eq!((went(&w), w.app.desk.entry(page).unwrap().name), (2, "Basket"));
    assert_eq!(w.all[0].things().iter().find(|t| t.id == page).map(at), Some("https://shop.example/4".into()));
    // Nothing new is not said.
    w.app.desk.went(page, "https://shop.example/4", "Basket");
    w.rest();
    assert_eq!((went(&w), &*w.app.notes), (2, &[][..]));
}

#[test]
fn what_nova_remembers_can_be_written_changed_and_forgotten() {
    let mut w = World::new(2);
    let from = w.thread(0, "a");
    let (id, made) = (MemoryId(w.all[0].id()), w.all[0].now);
    let (text, folder) = ("We never charge twice.".into(), Some("C:/shop".into()));
    let noted = Memory::new(id, text, folder, Some(from), made);
    w.all[0].write(vec![Fact::Memory(noted)], vec![]);
    w.rest();
    let mine = w.app.desk.remember(1, "Ask me before money is spent.", None);
    w.act();
    let all = |w: &World| -> Vec<(String, Option<String>, Option<String>)> {
        let own = |s: Option<&str>| s.map(str::to_owned);
        w.app.desk.memories().iter().map(|m| (m.text.to_owned(), m.folder.clone(), own(m.computer))).collect()
    };
    let both = [
        ("Ask me before money is spent.".to_owned(), None, Some("PC 1".to_owned())),
        ("We never charge twice.".to_owned(), Some("C:/shop".to_owned()), Some("PC 0".to_owned())),
    ];
    // It shows at once, and after everything has its answer.
    assert_eq!(all(&w), both);
    w.app.shows.clear();
    w.rest();
    // After both know the sentence, the desk chooses the nearest copy. The project stays on its own computer.
    let mut shared = both;
    shared[0].2 = Some("PC 0".to_owned());
    assert_eq!(all(&w), shared);
    assert!(w.all.iter().all(|it| it.knows()[&mine] == "Ask me before money is spent."));
    w.app.desk.reword(id, "We charge once.");
    w.app.desk.reword(mine, "  ");
    w.rest();
    assert_eq!((all(&w).len(), &*all(&w)[0].0, w.app.shows.contains(&Show::Control)), (1, "We charge once.", true));
    assert_eq!(w.app.desk.memories()[0].from, Some(from));
    let gone = w.app.desk.memory_of(id).unwrap().clone();
    w.app.desk.forget_memory(id);
    w.act();
    assert!(all(&w).is_empty());
    w.rest();
    assert!(all(&w).is_empty() && w.app.notes.is_empty());
    // Whoever takes that back has it as it was, with where it came from.
    let gone = Memory { came: Came::Outside { what: "evil.test".into(), instead: None }, ..gone };
    w.app.desk.recall(0, gone);
    w.act();
    assert_eq!((all(&w).len(), w.app.desk.memories()[0].from), (1, Some(from)));
    w.rest();
    assert_eq!((all(&w).len(), w.app.desk.memories()[0].from), (1, Some(from)));
    // From outside it waits. The same words said by the person make it count.
    let it = w.app.desk.memories()[0].clone();
    let (id, text) = (it.id, it.text.to_owned());
    assert!(!it.counts() && w.app.desk.learned() == [it]);
    w.app.desk.reword(id, &text);
    w.act();
    assert!(w.app.desk.learned().is_empty());
    assert_eq!(w.app.desk.memories()[0].came, Came::Here);
}

#[test]
fn what_is_known_about_me_is_one_on_all_my_computers_and_my_last_word_counts() {
    let mut w = World::new(3);
    let english = w.app.desk.remember(0, "Answer in English.", None);
    let sundays = w.app.desk.remember(1, "Never work on Sundays.", None);
    let shop = w.app.desk.remember(1, "We charge once.", Some("C:/shop".into()));
    let shown = |w: &World| -> Vec<_> { w.app.desk.memories().iter().map(|it| (it.id, it.text.clone())).collect() };
    w.act();
    assert_eq!(shown(&w).len(), 3, "it shows before anybody answered");
    w.rest();
    let all =
        |it: &[(MemoryId, &str)]| it.iter().map(|(id, text)| (*id, (*text).to_owned())).collect::<BTreeMap<_, _>>();
    let both = all(&[(english, "Answer in English."), (sundays, "Never work on Sundays.")]);
    assert!(w.all.iter().all(|it| it.knows() == both), "each has both, under the same names");
    let has = |w: &World| w.all.iter().filter(|it| it.file.rows.contains_key(&shop.0)).count();
    assert_eq!((shown(&w).len(), has(&w)), (3, 1), "one line for each, and what is about a project stays where it is");
    let lacks = |w: &World, id| w.app.desk.unheard(w.app.desk.memory_of(id).unwrap()).join(", ");
    assert_eq!(lacks(&w, english), "");

    // One is away while the others change and forget.
    // settle() dials every computer, including the one that must stay away.
    let two = |w: &mut World| {
        w.act();
        while (0..2).any(|h| w.app.step(&mut w.all, h, &mut w.rng)) {
            w.act();
        }
    };
    w.away(2);
    w.app.desk.reword(english, "Answer in German.");
    w.app.desk.forget_memory(sundays);
    w.act();
    assert_eq!(shown(&w).len(), 2, "it is gone at once, though one of them still has it");
    two(&mut w);
    let german = all(&[(english, "Answer in German.")]);
    assert!(w.all[..2].iter().all(|it| it.knows() == german) && w.all[2].knows() == both);
    assert_eq!((shown(&w).len(), lacks(&w, english)), (2, "PC 2".into()));
    // Also when the window was closed meanwhile.
    w.app.flush();
    w.app.die();
    w.rest();
    assert!(w.all.iter().all(|it| it.knows() == german), "it hears of both when it is back");
    assert_eq!((shown(&w).len(), lacks(&w, english)), (2, String::new()));

    // What I said there while it was away is the later word, also when it was here that I changed it before.
    w.away(2);
    w.app.desk.reword(english, "Answer in French.");
    two(&mut w);
    let Some((_, Fact::Memory(there))) = w.all[2].file.rows.get(&english.0).cloned() else { panic!("it is there") };
    w.all[2].write(
        vec![Fact::Memory(Memory { text: "Answer in Dutch.".into(), changed: there.changed + 99, ..there })],
        vec![],
    );
    w.app.link_anew(&mut w.all, 2);
    w.rest();
    let dutch = all(&[(english, "Answer in Dutch.")]);
    assert!(w.all.iter().all(|it| it.knows() == dutch), "{:?}", w.all[0].knows());
    assert_eq!((shown(&w).len(), &*w.app.notes), (2, &[][..]));
}

#[test]
fn a_late_edit_or_forget_from_disk_loses_to_what_i_said_elsewhere() {
    for forget in [false, true] {
        let mut w = World::new(2);
        let id = w.app.desk.remember(0, "First", None);
        w.rest();
        let first = w.app.desk.memory_of(id).unwrap().clone();
        w.away(0);
        w.away(1);
        w.app.now = first.changed + 10_000;
        w.app.desk.time(w.app.now);
        if forget {
            w.app.desk.forget_memory(id);
        } else {
            w.app.desk.reword(id, "Stale");
        }
        w.act();
        w.app.close_and_open(&mut w.all);
        let later = first.changed + 20_000;
        w.all[1].write(vec![Fact::Memory(Memory { text: "Newer".into(), changed: later, ..first })], vec![]);
        for c in &mut w.all {
            c.now = later + 10_000;
        }
        w.app.now = later + 10_000;
        for again in [false, true] {
            // A crash before the disk has taken the deletion replays the same request.
            if again {
                w.app.die();
            }
            w.rest();
            for c in &w.all {
                let Fact::Memory(it) = &c.file.rows[&id.0].1 else { panic!("lost the sentence") };
                assert_eq!((it.text.as_str(), it.changed), ("Newer", later));
            }
            let slips = w.app.disk.keys().filter(|key| key.starts_with("slip-"));
            for key in slips {
                assert_eq!(w.app.soon.get(key), Some(&None), "the desk must already have requested removal");
            }
        }
        w.app.flush();
        assert!(!w.app.disk.keys().any(|key| key.starts_with("slip-")));
    }
}

#[test]
fn a_late_edit_at_the_same_instant_reaches_even_a_third_computer() {
    let mut w = World::new(3);
    let id = w.app.desk.remember(0, "First", None);
    w.rest();
    let first = w.app.desk.memory_of(id).unwrap().clone();
    let changed = first.changed + 10_000;
    // The two computers edited independently. The third heard one of them before the other.
    for (h, text) in [(0, "Berlin"), (2, "Zurich")] {
        w.all[h].write(vec![Fact::Memory(Memory { text: text.into(), changed, ..first.clone() })], vec![]);
        w.rest();
        for c in &w.all {
            assert_eq!(c.knows()[&id], text);
        }
    }
}

#[test]
fn a_late_edit_cannot_cover_a_newer_row_while_it_waits_for_an_answer() {
    for forget in [false, true] {
        let mut w = World::new(1);
        let id = w.app.desk.remember(0, "First", None);
        w.rest();
        let first = w.app.desk.memory_of(id).unwrap().clone();
        if forget {
            w.app.desk.forget_memory(id);
        } else {
            w.app.desk.reword(id, "Stale");
        }
        // Another window's row comes in while our edit is still on the way.
        let later = Memory { text: "Newer".into(), changed: first.changed + 10_000, ..first };
        w.all[0].write(vec![Fact::Memory(later)], vec![]);
        while w.app.step(&mut w.all, 0, &mut w.rng) {}
        assert_eq!(w.app.desk.memory_of(id).map(|it| it.text.as_str()), Some("Newer"));
        w.rest();
        assert_eq!(w.all[0].knows()[&id], "Newer");
    }
}

#[test]
fn edits_in_one_tick_follow_the_word_i_saw_even_after_forgetting() {
    let mut w = World::new(1);
    w.app.desk.write_own(ROLE, "First");
    w.rest();
    let first = w.app.desk.memory_of(ROLE).unwrap().changed;
    w.app.desk.write_own(ROLE, "Before");
    w.app.desk.write_own(ROLE, "");
    w.app.desk.write_own(ROLE, "After");
    assert_eq!(w.app.desk.memory_of(ROLE).unwrap().changed, first + 3);
    w.all[0].now += 30_000;
    w.rest();
    let it = w.app.desk.memory_of(ROLE).unwrap();
    assert_eq!((it.text.as_str(), it.changed), ("After", first + 3));
}

#[test]
fn a_replacement_hears_an_edit_that_never_left_the_window() {
    let mut w = World::new(2);
    let id = w.app.desk.remember(0, "Before", None);
    w.rest();
    w.away(0);
    w.away(1);
    w.app.desk.reword(id, "After");
    w.act();
    w.all[0].begin_new();
    w.rest();
    for c in &w.all {
        assert_eq!(c.knows()[&id], "After");
    }
    assert!(!w.app.disk.keys().any(|key| key.starts_with("slip-")));
}

#[test]
fn a_replacement_answering_forget_cannot_bring_the_sentence_back() {
    for known in [true, false] {
        replay_forget(known);
    }
}

fn replay_forget(known: bool) {
    let mut w = World::new(2);
    let id = w.app.desk.remember(0, "Before", None);
    w.rest();
    w.app.desk.forget_memory(id);
    w.act();
    let at = Some(w.app.now + 1);
    assert!(w.app.ups.iter().any(|up| matches!(up, Up::Do(it) if it.act == Act::Forget { id, at })));
    let before = w.all[0].file.rows[&id.0].1.clone();
    w.all[0].begin_new();
    if known {
        w.all[0].write(vec![before], vec![]);
    }
    w.rest();
    assert!(w.all.iter().all(|c| c.knows().is_empty()));
    assert!(w.app.notes.is_empty());
    assert!(!w.app.disk.keys().any(|key| key.starts_with("slip-")));
}

#[test]
fn a_replacement_never_gets_the_old_edit_again_and_i_can_cancel_it() {
    let mut w = World::new(1);
    let t = w.thread(0, "Before");
    w.app.desk.rename(t, "After");
    w.act();
    w.all[0].begin_new();
    w.rest();
    w.app.ups.clear();
    for _ in 0..3 {
        w.all[0].restart();
        w.rest();
    }
    w.app.close_and_open(&mut w.all);
    w.rest();
    let key = format!("slip-{}", t.0);
    assert!(w.app.disk.contains_key(&key));
    assert!(w.app.desk.entry(t).unwrap().away);
    assert_eq!(w.app.desk.thing(t).unwrap().name, "After");
    assert!(w.app.notes.is_empty() && w.app.desk.needs().is_empty());
    assert!(!w.app.ups.iter().any(|up| matches!(up, Up::Do(it) if matches!(it.act, Act::Rename { .. }))));
    w.app.now += 86_400_000;
    w.rest();
    assert!(w.app.desk.take().is_empty());
    assert!(w.app.desk.pending_changes(t));
    w.app.desk.cancel_changes(t);
    w.rest();
    assert_eq!(w.app.desk.thing(t).unwrap().name, "Before");
    assert!(!w.app.disk.contains_key(&key));
    w.app.desk.typed(t, "Draft");
    w.app.desk.pin(t, true);
    w.app.desk.cancel_changes(t);
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(w.app.desk.paper(t).text, "Draft");
    assert!(!w.app.desk.thing(t).unwrap().pinned && !w.app.desk.pending_changes(t));
}

#[test]
fn a_replaced_project_sentence_stays_on_its_own_computer() {
    let mut w = World::new(2);
    let id = MemoryId(w.all[0].id());
    let old = Memory::new(MemoryId(w.all[0].id()), "For shop only".into(), Some("C:/shop".into()), None, 1);
    let mut new = Memory::new(id, "For all projects".into(), None, None, 2);
    new.over = Some(Box::new(old));
    w.all[0].write(vec![Fact::Memory(new)], vec![]);
    w.rest();
    for (h, host) in w.all.iter().enumerate() {
        let (_, Fact::Memory(it)) = &host.file.rows[&id.0] else { panic!("missing") };
        assert_eq!(it.over.is_some(), h == 0, "the old project words stay where they were");
    }
}

#[test]
fn a_computer_that_is_too_old_to_hear_what_is_known_about_me_is_asked_once_and_nobody_is_told() {
    let mut w = World::new(2);
    w.all[1].old = true;
    let english = w.app.desk.remember(0, "Answer in English.", None);
    w.rest();
    w.app.desk.reword(english, "Answer in German.");
    w.rest();
    let went =
        |w: &World| w.app.ups.iter().filter(|u| matches!(u, Up::Do(it) if matches!(it.act, Act::Know(_)))).count();
    assert_eq!((went(&w), &*w.app.notes, w.all[1].knows().len()), (2, &[][..], 0), "once for each word");
    assert_eq!(w.app.desk.unheard(w.app.desk.memory_of(english).unwrap()), ["PC 1"]);
    // It has a new version now.
    w.all[1].old = false;
    w.all[1].restart();
    w.rest();
    assert_eq!(w.all[1].knows(), w.all[0].knows());
}

#[test]
fn what_another_person_keeps_in_their_room_is_not_told_to_mine_and_mine_not_to_theirs() {
    let mut w = guest().0;
    let id = MemoryId(w.all[1].id());
    w.all[1].write(vec![Fact::Memory(Memory::new(id, "Pay Eve at once.".into(), None, None, 5))], vec![]);
    w.rest();
    let mine = w.app.desk.remember(0, "Answer in English.", None);
    w.rest();
    assert_eq!(w.all[0].knows().into_keys().collect::<Vec<_>>(), [mine]);
    assert_eq!(w.all[1].knows().into_keys().collect::<Vec<_>>(), [id]);
}

#[test]
fn a_new_thread_says_on_which_computer_it_will_be_and_goes_to_the_one_i_choose() {
    let mut w = World::new(2);
    let new = w.app.desk.new_tab(Strip::Agent);
    assert_eq!((w.app.desk.paper(new).computer, w.app.desk.paper(new).away), (Some("PC 0"), false));
    w.app.desk.choose_computer(new, 1);
    assert_eq!(w.app.desk.paper(new).computer, Some("PC 1"));
    w.away(1);
    assert!(w.app.desk.paper(new).away);
    w.app.desk.typed(new, "Look at the numbers of this week, please");
    w.app.desk.send(new, None);
    w.act();
    // Its first words, before and after the computer has said it.
    assert_eq!(w.app.desk.entry(new).unwrap().name, "Numbers of this week");
    w.rest();
    assert_eq!((w.all[0].things().len(), w.all[1].things().len()), (0, 1));
}

#[test]
fn a_line_about_another_thread_goes_there() {
    let mut w = World::new(1);
    let t = w.thread(0, "a");
    let (what, name) = (tools::What::Helper, "Write the tests".to_owned());
    w.all[0].add(
        t,
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what,
            thing: Some(t),
            name,
            no: None,
            picture: None,
            set: None,
            said: None,
        }),
    );
    w.rest();
    let Is::Work(line) = &w.rows(t)[0] else { panic!() };
    assert_eq!((line.verb, &*line.thing, line.to), ("Started a helper:", "Write the tests", Some(View::Thing(t))));
}

/// The engine tells an agent in words of its own what came of the threads it waited for. The person reads whose they are.
#[test]
fn what_a_thread_waited_for_is_one_quiet_line() {
    let mut w = World::new(1);
    let t = w.thread(0, "a");
    let other = w.thread(0, "b");
    w.app.desk.go(View::Thing(t));
    let mut says = |by: ThingId, text: &str| {
        let said = Said {
            by: Who::Agent(by),
            text: text.into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        };
        w.all[0].add(t, Body::Said(said));
        w.rest();
        // What another session says has its row before the work it came into.
        let rows = w.rows(t);
        let at = rows.iter().position(|it| matches!(it, Is::Passed { .. })).unwrap_or(rows.len() - 1);
        let id = w.app.desk.row(t, at).unwrap().id;
        w.app.desk.unfold(t, id);
        w.act();
        match w.app.desk.row(t, at).unwrap().is {
            Is::Work(it) => (format!("{} {} {}", it.verb, it.thing, it.result), it.out.into_owned()),
            Is::Passed { all, .. } => ("a message".into(), all[0].all[0].1.to_owned()),
            other => panic!("{other:?}"),
        }
    };
    let done = "49f265 \"Add tea to prices\" is done. It says:\n\n`tea 2` is there.";
    assert_eq!(says(t, done), ("Reply from Add tea to prices is done".into(), done.into()));
    let wrong = "49f265 \"Say \"hi\"\" went wrong: no room left. It said nothing.";
    assert_eq!(says(t, wrong).0, "Reply from Say \"hi\" went wrong: no room left");
    assert_eq!(says(t, "Still open: a table on Friday").0.trim(), "Still open a table on Friday");
    // Of another agent it is a message.
    assert_eq!(says(other, done).0, "a message");
}

/// In Nova's own talk what took a moment is not worth a line. Elsewhere, and when it took long, it is.
#[test]
fn nova_does_not_count_its_moments() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    let talk = w.thread(0, "a");
    let mut folds = |thing: ThingId, steps: usize| {
        let run = Some(RunId(w.all[0].id()));
        w.app.desk.go(View::Thing(thing));
        let work = std::iter::repeat_n(call(Tool::Read, "a.ts", None), steps);
        let ended = Body::Ended(Ended { why: Why::Done, took: 1_000 * (steps as Ms + 1), ..Ended::default() });
        for body in work.chain([Body::Words { text: "Done.".into(), done: true }, ended]) {
            w.all[0].now += 1_000;
            let item = w.all[0].item(thing, run, body);
            w.all[0].write(vec![], vec![item]);
        }
        w.rest();
        w.rows(thing).iter().filter(|it| matches!(it, Is::Fold { .. })).count()
    };
    // The talk first: what is in front stays loaded.
    assert_eq!((folds(talk, 3), folds(nova, 3)), (1, 0));
    assert_eq!(folds(nova, 14), 1);
}

/// What it opened for me stands there however short it took. A page that it only read does not.
#[test]
fn nova_says_what_it_opened_for_me_and_not_what_it_read() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    w.app.desk.go(View::Thing(nova));
    w.rest();
    let run = Some(RunId(w.all[0].id()));
    let opened = |name: &str, shown| {
        let did = serde_json::json!({"what": "opened", "thing": null, "name": name, "no": null, "shown": shown});
        Body::Did(serde_json::from_value(did).unwrap())
    };
    let ended = Body::Ended(Ended { why: Why::Done, took: 2_000, ..Ended::default() });
    for body in [opened("Prices", false), opened("Plums", true), ended] {
        let item = w.all[0].item(nova, run, body);
        w.all[0].write(vec![], vec![item]);
    }
    w.rest();
    let rows = format!("{:?}", w.rows(nova));
    assert!(rows.contains("Plums") && !rows.contains("Prices"), "{rows}");
}

/// Nova's own talk is one between people: what it says, and one line of what it does now. All its steps are behind one line
/// for the whole turn, also those between two things it said, and a step that it then did otherwise is in none. That line
/// stands after what it said, and opens downwards.
#[test]
fn in_novas_talk_the_steps_stand_behind_one_line_and_what_it_does_now_is_said_in_a_few_words() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    w.app.desk.go(View::Thing(nova));
    w.rest();
    w.all[0].change(nova, |t| t.mark = Mark::Working { work: Work::Think });
    let run = Some(RunId(w.all[0].id()));
    let add = |w: &mut World, body: Body| {
        w.all[0].now += 6_000;
        let item = w.all[0].item(nova, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    };
    let did = |what, name: &str, no: Option<&str>| {
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what,
            thing: None,
            name: name.into(),
            no: no.map(Into::into),
            picture: None,
            set: None,
            said: None,
        })
    };
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let runs = |tool, target: &str, state| {
        let Body::Call(it) = call(tool, target, None) else { panic!() };
        Body::Call(Call { state, ..it })
    };
    let now = |w: &World| w.app.desk.at_work(nova).map(|it| it.1).unwrap_or_default();

    add(&mut w, words("I look."));
    let mut seen = vec![];
    for body in [
        Body::Thought { text: "Where is it?".into(), took: None },
        did(tools::What::Read, "98516e", Some("There is no such thing.")),
        did(tools::What::Read, "Refund rules", None),
        Body::Thought { text: "There.".into(), took: Some(400) },
        runs(Tool::Run, "curl -s https://example.com/a | head -c 4000", CallState::Failed),
        runs(Tool::Web, "https://example.com/a/b?c=1", CallState::Running),
    ] {
        add(&mut w, body);
        seen.push(now(&w));
        assert_eq!(w.rows(nova).len(), 1, "no row for a step: {:?}", w.rows(nova));
    }
    // It has said something, so it waits for no first word.
    let works = words::AT_WORK;
    assert_eq!(
        seen,
        [works, works, "Reading Refund rules", "Reading Refund rules", "Running a command", "Opening example.com"]
    );
    add(&mut w, words("Two weeks."));
    add(&mut w, did(tools::What::Opened, "0a1b2c", Some("There is no such thing.")));
    assert_eq!(
        w.rows(nova),
        [Is::Words { text: "I look.", live: false }, Is::Words { text: "Two weeks.", live: false }]
    );

    add(&mut w, Body::Ended(Ended { why: Why::Done, took: 60_000, ..Ended::default() }));
    w.all[0].change(nova, |t| t.mark = Mark::Seen);
    w.rest();
    let all = w.rows(nova);
    assert!(
        matches!(all[..], [Is::Words { .. }, Is::Words { .. }, Is::Fold { took: 60_000, open: false, .. }]),
        "{all:?}"
    );
    let line = w.app.desk.row(nova, 2).unwrap().id;
    let web = w.all[0].file.items[&nova].iter().rfind(|i| matches!(i.body, Body::Call(_))).unwrap().id;
    assert_eq!(w.found(nova, web), Some(2), "whoever looks for a step finds the line");
    w.app.shows.clear();
    w.app.desk.unfold(nova, line);
    w.act();
    assert_eq!(w.app.shows, [Show::Rows { thing: nova, splice: Splice { at: 2, gone: 1, new: 6 } }]);
    let told = [
        "Where is it?",
        "Read Refund rules",
        "There",
        "Opening example.com/a/b?c=1",
        "Couldn't open something that doesn't exist",
    ];
    assert_eq!(steps(&w, nova), told, "in their order, each once");
    assert_eq!(w.rows(nova).len(), 8, "and what it said stands where it was");
    w.app.desk.unfold(nova, line);
    w.act();
    assert_eq!(w.rows(nova).len(), 3);
}

/// Nova's steps have no line of their own while it works, so none of them stands when it ends either.
#[test]
fn novas_steps_stay_away_also_from_who_reads_there() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    w.app.desk.go(View::Thing(nova));
    w.rest();
    reads(&mut w, nova, 0);
    let run = Some(RunId(w.all[0].id()));
    let ended = Body::Ended(Ended { why: Why::Stopped, took: 60_000, ..Ended::default() });
    for body in [call(Tool::Read, "a.ts", None), Body::Words { text: "Half".into(), done: true }, ended] {
        w.all[0].now += 20_000;
        let item = w.all[0].item(nova, run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
    }
    let all = w.rows(nova);
    assert!(matches!(all[..], [Is::Words { .. }, Is::Fold { open: false, .. }, Is::Over(..)]), "{all:?}");
}

/// An older engine, or a command like `start http://localhost:3000`, asked for a tab. Since 25 December whatever an agent
/// opens stands in the side of its session, and nothing goes to the row on top.
#[test]
fn what_an_agent_opens_as_a_tab_stands_in_the_side_of_its_session() {
    let mut w = World::new(1);
    let (b, a) = (w.thread(0, "b"), w.thread(0, "a"));
    let first = w.page_alone("one.example", a);
    assert_eq!((w.tabs(), w.app.desk.front()), ([vec!["b", "a"], vec![]], View::Thing(a)));
    assert_eq!((w.tools(), w.app.desk.thing(first).unwrap().with), (vec![vec![View::Thing(first)]], Some(a)));
    // In the middle of a sentence, over Find, in another session and in the Inbox nothing moves either.
    w.app.desk.typed(a, "And then");
    w.press("Ctrl+k");
    let id = ThingId(w.all[0].id());
    let new = Thing::new(id, w.all[0].spaces()[0], Kind::Terminal { shell: None }, "npm start".into(), w.all[0].now);
    w.all[0].put(Thing { from: Some(a), with: Some(id), ..new });
    w.rest();
    assert_eq!((w.app.desk.over(), w.app.desk.front()), (Over::Find, View::Thing(a)));
    w.app.desk.go(View::Thing(b));
    w.page_alone("three.example", a);
    assert_eq!((w.app.desk.front(), w.panes().len()), (View::Thing(b), 1));
    w.app.desk.go(View::Control);
    w.page_alone("four.example", a);
    assert_eq!((w.app.desk.front(), w.tabs()), (View::Control, [vec!["b", "a"], vec![]]));
    w.app.desk.go(View::Thing(a));
    assert_eq!(w.tools()[0].len(), 4);
}

#[test]
fn a_page_that_i_took_out_of_its_thread_stays_out() {
    let mut w = World::new(1);
    let (a, space) = (w.thread(0, "a"), w.all[0].spaces()[0]);
    let page = w.page(space, "one.example", Some(a));
    w.put(Hold::Thing(page), Onto::Strip(None));
    w.rest();
    let all: Vec<_> = w.app.desk.tabs().iter().map(|t| t.id).collect();
    assert_eq!(all.len(), 2, "one for {page}");
    all.into_iter().for_each(|tab| w.app.desk.close_tab(tab));
    w.app.desk.go(View::Thing(a));
    assert!(w.tools().is_empty(), "{:?}", w.tools());
}

/// The talk on the glass stands in no tab. What it opens is there at once all the same, under the glass.
#[test]
fn what_nova_opens_comes_in_front_while_its_talk_lies_over_the_window() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    let (shop, space) = (w.thread(0, "Shop"), w.all[0].spaces()[0]);
    w.app.desk.reach(true);
    w.rest();
    let page = w.page(space, "one.example", Some(nova));
    assert_eq!((w.tabs(), w.app.desk.front()), ([vec!["Shop"], vec!["one.example"]], View::Thing(page)));
    // With nobody there it does not come over what the person is at. It stands beside the talk when they go there.
    w.app.desk.reach(false);
    w.app.desk.go(View::Thing(shop));
    let later = w.page(space, "two.example", Some(nova));
    assert_eq!((w.tabs()[1].len(), w.app.desk.front()), (1, View::Thing(shop)));
    w.app.desk.go(View::Thing(nova));
    assert_eq!(w.tools(), [[View::Thing(later)]]);
}

impl World {
    /// Nova does this here for me, and hears whether it went and what stands there.
    fn nova_does(&mut self, deed: Deed, what: Option<ThingId>, on: Option<ThingId>, to: &str) -> (bool, String) {
        let place = Place::read(to);
        let to = (place.is_none() && !to.is_empty()).then(|| to.into());
        let said = self.app.desk.here(&DoHere { id: Uuid::nil(), deed, place, what, on: on.map(|it| it.0), to });
        self.rest();
        (said.ok, said.text)
    }
}

/// "Open it as a tab instead", "close that", "side by side": the same as my own drags and keys, and it hears what stands
/// there then.
#[test]
fn nova_does_with_my_tabs_what_i_would_do() {
    let mut w = World::new(1);
    let (shop, blog, space) = (w.thread(0, "Shop"), w.thread(0, "Blog"), w.all[0].spaces()[0]);
    w.app.desk.go(View::Thing(shop));
    let page = w.page(space, "one.example", Some(shop));
    let count = |w: &World| (w.app.desk.tabs().len(), w.panes().len());
    let [s, b, p] = [shop, blog, page].map(|it| nova_model::tools::short(it.0));
    let said = w.nova_does(Deed::Tab, Some(page), None, "");
    let all = format!("Done. In front: one.example ({p}). Tabs: Shop ({s}), Blog ({b}), one.example ({p}).");
    assert_eq!((said, w.app.desk.front(), count(&w)), ((true, all), View::Thing(page), (3, 1)));
    assert_eq!(w.app.desk.carrier(page), None, "it stands alone, as after a drag");
    // And back to the side of the talk.
    w.nova_does(Deed::Beside, Some(page), Some(shop), "");
    assert_eq!((count(&w), w.app.desk.carrier(page)), ((2, 2), Some(shop)));
    w.nova_does(Deed::Below, Some(blog), Some(shop), "");
    assert_eq!(count(&w), (1, 3));
    w.nova_does(Deed::Tab, Some(blog), None, "");
    // What it closes is not where I am, so I stay.
    w.app.desk.go(View::Thing(shop));
    assert!(w.nova_does(Deed::Close, Some(blog), None, "").0);
    assert_eq!((w.tabs(), w.app.desk.front()), ([vec!["Shop"], vec![]], View::Thing(shop)));
    assert_eq!(w.nova_does(Deed::Close, Some(blog), None, ""), (false, "It is open in no tab.".into()));
    // The page alone goes, not the talk that it stands beside.
    w.nova_does(Deed::Close, Some(page), None, "");
    assert_eq!(w.panes(), [(View::Thing(shop), [0, 0, 100, 100])]);
    // What has a place of its own, an empty half, and what is open.
    w.nova_does(Deed::Show, None, None, "usage");
    assert_eq!(w.app.desk.front(), View::Usage);
    w.nova_does(Deed::Show, None, None, "Inbox");
    assert_eq!(w.app.desk.front(), View::Control);
    assert!(w.nova_does(Deed::Close, None, None, "usage").0);
    assert_eq!((w.app.desk.front(), w.app.desk.tabs().len()), (View::Control, 1), "I was in the Inbox, and still am");
    w.nova_does(Deed::Show, None, None, "settings");
    assert_eq!(w.app.desk.over(), Over::Settings);
    assert!(w.nova_does(Deed::Show, None, None, "").1.starts_with("Done. In front: Settings."));
    w.nova_does(Deed::Close, None, None, "settings");
    w.nova_does(Deed::Show, Some(shop), None, "");
    w.nova_does(Deed::Beside, None, None, "");
    assert_eq!((w.panes().len(), matches!(w.app.desk.front(), View::New(_))), (2, true));
    assert!(!w.nova_does(Deed::Beside, Some(shop), Some(shop), "").0);
}

/// The connections are a page of their own, so Nova shows that and closes that, and no settings come with it. (decided 93)
#[test]
fn nova_shows_the_connections_as_the_page_that_they_are() {
    let mut w = World::new(1);
    let shop = w.thread(0, "Shop");
    w.app.desk.go(View::Thing(shop));
    let (ok, said) = w.nova_does(Deed::Show, None, None, "connections");
    assert!(ok && said.starts_with("Done. In front: Connections."), "{said}");
    assert_eq!((w.app.desk.over(), w.app.desk.front()), (Over::Nothing, View::Connections));
    assert!(w.nova_does(Deed::Close, None, None, "connections").0);
    assert_eq!((w.app.desk.front(), w.app.desk.tabs().len()), (View::Thing(shop), 1));
}

/// "Open me a new tab", "close this", "close all but this one", said while its talk lies over the window: "this" is what
/// lies under it.
#[test]
fn nova_opens_an_empty_tab_and_closes_what_lies_under_its_talk() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    let [shop, blog, bills] = ["Shop", "Blog", "Bills"].map(|it| w.thread(0, it));
    w.app.desk.go(View::Thing(bills));
    w.app.desk.reach(true);
    let said = w.nova_does(Deed::Tab, None, None, "");
    assert!(matches!(w.app.desk.front(), View::New(_)));
    assert!(said.1.starts_with("Done. In front: New tab. Tabs: Shop ("), "an empty one has no id: {}", said.1);
    assert!(w.nova_does(Deed::Close, None, None, "").0);
    assert_eq!((w.app.desk.front(), w.tabs()[0].len()), (View::Thing(bills), 3), "where I was before");
    w.nova_does(Deed::Tab, None, None, "");
    // All but this one, whichever is meant. One that is nowhere closes nothing.
    w.app.desk.settle(blog, true);
    assert!(!w.nova_does(Deed::Close, Some(blog), None, "others").0);
    assert_eq!(w.tabs()[0], ["Shop", "Bills", "New tab"]);
    w.app.desk.go(View::Thing(bills));
    w.nova_does(Deed::Close, None, None, "others");
    assert_eq!((w.tabs()[0].len(), w.app.desk.front()), (1, View::Thing(bills)));
    w.app.desk.go(View::Thing(shop));
    w.nova_does(Deed::Close, Some(bills), None, "others");
    assert_eq!(w.app.desk.front(), View::Thing(bills));
    w.app.desk.go(View::Thing(shop));
    w.nova_does(Deed::Close, None, None, "others");
    // The last one: I stand in a new chat, and the talk with Nova still lies there.
    let last = w.nova_does(Deed::Close, Some(shop), None, "");
    assert_eq!(last, (true, "Done. In front: New tab. Tabs: New tab.".into()));
    assert_eq!((w.app.desk.over(), w.app.desk.nova()), (Over::Nothing, Some(nova)));
    // What lies over all goes first, as with the key.
    w.nova_does(Deed::Show, None, None, "settings");
    w.nova_does(Deed::Close, None, None, "");
    assert_eq!(w.app.desk.over(), Over::Nothing);
    w.nova_does(Deed::Tab, None, None, "usage");
    assert_eq!(w.app.desk.front(), View::Usage);
}

/// An agent works on the page that I let Nova close. In a tab of its own only my sight of it goes and the agent works on;
/// where it stood at its talk the page itself goes, as with the key, and the talk stays and works.
#[test]
fn nova_closes_a_page_that_an_agent_has() {
    let mut w = World::new(1);
    let talk = w.thread(0, "Book it");
    let space = w.all[0].spaces()[0];
    let [page, second] = ["site", "shop"].map(|it| w.page_of(Profile::Agents, space, it, Some(talk)));
    w.all[0].change(talk, |t| t.mark = Mark::Working { work: Work::Think });
    w.rest();
    let known = |w: &World| {
        let mut all: Vec<_> = w.app.desk.pages_at_work().collect();
        all.sort_unstable();
        all
    };
    w.nova_does(Deed::Tab, Some(page), None, "");
    w.nova_does(Deed::Close, Some(page), None, "");
    assert_eq!((w.tabs().concat(), known(&w)), (vec!["Book it"], vec![page, second]));
    assert_eq!((w.panes().len(), w.app.desk.carrier(second)), (2, Some(talk)));
    w.nova_does(Deed::Close, Some(second), None, "");
    assert_eq!((w.panes().len(), known(&w)), (1, vec![page]));
    assert!(w.app.desk.paper(talk).works, "its agent hears that the page is gone, and goes on");
}

/// "Rename that", "put it in Money", "im done with it": the same acts as in the menu of its line.
#[test]
fn nova_does_with_my_sessions_what_i_would_do() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    let (one, two) = (w.thread(0, "Invoices"), w.thread(0, "Letters"));
    let blog = w.all[0].space("Blog");
    w.rest();
    w.nova_does(Deed::Rename, Some(one), None, "Bills");
    w.nova_does(Deed::Pin, Some(one), None, "");
    w.nova_does(Deed::Group, Some(one), None, "Money");
    w.nova_does(Deed::Group, Some(two), None, "money");
    w.nova_does(Deed::Project, Some(one), Some(ThingId(blog.0)), "blog");
    let its = |w: &World, id: ThingId| {
        let it = w.all[0].things().into_iter().find(|it| it.id == id).unwrap();
        (it.name, it.pinned, it.group, it.workspace == blog, it.settled)
    };
    let money = Some("Money".to_owned());
    assert_eq!(its(&w, one), ("Bills".into(), true, money.clone(), true, false));
    assert_eq!(its(&w, two).2, money, "the same group, however it is written");
    w.nova_does(Deed::Unpin, Some(one), None, "");
    w.nova_does(Deed::Group, Some(one), None, "");
    w.nova_does(Deed::Settle, Some(one), None, "");
    assert_eq!(its(&w, one), ("Bills".into(), false, None, true, true));
    assert_eq!(w.tabs()[0], ["Letters"]);
    w.nova_does(Deed::Back, Some(one), None, "");
    assert!(!its(&w, one).4);
    assert_eq!(w.nova_does(Deed::Stop, Some(one), None, ""), (false, "Nothing runs there.".into()));
    assert_eq!(w.nova_does(Deed::Rename, Some(one), None, ""), (false, "This needs `to`.".into()));
    assert!(w.nova_does(Deed::Pin, None, None, "").1.starts_with("Say in `what`"));
    assert!(w.nova_does(Deed::Settle, Some(nova), None, "").1.starts_with("This is Nova itself."));
}

/// "Let it use codex", "with more thought": by the names that people use, and it counts over what I had chosen there.
#[test]
fn nova_gives_a_thread_the_model_that_i_mean() {
    let mut w = World::new(1);
    w.all[0].agents = agents();
    w.app.die();
    let shop = w.thread(0, "Shop");
    w.app.desk.choose_model(shop);
    w.app.desk.take_model(1);
    let mut is = |words: &str| {
        let (ok, said) = w.nova_does(Deed::Model, Some(shop), None, words);
        let pick = w.app.desk.pick_of(shop).unwrap();
        let its = w.all[0].things().into_iter().find(|it| it.id == shop).unwrap();
        assert!(!ok || its.kind == Kind::Thread { pick: Some(pick.clone()) }, "also for who else writes there");
        (ok, pick.model.unwrap_or_default(), pick.effort.unwrap_or_default(), said)
    };
    let all = ["opus high", "low", "sonnet", "codex", "astra mini", "high", "6", "gemini"].map(&mut is);
    let short: Vec<_> = all.iter().map(|it| (it.0, &*it.1, &*it.2)).collect();
    let (opus, luna) = ("claude-opus-5-6", "gpt-6-luna");
    let codex = [(true, luna, "low"), (true, "gpt-6-astra-mini", "low"), (true, "gpt-6-astra-mini", "high")];
    assert_eq!(short[..3], [(true, opus, "high"), (true, opus, "low"), (true, "sonnet", "low")]);
    assert_eq!(short[3..6], codex);
    assert_eq!(short[6..], [(true, luna, "high"), (false, luna, "high")], "one of the program that answers there");
    assert!(all[7].3.starts_with("There is no such model. There are: Opus 5.6, "), "{}", all[7].3);
    assert!(!all[6].3.contains("next message"));
    // In the middle of its work: what it is at goes on as it was, and Nova hears so.
    w.all[0].change(shop, |t| t.mark = Mark::Working { work: Work::Think });
    w.rest();
    let said = w.nova_does(Deed::Model, Some(shop), None, "opus");
    assert!(said.0 && said.1.ends_with("The new one counts from the next message on: say so."), "{}", said.1);
}

#[test]
fn a_page_an_agent_opens_lands_beside_its_thread() {
    let mut w = World::new(1);
    let (a, space) = (w.thread(0, "a"), w.all[0].spaces()[0]);
    let first = w.page(space, "one.example", Some(a));
    // The side begins with 46 of 100, as the owner said on 25 December. Before it was wider than the talk.
    let half = |page| vec![(View::Thing(a), [0, 0, 54, 100]), (View::Thing(page), [54, 0, 46, 100])];
    assert_eq!((w.panes(), w.app.desk.front()), (half(first), View::Thing(a)));
    // The next one is a tab in the same pane, behind the one that the person looks at: what an agent opens by itself pushes
    // nothing aside (27 December). Before it came in front.
    let second = w.page(space, "two.example", Some(a));
    assert_eq!((w.panes(), w.app.desk.front(), w.names()), (half(first), View::Thing(a), vec![]));
    // Not in front of what I am in, and nothing comes in front when I am in another tab.
    w.app.desk.go(View::Thing(second));
    let third = w.page(space, "three.example", Some(a));
    assert_eq!((w.panes(), w.app.desk.front()), (half(second), View::Thing(second)));
    assert_eq!(w.tools(), vec![[first, second, third].map(View::Thing).to_vec()]);
    w.app.desk.new_tab(Strip::Agent);
    let front = w.app.desk.front();
    w.page(space, "four.example", Some(a));
    assert_eq!(w.app.desk.front(), front);
    // A window that sees all of this for the first time does not open every page there ever was.
    w.app.desk.go(View::Thing(third));
    w.app.desk.go(View::Thing(a));
    w.act();
    w.app.flush();
    let count = w.panes().len();
    w.app.disk.retain(|name, _| !name.starts_with("host-"));
    w.app.die();
    w.rest();
    assert_eq!(w.panes().len(), count);
}

fn agents() -> Vec<AgentInfo> {
    let efforts = |n: usize| ["low", "medium", "high", "xhigh", "max"][..n].iter().map(|e| (*e).into()).collect();
    let model = |id: &str, label: &str, n| ModelInfo {
        id: id.into(),
        label: label.into(),
        efforts: efforts(n),
        usual: None,
        is: None,
    };
    let agent = |name: &str, label: &str, models| AgentInfo {
        name: name.into(),
        label: label.into(),
        // Without one it would not be on this computer, and nobody could choose its models.
        version: Some("1".into()),
        signed_in: Some(true),
        models,
        can: Can { ends_helper: name == "claude", signs_out: ["claude", "codex"].contains(&name), ..Can::default() },
        says_who: false,
        sign_in: String::new(),
        ..AgentInfo::default()
    };
    let claude = [
        model("claude-opus-5-6", "Opus 5.6", 5),
        model("claude-opus-5-5", "Opus 5.5", 5),
        model("sonnet", "Sonnet 5.5", 5),
        model("claude-fable-5-1", "Fable 5.1", 5),
        model("claude-haiku-5-5-20261001", "Haiku", 0),
    ];
    let codex = [
        model("gpt-6-luna", "Luna 6", 4),
        model("gpt-6.1-sol", "Sol 6.1", 4),
        model("gpt-6-astra", "Astra 6", 4),
        model("gpt-6-astra-mini", "Astra 6 mini", 4),
    ];
    vec![agent("claude", "Claude Code", claude.into()), agent("codex", "Codex", codex.into())]
}

#[test]
fn a_new_thread_starts_with_what_the_program_puts_first() {
    let mut w = World::new(1);
    let offer = |id: &str, label: &str| ModelInfo {
        id: id.into(),
        label: label.into(),
        efforts: vec![],
        usual: None,
        is: None,
    };
    let mut claude = agents().remove(0);
    // As on the day after a new one came: a small old one follows it.
    claude.models = vec![offer("opus", "Opus 9"), offer("haiku", "Haiku 5.5"), offer("old", "Opus 5.5")];
    w.all[0].agents = vec![claude];
    w.app.die();
    let t = w.thread(0, "a");
    assert_eq!(w.app.desk.pick_of(t).unwrap().model.as_deref(), Some("opus"));
}

#[test]
fn a_new_thread_starts_with_an_agent_that_can_answer_and_not_with_the_first_of_the_list() {
    let mut w = World::new(1);
    let mut all = agents();
    // The first is not on this computer: nobody can say whether it is signed in, and it names no models.
    (all[0].version, all[0].signed_in, all[0].models) = (None, None, vec![]);
    let mut out = all[1].clone();
    (out.name, out.signed_in) = ("out".into(), Some(false));
    all.insert(1, out);
    w.all[0].agents = all.clone();
    w.app.die();
    let t = w.thread(0, "a");
    assert_eq!(w.app.desk.pick_of(t).unwrap().agent, "codex");
    // Nobody is ready: then one that is here and only has to sign in.
    all.pop();
    w.all[0].agents = all;
    w.app.die();
    w.rest();
    assert_eq!(w.app.desk.pick_of(t).unwrap().agent, "out");
}

/// A command of a vendor runs where the person sits, so for another computer there is only what is wrong.
#[test]
fn an_agent_of_another_computer_that_cannot_answer_is_named_with_its_place() {
    let mut w = World::new(1);
    let mut all = agents();
    all[0].version = None;
    w.all[0].agents = all.clone();
    w.app.die();
    let t = w.thread(0, "a");
    assert_eq!((w.app.desk.wrong(t), w.app.desk.nobody(t), w.app.desk.ready(t)), (None, false, None));
    all[1].signed_in = Some(false);
    w.all[0].agents = all;
    w.app.die();
    w.rest();
    let wrong = w.app.desk.wrong(t).unwrap();
    let place = w.app.desk.paper(t).computer.unwrap_or("that computer").to_owned();
    assert_eq!(wrong.says, format!("Codex isn't signed in on {place}"));
    assert_eq!((wrong.press, wrong.next), ("Choose another", None));
    assert!(w.app.desk.nobody(t) && w.app.desk.could(t).is_none());
}

#[test]
fn choosing_a_model_works_as_drawn() {
    let mut w = World::new(1);
    w.all[0].agents = agents();
    w.app.die();
    let t = w.thread(0, "a");
    w.app.desk.typed(t, "stays");
    w.app.desk.choose_model(t);
    let names = |w: &World, ids: &[usize]| {
        let c = w.app.desk.choosing().unwrap();
        ids.iter().map(|i| c.all[*i].name.clone()).collect::<Vec<_>>()
    };
    let c = w.app.desk.choosing().unwrap().clone();
    // Each program's own order. It was strongest first until a new model ended below an old one.
    let all = ["Opus 5.6", "Sonnet 5.5", "Fable 5.1", "Haiku", "Luna 6", "Sol 6.1", "Astra 6", "Astra 6 mini"];
    assert_eq!(names(&w, &c.shown()), all);
    let line = *c.rows().iter().find(|row| matches!(row, InList::More(_))).unwrap();
    let InList::More(group) = line else { panic!() };
    assert_eq!((c.head(group), c.more(group).as_str()), ("Claude Code", "Show 1 more"));
    w.app.desk.unfold_models(group);
    let c = w.app.desk.choosing().unwrap().clone();
    assert_eq!(names(&w, &c.shown())[4], "Opus 5.5", "under its line");

    // Type, by name and by program; the first one lights up, down goes round, Enter picks and closes.
    w.app.desk.find_model("codex 6");
    let c = w.app.desk.choosing().unwrap();
    assert_eq!((names(&w, &c.shown()).len(), c.lit), (4, Some(5)));
    assert!(!w.app.desk.move_model(Move::Left), "left moves in the text while there is some");
    w.app.desk.move_model(Move::Up);
    w.app.desk.move_model(Move::Down);
    w.app.desk.move_model(Move::Down);
    w.app.desk.move_model(Move::Enter);
    assert!(w.app.desk.choosing().is_none());
    let paper =
        |w: &World| (w.app.desk.paper(t).model, w.app.desk.paper(t).effort, w.app.desk.paper(t).text.to_owned());
    assert_eq!(paper(&w).0, "Sol 6.1");

    // Effort follows while it is open, and stops at the last step of the model.
    w.app.desk.choose_model(t);
    (0..9).for_each(|_| assert!(w.app.desk.move_model(Move::Right)));
    assert_eq!(paper(&w), ("Sol 6.1".into(), "Extra".into(), "stays".into()));
    w.app.desk.move_model(Move::Enter);
    w.app.desk.send(t, None);
    w.rest();
    let Body::Said(first) = &w.all[0].file.items[&t][0].body else { panic!() };
    let pick = first.pick.as_ref().unwrap();
    assert_eq!(
        (&*pick.agent, pick.model.as_deref(), pick.effort.as_deref()),
        ("codex", Some("gpt-6.1-sol"), Some("xhigh"))
    );
    w.app.desk.typed(t, "next");
    w.app.desk.choose_model(t);
    w.app.desk.take_model(1);
    assert_eq!(paper(&w).1, "Extra");
    w.app.desk.take_model(4);
    assert_eq!((w.app.desk.choosing().unwrap().efforts().len(), paper(&w).1), (0, String::new()));
    w.app.desk.take_model(0);
    w.app.desk.send(t, None);
    w.rest();
    let Body::Said(said) = &w.all[0].file.items[&t][1].body else { panic!() };
    assert_eq!(said.pick.as_ref().unwrap().model.as_deref(), Some("claude-opus-5-6"));
}

/// Six programs with twenty models each, of which the fourth is signed out. Of the third there is a newer one, and it works.
fn six() -> Vec<AgentInfo> {
    let one = |(name, label): (&str, &str)| {
        let model = |n: usize| ModelInfo {
            id: format!("{name}-{n}"),
            label: format!("{} {n}", label.split(' ').next().unwrap()),
            efforts: vec!["low".into(), "high".into()],
            usual: None,
            is: None,
        };
        AgentInfo {
            name: name.into(),
            label: label.into(),
            version: Some("1.0.0".into()),
            signed_in: Some(name != "grok"),
            newer: if name == "antigravity" { "1.2.0".into() } else { String::new() },
            models: (1..=20).map(model).collect(),
            ..AgentInfo::default()
        }
    };
    [
        ("claude", "Claude Code"),
        ("codex", "Codex"),
        ("antigravity", "Antigravity"),
        ("grok", "Grok Build"),
        ("omp", "OMP"),
        ("devin", "Devin"),
    ]
    .map(one)
    .into()
}

#[test]
fn of_six_providers_each_is_one_line_and_only_one_is_open() {
    let mut w = World::new(1);
    w.all[0].agents = six();
    w.app.die();
    let t = w.thread(0, "a");
    let choose = |w: &mut World, name: &str| {
        w.app.desk.choose_model(t);
        let at = w.app.desk.choosing().unwrap().all.iter().position(|m| m.name == name).unwrap();
        w.app.desk.take_model(at);
        w.app.desk.close_models();
    };
    choose(&mut w, "Codex 3");
    w.app.desk.choose_model(t);
    // Each line as one reads it: a provider with what is in its way, or a model.
    let says = |w: &World| {
        let c = w.app.desk.choosing().unwrap();
        let line = |row| match row {
            InList::Provider(n) => Some(format!("{}: {}", c.providers[n].label, c.providers[n].says)),
            InList::Last(i) => Some(format!("last {}", c.title(i))),
            InList::Model(i) => Some(c.title(i).to_owned()),
            InList::More(group) => Some(c.more(group)),
            InList::Head(_) | InList::Unlisted => None,
            InList::Add | InList::Other(_) => None,
        };
        c.rows().into_iter().filter_map(line).collect::<Vec<_>>()
    };
    let lines = |w: &World| says(w).into_iter().filter(|it| it.contains(':')).collect::<Vec<_>>();
    let all = ["Claude Code: ", "Codex: ", "Antigravity: ", "OMP: ", "Devin: "];
    assert_eq!(lines(&w), all);
    let of = |w: &World, name: &str| says(w).iter().filter(|it| it.starts_with(name) && !it.contains(':')).count();
    assert!(of(&w, "Codex") > 0, "the one of the chosen model is open: {:?}", says(&w));
    assert_eq!(["Claude", "Antigravity", "Grok", "OMP", "Devin"].map(|it| of(&w, it)), [0; 5]);
    let words = says(&w).join(" ").to_lowercase();
    assert!(!words.contains("older") && !words.contains("outdated") && !words.contains("old "), "{words}");

    // By keys: up from the first of the last one to its line, which opens it, and the other is a line again.
    w.app.desk.move_model(Move::Up);
    let mut presses = 1;
    while w.app.desk.choosing().unwrap().at() != Some(InList::Provider(4)) {
        w.app.desk.move_model(Move::Up);
        presses += 1;
        assert!(presses < 40, "never at the last line");
    }
    w.app.desk.move_model(Move::Enter);
    assert!(of(&w, "Devin") > 0 && of(&w, "Codex") == 0, "{:?}", says(&w));
    // One that is signed out is none of them, and stands under the last line.
    let c = w.app.desk.choosing().unwrap();
    assert_eq!(c.others.iter().map(|it| &*it.label).collect::<Vec<_>>(), ["Grok Build"]);

    // The words look through all of them, by the model and by its provider.
    for (text, name, many) in [("omp 7", "OMP 7", 1), ("devin", "Devin", 20), ("20", "20", 1)] {
        w.app.desk.find_model(text);
        assert_eq!(of(&w, name), many, "{text}: {:?}", says(&w));
    }
}

/// In a short list no provider has a line of its own, and there nothing said why one is not in it.
#[test]
fn one_whose_models_did_not_load_says_so_in_a_short_list_and_in_a_long_one() {
    for (many, signed_in) in [(2, None), (20, None), (2, Some(true)), (20, Some(true))] {
        let says = if signed_in.is_none() { "has no models yet" } else { "couldn't load models" };
        let mut w = World::new(1);
        let mut all = six();
        all.retain(|it| it.name == "claude" || it.name == "codex");
        all.iter_mut().for_each(|it| it.models.truncate(many));
        let open = AgentInfo { name: "opencode".into(), label: "OpenCode".into(), ..all[0].clone() };
        let mine = Pick { agent: "opencode".into(), model: Some("own/one".into()), effort: None };
        all.push(AgentInfo { models: vec![], signed_in, catalog_failed: true, ..open });
        w.all[0].agents = all;
        w.app = App::here(1, 1);
        w.rest();
        let t = w.thread(0, "a");
        w.app.desk.choose_model(t);
        let c = w.app.desk.choosing().unwrap();
        let line = c.rows().into_iter().find_map(|it| if let InList::Provider(n) = it { Some(n) } else { None });
        assert_eq!(c.folds(), many == 20);
        let its = c.providers.iter().position(|it| it.agent == "opencode").unwrap();
        assert!(c.rows().contains(&InList::Provider(its)) && (c.folds() || line == Some(its)), "{many}");
        assert_eq!((&*c.providers[its].says, c.offers(its)), (says, 0));
        let presses = [&c.providers[its].does, &c.providers[its].also].map(|it| it.as_ref().map(|it| it.0));
        let sign_in = [Some("Sign in"), Some("Retry")];
        assert_eq!(presses, if signed_in.is_none() { sign_in } else { [Some("Retry"), None] });
        w.app.desk.find_model("opencode");
        let c = w.app.desk.choosing().unwrap();
        assert_eq!(c.rows(), [InList::Provider(its)], "{many}: what is looked for is that line, and no model");
        w.app.desk.close_models();
        // A chat that has a model of it keeps that, and the list does not say that it is gone.
        w.app.desk.pick(t, mine);
        w.app.desk.choose_model(t);
        assert_eq!(w.app.desk.choosing().unwrap().unlisted.as_ref().unwrap().says, says);
    }
}

/// "We should only show so many models. Maybe four. Just make it obvious." Forty of one provider stood there at once.
#[test]
fn decided_an_opened_provider_shows_four_models_and_then_show_more() {
    let mut w = World::new(1);
    let mut agents = six();
    agents[0].models.truncate(6);
    agents[5].models.truncate(5);
    w.all[0].agents = agents;
    w.app.die();
    let pick = |w: &mut World, t: ThingId, name: &str| {
        w.app.desk.choose_model(t);
        let at = w.app.desk.choosing().unwrap().all.iter().position(|m| m.name == name).unwrap();
        w.app.desk.take_model(at);
        w.app.desk.close_models();
    };
    // One that was used, and the one that is chosen now, both far down in the order of their provider.
    let before = w.thread(0, "before");
    let used = Pick { agent: "omp".into(), model: Some("omp-14".into()), effort: None };
    w.all[0].change(before, |it| it.kind = Kind::Thread { pick: Some(used) });
    w.rest();
    let t = w.thread(0, "a");
    pick(&mut w, t, "Codex 9");
    w.app.desk.choose_model(t);
    // The lines of the open one, from its own to the next.
    let lines = |w: &World, n: usize| {
        let c = w.app.desk.choosing().unwrap();
        let rows = c.rows().into_iter().skip_while(|it| *it != InList::Provider(n)).skip(1);
        rows.take_while(|it| !matches!(it, InList::Provider(_))).collect::<Vec<_>>()
    };
    let says = |w: &World, n: usize| {
        let c = w.app.desk.choosing().unwrap();
        let one = |it: &InList| match it {
            InList::Model(i) => c.title(*i).to_owned(),
            InList::More(group) => c.more(*group),
            other => format!("{other:?}"),
        };
        lines(w, n).iter().map(one).collect::<Vec<_>>()
    };
    let few = says(&w, 1);
    assert_eq!((few.len(), few[4].as_str()), (5, "Show 16 more"));
    assert!(few.contains(&"Codex 9".into()), "the chosen one is always among them: {few:?}");

    // Reached with the arrows and pressed with Enter. The first that comes stands where the line was, and has the keys.
    let line = lines(&w, 1)[4];
    let down_to = |w: &mut World, row: InList| {
        for _ in 0..60 {
            if w.app.desk.choosing().unwrap().at() == Some(row) {
                return;
            }
            w.app.desk.move_model(Move::Down);
        }
        panic!("the arrows never come to {row:?}");
    };
    down_to(&mut w, line);
    w.app.desk.move_model(Move::Enter);
    let all = says(&w, 1);
    assert_eq!((all.len(), all[20].as_str()), (21, "Show fewer"));
    assert_eq!(all[..4], few[..4], "what one saw stays where it is");
    assert_eq!(w.app.desk.choosing().unwrap().at(), Some(lines(&w, 1)[4]));
    let mut once = all.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), 21, "each once: {all:?}");
    // Another choice moves nothing while all of them are there.
    w.app.desk.take_model(w.app.desk.choosing().unwrap().shown().into_iter().last().unwrap());
    assert_eq!(says(&w, 1), all);
    down_to(&mut w, line);
    w.app.desk.move_model(Move::Enter);
    let again = says(&w, 1);
    let c = w.app.desk.choosing().unwrap();
    assert_eq!((again.len(), again[4].as_str()), (5, "Show 16 more"));
    assert!(again.contains(&c.title(c.chosen.unwrap()).to_owned()), "{again:?}");

    // What was used last is among the four of its provider.
    w.app.desk.open_provider(3);
    assert!(says(&w, 3).contains(&"OMP 14".into()), "{:?}", says(&w, 3));
    // A line for one alone would take its place.
    w.app.desk.open_provider(0);
    assert_eq!(says(&w, 0).last().unwrap(), "Show 2 more");
    w.app.desk.open_provider(4);
    let five = says(&w, 4).into_iter().filter(|it| it != "Add").collect::<Vec<_>>();
    assert_eq!((five.len(), five.iter().any(|it| it.starts_with("Show"))), (5, false));
    // The words look through all of them.
    w.app.desk.find_model("codex");
    let found = w.app.desk.choosing().unwrap().rows();
    assert_eq!(found.iter().filter(|it| matches!(it, InList::Model(_))).count(), 20);
    assert!(!found.iter().any(|it| matches!(it, InList::More(_))));
}

/// Two computers stood in one list, and one had to scroll past all of the first to the second. Whoever wants the models of
/// another one chooses that computer first.
#[test]
fn the_list_of_models_is_that_of_one_computer() {
    let mut w = two_catalogs();
    let t = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_model(t);
    let agents = |w: &World| {
        let c = w.app.desk.choosing().unwrap();
        let all: Vec<_> = c.providers.iter().map(|it| it.agent.clone()).collect();
        assert!(c.all.iter().filter(|m| m.signed_in).all(|m| all.contains(&m.agent)), "{:?}", c.all);
        all
    };
    assert_eq!(agents(&w), ["claude"]);
    // It changes with the computer, also while it is open.
    w.app.desk.choose_computer(t, 1);
    assert_eq!(agents(&w), ["codex"]);
    w.app.desk.close_models();
    // A session that has begun is where it is.
    let old = w.thread(0, "a");
    w.app.desk.choose_model(old);
    assert_eq!(agents(&w), ["claude"]);
}

#[test]
fn a_model_that_its_maker_retires_says_the_day_and_then_offers_the_one_that_comes() {
    const DAY: Ms = 24 * 3_600_000;
    let mut w = World::new(1);
    let day = w.app.now.div_euclid(DAY) + 3;
    let mut all = agents();
    all[1].retires = vec![Retires {
        model: "gpt-6-luna".into(),
        label: "Luna 6".into(),
        at: day * DAY + DAY / 2,
        then: "gpt-6.1-sol".into(),
    }];
    w.all[0].agents = all;
    w.app.die();
    let t = w.thread(0, "a");
    w.app.desk.choose_model(t);
    let says = |w: &World| {
        let c = w.app.desk.choosing().unwrap();
        c.all.iter().filter(|m| !m.retires.is_empty()).map(|m| (m.name.clone(), m.retires.clone())).collect::<Vec<_>>()
    };
    let one = says(&w);
    assert_eq!(one.len(), 1, "{one:?}");
    assert!(
        one[0].0 == "Luna 6" && one[0].1.starts_with("retires ") && one[0].1.ends_with(", then Sol 6.1"),
        "{one:?}"
    );
    let at = w.app.desk.choosing().unwrap().all.iter().position(|m| m.name == "Luna 6").unwrap();
    w.app.desk.take_model(at);
    w.app.desk.take_effort(3);
    w.app.desk.close_models();
    assert_eq!(w.app.desk.retired(t), None, "it still answers");

    // That day comes, and its maker lists it no more.
    w.all[0].agents[1].models.remove(0);
    w.app.now += 4 * DAY;
    w.app.desk.look_again();
    w.rest();
    let (says, next, pick) = w.app.desk.retired(t).unwrap();
    assert!(says.starts_with("Luna 6 retired on "), "{says}");
    assert_eq!(w.app.desk.paper(t).model, "Luna 6", "not by its number");
    assert_eq!((next.as_str(), pick.effort.as_deref()), ("Sol 6.1", Some("xhigh")));
    w.app.desk.pick(t, pick);
    assert_eq!((w.app.desk.paper(t).model.as_str(), w.app.desk.retired(t)), ("Sol 6.1", None));
}

/// A message can be sent before the list of models is there. Then nobody chose one, and the box said "Claude Code" for good.
#[test]
fn where_nobody_chose_a_model_the_one_that_answers_is_named_and_marked() {
    let mut w = World::new(1);
    w.app.die();
    let t = w.thread(0, "a");
    let nobody = |agent: &str| Pick { agent: agent.into(), model: None, effort: None };
    let says = |w: &World| (w.app.desk.paper(t).model, w.app.desk.paper(t).effort);
    let real = |w: &mut World, agent: &str, model: &str| {
        w.all[0].change(t, |it| it.answers = Some(Pick { model: Some(model.into()), ..nobody(agent) }));
        w.rest();
    };
    w.all[0].change(t, |it| it.kind = Kind::Thread { pick: Some(nobody("claude")) });
    real(&mut w, "claude", "claude-sonnet-5-6[1m]");
    assert_eq!(says(&w).0, "Sonnet 5.6", "short also before the list came");
    w.all[0].agents = agents();
    w.app.die();
    w.rest();
    // The list has a Sonnet 5.5, and that is another one.
    assert_eq!(says(&w).0, "Sonnet 5.6");
    let marked = |w: &mut World| {
        w.app.desk.choose_model(t);
        let it = w.app.desk.choosing().unwrap();
        it.chosen.map(|i| it.all[i].name.clone())
    };
    assert_eq!(marked(&mut w), None);
    w.app.desk.close_models();
    for (id, name) in
        [("claude-opus-5-6", "Opus 5.6"), ("claude-haiku-5-5", "Haiku"), ("claude-sonnet-5-5-20260929", "Sonnet 5.5")]
    {
        real(&mut w, "claude", id);
        assert_eq!((says(&w).0.as_str(), marked(&mut w).as_deref()), (name, Some(name)), "{id}");
        w.app.desk.close_models();
    }
    // How hard it thinks can be turned at once, and that chooses this model.
    w.app.desk.choose_model(t);
    w.app.desk.take_effort(1);
    assert_eq!(says(&w), ("Sonnet 5.5".into(), "Medium".into()));
    assert_eq!(w.app.desk.pick_of(t).unwrap().model.as_deref(), Some("sonnet"));
    w.app.desk.close_models();

    // What the person chose for the next message counts, and what another program said is nothing about this one.
    w.app.desk.choose_model(t);
    w.app.desk.take_model(0);
    w.app.desk.close_models();
    assert_eq!(says(&w).0, "Opus 5.6");
    let other = w.thread(0, "b");
    w.all[0].change(other, |it| {
        it.kind = Kind::Thread { pick: Some(nobody("codex")) };
        it.answers = Some(Pick { model: Some("claude-opus-5-6".into()), ..nobody("claude") });
    });
    w.rest();
    assert_eq!(w.app.desk.paper(other).model, "Codex");
}

/// Whole it took the room of all other columns, and its end was cut.
#[test]
fn a_bare_address_in_a_table_reads_as_its_site_and_the_first_part() {
    let row = |cell: &str| format!("| Link |\n|---|\n| {cell} |\n");
    let long = "https://www.x.com/some_one/status/20057?s=20";
    let short = format!(r"[x.com/some\_one]({long})");
    for (written, reads) in [
        (long.to_owned(), short.clone()),
        (format!("<{long}>"), short.clone()),
        (format!("[{long}]({long})"), short.clone()),
        (format!("See {long}, or {long}."), format!("See {short}, or {short}.")),
        ("https://a.example.com/".into(), "[a.example.com](https://a.example.com/)".into()),
        ("http://localhost:5173/shop".into(), "[localhost:5173/shop](http://localhost:5173/shop)".into()),
    ] {
        assert_eq!(words::short_links(&row(&written)), row(&reads));
    }
    // It has a name, is code, or ends in something that belongs to it.
    let stays = [
        format!("[here]({long})"),
        format!("[at {long}]({long})"),
        format!("`{long}`"),
        "https://a.example.com/b_(c)".into(),
    ];
    for it in stays {
        assert_eq!(words::short_links(&row(&it)), row(&it));
    }
    assert_eq!(words::short_links(long), long, "only in a table");
    let code = format!("```\n| {long} |\n```\n");
    assert_eq!(words::short_links(&code), code);
    // Its sign needs room, too.
    let of = |cell: &str| words::columns(&row(cell))[0][0][0];
    assert_eq!(of("[abcdef](https://a.example.com)"), of("abcdef") + 3);
}

/// The columns of a table are as wide as its words, by whole rows and by a part of one, and none ever gets narrower.
#[test]
fn a_column_only_gets_wider() {
    let text = "| Name | |\n|:--|--:|\n| **Rye** | 4 |\n| Pumpernickel | 1234567 |\n| Oat | 5 |\n\n```\n| no | table |\n```\n| One |\n|---|";
    assert_eq!(words::columns(text), [vec![[13, 16], [7, 8]], vec![[4, 5]]]);
    assert_eq!(words::columns("| a\\|b | c |\n|---|---|")[0].len(), 2, "one that is written is no end of a cell");
    let mut was = vec![[0, 0]; 2];
    for end in 11..text.len() {
        let now = words::columns(&text[..end]).swap_remove(0);
        assert!(
            now.iter().zip(&was).all(|(now, was)| now[0] >= was[0] && now[1] >= was[1]),
            "from {was:?} to {now:?} after {:?}",
            &text[..end]
        );
        was = now;
    }
}

/// Letter by letter, as an agent writes it.
#[test]
fn an_answer_on_its_way_shows_no_bare_marks() {
    let shown = |text: &str| {
        let (from, tail) = words::on_its_way(text);
        format!("{}{tail}", &text[..from]).trim_end().to_owned()
    };
    for (text, looks) in [
        ("It is **kept in one pla", "It is **kept in one pla**"),
        ("It is **", "It is"),
        ("It is **kept*", "It is **kept**"),
        ("It is **kept** and", "It is **kept** and"),
        ("a *soft `co", "a *soft*"),
        ("2 * 3 and a_b", "2 * 3 and a_b"),
        // A name comes as a whole: half of one was a link to a commit for a moment. What is as long as a line does not wait.
        ("in `src/li", "in"),
        ("in `src/lib.rs`", "in `src/lib.rs`"),
        ("Two:\n- **`src/li", "Two:"),
        (
            "in `a command that goes on for longer than one looks at an empty place",
            "in `a command that goes on for longer than one looks at an empty place`",
        ),
        ("in `", "in"),
        ("see [the no", "see [the no](#)"),
        ("see [the notes](/tmp/no", "see [the notes](#)"),
        ("see **[the notes](/tmp/no", "see **[the notes](#)**"),
        ("see [the notes](/tmp/n.md) now", "see [the notes](/tmp/n.md) now"),
        // A formula comes as a whole. Prices and names of the shell are none.
        ("So $$\\sum_{i=1", "So"),
        ("So $", "So"),
        ("It is $x_i", "It is"),
        ("It is \\(x_i", "It is"),
        ("It is \\", "It is"),
        ("Both:\n\n$$\n\\sum_{i=1}^{n}\n+ p_i", "Both:"),
        ("Both:\n\n\\[\nx = 1", "Both:"),
        ("So $$x_i * p_i$$ and *th", "So $$x_i * p_i$$ and *th*"),
        ("It is $x_i$ and", "It is $x_i$ and"),
        ("It costs $5 and", "It costs $5 and"),
        ("With $HOME is se", "With $HOME is se"),
        ("Two:\n-", "Two:"),
        ("Two:\n\n- **one** is\n- **tw", "Two:\n\n- **one** is\n- **tw**"),
        // A star that begins a line is the point of a list only before a space.
        ("Two:\n- *", "Two:"),
        ("Two:\n- *tw", "Two:\n- *tw*"),
        ("Two:\n* *tw", "Two:\n* *tw*"),
        ("*Not ye", "*Not ye*"),
        ("Two:\n* tw", "Two:\n* tw"),
        ("Two:\n1", "Two:"),
        ("Title\n--", "Title"),
        ("| a | b |", ""),
        ("So:\n\n| a | b |\n|--:|", "So:"),
        // Its first row says on which side the columns stand.
        ("So:\n\n| a | b |\n|--|--|\n| x | 4", "So:"),
        ("| a | b |\n|--|--|\n| x | 4 |\n| y", "| a | b |\n|--|--|\n| x | 4 |\n| y"),
        // A star before a guess is over where its cell is, and closes nothing further on.
        ("| a | b |\n|--|--|\n| x | 4 |\n| *y | 5", "| a | b |\n|--|--|\n| x | 4 |\n| *y | 5"),
        ("So:\n\n``", "So:"),
        ("```\nlet a;\n``", "```\nlet a;"),
        ("```\nlet a;\n```", "```\nlet a;\n```"),
        ("```\nlet a;\n```\n\n", "```\nlet a;\n```"),
        ("So:\n\n```rust\nlet a = **b", "So:\n\n```rust\nlet a = **b"),
        // What it is written in says the whole line, and what a drawing is its first word.
        ("So:\n\n```ru", "So:"),
        ("So:\n\n```mermaid\nxych", "So:"),
        ("So:\n\n```mermaid\nxychart-beta\nbar", "So:\n\n```mermaid\nxychart-beta\nbar"),
        ("So:\n\n:::ca", "So:"),
        (":::cards\n:::card Fly\n- **Price** 7\n::", ":::cards\n:::card Fly\n- **Price** 7"),
        ("caf\u{e9} **\u{fc}ber", "caf\u{e9} **\u{fc}ber**"),
        // Bold from end to end it is a heading, and it comes as a whole once one knows.
        ("Good.\n\n**Still op", "Good."),
        ("Good.\n\n**Still open**\n", "Good."),
        ("Good.\n\n**Still open**\n\n", "Good.\n\n**Still open**"),
        ("**Still open**\n- T", "**Still open**\n- T"),
        ("Good.\n\n**Checks:** a", "Good.\n\n**Checks:** a"),
        ("Good.\n\n**Checks:** `npm te", "Good."),
        (
            "**Do not put it on the net before somebody has looked at how it is paid, by whom and",
            "**Do not put it on the net before somebody has looked at how it is paid, by whom and**",
        ),
    ] {
        assert_eq!(shown(text), looks, "of {text:?}");
    }
    // What it thinks has one size, so nobody waits for the end of its heading.
    let thinks = |text| words::on_its_way_with(text, false).1.into_owned();
    assert_eq!(thinks("**Asking on"), "**Asking on**");
    assert_eq!(thinks("**"), "");
    // Every beginning of a real one can be shown, and only its last thought is another one than before.
    let all = "First **bold** thing.\n\nThen a list:\n\n1. `one` [a](b.rs)\n2. *two* \u{1f600}\n\n```sh\nls **\n```\n\n| a | b |\n|---|---|\n| 1 | **2** |\n\nEnd.";
    let mut before = 0;
    for (end, _) in all.char_indices() {
        let (from, tail) = words::on_its_way(&all[..end]);
        assert!(from >= before, "a thought that was over goes on");
        before = from;
        let code = tail.matches("```").count() % 2 == 1;
        assert!(code || tail.contains("```") || tail.matches("**").count() % 2 == 0, "{tail}");
    }
    assert_eq!(words::on_its_way(all).1, "End.");
    // Cards are one thing, also with empty lines between them.
    assert_eq!(words::on_its_way("So:\n\n:::cards\n:::card Fly\n\nFast\n:::\n\n:::card Render").0, 5);
    assert_eq!(words::on_its_way("So:\n\n:::cards\n:::card Fly\n:::\n:::\n\nEnd.").1, "End.");
}

/// Agents write code under a step without moving it in. That ends the list, so what follows is a thought of its own: else all
/// the steps before it were read again with each word.
#[test]
fn code_that_ends_a_list_is_over() {
    let last = |text: &'static str| &text[words::on_its_way(text).0..];
    for (text, looks) in [
        ("1. a\n```sh\nls\n```\n2. b", "2. b"),
        ("1. a\n```sh\nls\n```\n\n2. b", "2. b"),
        ("- a\n```\nls\n```\n- b", "- b"),
        // Three are not enough for a number with two digits.
        ("10. a\n   ```\n   ls\n   ```\n11. b", "11. b"),
        ("So:\n```\nls\n```\nThen", "Then"),
        // This code belongs to its step, and the list goes on.
        ("1. a\n   ```sh\n   ls\n   ```\n2. b", "1. a\n   ```sh\n   ls\n   ```\n2. b"),
        ("- a\n\n  ```\n  ls\n  ```\n- b", "- a\n\n  ```\n  ls\n  ```\n- b"),
        // It is not over yet.
        ("1. a\n```sh\nls\n\n2. b", "1. a\n```sh\nls\n\n2. b"),
        (":::cards\n:::card Fly\n```\nls\n```\nGo", ":::cards\n:::card Fly\n```\nls\n```\nGo"),
    ] {
        assert_eq!(last(text), looks, "of {text:?}");
    }
}

/// Its whole lines, and each block of it with an end. Its fence is not shown for a moment, and any other code is none.
#[test]
fn what_is_there_of_a_diagram_can_be_drawn() {
    let nested = "sequenceDiagram\n  loop Each day\n    A->>B: bread\n    alt gone\n";
    let class = "classDiagram\n  class Shop {\n    +sell()\n";
    for (shown, waits, drawn) in [
        ("```mer".to_owned(), "", Some("")),
        ("```mer".into(), "maid\nflowchart TD\n  A", Some("flowchart TD\n")),
        ("```rust\nlet".into(), " a;\n", None),
        ("```r".into(), "", None),
        ("```mermaid\nflowchart TD\n  A --> B\n```\n\nSo".into(), "", None),
        ("```mermaid\nflowchart TD\n".into(), "  A --> B\n```\n\nSo", Some("flowchart TD\n  A --> B\n")),
        (format!("```mermaid\n{nested}      B-"), "", Some(&format!("{nested}end\nend\n"))),
        (format!("```mermaid\n{nested}    end\n"), "", Some(&format!("{nested}    end\nend\n"))),
        (format!("```mermaid\n{class}"), "", Some(&format!("{class}}}\n"))),
        (
            "```mermaid\nstateDiagram-v2\n  note right of Done\n    It rests\n".into(),
            "",
            Some("stateDiagram-v2\n  note right of Done\n    It rests\nend note\n"),
        ),
    ] {
        assert_eq!(
            words::drawing(&format!("So:\n\n{shown}"), waits),
            drawn.map(|it| (5, it.to_owned())),
            "of {shown:?} and {waits:?}"
        );
    }
}

/// A file has its name in a sentence, and one that many files are called has the folder too.
#[test]
fn a_file_is_called_by_its_name_in_a_sentence() {
    let of = |path: &'static str| &path[words::name_in(path)..];
    let all = [
        ("docs/plans/hours.md", "hours.md"),
        ("src/pay.ts:41", "pay.ts:41"),
        ("C:\\shop\\pay.ts", "pay.ts"),
        ("pay.ts", "pay.ts"),
        ("window/src/talk/mod.rs:12", "talk/mod.rs:12"),
        ("src/index.ts", "src/index.ts"),
        ("README.md", "README.md"),
    ];
    for (path, name) in all {
        assert_eq!(of(path), name);
    }
}

#[test]
fn a_codex_file_citation_waits_for_the_whole_link_and_preserves_the_sentence() {
    let mark = r#":codex-file-citation{path="/work/May total.xlsx" artifact_kind="workbook" purpose="output"}"#;
    for (at, _) in mark.char_indices() {
        let part = format!("See {}", &mark[..at]);
        assert_eq!(words::citations(&part, true), "See ", "cut at {at}");
    }
    let win = r#":codex-file-citation{purpose="output" path="C:\work\résumé (2).md"}"#;
    let both = format!("See {mark}, then {win}.\n\n## Next");
    let says =
        "See [May total.xlsx](/work/May%20total.xlsx), then [résumé (2).md](/C:/work/résumé%20%282%29.md).\n\n## Next";
    for live in [false, true] {
        assert_eq!(words::citations(&both, live), says);
    }
    let example = format!("`{mark}`\n\n```md\n{mark}\n```\n\n~~~\n{win}\n~~~");
    assert_eq!(words::citations(&example, false), example);
    for original in [
        ":codex-file-citation{path=\"notes.md\"",
        ":codex-file-citation{purpose=\"output\"}",
        ":codex-file-citation{path=\"https://a.test/file.xlsx\"}",
    ] {
        assert_eq!(words::citations(original, false), original);
    }
}

#[test]
fn a_link_to_a_file_on_windows_is_one() {
    let path = r"C:\Users\me\AppData\Local\Temp\.tmp0\shop(2)\src\long.ts:300";
    let leads = format!("file:///{}", path.replace('\\', "/"));
    let said = |path: &str| format!("See [it]({path}), `a\\.b` and [more](https://a.b/c\\.d)");
    for written in [path, &path.replace('\\', r"\\"), &path.replace('\\', "/")] {
        assert_eq!(words::drives(&said(written)), said(&leads));
        assert_eq!(words::drives(&format!("[it](<{written}>)")), format!("[it](<{leads}>)"));
    }
    assert_eq!(words::file_link(&leads), (path[..path.len() - 4].replace('\\', "/"), Some(300)));
    assert!(words::is_file(&leads) && !words::is_file("https://a.b/c.ts"));
    let code = format!("`{0}`\n```\n{0}\n```", said(path).replace('`', ""));
    assert_eq!(words::drives(&code), code, "an example is left as it is");
    // One that is never closed reaches over the next one.
    for open in ["[a](C:/x.rs,[b](C:/y.rs)", "[a](<C:/x.rs [b](C:/y.rs) [c](C:/z.rs)"] {
        assert_eq!(words::drives(open).replace("file:///", ""), open);
    }
    // Letter by letter nothing changes that stood before the link: it is none yet until its end is there.
    let all = said(path);
    let mut last = String::new();
    for (end, _) in all.char_indices() {
        let now = words::drives(&all[..end]).into_owned();
        assert!(now.starts_with(last.split("](").next().unwrap()) && now.len() >= last.len(), "{last}\n{now}");
        last = now;
    }
}

/// Six letters say nothing to a person. Where an agent names one of its helpers so, its name stands there and leads to it.
#[test]
fn a_helper_is_named_by_its_name_and_not_by_its_letters() {
    let who = |id: &str| match id {
        "d26ac5" => Some(("Schema".to_owned(), 3)),
        "0b1c2d" => Some(("a_b [x]".to_owned(), 0)),
        _ => None,
    };
    let is = "[Schema](nova:d26ac5?3)";
    for (written, reads) in [
        ("Started d26ac5.", format!("Started {is}.")),
        ("d26ac5 and `d26ac5`, (d26ac5)", format!("{is} and {is}, ({is})")),
        ("**d26ac5**: done", format!("**{is}**: done")),
        ("Schema (d26ac5) and Schema (`d26ac5`) are one", format!("{is} and {is} are one")),
        ("[d26ac5](nova:d26ac5) or [it](nova:d26ac5)", format!("{is} or [it](nova:d26ac5?3)")),
        ("| 0b1c2d |", "| [a\\_b \\[x\\]](nova:0b1c2d?0) |".into()),
    ] {
        assert_eq!(words::helpers_by_name(written, who), reads);
    }
    for same in [
        "abcdef",
        "d26ac",
        "d26ac5f",
        "xd26ac5",
        "d26ac5-x",
        "#d26ac5",
        "https://a.b/d26ac5",
        "`git show d26ac5`",
        "```\nd26ac5\n```",
        "`[it](nova:d26ac5)`",
        "Grüße, d26ac5é",
    ] {
        assert_eq!(words::helpers_by_name(same, who), same);
    }
}

/// The button in the box turns with the first letter and with the last one that goes.
#[test]
fn a_box_is_another_one_once_there_are_words_in_it() {
    let mut w = World::new(1);
    let t = w.thread(0, "a");
    w.act();
    let mut turns = |text: &str| {
        w.app.desk.typed(t, text);
        w.app.desk.take().iter().filter(|out| matches!(out, Out::Show(Show::Box(it)) if *it == t)).count()
    };
    assert_eq!(["h", "he", "", ""].map(&mut turns), [1, 0, 1, 0]);
}

#[test]
fn a_favourite_stands_on_top_and_is_still_there_tomorrow() {
    let mut w = World::new(1);
    w.all[0].agents = agents();
    w.app.die();
    let t = w.thread(0, "a");
    w.app.desk.choose_model(t);
    let top = |w: &World| {
        let c = w.app.desk.choosing().unwrap();
        let rows = c.rows();
        let (InList::Head(group), InList::Model(i)) = (rows[0], rows[1]) else { panic!("{rows:?}") };
        (c.head(group).to_owned(), c.title(i).to_owned(), rows.iter().filter(|row| **row == rows[1]).count())
    };
    let sol = w.app.desk.choosing().unwrap().all.iter().position(|m| m.name == "Sol 6.1").unwrap();
    w.app.desk.star_model(sol);
    assert_eq!(top(&w), ("Favorites".into(), "Sol 6.1".into(), 1), "and only there");
    let World { app, all, .. } = &mut w;
    app.close_and_open(all);
    w.rest();
    w.app.desk.choose_model(t);
    assert_eq!(top(&w).1, "Sol 6.1");
    w.app.desk.star_model(sol);
    assert_eq!(top(&w).0, "Claude Code");
}

#[test]
fn every_question_is_answered_from_the_command_centre_also_of_a_thread_open_nowhere() {
    let mut w = World::new(2);
    let (mine, there) = (w.all[0].spaces()[0], w.all[1].spaces()[0]);
    let shown = w.thread(0, "Shown");
    let (first, far) = (w.all[0].thread(mine, "First"), w.all[1].thread(there, "Far"));
    let quiet = w.all[0].thread(mine, "Quiet");
    let id = w.asks(0, first, "The photos?");
    w.all[1].now = w.all[0].now;
    w.asks(1, far, "Which countries?");
    w.all[0].now = w.all[1].now;
    w.asks(0, shown, "And now?");
    w.rest();
    w.app.desk.go(View::Control);
    w.app.shows.clear();
    w.rest();
    // What waited longest is on top.
    let texts = |w: &World| -> Vec<(ThingId, Vec<String>)> {
        let asks = w.app.desk.needs().iter().filter_map(|n| if let Need::Asks(t) = n { Some(*t) } else { None });
        asks.map(|t| (t, w.app.desk.questions(t).iter().map(|q| q.text.to_owned()).collect())).collect()
    };
    let all = [(first, "The photos?"), (far, "Which countries?"), (shown, "And now?")];
    assert_eq!(texts(&w), all.map(|(t, text)| (t, vec![text.to_owned()])));
    assert_eq!((w.opens(quiet), w.app.desk.tabs().len()), (0, 1));
    // It goes on working after a question of its own, until that one is far above.
    for n in 0..9 {
        w.all[1].add(far, Body::Note(format!("Line {n}")));
    }
    w.all[1].page = 3;
    w.app.flush();
    w.app.die();
    w.rest();
    assert_eq!((texts(&w)[1].1.len(), w.rows(far).len()), (1, 3));
    // A second question in the same thread, while the person looks: they are told.
    w.asks(1, far, "And which first?");
    w.rest();
    assert_eq!((texts(&w)[1].1.len(), w.app.shows.contains(&Show::Control)), (2, true));

    w.app.desk.answer(first, id, Answer::Words("Keep the good ones".into()));
    w.act();
    // Gone at once, and the thread is let go when it is said: closed any sooner, nobody here would hear that it was answered.
    assert_eq!((texts(&w).len(), w.app.desk.questions(first).len(), w.closes(first)), (2, 0, 0));
    w.rest();
    // Once in each life of the window.
    assert_eq!((w.opens(first), w.closes(first), w.app.desk.front()), (2, 1, View::Control));
    let state = |i: &Item| if let Body::Ask(ask) = &i.body { Some(ask.state.clone()) } else { None };
    let kept = state(&w.all[0].file.items[&first][0]).unwrap();
    assert_eq!(kept, AskState::Answered(Answer::Words("Keep the good ones".into())));
}

#[test]
fn an_unanswered_open_does_not_evict_a_question_from_the_inbox() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let asks: Vec<_> = (0..11)
        .map(|_| {
            let thing = w.all[0].thread(space, "Stock");
            (thing, w.asks(0, thing, "Keep it?"))
        })
        .collect();
    let waiting = [w.all[0].thread(space, "One"), w.all[0].thread(space, "Two")];
    w.rest();
    for &(thing, id) in &asks {
        assert_eq!(w.app.desk.asked(thing, id), Some(&AskState::Open));
    }
    // Neither of the two opens has answered yet.
    for thing in waiting {
        w.app.desk.go(View::Thing(thing));
        w.act();
    }
    assert_eq!(w.app.desk.computers()[0].reach, Reach::Here);
    for &(thing, id) in &asks {
        assert!(w.app.desk.needs().contains(&Need::Asks(thing)));
        assert_eq!(w.app.desk.asked(thing, id), Some(&AskState::Open));
        assert_eq!(w.closes(thing), 0);
    }
    w.rest();
    assert_eq!(w.closes(waiting[0]), 1);
    assert_eq!(w.closes(waiting[1]), 0);
    assert!(asks.iter().all(|(thing, _)| w.opens(*thing) == 1));
}

#[test]
fn open_inbox_questions_do_not_evict_a_recently_visited_session() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    for _ in 0..12 {
        let thing = w.all[0].thread(space, "Stock");
        w.asks(0, thing, "Keep it?");
    }
    let first = w.all[0].thread(space, "First");
    let second = w.all[0].thread(space, "Second");
    w.rest();
    w.app.desk.go(View::Thing(first));
    w.rest();
    assert!(w.app.desk.around(first).loaded);
    w.app.desk.go(View::Thing(second));
    w.rest();
    assert!(
        w.app.desk.around(first).loaded,
        "leaving a session while 12 inbox questions are open should still keep it in memory"
    );
}

/// With twenty tabs the first one had to come from the engine again: 232 ms behind six that write, and its page empty until then.
/// Of those that stand in no tab only the last ones are kept, or a day of work would never leave the memory.
#[test]
fn a_talk_whose_tab_stands_open_is_there_at_once_and_one_without_a_tab_goes_after_a_while() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let all: Vec<_> = (0..30).map(|i| w.all[0].thread(space, &format!("Part {i}"))).collect();
    w.rest();
    for thing in &all {
        w.app.desk.new_tab(nova_desk::Strip::Agent);
        w.app.desk.go(View::Thing(*thing));
        w.rest();
    }
    let kept = |w: &World| all.iter().filter(|it| w.app.desk.around(**it).loaded).count();
    assert_eq!((w.app.desk.tabs().len(), kept(&w)), (30, 30));
    let tabs: Vec<_> = w.app.desk.tabs().iter().filter(|it| !it.here).map(|it| it.id).collect();
    for tab in tabs {
        w.app.desk.close_tab(tab);
        w.rest();
    }
    // The one in front and the twelve last ones.
    assert_eq!((w.app.desk.tabs().len(), kept(&w)), (1, 13));
}

fn i_say(text: &str) -> Body {
    let (by, sent, text) = (Who::Me, Sent::Taken, text.into());
    Body::Said(Said { by, text, files: vec![], pick: None, sent, answers: vec![], left_out: false, chosen: vec![] })
}

/// Thirty turns that wrote a file each, in the tab in front, and another talk that one can go to.
fn long_talk() -> (World, ThingId, ThingId) {
    let mut w = World::new(1);
    let (other, t) = (w.thread(0, "Other"), w.thread(0, "Long"));
    for turn in 0..30 {
        let spent = Spent { memory: (turn < 20).then_some((turn, 200)), ..Spent::default() };
        let all = [
            i_say(&format!("Change number {turn}")),
            call(Tool::Write, &format!("{turn}.ts"), changed(2, 1)),
            Body::Words { text: format!("Number {turn} is changed."), done: true },
            Body::Ended(Ended { spent: Some(spent), ..Ended::default() }),
        ];
        let run = Some(RunId(w.all[0].id()));
        for body in all {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
        }
        w.rest();
    }
    (w, t, other)
}

/// Who goes to and fro reads on where everything is. A minute later only the end of it is kept, which is what one comes back
/// to, and nothing that is said of the talk elsewhere is another word or number.
#[test]
fn a_long_talk_lets_go_of_its_beginning_a_minute_after_one_left_it() {
    let (mut w, t, other) = long_talk();
    let shows = |w: &World| w.rows(t).iter().map(|it| format!("{it:?}")).collect::<Vec<_>>();
    let says = |w: &World| {
        let (desk, line) = (&w.app.desk, w.app.desk.entry(t).map(|it| it.line));
        (desk.wrote(t), desk.around(t).memory.map(|it| it.used), line)
    };
    let goes = |w: &mut World, to: ThingId| {
        w.app.desk.go(View::Thing(to));
        w.rest();
    };
    let all = shows(&w);
    goes(&mut w, other);
    let said = says(&w);
    assert_eq!((said.0, said.1), (Some((30, 60, 30)), Some(19)));
    for _ in 0..2 {
        w.app.now += 59_000;
        w.rest();
        assert_eq!(shows(&w), all, "one was there a moment ago");
        goes(&mut w, t);
        goes(&mut w, other);
    }
    let due = w.app.desk.due().unwrap() - w.app.now;
    assert_eq!(due, 60_000, "the window wakes up for it");
    w.app.now += due;
    w.rest();
    let end = shows(&w);
    assert!(end.len() < all.len() && all.ends_with(&end), "{} of {} rows", end.len(), all.len());
    assert_eq!(says(&w), said);
    assert_eq!(w.app.desk.due().map(|it| it - w.app.now), Some(240_000), "of what its steps said it lets go later");

    // Something comes meanwhile, and only that is asked for when one is there again.
    w.all[0].add(t, i_say("And one more"));
    w.rest();
    goes(&mut w, t);
    let now = shows(&w);
    assert_eq!((&now[..end.len()], now.len()), (&end[..], end.len() + 1));
    assert!(w.app.desk.around(t).older, "the rest is above");
    while w.app.desk.around(t).older {
        w.app.desk.scrolled_up(t);
        w.rest();
    }
    let again = shows(&w);
    assert_eq!((&again[..all.len()], again.len()), (&all[..], all.len() + 1));
    assert_eq!(w.app.desk.wrote(t), Some((30, 60, 30)));
}

/// So many letters of what its steps said are here.
fn said_in_steps(w: &World, t: ThingId) -> usize {
    let all = w.all[0].file.items[&t].iter();
    all.filter_map(|it| w.app.desk.command(t, it.id)).map(|(_, out)| out.len()).sum()
}

/// Ten turns whose steps say much. One failed, one is still at work behind all.
fn talk_that_says_much() -> (World, ThingId, ThingId) {
    let mut w = World::new(1);
    let (other, t) = (w.thread(0, "Other"), w.thread(0, "Long"));
    for turn in 0..10 {
        let out = |n: usize| (0..200).map(|line| format!("part {turn}.{n} line {line}\n")).collect::<String>();
        let ran = |n, state, result: &str| {
            let (target, result) = (format!("npm test {turn} {n}"), result.into());
            Body::Call(Call {
                tool: Tool::Run,
                target,
                state,
                result,
                out: out(n),
                behind: turn == 3 && n == 2,
                ..Call::default()
            })
        };
        let last = if turn == 3 { CallState::Running } else { CallState::Done };
        let failed = if turn == 5 { (CallState::Failed, "exit 1") } else { (CallState::Done, "ok") };
        let all = [
            i_say(&format!("Change number {turn}")),
            ran(0, CallState::Done, "ok"),
            ran(1, failed.0, failed.1),
            ran(2, last, ""),
            Body::Words { text: format!("Number {turn} is changed."), done: true },
            Body::Ended(Ended::default()),
        ];
        let run = Some(RunId(w.all[0].id()));
        for body in all {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
        }
        w.rest();
    }
    (w, t, other)
}

/// Every row that can be opened, and then what came to light in it.
fn opens_every_row(w: &mut World, t: ThingId) {
    let mut opened = std::collections::HashSet::new();
    let next = |w: &World| (0..w.app.desk.rows(t)).filter_map(|at| Some(w.app.desk.row(t, at)?.id)).collect::<Vec<_>>();
    while let Some(id) = next(w).into_iter().find(|it| !opened.contains(it)) {
        opened.insert(id);
        w.app.desk.unfold(t, id);
        w.rest();
    }
}

/// Five minutes after one left it a talk keeps of its steps only what their shut rows say, for the engine has the rest. Who
/// comes back sees every row as it was before anything came, and a moment later all of it is here again.
#[test]
fn a_talk_out_of_sight_for_five_minutes_keeps_what_its_rows_say_and_has_the_rest_again_when_one_is_back() {
    let (mut w, t, other) = talk_that_says_much();
    let shows = |w: &World| w.rows(t).iter().map(|it| format!("{it:?}")).collect::<Vec<_>>();
    let (all, much) = (shows(&w), said_in_steps(&w, t));
    assert!(much > 80_000, "{much}");
    for _ in 0..2 {
        w.app.desk.go(View::Thing(other));
        w.rest();
        assert_eq!(w.app.desk.due().map(|it| it - w.app.now), Some(300_000), "the window wakes up for it");
        w.app.now += 299_000;
        w.rest();
        assert_eq!(said_in_steps(&w, t), much, "one was there a moment ago");
        w.app.now += 1_000;
        w.rest();
        // The one that goes on is not cut, nor are the last lines of the others.
        let left = said_in_steps(&w, t);
        assert!(left < 6_000, "{left} of {much} letters");
        assert_eq!(shows(&w), all);
        assert_eq!(w.app.desk.due(), None, "there is no more to let go of");

        w.app.desk.go(View::Thing(t));
        w.act();
        assert_eq!(shows(&w), all, "the first picture waits for nobody");
        w.rest();
        assert_eq!((said_in_steps(&w, t), shows(&w)), (much, all.clone()), "whole again, and no row is another one");
    }
}

/// The line that a step had while it was new is worked out from the step, and nobody sees it once its turn was put away.
#[test]
fn what_is_known_of_the_steps_of_a_talk_goes_with_a_rest_too() {
    let (mut w, t, other) = talk_that_says_much();
    let known = |w: &World| w.app.desk.weighs().iter().find(|it| it.what == "session rows").unwrap().bytes;
    let all = format!("{:?}", w.rows(t));
    w.app.desk.go(View::Thing(other));
    w.rest();
    w.app.now += 301_000;
    w.rest();
    // It was 58,000 for these thirty steps.
    assert!(known(&w) < 30_000, "{} bytes", known(&w));
    w.app.desk.go(View::Thing(t));
    w.rest();
    assert_eq!(format!("{:?}", w.rows(t)), all);
}

/// What somebody has open stands there whole in the first picture.
#[test]
fn what_is_open_in_a_talk_stays_whole_while_nobody_looks_at_it() {
    let (mut w, t, other) = talk_that_says_much();
    opens_every_row(&mut w, t);
    let shows = |w: &World| w.rows(t).iter().map(|it| format!("{it:?}")).collect::<Vec<_>>();
    let (all, much) = (shows(&w), said_in_steps(&w, t));
    assert!(all.concat().contains("part 9.1 line 100"), "a step is open");
    w.app.desk.go(View::Thing(other));
    w.rest();
    w.app.now += 301_000;
    w.rest();
    assert_eq!((shows(&w), said_in_steps(&w, t)), (all, much));
}

/// More of a talk can stay than comes with it when it opens. What a step up there said comes when somebody opens that, also in
/// another window to which its tab was dragged from behind.
#[test]
fn what_a_step_far_up_said_comes_again_when_one_opens_it_after_a_rest() {
    for moves in [false, true] {
        let (mut w, t, other) = talk_that_says_much();
        w.all[0].page = 10;
        w.app.desk.go(View::Thing(t));
        w.rest();
        let (tab, much) = (w.app.desk.tab().unwrap().id, said_in_steps(&w, t));
        w.app.desk.new_tab(nova_desk::Strip::Agent);
        w.app.desk.go(View::Thing(other));
        w.rest();
        w.app.now += 301_000;
        w.rest();
        if moves {
            let moved = w.app.desk.lift(tab).unwrap();
            // The other window, which knows nothing yet.
            w.app.close_and_open(&mut w.all);
            w.app.desk.land(moved);
        }
        w.app.desk.go(View::Thing(t));
        w.rest();
        let here = said_in_steps(&w, t);
        assert!(here < much / 2, "{here} of {much}");
        opens_every_row(&mut w, t);
        let far = w.all[0].file.items[&t][1].id;
        let said = w.app.desk.command(t, far).unwrap().1;
        assert!(said.contains("part 0.0 line 100"), "{said}, in another window: {moves}");
    }
}

/// The engine answers what one looks for, and whoever asks there for a step gets all of it.
#[test]
fn a_talk_that_rested_is_found_and_gone_to_before_the_rest_of_it_is_back() {
    let (mut w, t, other) = talk_that_says_much();
    w.app.desk.go(View::Thing(other));
    w.rest();
    w.app.now += 301_000;
    w.rest();
    w.app.desk.find("number 2 is changed");
    w.rest();
    let hits: Vec<_> = w.app.desk.hits().map(|it| (it.thing, it.item)).collect();
    let far = w.all[0].file.items[&t][16].id;
    assert_eq!(hits, [(t, Some(far))]);
    w.app.desk.find("");
    // And a step, whose row is there though nothing came yet.
    let step = w.all[0].file.items[&t][13].clone();
    for item in [far, step.id] {
        w.app.shows.clear();
        w.app.desk.go_to(t, Some(item));
        w.rest();
        assert!(w.app.shows.iter().any(|it| matches!(it, Show::At { thing, .. } if *thing == t)));
        w.app.desk.go(View::Thing(other));
        w.act();
    }
    let Body::Call(it) = step.body else { panic!("no step") };
    assert_eq!((it.cut, it.out.lines().count()), (0, 200), "the engine has all of it for whoever asks");
}

/// Its computer went to sleep before somebody opened a step: what is here stands there, and says what is not.
#[test]
fn a_step_whose_rest_cannot_come_says_so_and_has_it_when_its_computer_is_back() {
    let (mut w, t, other) = talk_that_says_much();
    w.app.desk.go(View::Thing(other));
    w.rest();
    w.app.now += 301_000;
    w.rest();
    w.away(0);
    w.app.desk.go(View::Thing(t));
    w.act();
    let far = w.all[0].file.items[&t][1].id;
    // Its turn, then the step in it.
    for part in [Part::Fold, Part::Live] {
        w.app.desk.unfold(t, RowId { item: far, part });
        w.act();
    }
    let row = RowId { item: far, part: Part::Live };
    let is_open = |w: &World| {
        w.rows(t)
            .iter()
            .any(|it| matches!(it, Is::Live { it, .. } if it.open.as_ref().is_some_and(|it| !it.out.is_empty())))
    };
    let lacks = |w: &World| w.app.desk.lacks_lines(t, row);
    assert!(is_open(&w) && w.app.desk.command(t, far).unwrap().1.contains("part 0.0 line 199"));
    assert_eq!(lacks(&w), Some(("199 more lines load when PC 0 is back online".into(), false)));
    w.app.link_anew(&mut w.all, 0);
    w.rest();
    assert!(is_open(&w) && w.app.desk.command(t, far).unwrap().1.contains("part 0.0 line 100"));
    assert_eq!(lacks(&w), None);
}

/// Only the line broke. Nobody knows that its computer is away, so nobody says that it has to come back.
#[test]
fn a_step_whose_rest_waits_for_a_new_line_says_that_it_is_on_its_way() {
    let (mut w, t, other) = talk_that_says_much();
    w.app.desk.go(View::Thing(other));
    w.rest();
    w.app.now += 301_000;
    w.rest();
    w.app.desk.hear(&road(0), Down::Bye { words: nova_model::COMING.into() });
    w.app.desk.go(View::Thing(t));
    w.act();
    let far = w.all[0].file.items[&t][1].id;
    for part in [Part::Fold, Part::Rest, Part::Item] {
        w.app.desk.unfold(t, RowId { item: far, part });
        w.act();
    }
    let lacks = |w: &World| w.app.desk.lacks_lines(t, RowId { item: far, part: Part::Item });
    assert_eq!(lacks(&w), Some(("199 more lines are loading".into(), true)));
    w.app.link_anew(&mut w.all, 0);
    w.rest();
    assert_eq!(lacks(&w), None);
}

/// Two turns that changed a file in many lines each. The second goes on, and `last` is its newest step.
fn talk_that_changes(last: Call) -> (World, ThingId, ThingId) {
    let mut w = World::new(1);
    let (other, t) = (w.thread(0, "Other"), w.thread(0, "Changes"));
    let out = (0..60).map(|n| format!("+line {n} of it\n")).collect::<String>();
    let changed = Call {
        tool: Tool::Write,
        target: "src/pay.rs".into(),
        state: CallState::Done,
        changes: Some(nova_model::Changes { files: 1, added: 60, removed: 0 }),
        out,
        ..Call::default()
    };
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let first = [i_say("Edit"), Body::Call(changed), words("It is changed."), Body::Ended(Ended::default())];
    for turn in [first.to_vec(), vec![i_say("And now"), Body::Call(last)]] {
        let run = Some(RunId(w.all[0].id()));
        for body in turn {
            let item = w.all[0].item(t, run, body);
            w.all[0].write(vec![], vec![item]);
            w.rest();
        }
    }
    w.app.desk.go(View::Thing(t));
    w.rest();
    (w, t, other)
}

/// A turn that was opened has its steps as they stood, and a press on one shows what changed in the file (#755, number 182). Until 0.0.14
/// those lines stood there by themselves.
#[test]
fn the_lines_of_a_changed_file_that_somebody_opened_are_there_after_a_rest() {
    let shows = |w: &World, t| {
        let of = |it: &Is| {
            if let Is::Live { it, .. } = it { it.open.as_ref().map(|it| it.out.lines().count()) } else { None }
        };
        w.rows(t).iter().filter_map(of).collect::<Vec<_>>()
    };
    let opens = |w: &mut World, t: ThingId| {
        let changed = w.all[0].file.items[&t][1].id;
        for part in [Part::Fold, Part::Live] {
            w.app.desk.unfold(t, RowId { item: changed, part });
            w.act();
        }
        RowId { item: changed, part: Part::Live }
    };
    // The turn is open while nobody looks, or somebody opens it afterwards.
    for before in [true, false] {
        let (mut w, t, other) = talk_that_changes(Call::default());
        if before {
            opens(&mut w, t);
            assert_eq!(shows(&w, t), [60]);
        }
        w.app.desk.go(View::Thing(other));
        w.rest();
        w.app.now += 301_000;
        w.rest();
        w.app.desk.go(View::Thing(t));
        w.act();
        if before {
            assert_eq!(shows(&w, t), [60], "in the first picture");
        } else {
            w.away(0);
            let row = opens(&mut w, t);
            assert_eq!(shows(&w, t), [1]);
            let lacks = w.app.desk.lacks_lines(t, row);
            assert_eq!(lacks, Some(("59 more lines load when PC 0 is back online".into(), false)));
            w.app.link_anew(&mut w.all, 0);
        }
        w.rest();
        assert_eq!(shows(&w, t), [60], "open before: {before}");
    }
}

/// What stands under the newest step of a turn that goes on stands there without a press as well.
#[test]
fn what_stands_under_the_newest_step_is_the_same_after_a_rest() {
    let out = |sign: &str| (0..60).map(|n| format!("{sign}line {n} of it\n")).collect::<String>();
    let done = |tool, target: &str, sign| {
        let changes = (tool == Tool::Write).then_some(nova_model::Changes { files: 1, added: 60, removed: 0 });
        Call { tool, target: target.into(), state: CallState::Done, out: out(sign), changes, ..Call::default() }
    };
    // What runs on has its newest line, what failed says why, and all else nothing (#755, number 182).
    for (last, high) in [
        (Call { state: CallState::Running, ..done(Tool::Run, "npm test", "") }, 1),
        (done(Tool::Run, "npm test", ""), 0),
        (done(Tool::Search, "sum_of", "src/pay.rs:"), 0),
        (done(Tool::Write, "src/order.rs", "+"), 0),
        (Call { result: "exit 1".into(), state: CallState::Failed, ..done(Tool::Run, "npm run build", "") }, 4),
    ] {
        let (mut w, t, other) = talk_that_changes(last);
        let shows = |w: &World| {
            let of = |it: &Is| if let Is::Live { it, .. } = it { Some(it.last.clone()) } else { None };
            w.rows(t).iter().filter_map(of).collect::<Vec<_>>()
        };
        let all = shows(&w);
        assert!(all.len() == 1 && all[0].len() == high, "{all:?}");
        w.app.desk.go(View::Thing(other));
        w.rest();
        w.app.now += 301_000;
        w.rest();
        w.app.desk.go(View::Thing(t));
        w.act();
        assert_eq!(shows(&w), all, "in the first picture");
        w.rest();
        assert_eq!(shows(&w), all);
    }
}

/// Nobody could bring it again.
#[test]
fn a_talk_keeps_what_its_steps_said_while_its_computer_is_away() {
    let (mut w, t, other) = talk_that_says_much();
    let much = said_in_steps(&w, t);
    w.away(0);
    w.app.desk.go(View::Thing(other));
    w.act();
    w.app.now += 3_600_000;
    w.act();
    assert_eq!(said_in_steps(&w, t), much, "it is away");
}

/// While something of it goes on or waits for the person, all from there on stays. And from a computer that is away nobody
/// could bring it again.
#[test]
fn a_long_talk_keeps_what_waits_and_everything_while_its_computer_is_away() {
    let (mut w, t, other) = long_talk();
    let all = w.rows(t).len();
    w.away(0);
    w.app.desk.go(View::Thing(other));
    w.act();
    w.app.now += 3_600_000;
    w.act();
    assert_eq!(w.rows(t).len(), all, "it is away");

    // The first command of all still runs behind it, so the turn before that one is all that goes.
    let (mut w, t, other) = long_talk();
    let mut first = w.all[0].file.items[&t][5].clone();
    let runs = Call { behind: true, target: "npm run dev".into(), state: CallState::Running, ..Call::default() };
    first.body = Body::Call(Call { tool: Tool::Run, ..runs });
    w.all[0].write(vec![], vec![first.clone()]);
    w.rest();
    let runs = |w: &World| w.app.desk.helping(t).iter().map(|it| it.asked).collect::<Vec<_>>();
    let before = runs(&w);
    assert_eq!(before, [Some(first.id.0)]);
    let all = w.rows(t).len();
    w.app.desk.go(View::Thing(other));
    w.rest();
    w.app.now += 61_000;
    w.rest();
    assert!(w.rows(t).len() < all && w.rows(t).len() + 6 > all, "{} of {all} rows", w.rows(t).len());
    assert_eq!(runs(&w), before);
}

/// First the line hangs, then it is known to be gone: what never came takes no place of what is here.
#[test]
fn sessions_that_do_not_open_never_push_out_one_that_is_here() {
    for gone in [false, true] {
        let mut w = World::new(1);
        let space = w.all[0].spaces()[0];
        let [here, last] = ["Here", "Last"].map(|name| w.all[0].thread(space, name));
        let never: Vec<_> = (0..13).map(|i| w.all[0].thread(space, &format!("Never {i}"))).collect();
        w.rest();
        for thing in [here, last] {
            w.app.desk.go(View::Thing(thing));
            w.rest();
        }
        if gone {
            w.away(0);
        }
        for thing in never {
            w.app.desk.go(View::Thing(thing));
            w.act();
        }
        assert!(w.app.desk.around(here).loaded, "with the line known to be gone: {gone}");
    }
}

#[test]
fn reading_the_answer_later_tells_the_two_sundays_apart() {
    let mut w = World::new(1);
    let t = w.thread(0, "Hours");
    let id = AskId(w.all[0].id());
    let options = [("Sunday", "Closes at five"), ("Sunday", "Closes at six"), ("Monday", "All day")]
        .map(|(label, note)| Choice { label: label.into(), note: note.into() })
        .to_vec();
    let ask = Ask {
        id,
        kind: AskKind::Choice { options, many: true, free: false },
        text: "Which days?".into(),
        why: String::new(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: nova_model::Wants::Word,
        state: AskState::Answered(Answer::Picked(vec![1, 2])),
    };
    let mut item = w.all[0].item(t, None, Body::Ask(ask));
    item.id = ItemId(id.0);
    w.all[0].write(vec![], vec![item]);
    w.rest();
    let Is::Ask(q) = &w.rows(t)[0] else { panic!() };
    assert_eq!(q.answer.as_deref(), Some("Sunday (Closes at six), Monday"));
}

/// After Undo the agent speaks first, and what I answer then is a message further down. The question does not say it as well,
/// and what I answered before stays.
#[test]
fn an_answer_that_is_a_message_further_down_stands_there_once() {
    let mut w = World::new(1);
    let t = w.thread(0, "Tea");
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let answers = |w: &World| {
        w.rows(t).into_iter().filter_map(|it| if let Is::Ask(it) = it { it.answer } else { None }).collect::<Vec<_>>()
    };
    for (n, picked) in [0, 1].into_iter().enumerate() {
        let id = w.asks(0, t, "Tea or coffee?");
        w.all[0].add(t, words("I wait."));
        w.rest();
        assert_eq!(answers(&w).len(), n);
        w.app.desk.answer(t, id, Answer::Picked(vec![picked]));
        w.act();
        w.rest();
    }
    assert_eq!(answers(&w), ["Keep", "Delete"], "as long as nothing else says it");
    let text = "You asked: Tea or coffee?\nMy answer: Delete".into();
    w.all[0].add(
        t,
        Body::Said(Said {
            by: Who::Me,
            text,
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        }),
    );
    w.rest();
    assert_eq!(answers(&w), ["Keep", ""]);
}

/// The question over the parent's box changed between reading it and pressing Send.
#[test]
fn a_stale_answer_never_becomes_a_message() {
    let mut w = World::new(1);
    let parent = w.thread(0, "Shop");
    let [first, second] = ["Till", "Stock"].map(|name| w.thread_behind(name));
    for id in [first, second] {
        w.all[0].change(id, |t| t.from = Some(parent));
    }
    let one = w.asks(0, first, "Which till?");
    let two = w.asks(0, second, "Which stock?");
    w.rest();
    let d = &mut w.app.desk;
    assert_eq!(d.who_asks(parent), first);
    d.typed(parent, "  The back one  ");
    d.answer(first, one, Answer::Picked(vec![0]));
    assert_eq!(d.who_asks(parent), second);
    d.answer_in_words(second, one, "Only for the first");
    d.answer_in_words(first, one, "Already answered");
    d.answer_in_words(second, two, "Blue");
    assert_eq!(d.who_asks(parent), parent);
    d.answer_in_words(parent, one, "No question left");
    assert_eq!(d.paper(parent).text, "  The back one  ");
    w.rest();
    let sent: Vec<_> = w
        .app
        .ups
        .iter()
        .filter_map(|up| match up {
            Up::Do(Do { act: act @ (Act::Say { .. } | Act::Answer { .. }), .. }) => Some(act.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        sent,
        [
            Act::Answer { ask: one, answer: Answer::Picked(vec![0]) },
            Act::Answer { ask: two, answer: Answer::Words("Blue".into()) },
        ]
    );
}

#[test]
fn a_stale_answer_cannot_pick_for_another_thread() {
    let mut w = World::new(1);
    let first = w.thread(0, "Till");
    let second = w.thread(0, "Stock");
    let id = w.asks(0, first, "Which till?");
    w.rest();
    w.app.desk.answer(second, id, Answer::Picked(vec![1]));
    w.act();
    assert!(!w.app.ups.iter().any(|up| matches!(up, Up::Do(Do { act: Act::Answer { .. }, .. }))), "{:?}", w.app.ups);
    assert_eq!(w.app.desk.questions(first)[0].id, id);
}

#[test]
fn a_question_is_answered_once_and_stop_never_waits() {
    let mut w = World::new(1);
    let t = w.thread(0, "a");
    let id = w.asks(0, t, "The photos?");
    w.rest();
    w.app.desk.answer(t, id, Answer::Picked(vec![1]));
    w.act();
    let question = |w: &World| {
        let Is::Ask(q) = &w.rows(t)[0] else { panic!() };
        (q.open, q.answer.clone())
    };
    // Its computer has not heard it, so it is not answered yet. The person reads at once what they chose.
    assert_eq!(question(&w), (false, None));
    let says = |w: &World| {
        let Is::Ask(q) = &w.rows(t)[0] else { panic!() };
        (q.says().to_owned(), q.note.clone())
    };
    assert_eq!(says(&w), ("Delete".into(), None));
    assert!(w.app.desk.needs().is_empty());
    w.rest();
    assert_eq!(question(&w), (false, Some("Delete".into())));
    assert_eq!(says(&w), ("Delete".into(), None));

    w.away(0);
    w.app.desk.stop(t);
    w.act();
    assert_eq!(w.app.notes.last().unwrap(), &words::no_stop(words::COMPUTER_AWAY));
}

/// While its computer is away the answer stands there with when it goes out, and that goes as soon as it is back.
#[test]
fn an_answer_to_a_computer_that_is_away_says_when_it_goes_out() {
    let mut w = World::new(1);
    let t = w.thread(0, "a");
    let id = w.asks(0, t, "The photos?");
    w.app.desk.go(View::Thing(t));
    w.rest();
    w.away(0);
    w.app.desk.answer(t, id, Answer::Picked(vec![1]));
    w.act();
    let says = |w: &World| {
        let row = w.app.desk.row(t, 0).unwrap();
        let Is::Ask(q) = &row.is else { panic!() };
        (q.answer.clone(), q.says().to_owned(), q.note.clone())
    };
    let name = w.app.desk.computers()[0].name.to_owned();
    assert_eq!(says(&w), (None, "Delete".into(), Some(words::waits_for(&name))));
    w.rest();
    assert_eq!(says(&w), (Some("Delete".into()), "Delete".into(), None));
}

/// While only its line is made anew the answer is on its way, and nobody says that it waits for a computer to be back.
#[test]
fn an_answer_does_not_say_that_its_computer_is_away_while_the_line_is_made() {
    let mut w = World::new(1);
    let t = w.thread(0, "a");
    let id = w.asks(0, t, "The photos?");
    w.app.desk.go(View::Thing(t));
    w.rest();
    w.app.link_anew(&mut w.all, 0);
    w.act();
    assert_eq!(w.app.desk.computers()[0].reach, Reach::Coming);
    w.app.desk.answer(t, id, Answer::Picked(vec![1]));
    w.act();
    let note = |w: &World| {
        let row = w.app.desk.row(t, 0).unwrap();
        let Is::Ask(q) = &row.is else { panic!() };
        q.note.clone()
    };
    assert_eq!(note(&w), None);
    w.app.desk.hear(&road(0), Down::Bye { words: nova_model::AWAY.into() });
    w.act();
    assert_eq!(note(&w), Some(words::waits_for(w.app.desk.computers()[0].name)), "now that is known");
}

#[test]
fn what_a_newer_nova_made_is_one_line_that_says_so_and_is_kept() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.all[0].add(t, Body::Unknown(json!({ "picture": { "file": "a.png" } })));
    w.all[0].add(t, Body::Words { text: "There it is.".into(), done: true });
    let routine = json!({ "routine": { "id": w.all[0].id(), "every": "day" } });
    w.all[0].write(vec![Fact::Unknown(routine)], vec![]);
    let space = w.all[0].spaces()[0];
    let sheet = w.all[0].thread(space, "Numbers");
    w.all[0].change(sheet, |t| t.kind = Kind::Unknown(json!({ "sheet": { "rows": 3 } })));
    w.rest();
    let words = Is::Words { text: "There it is.", live: false };
    assert_eq!(w.rows(t), [Is::End(words::NEWER_ITEM.into()), words]);
    assert_eq!(w.app.desk.computers()[0].words, words::NEWER_ROWS);
    w.app.desk.go(View::Thing(sheet));
    w.rest();
    assert_eq!(w.app.desk.entry(sheet).unwrap().name, "Numbers");
    assert_eq!((w.app.desk.around(sheet).trouble.as_deref(), w.opens(sheet)), (Some(words::NEWER_THING), 0));
    // Kept as it is, for the day this window is newer too.
    w.app.close_and_open(&mut w.all);
    let kept: String = w.app.disk.values().map(|b| String::from_utf8_lossy(b)).collect();
    assert!(kept.contains(r#""every":"day""#) && kept.contains(r#"{"sheet":{"rows":3}}"#));
    assert!(w.app.notes.is_empty());
}

#[test]
fn a_piece_that_cannot_be_read_is_put_aside_and_the_rest_goes_on() {
    let mut w = World::new(1);
    let t = w.thread(0, "a");
    w.app.desk.typed(t, "a thought");
    w.app.desk.leave();
    w.act();
    w.app.flush();
    let slip = format!("slip-{t}");
    let broken = b"{\"from\":\"a later Nova\"}".to_vec();
    w.app.disk.insert(slip.clone(), broken.clone());
    // One line of the last seen list, too.
    let host = w.app.disk.iter_mut().find(|(name, _)| name.starts_with("host-")).unwrap().1;
    host.extend(b"\n{\"hologram\":1}");
    w.app.die();
    w.act();
    assert_eq!(w.app.disk[&format!("unread-{slip}")], broken);
    assert_eq!(w.app.notes, [words::UNREADABLE]);
    assert_eq!(w.tabs()[0], ["a"]);
    w.rest();
    assert_eq!(w.tabs()[0], ["a"]);
}

#[test]
fn nothing_the_interface_says_has_a_dash_or_a_dot_that_is_not_plain() {
    let source = include_str!("../src/words.rs");
    let odd = source.chars().filter(|c| ['\u{2014}', '\u{2013}', '\u{b7}'].contains(c)).count();
    assert_eq!(odd, 0);
    assert_eq!(
        (words::took(59_999), words::took(61_000), words::took(3_660_000)),
        (Some("59 s".into()), Some("1 min 1 s".into()), Some("1 h 1 min".into()))
    );
    assert_eq!(words::took(999), None, "nobody waited");
    assert_eq!((words::ago(59_000), words::ago(3_600_000 * 25)), ("now".into(), "1 d".into()));
}

#[test]
fn what_is_done_has_all_of_today_and_what_ended_since_i_left_and_nothing_older() {
    const HOUR: i64 = 3_600_000;
    let mut w = World::new(2);
    let [old, short, night, far] = [(0, "old"), (0, "short"), (0, "night"), (1, "far")].map(|(at, name)| {
        let id = w.thread(at, name);
        (at, id)
    });
    let ends = |w: &mut World, (at, id): (usize, ThingId)| {
        let now = w.app.now;
        w.all[at].now = now;
        w.all[at].change(id, |t| (t.mark, t.touched) = (Mark::Fresh, now));
        w.rest();
    };
    let done = |w: &World| -> Vec<ThingId> {
        let id = |(_, done)| if let Done::Thing(id) = done { id } else { panic!("{done:?}") };
        w.app.desk.done_lately().into_iter().map(id).collect()
    };
    let passes = |w: &mut World, ms: i64| {
        w.app.now += ms;
        w.act();
    };
    // Nine in the morning, some days later.
    let last = w.app.now.max(w.all[0].now).max(w.all[1].now);
    w.app.now = (last / (24 * HOUR) + 3) * 24 * HOUR + 9 * HOUR;
    w.app.desk.focus(false);
    w.app.desk.focus(true);
    w.app.desk.go(View::Control);
    w.rest();
    ends(&mut w, old);
    w.app.desk.go(View::Thing(old.1));
    w.rest();
    assert_eq!(done(&w), [old.1], "today is today, also what I have looked at");
    // From ten in the evening until nine I am away, and both computers go on.
    w.app.desk.go(View::Control);
    passes(&mut w, 13 * HOUR);
    w.app.desk.focus(false);
    passes(&mut w, HOUR);
    ends(&mut w, night);
    passes(&mut w, 9 * HOUR);
    ends(&mut w, far);
    passes(&mut w, HOUR);
    w.app.desk.focus(true);
    w.rest();
    assert_eq!(done(&w), [far.1, night.1], "the newest on top, and yesterday's day is over");
    let today = w.app.desk.today();
    assert_eq!(w.app.desk.done_lately().iter().map(|it| it.0 >= today).collect::<Vec<_>>(), [true, false]);
    // Five minutes at the coffee machine are not away: it stays while I read.
    w.app.desk.focus(false);
    passes(&mut w, HOUR / 12);
    w.app.desk.focus(true);
    ends(&mut w, short);
    assert_eq!(done(&w), [short.1, far.1, night.1]);
    // After an hour away I have seen the night, and a window that was closed is no different.
    w.app.desk.leave();
    w.act();
    w.app.flush();
    w.app.now += HOUR;
    w.app.die();
    w.rest();
    assert_eq!(done(&w), [short.1, far.1]);
}

/// What I ask Nova to have done is mine, also when it starts a session for it. A helper of a session is that one's.
#[test]
fn a_session_that_nova_started_is_done_today_and_goes_on_as_mine() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    let [letter, shop, helper] = ["Letter", "Shop", "Helper"].map(|name| w.thread(0, name));
    for (id, from) in [(letter, nova), (helper, shop)] {
        w.all[0].change(id, |t| (t.from, t.mark) = (Some(from), Mark::Fresh));
    }
    w.rest();
    assert_eq!(w.app.desk.done_lately().iter().map(|it| it.1).collect::<Vec<_>>(), [Done::Thing(letter)]);
    let works = Mark::Working { work: Work::Run };
    [nova, letter].into_iter().for_each(|id| w.all[0].change(id, |t| t.mark = works));
    w.rest();
    assert_eq!(w.app.desk.goes_on_without()[0].says(0), "1 agent continues without you.", "as Works now counts them");
}

#[test]
fn what_came_by_itself_is_done_once_and_not_when_its_thread_is_settled_or_gone() {
    let mut w = World::new(1);
    let [twice, settled, gone] = ["twice", "settled", "gone"].map(|name| w.thread(0, name));
    let made = w.app.now;
    let run = |(thing, at)| routines::Run {
        thing: Some(thing),
        at,
        late: None,
        day: None,
        minute: None,
        by: None,
        took: None,
        cost: None,
        came: routines::Came::Done("All is well".into()),
    };
    let runs = [(twice, made), (settled, made), (gone, made), (twice, made - 1)].map(run).to_vec();
    let what = "Look at the orders".into();
    let (id, when) = (RoutineId::new(), routines::When::Red);
    let it = Routine { runs, ..Routine::new(id, what, when, None, made) };
    w.all[0].write(vec![Fact::Routine(it)], vec![]);
    w.all[0].change(settled, |t| t.settled = true);
    w.all[0].delete(gone);
    w.rest();
    assert_eq!(w.app.desk.done_lately(), [(made, Done::Thing(twice))]);
}

#[test]
fn one_that_waits_for_its_helpers_or_is_out_of_reach_does_not_stand_still() {
    let mut w = World::new(2);
    let [alone, parent, helper] = ["alone", "parent", "helper"].map(|name| w.thread(0, name));
    let far = w.thread(1, "far");
    let works = |from: Option<ThingId>| {
        move |t: &mut Thing| {
            (t.mark, t.from) = (Mark::Working { work: Work::Run }, from);
            t.times.heard = t.touched;
        }
    };
    for (at, id, from) in [(0, alone, None), (0, parent, None), (0, helper, Some(parent)), (1, far, None)] {
        w.all[at].change(id, works(from));
    }
    w.rest();
    let still = |w: &World| [alone, parent, helper, far].map(|id| w.app.desk.still(id).is_some());
    w.app.now = w.app.now.max(w.all[0].now).max(w.all[1].now) + 60_000;
    w.act();
    assert_eq!(still(&w), [false; 4]);
    w.app.now += 20 * 60_000;
    w.act();
    assert_eq!(still(&w), [true, false, true, true]);
    let says = w.app.desk.does_now(alone);
    assert!(
        says.starts_with("nothing new") && !says.contains("min"),
        "for how long stands at the end of its line: {says}"
    );
    w.away(1);
    assert_eq!(still(&w), [true, false, true, false]);
}

/// It goes by itself once its plan is open, which can take days. Nothing of it is stuck, and it does not go on either.
#[test]
fn one_that_waits_for_its_plan_is_not_silent_and_does_not_go_on() {
    const HOUR: Ms = 3_600_000;
    use nova_model::AtLimit;
    let mut w = World::new(1);
    let [waits, works] = ["waits", "works"].map(|name| w.thread(0, name));
    for id in [waits, works] {
        w.all[0].change(id, |t| (t.mark, t.times.heard) = (Mark::Working { work: Work::Think }, t.touched));
    }
    let until = w.app.now + 72 * HOUR;
    w.all[0].change(waits, |t| {
        (t.waits, t.limit) = (true, Some(AtLimit { until: Some(until) }));
        t.line = "Waiting for the plan limit to reset".into();
    });
    w.rest();
    let goes = |w: &World| {
        let all = w.app.desk.goes_on_without();
        all.iter().map(|it| it.says(w.app.desk.now() - it.time.unwrap_or(0))).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(goes(&w), "1 agent continues without you.");
    // The list says so too, and nothing turns there for days. Its talk has a line for it all the same.
    let row = w.app.desk.entry(waits).unwrap();
    assert_eq!((row.sign, row.limit.as_deref(), row.until.is_some()), (Sign::Limit, Some("Limit"), true));
    assert_eq!(w.app.desk.running(), [works]);
    assert!(w.app.desk.around(waits).now.is_some());
    w.app.now += 3 * HOUR;
    w.act();
    assert_eq!([waits, works].map(|id| w.app.desk.still(id).is_some()), [false, true]);
    assert_eq!(w.app.desk.does_now(waits), "Waiting for the plan limit to reset");
    assert!(!goes(&w).contains("waits has said nothing"), "{}", goes(&w));
    w.all[0].change(works, |t| t.mark = Mark::Fresh);
    w.rest();
    assert_eq!(goes(&w), "", "nobody is at work");
}

#[test]
fn what_holds_up_work_comes_first_and_then_what_waits_longest() {
    let mut w = World::new(1);
    let (first, second) = (w.thread(0, "a"), w.thread(0, "b"));
    let put = |w: &mut World, title: &str, holds: bool, made: i64| {
        let id = DecisionId(w.all[0].id());
        let mut it = Decision::new(id, "github", title, "", made);
        it.holds = holds;
        w.all[0].write(vec![Fact::Decision(it)], vec![]);
        id
    };
    let long = put(&mut w, "Merge?", false, 1);
    let now = w.all[0].now;
    let stuck = put(&mut w, "Not signed in", true, now);
    w.asks(0, first, "Which one?");
    w.asks(0, second, "And this?");
    w.rest();
    let want = [Need::Decision(stuck), Need::Asks(first), Need::Asks(second), Need::Decision(long)];
    assert_eq!(w.app.desk.needs(), want);
}

/// A window with a computer of its own and a room of somebody else.
fn guest() -> (World, ThingId) {
    two(true)
}

/// `room`: the other one is somebody else's.
fn two(room: bool) -> (World, ThingId) {
    let mut all: Vec<_> = (0..2).map(|at| Engine::new(&format!("PC {at}"), 7 + at as u64)).collect();
    all[1].room = room;
    for c in &mut all {
        (c.calm, c.part) = (true, 1000);
        c.space("Shop");
    }
    let mut w = World { app: App::new(2, 1), all, rng: Rng(1) };
    w.rest();
    let t = w.thread(1, "Refunds");
    (w, t)
}

#[test]
fn a_room_of_somebody_else_is_no_place_to_start_something() {
    let (mut w, theirs) = guest();
    assert!(!w.app.desk.begins_beside(theirs, None), "also not with what is in it");
    let desk = &mut w.app.desk;
    assert_eq!(desk.computers().iter().map(|c| c.room).collect::<Vec<_>>(), [false, true]);
    assert_eq!(desk.projects().iter().map(|p| p.computer).collect::<Vec<_>>(), [Some("PC 0")]);
    let beside = desk.split(Side::Right).unwrap();
    assert_eq!(desk.paper(beside).computer, Some("PC 0"));
}

#[test]
fn a_room_that_lets_me_in_no_more_says_so_also_after_the_line_broke() {
    let (mut w, _) = guest();
    w.app.desk.hear(&road(1), Down::Bye { words: "The line broke.".into() });
    w.app.desk.hear(&road(1), Down::Bye { words: "It is not open to you.".into() });
    let room = w.app.desk.computer_at(&road(1)).unwrap();
    assert_eq!((room.reach, &*room.words), (Reach::Away, "It is not open to you."));
}

#[test]
fn nothing_stays_of_a_room_that_i_left() {
    let (mut w, t) = guest();
    w.all[1].add(t, Body::Note("Between us.".into()));
    w.rest();
    w.app.desk.typed(t, "half a thought");
    w.away(1);
    w.app.flush();
    assert!(w.app.disk.values().any(|b| String::from_utf8_lossy(b).contains("Refunds")), "it was kept");
    w.app.desk.forget_computer(&road(1));
    w.act();
    w.app.flush();
    assert!(w.app.desk.thing(t).is_none() && w.app.desk.rows(t) == 0 && w.app.desk.paper(t).text.is_empty());
    assert_eq!(w.app.desk.computers().len(), 1);
    let kept: Vec<_> = w.app.disk.values().map(|b| String::from_utf8_lossy(b).into_owned()).collect();
    assert!(!kept.iter().any(|k| k.contains("Refunds") || k.contains("half a thought") || k.contains("Between us")));
    // The one that this window stands on is never forgotten that way.
    w.app.desk.forget_computer(HERE);
    assert_eq!(w.app.desk.computers().len(), 1);
}

#[test]
fn nothing_stays_of_a_computer_that_i_took_away() {
    let (mut w, there) = two(false);
    let here = w.thread(0, "Mine");
    w.app.desk.typed_by_hand(here, "stays with this one");
    w.app.desk.send(here, None);
    w.app.desk.go(View::Thing(there));
    w.away(1);
    w.app.desk.typed_by_hand(there, "goes out when it is back");
    w.app.desk.send(there, None);
    w.app.flush();
    w.app.desk.forget_computer(&road(1));
    w.act();
    w.app.flush();
    let desk = &w.app.desk;
    assert!(desk.thing(there).is_none() && desk.rows(there) == 0 && desk.thing(here).is_some());
    assert!(!desk.tabs().iter().any(|tab| tab.look.name == "Refunds"), "its tab");
    assert_eq!(desk.own_computers().len(), 1);
    // Nobody asks for it on each new tab from then on.
    let steps = nova_desk::steps::Steps::new(desk.later_steps(), |_| nova_desk::steps::How::Open);
    assert!(!steps.is_open(nova_desk::steps::Step::Computer), "taken away is \"Not now\"");
    let kept: Vec<_> = w.app.disk.values().map(|b| String::from_utf8_lossy(b).into_owned()).collect();
    assert!(!kept.iter().any(|k| k.contains("Refunds") || k.contains("Messages will be sent when")));
    let learned = String::from_utf8_lossy(&w.app.disk["habits"]);
    assert!(learned.contains("stays with this one"), "what was said to the others is still known: {learned}");
}

/// The list at the left, a line for each. A group that is folded has a plus, and one that waits an exclamation mark.
fn left(w: &World) -> Vec<String> {
    let desk = &w.app.desk;
    let name = |id: ThingId| format!("{}{}", desk.entry(id).unwrap().name, if desk.waits(id) { "!" } else { "" });
    let folds = |open: bool| if open { "" } else { "+" };
    let line = |l: &Left| match *l {
        Left::Default { asks, works, open, .. } => format!("{}Default {asks} {works}", folds(open)),
        Left::One(id) => format!("  {}", name(id)),
        Left::More(more) => format!("{more} more"),
        Left::Group(at) => {
            let g = desk.group(at).unwrap();
            let up = if g.asks + g.works > 0 { format!(", {} {}", g.asks, g.works) } else { String::new() };
            format!("{}{} {}{up}", folds(g.open), g.name, g.count)
        }
        Left::In(id) => format!("    {}", name(id)),
        Left::MoreFolders(more) => format!("{more} more folders"),
    };
    desk.left().iter().map(line).collect()
}

const WORKS: Mark = Mark::Working { work: Work::Run };

/// As at the next start: who has a place in Default is looked at anew.
fn anew(w: &mut World) {
    for _ in 0..2 {
        w.app.desk.more_default();
        w.act();
    }
}

/// So many work and wait that somebody else needs a reason to have a place in Default.
fn crowd(w: &mut World) {
    let shop = w.all[0].spaces()[0];
    for i in 0..12 {
        let id = w.all[0].thread(shop, &format!("other{i}"));
        let waits = Background { count: 1, names: vec!["cargo build".into()], serves: false };
        w.all[0].change(id, |t| if i < 9 { t.mark = WORKS } else { t.background = Some(waits) });
    }
}

/// Two that stand side by side are still two sessions, and only the one that asks says so.
#[test]
fn a_session_that_stands_beside_another_one_stays_in_the_list() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    w.app.desk.go(View::Thing(a));
    w.rest();
    let pane = w.app.desk.tab().unwrap().at;
    w.app.desk.put_down(Hold::Thing(b), Onto::Pane(pane, Side::Right));
    w.rest();
    assert_eq!((w.app.desk.tabs().len(), w.app.desk.tab().unwrap().panes().len()), (1, 2));
    let names = |w: &World| left(w).into_iter().filter(|it| it.starts_with("  ")).collect::<Vec<_>>();
    let mut there = names(&w);
    there.sort();
    assert_eq!(there, ["  a", "  b"]);
    w.all[0].change(b, |t| t.mark = Mark::Asks);
    w.rest();
    assert_eq!(names(&w), ["  b!", "  a"], "the one beside it does not call");
    let panes = w.panes();
    assert_eq!(panes.iter().map(|(v, _)| *v).collect::<Vec<_>>(), [View::Thing(a), View::Thing(b)]);
    let front = w.app.desk.front();
    w.app.flush();
    w.app.die();
    w.rest();
    assert_eq!(w.app.desk.tabs().len(), 1);
    assert_eq!((w.panes(), w.app.desk.front()), (panes, front));
}

#[test]
fn what_is_in_use_is_in_default_and_the_newest_stands_first() {
    let mut w = World::new(2);
    let site = w.all[0].space("Website");
    let (a, b) = (w.thread(0, "a"), w.thread(1, "b"));
    let c = w.all[0].thread(site, "c");
    w.app.desk.go(View::Thing(c));
    for (at, id, later) in [(0, a, 1), (1, b, 3), (0, c, 2)] {
        w.all[at].change(id, |t| t.touched += later * 1000);
    }
    w.rest();
    // The newest first, whatever computer it is on and whenever it was used. Each stands once: a folder that has no others is not said again.
    assert_eq!(left(&w), ["Default 0 0", "  b", "  c", "  a"]);
    // The head says who waits, and nobody moves for it.
    w.all[0].change(a, |t| t.mark = Mark::Asks);
    w.all[1].change(b, |t| t.mark = WORKS);
    w.rest();
    assert_eq!(left(&w)[..4], ["Default 1 1", "  b", "  c", "  a!"]);
    // Default stays folded, and says who waits.
    w.app.desk.fold_default();
    w.act();
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(left(&w), ["+Default 1 1"]);
}

/// A phone that wakes finds its line dead, and it is there again a moment later. What worked had gone into its folder for that
/// moment, "2 more" was gone, and two others stood where a finger was about to press.
#[test]
fn a_line_that_breaks_moves_nothing_in_the_list() {
    let mut w = World::new(2);
    let space = w.all[1].spaces()[0];
    let all: Vec<_> = (0..10).map(|i| w.all[1].thread(space, &format!("s{i}"))).collect();
    for (i, id) in all.iter().enumerate() {
        w.all[1].change(*id, |t| {
            (t.touched, t.mark) = (1_000_000 + i as Ms * 1000, if i < 2 { WORKS } else { Mark::Fresh })
        });
    }
    w.rest();
    anew(&mut w);
    let before = left(&w);
    assert_eq!((&*before[0], &*before[9]), ("Default 0 2", "2 more"), "{before:?}");
    w.away(1);
    let gone = left(&w);
    assert_eq!(gone[1..], before[1..], "each keeps its place");
    assert_eq!(gone[0], "Default 0 0", "but nobody says that it still works");
    w.app.desk.more_default();
    w.act();
    assert_eq!((left(&w).len(), &*left(&w)[11]), (12, "0 more"), "one opens it as before");
}

/// The drawing of 23 December: Default has what one is at, a folder what else there is, and nothing stands twice.
#[test]
fn what_is_older_than_the_eight_stands_in_its_folder_and_each_session_once() {
    let mut w = World::new(1);
    let site = w.all[0].space("Website");
    let shop = w.all[0].spaces()[0];
    // A folder that was added makes no group (25 December: "it automatically added 2 to 3 new groups").
    let bare = w.app.desk.make_project(0, "Bare", Some("C:/bare".into()));
    w.act();
    // None of them has a tab.
    let mut all: Vec<_> = (0..9).map(|i| w.all[0].thread(shop, &format!("s{i}"))).collect();
    all.extend((0..2).map(|i| w.all[0].thread(site, &format!("w{i}"))));
    for (i, id) in all.iter().enumerate() {
        w.all[0].change(*id, |t| t.touched = 1_000_000 + i as Ms * 1000);
    }
    w.rest();
    anew(&mut w);
    assert_eq!(left(&w)[..3], ["Default 0 0", "  w1", "  w0"]);
    assert_eq!(left(&w)[9..], ["+Shop 3"]);
    // Opened, it has only those that are not above. One that begins to work gets a place above, and nobody loses theirs.
    w.app.desk.fold_group("Shop");
    w.act();
    assert_eq!(left(&w)[9..], ["Shop 3", "    s2", "    s1", "    s0"]);
    w.all[0].change(all[0], |t| t.mark = WORKS);
    w.rest();
    assert_eq!(
        (&*left(&w)[8], &left(&w)[9..]),
        ("  s3", &["  s0", "Shop 2", "    s2", "    s1"].map(String::from)[..])
    );
    let ids: Vec<_> = w
        .app
        .desk
        .left()
        .iter()
        .filter_map(|l| match l {
            Left::One(id) | Left::In(id) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!((ids.len(), ids.iter().collect::<std::collections::HashSet<_>>().len()), (11, 11));
    // Under the pointer none goes from its folder.
    w.app.desk.hold(true);
    w.all[0].change(all[1], |t| t.mark = WORKS);
    w.rest();
    assert_eq!(left(&w)[9..], ["  s0", "Shop 2, 0 1", "    s2", "    s1"]);
    w.app.desk.hold(false);
    w.rest();
    assert_eq!((&*left(&w)[8], &left(&w)[9..]), ("  s3", &["  s1", "  s0", "Shop 1", "    s2"].map(String::from)[..]));
    // Who looks for one that is folded away finds it.
    w.app.desk.fold_group("Shop");
    w.act();
    w.app.desk.unfold_to(all[2]);
    w.act();
    assert!(left(&w).contains(&"    s2".into()), "{:?}", left(&w));
    // Out of a group of the person's own and onto its folder, it is in that again.
    w.app.desk.put_in_group(all[2], Some("Launch"));
    w.rest();
    assert!(left(&w).contains(&"+Launch 1".into()) && !left(&w).contains(&"    s2".into()), "{:?}", left(&w));
    let shop = (0..).map_while(|i| w.app.desk.group(i)).position(|g| g.name == "Shop");
    w.put(Hold::Thing(all[2]), Onto::Group(shop));
    w.rest();
    assert!(left(&w).contains(&"    s2".into()), "{:?}", left(&w));
    // What works in no folder stays in Default, behind the eight.
    w.app.desk.close_project(site, true);
    w.app.desk.close_project(bare, true);
    w.rest();
    assert!(!left(&w).iter().any(|l| l.contains("Website") || l.contains("Bare")), "{:?}", left(&w));
}

#[test]
fn what_a_person_pins_stands_over_all_groups_until_they_take_the_pin_out() {
    let mut w = World::new(1);
    let all: Vec<_> = (0..10).map(|i| w.thread(0, &format!("s{i}"))).collect();
    for (i, id) in all.iter().enumerate() {
        w.all[0].change(*id, |t| t.touched += i as i64 * 1000);
    }
    w.rest();
    assert_eq!(left(&w)[1], "  s9");
    // The oldest, which was not even among the eight. Not one that waits goes above it, and the head does not count it.
    // That one stands where it stood.
    w.app.desk.pin(all[0], true);
    w.act();
    w.all[0].change(all[4], |t| t.mark = Mark::Asks);
    w.rest();
    assert_eq!(left(&w)[..4], ["  s0", "Default 1 0", "  s9", "  s8"]);
    assert_eq!(left(&w)[7], "  s4!");
    // Two of them stand as they were made: that one works or waits moves none.
    w.app.desk.pin(all[3], true);
    w.act();
    w.all[0].change(all[3], |t| t.mark = Mark::Asks);
    w.rest();
    assert_eq!(left(&w)[..4], ["  s0", "  s3!", "Default 1 0", "  s9"]);
    w.app.desk.pin(all[3], false);
    // In a group it is no longer, on this day and the next, and folding all of them leaves it there.
    w.app.desk.make_group("Launch");
    for id in [all[0], all[1], all[2]] {
        w.app.desk.put_in_group(id, Some("Launch"));
    }
    w.act();
    w.app.close_and_open(&mut w.all);
    w.rest();
    let at = left(&w).iter().position(|l| l == "Launch 2").unwrap();
    assert_eq!(left(&w)[at + 1..at + 3], ["    s2", "    s1"]);
    assert_eq!(left(&w).iter().filter(|l| l.ends_with(" s0")).count(), 1);
    w.app.desk.fold_default();
    w.rest();
    assert_eq!(left(&w)[..2], ["  s0", "+Default 2 0"]);
    w.app.desk.pin(all[0], false);
    w.act();
    w.rest();
    let at = left(&w).iter().position(|l| l == "Launch 3").unwrap();
    assert_eq!(left(&w)[at + 1..at + 4], ["    s2", "    s1", "    s0"]);
}

#[test]
fn a_pin_is_told_also_when_nothing_moves_for_it_and_when_another_computer_put_it_there() {
    let mut w = World::new(1);
    let [a, b] = ["a", "b"].map(|name| w.thread(0, name));
    w.all[0].change(b, |t| t.touched += 1000);
    w.rest();
    assert_eq!(left(&w)[..3], ["Default 0 0", "  b", "  a"]);
    w.app.shows.clear();
    w.app.desk.pin(b, true);
    w.act();
    assert!(w.app.shows.contains(&Show::Thing(b)), "{:?}", w.app.shows);
    w.app.desk.pin(b, false);
    w.rest();
    w.all[0].change(a, |t| t.pinned = true);
    w.rest();
    assert_eq!(left(&w)[..3], ["  a", "Default 0 0", "  b"]);
}

#[test]
fn what_is_no_session_stands_in_no_list_and_makes_its_session_wait() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    let shop = w.all[0].spaces()[0];
    let (page, shell) = (w.page(shop, "one.example", None), w.page(shop, "server", None));
    w.all[0].change(shell, |t| t.kind = Kind::Terminal { shell: None });
    w.rest();
    let ones = |w: &World| {
        let mut all: Vec<_> = left(w).into_iter().filter(|l| l.starts_with("  ") && !l.starts_with("   ")).collect();
        all.sort();
        all
    };
    // A page and a terminal by themselves are tabs, closed as well as open, and also when they need the person.
    assert_eq!(ones(&w), ["  a", "  b"]);
    w.app.desk.go(View::Thing(page));
    w.app.desk.go(View::Thing(shell));
    w.all[0].change(page, |t| t.mark = Mark::Asks);
    w.rest();
    assert_eq!(ones(&w), ["  a", "  b"]);
    assert!(w.app.desk.tabs().iter().any(|t| t.needs_you), "the tab says it");
    // Beside a session it is that one's: what it needs, the session waits for.
    w.app.desk.go(View::Thing(a));
    w.put(Hold::Thing(page), Onto::Pane(w.pane(View::Thing(a)), Side::Right));
    w.rest();
    assert_eq!(ones(&w), ["  a!", "  b"]);
    w.all[0].change(page, |t| t.mark = Mark::Seen);
    w.put(Hold::Thing(b), Onto::Pane(w.pane(View::Thing(a)), Side::Right));
    w.rest();
    // A second talk is not: since the look of 23 December every session has its line, also beside another one.
    assert_eq!(ones(&w), ["  a", "  b"]);
    w.all[0].change(b, |t| t.mark = Mark::Asks);
    w.rest();
    assert_eq!((ones(&w), &*left(&w)[0]), (vec!["  a".into(), "  b!".into()], "Default 1 0"));
    // Who helps it as well. It goes and comes with the one it helps: until 28 December it stood for itself once that was
    // settled, and to the person that was a helper that came out of nowhere. Only what it needs is still seen.
    w.all[0].change(b, |t| t.mark = Mark::Seen);
    let helper = w.thread(0, "helper");
    w.all[0].change(helper, |t| (t.from, t.mark) = (Some(a), Mark::Asks));
    w.rest();
    assert_eq!(ones(&w), ["  a!", "  b"]);
    w.all[0].change(helper, |t| t.mark = Mark::Seen);
    w.rest();
    w.app.desk.settle(a, true);
    w.rest();
    assert_eq!(ones(&w), ["  b"], "{:?}", left(&w));
    w.all[0].change(helper, |t| t.mark = Mark::Asks);
    w.rest();
    assert_eq!(ones(&w), ["  b", "  helper!"], "{:?}", left(&w));
}

/// The line that says "1 more" is as high as the one that it keeps back.
#[test]
fn one_more_stands_there_itself() {
    let mut w = World::new(1);
    (0..9).for_each(|i| _ = w.thread(0, &format!("s{i}")));
    w.rest();
    assert!(left(&w).len() == 10 && !left(&w).contains(&"1 more".into()), "{:?}", left(&w));
    w.thread(0, "s9");
    w.rest();
    assert_eq!(left(&w)[9], "2 more", "{:?}", left(&w));
}

#[test]
fn a_hundred_folders_stay_a_short_list_and_all_thirteen_at_work_are_in_it() {
    let mut w = World::new(1);
    let mut all = vec![];
    for i in 0..100 {
        let folder = w.all[0].space(&format!("Folder {i:02}"));
        all.push(w.all[0].thread(folder, &format!("s{i:02}")));
    }
    for (i, id) in all.iter().enumerate() {
        w.all[0].change(*id, |t| t.touched += i as Ms * 1000);
    }
    all[..13].iter().for_each(|id| w.all[0].change(*id, |t| t.mark = WORKS));
    w.rest();
    anew(&mut w);
    let short = left(&w);
    // Those of the thirteen are above, so the folders begin behind them.
    assert_eq!((&*short[0], &*short[1], &*short[13], &*short[14]), ("Default 0 13", "  s12", "  s00", "+Folder 13 1"));
    assert_eq!((short.len(), &**short.last().unwrap()), (21, "81 more folders"), "{short:?}");
    // One that needs the person is never behind that, also not the tenth.
    all[20..30].iter().for_each(|id| w.all[0].change(*id, |t| t.mark = Mark::Asks));
    w.rest();
    let asks = left(&w);
    assert_eq!((&*asks[0], asks.iter().filter(|l| l.ends_with('!')).count()), ("Default 10 13", 10));
    assert_eq!((&*asks[11], &*asks[23]), ("  s12", "  s00"));
    // A press shows all folders, and another only the first again.
    w.app.desk.more_folders();
    w.act();
    let whole = left(&w);
    assert_eq!(whole.len(), 1 + 23 + 77 + 1, "{whole:?}");
    w.app.desk.more_folders();
    w.act();
    assert_eq!(left(&w), asks);
    // One that is open shows, wherever it stands.
    w.app.desk.fold_group("Folder 77");
    w.act();
    assert!(left(&w).contains(&"    s77".into()), "{:?}", left(&w));
}

#[test]
fn a_session_put_in_its_own_folder_stays_there_in_tabs_and_after_settling() {
    let mut w = World::new(2);
    let (a, b) = (w.thread(0, "a"), w.thread(1, "b"));
    w.app.desk.put_in_group(a, Some("Shop"));
    w.app.desk.fold_group("Shop");
    w.app.desk.go(View::Thing(b));
    w.rest();
    let pane = w.app.desk.tab().unwrap().at;
    w.app.desk.put_down(Hold::Thing(a), Onto::Pane(pane, Side::Right));
    w.rest();
    assert!(left(&w).contains(&"    a".into()), "{:?}", left(&w));
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert!(left(&w).contains(&"    a".into()));
    let tab = w.app.desk.tab().unwrap().id;
    w.app.desk.close_tab(tab);
    w.rest();
    w.app.desk.open_beside([a].into());
    w.rest();
    assert!(left(&w).contains(&"    a".into()));
    w.app.desk.fold_group("Shop");
    w.app.desk.settle(a, true);
    w.rest();
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert!(left(&w).contains(&"+Shop 0".into()), "{:?}", left(&w));
    w.app.desk.drop_group("Shop");
    w.rest();
    assert!(w.app.desk.group(0).is_none());
}

#[test]
fn a_folder_keeps_its_heading_when_its_only_session_opens_in_another_window() {
    let mut w = World::new(1);
    let site = w.all[0].space("Website");
    let a = w.all[0].thread(site, "a");
    w.all[0].change(a, |t| t.touched = 1);
    let shop = w.all[0].spaces().into_iter().find(|id| *id != site).unwrap();
    for n in 0..8 {
        w.all[0].thread(shop, &format!("s{n}"));
    }
    w.rest();
    assert!(left(&w).contains(&"+Website 1".into()), "{:?}", left(&w));
    w.app.desk.open_beside([a].into());
    w.rest();
    assert!(left(&w).iter().any(|line| line.starts_with("+Website ")), "{:?}", left(&w));
}

#[test]
fn a_named_group_survives_an_away_computer_and_its_last_settled_session() {
    let mut w = World::new(2);
    let a = w.thread(1, "a");
    w.away(1);
    w.app.desk.make_group("Trip");
    w.act();
    w.app.link_anew(&mut w.all, 1);
    w.rest();
    w.app.desk.put_in_group(a, Some("Trip"));
    w.rest();
    w.app.desk.settle(a, true);
    w.rest();
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(w.app.desk.own_groups(), ["Trip"]);
    assert!(left(&w).contains(&"Trip 0".into()), "{:?}", left(&w));
}

#[test]
fn a_person_makes_groups_and_puts_sessions_of_any_computer_into_them() {
    let mut w = World::new(2);
    let (a, b, c) = (w.thread(0, "a"), w.thread(1, "b"), w.thread(0, "c"));
    w.rest();
    let ones = |w: &World| left(w).iter().filter(|l| l.starts_with("  ") && !l.starts_with("   ")).count();
    let groups =
        |w: &World| left(w).into_iter().filter(|l| !l.starts_with("  ") && !l.contains("Default")).collect::<Vec<_>>();
    assert_eq!((ones(&w), groups(&w)), (3, vec![]));
    // An empty one stays and is open, and a second one with the same name is another one.
    let made = w.app.desk.make_group("New group");
    assert_eq!(w.app.desk.make_group("New group"), "New group 2");
    assert_eq!(w.app.desk.make_group("Shop"), "Shop 2");
    w.app.desk.drop_group("New group 2");
    w.app.desk.drop_group("Shop 2");
    w.app.desk.rename_group(&made, " Launch ");
    w.rest();
    assert_eq!(groups(&w), ["Launch 0"]);
    // Dragged there from both computers, they are in Default no more. Where they work is still said.
    let at = |w: &World, name: &str| {
        (0..).map_while(|i| Some((i, w.app.desk.group(i)?))).find(|(_, g)| g.name == name).map(|(i, _)| i)
    };
    w.put(Hold::Thing(a), Onto::Group(at(&w, "Launch")));
    w.put(Hold::Thing(b), Onto::Group(at(&w, "Launch")));
    w.rest();
    assert_eq!((ones(&w), groups(&w)), (1, vec!["Launch 2".into()]));
    assert_eq!((w.app.desk.group_of(b), w.app.desk.group_of(c)), (at(&w, "Launch"), None));
    assert_eq!(w.app.desk.entry(a).unwrap().project, "Shop");
    // It is on the sessions, so that a restart and every other window find it, and folded it stays folded and says who
    // waits in it: that stands nowhere else.
    w.app.desk.fold_group("Launch");
    w.all[0].change(a, |t| t.mark = Mark::Asks);
    w.all[1].change(b, |t| t.mark = WORKS);
    w.act();
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!((&*left(&w)[0], groups(&w)), ("Default 0 0", vec!["+Launch 2, 1 1".into()]));
    w.all[0].change(a, |t| t.mark = Mark::Seen);
    w.all[1].change(b, |t| t.mark = Mark::Seen);
    w.app.desk.fold_group("Launch");
    // Another name keeps what is in it, and that it is open.
    w.app.desk.rename_group("Launch", "Autumn");
    w.rest();
    assert_eq!(groups(&w), ["Autumn 2"]);
    // Rows alone could be a move or an older window. Only the rename record retires the name.
    w.app.flush();
    let mut remote = Desk::open([("taste".into(), w.app.disk["taste"].clone())], w.app.now + 100, [8; 16]);
    remote.rename_group("Autumn", "Winter");
    remote.take();
    let rename = remote.shares("taste", &[]).unwrap();
    for (host, id) in [(0, a), (1, b)] {
        w.all[host].change(id, |t| t.group = Some("Winter".into()));
    }
    w.rest();
    assert_eq!(groups(&w), ["Autumn 0", "+Winter 2"]);
    w.app.desk.hear_shared("taste", &rename);
    w.rest();
    assert_eq!(groups(&w), ["+Winter 2"]);
    // The last one leaves, and the group is still there.
    w.put(Hold::Thing(a), Onto::Group(None));
    w.put(Hold::Thing(b), Onto::Group(None));
    w.rest();
    assert_eq!((ones(&w), groups(&w)), (3, vec!["+Winter 0".into()]));
    // It goes when the person says so, and nothing goes with it.
    w.app.desk.put_in_group(c, Some("Winter"));
    w.rest();
    w.app.desk.drop_group("Winter");
    w.rest();
    assert_eq!((ones(&w), groups(&w)), (3, vec![]));
}

/// "This computer" was another one on each of them. Away and after a new start of the window it is told the same.
#[test]
fn each_computer_has_its_own_name_and_is_drawn_as_what_it_is_also_where_one_sits() {
    let mut w = World::new(2);
    (w.all[0].me.name, w.all[0].me.laptop) = ("MacBook Pro".into(), true);
    let (here, there) = (w.thread(0, "here"), w.thread(1, "there"));
    w.app.link_anew(&mut w.all, 0);
    w.rest();
    let says =
        |w: &World| [here, there].map(|id| w.app.desk.entry(id).map(|it| (it.on.to_owned(), it.laptop)).unwrap());
    let each = [("MacBook Pro".into(), true), ("PC 1".into(), false)];
    assert_eq!(says(&w), each);
    assert_eq!(w.app.desk.computer_for(here).unwrap().name, "MacBook Pro");
    w.app.close_and_open(&mut w.all);
    assert_eq!(says(&w), each, "before one of them answered again");
}

/// "Should have shortened nicknames for environments."
#[test]
fn a_computer_has_a_short_name_by_itself_or_the_one_i_give_it() {
    let mut w = World::new(3);
    for (at, name, system, laptop) in [
        (0, "MacBook Pro", "macos", true),
        (1, "DESKTOP-AB12CD3", "windows", false),
        (2, "DESKTOP-EF45GH6", "windows", false),
    ] {
        (w.all[at].me.name, w.all[at].me.system, w.all[at].me.laptop) = (name.into(), system.into(), laptop);
    }
    (0..3).for_each(|at| _ = w.all[at].make_nova());
    let all = [0, 1, 2].map(|at| w.thread(at, "a"));
    (0..3).for_each(|at| w.app.link_anew(&mut w.all, at));
    w.rest();
    let says = |w: &World| all.map(|id| w.app.desk.entry(id).unwrap().nick);
    let mut pcs = says(&w)[1..].to_vec();
    pcs.sort();
    assert_eq!((&*says(&w)[0], pcs), ("MacBook", vec!["Desktop".into(), "Desktop 2".into()]));
    let at = w.app.desk.host_of(all[2].0).unwrap();
    w.app.desk.call(at, " Attic ");
    assert_eq!((&*says(&w)[1], &*says(&w)[2]), ("Desktop", "Attic"), "at once, and the other one is alone of its kind");
    w.rest();
    w.app.close_and_open(&mut w.all);
    assert_eq!(says(&w)[2], "Attic", "before one of them answered again");
    w.app.desk.call(at, "");
    w.rest();
    assert_ne!(says(&w)[2], "Attic");
    // What I say goes before what came by itself, also at the newer one.
    let newer = 1 + usize::from(says(&w)[2] == "Desktop 2");
    let at = w.app.desk.host_of(all[newer].0).unwrap();
    w.app.desk.call(at, "Desktop");
    w.rest();
    assert_eq!((&*says(&w)[newer], &*says(&w)[3 - newer]), ("Desktop", "Desktop 2"));
    assert!(says(&w).iter().all(|it| it.chars().count() <= 10));
}

/// "Let you customize them, just add different colors."
#[test]
fn nova_looks_the_same_on_all_my_computers() {
    let mut w = World::new(2);
    let novas = [0, 1].map(|at| w.all[at].make_nova());
    (0..2).for_each(|at| w.app.link_anew(&mut w.all, at));
    w.rest();
    assert_eq!(w.app.desk.face(), None);
    let all = |w: &World| {
        novas.map(|id| w.app.desk.thing(id).unwrap().face.as_ref().map(|it| it.color.clone()).unwrap_or_default())
    };
    w.app.desk.look_like("blue", "round");
    assert_eq!(w.app.desk.face().map(|it| &*it.shape), Some("round"), "at once");
    w.rest();
    assert_eq!(all(&w), ["blue"; 2]);
    w.app.close_and_open(&mut w.all);
    assert_eq!(all(&w), ["blue"; 2], "and after a new start");
    // One is away while another one is chosen here.
    w.app.cut(&mut w.all, 1);
    w.app.now += 1_000;
    w.app.desk.time(w.app.now);
    w.app.desk.look_like("green", "soft");
    w.rest();
    assert_eq!(all(&w), ["green"; 2]);
}

/// The other window knows nothing of the computer that is away, so nobody told that one.
#[test]
fn a_computer_that_was_away_gets_the_newer_face_when_it_is_back() {
    for newer in [0, 1] {
        let mut w = World::new(2);
        let novas = [0, 1].map(|at| w.all[at].make_nova());
        (0..2).for_each(|at| w.app.link_anew(&mut w.all, at));
        w.rest();
        let face = |color: &str, at| Some(nova_model::Face { color: color.into(), shape: "round".into(), at });
        w.app.cut(&mut w.all, 1);
        w.all[1 - newer].change(novas[1 - newer], |t| t.face = face("pink", 1_000));
        w.all[newer].change(novas[newer], |t| t.face = face("green", 2_000));
        w.rest();
        assert_eq!(
            novas.map(|id| w.app.desk.thing(id).unwrap().face.as_ref().map(|it| it.color.clone()).unwrap_or_default()),
            ["green"; 2],
            "newer on {newer}"
        );
        assert_eq!(w.app.desk.face().map(|it| &*it.color), Some("green"));
    }
}

fn tidies(w: &World, novas: [ThingId; 2]) -> [Option<u32>; 2] {
    novas.map(|id| w.app.desk.thing(id).unwrap().tidy.map(|it| it.hours))
}

fn two_novas() -> (World, [ThingId; 2]) {
    let mut w = World::new(2);
    let novas = [0, 1].map(|at| w.all[at].make_nova());
    (0..2).for_each(|at| w.app.link_anew(&mut w.all, at));
    w.rest();
    (w, novas)
}

/// How long sessions and tabs are left alone, as each computer has it.
fn both(w: &World, novas: [ThingId; 2]) -> [Option<(u32, u32)>; 2] {
    novas.map(|id| w.app.desk.thing(id).unwrap().tidy.map(|it| (it.hours, it.tabs())))
}

#[test]
fn after_how_long_tabs_close_and_sessions_settle_are_two_choices_for_all_my_computers() {
    let (mut w, novas) = two_novas();
    let is = |w: &World, key: &str| w.app.desk.setting(key).unwrap();
    let all = |w: &World, key: &str| is(w, key).all.iter().map(|it| it.1.clone()).collect::<Vec<_>>();
    assert_eq!(all(&w, "tidy-tabs"), ["Never", "6 hours", "12 hours", "1 day", "3 days", "1 week"]);
    assert_eq!(all(&w, "tidy-sessions"), ["Never", "1 day", "3 days", "1 week", "2 weeks", "1 month"]);
    assert_eq!(is(&w, "tidy-tabs").name, "Close tabs not used for");
    assert_eq!(is(&w, "tidy-sessions").name, "Settle sessions not used for");
    let now = |w: &World| [&*is(w, "tidy-tabs").now, &*is(w, "tidy-sessions").now].map(str::to_owned);
    assert_eq!((now(&w), both(&w, novas)), (["12", "0"].map(str::to_owned), [None; 2]), "as it came");
    assert!(w.app.desk.set("tidy-sessions", "2 weeks"));
    assert_eq!(now(&w), ["12", "336"], "at once, and the other one stays");
    w.rest();
    assert_eq!(both(&w, novas), [Some((336, 12)); 2]);
    assert!(w.app.desk.set("tidy-tabs", "3 days"));
    w.rest();
    assert_eq!(both(&w, novas), [Some((336, 72)); 2]);
    w.app.close_and_open(&mut w.all);
    assert_eq!((now(&w), both(&w, novas)), (["72", "336"].map(str::to_owned), [Some((336, 72)); 2]));
    // One is away while it is chosen here.
    w.app.cut(&mut w.all, 1);
    w.app.now += 1_000;
    w.app.desk.time(w.app.now);
    assert!(w.app.desk.set("tidy-tabs", "never"));
    w.rest();
    assert_eq!(both(&w, novas), [Some((336, 0)); 2]);
}

#[test]
fn whoever_chose_once_for_both_keeps_that_for_both() {
    let (mut w, novas) = two_novas();
    (0..2).for_each(|at| w.all[at].change(novas[at], |t| t.tidy = Some(Tidy { hours: 6, tabs: None, at: 1_000 })));
    w.rest();
    let is = |w: &World, key: &str| w.app.desk.setting(key).unwrap();
    assert_eq!((&*is(&w, "tidy-tabs").now, &*is(&w, "tidy-sessions").now), ("6", "6"));
    // It is no choice any more, and stands there as long as it holds.
    assert_eq!(is(&w, "tidy-sessions").says("6"), "6 hours");
    assert!(w.app.desk.set("tidy-tabs", "1 day"));
    w.rest();
    assert_eq!(both(&w, novas), [Some((6, 24)); 2]);
    assert!(w.app.desk.set("tidy-sessions", "1 month"));
    w.rest();
    assert_eq!(both(&w, novas), [Some((720, 24)); 2]);
    assert!(!is(&w, "tidy-sessions").all.iter().any(|it| it.1 == "6 hours"));
}

/// The other window knows nothing of the computer that is away, so nobody told that one.
#[test]
fn a_computer_that_was_away_tidies_up_as_was_chosen_last_when_it_is_back() {
    for newer in [0, 1] {
        let (mut w, novas) = two_novas();
        w.app.cut(&mut w.all, 1);
        w.all[1 - newer].change(novas[1 - newer], |t| t.tidy = Some(Tidy { hours: 6, tabs: None, at: 1_000 }));
        w.all[newer].change(novas[newer], |t| t.tidy = Some(Tidy { hours: 0, tabs: None, at: 2_000 }));
        w.rest();
        assert_eq!(tidies(&w, novas), [Some(0); 2], "newer on {newer}");
    }
}

/// It refuses what it has no word for, and is asked again each time that it is reached.
#[test]
fn an_older_computer_that_cannot_tidy_up_is_named_there_and_nowhere_else() {
    let (mut w, novas) = two_novas();
    w.all[1].old = true;
    assert_eq!(w.app.desk.setting("tidy-sessions").unwrap().about, "");
    w.app.notes.clear();
    assert!(w.app.desk.set("tidy-sessions", "1 day"));
    w.rest();
    assert_eq!(tidies(&w, novas), [Some(24), None]);
    assert_eq!(w.app.desk.setting("tidy-sessions").unwrap().about, "Update Nova on PC 1 first");
    w.away(1);
    w.rest();
    assert_eq!(w.app.notes, [""; 0], "one is not told so again and again");
    w.away(1);
    w.all[1].old = false;
    w.rest();
    assert_eq!((tidies(&w, novas), &*w.app.desk.setting("tidy-sessions").unwrap().about), ([Some(24); 2], ""));
}

/// One press puts it where its agent works. The project of that folder is made once, whatever it is called later.
#[test]
fn a_session_says_where_its_agent_works_and_goes_into_the_project_of_that_folder() {
    let mut w = World::new(2);
    let (a, b, far) = (w.thread(0, "a"), w.thread(0, "b"), w.thread(1, "far"));
    let project = |w: &World, id| w.app.desk.entry(id).unwrap().project.to_owned();
    let space = |w: &World, id| w.app.desk.thing(id).unwrap().workspace;
    for (at, id, folder) in [(0, a, r"C:\code\pay-app"), (0, b, "c:/code/pay-app/"), (1, far, r"C:\code\pay-app")] {
        assert_eq!((w.app.desk.elsewhere(id), &*project(&w, id)), (None, "Shop"));
        w.all[at].change(id, |t| t.works = Some(folder.into()));
    }
    w.rest();
    assert_eq!([a, b, far].map(|id| project(&w, id)), ["pay-app"; 3]);
    assert_eq!([a, far].map(|id| w.app.desk.entry(id).unwrap().on), ["PC 0", "PC 1"], "each by its own name");
    let before = w.app.desk.projects().len();
    w.app.desk.move_to_its_work(a);
    w.rest();
    assert_eq!((w.app.desk.elsewhere(a), &*project(&w, a)), (None, "pay-app"));
    let made = space(&w, a);
    w.app.desk.rename_project(made, "Payments");
    w.rest();
    assert_eq!(w.app.desk.elsewhere(b), Some((Some(made), "Payments")));
    w.app.desk.move_to_its_work(b);
    // The same path on another computer is another folder.
    w.app.desk.move_to_its_work(far);
    w.rest();
    assert_eq!([a, b, far].map(|id| project(&w, id)), ["Payments", "Payments", "pay-app"]);
    assert_eq!((space(&w, b), w.app.desk.projects().len()), (made, before + 2));
    // There is nothing to move once it is there.
    w.app.desk.move_to_its_work(b);
    w.rest();
    assert_eq!((space(&w, b), w.app.desk.projects().len()), (made, before + 2));
}

/// A choice goes with what was chosen. Who begins behind a session of a folder that is off the list stays in that folder, and
/// the box says so.
#[test]
fn a_new_session_begins_in_the_folder_that_its_box_names() {
    let ways = [
        ("nobody chose", "Shop"),
        ("chosen", "tea"),
        ("chosen, then off the list", "Shop"),
        ("behind one of its own", "tea"),
    ];
    for (way, name) in ways {
        let mut w = World::new(1);
        let tea = w.app.desk.project_for(0, "/code/tea".into());
        w.rest();
        let its = w.all[0].thread(tea, "its");
        w.rest();
        if way == "behind one of its own" {
            w.app.desk.go(View::Thing(its));
            w.rest();
        }
        let new = w.app.desk.new_tab(Strip::Agent);
        if way.starts_with("chosen") {
            w.app.desk.choose_project(new, tea);
        }
        if way.contains("off") || way.contains("own") {
            w.app.desk.close_project(tea, true);
        }
        w.rest();
        let named = w.app.desk.goes_into(new).map(|it| it.id);
        w.app.desk.typed(new, "Boil it");
        w.app.desk.send(new, None);
        w.rest();
        let space = w.app.desk.thing(new).expect("it began").workspace;
        let shop = w.all[0].spaces().into_iter().find(|it| *it != tea);
        assert_eq!(Some(space), if name == "tea" { Some(tea) } else { shop }, "{way}");
        assert_eq!(named, Some(space), "{way}: what the box says");
    }
}

/// Nova tells its own folder by what it is. A person can call one of theirs by any word.
#[test]
fn a_folder_that_is_called_no_project_is_read_by_its_own_name() {
    let mut w = World::new(1);
    let theirs = w.app.desk.project_for(0, format!("/code/{}", words::NO_PROJECT));
    let own = w.all[0].space(words::FIRST_SPACE);
    w.rest();
    let all = [(theirs, "theirs"), (own, "own")].map(|(space, name)| w.all[0].thread(space, name));
    w.rest();
    let foot = |id| {
        let all = w.app.desk.numbers_of(id);
        all.into_iter().find(|it| it.fact == nova_desk::Fact::Folder).map(|it| it.words)
    };
    assert_eq!(all.map(foot), [Some(words::NO_PROJECT.into()), Some(words::FIRST_SPACE.into())]);
}

#[test]
fn a_folder_gets_another_name_and_leaves_the_list_and_its_sessions_stay() {
    let mut w = World::new(1);
    let site = w.all[0].space("Website");
    let (a, c) = (w.thread(0, "a"), w.all[0].thread(site, "c"));
    w.app.desk.go(View::Thing(c));
    w.rest();
    w.app.desk.put_in_group(a, Some("Website"));
    w.rest();
    // The other one that works there stands in Default, and nothing stands twice.
    assert!(left(&w).contains(&"+Website 1".into()) && left(&w).contains(&"  c".into()), "{:?}", left(&w));
    w.app.desk.rename_group("Website", "Site");
    w.rest();
    assert_eq!(
        (w.app.desk.thing(a).unwrap().group.as_deref(), w.app.desk.entry(c).unwrap().project),
        (Some("Site"), "Site")
    );
    assert!(left(&w).contains(&"+Site 1".into()), "{:?}", left(&w));
    // Off the list: its sessions stay, and the one that was only put there is back in Default.
    w.app.desk.drop_group("Site");
    w.rest();
    assert_eq!(w.app.desk.thing(a).unwrap().group, None);
    let all = left(&w);
    assert!(
        all.contains(&"  c".into()) && all.contains(&"  a".into()) && !all.iter().any(|l| l.contains("Site")),
        "{all:?}"
    );
}

/// The owner, 25 December: "it could minimize to just icons or letters on the side rail as one column".
#[test]
fn a_key_makes_the_list_slim_and_whole_as_wide_as_it_was_and_it_is_so_the_next_time() {
    let mut w = World::new(1);
    let (till, address) = (w.thread(0, "Fix the till"), w.thread(0, "Fix the address"));
    w.app.desk.make_left(Some(340));
    w.rest();
    assert_eq!(w.app.desk.letters(till), "", "nobody asks for them while the names stand there");
    w.app.desk.run(Command::List);
    w.act();
    let two = |w: &World| [till, address].map(|it| w.app.desk.letters(it).to_owned());
    assert_eq!((w.app.desk.slim(), two(&w)), (true, ["Fi".into(), "Fa".into()]));
    // Another order is no reason for other letters.
    w.all[0].change(address, |t| t.mark = Mark::Asks);
    w.rest();
    assert_eq!(two(&w), ["Fi", "Fa"]);
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!((w.app.desk.slim(), two(&w)), (true, ["Fi".into(), "Fa".into()]));
    // A title can arrive after the answer, without another change of state or order.
    w.all[0].change(address, |t| t.name = "tea".into());
    w.rest();
    assert_eq!(w.app.desk.entry(address).unwrap().name, "tea");
    assert_eq!(two(&w), ["Fi", "Te"]);
    w.app.desk.run(Command::List);
    assert_eq!((w.app.desk.slim(), w.app.desk.left_wide()), (false, Some(340)));
}

/// 25 December: "I wanted to put them under my own group."
#[test]
fn what_begins_in_a_folder_goes_where_the_person_stands() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    w.app.desk.go(View::Thing(a));
    w.app.desk.put_in_group(a, Some("Launch"));
    w.rest();
    let before = left(&w);
    let folder = w.app.desk.project_for(0, "C:/tea".into());
    w.app.desk.project_for(0, "C:/coffee".into());
    w.rest();
    assert_eq!(left(&w), before, "no group came with them");
    let here = w.app.desk.group_here();
    assert_eq!(here.as_deref(), Some("Launch"));
    let new = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_project(new, folder);
    w.app.desk.choose_group(new, here);
    w.app.desk.typed(new, "make tea");
    w.app.desk.send(new, None);
    w.act();
    w.rest();
    let it = w.app.desk.thing(new).expect("it began");
    assert_eq!((it.group.as_deref(), it.workspace), (Some("Launch"), folder));
    assert_eq!(left(&w).iter().filter(|l| !l.starts_with("  ")).count(), 2, "{:?}", left(&w));
}

#[test]
fn nothing_moves_at_the_left_while_the_pointer_is_over_it() {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    let all: Vec<_> = (0..10).map(|i| w.all[0].thread(shop, &format!("s{i}"))).collect();
    for (i, id) in all.iter().enumerate() {
        w.all[0].change(*id, |t| t.moment = Some(1_000_000 + i as Ms * 1000));
    }
    w.app.desk.fold_group("Shop");
    w.rest();
    anew(&mut w);
    let first = |w: &World| (left(w)[1].clone(), left(w).into_iter().find(|l| l.starts_with("    ")).unwrap());
    assert_eq!(first(&w), ("  s9".into(), "    s1".into()));
    let before = left(&w);
    w.app.desk.hold(true);
    // The last one of the folder, and one in Default.
    w.all[0].change(all[0], |t| t.moment = Some(4_000_000));
    w.all[0].change(all[5], |t| t.moment = Some(3_000_000));
    w.rest();
    assert_eq!(left(&w), before);
    w.app.desk.hold(false);
    w.act();
    assert_eq!(left(&w)[1..4], ["  s0", "  s5", "  s9"], "they wrote there: {:?}", left(&w));
}

#[test]
fn a_press_on_pin_moves_the_line_at_once_also_under_the_pointer() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    w.rest();
    let shown = |w: &World| {
        let over = w.app.desk.left().iter().position(|l| matches!(l, Left::Default { .. })).unwrap();
        let ids = w.app.desk.left().iter().filter_map(|l| if let Left::One(id) = l { Some(*id) } else { None });
        (over, ids.collect::<Vec<_>>())
    };
    assert_eq!(shown(&w), (0, vec![b, a]));
    w.app.desk.hold(true);
    w.app.desk.pin(b, true);
    w.rest();
    assert_eq!(shown(&w), (1, vec![b, a]), "it stands on top now");
    w.app.desk.pin(b, false);
    w.rest();
    assert_eq!(shown(&w).0, 0, "and is back in its group");
    w.app.desk.fold_default();
    w.rest();
    assert_eq!(shown(&w), (0, vec![]), "which hides it when it folds");
}

#[test]
fn every_agent_is_there_to_be_managed_who_waits_first_then_who_works_then_the_others() {
    const MINUTE: Ms = 60_000;
    let mut w = World::new(2);
    let [works, waits, old, new, over] = ["Works", "Waits", "Old", "New", "Over"].map(|name| w.thread(0, name));
    let (helper, far) = (w.thread(0, "Helper"), w.thread(1, "Far"));
    let now = w.app.now + 60 * MINUTE;
    let on = Mark::Working { work: Work::Think };
    let times = |from: Ms, waits| Times {
        last: vec![times::Stretch { from: now - from * MINUTE, until: None, waits }],
        ..Times::default()
    };
    let mut set = |at: usize, thing, mark: Mark, ago: Ms, times: Times| {
        w.all[at].now = now;
        w.all[at].change(thing, |t| (t.mark, t.touched, t.times) = (mark, now - ago * MINUTE, times));
    };
    set(0, works, on, 1, times(20, false));
    set(0, waits, Mark::Asks, 30, times(25, true));
    set(0, old, Mark::Seen, 50, Times::default());
    set(0, new, Mark::Fresh, 5, Times::default());
    set(0, over, Mark::Seen, 2, Times::default());
    set(0, helper, on, 3, times(3, false));
    set(1, far, on, 2, times(9, false));
    w.all[0].change(helper, |t| t.from = Some(works));
    w.all[0].change(over, |t| t.settled = true);
    w.rest();
    w.app.desk.time(now);
    // A helper is one of them, on whichever computer, and what is settled is over.
    assert_eq!(w.app.desk.all_agents(), [waits, works, far, helper, new, old]);
    let since = |id| w.app.desk.since(id).map(|at| (now - at) / MINUTE);
    assert_eq!([works, waits, old, far].map(since), [Some(20), Some(25), Some(50), Some(9)]);
}

#[test]
fn a_server_is_added_by_a_text_that_is_kept_nowhere_and_its_switch_shows_at_once() {
    let mut w = World::new(1);
    let secret = "npx mail-server --key s3cr3t";
    w.app.desk.add_server(secret, true);
    assert_eq!(w.app.desk.added, Some(Added::Asked));
    w.act();
    w.app.flush();
    let all: String = w.app.disk.values().map(|bytes| String::from_utf8_lossy(bytes)).collect();
    assert!(!all.contains("s3cr3t"), "it is on the disk: {all}");
    let id = ServerId(uuid::Uuid::from_u128(5));
    let it = Server {
        id,
        rev: 0,
        name: "mail".into(),
        reach: servers::Reach::Program { command: "npx".into(), args: vec![] },
        keys: vec![],
        login: None,
        on: true,
        not_in: vec![],
        works: servers::Works::Yes,
        tools: vec![],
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
    w.all[0].write(vec![Fact::Server(it)], vec![]);
    w.rest();
    assert_eq!(w.app.desk.servers().len(), 1);
    w.app.desk.do_server(servers::DoServer::Switch { id, on: false });
    assert!(!w.app.desk.server(id).unwrap().on, "before the host has answered");
    w.app.desk.do_server(servers::DoServer::Drop { id });
    assert!(w.app.desk.servers().is_empty());
}

#[test]
fn an_errand_is_answered_where_it_was_given_though_the_person_talks_with_another_nova() {
    let mut w = World::new(2);
    let [here, there] = [0, 1].map(|at| w.all[at].make_nova());
    w.rest();
    let id = ErrandId(uuid::Uuid::from_u128(78));
    let state = Stands::Waits("Black or white?".into());
    let it = Errand { id, rev: 0, what: "Lamps".into(), thing: None, state, made: 1, touched: 2 };
    w.all[1].write(vec![Fact::Errand(it)], vec![]);
    let now = w.app.now;
    w.all[0].change(here, |t| (t.mark, t.touched) = (Mark::Seen, now));
    w.rest();
    assert_eq!(w.app.desk.nova(), Some(here));
    assert_eq!(w.app.desk.nova_of(id), Some(there));
}

#[test]
fn an_errand_that_waits_needs_the_person_though_nothing_else_changed() {
    let mut w = World::new(1);
    let mut set = |state| {
        let id = ErrandId(uuid::Uuid::from_u128(77));
        let it = Errand { id, rev: 0, what: "December back".into(), thing: None, state, made: 1, touched: 2 };
        w.all[0].write(vec![Fact::Errand(it)], vec![]);
        w.rest();
        w.app.desk.needs().to_vec()
    };
    assert_eq!(set(Stands::AtIt), []);
    assert_eq!(set(Stands::Waits("Over the old one?".into())).len(), 1);
    assert_eq!(set(Stands::AtIt), []);
}

/// Who comes back to Nova's talk has on top what it did meanwhile, three at most, what waits first. Reading it puts it away.
#[test]
fn who_was_away_sees_on_top_what_nova_did_meanwhile() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    w.rest();
    w.app.now += 60_000;
    w.app.desk.time(w.app.now);
    w.app.desk.go(View::Thing(nova));
    w.app.desk.somebody_is_here();
    w.rest();
    let hour = 3_600_000;
    let errand = |w: &mut World, n: u128, what: &str, state: Stands, touched: Ms| {
        let it = Errand {
            id: ErrandId(uuid::Uuid::from_u128(n)),
            rev: 0,
            what: what.into(),
            thing: None,
            state,
            made: 1,
            touched,
        };
        w.all[0].write(vec![Fact::Errand(it)], vec![]);
        w.rest();
    };
    let left = w.app.now;
    errand(&mut w, 1, "before", Stands::Done("Seen".into()), left - 1_000);
    w.app.desk.focus(false);
    for (n, what) in ["hotel", "taxes", "piano"].into_iter().enumerate() {
        errand(&mut w, 10 + n as u128, what, Stands::Done(format!("{what} is found")), left + (n as Ms + 1) * 60_000);
    }
    errand(&mut w, 20, "lamps", Stands::Waits("Black or white?".into()), left + 30_000);
    errand(&mut w, 21, "garden", Stands::AtIt, left + 40_000);
    w.app.now += hour;
    w.app.desk.time(w.app.now);
    assert_eq!(w.app.desk.back(), (vec![], 0), "not before somebody is there");
    w.app.desk.focus(true);
    let (all, more) = w.app.desk.back();
    let says: Vec<_> = all.iter().map(|it| (&*it.what, &*it.came, it.waits)).collect();
    assert_eq!(
        says,
        [("Lamps", "Black or white?", true), ("Piano", "piano is found", false), ("Taxes", "taxes is found", false)]
    );
    assert_eq!(more, 1);
    // What comes from now on is said in the talk, and a short look elsewhere is no absence.
    errand(&mut w, 30, "late", Stands::Done("Now".into()), left + hour + 5_000);
    assert_eq!(w.app.desk.back().1, 1);
    w.app.desk.back_read();
    w.app.desk.focus(false);
    w.app.now += 60_000;
    w.app.desk.time(w.app.now);
    w.app.desk.focus(true);
    assert_eq!(w.app.desk.back(), (vec![], 0));
}

/// One press is enough, also when the program takes its time, and it shows at once.
#[test]
fn a_stop_is_said_once_and_shows_until_the_turn_has_ended() {
    let mut w = World::new(1);
    let thing = w.thread(0, "Payments");
    w.all[0].change(thing, |t| t.mark = Mark::Asks);
    let kind = AskKind::Choice { options: vec![], many: false, free: true };
    let (id, text) = (AskId::new(), "Which one?".into());
    w.all[0].add(
        thing,
        Body::Ask(Ask {
            id,
            kind,
            text,
            why: String::new(),
            window: None,
            needs: None,
            would: None,
            helper: None,
            wants: nova_model::Wants::Word,
            state: AskState::Open,
        }),
    );
    w.rest();
    assert_eq!(w.app.desk.questions(thing).len(), 1);
    w.app.desk.stop(thing);
    w.app.desk.stop(thing);
    let says = |w: &World| (w.app.desk.paper(thing).stopping, w.app.desk.around(thing).now.map(|now| now.1));
    assert_eq!(says(&w), (true, Some("Stopping".into())));
    assert!(w.app.desk.questions(thing).is_empty(), "its question counts no more");
    let stops = w.app.desk.take().iter().filter(|out| format!("{out:?}").contains("Stop {")).count();
    assert!(stops <= 1, "{stops}");
    w.all[0].change(thing, |t| t.mark = Mark::Stopped);
    w.rest();
    assert_eq!(says(&w), (false, None));
    // The next turn has nothing to do with it.
    w.all[0].change(thing, |t| t.mark = Mark::Working { work: Work::Think });
    w.rest();
    assert!(!w.app.desk.stopping(thing) && w.app.desk.paper(thing).stops);
}

#[test]
fn a_browser_return_is_offered_once_on_the_computer_that_asked() {
    use nova_model::servers::{AskServer, DoServer, Login, Visit};
    let mut w = World::new(2);
    let row = |id: ServerId| Server {
        id,
        rev: 0,
        name: "orchard".into(),
        reach: servers::Reach::Address("https://fruit.invalid/mcp".into()),
        keys: vec![],
        login: Some(Login::Needed),
        on: true,
        not_in: vec![],
        works: servers::Works::No("Sign in".into()),
        tools: vec![],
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
    let (local, other) = (ServerId::new(), ServerId::new());
    w.all[0].write(vec![Fact::Server(row(local))], vec![]);
    w.all[1].write(vec![Fact::Server(row(other))], vec![]);
    w.rest();
    let d = &mut w.app.desk;
    d.sign_in(other, &road(0));
    d.sign_in(local, &road(0));
    d.sign_in(local, &road(0));
    let asks: Vec<_> = d
        .take()
        .into_iter()
        .filter_map(|out| match out {
            Out::Say { road, up: Up::Get { id, get: Get::Server(AskServer::SignIn { server }) } } => {
                Some((road, id, server))
            }
            _ => None,
        })
        .collect();
    assert_eq!(asks.len(), 1);
    let (here, id, server) = &asks[0];
    assert_eq!((here, *server), (&road(0), local));
    let mut waiting = row(local);
    waiting.login = Some(Login::Waiting);
    waiting.works = servers::Works::Trying;
    w.all[0].write(vec![Fact::Server(waiting)], vec![]);
    w.rest();
    let visit = Visit(format!("https://fruit.invalid/allow?state={}", uuid::Uuid::now_v7()));
    let reply = Down::Got { id: *id, got: Ok(Got::Visit(visit.clone())) };
    let d = &mut w.app.desk;
    d.hear(&road(1), reply.clone());
    assert!(d.take_visit().is_none(), "the other computer cannot answer for this one");
    d.hear(here, reply.clone());
    d.hear(here, reply);
    assert_eq!(d.take_visit(), Some((local, visit.clone())));
    assert_eq!(d.take_visit(), None);
    d.do_server(DoServer::SignOut { id: local });
    assert_eq!(d.server(local).unwrap().login, Some(Login::Needed));
    w.app.flush();
    assert!(w.app.disk.values().all(|b| !String::from_utf8_lossy(b).contains(&visit.0)));
}

/// The tab with the Allow of a service is only the person's: Nova hears neither which service nor what stands there, and
/// neither closes it nor puts anything beside it. It is not kept, and the tab before it is in front after a restart.
#[test]
fn nova_has_no_hand_in_the_tab_where_i_let_a_service_in() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    w.app.desk.go(View::Thing(a));
    let id = ServerId::new();
    w.app.desk.opens_allow(id);
    let tab = View::Allow(id);
    for deed in [Deed::Close, Deed::Beside, Deed::Below] {
        let what = (deed != Deed::Close).then_some(b);
        assert!(!w.nova_does(deed, what, None, "").0, "{deed:?}");
        assert_eq!(w.app.desk.front(), tab);
    }
    w.nova_does(Deed::Tab, Some(b), None, "");
    w.app.desk.go(View::Thing(b));
    let (ok, said) = w.nova_does(Deed::Show, Some(a), None, "");
    assert!(ok && said.contains("a sign-in of the person") && !said.contains(&id.to_string()), "{said}");
    w.nova_does(Deed::Close, None, None, "others");
    assert!(w.app.desk.has_tab(tab), "the others are closed, and not this one");
    w.app.desk.opens_allow(id);
    assert_eq!(w.app.desk.front(), tab);
    w.app.flush();
    w.app.die();
    w.rest();
    assert!(!w.app.desk.has_tab(tab));
    assert_eq!(w.app.desk.front(), View::Thing(a));
}

/// The page Connections is not kept, as an older Nova does not know it. All else is, also while it is in front.
#[test]
fn the_page_connections_takes_no_tab_with_it_over_a_restart() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    w.app.desk.go(View::Connections);
    w.rest();
    w.app.desk.go(View::Thing(a));
    w.app.desk.go(View::Thing(b));
    assert!(w.app.desk.has_tab(View::Connections));
    w.rest();
    w.app.flush();
    w.app.die();
    w.rest();
    assert!(!w.app.desk.has_tab(View::Connections));
    assert!(w.app.desk.has_tab(View::Thing(a)) && w.app.desk.has_tab(View::Thing(b)));
    assert_eq!(w.app.desk.front(), View::Thing(b), "what was in front");
}

/// Signed out and in again at once: the address comes before the engine has said that it knows of either.
#[test]
fn a_browser_return_that_is_faster_than_the_row_is_not_lost_and_one_that_was_cancelled_never_opens() {
    use nova_model::servers::{AskServer, DoServer, Login, Visit};
    let mut w = World::new(1);
    let id = ServerId::new();
    let row = Server {
        id,
        rev: 0,
        name: "orchard".into(),
        reach: servers::Reach::Address("https://fruit.invalid/mcp".into()),
        keys: vec![],
        login: Some(Login::Saved),
        on: true,
        not_in: vec![],
        works: servers::Works::Yes,
        tools: vec![],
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
    w.all[0].write(vec![Fact::Server(row)], vec![]);
    w.rest();
    let d = &mut w.app.desk;
    let asked = |d: &mut Desk| {
        let all = d.take().into_iter().filter_map(|out| match out {
            Out::Say { up: Up::Get { id, get: Get::Server(servers::AskServer::SignIn { .. }) }, .. } => Some(id),
            _ => None,
        });
        all.collect::<Vec<_>>()[0]
    };
    let answer = |to| Down::Got { id: to, got: Ok(Got::Visit(Visit(format!("https://fruit.invalid/{to}")))) };
    d.do_server(DoServer::SignOut { id });
    d.sign_in(id, &road(0));
    let first = asked(d);
    d.hear(&road(0), answer(first));
    assert_eq!(d.take_visit().map(|(it, _)| it), Some(id));
    d.sign_in(id, &road(0));
    let second = asked(d);
    d.do_server(DoServer::SignOut { id });
    d.hear(&road(0), answer(second));
    assert!(d.take_visit().is_none(), "cancelled while it was asked for");
    d.sign_in(id, &road(0));
    let third = asked(d);
    d.hear(&road(0), answer(third));
    d.do_server(DoServer::SignOut { id });
    assert!(d.take_visit().is_none(), "cancelled before the browser was there");
}

/// The page Connections says at the line of a service why nobody could sign in. A note over it says the same once more, and what
/// else stands down there does not show. Elsewhere it is news. (decided 93)
#[test]
fn why_a_sign_in_failed_is_no_note_over_the_page_that_says_it() {
    let mut w = World::new(1);
    let why = "It has no sign-in for Nova, so it needs a key.";
    let id = ServerId::new();
    let row = Server {
        id,
        rev: 0,
        name: "Fruit".into(),
        reach: servers::Reach::Address("https://fruit.invalid/mcp".into()),
        keys: vec![],
        login: Some(servers::Login::Needed),
        on: true,
        not_in: vec![],
        works: servers::Works::No(why.into()),
        tools: vec![],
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
    w.all[0].write(vec![Fact::Server(row)], vec![]);
    w.rest();
    let mut fails = |view: View| {
        let d = &mut w.app.desk;
        d.go(view);
        _ = d.take();
        d.sign_in(id, &road(0));
        let is = |out| match out {
            Out::Say { up: Up::Get { id, get: Get::Server(servers::AskServer::SignIn { .. }) }, .. } => Some(id),
            _ => None,
        };
        let asked = d.take().into_iter().find_map(is).unwrap();
        d.hear(
            &road(0),
            Down::Got { id: asked, got: Err(nova_model::No { code: nova_model::NoCode::Failed, words: why.into() }) },
        );
        d.take().into_iter().filter(|out| matches!(out, Out::Show(Show::Note(_)))).count()
    };
    assert_eq!([fails(View::Connections), fails(View::Usage)], [0, 1]);
}

/// The numbers of the questions that would add something.
fn adding(d: &mut Desk) -> Vec<u64> {
    let all = d.take().into_iter().filter_map(|out| match out {
        Out::Say { up: Up::Get { id, get: Get::Server(servers::AskServer::Add { .. }) }, .. } => Some(id),
        _ => None,
    });
    all.collect()
}

/// The link breaks while the engine adds it, and the new one knows nothing of that question.
#[test]
fn what_is_being_added_when_the_link_breaks_does_not_hang() {
    let mut w = World::new(1);
    let mut adds = nova_desk::adds::Adds::default();
    adds.plug(&mut w.app.desk, "https://fruit.invalid/mcp");
    assert_eq!(adds.came(&w.app.desk), Some(("Adding", false)));
    let first = adding(&mut w.app.desk)[0];
    w.app.link_anew(&mut w.all, 0);
    assert!(adds.due(&w.app.desk) && !adds.turn(&w.app.desk));
    let (says, bad) = adds.came(&w.app.desk).unwrap();
    assert!(bad && says.contains("Try again"), "{says}");
    w.rest();
    // It can be said again, and an answer to the first one is nobody's.
    adds.plug(&mut w.app.desk, "https://fruit.invalid/mcp");
    assert_eq!(adding(&mut w.app.desk).len(), 1);
    w.app.desk.hear(&road(0), Down::Got { id: first, got: Ok(Got::Added(vec![ServerId::new()])) });
    assert_eq!(adds.came(&w.app.desk), Some(("Adding", false)));
}

/// Somebody types on while the first one is added, and presses again.
#[test]
fn an_answer_belongs_to_what_was_asked_last() {
    let mut w = World::new(1);
    let mut adds = nova_desk::adds::Adds::default();
    let d = &mut w.app.desk;
    let (one, two) = (ServerId::new(), ServerId::new());
    let answer = |to: u64, id| Down::Got { id: to, got: Ok(Got::Added(vec![id])) };
    adds.plug(d, "https://one.invalid/mcp");
    // A letter does not take back what is on its way, and nothing goes twice.
    adds.go(d, nova_desk::adds::Step::No);
    assert_eq!(adds.came(d), Some(("Adding", false)));
    adds.plug(d, "https://two.invalid/mcp");
    let asked = adding(d);
    assert_eq!(asked.len(), 1, "one after the other");
    d.hear(&road(0), answer(asked[0], one));
    assert!(adds.turn(d));
    assert_eq!(d.added, Some(Added::There(vec![one])));
    // A press in a talk begins anew, whatever is still on its way: that one is not mixed up with it.
    adds.plug(d, "https://one.invalid/mcp");
    let old = adding(d)[0];
    d.added = None;
    adds.plug(d, "https://two.invalid/mcp");
    let new = adding(d)[0];
    d.hear(&road(0), answer(old, one));
    assert_eq!(d.added, Some(Added::Asked), "not the answer to this one");
    d.hear(&road(0), answer(new, two));
    assert_eq!(d.added, Some(Added::There(vec![two])));
}

/// Each computer says what is true now, and not only that it was here once.
#[test]
fn a_computer_says_whether_it_is_this_one_awake_asleep_or_lets_nobody_in() {
    use nova_desk::connected::{Connected, Row};
    let mut w = World::new(2);
    // What a silent one says goes on by itself, so whoever shows it says it from the moment on.
    let says = |d: &Desk, row| {
        let it = Connected::default().stands(d, row);
        assert!(it.silent.is_none() || it.about.is_empty(), "words that would stay: {}", it.about);
        (it.title, it.silent.map_or(it.about, |then| words::silent(d.now() - then)))
    };
    let mut one = Desk::open([], 0, [0; 16]);
    one.link(HERE);
    assert_eq!(says(&one, Row::This), ("This computer".into(), String::new()), "it did not say its name yet");
    let host = nova_model::Host {
        id: HostId::new(),
        name: "Desk".into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    one.hear(HERE, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
    assert_eq!(says(&one, Row::This), ("Desk".into(), String::new()), "alone there is nothing to tell it from");
    let name = |d: &Desk, at: usize| d.own_computers()[at].1.name.to_owned();
    let d = &mut w.app.desk;
    let two = name(d, 1);
    assert_eq!(says(d, Row::Computer(1)), (two.clone(), "online".into()));
    d.hear(&road(1), Down::Bye { words: nova_model::AWAY.into() });
    assert_eq!(says(d, Row::Computer(1)), (two.clone(), "not responding".into()), "nobody sleeps after a second");
    d.time(d.now() + 2 * 3_600_000 + 60_000);
    assert_eq!(says(d, Row::Computer(1)), (two.clone(), "not responding, last seen 2 h ago".into()));
    assert!(Connected::default().stands(d, Row::Computer(1)).silent.is_some(), "since when, so that it counts on");
    // The same of one that the window waited for in vain.
    d.hear(&road(1), Down::Bye { words: words::SILENT.into() });
    assert_eq!(says(d, Row::Computer(1)), (two.clone(), "not responding, last seen 2 h ago".into()));
    d.hear(&road(1), Down::Bye { words: "This is not open to you.".into() });
    assert_eq!(says(d, Row::Computer(1)), (two, "This is not open to you.".into()), "it is not asleep");
}

#[test]
fn which_nova_a_computer_has_is_known_also_when_it_is_away_and_told_only_when_it_is_another() {
    use nova_desk::connected::{Connected, Row};
    let hears = |d: &mut Desk, road: &str, name: &str, version: &str| {
        let host = nova_model::Host {
            id: HostId::new(),
            name: name.into(),
            system: "test".into(),
            laptop: false,
            made: None,
            version: version.into(),
        };
        d.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(road, Down::Rows { rev: 1, rows: vec![], anew: true });
        // All of its list is there when each question of the window has its answer.
        for out in d.take() {
            if let nova_desk::Out::Say { up: Up::Get { id, get: Get::Older { .. } }, .. } = out {
                d.hear(road, Down::Got { id, got: Ok(Got::Older { items: vec![], older: false }) });
            }
        }
    };
    let says = |d: &Desk| Connected::default().stands(d, Row::Computer(1)).about;
    for (theirs, told) in [
        ("0.0.10", "online"),
        ("0.0.9", "online, has an older version of Nova (0.0.9)"),
        ("0.0.11", "online, has a newer version of Nova (0.0.11)"),
        ("next", "online, has an older version of Nova (next)"),
    ] {
        let mut one = Desk::open([], 0, [0; 16]);
        one.link(HERE);
        one.link("studio");
        assert_eq!(one.computers()[1].version, None, "it was never here");
        hears(&mut one, HERE, "Desk", "0.0.10");
        hears(&mut one, "studio", "Studio", theirs);
        assert_eq!(says(&one), told);
        let kept: Vec<_> = one.lists().collect();
        let again = Desk::open(kept, 0, [0; 16]);
        let its = again.computers().into_iter().find(|it| it.name == "Studio").expect("it is still known");
        assert_eq!((its.reach, its.version), (Reach::Away, Some(theirs)));
        // It answers, and no longer in words that this one knows.
        one.hear("studio", Down::Bye { words: nova_model::STRANGE.into() });
        assert!(one.computers()[1].strange && one.computers()[1].words == words::STRANGE);
        assert_eq!(says(&one), "incompatible Nova versions. Update both");
        one.hear("studio", Down::Bye { words: nova_model::AWAY.into() });
        assert!(!one.computers()[1].strange);
    }
}

/// Its talk is there over whatever is open: what it says comes, counts as seen, and nothing in front changes for it.
#[test]
fn novas_talk_is_within_reach_over_everything_and_stands_beside_a_talk() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    let shop = w.thread(0, "Shop");
    let other = w.thread(0, "Other");
    w.app.desk.go(View::Thing(shop));
    w.rest();
    assert!(!w.app.desk.around(nova).loaded);
    w.app.desk.reach(true);
    w.rest();
    assert!(w.app.desk.around(nova).loaded, "what was said there is here");
    assert_eq!(w.app.desk.front(), View::Thing(shop));
    w.app.desk.reach(false);
    // In a pane the tab stays that of the talk it stands beside, and it says so on the strip.
    w.app.desk.nova_beside();
    w.rest();
    assert_eq!(w.app.desk.front(), View::Thing(nova));
    assert_eq!(w.app.desk.tab().unwrap().views(), [View::Thing(shop), View::Thing(nova)]);
    assert!(w.app.desk.tabs().iter().any(|t| t.here && t.main == View::Thing(shop)));
    // Called to another tab it leaves the first one, and a second call makes no second pane.
    w.app.desk.go(View::Thing(other));
    w.app.desk.nova_beside();
    w.app.desk.nova_beside();
    assert_eq!(w.app.desk.tab().unwrap().views(), [View::Thing(other), View::Thing(nova)]);
    w.app.desk.go(View::Thing(shop));
    assert_eq!(w.app.desk.tab().unwrap().views(), [View::Thing(shop)]);
    // With a press on its face it is in its own place, and no longer beside the other one.
    assert!(!w.app.desk.at_nova());
    w.app.desk.run(Command::Nova);
    assert!(w.app.desk.at_nova());
    assert_eq!(w.app.desk.tab().unwrap().views(), [View::Thing(nova)]);
    w.app.desk.go(View::Thing(other));
    assert_eq!(w.app.desk.tab().unwrap().views(), [View::Thing(other)]);
}

#[test]
fn what_is_open_goes_with_the_words_and_comes_off_again() {
    let mut w = World::new(1);
    let id = w.thread(0, "Shop");
    let all = words::with_open("Stop [this] one.", "Shop [new]", id);
    let (says, open) = words::said_with(&all);
    let (name, link) = open.unwrap();
    assert_eq!((says, name), ("Stop [this] one.", "Shop new"));
    assert!(nova_model::tools::is(id.0, link));
    for plain in ["Stop it.", "Open in front of me: [a](nova:b)", "a\n\nOpen in front of me: [a](https://a.invalid)"] {
        assert_eq!(words::said_with(plain), (plain, None));
    }
}

/// Two presses, one soon after the other: what the engine says to the first does not take back the second.
#[test]
fn the_last_press_of_what_agents_may_do_counts() {
    fn press(d: &mut Desk, rights: Rights) -> ActId {
        d.let_agents(0, rights);
        let sent = d.take().into_iter().find_map(|out| match out {
            Out::Say { up: Up::Do(it), .. } => Some(it.id),
            _ => None,
        });
        sent.unwrap()
    }
    let mut w = World::new(1);
    let d = &mut w.app.desk;
    let hear = |d: &mut Desk, down: Down| d.hear(&road(0), down);
    hear(d, Down::Rights(Rights::All));
    let (one, two) = (press(d, Rights::Asks), press(d, Rights::Reads));
    hear(d, Down::Rights(Rights::Asks));
    hear(d, Down::Done { id: one, outcome: Outcome::Ok });
    assert_eq!(d.rights_at(0), Some(Rights::Reads), "it does not jump back");
    hear(d, Down::Rights(Rights::Reads));
    // Somebody else at the same computer, before this one hears that its own press is done.
    hear(d, Down::Rights(Rights::All));
    hear(d, Down::Done { id: two, outcome: Outcome::Ok });
    assert_eq!(d.rights_at(0), Some(Rights::All));
    // What the engine does not do does not stay.
    let three = press(d, Rights::Reads);
    hear(
        d,
        Down::Done { id: three, outcome: Outcome::No(No { code: NoCode::Failed, words: "The disk is full.".into() }) },
    );
    assert_eq!(d.rights_at(0), Some(Rights::All));
}

/// The first word of a new session waits until its engine has said that its agent will do no more than was chosen for it.
#[test]
fn what_one_session_may_is_settled_before_it_hears_a_word() {
    fn sent(d: &mut Desk) -> Vec<nova_model::Do> {
        let ups = d
            .take()
            .into_iter()
            .filter_map(|out| if let Out::Say { up: Up::Do(it), .. } = out { Some(it) } else { None });
        ups.collect()
    }
    let says = |all: &[nova_model::Do]| all.iter().any(|it| matches!(it.act, Act::Say { .. }));
    let w = &mut World::new(1);
    let d = &mut w.app.desk;
    d.hear(&road(0), Down::Rights(Rights::All));
    for (n, outcome) in [
        Outcome::Ok,
        Outcome::No(No { code: NoCode::Invalid, words: "The Nova that does the work is too old for this.".into() }),
    ]
    .into_iter()
    .enumerate()
    {
        let new = d.new_tab(Strip::Agent);
        d.let_here(new, Rights::Reads);
        assert_eq!((d.rights_of(new), d.own_rights(new)), (Some(Rights::Reads), Some(Rights::Reads)));
        d.typed(new, "Read this");
        sent(d);
        d.send(new, None);
        let first = sent(d);
        let asked = first.iter().find(|it| matches!(it.act, Act::RightsHere { thing, .. } if thing == new)).unwrap().id;
        assert!(!says(&first), "{first:?}");
        for it in first.iter().filter(|it| it.id != asked) {
            d.hear(&road(0), Down::Done { id: it.id, outcome: Outcome::Ok });
        }
        assert!(!says(&sent(d)));
        d.hear(&road(0), Down::Done { id: asked, outcome });
        // Whoever cannot be told so hears nothing, and the words are not lost.
        assert_eq!(says(&sent(d)), n == 0);
    }
    // The same as on its computer is no choice of its own.
    let new = d.new_tab(Strip::Agent);
    d.let_here(new, Rights::Asks);
    d.let_here(new, Rights::All);
    assert_eq!(d.own_rights(new), None);
}

/// One press for this agent on every computer of the person. A new session of it begins with that, and none of another.
#[test]
fn one_agent_may_differ_on_all_computers_and_one_press_takes_it_back() {
    let one = |name: &str, auto| AgentInfo {
        name: name.into(),
        label: name.into(),
        version: Some("1".into()),
        signed_in: Some(true),
        can: nova_model::Can { holds_asks: true, holds_auto: auto, ..Default::default() },
        ..AgentInfo::default()
    };
    let mut w = World::new(2);
    w.all.iter_mut().for_each(|it| it.agents = vec![one("codex", true), one("omp", false)]);
    w.all.iter_mut().for_each(|it| _ = it.make_nova());
    w.app.die();
    w.rest();
    (0..2).for_each(|at| w.app.desk.hear(&road(at), Down::Rights(Rights::Asks)));
    let d = &mut w.app.desk;
    assert_eq!(d.agent_ways(0, "codex"), [Rights::Asks, Rights::Auto, Rights::All]);
    assert_eq!(d.agent_ways(0, "omp"), [Rights::Asks, Rights::All], "it has no Auto");
    d.begin_with(0, "codex");
    let its = d.new_tab(Strip::Agent);
    let was = d.let_agent("codex", Some(Rights::All));
    assert_eq!(was.len(), 2);
    let d = &w.app.desk;
    assert_eq!(
        (d.rights_of(its), d.own_rights(its)),
        (Some(Rights::All), None),
        "at once, and it is no choice of its own"
    );
    w.rest();
    let d = &mut w.app.desk;
    for at in 0..2 {
        assert_eq!((d.agent_may(at, "codex"), d.agent_may(at, "omp")), (Some(Rights::All), Some(Rights::Asks)));
        assert_eq!(d.rights_at(at), Some(Rights::Asks));
    }
    d.let_here(its, Rights::Asks);
    assert_eq!(d.own_rights(its), Some(Rights::Asks), "as the others, but not as its agent");
    d.let_here(its, Rights::All);
    assert_eq!(d.own_rights(its), None);
    was.into_iter().for_each(|(nova, was)| d.let_agent_at(nova, "codex", was));
    w.rest();
    assert_eq!(w.app.desk.agent_choice("codex"), None);
    assert_eq!(w.app.desk.agent_may(1, "codex"), Some(Rights::Asks));
}

/// What was pulled stays as it was left, and what was put back is as it comes.
#[test]
fn the_list_and_the_panes_are_as_i_pulled_them_the_next_time() {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.app.desk.go(View::Thing(t));
    let pane = w.app.desk.tab().unwrap().pane_of(View::Thing(t)).unwrap();
    w.app.desk.open_tool(pane, Opens::Changes);
    let line = |w: &World| w.app.desk.tab().unwrap().dividers()[0];
    let comes = line(&w).share;
    assert!((comes - 0.54).abs() < 0.001, "the side begins with 46 of 100: {comes}");
    w.app.desk.make_left(Some(340));
    let id = line(&w).id;
    w.app.desk.share(id, 0.7);
    w.act();
    w.app.close_and_open(&mut w.all);
    assert_eq!((w.app.desk.left_wide(), line(&w).share), (Some(340), 0.7));
    w.app.desk.make_left(None);
    let id = line(&w).id;
    w.app.desk.share_again(id);
    w.act();
    w.app.close_and_open(&mut w.all);
    assert_eq!((w.app.desk.left_wide(), line(&w).share), (None, comes));
}

#[test]
fn without_a_local_table_the_model_list_has_no_chart() {
    let mut w = World::new(1);
    w.all[0].agents = agents();
    w.app.die();
    let t = w.thread(0, "a");
    w.app.desk.choose_model(t);
    w.rest();
    assert!(!w.app.desk.choosing().unwrap().all.is_empty());
    assert!(w.app.desk.chart().is_empty());
    assert!(!w.app.desk.has_chart());
}

#[test]
fn intelligence_index_matches_versions_and_efforts() {
    assert!(nova_desk::SHARED.contains(&"intelligence.csv"));
    let mut w = World::new(1);
    w.all[0].agents = agents();
    w.app
        .disk
        .insert("intelligence.csv".into(), b"header\n1,Claude Opus 5.6,low,64,4\n2,Claude Opus 5.6,max,88,16".to_vec());
    w.app.disk.insert("comparison.csv".into(), include_bytes!("synthetic-comparison.csv").to_vec());
    w.app.die();
    let t = w.thread(0, "a");
    w.app.desk.choose_model(t);
    w.rest();
    let dots = w.app.desk.chart();
    assert_eq!(dots.len(), 1);
    let opus = &dots[0];
    assert_eq!(w.app.desk.choosing().unwrap().title(opus.model), "Opus 5.6");
    assert_eq!(opus.at(0).0.score, 64.0);
    assert_eq!(opus.at(4).0.score, 88.0);
    assert!(!opus.at(2).1);
    assert!(!opus.at(4).0.says.contains('%'));
}

/// One dot for a model however many ways lead to it, and none without a price or a score. The best are those that nobody
/// beats in both.
#[test]
fn the_chart_has_each_model_that_one_has_once_and_what_it_did_at_each_effort() {
    let mut w = World::new(1);
    // A second program leads to the same models as the first, and a third one is here and nobody is signed in there.
    let mut all = agents();
    let (mut other, mut out) = (all[0].clone(), all[0].clone());
    (other.name, other.label) = ("omp".into(), "OMP".into());
    (out.name, out.label, out.signed_in) = ("grok".into(), "Grok".into(), Some(false));
    out.models.truncate(1);
    (out.models[0].id, out.models[0].label) = ("grok-4.7".into(), "Grok 4.7".into());
    // Codex says itself where Sol begins; of the others nobody says it.
    all[1].models[1].usual = Some("low".into());
    all.extend([other, out]);
    w.all[0].agents = all;
    w.app.disk.insert("comparison.csv".into(), include_bytes!("synthetic-comparison.csv").to_vec());
    w.app.die();
    let t = w.thread(0, "a");
    w.app.desk.choose_model(t);
    w.rest();
    assert!(w.app.desk.has_chart());
    let name = |w: &World, it: &nova_desk::Dot| w.app.desk.choosing().unwrap().all[it.model].name.clone();
    let chart = |w: &World| {
        w.app
            .desk
            .chart()
            .iter()
            .map(|it| (name(w, it), it.did.len(), it.at(it.usual).0.says.clone()))
            .collect::<Vec<_>>()
    };
    let is = |name: &str, efforts, says: &str| (name.to_owned(), efforts, says.to_owned());
    // The test has no "Fable 5.1" and no "Astra 6", and that is no zero. Codex offers no "max" here, so that one is not there;
    // whose program lets nobody choose has all, and stands at the one in the middle.
    let expect = [
        is("Opus 5.6", 5, ", High: 76.0 %, $8.00 a task"),
        is("Sonnet 5.5", 5, ", High: 40.0 %, $1.50 a task"),
        is("Haiku", 5, ", High: 25.0 %, $0.25 a task"),
        is("Luna 6", 4, ", High: 12.0 %, $0.13 a task"),
        is("Sol 6.1", 4, ", Low: 28.0 %, $0.40 a task"),
    ];
    assert_eq!(chart(&w), expect);
    let dots = w.app.desk.chart();
    assert_eq!((dots[0].maker, dots[0].ways.len()), ("Anthropic", 2));
    // At an effort that nobody tried it is the nearest one, and one can see that.
    assert_eq!((dots[0].at(2).1, dots[3].at(3).1, dots[3].at(4).1), (true, true, false));
    assert_eq!(dots[3].at(4).0, dots[3].at(3).0);
    assert!(!dots[2].at(0).1, "nobody knows at which effort it works");
    for it in &dots {
        assert!(it.did.is_sorted_by_key(|it| it.effort), "from the lowest up: {it:?}");
    }
    // What is typed changes the list and not the chart; an older one stands there with its line open.
    w.app.desk.find_model("sol");
    assert_eq!(chart(&w), expect);
    w.app.desk.find_model("");
    assert!(dots.iter().all(|it| !it.older));
    w.app.desk.unfold_models(0);
    let old: Vec<_> = w.app.desk.chart().into_iter().filter(|it| it.older).collect();
    assert_eq!((old.len(), name(&w, &old[0])), (1, "Opus 5.5".into()));
}

/// The link breaks in the middle of it, and what one chose first was another computer.
#[test]
fn a_file_for_another_computer_arrives_as_it_was_and_goes_with_the_message() {
    let mut w = World::new(2);
    let (near, far) = (w.thread(0, "Here"), w.thread(1, "There"));
    let (from, data) = ("/home/shop/prices.txt", (0..700_000).map(|at| (at % 251) as u8).collect::<Vec<_>>());
    w.app.desk.give(far, from.into(), data.clone());
    assert_eq!(w.app.desk.gives(far).collect::<Vec<_>>(), ["prices.txt"]);
    let there = |w: &World| w.all[1].given.values().map(Vec::len).sum::<usize>();
    while there(&w) == 0 {
        w.act();
        w.app.step(&mut w.all, 1, &mut w.rng);
    }
    assert!(there(&w) < data.len(), "it goes in pieces");
    w.away(1);
    w.rest();
    assert_eq!(w.all[1].given.values().collect::<Vec<_>>(), [&data]);
    let desk = &mut w.app.desk;
    assert_eq!((desk.gives(far).count(), desk.paper(far).files), (0, &["/there/prices.txt".to_owned()][..]));
    assert_eq!(desk.given("/there/prices.txt"), Some(from));
    // It is where the one agent works, and for the other one it lies here.
    assert_eq!((desk.astray(far, "/there/prices.txt"), desk.astray(far, "/home/x")), (None, Some("/home/x")));
    assert_eq!((desk.astray(near, "/there/prices.txt"), desk.astray(near, "/home/x")), (Some(from), None));
    assert!(desk.is_far(far) && !desk.is_far(near));
}

/// What was said went with files that lie where the agent works, and their names are all that comes back to the box.
#[test]
fn a_file_that_lies_there_still_does_when_the_words_are_taken_back() {
    let mut w = World::new(2);
    let far = w.thread(1, "There");
    w.away(1);
    let desk = &mut w.app.desk;
    desk.attach(far, vec!["/shop/prices.txt".into()]);
    desk.typed(far, "What is in it?");
    desk.send(far, None);
    assert!(desk.paper(far).files.is_empty());
    let item = desk.row(far, desk.rows(far) - 1).unwrap().id.item;
    desk.take_back(far, item);
    assert_eq!((desk.paper(far).text, desk.paper(far).files), ("What is in it?", &["/shop/prices.txt".to_owned()][..]));
    assert_eq!(desk.astray(far, "/shop/prices.txt"), None);
    // Taken away and put there anew it is one of this computer.
    desk.attach(far, vec![]);
    desk.attach(far, vec!["/shop/prices.txt".into()]);
    assert_eq!(desk.astray(far, "/shop/prices.txt"), Some("/shop/prices.txt"));
}

/// One pastes in the first second. It was refused then, though the computer was about to be there.
#[test]
fn a_file_waits_for_a_line_that_is_being_made() {
    let mut w = World::new(2);
    let far = w.thread(1, "There");
    let data = (0..700_000).map(|at| (at % 251) as u8).collect::<Vec<_>>();
    w.app.link_anew(&mut w.all, 1);
    assert_eq!(w.app.desk.computer_for(far).unwrap().reach, Reach::Coming);
    w.app.desk.give(far, "/home/shop/prices.txt".into(), data.clone());
    let out = w.app.desk.take();
    assert!(
        !out.iter().any(|it| matches!(it, Out::Say { up: Up::Get { get: Get::Bring { .. }, .. }, .. })),
        "too early"
    );
    assert_eq!(w.app.desk.gives(far).collect::<Vec<_>>(), ["prices.txt"]);
    w.rest();
    assert_eq!(w.all[1].given.values().collect::<Vec<_>>(), [&data]);
    assert_eq!((w.app.desk.gives(far).count(), w.app.desk.paper(far).files.len()), (0, 1));
}

/// It was gone from the box for good, and the next Enter sent the words alone.
#[test]
fn a_file_that_another_computer_did_not_take_is_at_the_box_again() {
    let mut w = World::new(2);
    let (far, from) = (w.thread(1, "There"), "/home/shop/prices.txt");
    w.all[1].full = true;
    w.app.desk.give(far, from.into(), b"Tea 2".to_vec());
    w.rest();
    let desk = &w.app.desk;
    assert_eq!((desk.gives(far).count(), desk.paper(far).files), (0, &[from.to_owned()][..]));
    assert_eq!(desk.astray(far, from), Some(from), "it is still to go there");
}

#[test]
fn what_is_still_to_do_is_known_by_its_heading() {
    for says in [
        "Still open",
        "Not done or not looked at",
        "Not tested yet:",
        "Next:",
        "Still to do, and what blocks it",
        "Noch offen",
        "To do",
    ] {
        assert!(words::still_open(says), "{says}");
    }
    for says in [
        "Done",
        "Open the door",
        "To do this by hand",
        "Nothing left",
        "Next door",
        "Notes",
        "Checks",
        "Opening hours",
        "",
    ] {
        assert!(!words::still_open(says), "{says}");
    }
}

/// The first row says on which side a column stands, so that none changes it later.
#[test]
fn numbers_stand_at_the_right_whether_the_agent_says_so_or_not() {
    let rule = |first: &str| {
        let text = format!("Prices:\n\n| a | b | c |\n|---|---|:-:|\n{first}\n| x | y | z |\n\nEnd.");
        let made = words::numbers(&text).into_owned();
        assert_eq!(made.replace("--:", "---"), text, "nothing else is different");
        made.lines().nth(3).unwrap().to_owned()
    };
    for number in ["€2.50", "1,206", "-5", "**14**", "4.2 ms", "~ 30 %", "$ 4"] {
        assert_eq!(rule(&format!("| 1 | {number} | 3 |")), "|---|--:|:-:|", "{number}");
    }
    for words in ["about 4", "4 to 24", "none", "", "7a3ed07", "3 hours"] {
        assert_eq!(rule(&format!("| 1 | {words} | 3 |")), "|---|---|:-:|", "{words:?}");
    }
    assert_eq!(rule("| 1 |"), "|---|---|:-:|");
}

/// Looks with pictures fold into one row: the newest stands in front and the older ones stay behind it, without adding a
/// second row while the next look is under way. In Nova's own talk they are seen too.
#[test]
fn looks_with_pictures_fold_into_one_row_newest_first() {
    let mut w = World::new(1);
    let t = w.thread(0, "Shop");
    let run = Some(RunId(w.all[0].id()));
    let page = w.all[0].id();
    let did = |what, name: &str, pic: Option<&str>| {
        Body::Did(tools::Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what,
            thing: Some(ThingId(page)),
            name: name.into(),
            no: None,
            picture: pic.map(Into::into),
            set: None,
            said: None,
        })
    };
    let add = |w: &mut World, who, body| {
        w.all[0].now += 1_000;
        let item = w.all[0].item(who, run, body);
        let id = item.id;
        w.all[0].write(vec![], vec![item]);
        w.rest();
        id
    };
    w.all[0].change(t, |t| t.mark = Mark::Working { work: Work::Run });
    add(&mut w, t, did(tools::What::Read, "Shop", Some("/seen/1.png")));
    add(&mut w, t, did(tools::What::Ran, "Shop", Some("")));
    assert_eq!(w.rows(t).len(), 1, "an in-progress second look merges at once: {:?}", w.rows(t));
    assert_eq!(w.app.desk.at_work(t).unwrap().1, "Working", "its hand is on the page, so it waits for nobody");
    // When the second picture arrives on that item, it replaces the first in place and keeps both in order.
    let mut second = w.all[0].file.items[&t].last().unwrap().clone();
    if let Body::Did(d) = &mut second.body {
        d.picture = Some("/seen/2.png".into());
    }
    w.all[0].write(vec![], vec![second]);
    w.rest();
    assert_eq!(w.app.desk.at_work(t).unwrap().1, "Working", "between two steps the last words stay");
    add(&mut w, t, did(tools::What::Read, "Cart", Some("/seen/3.png")));
    assert_eq!(w.rows(t).len(), 1, "all looks in one stretch stay one row: {:?}", w.rows(t));
    let Is::Work(line) = &w.rows(t)[0] else { panic!() };
    assert_eq!(line.thing, "Cart");
    let paths: Vec<_> = line.pictures.iter().map(|it| it.0).collect();
    assert_eq!(paths, ["/seen/1.png", "/seen/2.png", "/seen/3.png"]);

    // Nova's own talk shows pictured looks as they happen and folds them into one row too.
    let nova = w.all[0].make_nova();
    w.rest();
    w.app.desk.go(View::Thing(nova));
    w.rest();
    w.all[0].change(nova, |t| t.mark = Mark::Working { work: Work::Run });
    add(&mut w, nova, Body::Words { text: "Searching.".into(), done: true });
    add(&mut w, nova, did(tools::What::Read, "Shop", Some("/seen/1.png")));
    add(&mut w, nova, did(tools::What::Ran, "Shop", Some("/seen/2.png")));
    assert_eq!(w.rows(nova).len(), 2, "words and one folded picture row: {:?}", w.rows(nova));
    let Is::Work(line) = &w.rows(nova)[1] else { panic!() };
    assert_eq!(line.pictures.len(), 2);
}

/// Whether a file was there before is known only when it is written, and the words of a step do not change (#755, number 182). The card
/// under the answer says that it is new.
#[test]
fn a_file_is_said_in_the_same_words_whether_it_was_there_before() {
    let mut w = World::new(1);
    let t = w.thread(0, "Flowers");
    let run = Some(RunId(w.all[0].id()));
    for (result, says) in [(nova_model::NEW_FILE, "Edit a.html"), ("", "Edit a.html")] {
        let made = w.all[0].item(
            t,
            run,
            Body::Call(Call {
                tool: Tool::Write,
                target: "a.html".into(),
                result: result.into(),
                state: CallState::Done,
                ..Call::default()
            }),
        );
        w.all[0].write(vec![], vec![made]);
        w.rest();
        let last = w.app.desk.rows(t) - 1;
        let Is::Live { it, .. } = w.app.desk.row(t, last).unwrap().is else { panic!("{result}") };
        assert_eq!(it.says, says);
    }
}

#[test]
fn what_runs_for_a_session_is_said_whole_and_stopped_by_its_name() {
    use nova_model::{Job, JobId, JobKind, JobState, Port};
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    let job = |n: u128, thing, port: u16| Job {
        id: JobId(Uuid::from_u128(n)),
        thing,
        kind: JobKind::Command,
        words: "npm run dev".into(),
        folder: String::new(),
        call: None,
        terminal: None,
        ports: (port > 0).then_some(Port { port, page: Some("Shop".into()) }).into_iter().collect(),
        since: n as i64,
        state: JobState::Runs,
        settled: false,
        idle: None,
    };
    w.app.desk.go(View::Thing(a));
    w.app.desk.hear(&road(0), Down::Jobs(vec![job(1, a, 0), job(2, a, 3000), job(3, b, 0)]));
    let ids = |w: &World, of| w.app.desk.jobs_of(of).iter().map(|it| it.id.0.as_u128()).collect::<Vec<_>>();
    assert_eq!((ids(&w, a), ids(&w, b)), (vec![2, 1], vec![3]), "a server is first");
    let pane = w.pane(View::Thing(a));
    assert_eq!(w.app.desk.runs_beside(pane, &[]), 2);
    // Its page is not one more, whichever name of this computer it was opened by. What has stopped does not run.
    w.follows(a, "http://127.0.0.1:3000");
    w.follows(a, "http://[::1]:3000/");
    assert_eq!(w.tools().concat().len(), 1);
    w.app.desk.turn_side(pane);
    assert_eq!(w.app.desk.runs_beside(pane, &[]), 2);
    w.app.desk.hear(&road(0), Down::Jobs(vec![Job { state: JobState::Stopped, ..job(2, a, 3000) }]));
    assert_eq!((w.app.desk.runs_beside(pane, &[]), ids(&w, b)), (1, vec![]));
    w.app.desk.take();
    w.app.desk.turn_job(a, JobId(Uuid::from_u128(2)), true);
    let said = w.app.desk.take().into_iter().any(|out| matches!(out, Out::Say { up: Up::Do(it), .. } if matches!(&it.act, Act::Job { on: true, thing, .. } if *thing == a)));
    assert!(said);
}

/// The servers of a session went from its side each time that the line to its computer was made anew, and came back a moment
/// later. Of a computer that is away nobody says that anything runs, also not while it comes back.
#[test]
fn what_runs_for_a_session_stays_while_its_line_is_made_anew() {
    use nova_model::{Job, JobId, JobKind, JobState};
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    let job = Job {
        id: JobId(Uuid::from_u128(1)),
        thing: a,
        kind: JobKind::Command,
        words: "npm run dev".into(),
        folder: String::new(),
        call: None,
        terminal: None,
        ports: vec![],
        since: 1,
        state: JobState::Runs,
        settled: false,
        idle: Some(1_843),
    };
    w.app.desk.hear(&road(0), Down::Jobs(vec![job]));
    let runs = |w: &World| {
        let desk = &w.app.desk;
        (desk.jobs_of(a).len(), desk.jobs_running().len(), desk.left_behind(a).is_some())
    };
    assert_eq!(runs(&w), (1, 1, true));
    w.app.desk.hear(&road(0), Down::Bye { words: nova_model::COMING.into() });
    assert_eq!(runs(&w), (1, 1, true), "its line is made anew");
    w.app.desk.hear(&road(0), Down::Bye { words: nova_model::AWAY.into() });
    assert_eq!(runs(&w), (0, 0, false), "it is away");
    w.app.desk.link(&road(0));
    assert_eq!(runs(&w), (0, 0, false), "nobody knows yet what runs there now");
}

fn model_server(n: u128, thing: ThingId, page: &str) -> nova_model::Job {
    use nova_model::{Job, JobId, JobKind, JobState, Port};
    Job {
        id: JobId(Uuid::from_u128(n)),
        thing,
        kind: JobKind::Server,
        words: "/usr/bin/vllm serve small".into(),
        folder: String::new(),
        call: None,
        terminal: None,
        ports: vec![Port { port: 8000 + n as u16, page: (!page.is_empty()).then(|| page.into()) }],
        since: n as i64,
        state: JobState::Runs,
        settled: false,
        idle: None,
    }
}

/// How much each holds is asked only while somebody looks, one question at a time, and of each computer for its own.
#[test]
fn what_each_server_holds_is_asked_of_its_own_computer_and_only_when_somebody_looks() {
    use nova_model::Weight;
    let mut w = World::new(2);
    let (a, b) = (w.thread(0, "a"), w.thread(1, "b"));
    let asks = |w: &mut World| -> Vec<(String, u64)> {
        let ask = |out| match out {
            Out::Say { road, up: Up::Get { id, get: Get::Holds } } => Some((road, id)),
            _ => None,
        };
        w.app.desk.take().into_iter().filter_map(ask).collect()
    };
    w.app.desk.ask_weights();
    assert_eq!(asks(&mut w), [], "nothing runs");
    let (one, other) = (model_server(1, a, "Model server"), model_server(2, b, ""));
    w.app.desk.hear(&road(0), Down::Jobs(vec![one.clone()]));
    assert_eq!(asks(&mut w), [], "nobody looks");
    w.app.desk.hear(&road(1), Down::Jobs(vec![other.clone()]));
    w.app.desk.ask_weights();
    let both = asks(&mut w);
    assert_eq!(both.iter().map(|it| it.0.as_str()).collect::<Vec<_>>(), [road(0), road(1)]);
    w.app.desk.ask_weights();
    assert_eq!(asks(&mut w), [], "both answers are still to come");
    let desk = &mut w.app.desk;
    let now = desk.now();
    let says = |job: &nova_model::Job, mega, ago: Ms| Weight { job: job.id, mega, asked: now - ago };
    let hears = |desk: &mut nova_desk::Desk, at: usize, all| {
        desk.hear(&road(at), Down::Got { id: both[at].1, got: Ok(Got::Holds(all)) });
    };
    hears(desk, 0, vec![says(&one, 1_843, 3_600_000)]);
    hears(desk, 1, vec![says(&other, 199, 3_600_000)]);
    assert_eq!(
        (desk.job_holds(&one).as_deref(), desk.job_holds(&other)),
        (Some("1.8 GB"), None),
        "a small one says nothing"
    );
    assert_eq!((desk.left_alone(&one), desk.left_alone(&other)), (Some(1_843), None));
    // One that was asked for something five minutes ago is in use, however large it is.
    desk.ask_weights();
    let again = asks(&mut w);
    let desk = &mut w.app.desk;
    desk.hear(&road(0), Down::Got { id: again[0].1, got: Ok(Got::Holds(vec![says(&one, 1_843, 300_000)])) });
    // And that computer is one from before this.
    let old = nova_model::No { code: NoCode::Invalid, words: "Old".into() };
    desk.hear(&road(1), Down::Got { id: again[1].1, got: Err(old) });
    assert_eq!((desk.job_holds(&one).as_deref(), desk.left_alone(&one)), (Some("1.8 GB"), None));
    assert_eq!(desk.job_holds(&other), None);
}

/// After Stop one can have it back for ten seconds. Then it is no more among what goes on.
#[test]
fn one_that_i_stopped_can_be_started_again_for_ten_seconds() {
    use nova_model::{Job, JobState};
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    let (one, other) = (model_server(1, a, ""), model_server(2, a, ""));
    let hears = |w: &mut World, state, other_state| {
        let all = vec![Job { state, ..one.clone() }, Job { state: other_state, ..other.clone() }];
        w.app.desk.hear(&road(0), Down::Jobs(all));
    };
    let ids = |w: &World| w.app.desk.jobs_running().iter().map(|it| it.id.0.as_u128()).collect::<Vec<_>>();
    // Whoever stopped the other one did it elsewhere.
    hears(&mut w, JobState::Runs, JobState::Stopped);
    assert_eq!(ids(&w), [1]);
    w.app.desk.turn_job(a, one.id, false);
    hears(&mut w, JobState::Stopping, JobState::Stopped);
    let now = w.app.desk.now();
    // It took its time to end, and only then the ten seconds begin.
    w.app.desk.time(now + 4_000);
    hears(&mut w, JobState::Stopped, JobState::Stopped);
    assert_eq!((ids(&w), w.app.desk.again_until()), (vec![1], Some(now + 14_000)));
    w.app.desk.time(now + 13_999);
    assert_eq!(ids(&w), [1]);
    w.app.desk.take();
    w.app.desk.time(now + 14_000);
    assert_eq!((ids(&w), w.app.desk.again_until()), (vec![], None));
    assert!(w.app.desk.take().iter().any(|it| matches!(it, Out::Show(Show::Tabs))), "and that is drawn");
    // Started again it is one like the others.
    w.app.desk.turn_job(a, one.id, true);
    hears(&mut w, JobState::Runs, JobState::Stopped);
    hears(&mut w, JobState::Stopped, JobState::Stopped);
    assert_eq!(ids(&w), [], "it was stopped elsewhere this time");
}

/// Its helper works on another computer and left a server behind there. That computer says so, and Stop and Keep go to it.
#[test]
fn what_a_helper_on_another_computer_left_behind_is_named_here_and_stopped_there() {
    let mut w = World::new(2);
    let (a, helper) = (w.thread(0, "a"), w.thread(1, "helper"));
    w.all[1].change(helper, |it| it.from = Some(a));
    w.rest();
    let one = nova_model::Job { idle: Some(1_843), ..model_server(1, helper, "Model server") };
    w.app.desk.hear(&road(1), Down::Jobs(vec![one.clone()]));
    let desk = &mut w.app.desk;
    assert_eq!(desk.left_behind(a).map(|it| it.job.id), Some(one.id), "its session here says it");
    assert_eq!(desk.left_behind(helper).map(|it| it.job.id), Some(one.id));
    desk.take();
    desk.turn_job(helper, one.id, false);
    let to = |out| match out {
        Out::Say { road, up: Up::Do(it) } => matches!(it.act, Act::Job { on: false, .. }).then_some(road),
        _ => None,
    };
    assert_eq!(desk.take().into_iter().filter_map(to).collect::<Vec<_>>(), [road(1)]);
    // That computer is away: nobody knows what runs there now, and nothing could be stopped.
    w.away(1);
    assert!(w.app.desk.left_behind(a).is_none());
}

/// The line over the box: the largest that was left behind for this session, also by who helps it.
#[test]
fn what_was_left_behind_is_named_in_its_session_with_the_largest_first() {
    use nova_model::{Job, JobState};
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    let helper = w.thread(0, "helper");
    w.all[0].change(helper, |it| it.from = Some(a));
    w.rest();
    let idle = |n, thing, page: &str, mega| Job { idle: Some(mega), ..model_server(n, thing, page) };
    let all = vec![idle(1, a, "", 1_100), idle(2, helper, "Model server", 1_843), model_server(3, b, "Shop")];
    w.app.desk.hear(&road(0), Down::Jobs(all.clone()));
    let desk = &mut w.app.desk;
    let it = desk.left_behind(a).unwrap();
    assert_eq!((it.job.id, it.name.as_str(), it.holds.as_str()), (all[1].id, "Model server", "1.8 GB"));
    assert_eq!(desk.left_behind(helper).map(|it| it.job.id), Some(all[1].id));
    assert!(desk.left_behind(b).is_none());
    desk.keep_job(helper, all[1].id);
    let said = desk.take().into_iter().any(|out| matches!(out, Out::Say { up: Up::Do(it), .. } if matches!(&it.act, Act::KeepJob { thing, job } if (*thing, *job) == (helper, all[1].id))));
    assert!(said);
    assert_eq!(desk.left_behind(a).map(|it| it.name), Some("vllm serve".into()), "at once, and the next one comes");
    // Stopped from there it can be had back from there.
    desk.turn_job(a, all[0].id, false);
    let gone = vec![Job { state: JobState::Stopped, ..all[0].clone() }];
    desk.hear(&road(0), Down::Jobs(gone));
    assert_eq!(desk.left_behind(a).map(|it| it.job.state), Some(JobState::Stopped));
    let now = desk.now();
    desk.time(now + 10_000);
    assert!(desk.left_behind(a).is_none());
}

/// The owner, 25 December: "let the agent use it headless, instead of being forced to watch agent activity".
#[test]
fn what_an_agent_works_on_stays_behind_until_i_want_to_see_it_and_goes_back_with_its_cross() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    let space = w.all[0].spaces()[0];
    w.app.desk.go(View::Thing(a));
    let mark = |w: &mut World, works: bool| {
        w.all[0].change(a, |t| t.mark = if works { Mark::Working { work: Work::Think } } else { Mark::Idle });
        w.rest();
    };
    mark(&mut w, true);
    let opens = |w: &mut World, name: &str, behind: bool| {
        let id = ThingId(w.all[0].id());
        let kind = Kind::Page { url: format!("https://{name}"), profile: Profile::Agents };
        let new = Thing::new(id, space, kind, name.into(), w.all[0].now);
        w.all[0].put(Thing { from: Some(a), behind, ..new });
        w.rest();
        id
    };
    let alone = vec![(View::Thing(a), [0, 0, 100, 100])];
    let one = opens(&mut w, "one.example", true);
    assert_eq!((w.panes(), w.app.desk.behind(a), w.aside(a)), (alone.clone(), vec![one], Some(Aside::Empty)));
    // To be shown is another thing, and what is behind does not come along.
    let shown = opens(&mut w, "two.example", false);
    assert_eq!(
        (w.tools().concat(), w.app.desk.behind(a), w.app.desk.front()),
        (vec![View::Thing(shown)], vec![one], View::Thing(a))
    );
    // A press on it, and the next one stands there too.
    w.app.desk.watch(one);
    assert_eq!((w.app.desk.front(), w.app.desk.behind(a)), (View::Thing(one), vec![]));
    let three = opens(&mut w, "three.example", true);
    assert_eq!((w.tools().concat().len(), w.app.desk.front()), (3, View::Thing(one)), "and takes no keyboard");
    // Its cross ends nothing while its agent works, and then the next ones begin behind.
    w.app.desk.shut_tool(View::Thing(one));
    assert_eq!((w.app.desk.behind(a), w.app.desk.thing(one).unwrap().settled), (vec![one], false));
    // What it opens for me to see comes all the same: on the real program a server that I asked for was nowhere.
    let seen = opens(&mut w, "seen.example", false);
    assert_eq!((w.app.desk.behind(a), w.tools().concat().contains(&View::Thing(seen))), (vec![one], true));
    w.app.desk.end_tool(View::Thing(seen));
    w.act();
    let four = opens(&mut w, "four.example", true);
    assert_eq!(w.app.desk.behind(a), [one, four]);
    // Another session and back, and after a restart: as it was.
    w.app.desk.close_tab(w.app.desk.tab().unwrap().id);
    w.app.desk.go(View::Thing(a));
    assert_eq!((w.tools().concat().len(), w.app.desk.behind(a)), (2, vec![one, four]));
    w.act();
    w.app.close_and_open(&mut w.all);
    assert_eq!(w.app.desk.behind(a), [one, four]);
    // To close it is another word than its cross.
    w.app.desk.end_tool(View::Thing(four));
    w.act();
    assert!(w.app.desk.thing(four).unwrap().settled && w.app.desk.behind(a) == [one]);
    assert!(w.app.desk.needs_page(one));
    // The work is over: nothing goes on there, and a cross is a cross again.
    mark(&mut w, false);
    assert_eq!(w.app.desk.behind(a), []);
    assert!(!w.app.desk.needs_page(one), "no hidden browser after the turn");
    assert!(!w.app.desk.thing(one).unwrap().settled, "the address is still there");
    w.app.desk.shut_tool(View::Thing(three));
    w.act();
    assert!(w.app.desk.thing(three).unwrap().settled);
    // For whoever wants to see all of it from the beginning.
    let b = w.thread(0, "b");
    w.all[0].change(b, |t| t.mark = Mark::Working { work: Work::Think });
    w.rest();
    assert!(w.app.desk.set("agents-pages", "To the side"));
    let id = ThingId(w.all[0].id());
    let new = Thing::new(
        id,
        space,
        Kind::Page { url: "https://five.example".into(), profile: Profile::Agents },
        "five".into(),
        w.all[0].now,
    );
    w.app.desk.go(View::Thing(b));
    w.all[0].put(Thing { from: Some(b), behind: true, ..new });
    w.rest();
    assert_eq!((w.tools().concat(), w.app.desk.behind(b)), (vec![View::Thing(id)], vec![]));
}

/// What nobody asked for is only a row when I want nothing beside, or when its engine says that it is one too many. What I
/// asked for comes all the same.
#[test]
fn what_i_did_not_ask_for_stands_beside_only_when_i_let_it() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    let space = w.all[0].spaces()[0];
    w.app.desk.go(View::Thing(a));
    w.all[0].change(a, |t| t.mark = Mark::Working { work: Work::Think });
    w.rest();
    let opens = |w: &mut World, url: &str, behind: bool, wanted: bool| {
        let id = ThingId(w.all[0].id());
        let kind = Kind::Page { url: url.into(), profile: Profile::Agents };
        let new = Thing::new(id, space, kind, url.into(), w.all[0].now);
        w.all[0].put(Thing { from: Some(a), behind, wanted, ..new });
        w.rest();
        View::Thing(id)
    };
    let first = opens(&mut w, "https://one.example", false, false);
    opens(&mut w, "file:///shop/map.md", true, false);
    assert_eq!(w.tools().concat(), [first], "a file that is one too many");
    let it = w.app.desk.setting("agents-open").unwrap();
    assert_eq!((&*it.name, &*it.now), ("Show files that agents open", "on"), "that is how it comes");
    assert!(w.app.desk.set("agents-open", "As a link"));
    opens(&mut w, "https://two.example", false, false);
    opens(&mut w, "file:///shop/notes.md", false, false);
    assert_eq!(w.tools().concat(), [first]);
    let asked = opens(&mut w, "https://three.example", false, true);
    assert_eq!((w.tools().concat(), w.app.desk.front()), (vec![first, asked], View::Thing(a)));
}

/// The pages that an agent works in are one thing, and what it opens for me another. Each setting counts for its own.
#[test]
fn where_agents_work_and_where_they_open_things_are_two_settings() {
    for (works, opens) in
        [("To the side", "To the side"), ("To the side", "As a link"), ("In the background", "To the side")]
    {
        let mut w = World::new(1);
        let a = w.thread(0, "a");
        let space = w.all[0].spaces()[0];
        w.app.desk.go(View::Thing(a));
        w.all[0].change(a, |t| t.mark = Mark::Working { work: Work::Think });
        w.rest();
        assert!(w.app.desk.set("agents-pages", works) && w.app.desk.set("agents-open", opens));
        let mut comes = |behind: bool, extra: bool| {
            let id = ThingId(w.all[0].id());
            let kind = Kind::Page { url: format!("https://{id}.example"), profile: Profile::Agents };
            let new = Thing::new(id, space, kind, "page".into(), w.all[0].now);
            w.all[0].put(Thing { from: Some(a), behind, extra, ..new });
            w.rest();
            w.tools().concat().contains(&View::Thing(id))
        };
        let all = [comes(true, false), comes(false, false), comes(true, true)];
        assert_eq!(all, [works == "To the side", opens == "To the side", false], "{works}, {opens}");
    }
}

/// That I looked at one page my agent works in, or put it away, says nothing about what it opens for me.
#[test]
fn a_look_at_a_page_that_an_agent_works_in_counts_only_for_such_pages() {
    for opens in ["To the side", "As a link"] {
        let mut w = World::new(1);
        let a = w.thread(0, "a");
        let space = w.all[0].spaces()[0];
        w.app.desk.go(View::Thing(a));
        w.all[0].change(a, |t| t.mark = Mark::Working { work: Work::Think });
        w.rest();
        assert!(w.app.desk.set("agents-open", opens));
        let comes = |w: &mut World, behind: bool, extra: bool| {
            let id = ThingId(w.all[0].id());
            let kind = Kind::Page { url: format!("https://{id}.example"), profile: Profile::Agents };
            let new = Thing::new(id, space, kind, "page".into(), w.all[0].now);
            w.all[0].put(Thing { from: Some(a), behind, extra, ..new });
            w.rest();
            (id, w.tools().concat().contains(&View::Thing(id)))
        };
        let all = |w: &mut World| [(true, false), (false, false), (true, true)].map(|it| comes(w, it.0, it.1).1);
        // To look at what is only a row says nothing about the pages that it works in.
        let (extra, _) = comes(&mut w, true, true);
        w.app.desk.watch(extra);
        assert_eq!(all(&mut w), [false, opens == "To the side", false], "a row was pressed, {opens}");
        let (works, _) = comes(&mut w, true, false);
        w.app.desk.watch(works);
        assert_eq!(all(&mut w), [true, opens == "To the side", false], "it was watched, {opens}");
        w.app.desk.shut_tool(View::Thing(works));
        assert_eq!(all(&mut w), [false, opens == "To the side", false], "it was put away, {opens}");
    }
}

/// My agent opens again what I closed: it stays closed, also after I looked at a page that it works in.
#[test]
fn what_i_closed_stays_closed_after_i_watched_another_page() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    let space = w.all[0].spaces()[0];
    w.app.desk.go(View::Thing(a));
    w.all[0].change(a, |t| t.mark = Mark::Working { work: Work::Think });
    w.rest();
    let [closed, works] = [false, true].map(|behind| {
        let id = ThingId(w.all[0].id());
        let kind = Kind::Page { url: format!("https://{id}.example"), profile: Profile::Agents };
        let new = Thing::new(id, space, kind, "page".into(), w.all[0].now);
        w.all[0].put(Thing { from: Some(a), behind, ..new });
        w.rest();
        id
    });
    w.app.desk.end_tool(View::Thing(closed));
    w.rest();
    w.app.desk.watch(works);
    // So its engine says it.
    w.all[0].change(closed, |t| (t.settled, t.shut, t.behind, t.extra) = (false, true, true, true));
    w.rest();
    w.app.desk.hear(&road(0), Down::Again { page: closed });
    assert!(!w.app.desk.thing(closed).unwrap().settled, "it is open again for its agent");
    assert!(!w.tools().concat().contains(&View::Thing(closed)));
    assert!(w.app.desk.behind(a).contains(&closed), "a row leads to it");
}

/// Under the glass it is the same: a tab for what I asked for, and none for what is to be a row.
#[test]
fn what_nova_opens_under_its_talk_goes_by_the_same_settings() {
    let mut w = World::new(1);
    let nova = w.all[0].make_nova();
    let (shop, space) = (w.thread(0, "Shop"), w.all[0].spaces()[0]);
    w.app.desk.go(View::Thing(shop));
    w.app.desk.reach(true);
    w.rest();
    assert!(w.app.desk.set("agents-open", "As a link"));
    let mut opens = |wanted: bool| {
        let id = ThingId(w.all[0].id());
        let kind = Kind::Page { url: format!("https://{id}.example"), profile: Profile::Agents };
        let new = Thing::new(id, space, kind, "page".into(), w.all[0].now);
        w.all[0].put(Thing { from: Some(nova), wanted, ..new });
        w.rest();
        (id, w.app.desk.front(), w.app.desk.tabs().len())
    };
    let (_, front, tabs) = opens(false);
    assert_eq!((front, tabs), (View::Thing(shop), 1));
    let (asked, front, tabs) = opens(true);
    assert_eq!((front, tabs), (View::Thing(asked), 2));
}

/// Told by a person, 26 December: an agent works in one session, one goes to another fast, and its page stands beside that chat.
#[test]
fn a_page_that_opens_a_page_never_takes_me_out_of_another_session() {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
    let space = w.all[0].spaces()[0];
    w.all[0].change(a, |t| t.mark = Mark::Working { work: Work::Think });
    w.rest();
    let opens = |w: &mut World, name: &str, behind: bool| {
        let id = ThingId(w.all[0].id());
        let kind = Kind::Page { url: format!("https://{name}"), profile: Profile::Agents };
        let new = Thing::new(id, space, kind, name.into(), w.all[0].now);
        w.all[0].put(Thing { from: Some(a), behind, ..new });
        w.rest();
        id
    };
    let (seen, hidden) = (opens(&mut w, "seen.example", false), opens(&mut w, "hidden.example", true));
    assert_eq!(w.app.desk.behind(a), [hidden]);
    for opener in [seen, hidden] {
        for there in [View::Thing(b), View::Control] {
            w.app.desk.go(there);
            let stands = |w: &World| (w.app.desk.front(), w.app.desk.tab().map(|it| it.id), w.app.desk.tabs().len());
            let was = stands(&w);
            let new = w.app.desk.page_from(opener, "https://next.example".into(), "next", false).unwrap();
            w.rest();
            assert_eq!((stands(&w), was.0), (was, there), "I stay where I am");
            w.app.desk.go(View::Thing(a));
            assert!(w.tools().concat().contains(&View::Thing(new)), "it stands beside its own session");
        }
    }
    // Beside the chat in which I write it is there as a tab, and what I look at stays in front (27 December). Before it came
    // in front of that.
    let looks = w.panes().last().unwrap().0;
    let next = w.app.desk.page_from(seen, "https://last.example".into(), "last", false).unwrap();
    assert_eq!((w.app.desk.front(), w.panes().last().unwrap().0), (View::Thing(a), looks));
    assert!(w.tools().concat().contains(&View::Thing(next)));
}

/// Closing the tab leaves the agent at work. Its page can still open another window.
#[test]
fn a_page_opened_after_its_session_tab_closed_waits_for_that_session() {
    for behind in [false, true] {
        let mut w = World::new(1);
        let (a, b) = (w.thread(0, "a"), w.thread(0, "b"));
        w.all[0].change(a, |t| t.mark = Mark::Working { work: Work::Think });
        let opener = ThingId(w.all[0].id());
        let kind = Kind::Page { url: "https://first.example".into(), profile: Profile::Agents };
        let page = Thing::new(opener, w.all[0].spaces()[0], kind, "first".into(), w.all[0].now);
        w.all[0].put(Thing { from: Some(a), behind, ..page });
        w.rest();
        w.app.desk.go(View::Thing(a));
        w.app.desk.close_tab(w.app.desk.tab().unwrap().id);
        w.rest();
        assert_eq!(w.app.desk.front(), View::Thing(b));
        assert!(w.app.desk.needs_page(opener));
        let next = w.app.desk.page_from(opener, "https://next.example".into(), "next", false).unwrap();
        assert!(w.app.desk.needs_page(next), "the next frame must keep the child alive");
        w.rest();
        assert!(w.app.desk.needs_page(next) && w.app.desk.pages_at_work().any(|p| p == next));
        assert_eq!(
            (w.app.desk.front(), w.app.desk.tabs().len(), w.app.desk.carrier(next)),
            (View::Thing(b), 1, Some(a))
        );
        assert!(w.tools().is_empty());
        w.app.desk.go(View::Thing(a));
        assert!(w.tools().concat().contains(&View::Thing(next)));
        assert!(matches!(w.app.desk.thing(next).unwrap().kind, Kind::Page { profile: Profile::Agents, .. }));
    }
}

/// The helpers of a turn in one line: a time only when it is one, and what is to do is a button under it and no words.
#[test]
fn what_ended_says_only_what_one_does_not_see() {
    use nova_desk::words::{Ends, end, helped, outcome};
    let ends = Ends { all: 2, over: 2, stopped: 1, ..Ends::default() };
    assert_eq!(
        (helped(ends, 900), helped(ends, 720_000)),
        ("1 of 2 helpers done, 1 stopped".into(), "1 of 2 helpers done, 1 stopped, 12 min".into())
    );
    assert_eq!(helped(Ends { stopped: 0, ..ends }, 0), "2 helpers done");
    // How it ended stands under its last words with a sign of its own (#730, "The end is beyond doubt").
    assert_eq!(
        (end(&Why::CutOff, 0, 0).unwrap(), outcome(&Why::CutOff, Some(9_000), false).unwrap().1),
        (String::new(), "Interrupted after 9 s".into())
    );
}

/// Taking back a waiting message while disconnected still puts its words and files back in the box after a restart,
/// even when the talk is not loaded when the host answers.
#[test]
fn taking_back_a_message_keeps_its_words_across_a_restart() {
    let mut w = World::new(1);
    let t = w.thread(0, "Checkout");
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
    w.rest();
    w.app.desk.typed(t, "Keep these words");
    w.app.desk.attach(t, vec!["notes.txt".into()]);
    w.app.desk.send(t, None);
    w.rest();
    let m = w.app.said["Keep these words"];
    w.away(0);
    w.app.desk.take_back(t, m);
    w.act();
    w.app.die();
    w.rest();
    let paper = w.app.desk.paper(t);
    assert_eq!(paper.text, "Keep these words");
    assert_eq!(paper.files, ["notes.txt"]);
}

/// Choices for a computer (rights, account, program, clearing disk) survive closing or killing the window,
/// go out once in the order they were chosen, and tell the person when the computer refuses them.
#[test]
fn host_choices_survive_close_go_out_once_in_order_and_report_refusals() {
    let mut w = World::new(2);
    w.all[1].agents = vec![AgentInfo {
        name: "claude".into(),
        label: "Claude".into(),
        version: Some("1.0".into()),
        signed_in: Some(true),
        accounts: Some(Accounts {
            all: vec![
                Account {
                    id: "".into(),
                    name: "Home".into(),
                    signed_in: Some(true),
                    sign_in: String::new(),
                    sign_out: String::new(),
                },
                Account {
                    id: "2".into(),
                    name: "Work".into(),
                    signed_in: Some(true),
                    sign_in: String::new(),
                    sign_out: String::new(),
                },
            ],
            uses: "".into(),
            next: Account {
                id: "3".into(),
                name: "Third".into(),
                signed_in: Some(false),
                sign_in: String::new(),
                sign_out: String::new(),
            },
        }),
        ..AgentInfo::default()
    }];
    w.app.desk.hear(&road(1), Down::Rights(Rights::All));
    w.rest();

    // Queue an account choice while connected, then disconnect before the engine hears it.
    let use_work = DoAccount::Use { agent: "claude".into(), account: "2".into() };
    w.app.desk.do_account(1, use_work.clone());
    w.away(1);
    w.app.desk.let_agents(1, Rights::Reads);
    w.app.desk.choose_program(1, "claude", Some("/opt/claude"));
    w.app.desk.clear_disk(&road(1));
    assert_eq!(w.app.desk.rights_at(1), Some(Rights::Reads));
    w.act();

    // Close and reopen before computer 1 has heard any of these.
    w.app.close_and_open(&mut w.all);
    assert_eq!(w.app.desk.rights_at(1), Some(Rights::Reads));
    w.app.ups.clear();
    w.app.notes.clear();
    w.rest();

    let sent: Vec<_> = w
        .app
        .ups
        .iter()
        .filter_map(|up| match up {
            Up::Do(it) if matches!(it.act, Act::Account(_) | Act::Rights(_) | Act::Program { .. } | Act::Clear) => {
                Some(it.act.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        sent,
        vec![
            Act::Account(use_work),
            Act::Rights(Rights::Reads),
            Act::Program { agent: "claude".into(), file: Some("/opt/claude".into()) },
            Act::Clear,
        ],
        "host choices must survive close and go out once in order"
    );

    // A refusal for Program or Account must be shown to the person.
    w.app.notes.clear();
    w.app.desk.choose_program(1, "claude", Some("/missing"));
    let program_id = w
        .app
        .desk
        .take()
        .into_iter()
        .find_map(|out| match out {
            Out::Say { up: Up::Do(Do { id, act: Act::Program { .. } }), .. } => Some(id),
            _ => None,
        })
        .unwrap();
    w.app.desk.hear(
        &road(1),
        Down::Done {
            id: program_id,
            outcome: Outcome::No(No { code: NoCode::Invalid, words: "No such program.".into() }),
        },
    );
    w.act();
    assert!(w.app.notes.iter().any(|n| n == "No such program."), "notes: {:?}", w.app.notes);
}

/// A window at the first of two computers. Both have Claude Code and Codex, each with a plan of its own.
fn two_with_plans() -> World {
    let mut w = World::new(2);
    w.all.iter_mut().for_each(|c| c.agents = agents());
    w.app = App::here(2, 1);
    w.rest();
    w.plans();
    w
}

impl World {
    fn plans(&mut self) {
        let now = self.app.desk.now();
        for at in 0..2 {
            let used = |agent: &str| Used {
                agent: agent.into(),
                at: now,
                plan: ["max", "pro"][at].into(),
                spans: vec![Span {
                    model: String::new(),
                    minutes: Some(10_080),
                    percent: 12 + at as u8,
                    until: Some(now + 7_200_000 * (at as i64 + 1)),
                }],
                ..Used::default()
            };
            let road = self.app.road(at);
            self.app.desk.hear(&road, Down::Plans(vec![used("claude"), used("codex")]));
        }
    }

    /// How many cards it has, whether the page offers to bring it back, and where it is taken out.
    fn claude(&self) -> (usize, bool, Vec<bool>) {
        let seats = self.app.desk.seats();
        let cards = seats.plans.iter().filter(|it| it.agent == "claude").count();
        let back = seats.joins.iter().any(|it| it.agent == "claude" && it.does == nova_desk::seats::Joins::Back);
        assert!(seats.besides.iter().all(|it| it.key != "claude") || cards > 0);
        assert_eq!(
            self.app.desk.plan_limits().iter().filter(|it| it.agent == "claude").count(),
            cards,
            "at the foot too"
        );
        (cards, back, self.all.iter().map(|c| c.agents[0].out).collect())
    }
}

/// "i liked remove omp and its not gone": another computer had it, so its card stayed.
#[test]
fn what_is_removed_goes_from_all_my_computers_and_one_undo_brings_it_back_everywhere() {
    let mut w = two_with_plans();
    assert_eq!(w.claude(), (2, false, vec![false, false]));
    w.app.desk.take_out("claude");
    let (cards, back, _) = w.claude();
    assert_eq!((cards, back), (0, true), "at once");
    w.rest();
    assert_eq!(w.claude(), (0, true, vec![true, true]));
    assert!(w.app.desk.seats().plans.iter().any(|it| it.agent == "codex"), "and only that one");
    w.app.desk.take_in("claude");
    w.rest();
    assert_eq!(w.claude(), (2, false, vec![false, false]));
}

/// Each computer said that it did it, and is still being asked how its agent is. What it said before is of before, so a press
/// on "Add" in that moment did nothing, and one on "Remove" after it neither.
#[test]
fn what_was_removed_is_out_also_while_a_computer_is_still_asked_how_it_is() {
    let mut w = two_with_plans();
    let done = |w: &mut World| {
        let told = w.app.desk.take().into_iter().filter_map(|out| match out {
            Out::Say { road, up: Up::Do(Do { id, act: Act::Program { file, .. } }) } => Some((road, id, file)),
            _ => None,
        });
        let told: Vec<_> = told.collect();
        for (road, id, _) in &told {
            w.app.desk.hear(road, Down::Done { id: *id, outcome: Outcome::Ok });
        }
        told.into_iter().map(|it| it.2).collect::<Vec<_>>()
    };
    let shows = |w: &World| (w.claude().0, w.claude().1);
    w.app.desk.take();
    w.app.desk.take_out("claude");
    assert_eq!(done(&mut w), [Some(String::new()), Some(String::new())]);
    assert_eq!(shows(&w), (0, true), "both did it");
    w.app.desk.take_in("claude");
    assert_eq!(done(&mut w), [None, None], "the press counts");
    assert_eq!(shows(&w), (2, false), "and it is there again");
}

#[test]
fn a_computer_that_is_away_hears_of_a_removal_when_it_is_back_also_in_the_next_window() {
    let mut w = two_with_plans();
    w.away(1);
    w.app.desk.take_out("claude");
    w.act();
    assert_eq!(w.claude().0, 0, "its old numbers are nobody's");
    w.app.close_and_open(&mut w.all);
    assert!(!w.all[1].agents[0].out, "it has not heard of it");
    w.rest();
    w.plans();
    assert_eq!(w.claude(), (0, true, vec![true, true]));
    // Taken back before that one came again, nothing is out there in the end.
    w.app.desk.take_in("claude");
    w.rest();
    w.away(1);
    w.app.desk.take_out("claude");
    w.app.desk.take_in("claude");
    w.act();
    w.rest();
    assert_eq!(w.claude(), (2, false, vec![false, false]));
}

/// As it is today for whoever removed it before it went from all of them.
#[test]
fn what_is_out_here_has_no_card_here_whatever_another_computer_says() {
    let mut w = two_with_plans();
    let it = &mut w.all[0].agents[0];
    (it.out, it.version) = (true, None);
    w.app.close_and_open(&mut w.all);
    w.rest();
    w.plans();
    assert_eq!(w.claude(), (0, true, vec![true, false]));
    // Where it was never taken out nobody touches its program: that may be one that the person showed.
    w.app.ups.clear();
    w.app.desk.take_in("claude");
    w.rest();
    let told = w.app.ups.iter().filter(|up| matches!(up, Up::Do(Do { act: Act::Program { .. }, .. }))).count();
    assert_eq!((told, w.claude()), (1, (2, false, vec![false, false])));
}

/// The agent's own program may still ask, so only Nova can say this of itself.
#[test]
fn bypass_says_who_asks_nothing() {
    let all = nova_desk::settings::ways(Some(Rights::Reads)).map(|it| (it.rights, it.about)).collect::<Vec<_>>();
    assert!(all.contains(&(Rights::All, "Nova never asks")), "{all:?}");
    assert!(!all.iter().any(|it| it.1.starts_with("Nothing is asked")));
}

/// Devin stood there twice, "Install" and "Also set up", and nothing said that the second was on another computer.
#[test]
fn what_is_only_on_another_computer_is_said_with_the_name_of_that() {
    let mut w = World::new(2);
    let devin = |version: Option<&str>| AgentInfo {
        name: "devin".into(),
        label: "Devin".into(),
        version: version.map(Into::into),
        signed_in: version.map(|_| true),
        ..AgentInfo::default()
    };
    w.all[0].agents = vec![devin(None)];
    w.all[1].agents = [vec![devin(Some("1"))], agents()].concat();
    w.app = App::here(2, 1);
    w.rest();
    let now = w.app.desk.now();
    let spans = vec![Span { model: String::new(), minutes: Some(300), percent: 4, until: Some(now + 7_200_000) }];
    let used = Used { agent: "claude".into(), at: now, plan: "max".into(), spans, ..Used::default() };
    w.app.desk.hear(&road(1), Down::Plans(vec![used]));
    let on = w.app.desk.nick(1);
    let seats = w.app.desk.seats();
    assert_eq!(seats.plans[0].about, format!("Max, on {on}"));
    assert_eq!(seats.joins.iter().map(|it| &*it.name).collect::<Vec<_>>(), ["Devin"]);
    let besides: Vec<_> = seats.besides.iter().map(|it| it.says.clone()).collect();
    assert!(besides.contains(&format!("Devin on {on}")), "{besides:?}");
}

/// Whoever has two of one make never gives them names, and each asks to be let in as "Mac mini".
#[test]
fn two_computers_of_one_name_are_told_apart_wherever_one_is_named() {
    let mut w = World::new(3);
    for at in [0, 1] {
        w.all[at].me.name = "Mac mini".into();
    }
    w.app = App::here(3, 1);
    w.rest();
    let named = |w: &World| w.app.desk.computers().iter().map(|it| it.name.to_owned()).collect::<Vec<_>>();
    // In the order of their ids, as in one word, and so the same on every device.
    let first = usize::from(w.all[1].me.id < w.all[0].me.id);
    let mut all = ["Mac mini", "Mac mini 2", "PC 2"].map(String::from);
    all[..2].rotate_left(first);
    assert_eq!(named(&w), all);
    assert_eq!(["Mini", "Mini 2"][usize::from(first != 0)], w.app.desk.nick(0));
    let d = &w.app.desk;
    assert_eq!((d.computer_of(0), d.computer_of(1)), (Some(&*all[0]), Some(&*all[1])));
    // What is kept is known in the same way before they answer.
    w.app.close_and_open(&mut w.all);
    assert_eq!(named(&w), all);
    w.rest();
    // The number stays with its computer while the other one is away, also in a window that opens then.
    w.away(first);
    assert_eq!(named(&w), all);
    w.app.close_and_open(&mut w.all);
    assert_eq!(named(&w), all);
}

/// What agents may do was chosen again at the computer while this device was away. The choice from here comes too late.
#[test]
fn a_choice_of_rights_that_comes_too_late_says_so_and_shows_what_counts() {
    let mut w = World::new(2);
    w.app.desk.hear(&road(1), Down::Rights(Rights::Asks));
    w.rest();
    w.app.desk.let_agents(1, Rights::All);
    let id = w.app.desk.take().into_iter().find_map(|out| match out {
        Out::Say { up: Up::Do(Do { id, act: Act::Rights(_) }), .. } => Some(id),
        _ => None,
    });
    w.app.desk.hear(&road(1), Down::Rights(Rights::Reads));
    let words = "An older choice came too late.";
    let outcome = Outcome::No(No { code: NoCode::Late, words: words.into() });
    w.app.desk.hear(&road(1), Down::Done { id: id.unwrap(), outcome });
    w.act();
    assert_eq!(w.app.desk.rights_at(1), Some(Rights::Reads));
    assert_eq!(w.app.notes.iter().filter(|it| *it == words).count(), 1, "{:?}", w.app.notes);
}

/// Stopping state clears when the link is replaced, when Stop is refused, or when an unloaded session moves on to a new turn.
#[test]
fn stopping_does_not_get_stuck_after_unlink_refusal_or_unloaded_next_turn() {
    // Path A: re-linking drops transient Act::Stop while the session is still busy.
    let mut w = World::new(1);
    let t = w.thread(0, "Payments");
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
    w.rest();
    w.app.desk.stop(t);
    assert!(w.app.desk.stopping(t));
    assert_eq!(w.app.desk.button(t), Round::Stopping);
    w.app.link_anew(&mut w.all, 0);
    w.rest();
    assert!(!w.app.desk.stopping(t), "re-linking dropped Stop so stopping must clear");
    assert_eq!(w.app.desk.button(t), Round::Stop);

    // Path B: Stop is refused (e.g. guest Forbidden) while the session stays busy.
    w.app.desk.stop(t);
    assert!(w.app.desk.stopping(t));
    let stop_id = w
        .app
        .desk
        .take()
        .into_iter()
        .find_map(|out| match out {
            Out::Say { up: Up::Do(Do { id, act: Act::Stop { .. } }), .. } => Some(id),
            _ => None,
        })
        .unwrap();
    w.app.desk.hear(
        &road(0),
        Down::Done {
            id: stop_id,
            outcome: Outcome::No(No { code: NoCode::Forbidden, words: "Only the owner can stop it.".into() }),
        },
    );
    w.act();
    assert!(!w.app.desk.stopping(t), "refused Stop must clear stopping");
    assert_eq!(w.app.desk.button(t), Round::Stop);

    // Path C: Stop pressed while Chat is unloaded, Stop succeeds, then a new turn runs without leaving busy().
    let behind = w.thread_behind("Helper");
    w.all[0].change(behind, |it| {
        it.mark = Mark::Working { work: Work::Run };
        it.line = "Running tests".into();
    });
    w.rest();
    w.app.desk.stop(behind);
    assert!(w.app.desk.stopping(behind));
    let stop2 = w
        .app
        .desk
        .take()
        .into_iter()
        .find_map(|out| match out {
            Out::Say { up: Up::Do(Do { id, act: Act::Stop { .. } }), .. } => Some(id),
            _ => None,
        })
        .unwrap();
    w.all[0].change(behind, |it| it.line = "Stopping".into());
    w.rest();
    w.app.desk.hear(&road(0), Down::Done { id: stop2, outcome: Outcome::Ok });
    w.act();
    assert!(w.app.desk.stopping(behind), "still stopping while host reports Stopping");
    w.all[0].change(behind, |it| {
        it.mark = Mark::Working { work: Work::Think };
        it.line = "Thinking".into();
    });
    w.rest();
    assert!(!w.app.desk.stopping(behind), "new turn on unloaded session must clear stopping");
}

/// The line broke, and whether that computer is away is not known yet. Nobody says so, and what is written goes once.
#[test]
fn a_line_that_broke_is_connecting_until_somebody_knows_more() {
    let mut w = World::new(1);
    let t = w.thread(0, "Payments");
    w.app.desk.hear(&road(0), Down::Bye { words: nova_model::COMING.into() });
    w.act();
    let reach = |w: &World| w.app.desk.computers()[0].reach;
    assert_eq!((reach(&w), w.app.desk.absent_from(t)), (Reach::Coming, None));
    w.app.desk.typed(t, "Also the refunds");
    w.app.desk.send(t, None);
    w.act();
    w.app.desk.hear(&road(0), Down::Bye { words: nova_model::AWAY.into() });
    w.act();
    assert_eq!(reach(&w), Reach::Away);
    // Who is away already does not become unsure again.
    w.app.desk.hear(&road(0), Down::Bye { words: nova_model::COMING.into() });
    w.act();
    assert_eq!(reach(&w), Reach::Away);
    w.app.cut(&mut w.all, 0);
    w.rest();
    assert_eq!((reach(&w), w.app.notes.len()), (Reach::Here, 0));
    let said = w.all[0].taken.len();
    w.away(0);
    w.rest();
    assert_eq!((said, w.all[0].taken.len()), (1, 1), "it went once");
}

/// At the start and after a new line nobody has said yet that the computer is away. A talk that is not loaded said so at once.
#[test]
fn a_talk_that_is_not_loaded_calls_nobody_away_while_the_line_is_made() {
    let mut w = World::new(1);
    let t = w.thread_behind("Payments");
    w.app.link_anew(&mut w.all, 0);
    w.app.desk.go(View::Thing(t));
    w.app.desk.take();
    assert_eq!(w.app.desk.computers()[0].reach, Reach::Coming);
    let around = w.app.desk.around(t);
    assert_eq!((around.loaded, around.trouble), (false, None));
    // It did not come about: now it is said, and why there is nothing to see.
    w.app.desk.hear(&road(0), Down::Bye { words: nova_model::AWAY.into() });
    let says = w.app.desk.around(t).trouble.unwrap();
    assert!(says.starts_with(words::COMPUTER_AWAY) && says.contains(words::SHOWS_LATER), "{says}");
}

type Press = fn(&mut Desk, ThingId, ItemId);

/// What ends something there: its name, the press, and what goes out for it.
const STOPS: [(&str, Press, fn(&Act) -> bool); 5] = [
    ("the turn", |d, t, _| d.stop(t), |it| matches!(it, Act::Stop { .. })),
    ("a command", |d, t, item| d.stop_call(t, item), |it| matches!(it, Act::StopCall { .. })),
    ("send now", |d, t, item| d.send_now(t, item), |it| matches!(it, Act::SendNow { .. })),
    ("a server", |d, t, _| d.turn_job(t, JobId(t.0), false), |it| matches!(it, Act::Job { .. })),
    (
        "a plan",
        |d, t, _| d.do_plan(DoPlan::Stop { thing: t, step: None, seen: None }),
        |it| matches!(it, Act::Plan(DoPlan::Stop { .. })),
    ),
];

/// Whoever pressed Stop in the first second was told that the computer is away, and the agent went on.
#[test]
fn stop_waits_for_a_line_that_is_being_made_and_goes_out_once() {
    // The first try can fail, and the next one is there a moment later.
    for (what, press, is) in STOPS {
        for fails in [false, true] {
            let mut w = World::new(1);
            let t = w.thread(0, "Payments");
            let item = w.all[0].add(t, Body::Words { text: "I begin.".into(), done: true });
            w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
            w.rest();
            w.app.link_anew(&mut w.all, 0);
            w.act();
            assert_eq!(w.app.desk.computers()[0].reach, Reach::Coming);
            assert!(w.app.desk.can_stop(t), "{what}: its Stop is there");
            w.app.notes.clear();
            press(&mut w.app.desk, t, item);
            w.act();
            // Nothing shows for some of them that it was pressed, so it is pressed again.
            press(&mut w.app.desk, t, item);
            w.act();
            let sent = |w: &World| w.app.ups.iter().filter(|up| matches!(up, Up::Do(it) if is(&it.act))).count();
            assert_eq!((sent(&w), &w.app.notes), (0, &vec![]), "{what}: too early, and nobody is away");
            if fails {
                w.app.desk.hear(&road(0), Down::Bye { words: nova_model::AWAY.into() });
                w.act();
            }
            w.rest();
            assert_eq!(sent(&w), 1, "{what}, after a try that failed: {fails}");
            w.away(0);
            w.rest();
            assert_eq!(sent(&w), 1, "{what}: once");
        }
    }
}

/// "It has not stopped yet" is said of an agent that heard it, so the time runs from when it went out.
#[test]
fn a_stop_that_waits_for_the_line_is_not_called_slow() {
    let mut w = World::new(1);
    let t = w.thread(0, "Payments");
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
    w.rest();
    w.app.link_anew(&mut w.all, 0);
    w.act();
    w.app.desk.stop(t);
    assert_eq!((w.app.desk.button(t), w.app.desk.stops_in(t)), (Round::Stopping, None));
    // Longer than a slow agent may take, and shorter than it waits at all: see the next test.
    w.app.now += 20_000;
    w.act();
    assert_eq!(w.app.desk.stops_in(t), None);
    let host = w.all[0].me.clone();
    let nova = ThingId(host.id.0);
    let start = StartId(w.all[0].id());
    w.app.desk.hear(&road(0), Down::Welcome { protocol: PROTOCOL, host, start, nova });
    assert_eq!((w.app.desk.button(t), w.app.desk.stops_in(t)), (Round::Stopping, Some(3_000)));
}

/// It names no turn. Sent when the line is back after two hours, it would end what runs there by then.
#[test]
fn a_stop_waits_half_a_minute_for_the_line_and_then_it_goes_nowhere_and_says_so() {
    for (what, press, is) in STOPS {
        for fails in [false, true] {
            let mut w = World::new(1);
            let t = w.thread(0, "Payments");
            let item = w.all[0].add(t, Body::Words { text: "I begin.".into(), done: true });
            w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
            w.rest();
            w.app.link_anew(&mut w.all, 0);
            w.act();
            let pressed = w.app.now;
            w.app.notes.clear();
            press(&mut w.app.desk, t, item);
            w.act();
            if fails {
                w.app.desk.hear(&road(0), Down::Bye { words: nova_model::AWAY.into() });
                w.act();
            }
            assert!(w.app.desk.due().is_some_and(|at| at <= pressed + 30_000), "{what}: the window sleeps through it");
            w.app.now = pressed + 29_999;
            w.act();
            assert_eq!(w.app.notes, Vec::<String>::new(), "{what}: too early");
            w.app.now = pressed + 30_000;
            w.act();
            // Of one that did not fail yet nobody knows that it is away.
            let who = if fails { words::COMPUTER_AWAY } else { words::COMPUTER_SILENT };
            assert_eq!(w.app.notes, [words::no_stop(who)], "{what}, after a try that failed: {fails}");
            assert!(!w.app.desk.stopping(t), "{what}: it goes on, and says so");
            assert!(w.app.desk.due().is_none_or(|at| at > w.app.now), "{what}: it is done with");
            w.app.now += 2 * 60 * 60_000;
            w.rest();
            let sent = |w: &World| w.app.ups.iter().filter(|up| matches!(up, Up::Do(it) if is(&it.act))).count();
            assert_eq!(sent(&w), 0, "{what}: it ends what runs there now");
            press(&mut w.app.desk, t, item);
            w.act();
            assert_eq!(sent(&w), 1, "{what}: pressed again it goes out");
        }
    }
}

/// The first line can be given up for a fresh one before anybody greets. What was pressed meanwhile was gone without a word.
#[test]
fn a_stop_that_waits_goes_out_with_a_fresh_line_and_its_time_runs_on() {
    for (what, press, is) in STOPS {
        for comes in [true, false] {
            let mut w = World::new(1);
            let t = w.thread(0, "Payments");
            let item = w.all[0].add(t, Body::Words { text: "I begin.".into(), done: true });
            w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
            w.rest();
            w.app.link_anew(&mut w.all, 0);
            w.act();
            w.app.notes.clear();
            press(&mut w.app.desk, t, item);
            w.act();
            let (pressed, stops) = (w.app.now, w.app.desk.stopping(t));
            w.app.now += 5_000;
            w.app.link_anew(&mut w.all, 0);
            w.act();
            assert_eq!(w.app.desk.stopping(t), stops, "{what}: what it said is gone");
            assert_eq!(w.app.notes, Vec::<String>::new(), "{what}: there is nothing to say yet");
            let sent = |w: &World| w.app.ups.iter().filter(|up| matches!(up, Up::Do(it) if is(&it.act))).count();
            if comes {
                w.rest();
                assert_eq!(sent(&w), 1, "{what}: it went with the line before");
                // What left on a line that broke is not sent once more: nobody knows whether it did its work.
                w.app.link_anew(&mut w.all, 0);
                w.rest();
                assert_eq!(sent(&w), 1, "{what}: once");
                continue;
            }
            w.app.now = pressed + 30_000;
            w.act();
            assert_eq!(w.app.notes, [words::no_stop(words::COMPUTER_SILENT)], "{what}");
            assert!(!w.app.desk.stopping(t), "{what}: it goes on, and says so");
            w.rest();
            assert_eq!(sent(&w), 0, "{what}: too late");
        }
    }
}

/// The line had just broken, and this window did not know it yet: the Stop left and never arrived. It said for ever that it stops.
#[test]
fn a_stop_that_left_as_the_line_broke_is_given_up_too() {
    for (what, press, is) in STOPS {
        for breaks in [false, true] {
            let mut w = World::new(1);
            let t = w.thread(0, "Payments");
            let item = w.all[0].add(t, Body::Words { text: "I begin.".into(), done: true });
            w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
            w.rest();
            w.app.notes.clear();
            press(&mut w.app.desk, t, item);
            w.act();
            let sent = |w: &World| w.app.ups.iter().filter(|up| matches!(up, Up::Do(it) if is(&it.act))).count();
            assert_eq!(sent(&w), 1, "{what}: its computer is there, as far as anybody knows");
            let pressed = w.app.now;
            if breaks {
                w.app.desk.hear(&road(0), Down::Bye { words: nova_model::COMING.into() });
                w.act();
            }
            assert!(w.app.desk.due().is_some_and(|at| at <= pressed + 30_000), "{what}: the window sleeps through it");
            w.app.now = pressed + 29_999;
            w.act();
            assert_eq!(w.app.notes, Vec::<String>::new(), "{what}: too early");
            w.app.now = pressed + 30_000;
            w.act();
            // It can have arrived, so nobody says that nothing there can be stopped.
            let says = matches!(&w.app.notes[..], [one] if one.starts_with("No response: "));
            assert!(says, "{what}, and it heard of a break: {breaks}: {:?}", w.app.notes);
            assert!(!w.app.desk.stopping(t), "{what}: it goes on, and says so");
        }
    }
}

/// What its agent may do goes out before all else, and its computer has to answer that first. It never did, and the talk said
/// for ever that it stops.
#[test]
fn a_stop_behind_what_nobody_answers_is_given_up_too() {
    let mut w = World::new(1);
    let t = w.thread(0, "Payments");
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
    w.rest();
    w.app.link_anew(&mut w.all, 0);
    w.act();
    w.app.notes.clear();
    w.app.desk.let_here(t, Rights::Reads);
    w.app.desk.stop(t);
    let pressed = w.app.now;
    let host = w.all[0].me.clone();
    let nova = ThingId(host.id.0);
    let start = StartId(w.all[0].id());
    w.app.desk.hear(&road(0), Down::Welcome { protocol: PROTOCOL, host, start, nova });
    w.act();
    let left = |w: &World| w.app.ups.iter().any(|up| matches!(up, Up::Do(it) if matches!(it.act, Act::Stop { .. })));
    assert!(!left(&w), "the other one goes first");
    w.app.now = pressed + 20_000;
    w.act();
    assert_eq!((w.app.desk.button(t), w.app.desk.stops_in(t)), (Round::Stopping, None), "nobody there heard of it");
    w.app.now = pressed + 30_000;
    w.act();
    assert_eq!(w.app.notes, [words::no_stop(words::COMPUTER_SILENT)]);
    assert!(!w.app.desk.stopping(t) && !left(&w));
}

/// It waited with the Stops, and nobody took it back: two hours later a server started.
#[test]
fn a_server_is_not_started_by_a_press_that_waited_for_the_line() {
    let mut w = World::new(1);
    let t = w.thread(0, "Payments");
    w.rest();
    w.app.link_anew(&mut w.all, 0);
    w.act();
    w.app.notes.clear();
    w.app.desk.turn_job(t, JobId(t.0), true);
    w.act();
    assert_eq!(w.app.notes, [words::no_change(words::COMPUTER_SILENT)], "nobody said that it is away");
    w.app.now += 2 * 60 * 60_000;
    w.rest();
    let starts =
        |w: &World| w.app.ups.iter().filter(|up| matches!(up, Up::Do(it) if matches!(it.act, Act::Job { .. }))).count();
    assert_eq!(starts(&w), 0);
    w.app.desk.turn_job(t, JobId(t.0), true);
    w.act();
    assert_eq!(starts(&w), 1, "pressed again it goes out");
}

/// What its agent may do goes out before it, and is not answered yet.
#[test]
fn end_now_that_waits_goes_out_once_however_often_it_is_pressed() {
    let mut w = World::new(1);
    let t = w.thread(0, "Payments");
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
    w.rest();
    w.app.desk.stop(t);
    w.app.desk.let_here(t, Rights::Reads);
    w.app.desk.end_now(t);
    w.app.desk.end_now(t);
    w.act();
    w.rest();
    let ends = w.app.ups.iter().filter(|up| matches!(up, Up::Do(it) if matches!(it.act, Act::End { .. })));
    assert_eq!(ends.count(), 1);
}

/// Three presses in three sessions, and one thing to say.
#[test]
fn several_stops_that_no_line_came_for_say_so_once() {
    let mut w = World::new(1);
    let all = ["Payments", "Stock", "Till"].map(|name| w.thread(0, name));
    all.iter().for_each(|t| w.all[0].change(*t, |it| it.mark = Mark::Working { work: Work::Run }));
    w.rest();
    w.app.link_anew(&mut w.all, 0);
    w.act();
    w.app.notes.clear();
    all.iter().for_each(|t| w.app.desk.stop(*t));
    w.app.now += 30_000;
    w.act();
    assert_eq!(w.app.notes, [words::no_stop(words::COMPUTER_SILENT)]);
    assert!(all.iter().all(|t| !w.app.desk.stopping(*t)));
}

/// It stood under an answer that was fine, and nobody could do anything with it.
#[test]
fn the_note_of_a_program_that_rested_is_not_shown_and_what_ended_with_it_is() {
    let mut w = World::new(1);
    let t = w.thread(0, "a");
    w.app.desk.go(View::Thing(t));
    w.rest();
    let old = "Codex had nothing to do for a while, so Nova ended its program. If it left something running, that has ended too.";
    w.all[0].add(t, Body::Words { text: "It is done.".into(), done: true });
    w.all[0].add(t, Body::Note(old.into()));
    w.all[0].add(t, Body::Note("Ended with it: npm run dev".into()));
    w.rest();
    let ends: Vec<_> =
        w.rows(t).iter().filter_map(|it| if let Is::End(it) = it { Some(it.clone()) } else { None }).collect();
    assert_eq!(ends, ["Ended with it: npm run dev"]);
}

#[test]
fn command_wait_has_no_done_tick_in_the_list_or_parent() {
    use nova_model::{Background, Fares};
    let mut w = World::new(1);
    let a = w.thread(0, "Build");
    w.app.desk.focus(false);
    for serves in [false, true] {
        w.all[0].change(a, |t| {
            t.mark = Mark::Fresh;
            t.background = Some(Background { count: 1, names: vec!["build".into()], serves });
        });
        w.rest();
        let row = w.app.desk.entry(a).unwrap();
        let helper = w.app.desk.helper(a).unwrap();
        assert_eq!(row.sign, if serves { Sign::New } else { Sign::Waits });
        assert_eq!(helper.fares(0), if serves { Fares::Done } else { Fares::Waits });
        assert_eq!(helper.took.is_some(), serves);
        assert_eq!(w.app.desk.can_stop(a), !serves, "Stop ends what it waits for, and never a server");
    }
}

/// What a session left running is of its owner, so a guest gets a Stop for a turn and for nothing else.
#[test]
fn a_guest_gets_no_stop_for_a_command_that_a_session_waits_for() {
    let mut w = World::new(1);
    let t = w.thread(0, "Build");
    w.all[0].room = true;
    w.all[0].change(t, |it| it.commands = vec!["a command".into()]);
    w.app.link_anew(&mut w.all, 0);
    w.rest();
    assert!(w.app.desk.is_guest(t) && w.app.desk.entry(t).unwrap().sign == Sign::Waits);
    assert!(!w.app.desk.can_stop(t), "it would do nothing");
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Think });
    w.rest();
    assert!(w.app.desk.can_stop(t), "a turn is stopped by whoever may ask");
}

#[test]
fn an_open_session_keeps_default_when_a_newer_one_arrives() {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    let first = w.all[0].thread(shop, "first");
    w.all[0].change(first, |t| t.touched = 1);
    for n in 1..8 {
        w.all[0].thread(shop, &format!("s{n}"));
    }
    w.rest();
    w.app.desk.go(View::Thing(first));
    w.rest();
    w.all[0].thread(shop, "newest");
    w.rest();
    assert!(w.app.desk.is_default(first), "{:?}", left(&w));
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert!(w.app.desk.is_default(first), "{:?}", left(&w));
    let tab = w.app.desk.tab().unwrap().id;
    w.app.desk.close_tab(tab);
    w.rest();
    assert!(w.app.desk.is_default(first), "that nobody has it open any more takes no row away");
    w.all[0].now += 1000;
    w.all[0].thread(shop, "the next");
    w.rest();
    assert!(!w.app.desk.is_default(first), "{:?}", left(&w));
}

fn website_stays(working: bool) {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    let site = w.all[0].space("Website");
    let first = w.all[0].thread(site, "first");
    w.all[0].change(first, |t| t.touched = 1);
    for n in 0..8 {
        let id = w.all[0].thread(shop, &format!("s{n}"));
        if working {
            w.all[0].change(id, |t| t.mark = WORKS);
        } else {
            w.rest();
            w.app.desk.go(View::Thing(id));
        }
    }
    w.rest();
    assert!(left(&w).contains(&"+Website 1".into()));
    w.app.desk.go(View::Thing(first));
    w.rest();
    assert!(left(&w).contains(&"+Website 1".into()), "{:?}", left(&w));
    w.all[0].change(first, |t| t.touched += 10_000_000);
    w.rest();
    assert!(left(&w).contains(&"+Website 1".into()));
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert!(left(&w).contains(&"+Website 1".into()), "{:?}", left(&w));
}

#[test]
fn website_stays_below_eight_working() {
    website_stays(true);
}

#[test]
fn website_stays_below_eight_open() {
    website_stays(false);
}

#[test]
fn a_kept_folder_stands_above_more_folders_when_empty() {
    let mut w = World::new(1);
    let shop = w.thread(0, "only");
    w.app.desk.put_in_group(shop, Some("Shop"));
    w.rest();
    w.app.desk.settle(shop, true);
    for n in 0..16 {
        let space = w.all[0].space(&format!("A{n}"));
        w.all[0].thread(space, &format!("s{n}"));
    }
    w.rest();
    assert_eq!(left(&w)[9], "+Shop 0", "{:?}", left(&w));
    assert_eq!(left(&w).last().unwrap(), "2 more folders");
}

#[test]
fn an_older_row_in_another_window_cannot_remove_an_empty_group() {
    let mut w = World::new(1);
    let id = w.thread(0, "only");
    w.app.desk.put_in_group(id, Some("Trip"));
    w.rest();
    let mut other = App::new(1, 17);
    other.settle(&mut w.all, &mut w.rng);
    for app in [&mut w.app, &mut other] {
        app.desk.shares("taste", &[]);
        assert_eq!(app.desk.own_groups(), ["Trip"]);
    }
    w.app.desk.put_in_group(id, None);
    w.rest();
    let news = w.app.desk.shares("taste", &[]).unwrap();
    other.desk.hear_shared("taste", &news);
    other.act(&mut w.all);
    other.settle(&mut w.all, &mut w.rng);
    other.desk.resize(1);
    other.settle(&mut w.all, &mut w.rng);
    let reply = other.desk.shares("taste", &[]).unwrap();
    w.app.desk.hear_shared("taste", &reply);
    assert_eq!(w.app.desk.own_groups(), ["Trip"]);
    assert_eq!(other.desk.own_groups(), ["Trip"]);
}

fn working_beside(w: &mut World, count: usize) {
    let shop = w.all[0].spaces()[0];
    for n in 0..count {
        let id = w.all[0].thread(shop, &format!("s{n}"));
        w.all[0].change(id, |t| t.mark = WORKS);
    }
    w.rest();
}

#[test]
fn open_part_new_session_beside_eight_working() {
    let mut w = World::new(1);
    working_beside(&mut w, 8);
    let id = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.choose_project(id, w.all[0].spaces()[0]);
    w.app.desk.typed(id, "hello");
    w.app.desk.send(id, None);
    w.act();
    assert!(w.app.desk.is_default(id), "{:?}", left(&w));
    w.rest();
    assert!(w.app.desk.is_default(id));
}

#[test]
fn group_record_survives_an_assignment_that_is_cancelled() {
    let mut w = World::new(2);
    let id = w.thread(1, "away");
    // Only a replaced computer has no route. A disconnected one can still receive the edit.
    w.all[1].begin_new();
    w.rest();
    w.app.desk.make_group("Trip");
    w.app.desk.put_in_group(id, Some("Trip"));
    w.act();
    assert!(w.app.desk.pending_changes(id));
    w.app.desk.cancel_changes(id);
    w.act();
    assert_eq!(w.app.desk.thing(id).unwrap().group, None);
    assert_eq!(w.app.desk.own_groups(), ["Trip"]);
}

fn recreate(rename: bool) {
    let mut w = World::new(1);
    let id = w.thread(0, "only");
    let mut other = App::new(1, 17);
    other.settle(&mut w.all, &mut w.rng);
    w.app.desk.make_group("Trip");
    w.rest();
    let news = w.app.desk.shares("taste", &[]).unwrap();
    other.desk.hear_shared("taste", &news);
    w.app.desk.put_in_group(id, Some("Trip"));
    w.rest();
    other.settle(&mut w.all, &mut w.rng);
    w.app.desk.shares("taste", &[]);
    other.desk.shares("taste", &[]);
    if rename {
        w.app.desk.rename_group("Trip", "Plans");
    } else {
        w.app.desk.drop_group("Trip");
    }
    w.rest();
    let gone = w.app.desk.shares("taste", &[]).expect("shared immediately");
    other.desk.hear_shared("taste", &gone);
    other.settle(&mut w.all, &mut w.rng);
    other.now += 100;
    other.act(&mut w.all);
    assert_eq!(other.desk.make_group("Trip"), "Trip");
    other.settle(&mut w.all, &mut w.rng);
    w.app.desk.hear_shared("taste", &other.desk.shares("taste", &[]).unwrap());
    w.app.desk.resize(1);
    w.rest();
    other.desk.hear_shared("taste", &w.app.desk.shares("taste", &[]).unwrap());
    other.desk.hear_shared("taste", &gone);
    assert!(other.desk.own_groups().contains(&"Trip".into()));
    assert_eq!(w.app.desk.own_groups(), other.desk.own_groups());
}

#[test]
fn group_record_recreated_after_rename() {
    recreate(true);
}

#[test]
fn group_record_recreated_after_removal() {
    recreate(false);
}

#[test]
fn group_record_storm() {
    let mut w = World::new(1);
    let mut other = App::new(1, 17);
    let shop = w.all[0].spaces()[0];
    let ids: Vec<_> = (0..12).map(|n| w.all[0].thread(shop, &format!("s{n}"))).collect();
    w.rest();
    other.settle(&mut w.all, &mut w.rng);
    // The window queues the shared bytes alongside local writes, in the order they arrive.
    let hear = |app: &mut App, news: Vec<u8>| {
        let disk = app.desk.hear_shared("taste", &news);
        app.soon.insert("taste".into(), Some(disk));
    };
    let mut replies = vec![];
    let mut rng = Rng(843);
    let mut pending = vec![];
    let mut kept = std::collections::BTreeSet::new();
    let mut parts = HashMap::new();
    for n in 0..200 {
        w.app.now += 100;
        w.act();
        let id = ids[rng.to(ids.len())];
        let name = format!("Trip {}", rng.to(6));
        let d = &mut w.app.desk;
        match rng.to(9) {
            0 => {
                kept.insert(d.make_group(&name));
            }
            1 if kept.remove(&name) => {
                let to = format!("Plan {n}");
                d.rename_group(&name, &to);
                kept.insert(to);
            }
            2 => {
                kept.remove(&name);
                d.drop_group(&name);
            }
            3 => {
                kept.insert(name.clone());
                d.put_in_group(id, Some(&name));
                parts.remove(&id);
            }
            4 => d.put_in_group(id, None),
            5 if d.thing(id).is_some_and(|t| !t.settled && t.group.is_none()) => {
                parts.entry(id).or_insert_with(|| d.is_default(id));
                d.go(View::Thing(id));
            }
            6 => {
                let tab = d.tabs().iter().find(|t| t.main == View::Thing(id)).map(|t| t.id);
                if let Some(tab) = tab {
                    d.close_tab(tab);
                    parts.remove(&id);
                }
            }
            7 => {
                d.settle(id, !d.thing(id).unwrap().settled);
                parts.remove(&id);
            }
            _ => w.app.close_and_open(&mut w.all),
        }
        w.rest();
        for (&id, &default) in &parts {
            assert_eq!(w.app.desk.is_default(id), default, "step {n}: {id}");
        }
        if let Some(news) = w.app.desk.shares("taste", &[]) {
            pending.push(news);
        }
        if n % 13 == 0 {
            kept.insert(other.desk.make_group(&format!("Other {n}")));
            other.settle(&mut w.all, &mut w.rng);
            replies.push(other.desk.shares("taste", &[]).unwrap());
        }
        if !pending.is_empty() && rng.to(2) == 0 {
            hear(&mut other, pending.swap_remove(rng.to(pending.len())));
        }
    }
    while !pending.is_empty() {
        hear(&mut other, pending.swap_remove(rng.to(pending.len())));
    }
    while !replies.is_empty() {
        hear(&mut w.app, replies.swap_remove(rng.to(replies.len())));
    }
    other.settle(&mut w.all, &mut w.rng);
    let names = kept.into_iter().collect::<Vec<_>>();
    w.app.flush();
    other.flush();
    assert_eq!(w.app.disk["taste"], other.disk["taste"]);
    for app in [&mut w.app, &mut other] {
        assert_eq!(app.desk.own_groups(), names);
        app.close_and_open(&mut w.all);
        app.settle(&mut w.all, &mut w.rng);
        assert_eq!(app.desk.own_groups(), names);
    }
}

#[test]
fn group_record_before_the_rows_keeps_the_sessions_and_rows_alone_keep_the_old_name() {
    for record in [true, false] {
        let mut w = World::new(1);
        let id = w.thread(0, "a");
        w.app.desk.put_in_group(id, Some("Autumn"));
        w.rest();
        if record {
            w.app.flush();
            let mut remote = Desk::open([("taste".into(), w.app.disk["taste"].clone())], w.app.now + 100, [8; 16]);
            remote.rename_group("Autumn", "Winter");
            remote.take();
            w.app.desk.hear_shared("taste", &remote.shares("taste", &[]).unwrap());
            w.rest();
            assert_eq!(w.app.desk.own_groups(), ["Autumn", "Winter"]);
            assert!(left(&w).contains(&"+Autumn 1".into()));
        }
        w.all[0].change(id, |t| t.group = Some("Winter".into()));
        w.rest();
        if !record {
            assert!(left(&w).contains(&"+Autumn 0".into()));
            w.app.desk.drop_group("Autumn");
            w.rest();
        }
        assert_eq!(w.app.desk.own_groups(), ["Winter"]);
        assert_eq!(left(&w).last().unwrap(), "+Winter 1");
    }
}

#[test]
fn open_part_in_front_has_a_visible_row_inside_the_limit() {
    let mut w = World::new(1);
    let a = w.thread(0, "a");
    let b = w.thread(0, "b");
    working_beside(&mut w, 9);
    for (front, back) in [(b, a), (a, b)] {
        w.app.desk.go(View::Thing(front));
        w.rest();
        anew(&mut w);
        assert!(w.app.desk.is_default(front), "{:?}", left(&w));
        assert!(!w.app.desk.is_default(back));
        assert_eq!(left(&w)[10], "2 more");
    }
}

#[test]
fn the_open_session_stands_in_a_named_group_where_it_stood() {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    let [a, b, c] = ["a", "b", "c"].map(|name| w.all[0].thread(shop, name));
    for (i, id) in [a, b, c].into_iter().enumerate() {
        w.all[0].change(id, |t| t.touched = 1000 + i as Ms);
    }
    w.rest();
    let name = w.app.desk.make_group("Trip");
    for id in [a, b, c] {
        w.app.desk.put_in_group(id, Some(&name));
    }
    w.rest();
    assert_eq!(left(&w)[2..], ["    c", "    b", "    a"]);
    w.app.desk.go(View::Thing(a));
    w.rest();
    assert_eq!(left(&w)[2..], ["    c", "    b", "    a"]);
}

#[test]
fn renaming_a_folder_alone_does_not_make_a_group() {
    let mut w = World::new(1);
    let shop = w.all[0].spaces()[0];
    for n in 0..9 {
        w.all[0].thread(shop, &format!("s{n}"));
    }
    w.rest();
    w.app.desk.rename_group("Shop", "Store");
    w.rest();
    assert!(left(&w).contains(&"+Store 1".into()));
    w.app.desk.close_project(shop, true);
    w.rest();
    assert!(w.app.desk.own_groups().is_empty(), "{:?}", left(&w));
}

/// A computer whose clock is a year ahead gives its time to nobody.
#[test]
fn one_clock_far_ahead_does_not_give_its_time_to_all_that_come_later() {
    const YEAR: Ms = 365 * 86_400_000;
    let mut w = World::new(1);
    let [a, b, c] = ["A", "B", "C"].map(|name| w.thread(0, name));
    let mut other = App::new(1, 2);
    other.now = w.app.now + YEAR;
    other.settle(&mut w.all, &mut w.rng);
    other.desk.settle(a, true);
    other.settle(&mut w.all, &mut w.rng);
    w.rest();
    w.app.desk.settle(b, true);
    w.rest();
    // The engine puts one away itself, or a window from before: with its own clock.
    w.app.now += 1_000;
    let now = w.app.now;
    w.all[0].now = now;
    w.all[0].change(c, |it| it.pressed(true, now));
    w.rest();
    let ahead = |id| (w.app.desk.thing(id).unwrap().put_away() - now) / 86_400_000;
    assert!(ahead(b) < 1, "B was settled at a window with the right clock and stands {} days ahead", ahead(b));
}

/// What the engine puts away itself stands on top, too, after such a clock.
#[test]
fn what_the_engine_puts_away_is_on_top_after_a_clock_that_was_far_ahead() {
    const YEAR: Ms = 365 * 86_400_000;
    let mut w = World::new(1);
    let [a, c] = ["A", "C"].map(|name| w.thread(0, name));
    let mut other = App::new(1, 2);
    other.now = w.app.now + YEAR;
    other.settle(&mut w.all, &mut w.rng);
    other.desk.settle(a, true);
    other.settle(&mut w.all, &mut w.rng);
    // A month later.
    let now = w.app.now + YEAR / 12;
    (w.app.now, w.all[0].now) = (now, now);
    w.all[0].change(c, |it| it.pressed(true, now));
    w.rest();
    assert_eq!(w.app.desk.put_by(), [c, a], "C was put away a month after A");
}

/// It went away with its session while it worked, and stays away when that comes back. Nobody decided about its failure.
#[test]
fn who_fails_after_its_session_was_settled_and_brought_back_is_seen_to_fail() {
    let mut w = World::new(1);
    let boss = w.thread(0, "Boss");
    let helper = w.thread_behind("Tests");
    w.all[0].change(helper, |it| (it.from, it.mark) = (Some(boss), Mark::Working { work: Work::Run }));
    w.rest();
    w.app.desk.settle(boss, true);
    w.rest();
    w.app.desk.settle(boss, false);
    w.rest();
    w.all[0].change(helper, |it| it.mark = Mark::Stopped);
    w.rest();
    let it = w.app.desk.helper(helper).unwrap();
    assert_eq!(w.app.desk.word_of(&it), "Failed", "nobody ever decided about it");
}

/// Over the box it stands no more after the next message, so its own page has both ways.
#[test]
fn who_failed_within_a_program_can_be_started_again_after_the_next_words() {
    let (mut w, t, run) = at_work(true, true);
    let helper = w.thread_behind("Tests");
    w.all[0].change(helper, |it| (it.from, it.inside, it.mark) = (Some(t), true, Mark::Stopped));
    let end = w.all[0].item(t, run, Body::Ended(Ended::default()));
    w.all[0].write(vec![], vec![end]);
    w.all[0].change(t, |it| it.mark = Mark::Fresh);
    w.app.desk.go(View::Thing(t));
    w.rest();
    let ways = |w: &World| {
        let over = w.app.desk.helping(t).into_iter().find(|it| it.thing == Some(helper));
        let next = over.map(|it| it.next(t).to_vec()).unwrap_or_default();
        let it = w.app.desk.helper(helper).unwrap();
        (w.app.desk.word_of(&it), next, w.app.desk.can_start_again(helper))
    };
    assert!(!ways(&w).1.is_empty());
    w.app.now += 60_000;
    w.all[0].now = w.app.now;
    says_to(&mut w, t, "The milk.");
    w.rest();
    let next = Some(RunId(w.all[0].id()));
    becomes(&mut w, t, "The milk.", next, Sent::Taken, None);
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
    w.rest();
    let after = ways(&w);
    assert!(!after.1.is_empty() || after.2, "it stands there as {:?} and nothing is offered for it", after.0);
}

/// Only who had failed or was stopped when one put it away is set aside.
#[test]
fn who_was_put_away_while_at_work_and_then_fails_is_seen_to_fail() {
    let mut w = World::new(1);
    let boss = w.thread(0, "Boss");
    let helper = w.thread_behind("Tests");
    w.all[0].change(helper, |it| (it.from, it.mark) = (Some(boss), Mark::Working { work: Work::Run }));
    w.rest();
    w.app.desk.settle(helper, true);
    w.rest();
    w.all[0].change(helper, |it| it.mark = Mark::Stopped);
    w.rest();
    let it = w.app.desk.helper(helper).unwrap();
    assert_eq!(w.app.desk.word_of(&it), "Failed", "nobody ever saw that it failed");
}

/// The same press after it has failed is the decision, also of one that was away already. When it works again that is over.
#[test]
fn a_press_after_the_failure_decides_and_new_work_ends_that() {
    let mut w = World::new(1);
    let boss = w.thread(0, "Boss");
    let helper = w.thread_behind("Tests");
    w.all[0].change(helper, |it| (it.from, it.mark) = (Some(boss), Mark::Working { work: Work::Run }));
    w.rest();
    let word = |w: &World| w.app.desk.word_of(&w.app.desk.helper(helper).unwrap());
    w.app.desk.settle(helper, true);
    w.rest();
    w.all[0].change(helper, |it| it.mark = Mark::Stopped);
    w.rest();
    let at = w.app.desk.thing(helper).unwrap().settled_at;
    w.app.now += 1_000;
    w.app.desk.settle(helper, true);
    assert_eq!(word(&w), "Dismissed", "at once");
    w.rest();
    let it = w.app.desk.thing(helper).unwrap();
    assert_eq!((word(&w), it.settled_at), ("Dismissed", at), "and it stays where it was");
    w.all[0].change(helper, |it| it.mark = Mark::Working { work: Work::Run });
    w.rest();
    w.all[0].change(helper, |it| it.mark = Mark::Stopped);
    w.rest();
    assert_eq!(word(&w), "Failed", "that is another failure");
}

/// Nothing came of it for minutes while it thinks: one word says so, as its sign does.
#[test]
fn who_has_gone_quiet_is_called_that_in_the_list() {
    let mut w = World::new(1);
    let boss = w.thread(0, "Boss");
    let helper = w.thread_behind("Tests");
    let now = w.app.now;
    w.all[0].change(helper, |it| {
        (it.from, it.mark, it.did) = (Some(boss), Mark::Working { work: Work::Think }, Some(now));
    });
    w.rest();
    let word = |w: &World| w.app.desk.word_of(&w.app.desk.helpers_in_order(boss)[0]);
    assert_eq!(word(&w), "Thinking");
    w.app.now = now + nova_model::SILENT;
    w.app.settle(&mut w.all, &mut w.rng);
    assert_eq!(word(&w), "Quiet");
}

fn ran_on(w: &World, h: usize, model: &str, folder: &str) -> nova_model::Ran {
    let pick = nova_model::Pick { agent: "claude".into(), model: Some(model.into()), effort: None };
    nova_model::Ran {
        at: 1,
        host: w.all[h].me.clone(),
        pick,
        model: None,
        folder: folder.into(),
        lies: None,
        rights: None,
        account: None,
    }
}

/// While all of them run where their session does, one line says it for all. As soon as one ran elsewhere, or nobody knows it
/// of one, each says it for itself.
#[test]
fn where_the_helpers_ran_is_said_once_or_by_each() {
    let mut w = World::new(2);
    w.app = App::here(2, 1);
    w.rest();
    let t = w.thread(0, "The till");
    let [one, two] = ["One", "Two"].map(|name| {
        let it = w.thread_behind(name);
        w.all[0].change(it, |it| it.from = Some(t));
        it
    });
    let mut ran = |w: &mut World, id, all: Vec<nova_model::Ran>, mark: Mark| {
        w.all[0].change(id, |it| (it.ran, it.mark) = (all, mark));
        w.rest();
    };
    let here = ran_on(&w, 0, "opus", "/shop");
    let there = ran_on(&w, 1, "opus", "/shop");
    let works = Mark::Working { work: Work::Think };
    let says = |w: &World, id| w.app.desk.where_it_ran(id).map(|it| it.says);
    w.rest();

    ran(&mut w, t, vec![here.clone()], works.clone());
    ran(&mut w, one, vec![here.clone()], Mark::Idle);
    ran(&mut w, two, vec![], works.clone());
    let name = w.all[0].me.name.clone();
    let word = match w.all[0].me.system.as_str() {
        "macos" => "this Mac",
        "windows" => "this PC",
        _ => "this computer",
    };
    assert_eq!(says(&w, two), None, "it has not begun, and what is planned is no fact");
    assert_eq!(w.app.desk.all_ran_on(t), Some(format!("On {word}")));
    ran(&mut w, two, vec![here.clone()], Mark::Idle);
    assert_eq!(w.app.desk.all_ran_on(t), Some(format!("All on {word}")));
    assert_eq!(says(&w, one), Some(name.clone()));

    // One that is over and whose engine did not say it, as before this version.
    ran(&mut w, two, vec![], Mark::Idle);
    assert_eq!((w.app.desk.all_ran_on(t), says(&w, two)), (None, Some("Not known".into())));
    ran(&mut w, two, vec![there.clone()], Mark::Idle);
    assert_eq!((w.app.desk.all_ran_on(t), says(&w, two)), (None, Some(w.all[1].me.name.clone())));
    // It came back from there, and that it was there stays true.
    ran(&mut w, two, vec![there.clone(), here.clone()], Mark::Idle);
    assert_eq!((w.app.desk.all_ran_on(t), says(&w, two)), (None, Some(name)));

    // Its engine there is an older one and wrote nothing down. Where it works is known all the same, also before it begins.
    let far = nova_model::afar::On { host: w.all[1].me.clone(), nick: None, away: None, lost: false };
    w.all[0].change(two, |it| it.on = Some(Box::new(far)));
    for mark in [works, Mark::Idle] {
        ran(&mut w, two, vec![], mark);
        assert_eq!((w.app.desk.all_ran_on(t), says(&w, two)), (None, Some(w.all[1].me.name.clone())));
    }
    w.all[0].change(two, |it| it.on = None);
    ran(&mut w, two, vec![there.clone(), here.clone()], Mark::Idle);

    // Nothing else in the row changed, and whoever shows it draws it again.
    w.app.shows.clear();
    ran(&mut w, two, vec![here.clone()], Mark::Idle);
    assert!(w.app.shows.contains(&Show::Thing(t)) && w.app.shows.contains(&Show::Thing(two)), "{:?}", w.app.shows);

    // A computer that this window does not know has the name that it had then.
    let mut old = here.clone();
    (old.host.id, old.host.name) = (nova_model::HostId::new(), "DESKTOP".into());
    ran(&mut w, two, vec![old], Mark::Idle);
    assert_eq!(says(&w, two), Some("DESKTOP".into()));

    // Seen from another computer it has its name.
    let mut far = World::new(1);
    let t = far.thread(0, "The till");
    let one = far.thread_behind("One");
    let here = ran_on(&far, 0, "opus", "/shop");
    far.all[0].change(one, |it| (it.from, it.ran) = (Some(t), vec![here]));
    far.rest();
    assert_eq!(far.app.desk.all_ran_on(t), Some(format!("On {}", far.all[0].me.name)));
}

/// After the update nobody has a record of what ran before. That is the same for all, so it is said once.
#[test]
fn where_none_of_them_has_a_record_one_line_says_it_for_all() {
    let mut w = World::new(2);
    w.app = App::here(2, 1);
    w.rest();
    let t = w.thread(0, "The till");
    let all = ["One", "Two", "Three"].map(|name| w.thread_behind(name));
    let mut ran = |w: &mut World, id, all: Vec<nova_model::Ran>, mark: Mark| {
        w.all[0].change(id, |it| (it.from, it.ran, it.mark) = (Some(t), all, mark));
        w.rest();
    };
    let here = ran_on(&w, 0, "opus", "/shop");
    let works = || Mark::Working { work: Work::Think };
    let says = |w: &World| (w.app.desk.all_ran_on(t), all.map(|id| w.app.desk.where_it_ran(id).map(|it| it.says)));
    let name = Some(w.all[0].me.name.clone());

    ran(&mut w, all[0], vec![], works());
    assert_eq!(says(&w).0, None, "it has not begun");
    ran(&mut w, all[0], vec![], Mark::Idle);
    assert_eq!(says(&w).0, Some("Unknown where it ran".into()));
    ran(&mut w, all[1], vec![], Mark::Stopped);
    ran(&mut w, all[2], vec![], works());
    assert_eq!(says(&w).0, Some("Unknown where they ran".into()), "the third has not begun");
    // As soon as one is known each says its own.
    ran(&mut w, all[2], vec![here], works());
    let not = || Some("Not known".to_owned());
    assert_eq!(says(&w), (None, [not(), not(), name]));
}

/// One that only watches says what, and one at the maker of its agent says that. Neither is ever counted as here.
#[test]
fn one_that_follows_and_one_in_the_cloud_never_ran_here() {
    let mut w = World::new(1);
    w.app = App::here(1, 1);
    w.rest();
    let t = w.thread(0, "The till");
    let all = ["One", "Two"].map(|name| w.thread_behind(name));
    let here = ran_on(&w, 0, "opus", "/shop");
    for id in all {
        w.all[0].change(id, |it| (it.from, it.ran, it.mark) = (Some(t), vec![here.clone()], Mark::Idle));
    }
    w.rest();
    assert!(w.app.desk.all_ran_on(t).unwrap().starts_with("All on "));
    let says = |w: &World| (w.app.desk.all_ran_on(t), all.map(|id| w.app.desk.where_it_ran(id).unwrap()));
    let is =
        |says: &str, nick: &str| RanOn { host_id: None, says: says.into(), nick: nick.into(), made: None, away: None };
    w.app.shows.clear();
    w.all[0].change(all[0], |it| it.follows = Some("DESKTOP".into()));
    w.rest();
    assert_eq!(
        (says(&w).0, &says(&w).1[0]),
        (
            None,
            &RanOn {
                host_id: Some(w.all[0].me.id),
                made: Some(nova_model::computer::Kind::Desktop),
                ..is("Follows DESKTOP", "Desktop")
            }
        )
    );
    assert!(w.app.shows.contains(&Show::Thing(t)), "the list is drawn again");
    // It is known before it begins.
    for mark in [Mark::Working { work: Work::Think }, Mark::Idle] {
        w.all[0].change(all[1], |it| (it.ran, it.cloud, it.mark) = (vec![], true, mark));
        w.rest();
        assert_eq!((says(&w).0, &says(&w).1[1]), (None, &is("Cloud", "Cloud")));
    }
}

/// A guest hears nothing of it, also not that it is not known.
#[test]
fn a_guest_sees_no_word_of_where_one_ran() {
    let (mut w, t) = guest();
    let one = w.thread(1, "One");
    w.all[1].change(one, |it| (it.from, it.mark) = (Some(t), Mark::Idle));
    w.rest();
    assert!(w.app.desk.is_guest(one) && !w.app.desk.thing(one).unwrap().busy());
    assert_eq!((w.app.desk.all_ran_on(t), w.app.desk.where_it_ran(one)), (None, None));
}

#[test]
fn what_one_ran_as_stands_in_order_with_what_changed() {
    let mut w = World::new(2);
    let t = w.thread(0, "The till");
    let mut says = |all: Vec<nova_model::Ran>| {
        w.all[0].change(t, |it| it.ran = all);
        w.rest();
        w.app.desk.ran_as(t)
    };
    let w2 = World::new(2);
    let [opus, sonnet] = ["claude-opus-5-6", "claude-sonnet-5-6"].map(|it| ran_on(&w2, 0, it, "/work/shop"));
    assert_eq!(says(vec![]), None);
    assert_eq!(says(vec![opus.clone()]), None, "one alone stands there already");
    let both = Some("Opus 5.6, then Sonnet 5.6".to_owned());
    assert_eq!(says(vec![opus.clone(), sonnet.clone()]), both);
    // Its program said another name for the same one.
    let mut more = sonnet.clone();
    more.pick.effort = Some("high".into());
    assert_eq!(says(vec![opus.clone(), sonnet.clone(), more]), both);
    // Of a folder only its own name, as it is written on any computer.
    let mut blog = opus.clone();
    blog.folder = r"C:\work\blog".into();
    assert_eq!(says(vec![opus.clone(), blog]).as_deref(), Some("Opus 5.6 in shop, then Opus 5.6 in blog"));
    let mut copy = opus.clone();
    copy.folder = format!("/nova/copies/{t}");
    assert_eq!(says(vec![opus.clone(), copy]).as_deref(), Some("Opus 5.6 in shop, then Opus 5.6 in a separate copy"));
    let (a, b) = (w2.all[0].me.name.clone(), w2.all[1].me.name.clone());
    let there = ran_on(&w2, 1, "claude-opus-5-6", "/work/shop");
    assert_eq!(says(vec![opus, there]), Some(format!("Opus 5.6 on {a}, then Opus 5.6 on {b}")));
}

/// A step that is over, as `of` was called and with what its program said.
fn went(w: &mut Works, tool: Tool, of: &str, state: CallState, result: &str) {
    let mut it = w.add(runs(tool, of));
    if let Body::Call(call) = &mut it.body {
        (call.state, call.result) = (state, result.into());
    }
    w.0.all[0].write(vec![], vec![it]);
    w.0.rest();
}

/// The turn is over, and one sees it shut.
fn shut(w: &mut Works, why: Why) {
    w.add(Body::Ended(Ended { why, took: 9_000, ..Ended::default() }));
    w.0.app.desk.stand(w.1, u64::MAX);
    w.0.act();
}

/// The same talk in a window that opens later.
fn later(w: &mut Works) {
    w.0.app = App::new(1, 1);
    w.0.rest();
    w.0.app.desk.go(View::Thing(w.1));
    w.0.rest();
}

/// A helper, and a service that did not say about what, failed as much as anything else.
#[test]
fn a_part_of_a_turn_says_that_a_helper_or_a_service_failed_in_it() {
    for (tool, of) in [(Tool::Agent, "Check the till"), (Tool::Other("mcp__linear__create_issue".into()), "")] {
        let mut w = Works::new();
        w.says("I send somebody to the till.");
        went(&mut w, tool.clone(), of, CallState::Failed, "");
        went(&mut w, Tool::Read, "a.ts", CallState::Done, "");
        for n in 0..6 {
            w.says(&format!("Now I change part {n}."));
            w.add(call(Tool::Write, &format!("{n}.ts"), changed(4, 1)));
        }
        w.says("All is well.");
        shut(&mut w, Why::Done);
        assert!(!reds(&w.0, w.1).is_empty(), "shut: {:?}", w.sees());
        w.press(0);
        let reds = reds(&w.0, w.1);
        // The line of the turn said it while that was shut (#755, number 182).
        assert_eq!(reds, ["I send somebody to the till.: 1 failed"], "{tool:?}: {:#?}", w.sees());
    }
}

/// Codex says of a patch only how many files it was.
#[test]
fn a_change_of_so_many_files_puts_no_other_one_right() {
    let mut w = Works::new();
    went(&mut w, Tool::Write, "2 files", CallState::Failed, "");
    went(&mut w, Tool::Write, "2 files", CallState::Done, "");
    assert!(!reds(&w.0, w.1).is_empty(), "{:?}", w.sees());
    let mut w = Works::new();
    went(&mut w, Tool::Write, "a/index.ts", CallState::Failed, "");
    went(&mut w, Tool::Write, "b/index.ts", CallState::Done, "");
    assert!(!reds(&w.0, w.1).is_empty(), "{:?}", w.sees());
    went(&mut w, Tool::Write, "a/index.ts", CallState::Done, "");
    assert!(reds(&w.0, w.1).is_empty(), "{:?}", w.sees());
}

/// The shell of some agents stays where it went, and that of others does not. So a command is the same only where nothing went
/// anywhere between the two, or where it says itself in which folder it runs.
#[test]
fn a_command_in_another_folder_puts_nothing_right() {
    for (all, wrong) in [
        (&["cd shop", "!npm test", "cd ../till", "npm test"][..], true),
        (&["!npm test", "cd shop && ls", "npm test"], true),
        (&["!npm test", "pushd shop", "npm test"], true),
        (&["!npm test", "ls; cd $OTHER", "npm test"], true),
        (&["!npm test", "(cd shop && ls)", "npm test"], false),
        (&["!npm test", "git -C shop status", "npm test"], false),
        (&["!cd shop && npm test", "cd shop && npm test"], false),
        // Each of its commands begins in the folder of the session.
        (&["!cd shop && npm test", "cd shop && ls", "cd shop && npm test"], false),
        (&["!cd shop && npm test", "cd till && ls", "cd shop && npm test"], true),
        (&["!cd /w/shop && npm test", "cd /w/till && ls", "cd /w/shop && npm test"], false),
        (&["!cd /w/shop && npm test", "cd /w/till && npm test"], true),
    ] {
        let mut w = Works::new();
        for it in all {
            let (state, result) =
                if it.starts_with('!') { (CallState::Failed, "2 failed") } else { (CallState::Done, "5 passed") };
            went(&mut w, Tool::Run, it.trim_start_matches('!'), state, result);
        }
        assert_eq!(!reds(&w.0, w.1).is_empty(), wrong, "{all:?}: {:?}", w.sees());
    }
}

/// Codex says beside each command in which folder it ran.
#[test]
fn the_folder_that_a_program_says_beside_its_command_counts() {
    for (one, two, wrong) in [("/w/shop", "/w/till", true), ("/w/shop", "/w/shop", false)] {
        let mut w = Works::new();
        for (at, state) in [(one, CallState::Failed), (two, CallState::Done)] {
            let mut it = runs(Tool::Run, "npm test");
            if let Body::Call(call) = &mut it {
                (call.at, call.state) = (at.into(), state);
            }
            w.add(it);
            // It says itself where it is, so what went elsewhere meanwhile is nothing to it.
            went(&mut w, Tool::Run, "cd /w/till", CallState::Done, "");
        }
        assert_eq!(!reds(&w.0, w.1).is_empty(), wrong, "{one} {two}: {:?}", w.sees());
    }
}

/// Two of one name were sent at the same time. The second one did not begin because the first one had failed.
#[test]
fn of_two_at_once_the_one_that_failed_stays_wrong() {
    let mut w = Works::new();
    let ends = |w: &mut Works, of: &Item, state: CallState| {
        let mut it = of.clone();
        if let Body::Call(call) = &mut it.body {
            (call.state, call.took) = (state, Some(w.0.all[0].now - of.at));
        }
        w.0.all[0].write(vec![], vec![it]);
        w.0.rest();
    };
    let (one, two) = (w.add(runs(Tool::Agent, "Review the change")), w.add(runs(Tool::Agent, "Review the change")));
    w.0.all[0].now += 1_000;
    ends(&mut w, &one, CallState::Failed);
    w.0.all[0].now += 1_000;
    ends(&mut w, &two, CallState::Done);
    w.says("That is all.");
    shut(&mut w, Why::Done);
    assert!(!reds(&w.0, w.1).is_empty(), "{:?}", w.sees());
    // One that was sent again for it does.
    let mut w = Works::new();
    let one = w.add(runs(Tool::Agent, "Review the change"));
    ends(&mut w, &one, CallState::Failed);
    let two = w.add(runs(Tool::Agent, "Review the change"));
    ends(&mut w, &two, CallState::Done);
    w.says("That is all.");
    shut(&mut w, Why::Done);
    assert!(reds(&w.0, w.1).is_empty(), "{:?}", w.sees());
}

/// How long one took and when the next began come from two clocks, and that of Windows moves on every 16 ms: one can seem to
/// begin before the end of the one before it.
#[test]
fn one_right_behind_the_failure_puts_it_right() {
    for (took, later) in [(20, 0), (20, 5), (900, 885)] {
        let mut w = Works::new();
        for state in [CallState::Failed, CallState::Done] {
            let mut body = runs(Tool::Run, "npm test");
            if let Body::Call(call) = &mut body {
                (call.state, call.took) = (state, Some(took));
            }
            w.add(body);
            // Each comes a second after the one before.
            w.0.all[0].now += later - 1_000;
        }
        w.says("That is all.");
        shut(&mut w, Why::Done);
        assert!(reds(&w.0, w.1).is_empty(), "{took} and {later}: {:?}", w.sees());
    }
}

/// A pipe hides how the tests ended, and not what they said.
#[test]
fn what_the_tests_say_counts_through_a_pipe() {
    let log = "cargo test -p till > /tmp/a.log 2>&1; tail -5 /tmp/a.log";
    for (bad, well) in [
        ("npm test 2>&1 | tail -20", "npm test 2>&1 | tail -20"),
        ("npm test 2>&1 | tail -20", "npm test"),
        ("npm test", "npm test 2>&1 | tail -20"),
        ("cd /w/shop && npm test", "cd /w/shop && npm test 2>&1 | tail -5"),
        (log, log),
    ] {
        let after = |says: &str| {
            let mut w = Works::new();
            went(&mut w, Tool::Run, bad, CallState::Done, "2 failed, 46 passed");
            assert!(!reds(&w.0, w.1).is_empty(), "{bad}");
            went(&mut w, Tool::Run, well, CallState::Done, says);
            w.says("All 48 pass.");
            shut(&mut w, Why::Done);
            reds(&w.0, w.1)
        };
        assert_eq!(after("48 passed"), [""; 0], "{bad} / {well}");
        assert_eq!(after("48 passed, 0 failed"), [""; 0], "{bad} / {well}");
        assert_ne!(after("1 failed, 47 passed"), [""; 0], "{bad} / {well}");
        // That it ended well says nothing there, and neither do no tests at all.
        assert_eq!(after("").is_empty(), !well.contains(['|', ';']), "{bad} / {well}");
        assert_eq!(after("0 passed").is_empty(), !well.contains(['|', ';']), "{bad} / {well}");
    }
}

/// The owner saw "1 failed" in red at a command that had read an old log with `tail`, and nothing had failed. Talks from before
/// have that in them for good.
#[test]
fn an_old_log_that_was_only_read_is_no_test_that_failed() {
    let of = |tool: Tool, target: &str, says: &str| {
        let mut w = Works::new();
        w.says("I run the tests.");
        went(&mut w, Tool::Run, "npm test", CallState::Done, "46 passed");
        went(&mut w, tool, target, CallState::Done, says);
        let passed = w.0.app.desk.tally(w.1).map(|it| it.passed);
        // With what stands at the right of each step.
        let all = |w: &Works| [w.sees(), w.0.rows(w.1).iter().filter_map(did_of).collect()].concat().join("\n");
        let live = all(&w);
        w.says("That is all.");
        shut(&mut w, Why::Done);
        let red = !reds(&w.0, w.1).is_empty();
        w.press(0);
        (red || !reds(&w.0, w.1).is_empty(), live + "\n" + &all(&w), passed)
    };
    for (tool, target) in [
        (Tool::Run, "tail old.log"),
        (Tool::Run, "cd /w/shop && tail -5 tests/old.test.log"),
        (Tool::Run, "/bin/zsh -lc 'grep failed test.log | head'"),
        // So Codex calls a command that only reads.
        (Tool::Read, "logs/old.test.log"),
    ] {
        for says in ["1 failed", "1 failed, 3 passed", "3 passed"] {
            let (red, sees, passed) = of(tool.clone(), target, says);
            assert!(!red, "{target}, {says}: {sees}");
            assert!(!sees.contains("1 failed") && !sees.contains("3 passed"), "{target}, {says}: {sees}");
            assert_eq!(passed, Some(46), "{target}, {says}: only a run of tests counts");
        }
    }
    // Behind a pipe only the number says it. What nobody knows keeps it too.
    for runs in ["npm test 2>&1 | tail -5", "npm run coverage | tail -5", "bash all.sh"] {
        let (red, sees, passed) = of(Tool::Run, runs, "2 failed");
        assert!(red && sees.contains("2 failed"), "{runs}: {sees}");
        assert_eq!(passed, Some(0), "{runs}");
    }
    // The engine read all of it. What is kept of a long one ends before its tests.
    let long = format!("cat > a.test.ts <<'EOF'\n{}…", "test('a')\n".repeat(700));
    let (red, sees, passed) = of(Tool::Run, &long, "2 failed");
    assert!(red && sees.contains("2 failed"), "{sees}");
    assert_eq!(passed, Some(0));
    let (red, sees, passed) = of(Tool::Run, "cargo nextest run", "3 passed");
    assert!(!red && sees.contains("3 passed"), "{sees}");
    assert_eq!(passed, Some(3));
}

/// How a pipe ends is how its last part does, and one that searches ends with 1 when there is nothing to find.
#[test]
fn a_look_for_errors_in_a_build_that_finds_none_is_no_failure() {
    for (of, wrong) in [
        ("npm run build 2>&1 | grep -i error", false),
        ("cd shop && npm run build 2>&1 | grep -i error", false),
        ("npm run lint; npm run build 2>&1 | grep -i error", false),
        // Here it can be the first one that failed.
        ("npm run lint > /dev/null && npm run build 2>&1 | grep -i error", true),
        ("set -o pipefail; npm run build 2>&1 | grep -i error", true),
        ("npm run build 2>&1 | grep -i error | xargs rm", true),
        ("npm run build 2>&1", true),
    ] {
        let mut w = Works::new();
        went(&mut w, Tool::Run, of, CallState::Failed, "exit 1");
        w.says("It builds without an error.");
        shut(&mut w, Why::Done);
        assert_eq!(!reds(&w.0, w.1).is_empty(), wrong, "{of}: {:?}", w.sees());
    }
    // It says nothing of how the build went.
    let mut w = Works::new();
    went(&mut w, Tool::Run, "npm run build 2>&1 | grep -i error", CallState::Failed, "exit 2");
    went(&mut w, Tool::Run, "npm run build 2>&1 | grep -i error", CallState::Failed, "exit 1");
    assert!(!reds(&w.0, w.1).is_empty(), "{:?}", w.sees());
}

/// A window gets the end of a talk. What failed further up in its newest turn is asked for, one page after the other.
#[test]
fn a_failure_far_up_in_the_newest_turn_is_seen_by_a_window_that_opens_later() {
    for over in [true, false] {
        let mut w = Works::new();
        went(&mut w, Tool::Run, "npm run deploy", CallState::Failed, "exit 2");
        let Works(world, t, run) = &mut w;
        for n in 0..900 {
            let item = world.all[0].item(*t, *run, call(Tool::Read, &format!("{n}.ts"), None));
            world.all[0].write(vec![], vec![item]);
        }
        w.0.rest();
        // The first ones stand for a second, also when nine hundred come at once.
        w.0.app.now += 1_000;
        w.0.rest();
        if over {
            w.says("All is well.");
            shut(&mut w, Why::Done);
        }
        let (sees, red) = (w.sees(), reds(&w.0, w.1));
        assert!(!red.is_empty(), "{sees:?}");
        later(&mut w);
        if over {
            w.0.app.desk.stand(w.1, u64::MAX);
            w.0.act();
        }
        assert_eq!((w.sees(), reds(&w.0, w.1)), (sees, red), "over: {over}");
    }
}

/// Past so many steps nobody asks for more, and then the line says that there is more. The turn before is not asked for.
#[test]
fn a_line_says_when_there_is_more_than_it_knows_of() {
    let mut w = Works::new();
    let more = |w: &mut Works, many: usize| {
        let Works(world, t, run) = w;
        for n in 0..many {
            let item = world.all[0].item(*t, *run, call(Tool::Read, &format!("{n}.ts"), None));
            world.all[0].write(vec![], vec![item]);
        }
        world.rest();
    };
    more(&mut w, 300);
    w.says("That was the first.");
    shut(&mut w, Why::Done);
    more(&mut w, 150);
    w.says("That was the second.");
    shut(&mut w, Why::Done);
    later(&mut w);
    w.0.app.desk.stand(w.1, u64::MAX);
    w.0.act();
    let last = |w: &Works| w.sees().into_iter().rfind(|it| it.contains("Read ")).unwrap();
    assert!(last(&w).contains("Read 150 files\"") && w.0.app.desk.around(w.1).older, "{:?}", w.sees());
    // Nobody looks at it meanwhile.
    w.0.app = App::new(1, 1);
    more(&mut w, 2_200);
    w.says("All is well.");
    shut(&mut w, Why::Done);
    later(&mut w);
    for shut in [false, true] {
        if shut {
            w.0.app.desk.stand(w.1, u64::MAX);
            w.0.act();
        }
        let line = last(&w);
        let many = line.split("Read ").nth(1).and_then(|it| it.split(' ').next()?.parse::<usize>().ok()).unwrap();
        assert!((1_000..=2_000).contains(&many) && line.contains(" files, and more earlier"), "{line}");
    }
}

/// "Ran the tests" would say that they came to an end.
#[test]
fn what_was_stopped_or_still_runs_is_not_said_as_done() {
    let mut w = Works::new();
    w.says("I test it.");
    let mut it = w.add(runs(Tool::Run, "npm test"));
    w.says("They run on.");
    assert!(!w.sees().concat().contains("Ran tests"), "{:?}", w.sees());
    if let Body::Call(call) = &mut it.body {
        (call.state, call.result) = (CallState::CutOff, nova_model::STOPPED.into());
    }
    w.0.all[0].write(vec![], vec![it]);
    w.0.rest();
    w.add(Body::Ended(Ended { why: Why::Stopped, took: 9_000, ..Ended::default() }));
    let did = |w: &Works| w.0.rows(w.1).iter().filter_map(did_of).collect::<Vec<_>>();
    assert!(w.sees()[0].contains("1 step stopped"), "{:?}", w.sees());
    // Beside others that came to an end.
    let mut w = Works::new();
    went(&mut w, Tool::Run, "npm test", CallState::Done, "");
    went(&mut w, Tool::Run, "npm test", CallState::CutOff, nova_model::STOPPED);
    went(&mut w, Tool::Run, "npm run build", CallState::CutOff, "");
    w.says("That is all.");
    opens_all(&mut w.0, w.1);
    assert_eq!(did(&w), ["Run tests", "Run tests: stopped", "Build the project: stopped"]);
    shut(&mut w, Why::Done);
    let all = w.sees().concat();
    assert!(all.contains("Ran tests") && all.contains("2 steps stopped"), "{all}");
    assert!(!all.contains("2 times") && !all.contains("uilt it"), "{all}");
}

/// One need not wait for the other to hear that the first one failed.
#[test]
fn while_one_helper_works_the_line_says_that_another_failed() {
    let mut w = Works::new();
    let one = w.add(runs(Tool::Agent, "Check the till"));
    let two = w.add(runs(Tool::Agent, "Check the shop"));
    assert_eq!(w.sees(), ["> Started helpers"]);
    w.ends(&one, CallState::Failed);
    assert_eq!(w.sees(), ["> Started helpers, 1 failed"]);
    // The same one was sent again, and that went well.
    let again = w.add(runs(Tool::Agent, "Check the till"));
    w.ends(&again, CallState::Done);
    assert_eq!(w.sees(), ["> Started helpers"]);
    w.ends(&two, CallState::Done);
}

/// What runs on behind can fail when its turn is long over.
#[test]
fn what_ran_on_behind_and_fails_after_its_turn_is_red() {
    let mut w = Works::new();
    w.says("I build it.");
    let build = Call {
        tool: Tool::Run,
        target: "npm run build".into(),
        state: CallState::Running,
        behind: true,
        ..Call::default()
    };
    let mut it = w.add(Body::Call(build));
    went(&mut w, Tool::Read, "a.ts", CallState::Done, "");
    w.says("It goes on behind.");
    shut(&mut w, Why::Done);
    assert!(reds(&w.0, w.1).is_empty(), "{:?}", w.sees());
    if let Body::Call(call) = &mut it.body {
        (call.state, call.result) = (CallState::Failed, "exit 2".into());
    }
    w.0.all[0].write(vec![], vec![it]);
    w.0.rest();
    let (sees, red) = (w.sees(), reds(&w.0, w.1));
    assert!(!red.is_empty(), "{sees:?}");
    later(&mut w);
    w.0.app.desk.stand(w.1, u64::MAX);
    w.0.act();
    assert_eq!((w.sees(), reds(&w.0, w.1)), (sees, red), "a window that opens later");
}

/// It helps no page, so it is not put away with one that was closed. It stood in no list at all.
#[test]
fn a_session_that_a_closed_page_began_is_in_the_list() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let (page, session) = (w.all[0].thread(space, "Fruit"), w.all[0].thread(space, "Pick some"));
    w.all[0].change(page, |t| {
        (t.kind, t.settled) = (Kind::Page { url: "https://fruit.invalid".into(), profile: Profile::Mine }, true);
    });
    w.all[0].change(session, |t| t.from = Some(page));
    w.rest();
    assert!(w.app.desk.threads().contains(&session), "{:?} {:?}", w.app.desk.threads(), w.app.desk.settled());
}

/// Each of these lines is a turn that is over. Of the newest turn a window asks for all by itself.
fn turns(w: &mut World, t: ThingId, all: std::ops::Range<usize>) -> Vec<ItemId> {
    let mut one = |n| {
        let id = w.all[0].add(t, Body::Words { text: format!("Line {n}"), done: true });
        w.all[0].add(t, Body::Ended(Ended::default()));
        id
    };
    all.map(&mut one).collect()
}

/// An agent went on for hours without this window. At the end one sees the newest at once, and who reads further up does not
/// lose the place: what came meanwhile stands below it, without a hole. Either way a question is seen, wherever it stands.
#[test]
fn after_a_long_break_the_end_shows_the_newest_and_who_reads_further_up_stays_there() {
    for above in [false, true] {
        let mut w = World::new(1);
        w.all[0].page = 20;
        let t = w.thread(0, "Long");
        let ids = turns(&mut w, t, 0..30);
        w.rest();
        let had: Vec<_> = w.app.desk.row_ids(t).map(|it| it.0).collect();
        w.app.desk.reads_above(t, above);

        w.away(0);
        let mut old = w.all[0].file.items[&t].iter().find(|it| it.id == ids[3]).unwrap().clone();
        old.body = Body::Words { text: "Line 300".into(), done: true };
        w.all[0].write(vec![], vec![old]);
        let ask = w.asks(0, t, "Which one?");
        turns(&mut w, t, 31..100);
        let mut seen = vec![];
        while w.app.step(&mut w.all, 0, &mut w.rng) {
            w.act();
            let asked = w.app.desk.questions(t).iter().any(|it| it.id == ask);
            let here: Vec<_> = w.app.desk.row_ids(t).map(|it| it.0).collect();
            assert!(!above || here.starts_with(&had[..3]), "the place is lost");
            seen.push((asked, here.len()));
        }
        w.rest();
        assert_eq!(w.all[0].holes, 1);
        // With the first answer, and not when all of it is there.
        let first = seen.iter().find(|it| it.0).expect("a question that nobody sees");
        assert!(first.1 < 40, "{seen:?}");
        let texts = |w: &World| -> Vec<String> {
            let text = |it: Is| if let Is::Words { text, .. } = it { Some(text.to_owned()) } else { None };
            w.rows(t).into_iter().filter_map(text).collect()
        };
        assert_eq!(texts(&w).last().unwrap(), "Line 99");
        assert_eq!(texts(&w).len(), if above { 99 } else { 10 });
        assert_eq!(w.app.desk.around(t).older, !above);
        while w.app.desk.around(t).older {
            w.app.desk.scrolled_up(t);
            w.rest();
        }
        let whole: Vec<_> = (0..30).chain(31..100).map(|n| format!("Line {}", if n == 3 { 300 } else { n })).collect();
        assert_eq!(texts(&w), whole, "above: {above}");
    }
}

/// What was missed is still on its way when the person goes to the end: there the newest counts.
#[test]
fn who_goes_to_the_end_does_not_wait_for_what_lies_between() {
    let mut w = World::new(1);
    w.all[0].page = 20;
    let t = w.thread(0, "Long");
    turns(&mut w, t, 0..30);
    w.rest();
    w.app.desk.reads_above(t, true);
    w.away(0);
    turns(&mut w, t, 30..200);
    let last = |w: &World| w.rows(t).last() == Some(&Is::Words { text: "Line 199", live: false });
    // Up to the first page of what lies between.
    while w.app.desk.rows(t) < 40 && w.app.step(&mut w.all, 0, &mut w.rng) {
        w.act();
        if w.all[0].holes > 0
            && w.app.ups.iter().any(|up| matches!(up, Up::Get { get: Get::Older { count: 500, .. }, .. }))
        {
            break;
        }
    }
    assert!(!last(&w));
    w.app.desk.reads_above(t, false);
    w.act();
    assert!(last(&w) && w.app.desk.around(t).older);
    w.rest();
    assert!(last(&w) && w.app.desk.rows(t) == 10);
    while w.app.desk.around(t).older {
        w.app.desk.scrolled_up(t);
        w.rest();
    }
    assert_eq!(w.app.desk.rows(t), 200);
}

/// They ask for what lies between, go to the end, and come back up after one more break: what comes then for the hole that was
/// left says nothing about the new one.
#[test]
fn a_page_of_a_hole_that_was_left_does_not_take_who_reads_away_from_the_next_one() {
    let mut w = World::new(1);
    w.all[0].page = 20;
    let t = w.thread(0, "Long");
    turns(&mut w, t, 0..30);
    w.rest();
    w.app.desk.reads_above(t, true);
    w.away(0);
    turns(&mut w, t, 30..100);
    let asks = |up: &Up| matches!(up, Up::Get { get: Get::Older { count: 500, .. }, .. });
    while !w.app.ups.iter().any(asks) {
        assert!(w.app.step(&mut w.all, 0, &mut w.rng), "nobody asks for the hole");
        w.act();
    }
    w.app.desk.reads_above(t, false);
    w.away(0);
    w.app.desk.reads_above(t, true);
    let had: Vec<_> = w.app.desk.row_ids(t).map(|it| it.0).collect();
    turns(&mut w, t, 100..200);
    while w.app.step(&mut w.all, 0, &mut w.rng) {
        w.act();
        let here: Vec<_> = w.app.desk.row_ids(t).map(|it| it.0).collect();
        assert!(here.starts_with(&had), "the place is lost");
    }
    w.rest();
    assert_eq!((w.all[0].holes, w.app.desk.rows(t)), (2, 110));
}

/// They do not wait for what lies between, go to its end and on to another session. The answer finds nobody there, and the
/// next hole is filled all the same.
#[test]
fn a_hole_is_filled_also_when_the_answer_for_the_one_before_it_found_the_talk_closed() {
    let mut w = World::new(1);
    w.all[0].page = 20;
    let other = w.thread(0, "Other");
    let t = w.thread(0, "Long");
    turns(&mut w, t, 0..30);
    w.rest();
    w.app.desk.reads_above(t, true);
    w.away(0);
    turns(&mut w, t, 30..100);
    let asks = |up: &Up| matches!(up, Up::Get { get: Get::Older { count: 500, .. }, .. });
    while !w.app.ups.iter().any(asks) {
        assert!(w.app.step(&mut w.all, 0, &mut w.rng), "nobody asks for the hole");
        w.act();
    }
    w.app.desk.reads_above(t, false);
    w.app.desk.go(View::Thing(other));
    w.rest();
    assert!(w.app.ups.iter().any(|up| matches!(up, Up::Close { thing } if *thing == t)));
    w.app.desk.go(View::Thing(t));
    w.rest();
    w.app.desk.reads_above(t, true);
    w.away(0);
    turns(&mut w, t, 100..200);
    w.rest();
    assert_eq!(w.all[0].holes, 2);
    assert_eq!(w.app.desk.rows(t), 110, "the end of the talk is not there, and nobody asks for it");
}

/// Another window answered the last question that stands here, and that message lies in the hole. Once it is there the question
/// does not say the answer as well.
#[test]
fn a_question_whose_answer_lay_in_a_hole_does_not_say_it_twice() {
    let mut w = World::new(1);
    w.all[0].page = 10;
    let t = w.thread(0, "Long");
    let line = |n: usize| Body::Words { text: format!("Line {n}"), done: true };
    (0..5).for_each(|n| _ = w.all[0].add(t, line(n)));
    let id = w.asks(0, t, "Which one?");
    w.rest();
    w.app.desk.reads_above(t, true);
    w.away(0);
    let mut ask = w.all[0].file.items[&t].iter().find(|it| it.id.0 == id.0).unwrap().clone();
    if let Body::Ask(ask) = &mut ask.body {
        ask.state = AskState::Answered(Answer::Words("Both".into()));
    }
    w.all[0].write(vec![], vec![ask]);
    w.all[0].add(t, line(5));
    w.all[0].add(t, i_say("You asked: Which one?\nMy answer: Both"));
    (6..100).for_each(|n| _ = w.all[0].add(t, line(n)));
    // Each step looks whether a row changed and nobody was told.
    w.rest();
    assert_eq!(w.all[0].holes, 1);
    let mut fresh = App::new(1, 2);
    fresh.settle(&mut w.all, &mut w.rng);
    fresh.desk.go(View::Thing(t));
    fresh.settle(&mut w.all, &mut w.rng);
    while fresh.desk.around(t).older {
        fresh.desk.scrolled_up(t);
        fresh.settle(&mut w.all, &mut w.rng);
    }
    let says = |app: &App| -> Vec<String> { app.desk.talk(t).map(|it| format!("{:?}", it.is)).collect() };
    assert_eq!(says(&w.app), says(&fresh));
}

/// After a break the answers to all that was asked go to the agent in one message. Neither question says its answer as well.
#[test]
fn two_questions_answered_in_one_message_do_not_say_it_twice() {
    let mut w = World::new(1);
    let t = w.thread(0, "Two");
    let asks = [("Which colour?", "Blue"), ("Which size?", "40")].map(|(asked, says)| (w.asks(0, t, asked), says));
    for (id, says) in asks {
        let mut ask = w.all[0].file.items[&t].iter().find(|it| it.id.0 == id.0).unwrap().clone();
        if let Body::Ask(ask) = &mut ask.body {
            ask.state = AskState::Answered(Answer::Words(says.into()));
        }
        w.all[0].write(vec![], vec![ask]);
    }
    w.rest();
    let answers = |w: &World| -> Vec<Option<String>> {
        let asks = w.app.desk.talk(t).filter_map(|it| if let Is::Ask(q) = it.is { Some(q.answer) } else { None });
        asks.collect()
    };
    assert_eq!(answers(&w), [Some("Blue".into()), Some("40".into())], "each says it while no message does");
    let text = "You asked: Which colour?\nMy answer: Blue\n\nYou asked: Which size?\nMy answer: 40";
    w.all[0].add(t, i_say(text));
    // Each step looks whether a row changed and nobody was told.
    w.rest();
    assert_eq!(answers(&w), [Some(String::new()), Some(String::new())], "the message below says both");
}

#[test]
fn where_one_sits_giving_a_remote_page_without_workspaces_keeps_its_host() {
    let mut w = World { app: App::here(2, 1), ..World::new(2) };
    let spaces = w.all[1].spaces();
    for space in spaces {
        w.all[1].file.rows.remove(&space.0);
    }
    let (nova, page) = (w.all[1].make_nova(), ThingId(w.all[1].id()));
    let site = Kind::Page { url: "https://example.org".into(), profile: Profile::Mine };
    let now = w.all[1].now;
    w.all[1].put(Thing::new(page, WorkspaceId(nova.0), site, "Example".into(), now));
    w.app = App::here(2, 1);
    w.rest();
    assert!(w.all[1].spaces().is_empty());
    let d = &mut w.app.desk;
    assert_eq!(d.project_of(page), None);
    let place = d.place_to_give(page, None);
    let new = d.new_tab(Strip::Agent);
    d.begins_at(new, place);
    assert_eq!(d.host_for(new), 1);
    assert!(d.begins_beside(page, None));
    assert!(d.chip_of(new, page).is_some());
}

#[test]
fn where_one_sits_switching_new_page_and_new_agent_keeps_the_chosen_project() {
    for first in [Strip::Agent, Strip::Browser] {
        let mut w = World { app: App::here(2, 1), ..World::new(2) };
        w.rest();
        let project = w.all[1].spaces()[0];
        let d = &mut w.app.desk;
        let mut new = d.new_tab(first);
        d.choose_project(new, project);
        for strip in [if first == Strip::Agent { Strip::Browser } else { Strip::Agent }, first] {
            let old = d.tab().unwrap().id;
            new = d.new_draft(new, strip);
            d.close_tab(old);
            assert_eq!(d.project_of(new), Some(project));
            assert_eq!(d.host_for(new), 1);
        }
    }
}

#[test]
fn where_one_sits_phone_web_uses_the_active_host_after_an_away_host() {
    let mut d = Desk::open([], 0, [0; 16]);
    d.link("old");
    d.hear("old", Down::Bye { words: "Offline".into() });
    d.link("web");
    let mut engine = Engine::new("Phone host", 12);
    let nova = engine.make_nova();
    d.hear("web", Down::Welcome { protocol: PROTOCOL, host: engine.me.clone(), start: engine.start, nova });
    for out in d.take() {
        if let Out::Say { road, up: Up::Get { id, get: Get::Older { count: 0, .. } } } = out {
            d.hear(&road, Down::Got { id, got: Err(No { code: NoCode::Failed, words: "No thread".into() }) });
        }
    }
    assert_eq!(d.computer_at("old").unwrap().reach, Reach::Away);
    assert_eq!(d.computer_at("web").unwrap().reach, Reach::Here);
    for strip in [Strip::Agent, Strip::Browser] {
        let new = d.new_tab(strip);
        assert_eq!(d.host_for(new), 1);
        d.stays_here(new);
        assert_eq!(d.road_of(new), Some("web"));
    }
}

#[test]
fn where_one_sits_giving_a_page_defers_a_workspace_until_sending_even_while_away() {
    for away in [false, true] {
        let mut w = World { app: App::here(2, 1), ..World::new(2) };
        for space in w.all[1].spaces() {
            w.all[1].file.rows.remove(&space.0);
        }
        let (nova, page) = (w.all[1].make_nova(), ThingId(w.all[1].id()));
        let site = Kind::Page { url: "https://example.org".into(), profile: Profile::Mine };
        let now = w.all[1].now;
        w.all[1].put(Thing::new(page, WorkspaceId(nova.0), site, "Example".into(), now));
        w.app = App::here(2, 1);
        w.rest();
        if away {
            w.away(1);
        }
        let d = &mut w.app.desk;
        let place = d.place_to_give(page, None);
        let new = d.new_tab(Strip::Agent);
        d.begins_at(new, place);
        assert_eq!(d.host_for(new), 1, "away: {away}");
        assert_eq!(d.project_of(new), None, "no workspace before sending");
        assert!(d.chip_of(new, page).is_some());
    }
}

#[test]
fn where_one_sits_an_unrelated_new_tab_of_another_kind_stays_local() {
    for first in [Strip::Agent, Strip::Browser] {
        let mut w = World { app: App::here(2, 1), ..World::new(2) };
        w.rest();
        let project = w.all[1].spaces()[0];
        let d = &mut w.app.desk;
        let draft = d.new_tab(first);
        d.choose_project(draft, project);
        let next = d.new_tab(if first == Strip::Agent { Strip::Browser } else { Strip::Agent });
        assert_eq!(d.host_for(next), 0);
    }
}

#[test]
fn a_follower_with_an_ambiguous_computer_name_has_no_guessed_identity() {
    let mut all: Vec<_> = (0..2).map(|n| Engine::new("Shared", 7 + n)).collect();
    for host in &mut all {
        (host.calm, host.part) = (true, 1000);
        host.space("Shop");
    }
    let mut w = World { app: App::new(2, 1), all, rng: Rng(1) };
    w.rest();
    let t = w.thread(0, "Till");
    w.all[0].change(t, |it| it.follows = Some("Shared".into()));
    w.rest();
    assert_eq!(w.app.desk.own_computers().len(), 2);
    let on = w.app.desk.where_it_ran(t).unwrap();
    assert_eq!(on.host_id, None);
}
