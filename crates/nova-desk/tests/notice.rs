//! What reaches the person, in the same words wherever it is drawn: six kinds, and nothing that is allowed unseen.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::{
    Notice, Press,
    notice::{About, Act, COMMAND, MORE, Tells, WHAT, several},
    *,
};
use nova_model::{Row as Fact, *};
use world::*;

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
    space: WorkspaceId,
}

impl World {
    fn new() -> Self {
        let mut c = Engine::new("PC", 7);
        (c.calm, c.part) = (true, 1000);
        let space = c.space("Shop");
        let mut w = Self { app: App::new(1, 1), all: vec![c], rng: Rng(1), space };
        w.rest();
        w
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    fn asks(&mut self, name: &str, text: &str, kind: AskKind) -> Notice {
        let thread = self.all[0].thread(self.space, name);
        let id = AskId(self.all[0].id());
        let ask = Ask {
            id,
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
        let mut item = self.all[0].item(thread, None, Body::Ask(ask));
        item.id = ItemId(id.0);
        self.all[0].write(vec![], vec![item]);
        self.all[0].change(thread, |t| t.mark = Mark::Asks);
        self.rest();
        self.app.desk.notice(About::Need(Need::Asks(thread))).unwrap()
    }

    fn runs(&mut self, it: &str) -> Notice {
        let kind = AskKind::Permission { tool: Tool::Run, target: it.into(), always: false };
        self.asks("Clean the build folder", "Run this command?", kind)
    }

    fn chooses(&mut self, options: &[&str]) -> Notice {
        let one = |label: &&str| Choice { label: (*label).into(), note: String::new() };
        let kind = AskKind::Choice { options: options.iter().map(one).collect(), many: false, free: true };
        self.asks("Refund rules", "Which rule for gifts?", kind)
    }

    fn trouble(&mut self, title: &str, why: &str, until: Option<Ms>) -> Notice {
        let thread = self.all[0].thread(self.space, "Launch page");
        let now = self.all[0].now;
        self.all[0]
            .change(thread, |t| (t.mark, t.limit) = (Mark::Stopped, until.map(|it| AtLimit { until: Some(it) })));
        let id = DecisionId(self.all[0].id());
        let mut it = Decision::new(id, "trouble", title, why, now);
        (it.from, it.about, it.holds, it.until) = ("Launch page".into(), Some((thread, None)), true, until);
        let first = if until.is_some() { "Go on then" } else { "Try again" };
        it.choices = vec![Way::new(first, Does::Back), Way::new("Leave it", Does::Back)];
        self.all[0].write(vec![Fact::Decision(it)], vec![]);
        self.rest();
        self.app.desk.notice(About::Need(Need::Decision(id))).unwrap()
    }
}

fn answers(it: &Notice) -> String {
    let one = |it: &nova_desk::notice::Reply| format!("{}{}", it.words, if it.main { "*" } else { "" });
    it.answers.iter().map(one).collect::<Vec<_>>().join(", ")
}

#[test]
fn each_kind_says_who_what_and_what_can_be_answered_in_one_order() {
    let mut w = World::new();
    let asks = w.runs("rm -r builds/2026");
    let question = w.chooses(&["No refund", "As a voucher"]);
    let failed = w.trouble("The tests fail", "2 of 48, both about the opening hours", None);
    let limit = w.trouble("The plan's limit is reached", "This session stands still.", Some(w.app.now + 3_600_000));
    let says =
        |it: &Notice| (it.tells, it.who.clone(), it.place.clone(), it.what.clone(), it.more.clone(), answers(it));
    let is = |tells, who: &str, what: &str, more: &str, answers: &str| {
        (tells, who.to_owned(), "Shop".to_owned(), what.to_owned(), more.to_owned(), answers.to_owned())
    };
    assert_eq!(
        says(&asks),
        is(
            Tells::Asks,
            "Clean the build folder",
            "May I run this?",
            "rm -r builds/2026",
            "Allow*, Do not allow, Later"
        )
    );
    // Where a helper asks nobody, one reads that here too.
    let alone = "Start another agent? It asks nobody before it runs a command.";
    for (text, says) in [("Start another agent?", "May I start another agent?"), (alone, alone)] {
        let kind = AskKind::Permission { tool: Tool::Agent, target: "Read the prices".into(), always: false };
        assert_eq!(w.asks("Prices", text, kind).what, says);
    }
    // Nova has no opinion on a question.
    assert_eq!(
        says(&question),
        is(Tells::Question, "Refund rules", "Which rule for gifts?", "", "No refund, As a voucher, Later")
    );
    assert_eq!(
        says(&failed),
        is(
            Tells::Failed,
            "Launch page",
            "The tests fail",
            "2 of 48, both about the opening hours",
            "Try again*, Open, Later"
        )
    );
    // It goes on only when somebody says so, and that is why it can be answered.
    assert_eq!((limit.tells, &*limit.more), (Tells::Limit, ""));
    let says = answers(&limit);
    assert!(says.starts_with("Go on ") && says.contains(" at ") && says.ends_with("*, Open, Later"), "{says}");
    assert!(limit.what.starts_with("At its limit until "), "{}", limit.what);
    // What is done.
    let done = w.all[0].thread(w.space, "Round all prices");
    w.all[0].change(done, |t| (t.mark, t.line) = (Mark::Fresh, "All 48 tests pass".into()));
    w.rest();
    let done = w.app.desk.notice(About::Done(done)).unwrap();
    assert_eq!((done.tells, &*done.line(), done.answers.len()), (Tells::Done, "Done. All 48 tests pass", 0));
    let two = [asks, question, failed, limit].map(|it| it.of);
    assert!(w.app.desk.tells().iter().filter(|it| two.contains(&it.0)).count() == 4);
    let all = [done.clone(), done];
    assert_eq!(several(&all).0, "2 are done");
}

/// Everybody sees all of what they allow, in the place that has the least room too. Else it is only opened there.
#[test]
fn no_command_is_allowed_where_not_all_of_it_can_be_read() {
    let mut w = World::new();
    let long = "a".repeat(COMMAND);
    let two = format!("{}\n{}", "b".repeat(COMMAND / 2), "c".repeat(COMMAND / 2));
    for (runs, whole) in [
        (long.clone(), true),
        (long + "a", false),
        (two.clone(), true),
        (two + "\nd", false),
        (format!("{}\nrm", "b".repeat(COMMAND / 2 + 1)), false),
        // It would be read from the right, or not at all.
        ("rm \u{202e}txt.a".into(), false),
        ("rm a\u{200b}b".into(), false),
        ("rm a\rls".into(), false),
    ] {
        let it = w.runs(&runs);
        let says = if whole { "Allow*, Do not allow, Later" } else { "Open*, Later" };
        assert_eq!(answers(&it), says, "{runs:?}");
        assert!(it.more.chars().count() <= COMMAND + 1 && (!whole || it.more == runs), "{:?}", it.more);
    }
}

#[test]
fn more_answers_than_have_room_are_read_where_all_of_them_stand() {
    let mut w = World::new();
    let it = w.chooses(&["Red", "Green", "Blue"]);
    assert_eq!((&*it.more, &*answers(&it)), ("Red, Green or Blue", "Open, Later"));
    assert_eq!(it.answers[0].does, Act::Open);
    let long = "word ".repeat(60);
    let it = w.trouble(&long, &long, None);
    assert!(it.what.chars().count() <= WHAT && it.more.chars().count() <= MORE);
}

/// The name of a message is that of its question, so an old answer never meets a new question.
#[test]
fn another_question_has_another_key_and_the_same_one_keeps_it() {
    let mut w = World::new();
    let one = w.chooses(&["A", "B"]);
    let two = w.chooses(&["A", "B"]);
    assert_ne!(one.key(), two.key());
    let key = one.key();
    w.app.now += 7 * 3_600_000;
    w.rest();
    let again = w.app.desk.notice(one.of).unwrap();
    assert_eq!(again.key(), key, "until when it would be put away is no other question");
    assert!(matches!(again.answers.last().unwrap().does, Act::Press(Press::Later(_))));
}

/// The Inbox counts a session at its limit that asks how it goes on, so the head of the list does too: one number for what waits.
#[test]
fn a_limit_that_asks_counts_at_the_head_of_the_list_as_it_does_in_the_inbox() {
    let mut w = World::new();
    let head = |w: &World| {
        let asks = |it: &nova_desk::Left| if let nova_desk::Left::Default { asks, .. } = it { Some(*asks) } else { None };
        w.app.desk.left().iter().find_map(asks).unwrap() as usize
    };
    w.trouble("The plan's limit is reached", "This session stands still.", Some(w.app.now + 3_600_000));
    assert_eq!((head(&w), w.app.desk.needs_me()), (1, 1));
}

/// What a session asked for the night is no work: the list and the line over the box say the same time.
#[test]
fn the_list_and_the_box_count_a_turn_from_the_same_moment() {
    let mut w = World::new();
    let thread = w.all[0].thread(w.space, "Night");
    let works = Mark::Working { work: nova_model::Work::Think };
    let now = w.all[0].now;
    w.all[0].change(thread, |it| {
        it.mark = works;
        it.times = nova_model::Times::default();
        it.times.note(&works, now - 32_000_000);
        it.times.note(&Mark::Asks, now - 31_998_000);
        it.times.note(&works, now - 1_000);
    });
    w.rest();
    let said = [w.app.desk.entry(thread).unwrap().since, w.app.desk.began(thread)];
    assert_eq!(said, [Some(now - 3_000); 2]);
}
