//! The Inbox as one goes through it: what belongs together, what one answer fits, and what Nova did meanwhile.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::{
    through::{At, Go, Row, Then, Through, Writes},
    *,
};
use nova_model::{Row as Fact, *};
use world::*;

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
}

impl World {
    fn new() -> Self {
        let mut c = Engine::new("PC", 7);
        (c.calm, c.part) = (true, 1000);
        let mut w = Self { app: App::new(1, 1), all: vec![c], rng: Rng(1) };
        w.rest();
        w
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    fn put(&mut self, source: &str, from: &str, title: &str, change: impl FnOnce(&mut Decision)) -> DecisionId {
        let (id, made) = (DecisionId(self.all[0].id()), self.all[0].now);
        self.all[0].now += 1;
        let mut it = Decision::new(id, source, title, "", made);
        it.from = from.into();
        it.choices = vec![Way::new("Merge", Does::Final), Way::new("Leave it", Does::Back)];
        if source == MAIL {
            it.choices = vec![Way::new("Done", Does::Back)];
        }
        change(&mut it);
        self.all[0].write(vec![Fact::Decision(it)], vec![]);
        id
    }

    /// This thread asks it, and holds what waits for the answer.
    fn asks(&mut self, thing: ThingId, kind: AskKind, change: impl FnOnce(&mut Ask)) -> AskId {
        let id = self.asks_there(thing, kind, change);
        self.rest();
        id
    }

    /// The same, and nothing of it has come here yet.
    fn asks_there(&mut self, thing: ThingId, kind: AskKind, change: impl FnOnce(&mut Ask)) -> AskId {
        let (id, now) = (AskId(self.all[0].id()), self.all[0].now);
        let (text, why) = ("Which countries?".to_owned(), "Nine still show the old page".to_owned());
        let mut ask = Ask {
            id,
            kind,
            text,
            why,
            window: None,
            needs: None,
            would: None,
            helper: None,
            wants: nova_model::Wants::Word,
            state: AskState::Open,
        };
        change(&mut ask);
        let mut item = self.all[0].item(thing, None, Body::Ask(ask));
        item.id = ItemId(id.0);
        self.all[0].write(vec![], vec![item]);
        self.all[0].change(thing, |t| (t.mark, t.touched) = (Mark::Asks, now));
        id
    }

    /// So long nobody touches anything.
    fn wait(&mut self, t: &mut Through, ms: Ms) {
        self.app.now += ms;
        self.rest();
        t.turn(&self.app.desk);
    }

    fn key(&mut self, t: &mut Through, key: Go) -> Then {
        self.wait(t, 300);
        let then = t.key(&mut self.app.desk, key);
        self.wait(t, 1);
        then
    }

    fn card(&self, need: Need) -> Card {
        self.app.desk.card(need, None).unwrap()
    }

    /// Its rows by their titles.
    fn inbox(&self, apart: &[Need]) -> Vec<String> {
        let title = |need: &Need| self.app.desk.title_of(*need);
        self.app.desk.inbox(apart).iter().map(|row| row.iter().map(title).collect::<Vec<_>>().join(", ")).collect()
    }
}

#[test]
fn what_waits_longest_is_first_and_only_letters_that_want_nothing_are_one_row() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let thread = w.all[0].thread(space, "Refunds");
    w.put("github", "shop", "Merge \"Search fix\"?", |_| {});
    w.put("trouble", "", "The key is gone", |it| (it.about, it.holds) = (Some((thread, None)), true));
    w.put("github", "tools", "Merge \"Faster\"?", |_| {});
    w.put("github", "shop", "Merge \"New shelf\"?", |_| {});
    let letter = |w: &mut World, from: &str, title: &str, quiet: bool| w.put(MAIL, from, title, |it| it.quiet = quiet);
    let one = letter(&mut w, "The hosting", "Invoice", true);
    letter(&mut w, "The printer", "Paper", false);
    letter(&mut w, "The bank", "Card", true);
    w.rest();
    let asks = ["The key is gone", "Merge \"Search fix\"?", "Merge \"Faster\"?", "Merge \"New shelf\"?", "Paper"];
    let all = |more: &[&str]| asks.iter().chain(more).map(|it| (*it).to_owned()).collect::<Vec<_>>();
    assert_eq!(w.inbox(&[]), all(&["Card, Invoice"]), "nobody merges several with one press");
    assert_eq!(w.inbox(&[Need::Decision(one)]), all(&["Card", "Invoice"]), "one by one, when the person says so");
    // A repository is called as its project here.
    let faster = w.app.desk.inbox(&[]).into_iter().flatten().map(|it| w.app.desk.about_what(it)).collect::<Vec<_>>();
    assert_eq!(faster, ["Shop", "Shop", "tools", "Shop", "Email", "Email", "Email"]);

    // One that is on its way, or that went wrong, is no longer like the others.
    w.put(MAIL, "The post", "Parcel", |it| (it.quiet, it.busy) = (true, true));
    w.put(MAIL, "The baker", "Bread", |it| (it.quiet, it.came) = (true, "It did not go".into()));
    w.rest();
    assert_eq!(w.inbox(&[]).split_off(4), ["Bread", "Parcel", "Paper", "Card, Invoice"]);
}

/// What stands still is called as its session is called now, not as when it stopped.
#[test]
fn a_session_with_another_name_has_that_in_the_inbox_too() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let thread = w.all[0].thread(space, "Say I begin");
    let card = w.put("trouble", "Say I begin", "The agent couldn't continue", |it| {
        (it.about, it.holds) = (Some((thread, None)), true)
    });
    let both =
        w.put("trouble", "2 sessions", "Plan limit reached", |it| (it.about, it.holds) = (Some((thread, None)), true));
    w.all[0].change(thread, |t| t.name = "Total the invoices".into());
    w.rest();
    assert_eq!(w.card(Need::Decision(card)).from, "Total the invoices in Shop");
    assert_eq!(w.card(Need::Decision(both)).from, "Shop", "several have no name of one");
}

/// A line says who or which kind, then what, and nothing that all of them would say.
#[test]
fn a_line_has_the_few_words_that_tell_it_from_the_others_and_offers_only_what_can_be_taken_back() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let thread = w.all[0].thread(space, "Refunds");
    let page = Does::Open(Kind::Page { url: "https://example.com/7".into(), profile: Profile::Mine });
    let look = |why: &str| {
        let (why, page) = (why.to_owned(), page.clone());
        move |it: &mut Decision| {
            (it.why, it.choices) = (why, vec![Way::new("Look at it", page), Way::new("Leave it", Does::Back)])
        }
    };
    let pulls = [
        w.put("github", "shop", "Look at \"Prices, by \"country\"\"?", look("kim asks you to review it.")),
        w.put("github", "tools", "Checks failed on \"New icons\"", look("These: test and lint.")),
        w.put("github", "tools", "Merge \"Search fix\"?", |it| it.why = "All checks passed. No reviews yet.".into()),
    ];
    let letter = w.put(MAIL, "The printer", "The paper", |it| (it.replies, it.draft) = (true, "350 g.".into()));
    let one = |label: &str| Choice { label: label.into(), note: String::new() };
    w.asks(
        thread,
        AskKind::Choice { options: vec![one("Only the EU"), one("All 14")], many: false, free: true },
        |_| {},
    );
    w.rest();
    let line = |w: &World, need| {
        let card = w.card(need);
        let short: Vec<_> = w.app.desk.short(&card).into_iter().map(|it| it.words.clone()).collect();
        ([card.who, card.what, card.about, card.place].join(" | "), short.join(", "))
    };
    let later = "Later".to_owned();
    let is = pulls.map(|id| line(&w, Need::Decision(id)));
    assert_eq!(is[0], ("Review | Prices, by \"country | kim | Shop".into(), format!("Ask an agent to check, {later}")));
    assert_eq!(is[1], ("Checks failed | New icons | test and lint | tools".into(), format!("Send to agent, {later}")));
    assert_eq!(is[2], ("Ready | Search fix | All checks passed | tools".into(), later.clone()), "a merge is for good");
    assert_eq!(
        line(&w, Need::Asks(thread)),
        ("Refunds | Which countries? |  | Shop".into(), format!("Only the EU, {later}"))
    );
    // Each thing says which service it came from, a letter too.
    assert_eq!(
        line(&w, Need::Decision(letter)),
        ("The printer | The paper |  | Email".into(), "Remove from this list".into()),
        "nothing is sent"
    );
    let run = AskKind::Permission { tool: Tool::Run, target: "git push".into(), always: true };
    let other = w.all[0].thread(space, "Pay");
    w.asks(other, run, |_| {});
    let (says, short) = line(&w, Need::Asks(other));
    assert_eq!((&*says, &*short), ("Pay | git push |  | Shop", &*later), "what it runs has to be read first");
    let edit = AskKind::Permission { tool: Tool::Write, target: "/Users/kim/shop/prices.txt".into(), always: true };
    let third = w.all[0].thread(space, "Prices");
    w.asks(third, edit, |_| {});
    assert_eq!(line(&w, Need::Asks(third)).0, "Prices | Edit prices.txt |  | Shop");
    // One that stopped is called as one that asks: by its name first. "3 threads" may be of several projects.
    let stops = |from: &str| {
        let from = from.to_owned();
        move |it: &mut Decision| (it.from, it.about, it.holds) = (from, Some((other, None)), true)
    };
    let [one, many] = ["Pay", "3 sessions"].map(|from| w.put("trouble", "", "This was cut off", stops(from)));
    w.rest();
    let from = |need| w.card(need).from;
    assert_eq!(from(Need::Asks(other)), "Pay in Shop");
    assert_eq!([one, many].map(|id| from(Need::Decision(id))), ["Pay in Shop", "Shop"]);
}

#[test]
fn a_letter_that_is_put_away_waits_with_the_others_and_comes_back_at_its_time() {
    let mut w = World::new();
    let id = w.put(MAIL, "The printer", "The paper", |_| {});
    w.rest();
    let until = w.app.now + 3_600_000;
    w.app.desk.put_need_off(Need::Decision(id), Some(until));
    // At once, and not only when the computer says so.
    w.app.act(&mut w.all);
    assert_eq!((w.app.desk.came_in().len(), w.app.desk.put_away()), (0, &[(until, Need::Decision(id))][..]));
    w.rest();
    assert_eq!((w.app.desk.came_in().len(), w.app.desk.put_away().len()), (0, 1));
    w.app.now = until + 1;
    w.rest();
    assert_eq!((w.app.desk.came_in().len(), w.app.desk.put_away().len()), (1, 0));
    w.app.desk.put_need_off(Need::Decision(id), Some(until + 3_600_000));
    w.app.desk.put_need_off(Need::Decision(id), None);
    w.rest();
    assert_eq!((w.app.desk.came_in().len(), w.app.desk.put_away().len()), (1, 0));
}

