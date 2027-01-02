//! Nova gives work away, and its own talk says what went out, who works on each and what came of it.

use crate::world::{App, Engine, Rng};
use nova_desk::{Helper, Is, View};
use nova_model::tools::{Did, What, short};
use nova_model::{
    Answered, Body, Call, CallState, Ended, ItemId, Mark, Pick, RunId, Said, Sending, Sent, ThingId, Tool, Who, Why,
    Work,
};

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
    nova: ThingId,
    run: RunId,
}

impl World {
    fn new() -> Self {
        let mut host = Engine::new("PC", 7);
        (host.calm, host.part) = (true, 1000);
        let nova = host.make_nova();
        let run = RunId::new();
        let mut w = Self { app: App::new(1, 1), all: vec![host], rng: Rng(1), nova, run };
        w.rest();
        w.app.desk.go(View::Thing(nova));
        w.rest();
        w
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    /// One more thing in Nova's talk, a second after the last.
    fn add(&mut self, body: Body) -> ItemId {
        self.all[0].now += 1_000;
        let it = self.all[0].item(self.nova, Some(self.run), body);
        let id = it.id;
        self.all[0].write(vec![], vec![it]);
        self.rest();
        id
    }

    fn says(&mut self, text: &str) {
        self.add(Body::Words { text: text.into(), done: true });
    }

    fn ends(&mut self) {
        self.add(Body::Ended(Ended { why: Why::Done, took: 2_000, ..Ended::default() }));
        self.run = RunId::new();
    }

    /// A session at work, and the line of Nova's talk that it was put on that with.
    fn puts(&mut self, what: What, name: &str) -> (ThingId, ItemId) {
        let space = self.all[0].space("Shop");
        let to = self.all[0].thread(space, name);
        let from = (what == What::Helper).then_some(self.nova);
        self.all[0].change(to, |it| {
            (it.from, it.mark, it.line) = (from, Mark::Working { work: Work::Run }, "Reading prices.md".into());
        });
        (to, self.tells(what, to, name))
    }

    fn tells(&mut self, what: What, to: ThingId, name: &str) -> ItemId {
        let id = ItemId(self.all[0].id());
        let said = Some(Sending { id, line: format!("Look after {name}"), waits: what != What::Started });
        self.add(Body::Did(Did {
            what,
            thing: Some(to),
            name: name.into(),
            said,
            no: None,
            picture: None,
            sign_in: None,
            set: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
        }));
        id
    }

    /// It is through, and Nova hears what it says.
    fn answers(&mut self, from: ThingId, to: ItemId, why: Why, line: &str) {
        let mark = if why == Why::Done { Mark::Fresh } else { Mark::Stopped };
        self.all[0].change(from, |it| (it.mark, it.line) = (mark, line.into()));
        let answers = vec![Answered { to, from, last: None, why: Some(why), line: line.into() }];
        let (by, text) = (Who::Agent(self.nova), format!("It is done. It says: {line}"));
        self.add(Body::Said(Said {
            by,
            text,
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers,
            left_out: false,
            chosen: vec![],
        }));
    }

    /// Each block of the talk: what its head says, and who stands in it with what.
    fn blocks(&self) -> Vec<(String, Vec<Helper>)> {
        let d = &self.app.desk;
        let all = (0..d.rows(self.nova)).filter_map(|at| d.row(self.nova, at));
        let jobs = all.filter_map(|it| if let Is::Job { open, .. } = it.is { Some((it.id, open)) } else { None });
        jobs.map(|(id, open)| {
            let job = d.job(self.nova, id, open);
            (job.name.clone(), job.crew)
        })
        .collect()
    }

    /// What each in the block with this number says, and whether it is through.
    fn lines(&self, block: usize) -> Vec<(String, String, bool)> {
        self.blocks()[block].1.iter().map(|it| (it.does.clone(), it.line.clone(), it.took.is_some())).collect()
    }

    /// Who stands under the words of each answer.
    fn under(&self) -> Vec<Vec<String>> {
        let d = &self.app.desk;
        let words = |at: &usize| matches!(d.row(self.nova, *at).unwrap().is, Is::Words { .. });
        let names = |at| d.unnamed(self.nova, at).into_iter().map(|it| it.1.to_owned()).collect();
        (0..d.rows(self.nova)).filter(words).map(names).collect()
    }
}

fn line(name: &str, says: &str, over: bool) -> (String, String, bool) {
    (name.into(), says.into(), over)
}

/// The names alone stood under its words, and nobody could see there how far they are.
#[test]
fn what_nova_gave_away_stands_in_its_message_until_it_is_done_and_after() {
    let mut w = World::new();
    let (hotel, asked) = w.puts(What::Helper, "Hotel in Oslo");
    w.puts(What::Helper, "Tax letter");
    let place = |w: &World| {
        let d = &w.app.desk;
        (0..d.rows(w.nova)).position(|at| matches!(d.row(w.nova, at).unwrap().is, Is::Job { .. }))
    };
    let was = place(&w);
    assert!(was.is_some(), "before there are words");
    w.says("Two are on it.");
    w.ends();
    assert_eq!(place(&w), was, "it stays in its place");
    assert_eq!(w.blocks()[0].0, "2 tasks");
    let works = "Reading prices.md";
    assert_eq!(w.lines(0), [line("Hotel in Oslo", works, false), line("Tax letter", works, false)]);
    assert_eq!(w.under(), [Vec::<String>::new()], "and nobody stands there twice");

    w.answers(hotel, asked, Why::Done, "Fjord has a pool.");
    assert_eq!(w.lines(0), [line("Hotel in Oslo", "Fjord has a pool.", true), line("Tax letter", works, false)]);
    assert_eq!((place(&w), w.blocks().len()), (was, 1));
}

/// "When they are through it says so in the same place": it is not folded away, unless the person does that.
#[test]
fn a_block_of_nova_stays_open_when_all_are_done() {
    let mut w = World::new();
    let all = [w.puts(What::Helper, "Hotel in Oslo"), w.puts(What::Helper, "Tax letter")];
    w.says("Two are on it.");
    w.ends();
    for (who, asked) in all {
        w.answers(who, asked, Why::Done, "All right.");
    }
    w.says("Both are done.");
    w.ends();
    let away = w.all[0].space("Shop");
    let away = w.all[0].thread(away, "Something else");
    for view in [View::Thing(away), View::Thing(w.nova)] {
        w.app.desk.go(view);
        w.rest();
    }
    assert_eq!((w.blocks()[0].0.as_str(), w.lines(0).len()), ("2 tasks done", 2));
    assert_eq!(w.app.desk.next_to_fold(w.nova), None);
    let d = &w.app.desk;
    let row = (0..d.rows(w.nova)).filter_map(|at| d.row(w.nova, at)).find(|it| matches!(it.is, Is::Job { .. }));
    let row = row.unwrap().id;
    w.app.desk.unfold(w.nova, row);
    w.rest();
    assert!(w.blocks()[0].1.is_empty(), "a press on its head folds it");
}

#[test]
fn a_session_that_nova_told_something_stands_there_too_and_once() {
    let mut w = World::new();
    let (form, _) = w.puts(What::Told, "Order form");
    w.tells(What::Told, form, "Order form");
    w.puts(What::Started, "Spring page");
    w.says("They know it.");
    w.ends();
    assert_eq!(w.lines(0).into_iter().map(|it| it.0).collect::<Vec<_>>(), ["Order form", "Spring page"]);
    assert!(w.blocks()[0].1[0].next(w.nova).is_empty(), "it helps nobody, so nobody goes on without it");
}

/// Claude Code calls them background tasks: they have no session in the list, and Nova's talk named none of them.
#[test]
fn those_within_the_program_of_novas_agent_stand_there_as_well() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let page = w.all[0].thread(space, "Hotels in Oslo");
    let nova = w.nova;
    w.all[0].change(page, |it| {
        (it.from, it.inside, it.mark) = (Some(nova), true, Mark::Working { work: Work::Run });
        it.line = "Read hotels.md".into();
    });
    let call = |state, helper, target: &str| {
        Body::Call(Call { tool: Tool::Agent, target: target.into(), state, helper, behind: true, ..Call::default() })
    };
    let runs = CallState::Running;
    let first = w.add(call(runs, Some(page), "Hotels in Oslo"));
    // One of a program that says no more of it than this.
    w.add(call(runs, None, "Letters of the tax office"));
    w.says("Two are on it.");
    w.ends();
    assert_eq!(
        w.lines(0),
        [line("Hotels in Oslo", "Read hotels.md", false), line("Letters of the tax office", "Working", false)]
    );
    assert_eq!(w.blocks()[0].1[0].thing, Some(page), "a press leads to its page");
    assert_eq!(w.blocks()[0].0, "2 tasks");

