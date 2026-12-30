//! Several sign-ins at one agent, as the window has them: seen only when there are several, changed by a press and by nothing else.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::Fact as Says;
use nova_model::{
    health::{Span, Used},
    *,
};
use world::*;

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
}

fn account(id: &str, name: &str, signed_in: bool) -> Account {
    Account {
        id: id.into(),
        name: name.into(),
        signed_in: Some(signed_in),
        sign_in: format!("in {id}"),
        sign_out: format!("out {id}"),
    }
}

fn info(all: Vec<Account>, uses: &str) -> AgentInfo {
    AgentInfo {
        name: "claude".into(),
        label: "Claude Code".into(),
        version: Some("1.0.0".into()),
        signed_in: Some(true),
        models: vec![],
        can: Can::default(),
        says_who: true,
        sign_in: String::new(),
        accounts: (!all.is_empty()).then(|| Accounts {
            all,
            uses: uses.into(),
            next: account("9", "Account 9", false),
        }),
        ..AgentInfo::default()
    }
}

fn used(key: &str, percent: u8, now: Ms) -> Used {
    let span = Span { minutes: Some(300), model: String::new(), percent, until: Some(now + 7_200_000) };
    Used { agent: key.into(), at: now, spans: vec![span], plan: "max".into(), ..Used::default() }
}

impl World {
    fn new(info: AgentInfo) -> Self {
        let mut engine = Engine::new("PC", 7);
        (engine.calm, engine.part, engine.agents) = (true, 1000, vec![info]);
        let mut w = Self { app: App::new(1, 1), all: vec![engine], rng: Rng(1) };
        w.rest();
        w
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    fn rows(&self) -> Vec<(String, bool, String)> {
        self.app.desk.account_rows(0, "claude").into_iter().map(|it| (it.is.name, it.uses, it.about)).collect()
    }

    /// The names that stand at the foot, with what they say.
    fn foot(&self) -> Vec<String> {
        self.app.desk.numbers(None).into_iter().filter(|it| it.fact == Says::Plans).map(|it| it.heard).collect()
    }
}

#[test]
fn remote_model_a_disconnected_computer_cannot_promise_a_change_of_account() {
    let mut w = World::new(info(vec![account("", "Account 1", true), account("2", "Account 2", true)], "2"));
    w.app.cut(&mut w.all, 0);
    let d = &mut w.app.desk;
    assert_eq!(d.computer_at(&road(0)).unwrap().reach, nova_desk::Reach::Away);
    d.do_account(0, DoAccount::Use { agent: "claude".into(), account: "".into() });
    assert_eq!(d.account_in_use(0, "claude"), Some("Account 2"));
}

#[test]
fn with_one_account_nothing_says_that_there_could_be_more() {
    let mut w = World::new(info(vec![account("", "Account 1", true)], ""));
    let now = w.app.desk.now();
    w.app.desk.hear(&road(0), Down::Plans(vec![used("claude", 34, now)]));
    let space = w.all[0].space("shop");
    let thing = w.all[0].thread(space, "Pay");
    w.all[0].change(thing, |t| t.limit = Some(AtLimit { until: None }));
    w.rest();
    let d = &w.app.desk;
    assert_eq!((d.account_in_use(0, "claude"), d.account_of(thing), d.switches_at(thing)), (None, None, None));
    assert_eq!((d.plans()[0].account.clone(), &d.seats().plans[0].switches), (None, &None));
    // An engine from before says nothing of it, so nothing is offered.
    let w = World::new(info(vec![], ""));
    assert!(w.app.desk.accounts(0, "claude").is_none() && w.app.desk.account_rows(0, "claude").is_empty());
}

#[test]
fn each_account_says_what_is_left_of_it_and_the_foot_only_the_one_in_use() {
    let mut w =
        World::new(info(vec![account("", "Home", true), account("2", "Work", true), account("3", "Old", false)], ""));
    let now = w.app.desk.now();
    w.app.desk.hear(&road(0), Down::Plans(vec![used("claude", 91, now), used("claude@2", 4, now)]));
    let row = |name: &str, uses, about: &str| (name.to_owned(), uses, about.to_owned());
    let plan = "Max";
    assert_eq!(
        w.rows(),
        [
            row("Home", true, &format!("{plan}, 5 h 91%")),
            row("Work", false, &format!("{plan}, 5 h 4%")),
            row("Old", false, "not signed in")
        ]
    );
    let lines = |w: &World| {
        let all = w.app.desk.seats().plans;
        all.into_iter().map(|it| (it.name, it.about, it.switches.is_some())).collect::<Vec<_>>()
    };
    let line = |about: &str, switches| ("Claude Code".to_owned(), about.to_owned(), switches);
    assert_eq!(lines(&w), [line("Home, Max", true), line("Work, Max", false)]);
    assert_eq!(w.foot(), ["Claude Code, 91% of 5 hours used"]);

    w.app.desk.take();
    w.app.desk.do_account(0, DoAccount::Use { agent: "claude".into(), account: "2".into() });
    assert_eq!(lines(&w), [line("Home, Max", false), line("Work, Max", true)]);
    // At once, before its computer said anything.
    assert_eq!(
        (w.app.desk.account_in_use(0, "claude"), w.rows()[1].1, w.foot()),
        (Some("Work"), true, vec!["Claude Code, 4% of 5 hours used".to_owned()])
    );
    // Nothing is known of this one yet, and nobody is signed in to it. It has no card (the owner, 27 December: such rows are
    // horrible) and is one press away from it.
    w.app.desk.do_account(0, DoAccount::Use { agent: "claude".into(), account: "3".into() });
    assert_eq!(lines(&w), [line("Home, Max", false), line("Work, Max", false)]);
    assert_eq!(w.app.desk.seats().joins, [], "its command can be typed only at that computer");
}

#[test]
fn a_session_says_its_account_and_at_its_limit_another_one_can_be_chosen() {
    let mut w = World::new(info(vec![account("", "Home", true), account("2", "Work", true)], ""));
    let space = w.all[0].space("shop");
    let thing = w.all[0].thread(space, "Pay");
    w.all[0].change(thing, |t| {
        t.kind = Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: None, effort: None }) };
        t.account = Some("claude@2".into());
    });
    w.rest();
    assert_eq!((w.app.desk.account_of(thing), w.app.desk.switches_at(thing)), (Some("Work"), None));
    w.all[0].change(thing, |t| (t.mark, t.limit) = (Mark::Stopped, Some(AtLimit { until: None })));
    w.rest();
    assert_eq!(w.app.desk.switches_at(thing), Some((0, "claude".into())));
}