#[test]
fn what_i_decided_and_what_a_rule_did_is_done_the_newest_first() {
    let mut w = World::new();
    let handled = |how: &str, at: Ms, undo: bool| {
        let state = Decided::Handled { how: how.into(), at, undo };
        move |it: &mut Decision| it.state = state
    };
    let start = w.app.now;
    w.put("github", "shop", "Before", handled("Leave it. Your rule", w.app.desk.today() - 48 * 3_600_000, true));
    let late = w.put("github", "shop", "After", handled("Leave it. Your rule", start + 20, true));
    let first = w.put("github", "shop", "First", handled("Leave it. Your rule", start + 10, true));
    let mine = w.put(MAIL, "The printer", "Mine", |it| it.state = Decided::Chosen { choice: 0, at: start + 30 });
    w.put("github", "shop", "Not yet", |_| {});
    w.rest();
    let all: Vec<_> = w.app.desk.done_lately().into_iter().map(|(_, it)| it).collect();
    assert_eq!(all, [mine, late, first].map(Done::Decision));
}

fn does(all: &[Button]) -> Vec<(&str, Press)> {
    all.iter().map(|it| (&*it.words, it.does.clone())).collect()
}

#[test]
fn a_question_says_who_asks_why_what_nova_would_take_and_every_answer_with_what_it_does() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let thread = w.all[0].thread(space, "Refunds");
    let one = |label: &str| Choice { label: label.into(), note: String::new() };
    let kind = AskKind::Choice { options: vec![one("Only the EU"), one("All 14")], many: false, free: true };
    let ask = w.asks(thread, kind, |it| it.would = Some(Would { choice: 1, why: "you said so".into() }));
    let (need, picked) = (Need::Asks(thread), |n| Press::Answer(thread, ask, Answer::Picked(vec![n])));
    let card = w.card(need);
    assert_eq!((&*card.title, &*card.from, card.nova), ("Which countries?", "Refunds in Shop", false));
    let reason = "Nine still show the old page. Nova suggests \u{201c}All 14\u{201d}: you said so.";
    assert_eq!(card.reason, reason);
    assert_eq!(&card.reason[card.bright.clone().unwrap()], "Nova suggests \u{201c}All 14\u{201d}");
    assert_eq!(does(&card.answers), [("Only the EU", picked(0)), ("All 14", picked(1))], "the order never changes");
    assert_eq!((card.answers[0].main, card.answers[1].main, card.tall), (false, true, false));
    let later = "Later".to_owned();
    assert_eq!(does(&card.quiets), [(&*later, Press::Later(need))]);
    assert_eq!(does(card.own.as_slice()), [("Or type your own answer", Press::Own(thread, ask))]);
    assert_eq!(card.opens.unwrap().does, Press::Open(thread));
}

#[test]
fn what_an_agent_wants_to_run_is_shown_whole_and_a_yes_for_good_is_behind_the_dots() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let thread = w.all[0].thread(space, "Refunds");
    let kind = AskKind::Permission { tool: Tool::Run, target: "git push".into(), always: true };
    let ask = w.asks(thread, kind, |_| {});
    let card = w.card(Need::Asks(thread));
    let give = |it| Press::Answer(thread, ask, it);
    assert_eq!(card.shows, Shows::Command("git push".into()));
    // The person wants no explaining lines (25 December): the button says what it does.
    assert!(!card.reason.contains("taken back"), "{}", card.reason);
    let all = [("Allow", Answer::Allow), ("Don't allow", Answer::Deny)];
    assert_eq!(does(&card.answers), all.map(|(words, it)| (words, give(it))));
    assert_eq!(card.press(2), None, "no key does what one has to look for");
    assert_eq!(does(&card.quiets)[0], ("Always allow this", give(Answer::AllowAlways)));
    assert_eq!(does(card.own.as_slice()), [("Or tell it what to do instead", Press::Own(thread, ask))]);
    // Where only a title is known Nova keeps no yes, and the button does not say that it does.
    for (n, (target, wants)) in
        [("Run command", nova_model::Wants::Title), ("", nova_model::Wants::Leave)].iter().enumerate()
    {
        let titled = w.all[0].thread(space, &format!("Title {n}"));
        let kind = AskKind::Permission { tool: Tool::Run, target: (*target).into(), always: true };
        let ask = w.asks(titled, kind, |it| it.wants = *wants);
        let theirs = ("Always allow, by the agent's own rules", Press::Answer(titled, ask, Answer::AllowAlways));
        assert_eq!(does(&w.card(Need::Asks(titled)).quiets)[0], theirs, "{target}");
    }
    // Its program would forget it at once, so nobody offers it.
    let once = w.all[0].thread(space, "Letters");
    w.asks(once, AskKind::Permission { tool: Tool::Run, target: "git pull".into(), always: false }, |_| {});
    let card = w.card(Need::Asks(once));
    assert_eq!((card.answers.len(), card.quiets.len()), (2, 1), "{:?}", card.quiets);
}

/// The words on a button work when they are typed: those of today, and those that stood there before.
#[test]
fn the_words_of_a_button_work_when_they_are_typed() {
    use nova_model::Wants;
    let lasting = ["Always allow in every session", "Always allow this, in every session"];
    let theirs = ["Always allow, by the agent's own rules", "Always, by its program's own rules"];
    let all = lasting.map(|it| (Wants::Outside, it, true)).into_iter().chain(theirs.map(|it| (Wants::Title, it, true)));
    // One that reaches less than the button that stands there is no yes to that button.
    for (wants, words, is) in all.chain([(Wants::Outside, "always allow this", false)]) {
        let mut w = World::new();
        let space = w.all[0].space("Shop");
        let thread = w.all[0].thread(space, "Refunds");
        let kind = AskKind::Permission { tool: Tool::Run, target: "send a letter".into(), always: true };
        let ask = w.asks(thread, kind, |it| it.wants = wants.clone());
        w.app.desk.answer_in_words(thread, ask, words);
        w.rest();
        let did = w
            .app
            .ups
            .iter()
            .any(|up| matches!(up, Up::Do(it) if it.act == Act::Answer { ask, answer: Answer::AllowAlways }));
        assert_eq!(did, is, "{words:?}");
    }
}

/// A no to a sign-in holds until they write something new, and these words are the no itself. So they go before it.
#[test]
fn what_is_typed_in_place_of_a_sign_in_goes_before_the_no() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let thread = w.all[0].thread(space, "Refunds");
    let options = nova_model::SIGN_IN_MAY.map(|it| nova_model::Choice { label: it.into(), note: String::new() }).into();
    let ask = w.asks(thread, AskKind::Choice { options, many: false, free: false }, |it| {
        it.wants = nova_model::Wants::SignsIn;
    });
    w.app.desk.answer_in_words(thread, ask, "Take the list that I sent you");
    w.rest();
    let acts = w.app.ups.iter().filter_map(|up| if let Up::Do(it) = up { Some(&it.act) } else { None });
    let all: Vec<_> = acts.filter(|it| matches!(it, Act::Say { .. } | Act::Answer { .. })).collect();
    assert!(matches!(all[..], [Act::Say { .. }, Act::Answer { answer: Answer::Deny, .. }]), "{all:?}");
}

/// Who writes yes means yes. It was sent as a no, with "yes" behind it as a message. Whatever says more than that is what to do
/// instead, and nothing but its own words lets it run for good.
#[test]
fn a_yes_in_words_allows_and_a_no_does_not() {
    let yes = [
        "yes",
        "y",
        " Yes! ",
        "yeah",
        "ok",
        "OK, do it.",
        "okay",
        "sure",
        "allow",
        "go ahead",
        "please run it",
        "do it",
        "please do",
    ];
    let no = ["no", "No.", "nope", "don't", "don\u{2019}t", "Do not allow", "Don't allow"];
    let instead = [
        "1",
        "it",
        "please",
        "yes?",
        "ok but only the old ones",
        "yes, in the other folder",
        "no, use npm",
        "always",
        "always allow",
        "not ok",
        "ahead",
        "allow nothing",
        // "do not allow" begins so.
        "do",
        "Do.",
        "do not",
    ];
    let all = yes.map(|it| (it, Answer::Allow, false)).into_iter();
    let all = all.chain(no.map(|it| (it, Answer::Deny, false))).chain(instead.map(|it| (it, Answer::Deny, true)));
    for (words, answer, says) in all.chain([("always allow this", Answer::AllowAlways, false)]) {
        let mut w = World::new();
        let space = w.all[0].space("Shop");
        let thread = w.all[0].thread(space, "Refunds");
        let ask =
            w.asks(thread, AskKind::Permission { tool: Tool::Run, target: "git push".into(), always: true }, |_| {});
        w.app.desk.answer_in_words(thread, ask, words);
        w.rest();
        let acts = || w.app.ups.iter().filter_map(|up| if let Up::Do(it) = up { Some(&it.act) } else { None });
        assert!(acts().any(|it| *it == Act::Answer { ask, answer: answer.clone() }), "{words:?} is {answer:?}");
        assert_eq!(acts().any(|it| matches!(it, Act::Say { .. })), says, "{words:?}");
    }
    // What has answers of its own takes the words as they are, and a sign-in is no step.
    let options = || nova_model::SITE_MAY.map(|label| Choice { label: label.into(), note: String::new() }).into();
    for (free, wants) in [(true, nova_model::Wants::Word), (false, nova_model::Wants::Leave)] {
        let mut w = World::new();
        let space = w.all[0].space("Shop");
        let thread = w.all[0].thread(space, "Refunds");
        let ask = w.asks(thread, AskKind::Choice { options: options(), many: false, free }, |it| it.wants = wants);
        w.app.desk.answer_in_words(thread, ask, "yes");
        w.rest();
        let answer = if free { Answer::Words("yes".into()) } else { Answer::Deny };
        let heard = |up: &Up| matches!(up, Up::Do(it) if it.act == Act::Answer { ask, answer: answer.clone() });
        assert!(w.app.ups.iter().any(heard), "{answer:?}");
    }
}