    // The first one is through, and its program begins again by itself to say so.
    w.all[0].change(page, |it| (it.mark, it.line) = (Mark::Fresh, "Fjord has a pool.".into()));
    w.all[0].now += 5_000;
    let mut over = w.all[0].file.items[&nova].iter().find(|it| it.id == first).unwrap().clone();
    let took = w.all[0].now - over.at;
    let Body::Call(it) = &mut over.body else { panic!() };
    (it.state, it.took) = (CallState::Done, Some(took));
    w.all[0].write(vec![], vec![over]);
    w.says("Fjord has a pool and is free.");
    w.ends();
    assert!(w.lines(0)[0].2, "{:?}", w.lines(0));
    assert_eq!(w.under(), [vec![], vec!["Hotels in Oslo".to_owned()]], "the message with the result names who did it");
    w.says("Anything else?");
    w.ends();
    assert_eq!(w.under()[2], Vec::<String>::new(), "and no later one");
}

#[test]
fn an_older_message_tells_what_came_of_its_own_task() {
    let mut w = World::new();
    let (hotel, asked) = w.puts(What::Helper, "Hotel in Oslo");
    w.says("One is on it.");
    w.ends();
    w.answers(hotel, asked, Why::Done, "Fjord has a pool.");
    w.says("Fjord has a pool.");
    w.ends();
    w.tells(What::Told, hotel, "Hotel in Oslo");
    w.all[0].change(hotel, |it| {
        (it.mark, it.line) = (Mark::Working { work: Work::Run }, "Calling Fjord".into());
    });
    w.rest();
    w.says("It books it.");
    w.ends();
    assert_eq!(w.lines(0), [line("Hotel in Oslo", "Fjord has a pool.", true)]);
    assert_eq!(w.lines(1), [line("Hotel in Oslo", "Calling Fjord", false)]);
}

