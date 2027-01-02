//! Where one is signed in stands in one list for all computers of the person, and one press signs out of it on each of them,
//! also on one that is off now.
#![allow(clippy::unwrap_used)]

use crate::world::{App, Engine, Rng};
use nova_desk::signed::{How, What, signs};
use nova_model::{
    health::{Health, Is, Part},
    servers::{Login, NO_PASSWORD, Reach, Tool, Works},
    *,
};

const MAC: usize = 0;
const STUDIO: usize = 1;
const ATTIC: usize = 2;
const HOUR: Ms = 3_600_000;

/// Each of them says where one is signed in.
struct All {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
}

impl All {
    fn new(many: usize) -> Self {
        let all = (7..).zip(["Mac", "Studio", "Attic"]).take(many);
        let mut all: Vec<_> = all.map(|(seed, name)| Engine::new(name, seed)).collect();
        for it in &mut all {
            (it.calm, it.signed) = (true, Some(Signed::default()));
            it.make_nova();
        }
        Self { app: App::here(many, 1), all, rng: Rng(1) }
    }

    /// Everything arrives that somebody can say.
    fn rest(&mut self) {
        loop {
            self.app.act(&mut self.all);
            let mut more = false;
            for at in 0..self.all.len() {
                more |= self.app.step(&mut self.all, at, &mut self.rng);
            }
            if !more {
                return;
            }
        }
    }

    fn goes_off(&mut self, at: usize) {
        self.all[at].off = true;
        self.app.cut(&mut self.all, at);
        self.rest();
    }

    fn comes_on(&mut self, at: usize) {
        self.all[at].off = false;
        self.rest();
    }

    /// One signed in to these there, at this time by its clock.
    fn signs_in(&mut self, at: usize, sites: &[&str], when: Ms) {
        let it = self.all[at].signed.get_or_insert_default();
        for site in sites {
            it.sites.retain(|it| it.site != *site);
            let address = format!("https://login.{site}/in");
            it.sites.push(SignedSite { site: (*site).into(), address, on: true, at: when });
        }
        self.all[at].says_signed();
    }

    /// A window there did what was said about these, and the engine says so.
    fn does(&mut self, at: usize) {
        let engine = &mut self.all[at];
        let it = engine.signed.as_mut().unwrap();
        for out in it.outs.iter_mut().filter(|out| out.on == engine.me.id && out.waits()) {
            out.done = true;
            let is = |site: &&mut SignedSite| out.of == OutOf::All || out.of == OutOf::Site(site.site.clone());
            it.sites.iter_mut().filter(is).for_each(|site| (site.on, site.at) = (false, engine.now));
        }
        engine.says_signed();
        self.rest();
    }

    /// Each line as one reads it: what it is, who one is there, and how it is on each computer.
    fn says(&self) -> Vec<String> {
        let all = signs(&self.app.desk);
        assert!(all.lines.iter().all(|it| it.how.len() == all.on.len()));
        let whom = |it: &str| if it.is_empty() { String::new() } else { format!(" ({it})") };
        all.lines.iter().map(|it| format!("{}{}: {:?}", it.name, whom(&it.whom), it.how)).collect()
    }

    fn how(&self, what: &What) -> Vec<How> {
        signs(&self.app.desk).lines.into_iter().find(|it| it.what == *what).map(|it| it.how).unwrap_or_default()
    }

    fn outs(&self, at: usize) -> Vec<SignOut> {
        self.all[at].signed.iter().flat_map(|it| &it.outs).cloned().collect()
    }
}

fn site(name: &str) -> What {
    What::Site(name.into())
}

fn agent(name: &str, label: &str, signed_in: Option<bool>) -> AgentInfo {
    let (version, can) = (Some("1.0.0".into()), Can { signs_out: true, ..Can::default() });
    AgentInfo {
        name: name.into(),
        label: label.into(),
        version,
        signed_in,
        can,
        says_who: true,
        ..AgentInfo::default()
    }
}

fn accounts(all: &[(&str, &str, Option<bool>)]) -> Option<Accounts> {
    let one = |(id, name, signed_in): &(&str, &str, Option<bool>)| Account {
        id: (*id).into(),
        name: (*name).into(),
        signed_in: *signed_in,
        sign_out: "out".into(),
        ..Account::default()
    };
    Some(Accounts { all: all.iter().map(one).collect(), ..Accounts::default() })
}

fn service(name: &str, login: Option<Login>, keys: &[&str], works: Works) -> Server {
    Server {
        id: ServerId::new(),
        rev: 0,
        name: name.into(),
        reach: Reach::Address(format!("https://{}.invalid/mcp", name.to_lowercase())),
        login,
        keys: keys.iter().map(|it| (*it).into()).collect(),
        on: true,
        not_in: vec![],
        works,
        tools: vec![Tool { name: "look".into(), about: String::new(), reads: true }],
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
        made: 0,
    }
}

