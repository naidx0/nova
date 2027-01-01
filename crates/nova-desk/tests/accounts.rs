//! Several sign-ins at one agent, as the window has them: seen only when there are several, changed by a press and by nothing else.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::{Fact as Says, Out};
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
            row("Home", true, &format!("{plan}, 9% left")),
            row("Work", false, &format!("{plan}, 96% left")),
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

/// Of an agent with one sign-in, before anything is taken away from who works with it.
#[test]
fn whoever_works_with_the_only_account_there_holds_it() {
    let mut w = World::new(info(vec![], ""));
    let space = w.all[0].space("shop");
    let (thing, other) = (w.all[0].thread(space, "Pay"), w.all[0].thread(space, "Cart"));
    let who = |agent: &str| Some(Pick { agent: agent.into(), model: None, effort: None });
    let works = Mark::Working { work: Work::Think };
    let is = |w: &mut World, change: &dyn Fn(&mut Thing)| {
        w.all[0].change(thing, |t| change(t));
        w.rest();
        w.app.desk.is_at_work(0, "claude")
    };
    let clean =
        |t: &mut Thing| (t.mark, t.at_it, t.answers, t.background, t.from) = (Mark::Seen, None, None, None, None);
    assert!(!is(&mut w, &|t| clean(t)));
    assert!(is(&mut w, &|t| (t.mark, t.at_it) = (works, who("claude"))));
    assert!(is(&mut w, &|t| t.from = Some(other)), "a helper");
    assert!(is(&mut w, &|t| t.mark = Mark::Asks), "it waits for the person in the middle");
    // Another one works, and this one is only who comes next.
    assert!(!is(&mut w, &|t| (t.mark, t.at_it, t.kind) = (works, who("codex"), Kind::Thread { pick: who("claude") })));
    let left = || Some(Background { count: 1, names: vec![], serves: true });
    assert!(is(&mut w, &|t| {
        clean(t);
        (t.answers, t.background) = (who("claude"), left());
    }));
    assert!(!is(&mut w, &|t| t.answers = who("codex")), "what another one left behind");
    assert!(!is(&mut w, &|t| clean(t)));
    let goal = |is| {
        let (words, command, files, numbers) = Default::default();
        Some(Goal { words, is, command, files, aim: None, turns: 5, share: 50, turn: 1, numbers, since: None })
    };
    assert!(is(&mut w, &|t| (t.kind, t.goal) = (Kind::Thread { pick: who("claude") }, goal(Stage::Works))));
    assert!(!is(&mut w, &|t| t.goal = goal(Stage::Done)));
}

/// One that works with the plans of others is signed out of one at a time, and the others work on.
#[test]
fn whoever_works_with_one_of_several_plans_holds_that_one() {
    let mut w = World::new(AgentInfo { name: "omp".into(), ..info(vec![], "") });
    let space = w.all[0].space("shop");
    let thing = w.all[0].thread(space, "Pay");
    let mut holds = |mark: Mark, model: Option<&str>| {
        let who = Pick { agent: "omp".into(), model: model.map(Into::into), effort: None };
        w.all[0].change(thing, |t| (t.mark, t.at_it) = (mark.clone(), Some(who.clone())));
        w.rest();
        ["openai-codex", "anthropic"].map(|plan| w.app.desk.plan_at_work(0, "omp", plan))
    };
    let works = || Mark::Working { work: Work::Think };
    assert_eq!(holds(works(), Some("openai-codex/gpt-6.2-sol")), [true, false]);
    assert_eq!(holds(works(), Some("anthropic/claude-opus-5-6")), [false, true]);
    assert_eq!(holds(works(), None), [true, true], "nobody can tell which one");
    assert_eq!(holds(Mark::Seen, Some("openai-codex/gpt-6.2-sol")), [false, false]);
}

/// The row said "signed in" again, by an answer from before: the change took that for the new account.
#[test]
fn an_answer_from_before_the_sign_out_does_not_say_that_the_old_account_is_in() {
    let mut w = World::new(info(vec![], ""));
    let d = &mut w.app.desk;
    d.take();
    let asks = |d: &mut nova_desk::Desk| {
        let all = d.take().into_iter();
        let get = |it| if let Out::Say { up: Up::Get { id, get: Get::Agents }, .. } = it { Some(id) } else { None };
        all.filter_map(get).collect::<Vec<_>>()
    };
    d.look_again();
    let before = asks(d)[0];
    d.signs_out(0, "claude").unwrap();
    let is = |d: &nova_desk::Desk| d.agents_at(0).unwrap()[0].signed_in;
    assert_eq!(is(d), None);
    d.hear(&road(0), Down::Got { id: before, got: Ok(Got::Agents(vec![info(vec![], "")])) });
    assert_eq!(is(d), None, "that was asked before");
    assert_eq!(asks(d).len(), 1, "it is asked anew, or nothing would ever say it");
}