/// A digit is typed by habit. It answers what an agent wants to know, and nothing that gives a right: no command, no
/// sign-in, which has choices like any question, and nothing that Nova would do at a service from then on.
#[test]
fn a_digit_answers_a_question_and_gives_no_right() {
    let options = || nova_model::SITE_MAY.map(|label| Choice { label: label.into(), note: String::new() }).into();
    let choice = || AskKind::Choice { options: options(), many: false, free: false };
    let runs = AskKind::Permission { tool: Tool::Run, target: "git push".into(), always: true };
    for (kind, wants, answers) in [
        (choice(), nova_model::Wants::Word, true),
        (choice(), nova_model::Wants::Leave, false),
        (runs, nova_model::Wants::Leave, false),
    ] {
        let mut w = World::new();
        let space = w.all[0].space("Shop");
        let thread = w.all[0].thread(space, "Refunds");
        w.asks(thread, kind, |it| it.wants = wants);
        assert!(w.card(Need::Asks(thread)).answers.len() > 1);
        let mut t = Through::default();
        w.wait(&mut t, 0);
        w.key(&mut t, Go::Nth(0));
        assert_eq!(w.app.desk.needs().is_empty(), answers, "{wants:?}");
    }
    let mut w = World::new();
    let id = w.put("agents", "Refunds", "They have answered each other ten times", |it| {
        it.choices = vec![Way::new("Let them go on", Does::Final), Way::new("Leave it", Does::Back)];
    });
    let mut t = Through::default();
    w.wait(&mut t, 0);
    w.key(&mut t, Go::Nth(0));
    assert!(w.app.desk.decision(id).unwrap().state == Decided::Open);
    // Nor does it send a letter, or merge.
    for (source, title) in [(MAIL, "The printer"), ("github", "Merge the new page?")] {
        let mut w = World::new();
        let id = w.put(source, title, "All is ready", |it| {
            if source == MAIL {
                (it.replies, it.draft) = (true, "Yes, on Monday.".into());
            }
        });
        let mut t = Through::default();
        w.wait(&mut t, 0);
        assert!(w.card(Need::Decision(id)).allows, "{title}");
        told(&mut w);
        for n in 0..3 {
            w.key(&mut t, Go::Nth(n));
        }
        assert_eq!((told(&mut w), t.writes()), (vec![], None), "{title}");
        assert!(w.app.desk.decision(id).unwrap().state == Decided::Open, "{title}");
    }
    let (mut w, mut t, id, _) = asked_in_linear(|_| {});
    t.press(&mut w.app.desk, &Press::Write(id));
    t.written(&mut w.app.desk, "Yes");
    let at = At::Need(Need::Decision(id));
    let card = t.card(&w.app.desk, at).unwrap();
    assert!(matches!(card.answers[0].does, Press::Allow(..)), "{card:?}");
    told(&mut w);
    w.key(&mut t, Go::Nth(0));
    assert_eq!(told(&mut w), []);
}

/// "Clear all" takes letters from both of the lists that they stand in. As long as the page offers the way back it leads
/// back to all of them. In the last second only one half came.
#[test]
fn what_one_press_cleared_comes_back_whole_as_long_as_that_is_offered() {
    let mut w = World::new();
    w.all[0].came = vec![brain::Talk { id: 1, title: "Plums".into(), at: 9, worth: true, ..brain::Talk::default() }];
    w.put(MAIL, "Pears", "It was so.", |it| it.choices = vec![Way::new("Done", Does::Back)]);
    let mut t = Through::default();
    w.app.desk.look_at_came();
    w.wait(&mut t, 0);
    let talk = w.app.desk.came().talks().next().unwrap().id;
    t.clear(&mut w.app.desk);
    w.app.desk.do_talks(vec![talk], brain::DoTalk::Done, "1 thing");
    w.wait(&mut t, 0);
    let mut offered = 0;
    while w.app.desk.came().just.is_some() {
        assert_eq!(t.justs().count(), 1, "after {offered} ms");
        w.wait(&mut t, 100);
        w.app.desk.came_turn();
        offered += 100;
    }
    assert!((5_000..8_000).contains(&offered), "{offered}");
    assert_eq!(t.turn(&w.app.desk), None);
    assert_eq!(t.justs().count(), 0);
}

/// A question can be taken back for as long as a letter can: one way back, and one time for it.
#[test]
fn a_question_can_be_taken_back_for_as_long_as_a_letter() {
    let mut w = World::new();
    w.put(MAIL, "Pears", "It was so.", |it| it.choices = vec![Way::new("Done", Does::Back)]);
    let mut t = Through::default();
    w.wait(&mut t, 0);
    t.clear(&mut w.app.desk);
    w.wait(&mut t, 5_900);
    assert_eq!(t.justs().count(), 1);
    w.wait(&mut t, 200);
    assert_eq!(t.justs().count(), 0);
}

/// Where only a yes or a no counts, own words are a no and then what to do instead. They answer every question.
#[test]
fn own_words_to_something_that_wants_a_yes_are_a_no_and_then_a_message() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let thread = w.all[0].thread(space, "Refunds");
    let ask = w.asks(thread, AskKind::Permission { tool: Tool::Run, target: "git push".into(), always: true }, |_| {});
    w.app.desk.typed(thread, "half a thought");
    let mut t = Through::default();
    w.wait(&mut t, 300);
    told(&mut w);
    t.press(&mut w.app.desk, &Press::Own(thread, ask));
    t.written(&mut w.app.desk, "Only on Monday");
    let said = told(&mut w);
    let no = said
        .iter()
        .position(|it| *it == Act::Answer { ask, answer: Answer::Deny })
        .unwrap_or_else(|| panic!("{said:?}"));
    let words = said.iter().position(|it| matches!(it, Act::Say { text, .. } if text == "Only on Monday"));
    assert!(words.is_some_and(|it| it > no), "{said:?}");
    assert_eq!(w.app.desk.paper(thread).text, "half a thought", "what was begun in its box stays");
    let rows = t.rows(&w.app.desk);
    let just = rows.iter().find_map(|it| if let Row::Just(id) = it { t.just(*id) } else { None }).unwrap();
    assert_eq!((&*just.chose, just.undo), ("Only on Monday", false), "what was said is said");
}

/// An agent asked two things at once. One began own words to the first and then pressed one of its answers: that is no
/// answer from elsewhere, and the pane goes on to the other question.
#[test]
fn an_answer_given_here_is_not_from_elsewhere_also_when_own_words_were_begun() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let thread = w.all[0].thread(space, "Refunds");
    let options = || ["Nine", "All 14"].map(|it| Choice { label: it.into(), note: String::new() }).into();
    let kind = || AskKind::Choice { options: options(), many: false, free: true };
    let one = w.asks(thread, kind(), |_| {});
    let two = w.asks(thread, kind(), |it| it.text = "From when on?".into());
    let begun = |it: &Press| *it == Press::Own(thread, one);
    let mut t = Through::default();
    w.wait(&mut t, 300);
    t.owns(&w.app.desk, begun);
    t.press(&mut w.app.desk, &Press::Answer(thread, one, Answer::Picked(vec![1])));
    // Before each view.
    t.owns(&w.app.desk, begun);
    t.turn(&w.app.desk);
    assert_eq!(w.app.desk.questions(thread).iter().map(|it| it.id).collect::<Vec<_>>(), [two]);
    assert_eq!(t.own_too_late(&w.app.desk), None, "it was answered here");
    assert_eq!(t.card(&w.app.desk, At::Need(Need::Asks(thread))).map(|it| it.title), Some("From when on?".into()));

    // Answered elsewhere while one writes, it says so as before.
    t.owns(&w.app.desk, |it| *it == Press::Own(thread, two));
    w.app.desk.answer(thread, two, Answer::Words("From May on".into()));
    t.owns(&w.app.desk, |it| *it == Press::Own(thread, two));
    t.turn(&w.app.desk);
    assert_eq!(t.own_too_late(&w.app.desk), Some(thread));
}

/// What it is for, and the one that helps. To open it is a press on its name, and all else is behind the dots and says what
/// happens.
#[test]
fn nothing_in_the_inbox_has_more_than_two_buttons_or_two_that_lead_to_the_same_place() {
    let mut w = World::new();
    let page = Does::Open(Kind::Page { url: "https://example.com/7".into(), profile: Profile::Mine });
    let pull = |all: &[(&str, Does)]| {
        let all: Vec<_> = all.iter().map(|(label, does)| Way::new(label, does.clone())).collect();
        move |it: &mut Decision| (it.choices, it.replies, it.url) = (all, true, Some("https://example.com/7".into()))
    };
    let leave = ("Leave it", Does::Back);
    let merge = w.put(
        "github",
        "shop",
        "Merge \"Search fix\"?",
        pull(&[("Merge", Does::Final), ("Look first", page.clone()), leave.clone()]),
    );
    let review = w.put("github", "shop", "Look at \"Prices\"?", pull(&[("Look at it", page.clone()), leave.clone()]));
    let stuck = w.put("trouble", "shop", "This was cut off", |it| {
        it.choices = vec![Way::new("Try again", Does::Back), Way::new("Leave it", Does::Back)]
    });
    w.rest();
    let says = |id| {
        let card = w.card(Need::Decision(id));
        let words = |all: &[Button]| all.iter().map(|it| &*it.words).collect::<Vec<_>>().join(", ");
        format!("{} | {} | {}", words(&card.answers), words(&card.quiets), words(card.opens.as_slice()))
    };
    let later = "Later".to_owned();
    let dots = format!("Comment on GitHub, {later}, Remove from this list");
    assert_eq!(says(merge), format!("Merge, Ask an agent to check | {dots} | Open"));
    assert_eq!(says(review), format!("Ask an agent to check | {dots} | Open"));
    assert_eq!(says(stuck), format!("Retry | {later}, Remove from this list | "));
    // An agent gets it as words in a box, and that decides nothing.
    told(&mut w);
    let mut t = Through::default();
    t.turn(&w.app.desk);
    assert_eq!(t.press(&mut w.app.desk, &Press::Give(merge)), Then::Goes);
    assert_eq!(w.app.desk.decision(merge).unwrap().state, Decided::Open);
    assert!(!told(&mut w).iter().any(|it| matches!(it, Act::Decide { .. })), "nothing is merged by that");
}