fn mailbox(address: &str, works: Works) -> Server {
    let args = ["mcp", "mailbox", address, "imap.fruit.invalid", "smtp.fruit.invalid"];
    let reach = Reach::Program { command: "nova".into(), args: args.map(Into::into).into() };
    Server { reach, ..service(address, None, &["password"], works) }
}

fn github(is: Is) -> Result<Health, No> {
    let (words, version) = (String::new(), String::new());
    Ok(Health { part: Part::Github, is, words, version, took_ms: 40, breaks: vec![] })
}

fn rows(all: &[Server]) -> Vec<Row> {
    all.iter().cloned().map(Row::Server).collect()
}

#[test]
fn one_list_says_where_one_is_signed_in_on_each_computer() {
    let mut it = All::new(2);
    it.signs_in(MAC, &["shop.example", "news.example"], 5);
    it.signs_in(STUDIO, &["bank.example", "shop.example"], 5);
    // Where one was once is no line.
    it.all[MAC].signed.as_mut().unwrap().sites[1].on = false;
    let claude = AgentInfo {
        accounts: accounts(&[("", "Mine", Some(true)), ("2", "Work", Some(false))]),
        ..agent("claude", "Claude Code", Some(true))
    };
    it.all[MAC].agents = vec![claude, agent("codex", "Codex", Some(false)), agent("omp", "OMP", None)];
    it.all[STUDIO].agents = vec![agent("grok", "Grok Build", Some(true)), agent("claude", "Claude Code", Some(false))];
    it.all[MAC].parts.insert(Part::Github, github(Is::Good));
    it.all[STUDIO].parts.insert(Part::Github, github(Is::SignedOut));
    let lost = Works::No(NO_PASSWORD.into());
    it.all[MAC].write(
        rows(&[
            service("Orchard", Some(Login::Saved), &[], Works::Yes),
            // It wants neither a sign-in nor a key.
            service("Open", None, &[], Works::Yes),
            mailbox("ada@fruit.invalid", lost),
        ]),
        vec![],
    );
    it.all[STUDIO].write(
        rows(&[
            service("Orchard", Some(Login::Needed), &[], Works::No("Sign in to use this service.".into())),
            service("Crane", None, &["TOKEN"], Works::Yes),
            mailbox("ada@fruit.invalid", Works::Yes),
        ]),
        vec![],
    );
    it.rest();
    nova_desk::connected::ask(&mut it.app.desk, nova_desk::connected::Row::GitHub);
    it.rest();
    assert_eq!(
        it.says(),
        [
            "Claude Code (Mine, Work): [In, Out]",
            "Codex: [Out, Lacks]",
            "Grok Build: [Lacks, In]",
            "GitHub: [In, Out]",
            "Crane: [Lacks, In]",
            "Orchard: [In, Out]",
            "Mail (ada@fruit.invalid): [Out, In]",
            "bank.example: [Out, In]",
            "shop.example: [In, In]",
        ]
    );
    let all = signs(&it.app.desk);
    assert_eq!(all.on, [MAC, STUDIO]);
    assert_eq!(all.lines.last().unwrap().address.as_deref(), Some("https://login.shop.example/in"));
}

/// At the press the line says it. The engine here keeps it, and the other computer gets it from this window.
#[test]
fn a_press_reaches_a_computer_that_is_off_as_soon_as_it_is_on() {
    let mut it = All::new(2);
    it.signs_in(STUDIO, &["shop.example"], 5);
    it.rest();
    it.goes_off(STUDIO);
    let shop = site("shop.example");
    assert_eq!(it.how(&shop), [How::Out, How::In], "what it said stays known");
    it.app.desk.sign_out(&shop, &[MAC, STUDIO]);
    assert_eq!(it.how(&shop), [How::Out, How::Leaves]);
    it.rest();
    assert_eq!(it.how(&shop), [How::Out, How::Leaves]);
    assert_eq!(it.outs(MAC).iter().filter(|it| it.waits()).count(), 2);
    assert!(it.outs(STUDIO).is_empty());
    it.comes_on(STUDIO);
    assert_eq!(it.outs(STUDIO), it.outs(MAC));
    assert_eq!(it.how(&shop), [How::Out, How::Leaves]);
    it.does(STUDIO);
    assert!(it.how(&shop).is_empty(), "nobody is in there any more, so it has no line");
    assert!(it.outs(MAC).iter().filter(|out| out.on == it.all[STUDIO].me.id).all(|it| it.done), "it heard it too");
    // Who signs in again is in, whatever was said before.
    let later = it.all[STUDIO].now + HOUR;
    it.signs_in(STUDIO, &["shop.example"], later);
    it.rest();
    assert_eq!(it.how(&shop), [How::Out, How::In]);
}