/// The engine answers as soon as the first agent spoke, and is asked again for the others, but not for good. On a slow computer
/// each new account began that anew, all of them counted as one, and after four nobody asked for the others any more.
#[test]
fn after_many_changes_of_accounts_the_agents_that_speak_later_are_still_asked_for() {
    for looks in [false, true] {
        let mut w = World::new(info(vec![account("", "Home", true)], ""));
        let d = &mut w.app.desk;
        let asks = |d: &mut nova_desk::Desk| {
            let all = d.take().into_iter();
            let get = |it| if let Out::Say { up: Up::Get { id, get: Get::Agents }, .. } = it { Some(id) } else { None };
            all.filter_map(get).last()
        };
        // One that has not spoken yet does not say whether somebody is signed in.
        let codex = |version: &str| AgentInfo {
            name: "codex".into(),
            label: "Codex".into(),
            version: Some(version.into()),
            signed_in: (!version.is_empty()).then_some(true),
            ..info(vec![], "")
        };
        let says = |d: &mut nova_desk::Desk, id, codex| {
            let all = vec![info(vec![account("", "Home", true)], ""), codex];
            d.hear(&road(0), Down::Got { id, got: Ok(Got::Agents(all)) });
        };
        for n in 0..8 {
            if looks {
                d.look_again();
            } else {
                d.do_account(
                    0,
                    DoAccount::Name { agent: "claude".into(), account: "".into(), name: format!("Home {n}") },
                );
            }
            let id = asks(d).unwrap();
            says(d, id, codex(""));
        }
        let id = asks(d).expect("Codex has not spoken yet");
        says(d, id, codex("1.0.0"));
        assert_eq!(d.agents_at(0).unwrap()[1].version.as_deref(), Some("1.0.0"));
        assert_eq!(asks(d), None, "all have spoken");
    }
}

/// The engine of a computer can be older than this window. What it does not know it did not do.
#[test]
fn an_engine_that_does_not_know_a_sign_out_says_no_and_the_account_is_as_it_was() {
    let mut w = World::new(info(vec![], ""));
    let id = w.app.desk.signs_out(0, "claude").unwrap();
    let words = "The Nova that does the work is too old for this. Update Nova on that computer.";
    let no = No { code: NoCode::Invalid, words: words.into() };
    w.app.desk.hear(&road(0), Down::Done { id, outcome: Outcome::No(no) });
    assert_eq!(w.app.desk.signed_out(), [(id, Err(words.to_owned()))]);
    assert!(w.app.desk.signed_out().is_empty(), "once");
    w.rest();
    assert_eq!(w.app.desk.agents_at(0).unwrap()[0].signed_in, Some(true));
    // One that is away is not asked at all.
    w.app.cut(&mut w.all, 0);
    assert_eq!(w.app.desk.signs_out(0, "claude"), None);
}

/// Of Devin and Antigravity a check opens a talk, and what that said stands in the list. The row said "on this computer" for
/// good, without a way to sign out. On a slow computer the next check began before the list came, which was too old then.
#[test]
fn what_a_check_heard_in_a_talk_comes_into_the_list_before_the_next_check() {
    use nova_model::health::{Health, Is, Part};
    let devin = |signed_in| AgentInfo { name: "devin".into(), signed_in, says_who: false, ..info(vec![], "") };
    let part = || Part::Agent("devin".into());
    let mut w = World::new(devin(None));
    let d = &mut w.app.desk;
    let gets = |d: &mut nova_desk::Desk| {
        let all = d.take().into_iter();
        let get = |it| if let Out::Say { up: Up::Get { id, get }, .. } = it { Some((id, get)) } else { None };
        all.filter_map(get).filter(|it| matches!(it.1, Get::Agents | Get::Check(_))).collect::<Vec<_>>()
    };
    gets(d);
    d.check(0, part());
    let check = gets(d)[0].0;
    let (words, version) = (String::new(), "1.0.0".into());
    let came = Health { part: part(), is: Is::Good, words, version, took_ms: 1, breaks: vec![] };
    d.hear(&road(0), Down::Got { id: check, got: Ok(Got::Checked(came)) });
    let list = gets(d);
    assert!(matches!(list[..], [(_, Get::Agents)]), "{list:?}");
    d.check(0, part());
    assert_eq!(gets(d), [], "its answer is still to come");
    d.hear(&road(0), Down::Got { id: list[0].0, got: Ok(Got::Agents(vec![devin(Some(true))])) });
    assert_eq!(d.agents_at(0).unwrap()[0].signed_in, Some(true));
    d.check(0, part());
    assert_eq!(gets(d).len(), 1);
}