/// An agent reads it because somebody pressed, and says it in the same card. Only then is there something to say there.
#[test]
fn what_an_agent_says_that_checked_it_stands_in_the_card_the_faults_first() {
    let mut w = World::new();
    let id = w.put("github", "shop", "Look at \"Prices\"?", |it| {
        (it.replies, it.why) = (true, "kim asks you to review it.".into());
        it.choices = vec![Way::new("Leave it", Does::Back)];
    });
    w.rest();
    told(&mut w);
    let mut t = Through::default();
    t.turn(&w.app.desk);
    t.press(&mut w.app.desk, &Press::Check(id));
    assert_eq!(told(&mut w), [Act::Control(DoControl::Check { decision: id })]);
    let mut says = |checked: Checked| {
        let it = Decision { checked: Some(checked), ..w.app.desk.decision(id).unwrap().clone() };
        w.all[0].write(vec![Fact::Decision(it)], vec![]);
        w.rest();
        let card = w.card(Need::Decision(id));
        let words = |all: &[Button]| all.iter().map(|it| it.words.clone()).collect::<Vec<_>>().join(", ");
        (card.about.clone(), card.checked.clone(), words(&card.answers), words(&card.quiets))
    };
    let (about, lines, _, _) = says(Checked::Reads);
    assert_eq!((&*about, lines.len()), ("An agent is reviewing it", 1));
    let read = Checked::Read { good: vec!["It is small.".into()], bad: vec!["It pays twice.".into()], merge: false };
    let (about, lines, answers, dots) = says(read);
    assert_eq!(about, "The agent recommends not merging yet");
    assert_eq!(lines[1..], [(Some(false), "It pays twice.".into()), (Some(true), "It is small.".into())]);
    assert!(answers.ends_with("Comment on GitHub") && dots.starts_with("Check again, Later"), "{answers} | {dots}");
    let (_, lines, answers, _) = says(Checked::Not("No agent could review it right now.".into()));
    assert!(lines[0].1.starts_with("No agent") && answers.ends_with("Ask an agent to check"), "{answers}");
}

#[test]
fn a_pull_request_that_the_check_advises_against_offers_comment_first_and_not_approve_as_main() {
    let mut w = World::new();
    let id = w.put("github", "shop", "Look at \"Prices\"?", |it| {
        (it.replies, it.why) = (true, "kim asks you to review it.".into());
        it.choices = vec![Way::new("Approve for kim", Does::Final), Way::new("Leave it", Does::Back)];
        it.checked = Some(Checked::Read {
            good: vec!["Small change.".into()],
            bad: vec!["src/pay.ts: it takes the money twice.".into()],
            merge: false,
        });
    });
    w.rest();
    let card = w.card(Need::Decision(id));
    assert_eq!(card.answers[0].words, "Comment on GitHub");
    assert!(card.answers[0].main);
    let approve = card.answers.iter().find(|it| it.words == "Approve for kim").unwrap();
    assert!(!approve.main, "Approve must not stay primary when the check advises against merging");
}

#[test]
fn a_letter_goes_only_when_all_of_it_is_there_and_as_the_person_changed_it() {
    let mut w = World::new();
    let letter = |draft: &str, replies: bool| {
        let draft = draft.to_owned();
        move |it: &mut Decision| (it.whole, it.draft, it.replies) = ("All of it".into(), draft, replies)
    };
    let gap = w.put(MAIL, "A customer", "I was charged twice", letter("You are right. [When it is paid back]", true));
    let last = w.put(MAIL, "The hosting", "Your invoice", letter("", false));
    let blank = w.put(MAIL, "The printer", "The paper", letter("", true));
    w.rest();
    let first = |w: &World, id, own: Option<&str>| {
        let card = w.app.desk.card(Need::Decision(id), own).unwrap();
        (card.answers[0].words.clone(), card.answers[0].does.clone())
    };
    assert_eq!(first(&w, gap, None), ("Finish draft".into(), Press::Write(gap)));
    assert_eq!(first(&w, gap, Some("You are right. On Monday")), ("Send".into(), Press::Send(gap)));
    assert_eq!(first(&w, blank, None), ("Reply".into(), Press::Write(blank)));
    assert_eq!(first(&w, last, None), ("Done".into(), Press::Decide(last, 0)));
    let Shows::Letter { whole, answer } = w.app.desk.card(Need::Decision(gap), Some("Mine")).unwrap().shows else {
        panic!("a letter")
    };
    assert_eq!((&*whole, answer), ("All of it", Some(("Your reply", "Mine".into()))));
}

/// Thousands of them are done, and only their line is looked at after that. Whoever takes one back reads it again as soon as
/// its computer answers.
#[test]
fn a_letter_that_is_done_leaves_its_words_with_its_computer() {
    let (body, answer) = ("The till took it twice. ".repeat(300), "It is on its way back to you. ".repeat(60));
    let mut w = World::new();
    let ids: Vec<_> = (0..40)
        .map(|n| {
            w.put(if n % 2 == 0 { MAIL } else { "linear" }, "Ada", &format!("Order {n}"), |it| {
                (it.why, it.replies) = (format!("On PAY-{n}"), true);
                (it.whole, it.draft) = (format!("{n}\n{body}"), answer.clone());
                it.choices = vec![Way::new("Done", Does::Back)];
            })
        })
        .collect();
    w.rest();
    let kept = |w: &World| w.app.desk.lists().map(|it| it.1.len()).sum::<usize>();
    let has = |w: &World, id| {
        let it = w.app.desk.decision(id).unwrap();
        (it.whole.len() > 5_000, it.draft.len() > 1_000)
    };
    assert!(kept(&w) > 40 * 8_000, "open ones are read here");
    let (first, line) = (ids[0], |w: &World, id| {
        let it = w.card(Need::Decision(id));
        (it.who, it.what, w.app.desk.decided(id))
    });
    // Pressed, and its computer has not heard of it yet.
    w.app.desk.decide(first, 0);
    assert!(matches!(w.app.desk.decision(first).unwrap().state, Decided::Chosen { .. }));
    assert_eq!(has(&w, first), (true, true), "what is not told yet can still be refused");
    ids[1..].iter().for_each(|id| w.app.desk.decide(*id, 0));
    w.rest();
    assert!(ids.iter().all(|id| has(&w, *id) == (false, false)), "nobody reads them any more");
    assert_eq!(line(&w, first), ("Ada".into(), "Order 0".into(), "Done".into()));
    assert_eq!(w.app.desk.decision(ids[1]).unwrap().why, "On PAY-1");
    assert!(kept(&w) < 40 * 1_000, "{} bytes are kept", kept(&w));
    // The next window begins with what this one kept.
    w.app.close_and_open(&mut w.all);
    assert_eq!(has(&w, first), (false, false));
    w.rest();
    // Taken back it is there at once, and its words with the answer of its computer.
    w.app.desk.undo(first);
    assert_eq!(w.app.desk.decision(first).unwrap().state, Decided::Open);
    w.rest();
    assert_eq!(has(&w, first), (true, true));
    let Shows::Letter { whole, .. } = w.card(Need::Decision(first)).shows else { panic!("a letter") };
    assert!(whole.starts_with("0\nThe till"));
}

#[test]
fn several_of_a_kind_are_one_card_and_nothing_explains_its_button() {
    let mut w = World::new();
    let merge = w.put("github", "shop", "Merge \"Search fix\"?", |_| {});
    let ids = ["The hosting", "The bank"].map(|from| w.put(MAIL, from, "A letter", |it| it.quiet = true));
    w.rest();
    assert_eq!(w.card(Need::Decision(merge)).reason, "");
    let card = w.app.desk.card_of(&ids).unwrap();
    assert_eq!((&*card.title, &*card.about), ("2 need no action", "The hosting and The bank"));
    let name = *ids.iter().min().unwrap();
    assert_eq!(
        does(&card.answers),
        [("Mark all 2 as done", Press::All(name)), ("Review one by one", Press::Apart(name))]
    );
}

#[test]
fn the_end_says_who_works_who_is_silent_and_what_comes_next() {
    let goes = |w: &World| {
        let all = w.app.desk.goes_on_without();
        all.iter().map(|it| it.says(w.app.desk.now() - it.time.unwrap_or(0))).collect::<Vec<_>>().join(" ")
    };
    let mut w = World::new();
    assert_eq!(goes(&w), "", "nothing goes on, and no sentence says so");
    let space = w.all[0].space("Shop");
    let thread = w.all[0].thread(space, "Refunds");
    let now = w.app.now;
    w.all[0].change(thread, |it| (it.mark, it.times.heard) = (Mark::Working { work: Work::Think }, now));
    w.rest();
    assert_eq!(goes(&w), "1 agent continues without you.");
    w.app.now += 20 * 60_000;
    w.rest();
    let end = goes(&w);
    assert!(end.starts_with("1 agent continues without you. No message from Refunds for 20 min."), "{end}");
}

/// Three merges of different repositories, and the page in front with the keys on the first.
fn three() -> (World, Through, Vec<At>) {
    let mut w = World::new();
    for (from, title) in [("one", "First"), ("two", "Second"), ("three", "Third")] {
        w.put("github", from, title, |it| it.choices[0].does = Does::Back);
    }
    let mut t = Through::default();
    w.wait(&mut t, 0);
    let all: Vec<At> =
        t.rows(&w.app.desk).into_iter().filter_map(|it| if let Row::At(at) = it { Some(at) } else { None }).collect();
    assert_eq!((all.len(), t.at(), t.open()), (3, Some(all[0]), Some(all[0])), "the first is large by itself");
    (w, t, all)
}

fn open(w: &World, at: At) -> bool {
    let At::Need(Need::Decision(id)) = at else { panic!("{at:?}") };
    w.app.desk.decision(id).unwrap().state == Decided::Open
}

#[test]
fn an_answer_stands_in_its_place_for_a_while_and_can_be_taken_back() {
    let (mut w, mut t, all) = three();
    w.key(&mut t, Go::Down);
    w.key(&mut t, Go::Nth(0));
    let rows = t.rows(&w.app.desk);
    let Row::Just(id) = rows[1] else { panic!("{rows:?}") };
    let just = t.just(id).unwrap();
    assert_eq!((&*just.chose, just.undo, t.at(), rows.len()), ("Merge", true, Some(all[2]), 3), "the keys went on");
    assert!(!open(&w, all[1]));
    w.key(&mut t, Go::TakeBack);
    w.wait(&mut t, 10);
    assert_eq!((t.at(), t.rows(&w.app.desk).len()), (Some(all[1]), 3), "it is back, and the keys are for it");
    assert!(open(&w, all[1]));
    // Nobody takes it back: its place closes by itself.
    w.key(&mut t, Go::Nth(0));
    let until = t.turn(&w.app.desk).unwrap();
    assert!(until > w.app.now + 3_000, "there is time to read it");
    w.app.now = until;
    w.wait(&mut t, 0);
    assert_eq!(t.rows(&w.app.desk).len(), 2);
}