/// This computer can be off when that one comes back. Then somebody else has to know it.
#[test]
fn every_computer_keeps_what_is_for_one_that_is_off_and_hears_it_once() {
    let mut it = All::new(3);
    it.signs_in(ATTIC, &["shop.example"], 5);
    it.rest();
    it.goes_off(ATTIC);
    it.app.desk.sign_out(&site("shop.example"), &[ATTIC]);
    it.rest();
    assert_eq!(it.outs(STUDIO).len(), 1);
    assert_eq!(it.outs(STUDIO), it.outs(MAC));
    it.signs_in(MAC, &["bank.example"], 6);
    it.rest();
    it.signs_in(STUDIO, &["news.example"], 7);
    it.rest();
    it.comes_on(ATTIC);
    assert_eq!(it.outs(ATTIC), it.outs(MAC));
    for at in [MAC, STUDIO, ATTIC] {
        assert_eq!(it.all[at].outs_heard, 1, "{at}");
    }
    // It is asked once more each time that it is reached, until it has it.
    it.all[STUDIO].signed = Some(Signed::default());
    it.goes_off(STUDIO);
    it.comes_on(STUDIO);
    assert_eq!((it.all[STUDIO].outs_heard, it.outs(STUDIO)), (2, it.outs(MAC)));
}

/// The engine has not answered yet, and says something else meanwhile. What it does not say there is on its way to it.
#[test]
fn a_word_that_is_on_its_way_is_not_said_a_second_time() {
    let mut it = All::new(2);
    it.signs_in(STUDIO, &["shop.example"], 5);
    it.rest();
    it.signs_in(MAC, &["bank.example"], 6);
    it.app.desk.sign_out(&site("shop.example"), &[STUDIO]);
    it.rest();
    assert_eq!([MAC, STUDIO].map(|at| it.all[at].outs_heard), [1, 1]);
}

/// Somebody put an older Nova on it again. It refuses what it does not know, and is not asked at each news of the others.
#[test]
fn a_computer_that_keeps_nothing_hears_it_once_each_time_that_it_is_reached() {
    let mut it = All::new(2);
    it.rest();
    it.goes_off(STUDIO);
    it.all[STUDIO].signed = None;
    it.app.desk.sign_out(&site("shop.example"), &[STUDIO]);
    it.comes_on(STUDIO);
    for name in ["bank.example", "news.example"] {
        it.signs_in(MAC, &[name], 6);
        it.rest();
    }
    assert_eq!(it.all[STUDIO].outs_heard, 1);
    it.goes_off(STUDIO);
    it.comes_on(STUDIO);
    assert_eq!(it.all[STUDIO].outs_heard, 2);
}

/// A press always counts, also where the clock of that computer was wrong when one signed in, and a second time.
#[test]
fn a_press_counts_whatever_the_clocks_say() {
    let mut it = All::new(2);
    it.all[STUDIO].now += 5 * HOUR;
    let ahead = it.all[STUDIO].now + 9 * HOUR;
    it.signs_in(STUDIO, &["shop.example"], ahead);
    it.rest();
    let shop = site("shop.example");
    it.app.desk.sign_out(&shop, &[STUDIO]);
    assert_eq!(it.how(&shop), [How::Out, How::Leaves]);
    it.rest();
    assert_eq!(it.outs(STUDIO)[0].at, ahead);
    it.does(STUDIO);
    // In that very moment one signs in again, and out again.
    it.signs_in(STUDIO, &["shop.example"], ahead);
    it.rest();
    it.app.desk.sign_out(&shop, &[STUDIO]);
    it.rest();
    assert_eq!((it.outs(STUDIO)[0].at, it.outs(STUDIO)[0].waits()), (ahead + 1, true));
    // Without that it is the time there, and not the one here.
    it.signs_in(STUDIO, &["bank.example"], 5);
    it.rest();
    it.app.desk.sign_out(&site("bank.example"), &[STUDIO]);
    it.rest();
    assert_eq!(it.outs(STUDIO)[1].at, it.all[STUDIO].now);
}

#[test]
fn one_takes_it_back_as_long_as_nobody_did_it() {
    let mut it = All::new(2);
    it.signs_in(STUDIO, &["shop.example", "bank.example"], 5);
    it.rest();
    it.goes_off(STUDIO);
    let (shop, bank) = (site("shop.example"), site("bank.example"));
    it.app.desk.sign_out(&shop, &[STUDIO]);
    it.app.desk.sign_out(&bank, &[STUDIO]);
    it.rest();
    it.app.desk.keep_in(&shop, &[MAC, STUDIO]);
    assert_eq!([it.how(&shop)[1], it.how(&bank)[1]], [How::In, How::Leaves]);
    it.rest();
    it.comes_on(STUDIO);
    it.does(STUDIO);
    assert_eq!((it.how(&shop), it.how(&bank)), (vec![How::Out, How::In], vec![]));
    // What is done is done.
    let before = it.outs(MAC);
    it.app.desk.keep_in(&bank, &[STUDIO]);
    it.rest();
    assert_eq!((it.outs(MAC), it.how(&bank)), (before, vec![]));
}