/// A check is only about the account in use. Whoever looked at an agent while its others were asked never heard of them.
#[test]
fn what_the_other_accounts_say_counts_also_when_a_check_began_meanwhile() {
    let two = |second| info(vec![account("", "Home", true), account("2", "Work", second)], "");
    let mut w = World::new(two(true));
    let d = &mut w.app.desk;
    let gets = |d: &mut nova_desk::Desk| {
        let all = d.take().into_iter();
        let get = |it| if let Out::Say { up: Up::Get { id, get }, .. } = it { Some((id, get)) } else { None };
        all.filter_map(get).filter(|it| matches!(it.1, Get::Agents | Get::Check(_))).collect::<Vec<_>>()
    };
    gets(d);
    d.look_again();
    let list = gets(d);
    assert!(matches!(list[..], [(_, Get::Agents)]), "{list:?}");
    d.check(0, nova_model::health::Part::Agent("claude".into()));
    assert_eq!(gets(d).len(), 1, "the check is on its way");
    d.hear(&road(0), Down::Got { id: list[0].0, got: Ok(Got::Agents(vec![two(false)])) });
    let is = d.accounts(0, "claude").unwrap().get("2").unwrap().signed_in;
    assert_eq!(is, Some(false), "somebody signed out of it");
}

/// Each time that something of it was another one has a line, in order, with all that its engine wrote down. The name of an
/// account is that of now, and where there is only one nobody says it.
#[test]
fn the_page_of_a_helper_says_how_it_ran_each_time() {
    let mut w = World::new(info(vec![account("", "Home", true), account("2", "Work", true)], ""));
    let space = w.all[0].space("shop");
    let thing = w.all[0].thread(space, "Pay");
    let at = w.app.desk.now();
    let pick = |model: &str, effort: Option<&str>| Pick {
        agent: "claude".into(),
        model: Some(model.into()),
        effort: effort.map(Into::into),
    };
    let first = Ran {
        at,
        host: w.all[0].me.clone(),
        pick: pick("claude-opus-5-6", Some("high")),
        model: None,
        folder: "/work/shop".into(),
        lies: Some(Lies::Project),
        rights: Some(Rights::Asks),
        account: Some("claude".into()),
    };
    let folder = format!("/nova/copies/{thing}");
    let then = Ran {
        at: at + 60_000,
        pick: pick("claude-sonnet-5-6", None),
        folder,
        lies: Some(Lies::Copy),
        rights: Some(Rights::Reads),
        account: Some("claude@2".into()),
        ..first.clone()
    };
    let mut says = |all: Vec<Ran>, mark: Mark| {
        w.all[0].change(thing, |t| {
            (t.ran, t.mark, t.branch) = (all, mark, Some("till".into()));
            t.times.last = vec![times::Stretch { from: at, until: Some(at + 120_000), waits: false }];
        });
        w.rest();
        w.app.desk.how_it_ran(thing).into_iter().map(|it| it.0.join(" | ")).collect::<Vec<_>>()
    };
    let time = |more: Ms| nova_desk::words::hour(at + more);
    let one = format!(
        "Claude Code, Opus 5.6, High | PC, Windows | Folder shop | Asks before commands | Account Home | Began {}",
        time(0)
    );
    let two = format!(
        "Claude Code, Sonnet 5.6 | PC, Windows | Its own copy, branch till | Only reads | Account Work | Began {}",
        time(60_000)
    );
    assert_eq!(
        says(vec![first.clone(), then.clone()], Mark::Working { work: Work::Think }),
        [one.clone(), two.clone()]
    );
    assert_eq!(says(vec![first.clone(), then], Mark::Seen), [one, format!("{two} | Ended {}", time(120_000))]);
    assert_eq!(says(vec![], Mark::Seen), ["How it ran: Not known"], "from before this version");
    w.all[0].change(thing, |t| (t.ran, t.follows) = (vec![first.clone()], Some("DESKTOP".into())));
    w.rest();
    let how = w.app.desk.how_it_ran(thing);
    assert_eq!((how.len(), &*how[0].0.join(" | "), &*how[1].1), (2, "Follows DESKTOP", "/work/shop"));
    w.all[0].change(thing, |t| {
        (t.ran, t.follows, t.cloud) = (vec![], None, true);
        t.kind = Kind::Thread { pick: Some(pick("claude-sonnet-5-6", None)) };
    });
    w.rest();
    assert_eq!(
        w.app.desk.how_it_ran(thing)[0].0.join(" | "),
        format!("Claude Code, Sonnet 5.6 | Cloud | Ended {}", time(120_000))
    );
    w.all[0].change(thing, |t| t.cloud = false);
    let mut says = |all: Vec<Ran>, mark: Mark| {
        w.all[0].change(thing, |t| (t.ran, t.mark) = (all, mark));
        w.rest();
        w.app.desk.how_it_ran(thing).into_iter().map(|it| it.0.join(" | ")).collect::<Vec<_>>()
    };
    assert_eq!(says(vec![], Mark::Working { work: Work::Think }), [""; 0], "it has not begun");
    // The folder that Nova keeps for a session without a project has no name that means anything to a person.
    let none = Ran { folder: format!("/nova/work/{}", WorkspaceId::new()), account: None, ..first.clone() };
    let said = says(vec![none], Mark::Working { work: Work::Think });
    assert!(said[0].contains(" | No project"), "{said:?}");
    // What was not written down is left out.
    let bare = Ran { lies: None, rights: None, account: None, folder: String::new(), ..first };
    assert_eq!(
        says(vec![bare], Mark::Working { work: Work::Think })[0],
        format!("Claude Code, Opus 5.6, High | PC, Windows | Began {}", time(0))
    );
}

