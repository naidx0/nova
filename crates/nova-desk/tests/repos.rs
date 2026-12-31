//! A link to a repository in a box: what the line over it says, and what one press does.
use nova_desk::{
    Desk, HERE, Out, View,
    repos::{RepoIs, RepoLine},
};
use nova_model::{
    repos::{RepoGoes, RepoPlace},
    *,
};

const LINK: &str = "https://github.com/acme/shop";
const NOW: Ms = 1_750_000_000_000;

struct Place {
    d: Desk,
    now: Ms,
    /// What the engine was told and has not answered.
    acts: Vec<Do>,
    asked: Vec<(u64, String, Option<String>)>,
}

impl Place {
    fn new() -> Self {
        let mut it = Self { d: Desk::open([], NOW, [9; 16]), now: NOW, acts: vec![], asked: vec![] };
        let host = Host {
            id: HostId::new(),
            name: "Here".into(),
            system: "test".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        it.d.link(HERE);
        it.d.hear(HERE, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        it.d.make_project(0, "Work", None);
        it.hears();
        it.acts.clear();
        it
    }

    fn hears(&mut self) {
        for out in self.d.take() {
            match out {
                Out::Say { up: Up::Get { id, get: Get::Repo { link, into } }, .. } => self.asked.push((id, link, into)),
                Out::Say { up: Up::Do(it), .. } => self.acts.push(it),
                _ => {}
            }
        }
    }

    fn says(&mut self, place: RepoPlace) {
        self.hears();
        for (id, ..) in std::mem::take(&mut self.asked) {
            self.d.hear(HERE, Down::Got { id, got: Ok(Got::Repo(place.clone())) });
        }
    }

    fn later(&mut self, by: Ms) {
        self.now += by;
        self.d.time(self.now);
        self.hears();
    }

    fn new_tab(&mut self) -> ThingId {
        self.d.new_tab(nova_desk::Strip::Agent)
    }

    fn line(&self, thing: ThingId) -> (String, RepoIs) {
        let RepoLine { name, says, is, .. } = self.d.repo_line(thing).expect("a line");
        (format!("{name}: {says}"), is)
    }

    /// The one act that gets it.
    fn brings(&mut self) -> (ActId, WorkspaceId, ThingId, String, String) {
        self.hears();
        let one = self.acts.iter().position(|it| matches!(it.act, Act::BringRepo { .. })).expect("it is asked for");
        let Do { id, act: Act::BringRepo { id: project, thing, link, into, .. } } = self.acts.remove(one) else {
            panic!()
        };
        (id, project, thing, link, into)
    }
}

fn lies(folder: Option<&str>, there: bool) -> RepoPlace {
    RepoPlace { folder: folder.map(str::to_owned), there, ..RepoPlace::default() }
}

#[test]
fn a_link_alone_in_the_box_gets_a_line_and_nothing_is_fetched_by_itself() {
    let mut p = Place::new();
    let tab = p.new_tab();
    for none in ["", "look at https://github.com/acme/shop", "https://github.com/acme/shop/tree/main", "shop"] {
        p.d.typed(tab, none);
        p.hears();
        assert_eq!((p.d.repo_line(tab), p.asked.len()), (None, 0), "{none}");
    }
    p.d.typed(tab, LINK);
    assert_eq!(p.d.repo_line(tab), None, "nobody knows yet where it lies");
    p.says(lies(None, false));
    assert_eq!(p.line(tab), ("acme/shop: As a project of yours".into(), RepoIs::Asks));
    p.d.bring_repo(tab);
    p.hears();
    assert!(p.acts.is_empty(), "first somebody says where");

    p.d.repos_go_into("/Users/me/Projects");
    p.hears();
    assert_eq!(p.asked[0].2.as_deref(), Some("/Users/me/Projects"));
    p.says(lies(Some("/Users/me/Projects/shop"), false));
    assert_eq!(p.line(tab), ("acme/shop: Goes into ~/Projects/shop".into(), RepoIs::Ready));
    p.d.typed(tab, &format!("{LINK}/pull/482"));
    p.says(lies(Some("/Users/me/Projects/shop-482"), false));
    assert_eq!(p.line(tab).0, "acme/shop: Pull request 482, goes into ~/Projects/shop-482");
    p.d.typed(tab, &format!("{LINK}/issues/7"));
    p.says(lies(Some("/Users/me/Projects/shop"), true));
    assert_eq!(p.line(tab), ("acme/shop: Issue 7, is in ~/Projects/shop".into(), RepoIs::There));
    assert!(p.acts.is_empty(), "nobody pressed");
}

#[test]
fn it_says_how_far_it_is_and_the_new_session_stands_where_the_link_was() {
    let mut p = Place::new();
    let tab = p.new_tab();
    p.d.repos_go_into("/work");
    p.d.typed(tab, LINK);
    p.says(lies(Some("/work/shop"), false));
    p.d.bring_repo(tab);
    p.d.bring_repo(tab);
    let (id, project, new, link, into) = p.brings();
    assert_eq!((&*link, &*into, p.acts.len()), (LINK, "/work", 0), "two presses are one");
    assert_eq!(p.line(tab), ("acme/shop: On its way".into(), RepoIs::Goes(0)));
    p.later(500);
    let far = RepoPlace { goes: Some(RepoGoes { id: project, far: 45 }), ..lies(Some("/work/shop"), false) };
    p.says(far);
    assert_eq!(p.line(tab), ("acme/shop: On its way, 45%".into(), RepoIs::Goes(45)));
    p.later(100);
    assert!(p.asked.is_empty(), "not at every turn");
    p.later(400);
    assert_eq!(p.asked.len(), 1);

    p.d.hear(HERE, Down::Done { id, outcome: Outcome::Ok });
    assert_eq!(p.d.front(), View::Thing(new));
    assert!(!p.d.has_tab(View::New(tab)), "it stands there in its place");
    p.later(60_000);
    p.asked.clear();
    p.later(60_000);
    assert!(p.asked.is_empty(), "nobody asks on");
}

#[test]
fn a_stop_says_nothing_more_and_what_went_wrong_stands_in_the_line() {
    let mut p = Place::new();
    let tab = p.new_tab();
    p.d.repos_go_into("/work");
    p.d.typed(tab, LINK);
    p.says(lies(Some("/work/shop"), false));
    p.d.bring_repo(tab);
    let (id, project, ..) = p.brings();
    p.d.stop_repo(tab);
    p.hears();
    assert!(p.acts.iter().any(|it| it.act == Act::StopRepo { id: project }));
    let no = |code, words: &str| Outcome::No(No { code, words: words.into() });
    p.d.hear(HERE, Down::Done { id, outcome: no(NoCode::Late, "It was stopped.") });
    p.says(lies(Some("/work/shop"), false));
    assert_eq!(p.line(tab), ("acme/shop: Goes into /work/shop".into(), RepoIs::Ready));
    assert_eq!(p.d.paper(tab).text, LINK, "the link is still there");

    p.d.bring_repo(tab);
    let (id, ..) = p.brings();
    p.d.hear(HERE, Down::Done { id, outcome: no(NoCode::Failed, "There is no such repository.") });
    p.says(lies(Some("/work/shop"), false));
    let line = p.d.repo_line(tab).unwrap();
    assert_eq!((&*line.says, line.is, line.failed), ("There is no such repository.", RepoIs::Ready, true));
    p.d.bring_repo(tab);
    p.brings();
    assert_eq!(p.line(tab).1, RepoIs::Goes(0), "and it is tried again");
}

/// Whoever wrote something else meanwhile is not taken away from it.
#[test]
fn who_went_on_to_something_else_stays_there() {
    let mut p = Place::new();
    let tab = p.new_tab();
    p.d.repos_go_into("/work");
    p.d.typed(tab, LINK);
    p.says(lies(Some("/work/shop"), false));
    p.d.bring_repo(tab);
    let (id, ..) = p.brings();
    p.d.typed(tab, "Something else");
    p.d.hear(HERE, Down::Done { id, outcome: Outcome::Ok });
    assert_eq!((p.d.front(), p.d.paper(tab).text), (View::New(tab), "Something else"));
}

/// The folder for them was deleted. It is asked for again, and nothing is made anywhere else.
#[test]
fn a_folder_that_is_gone_is_asked_for_again() {
    let mut p = Place::new();
    let tab = p.new_tab();
    p.d.repos_go_into("/work");
    p.d.typed(tab, LINK);
    p.hears();
    let (id, ..) = p.asked.remove(0);
    let no = No { code: NoCode::Invalid, words: "This folder is not there. Choose another one.".into() };
    p.d.hear(HERE, Down::Got { id, got: Err(no) });
    p.hears();
    assert_eq!(p.asked.last().unwrap().2, None);
    p.says(lies(None, false));
    assert_eq!(p.line(tab).1, RepoIs::Asks);
}