/// Until that computer has heard it, it is about whatever is there. Then that one names what is no website by itself.
#[test]
fn out_of_everything_is_out_of_whatever_there_is() {
    let mut it = All::new(2);
    it.signs_in(STUDIO, &["shop.example"], 5);
    it.all[STUDIO].agents = vec![agent("claude", "Claude Code", Some(true)), agent("codex", "Codex", Some(false))];
    it.all[STUDIO].parts.insert(Part::Github, github(Is::Good));
    it.all[STUDIO].write(rows(&[service("Crane", None, &["TOKEN"], Works::Yes)]), vec![]);
    it.rest();
    nova_desk::connected::ask(&mut it.app.desk, nova_desk::connected::Row::GitHub);
    it.rest();
    it.goes_off(STUDIO);
    it.app.desk.sign_out(&What::All, &[STUDIO]);
    it.rest();
    let leaves = [
        "Claude Code: [Lacks, Leaves]",
        "Codex: [Lacks, Out]",
        "GitHub: [Unknown, Leaves]",
        "Crane: [Lacks, Leaves]",
        "shop.example: [Out, Leaves]",
    ];
    assert_eq!(it.says(), leaves);
    // As its engine does it: an agent waits until nobody works with it, and its websites for a window.
    let (studio, at) = (it.all[STUDIO].me.id, it.all[STUDIO].now);
    let out = |of| SignOut { of, on: studio, at, stays: false, done: false };
    it.all[STUDIO].names_all = vec![out(OutOf::Account("claude".into()))];
    it.comes_on(STUDIO);
    let now = it.says();
    assert_eq!(
        [&now[0], &now[2], &now[3], &now[4]],
        [leaves[0], "GitHub: [Unknown, In]", "Crane: [Lacks, In]", leaves[4]]
    );
    // Who signs in to a website after that stays.
    it.signs_in(STUDIO, &["bank.example"], at + HOUR);
    it.rest();
    assert_eq!(it.how(&site("bank.example")), [How::Out, How::In]);
}

/// What a computer had said of an agent and of GitHub was before it signed out there.
#[test]
fn what_a_computer_has_signed_out_of_is_out_in_the_list_at_once() {
    let mut it = All::new(2);
    let is = |it: &mut Engine, signed_in: bool| {
        it.agents = vec![agent("claude", "Claude Code", Some(signed_in)), agent("codex", "Codex", Some(true))];
        it.parts.insert(Part::Github, github(if signed_in { Is::Good } else { Is::SignedOut }));
    };
    it.all.iter_mut().for_each(|it| is(it, true));
    it.rest();
    nova_desk::connected::ask(&mut it.app.desk, nova_desk::connected::Row::GitHub);
    it.rest();
    for what in [What::Agent("claude".into()), What::GitHub] {
        it.app.desk.sign_out(&what, &[MAC, STUDIO]);
    }
    it.rest();
    assert_eq!(it.says(), ["Claude Code: [Leaves, Leaves]", "Codex: [In, In]", "GitHub: [Leaves, Leaves]"]);
    for at in [STUDIO, MAC] {
        is(&mut it.all[at], false);
        it.does(at);
    }
    assert_eq!(it.says(), ["Claude Code: [Out, Out]", "Codex: [In, In]", "GitHub: [Out, Out]"]);
}

/// Each computer has a name of its own for a service and for an account.
#[test]
fn a_word_names_a_thing_as_it_is_called_there() {
    let mut it = All::new(2);
    let (here, there) = (
        service("Orchard", Some(Login::Saved), &[], Works::Yes),
        service("Orchard", Some(Login::Saved), &[], Works::Yes),
    );
    let (ours, theirs) = (here.id, there.id);
    it.all[MAC].write(rows(&[here]), vec![]);
    it.all[STUDIO].write(rows(&[there]), vec![]);
    it.all[MAC].agents = vec![agent("claude", "Claude Code", Some(true))];
    it.all[STUDIO].agents = vec![AgentInfo {
        accounts: accounts(&[("", "Mine", Some(true)), ("2", "Work", Some(true))]),
        ..agent("claude", "Claude Code", Some(true))
    }];
    it.rest();
    it.app.desk.sign_out(&What::Server(ours), &[MAC, STUDIO]);
    it.app.desk.sign_out(&What::Agent("claude".into()), &[STUDIO]);
    assert_eq!(it.says(), ["Claude Code (Mine, Work): [In, Leaves]", "Orchard: [Leaves, Leaves]"]);
    it.rest();
    let (mac, studio) = (it.all[MAC].me.id, it.all[STUDIO].me.id);
    let said: Vec<_> = it.outs(MAC).into_iter().map(|it| (it.on == mac, it.on == studio, it.of)).collect();
    assert_eq!(
        said,
        [
            (true, false, OutOf::Service(ours)),
            (false, true, OutOf::Service(theirs)),
            (false, true, OutOf::Account("claude".into())),
            (false, true, OutOf::Account("claude@2".into())),
        ]
    );
}