#[test]
fn an_answer_in_another_line_leaves_the_large_one_large() {
    let (mut w, mut t, all) = three();
    let At::Need(need @ Need::Decision(id)) = all[1] else { panic!() };
    t.press(&mut w.app.desk, &Press::Later(need));
    w.wait(&mut t, 1);
    assert_eq!((t.at(), t.open()), (Some(all[0]), Some(all[0])));
    let At::Need(Need::Decision(last)) = all[2] else { panic!() };
    t.press(&mut w.app.desk, &Press::Decide(last, 0));
    w.wait(&mut t, 1);
    assert_eq!((t.at(), t.open()), (Some(all[0]), Some(all[0])));
    assert!(w.app.desk.decision(id).unwrap().later.is_some() && !open(&w, all[2]));
}

#[test]
fn a_press_never_hits_what_was_not_seen() {
    let (mut w, mut t, all) = three();
    // It came under the keys this moment.
    assert_eq!(t.key(&mut w.app.desk, Go::Nth(0)), Then::Nothing);
    w.wait(&mut t, 1);
    assert!(open(&w, all[0]));
    // It is answered on another device: the keys are for nothing, until an arrow says so.
    let At::Need(Need::Decision(id)) = all[0] else { panic!() };
    let mut it = w.app.desk.decision(id).unwrap().clone();
    it.state = Decided::Chosen { choice: 1, at: w.app.now };
    w.all[0].write(vec![Fact::Decision(it)], vec![]);
    w.wait(&mut t, 1);
    assert_eq!((t.at(), t.open()), (None, None));
    w.key(&mut t, Go::Nth(0));
    assert!(open(&w, all[1]) && open(&w, all[2]));
    w.key(&mut t, Go::Down);
    assert_eq!(t.at(), Some(all[1]));
    w.key(&mut t, Go::Nth(0));
    assert!(!open(&w, all[1]));
}

/// The computer was busy, or far away. Every key after that went nowhere until an arrow was pressed.
#[test]
fn a_question_taken_back_has_the_keys_however_late_it_stands_again() {
    [false, true].into_iter().for_each(taken_back);
}

fn taken_back(alone: bool) {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let thing = w.all[0].thread(space, "Pay");
    let options = || ["Red", "Green"].map(|label| Choice { label: label.into(), note: String::new() }).into();
    let choice = || AskKind::Choice { options: options(), many: false, free: true };
    let ask = w.asks(thing, choice(), |_| {});
    let mut t = Through::default();
    w.wait(&mut t, 0);
    let other: Vec<_> = (!alone)
        .then(|| Need::Decision(w.put("github", "tools", "Merge it?", |it| it.choices[0].does = Does::Back)))
        .into_iter()
        .collect();
    w.wait(&mut t, 0);
    assert_eq!(t.at(), Some(At::Need(Need::Asks(thing))));
    w.key(&mut t, Go::Nth(1));
    assert_eq!(w.app.desk.needs(), other);
    t.key(&mut w.app.desk, Go::TakeBack);
    w.wait(&mut t, 8_000);
    assert_eq!(t.at(), None);
    // The session says that it asks before its talk has the question that stands again. The old one takes no answer.
    let mut stands = |w: &mut World, state| {
        let mut old = w.all[0].file.items[&thing].iter().find(|it| it.id.0 == ask.0).cloned().unwrap();
        if let Body::Ask(it) = &mut old.body {
            it.state = state;
        }
        w.all[0].write(vec![], vec![old]);
        w.all[0].change(thing, |t| t.mark = Mark::Asks);
        w.wait(&mut t, 300);
        (w.app.desk.questions(thing).len(), t.at())
    };
    assert_eq!(stands(&mut w, AskState::Open), (1, None), "a key now would go nowhere");
    assert_eq!(stands(&mut w, AskState::Answered(Answer::Picked(vec![1]))), (0, None));
    w.asks_there(thing, choice(), |_| {});
    w.wait(&mut t, 1);
    assert_eq!((t.at(), t.open()), (Some(At::Need(Need::Asks(thing))), Some(At::Need(Need::Asks(thing)))));
    w.key(&mut t, Go::Nth(0));
    assert_eq!(w.app.desk.needs(), other, "the next key answers it");
}

#[test]
fn what_is_written_stays_and_an_empty_answer_goes_nowhere() {
    let mut w = World::new();
    let id = w.put(MAIL, "The printer", "The paper", |it| (it.replies, it.draft) = (true, "Yes, on Monday.".into()));
    let mut t = Through::default();
    w.wait(&mut t, 0);
    t.press(&mut w.app.desk, &Press::Write(id));
    assert_eq!(t.writes(), Some(Writes::Reply(id)));
    t.written(&mut w.app.desk, "  ");
    w.wait(&mut t, 1);
    assert!(w.app.desk.decision(id).unwrap().state == Decided::Open && t.writes().is_some(), "nothing was said");
    t.typed(&w.app.desk, id, "Yes, on Tuesday.");
    t.leave();
    w.wait(&mut t, 1);
    assert_eq!(
        (t.words(&w.app.desk, id), t.writes()),
        ("Yes, on Tuesday.".into(), None),
        "one was elsewhere meanwhile"
    );
}

#[test]
fn several_of_a_kind_are_answered_together_or_one_by_one() {
    let mut w = World::new();
    let all: Vec<_> = (0..3).map(|n| w.put(MAIL, &format!("Shop {n}"), "Thanks", |it| it.quiet = true)).collect();
    let mut t = Through::default();
    w.wait(&mut t, 0);
    assert_eq!(t.at(), Some(At::Many(all[0])));
    t.press(&mut w.app.desk, &Press::Apart(all[0]));
    w.wait(&mut t, 1);
    assert_eq!((t.rows(&w.app.desk).len(), t.at()), (3, Some(At::Need(Need::Decision(all[2])))), "the newest first");
    t.leave();
    w.wait(&mut t, 300);
    t.press(&mut w.app.desk, &Press::All(all[0]));
    w.wait(&mut t, 1);
    let rows = t.rows(&w.app.desk);
    let [Row::Just(id)] = rows[..] else { panic!("{rows:?}") };
    assert_eq!((&*t.just(id).unwrap().title, &*t.just(id).unwrap().chose), ("3 need no action", "Done"));
    assert!(w.app.desk.came_in().is_empty());
    w.key(&mut t, Go::TakeBack);
    assert_eq!(w.app.desk.came_in().len(), 3, "all of them again");
}

/// It stood there large with Send, and the number over it said that nothing needs anybody.
#[test]
fn a_letter_with_its_answer_ready_holds_up_nobody() {
    let mut w = World::new();
    let asks = w.put("rule", "Shop", "Merge it?", |_| {});
    let letter = w.put(MAIL, "Grace", "On Tuesday?", |it| (it.replies, it.draft) = (true, "Yes, on Tuesday.".into()));
    let news = w.put("linear", "Ada", "The button says the wrong thing", |it| news(it, "issue 12"));
    let mut t = Through::default();
    w.wait(&mut t, 300);
    let need = |id| Row::At(At::Need(Need::Decision(id)));
    let rows = t.rows(&w.app.desk);
    assert!(rows[0] == need(asks) && rows.len() == 3 && rows.contains(&need(news)), "{rows:?}");
    assert_eq!(w.app.desk.needs(), [Need::Decision(asks)]);
    assert_eq!(t.card(&w.app.desk, At::Need(Need::Decision(letter))).unwrap().who, "Grace");
}

/// "Should be able to just clear all."
#[test]
fn all_that_needs_no_answer_goes_with_one_press_and_comes_back_with_one() {
    let mut w = World::new();
    let asks = w.put("rule", "Shop", "Merge it?", |_| {});
    w.put(MAIL, "The printer", "The paper", |_| {});
    w.put(MAIL, "Shop", "Thanks", |it| it.quiet = true);
    w.put("linear", "Ada", "The button says the wrong thing", |it| news(it, "issue 12"));
    let answer = w.put(MAIL, "Grace", "On Tuesday?", |it| it.draft = "Yes, on Tuesday.".into());
    let mut t = Through::default();
    w.wait(&mut t, 300);
    assert_eq!(t.clears(&w.app.desk).len(), 3);
    t.clear(&mut w.app.desk);
    w.wait(&mut t, 1);
    let open = |w: &World| w.app.desk.inbox(&[]).concat();
    assert_eq!(open(&w), [asks, answer].map(Need::Decision), "what waits for an answer stays");
    let just =
        t.rows(&w.app.desk).into_iter().find_map(|it| if let Row::Just(id) = it { t.just(id) } else { None }).unwrap();
    assert_eq!((&*just.title, just.undo), ("3 things that needed no reply", true));
    t.clear(&mut w.app.desk);
    w.key(&mut t, Go::TakeBack);
    assert_eq!(open(&w).len(), 5, "all of them again, and a second press with nothing to clear changed nothing");
}

#[test]
fn clearing_visible_news_keeps_other_news_and_drafts() {
    let mut w = World::new();
    let visible = w.put("linear", "Ada", "Visible news", |it| news(it, "issue 12"));
    let hidden = w.put("linear", "Bo", "Hidden news", |it| news(it, "issue 13"));
    let draft = w.put(MAIL, "Grace", "On Tuesday?", |it| it.draft = "Yes, on Tuesday.".into());
    let mut t = Through::default();
    w.wait(&mut t, 300);
    let need = |id| At::Need(Need::Decision(id));
    let shown = [need(visible), need(draft)].into_iter().collect();
    assert_eq!(t.clears_in(&w.app.desk, &shown), [visible]);
    t.clear_in(&mut w.app.desk, &shown);
    w.wait(&mut t, 1);
    let open = |w: &World, id| w.app.desk.came_in().iter().any(|it| it.id == id);
    assert!(!open(&w, visible));
    assert!(open(&w, hidden) && open(&w, draft));
    w.key(&mut t, Go::TakeBack);
    assert!([visible, hidden, draft].into_iter().all(|id| open(&w, id)));
}

fn left(w: &World) -> Vec<&str> {
    let all =
        w.app.desk.needs().iter().map(|need| if let Need::Decision(id) = need { *id } else { panic!("{need:?}") });
    all.map(|id| &*w.app.desk.decision(id).unwrap().title).collect()
}

