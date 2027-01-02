//! All of a session goes on at another computer: what is said before the press, and what stands over the box afterwards.

use crate::world::{App, Engine, Rng};
use nova_desk::leaving::Way;
use nova_desk::relay::Next;
use nova_desk::{Desk, View};
use nova_model::{Elsewhere, Host, HostId, Kind, Leaving, Mark, Pick, Place, ThingId, Work};

fn way(host: HostId, name: &str, says: &str, stays: &str, goes: bool) -> Way {
    Way { host, name: name.into(), says: says.into(), stays: stays.into(), along: String::new(), plan: false, goes }
}

fn over(desk: &Desk, id: ThingId) -> Option<(String, String, Next)> {
    desk.stands_at(id).map(|it| (it.head, it.says, it.next))
}

struct Pair {
    app: App,
    hosts: [Engine; 2],
    rng: Rng,
    id: ThingId,
    studio: Host,
}

impl Pair {
    fn new() -> Self {
        let mut desk = Engine::new("Desk", 7);
        desk.calm = true;
        let space = desk.space("Shop");
        let id = desk.thread(space, "Order form");
        let kind = Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: None, effort: None }) };
        desk.change(id, |it| (it.kind, it.mark) = (kind, Mark::Seen));
        let mut it = Self {
            app: App::new(2, 1),
            hosts: [desk, Engine::new("Studio", 8)],
            rng: Rng(1),
            id,
            studio: Host {
                id: HostId::new(),
                name: "Studio".into(),
                system: "macos".into(),
                laptop: false,
                made: None,
                version: "1".into(),
            },
        };
        it.settle();
        it.app.desk.go(View::Thing(id));
        it.settle();
        it
    }

    fn settle(&mut self) {
        self.app.settle(&mut self.hosts, &mut self.rng);
    }

    fn goes(&mut self, way: Option<Leaving>, to: ThingId) {
        let host = self.studio.clone();
        let goes = way.map(|way| Box::new(Elsewhere { host, nick: None, thing: to, way }));
        self.hosts[0].change(self.id, |it| it.elsewhere = goes);
        self.settle();
    }
}

/// What stands in the way there, and what stays here, stands under the name before anybody presses.
#[test]
fn where_it_can_go_on_and_what_stays_is_said_before_the_press() {
    let mut it = Pair::new();
    let id = it.id;
    assert!(it.app.desk.can_go_elsewhere(id));
    let (studio, attic, barn) = (it.studio.id, HostId::new(), HostId::new());
    let stays = [".env", "id_rsa", "prod.key"].map(String::from).to_vec();
    it.hosts[0].places = vec![
        Place { stays: stays.clone(), more: 1, ..Place::new(studio, "Studio", None) },
        Place::new(attic, "Attic", Some("away".into())),
        Place { along: vec!["prod.key".into(), ".env".into()], plan: true, ..Place::new(barn, "Barn", None) },
    ];
    it.app.desk.look_elsewhere(id);
    let first = it.app.desk.ways_elsewhere(id).unwrap();
    assert_eq!(
        first.iter().map(|it| (&*it.name, &*it.says, it.goes)).collect::<Vec<_>>(),
        [("Studio", "Connecting", false)]
    );
    it.settle();
    assert_eq!(
        it.app.desk.ways_elsewhere(id).unwrap(),
        [
            way(studio, "Studio", ".env and 3 more won't be moved", ".env, id_rsa, prod.key and 1 more", true),
            way(attic, "Attic", "Away", "", false),
            Way {
                along: "Includes prod.key and 1 more from its commits".into(),
                plan: true,
                ..way(barn, "Barn", "", "", true)
            },
        ]
    );
    it.app.desk.go_elsewhere(id, studio);
    it.settle();
    assert!(matches!(it.hosts[0].left[..], [(of, _, Some(on))] if of == id && on == studio), "{:?}", it.hosts[0].left);
}

/// Of a helper another line speaks, one alone has nowhere to go, and one that went does not go twice.
#[test]
fn only_a_session_of_the_person_goes_and_only_where_there_is_another_computer() {
    let mut it = Pair::new();
    let id = it.id;
    it.hosts[0].change(id, |it| it.from = Some(ThingId::new()));
    it.settle();
    assert!(!it.app.desk.can_go_elsewhere(id), "a helper");
    it.hosts[0].change(id, |it| it.from = None);
    it.settle();
    assert!(it.app.desk.can_go_elsewhere(id));
    it.goes(Some(Leaving::Went), ThingId::new());
    assert!(!it.app.desk.can_go_elsewhere(id), "it went");

    let mut alone = Engine::new("Desk", 7);
    alone.calm = true;
    let space = alone.space("Shop");
    let id = alone.thread(space, "Order form");
    let kind = Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: None, effort: None }) };
    alone.change(id, |it| it.kind = kind);
    let mut app = App::new(1, 1);
    app.settle(&mut [alone], &mut Rng(1));
    assert!(!app.desk.can_go_elsewhere(id), "there is no other");
}