/// The question stands alone in front of everything, so it says of what and where.
#[test]
fn whoever_is_asked_reads_what_they_sign_out_of_and_on_which_computers() {
    let mut it = All::new(3);
    it.rest();
    for (name, on, asks) in [
        ("Shop", &[MAC][..], "Sign out of Shop on Mac?"),
        ("Shop", &[MAC, ATTIC], "Sign out of Shop on Mac and Attic?"),
        ("Claude Code", &[STUDIO], "Sign out of Claude Code on Studio?"),
        ("everything", &[MAC, STUDIO, ATTIC], "Sign out of everything on all computers?"),
    ] {
        assert_eq!(it.app.desk.asks_sign_out(name, on), asks);
    }
    // Who has one computer hears its name all the same.
    let mut one = All::new(1);
    one.rest();
    assert_eq!(one.app.desk.asks_sign_out("everything", &[MAC]), "Sign out of everything on Mac?");
}

/// An older Nova says nothing of its websites and does not know these words. It hears them when it is a newer one.
#[test]
fn an_older_nova_hears_it_once_it_is_a_newer_one() {
    let mut it = All::new(2);
    it.signs_in(MAC, &["shop.example"], 5);
    it.all[STUDIO].signed = None;
    it.rest();
    let shop = site("shop.example");
    assert_eq!(it.how(&shop), [How::In, How::Unknown]);
    it.app.desk.sign_out(&shop, &[MAC, STUDIO]);
    it.rest();
    assert_eq!((it.how(&shop), it.all[STUDIO].outs_heard), (vec![How::Leaves, How::Unknown], 0));
    it.goes_off(STUDIO);
    it.signs_in(STUDIO, &["shop.example"], 5);
    it.comes_on(STUDIO);
    assert_eq!((it.how(&shop), it.all[STUDIO].outs_heard), (vec![How::Leaves, How::Leaves], 1));
}

/// The one here would refuse it, and the press were lost. Each that knows these words keeps them for all.
#[test]
fn a_press_with_an_older_engine_here_goes_to_one_that_knows_it() {
    let mut it = All::new(3);
    it.all[MAC].signed = None;
    it.signs_in(ATTIC, &["shop.example"], 5);
    it.rest();
    it.goes_off(ATTIC);
    let shop = site("shop.example");
    it.app.desk.sign_out(&shop, &[ATTIC]);
    it.rest();
    assert_eq!((it.all[MAC].outs_heard, it.outs(STUDIO).len()), (0, 1));
    it.comes_on(ATTIC);
    it.does(ATTIC);
    assert!(it.how(&shop).is_empty(), "{:?}", it.how(&shop));
}

/// The window speaks to the engine here only once that one showed that it knows this, in the time that it is open. What it
/// said an earlier time it may not know any more.
#[test]
fn an_older_engine_here_is_told_nothing_by_the_window() {
    let mut it = All::new(1);
    it.signs_in(MAC, &["shop.example"], 5);
    it.rest();
    let (said, here, signed) = it.app.desk.signed_here().unwrap();
    assert_eq!((here, &signed.sites), (it.all[MAC].me.id, &it.all[MAC].signed.as_ref().unwrap().sites));
    it.signs_in(MAC, &["bank.example"], 6);
    it.rest();
    assert!(it.app.desk.signed_here().unwrap().0 > said, "the window looks at it once more");
    it.app.close_and_open(&mut it.all);
    it.all[MAC].signed = None;
    it.rest();
    assert_eq!(it.how(&site("shop.example")), [How::In], "it is still known");
    assert!(it.app.desk.signed_here().is_none());
}

/// Nova signs out with the command of the maker. Where there is none nobody would ever do it.
#[test]
fn an_agent_without_a_command_for_it_hears_no_word() {
    let mut it = All::new(1);
    let omp = AgentInfo { can: Can::default(), ..agent("omp", "OMP", Some(true)) };
    it.all[MAC].agents = vec![agent("codex", "Codex", Some(true)), omp];
    it.rest();
    for name in ["codex", "omp"] {
        it.app.desk.sign_out(&What::Agent(name.into()), &[MAC]);
    }
    it.rest();
    assert_eq!(it.says(), ["Codex: [Leaves]", "OMP: [In]"]);
}

/// A session of somebody else that one is a guest in is no computer of the person.
#[test]
fn nobody_else_hears_of_it() {
    let mut it = All::new(1);
    let mut guest = Engine::new("Ada", 21);
    (guest.calm, guest.room, guest.signed) = (true, true, Some(Signed::default()));
    it.all.push(guest);
    it.app = App::here(2, 1);
    it.signs_in(MAC, &["shop.example"], 5);
    it.signs_in(STUDIO, &["bank.example"], 5);
    it.rest();
    assert_eq!(it.says(), ["shop.example: [In]"]);
    it.app.desk.sign_out(&site("shop.example"), &[MAC]);
    it.rest();
    assert_eq!((it.all[MAC].outs_heard, it.all[STUDIO].outs_heard), (1, 0));
}