/// Two merges, three looks and a question of a service that offers nothing else.
#[test]
fn what_is_marked_gets_one_answer_that_can_be_taken_back_and_never_a_merge() {
    let mut w = World::new();
    let leave = |it: &mut Decision| it.choices = vec![Way::new("Leave it", Does::Back)];
    for (n, repo) in ["one", "two", "three", "four", "five"].into_iter().enumerate() {
        w.put("github", repo, &format!("{n}"), |it| {
            if n > 1 {
                leave(it)
            }
        });
    }
    w.put("trouble", "six", "5", |it| it.choices = vec![Way::new("Try again", Does::Back)]);
    let mut t = Through::default();
    w.wait(&mut t, 0);
    let all = left(&w).iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
    w.key(&mut t, Go::Mark(false));
    w.key(&mut t, Go::Mark(false));
    assert!(t.marks().is_empty(), "the same key lets go of it");
    w.key(&mut t, Go::Mark(false));
    for _ in 0..5 {
        w.key(&mut t, Go::Down);
    }
    w.key(&mut t, Go::Mark(true));
    assert_eq!((t.marks().len(), left(&w).len()), (6, 6), "up to here, and a mark alone does nothing");
    let offers = |w: &World, t: &Through| -> Vec<(String, String)> {
        t.together(&w.app.desk).into_iter().map(|it| (it.words, it.note)).collect()
    };
    let later = w.app.desk.later().1;
    let want = [("Remove from this list", "5 of 6"), (later, "")];
    assert_eq!(offers(&w, &t), want.map(|(a, b)| (a.to_owned(), b.to_owned())), "no merge, and nothing for one alone");
    t.press(&mut w.app.desk, &Press::Marked(Some("Remove from this list".into())));
    w.wait(&mut t, 300);
    assert_eq!((left(&w), t.marks().len()), (vec!["5"], 1), "who does not offer it stays, and stays marked");
    let rows = t.rows(&w.app.desk);
    let Some(Row::Just(id)) = rows.iter().find(|it| matches!(it, Row::Just(_))) else { panic!("{rows:?}") };
    assert_eq!((&*t.just(*id).unwrap().title, &*t.just(*id).unwrap().chose), ("5 selected", "Removed from this list"));
    w.key(&mut t, Go::TakeBack);
    assert_eq!(left(&w), all, "one key brings all of them back");
    w.key(&mut t, Go::Unmark);
    assert!(t.marks().is_empty());
}

/// Its row comes before its question does. Until that is here nobody says that it is something else.
#[test]
fn what_a_session_waits_for_is_never_said_wrongly_on_the_way() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let (thing, other) = (w.all[0].thread(space, "Pay"), w.all[0].thread(space, "Other"));
    w.rest();
    // It was looked at before, and what is known of it is old by now.
    for it in [thing, other] {
        w.app.desk.go(View::Thing(it));
        w.rest();
    }
    assert_eq!(w.app.desk.waits_for(thing), None);
    let tool = |tool| AskKind::Permission { tool, target: "rm -r old".into(), always: true };
    w.asks_there(thing, tool(Tool::Run), |_| {});
    let mut said = vec![];
    for _ in 0..1000 {
        w.app.act(&mut w.all);
        let more = w.app.step(&mut w.all, 0, &mut w.rng);
        said.extend(w.app.desk.waits_for(thing).map(|it| it.short));
        if !more {
            break;
        }
    }
    said.dedup();
    assert!(matches!(said[..], ["run a command"] | ["", "run a command"]), "{said:?}");
    let it = w.app.desk.waits_for(thing).unwrap();
    assert_eq!((it.text, it.wants), ("Which countries?", "rm -r old"));
    let free = |options: Vec<Choice>| AskKind::Choice { options, many: false, free: true };
    w.asks(other, free(vec![]), |_| {});
    assert_eq!(w.app.desk.waits_for(other).unwrap().short, "a question");
    w.app.desk.answer(other, w.app.desk.questions(other)[0].id, Answer::Words("Spain".into()));
    w.rest();
    w.asks(other, free(vec![Choice { label: "Spain".into(), note: String::new() }]), |ask| {
        ask.window = Some("Till".into())
    });
    assert_eq!(w.app.desk.waits_for(other).unwrap().short, "share a window");
}

/// It was assigned to me, and nobody waits for a yes.
fn news(it: &mut Decision, name: &str) {
    it.why = "PAY-12, assigned to you".into();
    it.url = Some("https://linear.app/acme/issue/PAY-12".into());
    it.same = name.into();
    it.choices = vec![Way::new("Done", Does::Back)];
}

#[test]
fn what_came_in_at_a_service_stands_with_the_mail_the_newest_first_and_needs_nobody() {
    let mut w = World::new();
    w.put(MAIL, "The printer", "The paper", |_| {});
    let id = w.put("linear", "Ada", "The button says the wrong thing", |it| news(it, "issue 12"));
    w.put(MAIL, "The bank", "Your card", |_| {});
    w.rest();
    let titles: Vec<_> = w.app.desk.came_in().iter().map(|it| it.title.clone()).collect();
    assert_eq!(titles, ["Your card", "The button says the wrong thing", "The paper"]);
    assert_eq!(w.inbox(&[]), titles);
    assert!(w.app.desk.needs().is_empty());
    let card = w.card(Need::Decision(id));
    assert!(card.from == "Linear, Ada" && card.made.is_some(), "{}", card.from);
    let words = |all: &[Button]| all.iter().map(|it| it.words.clone()).collect::<Vec<_>>();
    assert_eq!((words(&card.answers), words(&card.quiets)), (vec!["Done".into(), "Send to agent".into()], vec![]));

    // An agent gets it as words in a box. Nothing goes out before the person says so.
    let mut t = Through::default();
    t.turn(&w.app.desk);
    assert_eq!(t.press(&mut w.app.desk, &Press::Give(id)), Then::Goes);
    let new = w.app.desk.tab().and_then(|it| it.front().thing()).unwrap();
    assert_eq!(
        w.app.desk.paper(new).text,
        "> The button says the wrong thing\nFrom Linear: https://linear.app/acme/issue/PAY-12\n"
    );
    w.rest();
    assert!(w.app.desk.thing(new).is_none(), "no session was made");
    assert_eq!(w.app.desk.came_in().len(), 2, "it is done here");
}

#[test]
fn what_two_computers_have_stands_once_and_seen_is_seen_on_both() {
    let mut w = World::new();
    let mut other = Engine::new("Laptop", 8);
    (other.calm, other.part) = (true, 1000);
    w.all.push(other);
    w.app = App::new(2, 1);
    let issue = |it: &mut Decision| {
        news(it, "error 7");
        it.choices.push(Way::new(SOLVED, Does::There));
    };
    let one = w.put("sentry", "shop", "It is null", issue);
    w.all.swap(0, 1);
    let two = w.put("sentry", "shop", "It is null", issue);
    w.put("sentry", "shop", "It is null", |it| news(it, "error 8"));
    w.all.swap(0, 1);
    w.rest();
    assert_ne!(one, two);
    let desk = &w.app.desk;
    assert!(desk.decision(one).is_some() && desk.decision(two).is_some(), "both are here");
    assert_eq!(desk.came_in().len(), 2);
    let shown = desk.came_in().iter().find(|it| it.same == "error 7").unwrap().id;
    w.app.desk.decide(shown, 0);
    w.rest();
    assert_eq!(w.app.desk.came_in().len(), 1);
    let open = |w: &World, id| w.app.desk.decision(id).is_none_or(|it| it.state == Decided::Open);
    assert!(!open(&w, one) && !open(&w, two), "each computer knows, also for a phone that sees only one of them");
    w.app.desk.undo(shown);
    w.rest();
    assert_eq!(w.app.desk.came_in().len(), 2, "and it is back on both");
    // What one presses there goes out at one of them, and at the other it is seen.
    w.app.desk.decide(shown, 1);
    w.rest();
    let chose = |id| match w.app.desk.decision(id).unwrap().state {
        Decided::Chosen { choice, .. } => choice,
        _ => panic!(),
    };
    assert_eq!((chose(shown), chose(if shown == one { two } else { one })), (1, 0));
    w.app.desk.undo(shown);
    w.rest();
    assert_eq!(w.app.desk.came_in().len(), 2);
    // It was seen on one while the other was asleep.
    w.app.desk.decide(one, 0);
    w.rest();
    assert_eq!(w.app.desk.came_in().len(), 1);
}