/// While it works it can stay after all. From the moment that all of it is there nobody writes here any more, and one line
/// leads to it.
#[test]
fn over_the_box_stands_where_it_goes_and_then_where_it_went() {
    let mut it = Pair::new();
    let id = it.id;
    let space = it.hosts[1].space("Shop");
    let there = it.hosts[1].thread(space, "Order form");
    it.settle();
    it.hosts[0].change(id, |it| it.mark = Mark::Working { work: Work::Think });
    it.goes(Some(Leaving::Waits), there);
    assert_eq!(over(&it.app.desk, id), Some(("Moving to Studio when it's done".into(), String::new(), Next::Stays)));
    assert!(!it.app.desk.is_left(id), "until then one can write to it");
    it.app.desk.stay_here(id);
    it.settle();
    assert!(matches!(it.hosts[0].left[..], [(of, new, None)] if of == id && new == there), "{:?}", it.hosts[0].left);

    it.hosts[0].change(id, |it| it.mark = Mark::Seen);
    it.goes(Some(Leaving::Goes), there);
    assert_eq!(over(&it.app.desk, id), Some(("Moving to Studio".into(), String::new(), Next::Stays)));
    it.goes(Some(Leaving::Closed), there);
    let says = "Starts as soon as that computer responds".to_owned();
    assert_eq!(over(&it.app.desk, id), Some(("Moving to Studio".into(), says, Next::Back)));
    assert!(it.app.desk.is_left(id));
    it.goes(Some(Leaving::Lost), there);
    let says = "Studio is no longer connected. It may still run there".to_owned();
    assert_eq!(over(&it.app.desk, id), Some(("Moving to Studio".into(), says, Next::Here)));
    assert!(it.app.desk.is_left(id), "nobody writes until the person lets it go on here");
    it.hosts[0].left.clear();
    it.app.desk.stay_here(id);
    it.settle();
    assert!(matches!(it.hosts[0].left[..], [(of, new, None)] if of == id && new == there), "{:?}", it.hosts[0].left);
    it.goes(Some(Leaving::Went), there);
    assert_eq!(over(&it.app.desk, id), Some(("Continued on Studio".into(), String::new(), Next::Leads(Some(there)))));
    it.goes(Some(Leaving::Went), ThingId::new());
    assert_eq!(over(&it.app.desk, id).unwrap().2, Next::Leads(None), "it is not seen from here");
    it.goes(None, there);
    assert_eq!((over(&it.app.desk, id), it.app.desk.is_left(id)), (None, false), "it stayed");
}

/// It goes in the very second in which one types. These words are kept nowhere else, so they stay in sight.
#[test]
fn what_is_still_in_the_box_when_it_goes_stays_in_sight() {
    let mut it = Pair::new();
    let id = it.id;
    it.goes(Some(Leaving::Goes), ThingId::new());
    it.app.desk.typed(id, "half a word");
    it.goes(Some(Leaving::Closed), ThingId::new());
    assert!(it.app.desk.is_left(id) && !it.app.desk.hides_box(id));
    assert_eq!(it.app.desk.paper(id).text, "half a word");
    it.app.desk.typed(id, "");
    assert!(it.app.desk.hides_box(id));
}

/// Two of one name stand in the list, and one sees which of them went.
#[test]
fn in_the_list_the_one_that_was_left_says_where_it_went() {
    let mut it = Pair::new();
    let id = it.id;
    it.hosts[0].change(id, |it| it.line = "The form is shorter".into());
    let says = |it: &Pair| it.app.desk.entry(id).map(|it| (it.line, it.left)).unwrap();
    for (way, left) in [
        (Some(Leaving::Waits), None),
        (Some(Leaving::Goes), Some("Moving to Studio")),
        (Some(Leaving::Closed), Some("Moving to Studio")),
        (Some(Leaving::Lost), Some("Moving to Studio")),
        (Some(Leaving::Went), Some("Continued on Studio")),
        (None, None),
    ] {
        it.goes(way, ThingId::new());
        let wants = (left.unwrap_or("The form is shorter").to_owned(), left.unwrap_or_default().to_owned());
        assert_eq!(says(&it), wants, "{way:?}");
    }
}