/// What each computer said last and what one pressed are there again after Nova started anew, also when it was killed.
#[test]
fn it_is_known_after_a_start() {
    let mut it = All::new(2);
    it.signs_in(STUDIO, &["shop.example"], 5);
    it.rest();
    it.goes_off(STUDIO);
    it.app.close_and_open(&mut it.all);
    it.rest();
    let shop = site("shop.example");
    assert_eq!(it.how(&shop), [How::Out, How::In]);
    // The press is on the disk before the engine has heard it.
    it.goes_off(MAC);
    it.app.desk.sign_out(&shop, &[STUDIO]);
    it.rest();
    it.app.die();
    it.rest();
    assert_eq!(it.how(&shop), [How::Out, How::Leaves]);
    it.comes_on(MAC);
    it.comes_on(STUDIO);
    assert_eq!((it.outs(MAC).len(), it.outs(STUDIO)), (1, it.outs(MAC)));
}

fn models(all: &[(&str, &str)]) -> Vec<ModelInfo> {
    let one = |(id, label): &(&str, &str)| ModelInfo {
        id: (*id).into(),
        label: (*label).into(),
        efforts: vec![],
        usual: None,
        is: None,
    };
    all.iter().map(one).collect()
}

/// "I just signed out and it did not propagate." Who signs out at one computer hears on which others it counts as well: where
/// somebody is in, or where nobody knows that.
#[test]
fn a_sign_out_at_one_computer_counts_where_somebody_is_in_as_well() {
    let mut it = All::new(3);
    for at in [MAC, STUDIO] {
        it.signs_in(at, &["shop.example"], 5);
    }
    let claude = |all: &[(&str, &str, Option<bool>)]| AgentInfo {
        accounts: accounts(all),
        ..agent("claude", "Claude Code", Some(true))
    };
    let omp = |all: &[(&str, &str)]| AgentInfo {
        can: Can::default(),
        models: models(all),
        ..agent("omp", "OMP", Some(true))
    };
    let (gpt, opus) = (("openai-codex/gpt", "ChatGPT / GPT"), ("anthropic/opus", "Claude / Opus"));
    it.all[MAC].agents = vec![
        agent("codex", "Codex", Some(true)),
        claude(&[("", "Work", Some(true)), ("2", "Home", Some(true))]),
        omp(&[gpt, opus]),
    ];
    let there = [("", "Home", Some(true)), ("2", "Shop", None), ("3", "Work", Some(true))];
    // Each account has its own command, whatever the agent says of itself. One there has none.
    let mut there = AgentInfo { can: Can::default(), ..claude(&there) };
    there.accounts.as_mut().unwrap().all[2].sign_out.clear();
    it.all[STUDIO].agents = vec![agent("codex", "Codex", None), there, omp(&[gpt])];
    let by_key = ("openai-codex/gpt", "ChatGPT by key / GPT");
    it.all[ATTIC].agents =
        vec![agent("codex", "Codex", Some(false)), claude(&[("", "Work", Some(false))]), omp(&[by_key])];
    let ids: Vec<_> = (0..3).map(|at| it.all[at].me.id).collect();
    let linear: Vec<_> = (0..2).map(|_| service("Linear", Some(Login::Saved), &[], Works::Yes)).collect();
    for (at, one) in [MAC, STUDIO].into_iter().zip(&linear) {
        it.all[at].write(rows(std::slice::from_ref(one)), vec![]);
    }
    it.rest();
    let account = |id: &str| it.app.desk.account_at(MAC, "claude", id);
    let (work, home) = (account(""), account("2"));
    let plan = |id: &str| What::Plan("omp".into(), id.into());
    for (what, others, of) in [
        (site("shop.example"), &[STUDIO][..], Some(OutOf::Site("shop.example".into()))),
        (What::Agent("codex".into()), &[STUDIO], Some(OutOf::Account("codex".into()))),
        // By what the person calls it, wherever it stands in the list there.
        (home, &[STUDIO], Some(OutOf::Account("claude".into()))),
        (work, &[], None),
        (plan("openai-codex"), &[STUDIO], Some(OutOf::Plan("omp".into(), "openai-codex".into()))),
        (plan("anthropic"), &[], None),
        // Its program has no command for all of it.
        (What::Agent("omp".into()), &[], None),
        (What::Server(linear[0].id), &[STUDIO], Some(OutOf::Service(linear[1].id))),
    ] {
        assert_eq!(it.app.desk.in_too(&what, MAC), others, "{what:?}");
        let Some(of) = of else { continue };
        it.app.desk.sign_out(&what, others);
        it.rest();
        let said = it.outs(STUDIO).into_iter().filter(|it| it.waits() && it.of == of && it.on == ids[STUDIO]).count();
        assert_eq!(said, 1, "{what:?}");
    }
    assert_eq!(it.app.desk.in_too(&site("shop.example"), STUDIO), [MAC], "it was pressed for that one");
}

