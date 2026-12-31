//! Several sign-ins at one agent, as the window has them: seen only when there are several, changed by a press and by nothing
//! else, and each session with its own.
#![allow(clippy::unwrap_used)]

use crate::world;

<<<<<<< the-base
use nova_desk::{Fact as Says, Out};
||||||| 993d694b1b
use nova_desk::Fact as Says;
=======
use nova_desk::{Card, Fact as Says, InList, Left, Need, Show, Strip, View, through::Through};
>>>>>>> as-it-was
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
            each: true,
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

    /// A session of this agent, the last account that it ran with, and whether it stands at the limit of that.
    fn session(&mut self, name: &str, account: &str, limit: bool) -> ThingId {
        let space = self.all[0].spaces().first().copied().unwrap_or_else(|| self.all[0].space("shop"));
        let id = self.all[0].thread(space, name);
        self.all[0].change(id, |it| {
            let pick = Some(Pick { agent: "claude".into(), model: None, effort: None });
            it.kind = Kind::Thread { pick: pick.clone() };
            it.account = Some(account.into());
            if limit {
                (it.mark, it.limit, it.at_it) = (Mark::Stopped, Some(AtLimit { until: None }), pick);
            }
        });
        self.rest();
        id
    }

    /// What the person asked a computer to do since the last time.
    fn asked(&mut self) -> Vec<Act> {
        self.app.act(&mut self.all);
        let all = std::mem::take(&mut self.app.ups).into_iter();
        all.filter_map(|up| if let Up::Do(it) = up { Some(it.act) } else { None }).collect()
    }

    /// The card at which all of these stand, with this way out.
    fn stand(&mut self, all: &[ThingId], way: Way) -> Need {
        let id = DecisionId(self.all[0].id());
        let mut it = Decision::new(id, "trouble", "They stand still", "", self.all[0].now);
        it.from = format!("{} sessions", all.len());
        it.about = Some((all[0], None));
        it.also = all[1..].to_vec();
        it.holds = true;
        it.choices = vec![way, Way::new("Leave it", Does::Back)];
        self.all[0].write(vec![Row::Decision(it)], vec![]);
        self.rest();
        Need::Decision(id)
    }

    fn card(&self, need: Need) -> Card {
        self.app.desk.card(need, None).unwrap()
    }

    /// The person chose this one in this project, in whatever window.
    fn remembers(&mut self, project: WorkspaceId, account: &str) {
        let Row::Workspace(it) = self.all[0].file.rows[&project.0].1.clone() else { panic!("no project") };
        let own_accounts = [("claude".to_owned(), account.to_owned())].into();
        self.all[0].write(vec![Row::Workspace(Workspace { own_accounts, ..it })], vec![]);
        self.rest();
    }

    /// Whether the numbers at the foot and the list of models were drawn anew since the last time.
    fn draws(&mut self) -> bool {
        let all = std::mem::take(&mut self.app.shows);
        [Show::Models, Show::Computers].iter().all(|it| all.contains(it))
    }

    /// The ones that are ticked in the list of a session.
    fn ticked(&self, thing: ThingId) -> Vec<String> {
        let all = self.app.desk.accounts_here(thing, "claude").into_iter();
        all.filter(|it| it.uses).map(|it| it.is.name).collect()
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
<<<<<<< the-base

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
||||||| 993d694b1b
=======

fn here(thing: ThingId, id: &str) -> Act {
    Act::AccountHere { thing, agent: "claude".into(), account: id.into() }
}

/// Both at work beside each other. The numbers at the foot are those of the session in front.
#[test]
fn one_session_gets_another_account_and_the_others_keep_theirs() {
    let mut w = World::new(info(vec![account("", "Home", true), account("2", "Work", true)], ""));
    let now = w.app.desk.now();
    w.app.desk.hear(&road(0), Down::Plans(vec![used("claude", 91, now), used("claude@2", 4, now)]));
    let (one, other) = (w.session("Pay", "claude", false), w.session("Tax", "claude", false));
    w.asked();
    w.app.desk.choose_account(one, "claude", "2");
    // At once, before its computer said anything.
    assert_eq!((w.ticked(one), w.ticked(other)), (vec!["Work".to_owned()], vec!["Home".to_owned()]));
    assert_eq!(w.asked(), [here(one, "2")]);
    w.rest();
    assert_eq!((w.ticked(one), w.ticked(other)), (vec!["Work".to_owned()], vec!["Home".to_owned()]));
    assert_eq!(w.app.desk.account_in_use(0, "claude"), Some("Home"), "nobody changed the one in use");
    for (thing, name, foot) in [(one, "Work", "4%"), (other, "Home", "91%")] {
        w.app.desk.go(View::Thing(thing));
        w.rest();
        assert_eq!(w.foot(), [format!("Claude Code, {foot} of 5 hours used")]);
        w.app.desk.choose_model(thing);
        let list = w.app.desk.choosing().unwrap();
        let heads =
            list.rows().into_iter().filter_map(|it| if let InList::Head(at) = it { Some(list.head(at)) } else { None });
        assert_eq!(heads.collect::<Vec<_>>(), [format!("Claude Code, {name}")], "it says whose models these are");
        assert_eq!(list.providers[0].whose, name);
    }
    // Another one in use is for those that none was chosen for.
    w.app.desk.do_account(0, DoAccount::Use { agent: "claude".into(), account: "2".into() });
    w.app.desk.choose_account(one, "claude", "");
    assert_eq!((w.ticked(one), w.ticked(other)), (vec!["Home".to_owned()], vec!["Work".to_owned()]));
}

/// Chosen in another window, for a session or for what begins in its project. Here the numbers at the foot change with it.
#[test]
fn what_was_chosen_in_another_window_shows_here_at_once() {
    let mut w = World::new(info(vec![account("", "Home", true), account("2", "Work", true)], ""));
    let thing = w.session("Pay", "claude", false);
    let project = w.app.desk.thing(thing).unwrap().workspace;
    w.draws();
    w.rest();
    assert!(!w.draws(), "nobody chose anything");
    w.all[0].change(thing, |it| it.own_accounts = [("claude".to_owned(), "2".to_owned())].into());
    w.rest();
    assert_eq!((w.ticked(thing), w.draws()), (vec!["Work".to_owned()], true));
    w.remembers(project, "2");
    assert!(w.draws(), "a new tab begins with it");
}

/// Nobody is signed in to the one in use. That is nothing to a session with another one.
#[test]
fn a_model_can_answer_when_somebody_is_signed_in_to_the_account_of_its_session() {
    let mut w = World::new(info(vec![account("", "Home", false), account("2", "Work", true)], ""));
    w.all[0].agents[0].signed_in = Some(false);
    w.app.desk.look_again();
    w.rest();
    let (one, other) = (w.session("Pay", "claude", false), w.session("Tax", "claude", false));
    w.app.desk.choose_account(one, "claude", "2");
    for (thing, can) in [(one, true), (other, false)] {
        w.app.desk.choose_model(thing);
        assert_eq!(w.app.desk.choosing().unwrap().all[0].signed_in, can);
    }
    w.app.desk.choose_account(other, "claude", "2");
    let list = w.app.desk.choosing().unwrap();
    assert_eq!((list.all[0].signed_in, &*list.providers[0].whose), (true, "Work"), "the open list follows");
}

/// A new tab says before the first word which account it will have, and the first word goes to that one.
#[test]
fn a_new_tab_has_the_account_of_its_project_or_the_one_that_is_chosen_in_it() {
    let mut w = World::new(info(vec![account("", "Home", true), account("2", "Work", true)], ""));
    let space = w.all[0].space("shop");
    w.rest();
    w.remembers(space, "2");
    let soon = |w: &World| {
        let said = |up: &Up| if let Up::Soon(Some(soon)) = up { soon.account.clone() } else { None };
        w.app.ups.iter().rev().find_map(said)
    };
    let new = w.app.desk.new_tab(Strip::Agent);
    assert_eq!(w.ticked(new), ["Work"]);
    w.app.desk.typed(new, "Look");
    w.app.desk.send(new, None);
    assert_eq!(w.ticked(new), ["Work"], "also while its computer has not said it yet");
    assert!(w.asked().iter().all(|it| !matches!(it, Act::AccountHere { .. })), "its project says it");
    w.rest();
    assert_eq!(w.ticked(new), ["Work"]);

    let new = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.typed(new, "Look");
    w.app.act(&mut w.all);
    w.draws();
    w.app.desk.choose_account(new, "claude", "");
    w.app.act(&mut w.all);
    assert_eq!((w.ticked(new), soon(&w), w.draws()), (vec!["Home".to_owned()], Some(String::new()), true));
    w.app.desk.send(new, None);
    assert_eq!(w.ticked(new), ["Home"]);
    let first = w.asked();
    assert!(first.contains(&here(new, "")), "{first:?}");
    // An older engine says no to that, and the words are not for another account.
    assert!(!first.iter().any(|it| matches!(it, Act::Say { .. })), "it waits for the answer: {first:?}");
    w.rest();
    assert!(w.asked().iter().any(|it| matches!(it, Act::Say { .. })));
    assert_eq!(w.ticked(new), ["Home"]);
}

/// In the Inbox the press is for all that stand there, as every other one of that card. Who stands elsewhere stays there.
#[test]
fn the_card_of_a_limit_names_the_other_accounts_with_what_is_left_of_each() {
    let all = ["Home", "Work", "Old", "Studio"].iter().zip(["", "2", "3", "4"]);
    let all = all.map(|(name, id)| account(id, name, *name != "Old")).collect();
    let mut w = World::new(info(all, ""));
    let now = w.app.desk.now();
    let plans = vec![used("claude", 100, now), used("claude@2", 18, now), used("claude@4", 100, now)];
    w.app.desk.hear(&road(0), Down::Plans(plans));
    let [one, other, away] = ["Pay", "Tax", "Map"].map(|name| w.session(name, "claude", true));
    let need = w.stand(&[one, other], Way::new("Try again", Does::Back));
    let words: Vec<_> = w.card(need).answers.into_iter().map(|it| it.words).collect();
    assert_eq!(words, ["Try again", "Work, 82% left", "Studio, new in 2 h 00"], "nobody is signed in to the third");
    w.asked();
    let does = w.card(need).answers[1].does.clone();
    Through::default().press(&mut w.app.desk, &does);
    w.rest();
    assert_eq!([one, other, away].map(|it| w.ticked(it)), [["Work"], ["Work"], ["Home"]]);
    let asked = w.asked();
    assert_eq!(asked.len(), 4, "{asked:?}");
    for thing in [one, other] {
        let place = |is: &dyn Fn(&Act) -> bool| asked.iter().position(is).unwrap();
        let goes = place(&|it| matches!(it, Act::Switch { thing: of, .. } if *of == thing));
        assert!(place(&|it| *it == here(thing, "2")) < goes, "its account first: {asked:?}");
    }
}

/// Another account that has something left is a way out, so the session is over those that only work.
#[test]
fn a_limit_is_on_top_when_another_account_has_something_left() {
    let mut w = World::new(info(vec![account("", "Home", true), account("2", "Work", true)], ""));
    let full = w.session("Pay", "claude", true);
    let works = w.session("Tax", "claude", false);
    w.all[0].change(works, |it| it.mark = Mark::Working { work: Work::Run });
    w.stand(&[full], Way::new("Try again", Does::Back));
    for (percent, first) in [(100, works), (18, full)] {
        let now = w.app.desk.now();
        w.app.desk.hear(&road(0), Down::Plans(vec![used("claude", 100, now), used("claude@2", percent, now)]));
        w.app.act(&mut w.all);
        let rows = w.app.desk.left();
        let place = |id| rows.iter().position(|it| matches!(it, Left::One(at) | Left::In(at) if *at == id)).unwrap();
        assert_eq!(if place(full) < place(works) { full } else { works }, first, "{percent}: {rows:?}");
    }
}

/// The limit names the others with what is left of each. Nothing goes on by itself, and one press takes only this session.
#[test]
fn at_a_limit_one_press_goes_on_with_another_account_in_this_session_alone() {
    let all = || vec![account("", "Home", true), account("2", "Work", true), account("3", "Old", false)];
    let pick = || Pick { agent: "claude".into(), model: None, effort: None };
    for each in [true, false] {
        let mut info = info(all(), "");
        info.accounts.as_mut().unwrap().each = each;
        let mut w = World::new(info);
        let now = w.app.desk.now();
        w.app.desk.hear(&road(0), Down::Plans(vec![used("claude", 100, now), used("claude@2", 18, now)]));
        let (one, other) = (w.session("Pay", "claude", true), w.session("Tax", "claude", true));
        let left = |w: &World, thing| {
            let all = w.app.desk.others_at(thing).into_iter();
            all.map(|it| format!("{}, {}", it.is.name, it.left.unwrap_or_default())).collect::<Vec<_>>()
        };
        assert_eq!(
            (left(&w, one), left(&w, other)),
            (vec!["Work, 82% left".to_owned()], vec!["Work, 82% left".to_owned()])
        );
        assert_eq!(w.asked(), [], "nobody pressed");
        w.app.desk.goes_on_as(one, "2");
        w.rest();
        let first = if each {
            here(one, "2")
        } else {
            Act::Account(DoAccount::Use { agent: "claude".into(), account: "2".into() })
        };
        assert_eq!(w.asked(), [first, Act::Switch { thing: one, pick: pick() }]);
        // One from before has one account for all of them.
        assert_eq!(
            (w.ticked(one), w.ticked(other)),
            (vec!["Work".to_owned()], vec![if each { "Home" } else { "Work" }.to_owned()])
        );
        assert_eq!(left(&w, other), if each { vec!["Work, 82% left"] } else { vec!["Home, new in 2 h 00"] });
    }
}

/// While one works the box says which account comes next, and one can keep the one at work: for this session alone.
#[test]
fn the_account_at_work_can_be_kept_in_this_session() {
    let mut w = World::new(info(vec![account("", "Home", true), account("2", "Work", true)], ""));
    let thing = w.session("Pay", "claude", false);
    w.all[0].change(thing, |it| {
        it.at_it = Some(Pick { agent: "claude".into(), model: None, effort: None });
        it.mark = Mark::Working { work: Work::Think };
    });
    w.rest();
    let accounts = |w: &World| w.app.desk.swap(thing).and_then(|it| it.accounts);
    assert_eq!(accounts(&w), None);
    w.app.desk.do_account(0, DoAccount::Use { agent: "claude".into(), account: "2".into() });
    assert_eq!(accounts(&w), Some(("Home".into(), "Work".into())));
    w.asked();
    w.app.desk.stay(thing);
    assert_eq!((accounts(&w), w.asked()), (None, vec![here(thing, "")]));
    assert_eq!(
        w.app.desk.account_in_use(0, "claude"),
        Some("Work"),
        "the others have the one that was chosen for them"
    );
    w.app.desk.choose_account(thing, "claude", "2");
    let swap = w.app.desk.swap(thing).unwrap();
    assert_eq!((swap.now.name, swap.next.name), ("Claude Code, Home".into(), "Claude Code, Work".into()));
}

/// Whose account a helper has only its computer decides. The window says the same before it runs.
#[test]
fn a_helper_shows_the_account_that_it_will_have() {
    let all = vec![account("", "Home", true), account("2", "Work", true), account("3", "Studio", true)];
    let mut w = World::new(info(all, ""));
    let (thing, helper) = (w.session("Pay", "claude@2", false), w.session("Look", "claude@2", false));
    w.all[0].change(helper, |it| it.from = Some(thing));
    w.rest();
    assert_eq!(w.ticked(helper), ["Work"], "what its session had last");
    w.app.desk.choose_account(thing, "claude", "3");
    assert_eq!(w.ticked(helper), ["Studio"], "what was chosen for its session");
    w.all[0].change(thing, |it| {
        it.at_it = Some(Pick { agent: "claude".into(), model: None, effort: None });
        it.mark = Mark::Working { work: Work::Help };
    });
    w.rest();
    assert_eq!(w.ticked(helper), ["Work"], "that of the turn at work");
    w.app.desk.choose_account(helper, "claude", "");
    assert_eq!((w.ticked(helper), w.ticked(thing)), (vec!["Home".to_owned()], vec!["Studio".to_owned()]));
}

/// Its session asks, and nothing takes its place. The card has the others by their names, and one press is enough.
#[test]
fn a_session_whose_account_was_removed_has_the_others_on_its_card() {
    let mut w = World::new(info(vec![account("", "Home", true), account("2", "Work", true)], ""));
    let thing = w.session("Pay", "claude@2", false);
    w.app.desk.choose_account(thing, "claude", "2");
    w.rest();
    w.all[0].agents = vec![info(vec![account("", "Home", true), account("3", "Old", false)], "")];
    w.app.desk.look_again();
    let need = w.stand(&[thing], Way::new("Choose another account", Does::Model));
    w.app.desk.choose_model(thing);
    assert_eq!((w.ticked(thing), &*w.app.desk.choosing().unwrap().providers[0].whose), (vec![], ""));
    assert_eq!(w.app.desk.account_for(thing, "claude"), "2");
    let answers = w.card(need).answers;
    assert_eq!(
        answers.iter().map(|it| &*it.words).collect::<Vec<_>>(),
        ["Home"],
        "nobody is signed in to the other one"
    );
    w.asked();
    Through::default().press(&mut w.app.desk, &answers[0].does);
    w.rest();
    // Once it has one its computer goes on by itself.
    assert_eq!((w.asked(), w.ticked(thing)), (vec![here(thing, "")], vec!["Home".to_owned()]));
}

/// One that has no plan of its own works with keys. It says whose they are, and not that somebody is signed in.
#[test]
fn an_agent_that_goes_to_several_makers_names_them() {
    use nova_desk::connected::{Connected, Row as Of};
    let few = [
        ("OpenAI", "OpenAI"),
        ("OpenAI xAI", "OpenAI and xAI"),
        ("OpenAI xAI Groq", "OpenAI, xAI and Groq"),
        ("OpenAI xAI Groq Ollama", "OpenAI, xAI and 2 more"),
    ];
    for (makers, says) in few {
        let makers = makers.split(' ').map(Into::into).collect();
        let mut w = World::new(AgentInfo { name: "omp".into(), label: "OMP".into(), makers, ..info(vec![], "") });
        w.app = App::here(1, 1);
        w.rest();
        let it = Connected::default().stands(&w.app.desk, Of::Agent(0));
        assert_eq!((&*it.about, it.bad, it.idle), (says, false, false));
    }
}
>>>>>>> as-it-was