/// Somebody asks something in Linear, and this is what the person lets Nova do there.
fn asked_in_linear(change: impl FnOnce(&mut Server)) -> (World, Through, DecisionId, ServerId) {
    let mut w = World::new();
    let id = ServerId(w.all[0].id());
    let mut it = Server {
        id,
        rev: 0,
        name: "linear".into(),
        reach: servers::Reach::Address("https://mcp.linear.app/mcp".into()),
        keys: vec![],
        login: Some(servers::Login::Saved),
        on: true,
        not_in: vec![],
        works: servers::Works::Yes,
        tools: vec![],
        mail: Some(true),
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
    change(&mut it);
    w.all[0].write(vec![Fact::Server(it)], vec![]);
    let card = w.put("linear", "Grace", "Can we ship it?", |it| {
        (it.choices, it.replies, it.same) = (vec![Way::new("Done", Does::Back)], true, "said c1".into());
        (it.there, it.url) = (Some((id, "PAY-12".into())), Some("https://linear.app/x/PAY-12".into()));
    });
    let mut t = Through::default();
    w.wait(&mut t, 0);
    (w, t, card, id)
}

/// What goes to the engine now.
fn told(w: &mut World) -> Vec<Act> {
    let act = |out| if let Out::Say { up: Up::Do(it), .. } = out { Some(it.act) } else { None };
    w.app.desk.take().into_iter().filter_map(act).collect()
}

#[test]
fn the_first_answer_at_a_service_asks_once_and_says_who_gets_it() {
    use nova_model::servers::{DoServer, May};
    for (apart, then) in [(false, None), (true, Some(()))] {
        let (mut w, mut t, id, service) = asked_in_linear(|it| it.apart = apart);
        let at = At::Need(Need::Decision(id));
        let words = |t: &Through, w: &World| -> Vec<(String, Press)> {
            t.card(&w.app.desk, at).unwrap().answers.into_iter().map(|it| (it.words, it.does)).collect()
        };
        assert_eq!(words(&t, &w), [("Reply to Grace".into(), Press::Write(id))]);
        t.press(&mut w.app.desk, &Press::Write(id));
        assert_eq!(sends(w.app.desk.decision(id).unwrap()), "Reply to Grace on PAY-12");
        // Brackets of the person are no gap that Nova left.
        assert_eq!(t.written(&mut w.app.desk, "Yes [on Friday]"), Then::Nothing);
        let card = t.card(&w.app.desk, at).unwrap();
        let asks = "Let Nova make the changes you click in Linear? Agents can still only read.";
        assert_eq!((&*card.came, card.quiets.len()), (asks, 0));
        assert_eq!(
            card.shows,
            Shows::Letter { whole: String::new(), answer: Some(("Your reply", "Yes [on Friday]".into())) }
        );
        let yes = "Allow and reply to Grace on PAY-12";
        assert_eq!(words(&t, &w), [(yes.into(), Press::Allow(id, None)), ("Not now".into(), Press::Write(id))]);
        assert_eq!(told(&mut w), [], "nothing goes before the yes");

        // Not now: the words are still there. Nor does it change what Nova may do.
        t.press(&mut w.app.desk, &Press::Write(id));
        assert_eq!((t.writes(), t.words(&w.app.desk, id)), (Some(Writes::Reply(id)), "Yes [on Friday]".into()));
        t.shut();
        assert_eq!(words(&t, &w)[0], ("Reply to Grace on PAY-12".into(), Press::Send(id)));
        t.press(&mut w.app.desk, &Press::Send(id));
        assert_eq!(told(&mut w), []);

        let went = t.press(&mut w.app.desk, &Press::Allow(id, None));
        assert_eq!(went, then.map_or(Then::Nothing, |()| Then::SignIn(service)), "the browser asks where it has to");
        let reply = Act::Control(DoControl::Reply { decision: id, text: "Yes [on Friday]".into() });
        assert_eq!(told(&mut w), [Act::Server(DoServer::May { id: service, may: May::Presses }), reply]);
        assert_eq!(t.at(), apart.then_some(at), "it stays large while the browser asks");
    }
    // Nobody has to answer in the browser.
    let (mut w, mut t, id, service) =
        asked_in_linear(|it| (it.presses, it.apart, it.login) = (true, true, Some(servers::Login::Waiting)));
    assert_eq!(w.card(Need::Decision(id)).answers.len(), 1);
    let mut it = w.app.desk.decision(id).unwrap().clone();
    (it.came, it.draft) = ("Click Allow in your browser, and it's sent.".into(), "Yes [on Friday]".into());
    w.all[0].write(vec![Fact::Decision(it)], vec![]);
    w.wait(&mut t, 0);
    assert_eq!(does(&w.card(Need::Decision(id)).answers), [("Not now", Press::NotNow(service))]);
    t.press(&mut w.app.desk, &Press::NotNow(service));
    assert_eq!(told(&mut w), [Act::Server(DoServer::SignOut { id: service })]);
    // Back again the words can go as they are: nothing in them is a gap that Nova left.
    assert_eq!(does(&w.card(Need::Decision(id)).answers)[0], ("Reply to Grace on PAY-12", Press::Send(id)));
    // Asked once: the next one goes with one press.
    let (mut w, mut t, id, _) = asked_in_linear(|it| it.presses = true);
    t.press(&mut w.app.desk, &Press::Write(id));
    assert_eq!(t.written(&mut w.app.desk, "Yes"), Then::Nothing);
    assert_eq!(told(&mut w), [Act::Control(DoControl::Reply { decision: id, text: "Yes".into() })]);
    // One that was signed out meanwhile asks in the browser.
    let (mut w, mut t, id, service) =
        asked_in_linear(|it| (it.presses, it.login) = (true, Some(servers::Login::Expired)));
    t.press(&mut w.app.desk, &Press::Write(id));
    assert_eq!(t.written(&mut w.app.desk, "Yes"), Then::SignIn(service));
}

/// Where one can press something there, the two most likely stand large and the rest behind the dots.
#[test]
fn what_one_can_press_at_a_service_stands_large_two_at_most() {
    let (mut w, t, _, service) = asked_in_linear(|it| it.presses = true);
    let there = |label: &str| Way::new(label, Does::There);
    let look = || Way::new(LOOKS, Does::Back);
    for (source, same, ways, says) in [
        (
            "linear",
            "issue 1",
            vec![there(START), there(DONE_THERE)],
            "Start, Mark as done | Comment on Linear, Send to agent, Remove from this list",
        ),
        (
            "linear",
            "issue 2",
            vec![there(DONE_THERE)],
            "Mark as done, Send to agent | Comment on Linear, Remove from this list",
        ),
        (
            "notion",
            "said 3",
            vec![there(SETTLED)],
            "Reply to Ada on PAY-12 | Resolve, Send to agent, Remove from this list",
        ),
        (
            "sentry",
            "error 4",
            vec![look(), there(SOLVED), there(QUIET)],
            "Ask an agent to check, Mark as resolved | Mute until it gets worse, Remove from this list",
        ),
        (
            "sentry",
            "error 5",
            vec![there(SOLVED), there(QUIET)],
            "Mark as resolved, Mute until it gets worse | Send to agent, Remove from this list",
        ),
        ("vercel", "deployment 6", vec![look()], "Ask an agent to check, Done | "),
    ] {
        let id = w.put(source, "Ada", "Never charge twice", |it| {
            (it.same, it.there, it.replies) =
                (same.into(), Some((service, "PAY-12".into())), ["linear", "notion"].contains(&source));
            it.choices = [vec![Way::new("Done", Does::Back)], ways].concat();
        });
        w.rest();
        let card = t.card(&w.app.desk, At::Need(Need::Decision(id))).unwrap();
        let words = |all: &[Button]| all.iter().map(|it| it.words.clone()).collect::<Vec<_>>().join(", ");
        assert_eq!(format!("{} | {}", words(&card.answers), words(&card.quiets)), says, "{source}");
        assert!(card.answers[0].main && !card.answers.iter().skip(1).any(|it| it.main));
    }
}

#[test]
fn a_press_at_a_service_asks_once_and_says_what_is_so_with_undo() {
    for (label, yes, so, goes) in [
        (START, "Allow and start it", "PAY-12 is in progress", Then::Goes),
        (DONE_THERE, "Allow and mark it as done", "PAY-12 is done", Then::Nothing),
        (SOLVED, "Allow and mark it as resolved", "PAY-12 is resolved", Then::Nothing),
        (QUIET, "Allow and mute it until it gets worse", "PAY-12 is muted until it gets worse", Then::Nothing),
        (SETTLED, "Allow and resolve it", "Resolved", Then::Nothing),
    ] {
        let (mut w, mut t, _, service) = asked_in_linear(|_| {});
        let id = w.put("linear", "Ada", "Never charge twice", |it| {
            news(it, "issue 12");
            (it.there, it.replies) = (Some((service, "PAY-12".into())), true);
            it.choices.push(Way::new(label, Does::There));
        });
        w.wait(&mut t, 0);
        told(&mut w);
        let at = At::Need(Need::Decision(id));
        let press = Press::Decide(id, 1);
        for _ in 0..2 {
            assert_eq!(t.press(&mut w.app.desk, &press), Then::Nothing);
            let card = t.card(&w.app.desk, at).unwrap();
            assert_eq!(does(&card.answers), [(yes, Press::Allow(id, Some(1))), ("Not now", Press::Shut)]);
            assert_eq!(card.came, "Let Nova make the changes you click in Linear? Agents can still only read.");
            t.press(&mut w.app.desk, &Press::Shut);
            assert_eq!((t.writes(), told(&mut w)), (None, vec![]), "not now, and there is nothing to write");
        }
        t.press(&mut w.app.desk, &press);
        let start = w.app.desk.decision(id).unwrap().press(1).unwrap();
        assert_eq!(t.press(&mut w.app.desk, &Press::Allow(id, Some(1))), goes);
        let may = Act::Server(servers::DoServer::May { id: service, may: servers::May::Presses });
        assert_eq!(told(&mut w)[..2], [may, start.clone()]);
        let Some(Row::Just(just)) = t.rows(&w.app.desk).into_iter().find(|it| matches!(it, Row::Just(_))) else {
            panic!()
        };
        let it = t.just(just).unwrap();
        assert_eq!((&*it.chose, it.undo, &*w.app.desk.decided(id)), (so, true, so));
        if label == START {
            let new = w.app.desk.tab().and_then(|it| it.front().thing()).unwrap();
            assert!(
                w.app.desk.paper(new).text.starts_with("> Never charge twice\nFrom Linear: https://"),
                "one begins with it"
            );
        }
        t.undo(&mut w.app.desk, just);
        assert_eq!(told(&mut w), [Act::Undo { decision: id }]);
    }
    // Where one has to sign in first it stays large, and goes by itself after that.
    let (mut w, mut t, _, service) = asked_in_linear(|it| (it.presses, it.apart) = (true, true));
    let id = w.put("linear", "Ada", "Never charge twice", |it| {
        news(it, "issue 12");
        it.there = Some((service, "PAY-12".into()));
        it.choices.push(Way::new(START, Does::There));
    });
    w.wait(&mut t, 0);
    told(&mut w);
    t.toggle(At::Need(Need::Decision(id)));
    let start = w.app.desk.decision(id).unwrap().press(1).unwrap();
    assert_eq!(t.press(&mut w.app.desk, &Press::Decide(id, 1)), Then::SignIn(service));
    assert_eq!(told(&mut w), [start]);
    assert_eq!(
        (t.at(), t.rows(&w.app.desk).iter().any(|it| matches!(it, Row::Just(_)))),
        (Some(At::Need(Need::Decision(id))), false)
    );
}

/// Somebody starts it in Linear while the person reads "Start", or while they are asked whether Nova may.
#[test]
fn a_button_that_is_not_there_any_more_does_nothing_in_the_place_of_the_next_one() {
    let (mut w, mut t, _, service) = asked_in_linear(|_| {});
    let ways = |all: &[&str]| {
        all.iter().map(|it| Way::new(it, if *it == "Done" { Does::Back } else { Does::There })).collect::<Vec<_>>()
    };
    let id = w.put("linear", "Ada", "Never charge twice", |it| {
        news(it, "issue 12");
        it.there = Some((service, "PAY-12".into()));
        it.choices = ways(&["Done", START, DONE_THERE]);
    });
    w.wait(&mut t, 0);
    let at = At::Need(Need::Decision(id));
    let start = t.card(&w.app.desk, at).unwrap().answers.into_iter().find(|it| it.words == START).unwrap();
    // The browser of the person is asked for nothing yet, and the question is about Start.
    t.press_on(&mut w.app.desk, &start);
    assert_eq!(t.card(&w.app.desk, at).unwrap().answers[0].does, Press::Allow(id, Some(1)));
    let now = Decision { choices: ways(&["Done", DONE_THERE]), ..w.app.desk.decision(id).unwrap().clone() };
    w.all[0].write(vec![Fact::Decision(now)], vec![]);
    w.wait(&mut t, 0);
    assert_eq!(t.writes(), None, "it asks about nothing else instead");
    told(&mut w);
    t.press_on(&mut w.app.desk, &start);
    assert_eq!((t.writes(), told(&mut w)), (None, vec![]));
}

#[test]
fn a_card_of_a_service_offers_only_what_goes_there() {
    let (mut w, t, id, service) = asked_in_linear(|_| {});
    let at = |id| At::Need(Need::Decision(id));
    let all = |w: &World, id| {
        let card = t.card(&w.app.desk, at(id)).unwrap();
        let words = |all: &[Button]| all.iter().map(|it| it.words.clone()).collect::<Vec<_>>().join(", ");
        format!("{} | {}", words(&card.answers), words(&card.quiets))
    };
    assert_eq!(all(&w, id), "Reply to Grace | Send to agent, Remove from this list");
    let long = "The plan for the launch in spring";
    let mut more = |same: &str, from: &str, there: Option<&str>| {
        let there = there.map(|it| (service, it.to_owned()));
        let id = w.put("linear", from, "Never charge twice", |it| {
            (it.replies, it.same, it.there, it.whole) =
                (there.is_some(), same.into(), there, "Never charge twice".into());
            (it.choices, it.url) = (vec![Way::new("Done", Does::Back)], Some("https://linear.app/x".into()));
        });
        w.rest();
        id
    };
    let ids =
        [more("issue 12", "Ada", Some("PAY-12")), more("said 2", "Ada", None), more("said 3", "Linear", Some(long))];
    assert_eq!(all(&w, ids[0]), "Done, Send to agent | Comment on Linear");
    assert_eq!(all(&w, ids[1]), "Done, Send to agent | ");
    assert_eq!(all(&w, ids[2]), "Reply | Send to agent, Remove from this list", "nobody knows who asked");
    let button = |id| sends(w.app.desk.decision(id).unwrap());
    assert_eq!(ids.map(button), ["Comment on PAY-12", "Send", "Reply"]);
    let card = |w: &World, id| t.card(&w.app.desk, at(id)).unwrap();
    assert_eq!(card(&w, ids[0]).shows, Shows::Nothing, "it stands in the title already");
    // A long one is read as a letter, and nothing stands there twice.
    let whole = "Can we ship it?\n\nSupport waits for that.";
    let long = w.put("linear", "Grace", "Can we ship it? Support waits for that.", |it| {
        (it.same, it.whole, it.why) = ("said 4".into(), whole.into(), "On PAY-12 The button".into());
    });
    w.rest();
    let it = card(&w, long);
    assert_eq!(
        (&*it.title, &*it.reason, &*it.what),
        ("PAY-12 The button", "", "Can we ship it? Support waits for that.")
    );
    assert_eq!(it.shows, Shows::Letter { whole: whole.into(), answer: None });
}

/// The host has not answered yet. The card already shows where the agent went and one can take it back.
#[test]
fn choosing_a_project_puts_the_card_away_at_once_with_undo() {
    let mut w = World::new();
    let id = w.put("vercel", "shop", "Deployment failed", |it| {
        news(it, "deployment 17");
        it.choices.push(Way::new(LOOKS, Does::Which));
    });
    let mut t = Through::default();
    w.wait(&mut t, 0);
    told(&mut w);
    let workspace = WorkspaceId::new();
    t.press(&mut w.app.desk, &Press::LookIn(id, workspace));
    assert_eq!(told(&mut w), [Act::Control(DoControl::LookIn { decision: id, workspace })]);
    let Some(Row::Just(just)) = t.rows(&w.app.desk).into_iter().find(|it| matches!(it, Row::Just(_))) else { panic!() };
    assert!(t.just(just).unwrap().undo && w.app.desk.decision(id).unwrap().can_undo());
    t.undo(&mut w.app.desk, just);
    assert_eq!(told(&mut w), [Act::Undo { decision: id }]);
}

/// How much this program has worked: on a Mac the instructions it took, which are as many on a busy computer. Elsewhere it is
/// the time in us.
fn worked() -> u128 {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
        }
        // `rusage_info_v4`: its id, and 35 numbers.
        let mut all = [0u64; 37];
        // SAFETY: flavor 4 writes 296 bytes, which is how large this is.
        let done = unsafe { proc_pid_rusage(std::process::id() as i32, 4, all.as_mut_ptr()) };
        assert!(done == 0 && all[31] > 0, "the system does not count: {all:?}");
        u128::from(all[31])
    }
    #[cfg(not(target_os = "macos"))]
    {
        static BEGAN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        BEGAN.get_or_init(std::time::Instant::now).elapsed().as_micros()
    }
}