/// The accounts of Claude Code on one computer, in order: what the person calls each, and whose it is where its program says
/// that. Without a name it is called by its number.
fn has(it: &mut All, at: usize, all: &[(&str, Option<u16>)]) {
    let id = |n: usize| if n == 0 { String::new() } else { (n + 1).to_string() };
    let of = |n, name: &str| (id(n), if name.is_empty() { unnamed(&id(n)) } else { name.to_owned() });
    let named: Vec<_> = all.iter().enumerate().map(|(n, (name, _))| of(n, name)).collect();
    let in_all: Vec<_> = named.iter().map(|(id, name)| (&**id, &**name, Some(true))).collect();
    it.all[at].agents = vec![AgentInfo { accounts: accounts(&in_all), ..agent("claude", "Claude Code", Some(true)) }];
    // Once it is there it was asked already.
    it.app.desk.look_again();
    it.rest();
}

/// Whose they are stands beside what is used of their plans.
fn says_whose(it: &mut All, at: usize, all: &[(&str, Option<u16>)]) {
    let used = |(n, (_, of)): (usize, &(&str, Option<u16>))| health::Used {
        agent: account_key("claude", &if n == 0 { String::new() } else { (n + 1).to_string() }),
        of: *of,
        ..health::Used::default()
    };
    let road = it.app.road(at);
    it.app.desk.hear(&road, Down::Plans(all.iter().enumerate().map(used).collect()));
}

/// Found by a reader, 2 January: "Sign out" at the only account here signed out of Work and of Home there. Each computer has to
/// find the account that was meant, and where nobody can say which one that is all of them stay.
#[test]
fn a_sign_out_of_one_account_leaves_every_other_one_in() {
    let (first, second) = ("claude", "claude@2");
    for (ours, pressed, theirs, out) in [
        (&[("", None)][..], "", &[("Work", None), ("Home", None)][..], &[][..]),
        (&[("", None)], "", &[("", None), ("", None)], &[]),
        (&[("", None)], "", &[("", None)], &[first]),
        // Who is in there says the same on every computer, whatever they are called.
        (&[("", Some(7))], "", &[("Work", Some(8)), ("Home", Some(7))], &[second]),
        (&[("", Some(7))], "", &[("", Some(8))], &[]),
        (&[("Work", Some(7)), ("Home", Some(8))], "2", &[("Work", Some(8)), ("Home", Some(7))], &[first]),
        // Else the name that the person gave.
        (&[("Work", None)], "", &[("Home", None), ("Work", Some(8))], &[second]),
        (&[("Work", None)], "", &[("Home", None)], &[]),
        (&[("Work", None)], "", &[("", None)], &[first]),
        (&[("Work", None), ("Home", None)], "2", &[("", None)], &[]),
        (&[("", None), ("", None)], "2", &[("", None), ("", None)], &[]),
        (&[("Work", None)], "", &[("Work", None), ("Work", None)], &[]),
    ] {
        let mut it = All::new(2);
        has(&mut it, MAC, ours);
        has(&mut it, STUDIO, theirs);
        let whose = |it: &mut All| [(MAC, ours), (STUDIO, theirs)].map(|(at, all)| says_whose(it, at, all));
        whose(&mut it);
        let (case, what) = (format!("{ours:?} and {theirs:?}"), it.app.desk.account_at(MAC, "claude", pressed));
        assert_eq!(it.app.desk.in_too(&what, MAC).len(), out.len(), "{case}");
        it.app.desk.sign_out(&what, &[STUDIO]);
        it.rest();
        let said: Vec<_> = it.outs(STUDIO).into_iter().map(|it| it.of).collect();
        whose(&mut it);
        assert_eq!(said, out.iter().map(|it| OutOf::Account((*it).into())).collect::<Vec<_>>(), "{case}");
        assert!(it.app.desk.in_too(&what, MAC).is_empty(), "it was said already: {case}");
    }
}

#[test]
fn default_account_names_are_only_identity_on_the_computer_where_pressed() {
    let mut it = All::new(2);
    for at in [MAC, STUDIO] {
        has(&mut it, at, &[("", None), ("", None)]);
    }
    let what = it.app.desk.account_at(MAC, "claude", "2");
    assert!(it.app.desk.in_too(&what, MAC).is_empty());
    it.app.desk.sign_out(&what, &[MAC, STUDIO]);
    it.rest();
    assert_eq!(it.outs(MAC).iter().map(|it| &it.of).collect::<Vec<_>>(), [&OutOf::Account("claude@2".into())]);
    assert!(it.outs(MAC).iter().all(|out| out.on == it.all[MAC].me.id));
    assert_eq!(it.outs(STUDIO), it.outs(MAC), "both computers keep the same ledger, with only Mac as the target");
}