/// One that was told more before it was through has one result for all of it.
#[test]
fn what_was_told_more_before_its_end_is_at_work_in_both() {
    let mut w = World::new();
    let (hotel, _) = w.puts(What::Helper, "Hotel in Oslo");
    w.says("One is on it.");
    w.ends();
    let asked = w.tells(What::Told, hotel, "Hotel in Oslo");
    w.says("It knows.");
    w.ends();
    assert!(!w.lines(0)[0].2 && !w.lines(1)[0].2);
    w.answers(hotel, asked, Why::Done, "Fjord, with breakfast.");
    let done = [line("Hotel in Oslo", "Fjord, with breakfast.", true)];
    assert_eq!((w.lines(0), w.lines(1)), (done.to_vec(), done.to_vec()));
}

#[test]
fn words_that_name_a_session_take_nothing_from_its_line() {
    let mut w = World::new();
    let (taxes, _) = w.puts(What::Helper, "Taxes");
    w.says(&format!("I am [looking at your taxes](nova:{}).", short(taxes.0)));
    w.ends();
    assert_eq!(w.lines(0).len(), 1);
    assert_eq!(w.under(), [Vec::<String>::new()]);
}

/// Over the box all had the sign of the first one. Since 0.0.15 that is the icon of its provider.
#[test]
fn over_the_box_each_has_the_sign_that_it_has_in_the_talk() {
    let mut w = World::new();
    let now = w.all[0].now;
    for (name, agent) in [("Hotel in Oslo", "claude"), ("Tax letter", "codex")] {
        let (to, _) = w.puts(What::Helper, name);
        w.all[0].change(to, |it| it.answers = Some(Pick { agent: agent.into(), model: None, effort: None }));
        let id = nova_model::ErrandId(w.all[0].id());
        let state = nova_model::Stands::AtIt;
        let it = nova_model::Errand { id, rev: 0, what: name.into(), thing: Some(to), state, made: now, touched: now };
        w.all[0].write(vec![nova_model::Row::Errand(it)], vec![]);
    }
    w.says("Two are on it.");
    w.ends();
    let signs = |all: Vec<Helper>| all.into_iter().map(|it| (it.thing, it.agent)).collect::<Vec<_>>();
    let box_has = signs(w.app.desk.helping(w.nova));
    assert_eq!(box_has, signs(w.blocks().remove(0).1));
    assert_eq!([&*box_has[0].1, &*box_has[1].1], ["claude", "codex"]);
}

/// Green while that is new, and quiet once the person was there: a list of ten that are over is not ten green marks.
#[test]
fn what_is_done_is_new_until_the_person_has_seen_it() {
    let mut w = World::new();
    let (hotel, asked) = w.puts(What::Helper, "Hotel in Oslo");
    w.says("One is on it.");
    w.ends();
    let fresh = |w: &World| w.blocks()[0].1[0].fresh;
    assert!(!fresh(&w), "nothing came of it yet");
    w.answers(hotel, asked, Why::Done, "Fjord has a pool.");
    w.all[0].change(hotel, |it| it.mark = Mark::Fresh);
    w.rest();
    assert!(fresh(&w));
    let nova = w.nova;
    for at in [hotel, nova] {
        w.all[0].change(at, |it| it.mark = Mark::Seen);
    }
    w.rest();
    assert!(fresh(&w), "who looks on sees it come");
    let later = w.all[0].now + 60_000;
    w.app.desk.time(later);
    assert!(!fresh(&w));
}