#[test]
fn a_name_shows_at_once_and_one_that_is_removed_is_gone() {
    let mut w = World::new(info(vec![account("", "Home", true), account("2", "Work", false)], ""));
    let agent = || "claude".to_owned();
    w.app.desk.do_account(0, DoAccount::Name { agent: agent(), account: String::new(), name: "  Mine ".into() });
    w.app.desk.do_account(0, DoAccount::Name { agent: agent(), account: "2".into(), name: "  ".into() });
    assert_eq!(w.rows().into_iter().map(|it| it.0).collect::<Vec<_>>(), ["Mine", "Work"]);
    w.app.desk.do_account(0, DoAccount::New { agent: agent(), account: "9".into() });
    w.app.desk.do_account(0, DoAccount::New { agent: agent(), account: "9".into() });
    assert_eq!(w.rows().len(), 3, "pressed twice it is one");
    w.app.desk.do_account(0, DoAccount::Remove { agent: agent(), account: "2".into() });
    assert_eq!(w.rows().into_iter().map(|it| it.0).collect::<Vec<_>>(), ["Mine", "Account 9"]);
}

/// Of the third reader. The other sign-in is in use from the press on, and the list is still that of the one before.
#[test]
fn reader3_a_list_of_the_sign_in_before_says_nothing_about_my_model() {
    let model = |id: &str, label: &str| ModelInfo {
        id: id.into(),
        label: label.into(),
        efforts: vec![],
        usual: None,
        is: None,
    };
    let lists = |uses: &str| {
        let both = vec![account("", "Work", true), account("2", "Home", true)];
        // Only the first one has Opus.
        let all = [model("opus", "Opus 5.6"), model("sonnet", "Sonnet 5.6")];
        let models = all[usize::from(uses == "2")..].to_vec();
        AgentInfo { models, listed: Listed::Program, ..info(both, uses) }
    };
    let uses = |account: &str| DoAccount::Use { agent: "claude".into(), account: account.into() };
    let mut w = World::new(lists(""));
    w.app.desk.begin_with(0, "claude");
    let new = w.app.desk.new_tab(nova_desk::Strip::Agent);
    assert_eq!(w.app.desk.wrong(new).map(|it| it.says), None);
    w.all[0].agents = vec![lists("2")];
    w.app.desk.do_account(0, uses("2"));
    w.rest();
    assert!(w.app.desk.wrong(new).is_some(), "that is so with this one");
    w.all[0].agents = vec![lists("")];
    w.app.desk.do_account(0, uses(""));
    let used = w.app.desk.accounts(0, "claude").unwrap().uses.clone();
    assert_eq!((&*used, w.app.desk.wrong(new).map(|it| it.says)), ("", None), "before its own list is here");
}