/// It said "on all computers", and on one of them another account stays.
#[test]
fn the_question_names_the_computers_where_another_account_stays() {
    let mut it = All::new(3);
    has(&mut it, MAC, &[("", None)]);
    has(&mut it, STUDIO, &[("", None)]);
    has(&mut it, ATTIC, &[("Work", None), ("Home", None)]);
    let what = it.app.desk.account_at(MAC, "claude", "");
    let on = it.app.desk.asks_on(&what, MAC);
    assert_eq!(it.app.desk.asks_sign_out("Claude Code", &on), "Sign out of Claude Code on Mac and Studio?");
    // Who is out there already is no reason to name them all.
    it.all[ATTIC].agents = vec![agent("claude", "Claude Code", Some(false))];
    it.app.desk.look_again();
    it.rest();
    let on = it.app.desk.asks_on(&what, MAC);
    assert_eq!(it.app.desk.asks_sign_out("Claude Code", &on), "Sign out of Claude Code on all computers?");
}

/// Of one that never said it, as an older Nova, nobody knows that it is out. A session of somebody else is no computer of theirs.
#[test]
fn who_did_not_say_it_is_asked_too_and_nobody_else_is() {
    let mut it = All::new(2);
    it.all[STUDIO].signed = None;
    let mut guest = Engine::new("Ada", 21);
    (guest.calm, guest.room, guest.signed) = (true, true, Some(Signed::default()));
    it.all.push(guest);
    it.app = App::here(3, 1);
    it.signs_in(MAC, &["shop.example"], 5);
    it.signs_in(ATTIC, &["shop.example"], 5);
    it.rest();
    let shop = site("shop.example");
    assert_eq!(it.app.desk.in_too(&shop, MAC), [STUDIO]);
    assert!(it.app.desk.in_too(&shop, ATTIC).is_empty(), "what stands there is not theirs");
    it.app.desk.sign_out(&shop, &[STUDIO]);
    it.rest();
    assert_eq!(it.app.desk.says_later(&shop).as_deref(), Some("Signs out on Studio after its update"));
}

/// No engine signs an agent out under a session that works with it.
#[test]
fn a_row_says_that_an_agent_signs_out_after_its_work() {
    let mut it = All::new(2);
    it.all[STUDIO].agents = vec![agent("codex", "Codex", Some(true))];
    let space = it.all[STUDIO].space("shop");
    let pay = it.all[STUDIO].thread(space, "Pay");
    it.all[STUDIO].change(pay, |t| {
        t.at_it = Some(Pick { agent: "codex".into(), model: None, effort: None });
        t.mark = Mark::Working { work: Work::Think };
    });
    it.rest();
    let codex = What::Agent("codex".into());
    it.app.desk.sign_out(&codex, &[STUDIO]);
    it.rest();
    assert_eq!(it.app.desk.says_later(&codex).as_deref(), Some("Signs out on Studio when its work is done"));
    it.all[STUDIO].change(pay, |t| t.mark = Mark::Seen);
    it.rest();
    assert_eq!(it.app.desk.says_later(&codex).as_deref(), Some("Signs out on Studio"));
}

/// The press was here, and there it comes later. Until then the row says so.
#[test]
fn a_row_says_which_computer_has_still_to_sign_out() {
    let mut it = All::new(3);
    let (shop, codex) = (site("shop.example"), What::Agent("codex".into()));
    for at in [MAC, STUDIO, ATTIC] {
        it.signs_in(at, &["shop.example"], 5);
        it.all[at].agents = vec![agent("codex", "Codex", Some(true))];
    }
    it.rest();
    assert_eq!(it.app.desk.says_later(&shop), None);
    it.goes_off(STUDIO);
    it.app.desk.sign_out(&shop, &[MAC, STUDIO]);
    it.does(MAC);
    assert_eq!(it.app.desk.says_later(&shop).as_deref(), Some("Signs out on Studio when it's back online"));
    assert_eq!(it.app.desk.says_later(&codex), None, "of that nobody said anything");
    it.goes_off(ATTIC);
    it.app.desk.sign_out(&shop, &[ATTIC]);
    it.rest();
    assert_eq!(
        it.app.desk.says_later(&shop).as_deref(),
        Some("Signs out on Studio and Attic when they're back online")
    );
    it.comes_on(STUDIO);
    let says = it.app.desk.says_later(&shop);
    assert_eq!(says.as_deref(), Some("Signs out on Attic when it's back online, on Studio"));
    it.does(STUDIO);
    assert_eq!(it.app.desk.says_later(&shop).as_deref(), Some("Signs out on Attic when it's back online"));
    it.app.desk.keep_in(&shop, &[ATTIC]);
    it.rest();
    assert_eq!(it.app.desk.says_later(&shop), None, "they took it back");
}