/// What Nova tells of and only the person can let go on stands under its words, each with what it asks.
#[test]
fn what_waits_for_a_yes_stands_under_the_newest_words_that_name_it() {
    let mut w = World::new();
    let all: Vec<_> = ["Hotel", "Tax letter", "Prices", "Website"]
        .map(|name| (w.puts(What::Helper, name), name))
        .into_iter()
        .map(|((id, asked), name)| (id, asked, name))
        .collect();
    w.says("Four are on it.");
    w.ends();
    let links = |n: usize| -> String {
        let link = |it: &(ThingId, ItemId, &str)| format!("[{}](nova:{})", it.2, nova_model::tools::short(it.0.0));
        all[..n].iter().map(link).collect::<Vec<_>>().join(", ")
    };
    // Under which words, and what each asks.
    let asks = |w: &World| {
        let d = &w.app.desk;
        let words = |at: &usize| matches!(d.row(w.nova, *at).unwrap().is, Is::Words { .. });
        let all = (0..d.rows(w.nova)).filter(words).enumerate();
        all.flat_map(|(n, at)| d.asking(w.nova, at).into_iter().map(move |it| (n, format!("{}: {}", it.name, it.asks))))
            .collect::<Vec<_>>()
    };
    let says = links(1);
    w.says(&format!("{says} is at it."));
    w.ends();
    assert!(asks(&w).is_empty(), "it waits for nobody");
    for (id, _, name) in &all {
        w.all[0].change(*id, |it| (it.mark, it.line) = (Mark::Asks, format!("Send {name}?")));
    }
    w.rest();
    assert_eq!(asks(&w), [(1, "Hotel: Send Hotel?".into())], "as soon as it asks");
    let says = links(4);
    w.says(&format!("Yours to say: {says}."));
    w.ends();
    let each = |n: usize| all[n..].iter().map(|it| (2, format!("{0}: Send {0}?", it.2))).collect::<Vec<_>>();
    assert_eq!(asks(&w), each(0), "only under the newest");
    // The person said yes, so it is no question any more.
    w.all[0].change(all[0].0, |it| it.mark = Mark::Working { work: Work::Run });
    w.rest();
    assert_eq!(asks(&w), each(1));
}

#[test]
fn an_old_folded_task_keeps_its_original_model_or_says_nothing_unknown() {
    let mut w = World::new();
    let (hotel, asked) = w.puts(What::Helper, "Hotel in Oslo");
    let pick = Pick { agent: "claude".into(), model: Some("claude-opus-5-6".into()), effort: None };
    let old = nova_model::Ran {
        at: 1,
        host: w.all[0].me.clone(),
        pick: pick.clone(),
        model: None,
        folder: "/shop".into(),
        lies: None,
        rights: None,
        account: None,
    };
    w.all[0].change(hotel, |it| {
        it.answers = Some(pick);
        it.ran = vec![old.clone()];
    });
    w.rest();
    let original = w.app.desk.runs_as(hotel);
    w.says("One is on it.");
    w.ends();
    w.answers(hotel, asked, Why::Done, "Fjord has a pool.");
    w.says("It has a pool.");
    w.ends();
    w.tells(What::Told, hotel, "Book the hotel");
    let mut later = old;
    later.at = w.all[0].now + 10_000;
    later.pick = Pick { agent: "codex".into(), model: Some("gpt-6.2-sol".into()), effort: None };
    w.all[0].change(hotel, |it| {
        it.answers = Some(later.pick.clone());
        it.ran.push(later);
        it.mark = Mark::Working { work: Work::Run };
    });
    w.rest();
    let row = (0..w.app.desk.rows(w.nova))
        .filter_map(|at| w.app.desk.row(w.nova, at))
        .find(|it| matches!(it.is, Is::Job { .. }))
        .unwrap()
        .id;
    let model = w.app.desk.job(w.nova, row, false).models;
    assert_eq!(model[0].0, "claude");
    assert_eq!(model[0].2, original);
    w.all[0].change(hotel, |it| it.ran.clear());
    w.rest();
    let model = w.app.desk.job(w.nova, row, false).models;
    assert!(model[0].0.is_empty() && model[0].2.is_empty(), "missing history is never the later model: {model:?}");
}