fn model(id: &str) -> ModelInfo {
    ModelInfo { id: id.into(), label: id.into(), efforts: vec!["medium".into()], usual: None, is: None }
}

fn pick(agent: &str, model: &str) -> Pick {
    Pick { agent: agent.into(), model: Some(model.into()), effort: Some("medium".into()) }
}

/// Claude Code stands at its limit in one session. Codex, OMP and Devin are there too, and Grok Build is signed out.
fn at_limit() -> (World, ThingId) {
    let mut w = World::new(info(vec![], ""));
    let one = |name: &str, label: &str, signed_in, models: &[&str]| AgentInfo {
        name: name.into(),
        label: label.into(),
        version: Some("1".into()),
        signed_in,
        models: models.iter().map(|it| model(it)).collect(),
        ..AgentInfo::default()
    };
    w.all[0].agents.extend([
        one("codex", "Codex", Some(true), &["sol", "terra"]),
        one("grok", "Grok Build", Some(false), &["grok"]),
        one("omp", "OMP", Some(true), &["anthropic/opus", "moonshot/kimi"]),
        one("devin", "Devin", Some(true), &["swe"]),
        AgentInfo { version: None, ..one("opencode", "OpenCode", Some(true), &["pickle"]) },
        one("antigravity", "Antigravity", None, &[]),
    ]);
    w.app.die();
    let space = w.all[0].space("shop");
    let thing = w.all[0].thread(space, "Pay");
    let limit = Some(AtLimit { until: Some(w.all[0].now + 7_200_000) });
    w.all[0].change(thing, |t| {
        t.kind = Kind::Thread { pick: Some(pick("claude", "opus")) };
        (t.mark, t.limit) = (Mark::Stopped, limit);
    });
    w.rest();
    (w, thing)
}

fn others(w: &World, thing: ThingId) -> Vec<(String, Option<String>, Option<u8>)> {
    w.app.desk.others_at(thing).into_iter().map(|it| (it.name, it.pick.model, it.left)).collect()
}

fn other(name: &str, model: &str, left: Option<u8>) -> (String, Option<String>, Option<u8>) {
    (name.into(), Some(model.into()), left)
}