/// A settled window still calls take on every turn of the event loop.
#[test]
#[ignore = "release measurements"]
fn keeping_open_questions_costs_at_most_twice_as_much_per_question() {
    let cost = |count| {
        let mut d = Desk::open([], 1, [1; 16]);
        d.link("here");
        d.hear(
            "here",
            Down::Welcome {
                protocol: PROTOCOL,
                host: Host {
                    id: HostId::new(),
                    name: "Shop".into(),
                    system: "macos".into(),
                    laptop: false,
                    made: None,
                    version: "1".into(),
                },
                start: StartId::new(),
                nova: ThingId::new(),
            },
        );
        let space = WorkspaceId::new();
        let mut project = Workspace::new(space, "Shop".into(), None, 1);
        project.rev = 1;
        let mut rows = vec![Fact::Workspace(project)];
        let mut ids = vec![];
        for i in 0..count {
            let mut t = Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, format!("Question {i}"), 1);
            t.rev = 1;
            t.mark = Mark::Asks;
            ids.push(t.id);
            rows.push(Fact::Thing(t));
        }
        d.hear("here", Down::Rows { rev: 1, rows, anew: true });
        drop(d.take());
        for &thing in &ids {
            d.hear("here", Down::Items { thing, rev: 1, items: vec![], older: Some(false), anew: true });
        }
        drop(d.take());
        assert_eq!(d.needs().len(), count);
        assert!(ids.iter().all(|&id| d.around(id).loaded));
        let mut samples = [0; 9];
        for work in &mut samples {
            let start = worked();
            for _ in 0..10 {
                assert!(
                    !d.take().iter().any(|out| matches!(out, Out::Say { up: Up::Open { .. } | Up::Close { .. }, .. }))
                );
            }
            *work = worked() - start;
        }
        samples.sort_unstable();
        println!("{count} questions, ten updates: {samples:?}");
        samples[4]
    };
    let (small, big) = (cost(250), cost(1_000));
    assert!(big <= small * 8, "{small} to {big}");
}

/// A letter stands as a card. When it is a question of somebody whom the person knows, it stands with what needs them.
#[test]
fn a_letter_that_asks_the_person_stands_with_what_needs_them_and_the_others_are_news() {
    let mut w = World::new();
    let merge = w.put("github", "shop", "Merge \"Search fix\"?", |_| {});
    let friend = w.put(MAIL, "Bo", "Friday", |it| it.quiet = true);
    let shop = w.put(MAIL, "The shop", "Your order", |_| {});
    w.rest();
    let talk = |id, card, waits| brain::Talk { id, card: Some(card), waits, ..Default::default() };
    w.app.desk.hear(&road(0), Down::Waits(vec![talk(1, friend, true)]));
    let mut t = Through::default();
    t.turn(&w.app.desk);
    let news = |w: &World, id| w.app.desk.is_news(Need::Decision(id));
    assert_eq!([merge, friend, shop].map(|id| news(&w, id)), [false, false, true]);
    let rows = t.rows(&w.app.desk);
    let of = |id| Row::At(At::Need(Need::Decision(id)));
    assert_eq!(rows, [of(merge), of(friend), of(shop)]);
    t.needs_only = true;
    assert_eq!(t.rows(&w.app.desk), [of(merge), of(friend)]);
    assert_eq!(w.app.desk.needs_me(), 2, "the card and its talk are one");
    // In a list of talks the plain letter stands as one, and not here as well.
    t.needs_only = false;
    t.hides = std::rc::Rc::new([shop].into());
    assert_eq!((t.rows(&w.app.desk), t.clears(&w.app.desk)), (vec![of(merge), of(friend)], vec![]));
    // Put away or answered it waits no more, before anybody says so.
    w.app.desk.put_need_off(Need::Decision(friend), Some(w.app.desk.now() + 60_000));
    assert_eq!((w.app.desk.needs_me(), w.app.desk.is_news(Need::Decision(friend))), (1, true));
}

/// An agent asks for old sessions. A yes in the Inbox answers nothing yet: the list opens, and the question stands until some came.
#[test]
fn a_yes_to_old_sessions_opens_the_list_first() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let thread = w.all[0].thread(space, "Orders");
    let options = ["Choose sessions", "Not now"].map(|it| Choice { label: it.into(), note: String::new() }).into();
    let kind = AskKind::Choice { options, many: false, free: false };
    let ask = w.asks(thread, kind, |it| (it.why, it.wants) = ("checkout".into(), nova_model::Wants::Sessions));
    let mut t = Through::default();
    let answer = |n| Press::Answer(thread, ask, Answer::Picked(vec![n]));
    assert_eq!(t.press(&mut w.app.desk, &answer(0)), Then::Sessions(thread, ask));
    w.rest();
    assert!(w.app.desk.questions(thread)[0].open, "nobody answered it");
    assert_eq!(t.press(&mut w.app.desk, &answer(1)), Then::Nothing);
    assert_eq!(t.justs().count(), 1, "that one is an answer");
}

/// The message has that button already, so the one of its card goes, also that of a card from an older Nova.
#[test]
fn what_sends_a_message_again_is_known_by_what_it_does_and_not_by_its_words() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let thread = w.all[0].thread(space, "Till");
    for words in ["Try again", "Retry", "Resume", "Go on", "Send it again"] {
        let ways = [(words, Does::Back), ("Start fresh", Does::Final), ("Leave it", Does::Back)];
        let id = w.put("trouble", "Till", "The agent couldn't continue", |it| {
            it.about = Some((thread, None));
            it.choices = ways.map(|(label, does)| Way::new(label, does)).into();
        });
        w.rest();
        let card = w.app.desk.card(Need::Decision(id), None).unwrap();
        let sends: Vec<_> = card.answers.iter().map(|it| w.app.desk.sends_again(it)).collect();
        assert_eq!(sends, [true, false], "{words}");
    }
    let id = w.put("trouble", "Till", "Plan limit reached", |it| {
        it.about = Some((thread, None));
        it.choices = vec![Way::new("Go on then", Does::Back), Way::new("Leave it", Does::Back)];
    });
    w.rest();
    let card = w.app.desk.card(Need::Decision(id), None).unwrap();
    assert!(card.answers.iter().all(|it| !w.app.desk.sends_again(it)), "that one waits for the hour");
}