#[test]
fn at_a_limit_those_can_go_on_that_are_signed_in_and_have_something_left() {
    let (mut w, thing) = at_limit();
    let first = [other("Codex", "sol", None), other("OMP", "anthropic/opus", None), other("Devin", "swe", None)];
    assert_eq!(
        others(&w, thing),
        first,
        "nobody said what is left, and one that says nothing of its sign-in is not there"
    );
    let now = w.app.desk.now();
    let span = |model: &str, percent, until| Span { minutes: Some(300), model: model.into(), percent, until };
    let theirs = |of: &str, percent| health::Theirs {
        of: of.into(),
        spans: vec![span("", percent, Some(now + 3_600_000))],
        ..health::Theirs::default()
    };
    // The nearest to its end counts, and one that is over since counts no more. OMP has what its makers say of that model.
    let codex = Used {
        spans: vec![
            span("", 38, Some(now + 3_600_000)),
            span("", 71, Some(now + 90_000_000)),
            span("", 100, Some(now - 1)),
            span("terra", 90, None),
        ],
        ..used("codex", 0, now)
    };
    let omp = Used { spans: vec![], others: vec![theirs("Claude", 100), theirs("Kimi", 20)], ..used("omp", 0, now) };
    w.app.desk.hear(&road(0), Down::Plans(vec![codex, omp, used("devin", 100, now)]));
    let all = others(&w, thing);
    assert_eq!(all[0], other("Codex", "sol", Some(29)), "{all:?}");
    assert!(all.iter().all(|it| it.0 != "Devin"), "it has nothing left: {all:?}");
    // The person used another model there last, and that one has less.
    let space = w.all[0].space("shop");
    let used_it = w.all[0].thread(space, "Before");
    w.all[0].change(used_it, |t| t.kind = Kind::Thread { pick: Some(pick("codex", "terra")) });
    w.rest();
    assert_eq!(others(&w, thing)[0], other("Codex", "terra", Some(10)));
    // Nothing is left for that very model, so it is the next one that has something.
    let codex = Used {
        spans: vec![span("", 38, Some(now + 3_600_000)), span("terra", 100, Some(now + 3_600_000))],
        ..used("codex", 0, now)
    };
    w.app.desk.hear(&road(0), Down::Plans(vec![codex]));
    assert_eq!(others(&w, thing)[0], other("Codex", "sol", Some(62)));
}

#[test]
fn nobody_goes_on_with_what_stands_at_no_limit_or_works_within_another_program() {
    let (mut w, thing) = at_limit();
    w.all[0].change(thing, |t| t.inside = true);
    w.rest();
    assert!(others(&w, thing).is_empty(), "a helper within its program");
    w.all[0].change(thing, |t| (t.inside, t.limit) = (false, None));
    w.rest();
    assert!(others(&w, thing).is_empty() && w.app.desk.at_limit_of(thing).is_none(), "no limit");
    // Codex stands there now, so Claude Code is another one, and Codex is none.
    w.all[0].change(thing, |t| (t.at_it, t.limit) = (Some(pick("codex", "sol")), Some(AtLimit { until: None })));
    w.rest();
    let names: Vec<_> = others(&w, thing).into_iter().map(|it| it.0).collect();
    assert_eq!(names, ["Claude Code", "OMP", "Devin"]);
}

/// The person chose it once. It shows at once, and goes with the model that they use with that agent from then on.
#[test]
fn who_goes_on_each_time_does_it_with_the_model_that_was_used_last() {
    let (mut w, thing) = at_limit();
    let to = |model: &str| Some(pick("codex", model));
    w.app.desk.do_account(0, DoAccount::Then { agent: "claude".into(), to: to("sol") });
    assert_eq!(w.app.desk.then(0, "claude"), to("sol").as_ref());
    let kept = |w: &World| {
        let all = w.app.desk.agents_at(0).unwrap();
        all.iter().find(|it| it.name == "claude").unwrap().then.clone()
    };
    w.app.desk.gives_to(thing, pick("codex", "terra"));
    assert_eq!(kept(&w), to("terra"));
    // Another agent changes nothing about it.
    w.app.desk.gives_to(thing, pick("devin", "swe"));
    assert_eq!(kept(&w), to("terra"));
    // Whoever is used up now can be chosen for the next times all the same.
    let now = w.app.desk.now();
    w.app.desk.hear(&road(0), Down::Plans(vec![used("codex", 100, now)]));
    let all: Vec<_> = w.app.desk.others_for(0, "claude").into_iter().map(|it| (it.name, it.left)).collect();
    assert_eq!(all, [("Codex".into(), Some(0)), ("OMP".into(), None), ("Devin".into(), None)]);
    w.app.cut(&mut w.all, 0);
    assert!(w.app.desk.others_for(0, "claude").is_empty(), "nobody can change that at a computer that is away");
}

/// Whoever cannot be told what agents may do here would rest in this session, so nobody is led to that one.
#[test]
fn one_that_cannot_be_told_what_agents_may_is_not_offered() {
    let (mut w, thing) = at_limit();
    w.all[0]
        .agents
        .iter_mut()
        .filter(|it| ["claude", "codex"].contains(&&*it.name))
        .for_each(|it| it.can.holds_asks = true);
    w.app.desk.look_again();
    w.app.desk.hear(&road(0), Down::Rights(Rights::Asks));
    w.rest();
    assert_eq!(others(&w, thing), [other("Codex", "sol", None)]);
    w.app.desk.hear(&road(0), Down::Rights(Rights::All));
    assert_eq!(others(&w, thing).len(), 3);
}
