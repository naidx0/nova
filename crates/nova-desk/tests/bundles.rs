//! Groups of tabs in the browser.
#![allow(clippy::unwrap_used)]

use crate::world::*;
use nova_desk::*;
use nova_model::*;

struct Stage {
    app: App,
    pc: Vec<Engine>,
}

/// A session, and five pages of the web in tabs of their own: a, b, c, d and e. The last one is in front.
fn stage() -> (Stage, [ThingId; 5]) {
    let mut pc = vec![Engine::new("PC", 7)];
    pc[0].calm = true;
    let space = pc[0].space("Work");
    pc[0].thread(space, "Shop");
    let mut s = Stage { app: App::new(1, 7), pc };
    s.rest();
    let pages = ["a", "b", "c", "d", "e"].map(|name| {
        let page = s.app.desk.new_tab(Strip::Browser);
        let kind = Kind::Page { url: format!("https://{name}.example/"), profile: Profile::Mine };
        s.app.desk.start(page, kind, name);
        s.rest();
        // The next one is made later, as with a person.
        s.pc[0].now += 1000;
        page
    });
    (s, pages)
}

impl Stage {
    fn rest(&mut self) {
        self.app.settle(&mut self.pc, &mut Rng(7));
    }

    fn tab(&self, page: ThingId) -> TabId {
        self.app.desk.tabs().iter().find(|it| it.main == View::Thing(page)).unwrap().id
    }

    fn does(&mut self, does: impl FnOnce(&mut Desk)) {
        does(&mut self.app.desk);
        self.rest();
    }

    /// The pages in the strip: `a (b c) d`, and `[` for one that is folded, with what still shows of it.
    fn strip(&self) -> String {
        let desk = &self.app.desk;
        let mut words: Vec<String> = vec![];
        let mut last = None;
        for tab in desk.tabs().iter().filter(|it| it.strip == Strip::Browser) {
            let of = desk.bundle_in(tab.id);
            let shown = if desk.is_away(tab.id) { "" } else { tab.look.name };
            match (&of, last == of) {
                (Some(_), true) => {
                    let group = words.last_mut().unwrap();
                    group.pop();
                    *group += &format!(" {shown})");
                }
                (Some(it), false) => words.push(format!("{}({shown})", it.name)),
                _ => words.push(shown.into()),
            }
            last = of;
        }
        words.join(" ")
    }

    fn kept(&self) -> Vec<String> {
        let all = self.app.desk.kept_bundles();
        let names = |all: &[&Thing]| all.iter().map(|it| &*it.name).collect::<Vec<_>>().join(" ");
        all.iter().map(|(it, pages)| format!("{}: {}", it.name, names(pages))).collect()
    }

    /// A group with these in it.
    fn group(&mut self, name: &str, pages: &[ThingId]) -> Bundle {
        let first = self.tab(pages[0]);
        let new = self.app.desk.new_bundle(first).unwrap();
        self.rest();
        let it = Bundle { name: name.into(), ..new.clone() };
        self.does(|d| d.rename_bundle(&new, it.clone()));
        for page in &pages[1..] {
            let tab = self.tab(*page);
            self.does(|d| d.bundle(tab, Some(&it)));
        }
        it
    }
}

#[test]
fn tabs_in_a_group_stand_together_and_it_folds_to_its_name() {
    let (mut s, [a, _, c, _, e]) = stage();
    let trip = s.group("Trip", &[a, c]);
    assert_eq!(s.strip(), "Trip(a c) b d e");
    s.does(|d| d.fold_bundle(&trip));
    assert_eq!(s.strip(), "Trip( ) b d e");
    // Whoever goes there sees where they are.
    s.does(|d| d.go(View::Thing(c)));
    assert_eq!(s.strip(), "Trip( c) b d e");
    s.does(|d| d.go(View::Thing(e)));
    s.does(|d| d.fold_bundle(&trip));
    assert_eq!(s.strip(), "Trip(a c) b d e");
    // Another one has another colour, and nobody has two groups of one name by accident.
    let first = s.tab(e);
    let new = s.app.desk.new_bundle(first).unwrap();
    s.rest();
    assert!(new.colour != trip.colour && new.name == "New group");
    // At the left are groups of sessions, and none of these.
    assert_eq!(s.app.desk.own_groups(), [""; 0]);
}

#[test]
fn a_group_that_is_closed_is_kept_and_comes_back_whole_on_every_computer() {
    let (mut s, [a, b, c, d, e]) = stage();
    let trip = s.group("Trip", &[d, b, a]);
    assert_eq!(s.strip(), "c Trip(d b a) e");
    s.does(|desk| desk.close_bundle(&trip));
    assert_eq!((s.strip(), s.kept()), ("c e".into(), vec!["Trip: d b a".to_owned()]));
    // One that never saw it, as on another computer.
    let mut other = Stage { app: App::new(1, 9), pc: std::mem::take(&mut s.pc) };
    other.rest();
    assert_eq!(other.kept(), ["Trip: a b d"]);
    other.does(|desk| desk.open_bundle(&trip));
    assert_eq!((other.strip(), other.kept().len()), ("Trip(a b d)".into(), 0));
    s.pc = std::mem::take(&mut other.pc);
    s.does(|desk| desk.open_bundle(&trip));
    let strip = s.strip();
    assert!(strip.contains("Trip(d b a)") && strip.len() == "c Trip(d b a) e".len(), "{strip}");
    assert_eq!(s.app.desk.front(), View::Thing(d));
    assert_eq!(s.kept(), [""; 0]);
    _ = (c, e);
}

#[test]
fn a_tab_goes_into_a_group_and_out_of_it_with_the_hand() {
    let (mut s, [a, b, c, d, e]) = stage();
    s.group("Trip", &[a, b, c]);
    let [ta, tb, td, te] = [a, b, d, e].map(|it| s.tab(it));
    // Between two of them.
    s.does(|desk| desk.put_down(Hold::Tab(te), Onto::Strip(Some(tb))));
    assert_eq!(s.strip(), "Trip(a e b c) d");
    // Within it nothing changes but the order.
    s.does(|desk| desk.put_down(Hold::Tab(ta), Onto::Strip(Some(tb))));
    assert_eq!(s.strip(), "Trip(e a b c) d");
    // Out of it.
    s.does(|desk| desk.put_down(Hold::Tab(tb), Onto::Strip(None)));
    assert_eq!(s.strip(), "Trip(e a c) d b");
    // Beside it is not in it.
    s.does(|desk| desk.put_down(Hold::Tab(tb), Onto::Strip(Some(td))));
    assert_eq!(s.strip(), "Trip(e a c) b d");
}

#[test]
fn a_tab_that_is_let_go_at_the_edge_of_a_group_is_in_it_and_beside_that_edge_it_is_not() {
    let (mut s, [a, b, c, d, e]) = stage();
    s.group("Trip", &[a, b]);
    let [ta, tb, tc, td, te] = [a, b, c, d, e].map(|it| s.tab(it));
    s.does(|desk| desk.put_in_bundle(td, tb, Some(tc)));
    assert_eq!(s.strip(), "Trip(a b d) c e");
    s.does(|desk| desk.put_in_bundle(te, ta, Some(ta)));
    assert_eq!(s.strip(), "Trip(e a b d) c");
    s.does(|desk| desk.put_down(Hold::Tab(td), Onto::Strip(Some(tc))));
    assert_eq!(s.strip(), "Trip(e a b) d c");
    s.does(|desk| desk.put_down(Hold::Tab(te), Onto::Strip(Some(ta))));
    assert_eq!(s.strip(), "e Trip(a b) d c");
}

/// Both kinds have their name in the same place of a row, and an index counts them.
#[test]
fn a_group_of_tabs_is_never_among_the_groups_at_the_left() {
    let (mut s, [a, b, ..]) = stage();
    let shop = s.app.desk.threads()[0];
    s.does(|d| d.put_in_group(shop, Some("Launch")));
    let trip = s.group("Trip", &[a, b]);
    assert_eq!(s.app.desk.own_groups(), ["Launch"]);
    s.does(|d| d.close_bundle(&trip));
    assert_eq!(s.app.desk.own_groups(), ["Launch"], "nor one that is kept");
    s.does(|d| d.put_in_group(shop, None));
    // One at the left stays when its last session leaves it.
    assert_eq!(s.app.desk.own_groups(), ["Launch"]);
}

#[test]
fn one_page_that_is_closed_leaves_its_group_and_the_last_one_keeps_it() {
    let (mut s, [a, b, ..]) = stage();
    let trip = s.group("Trip", &[a, b]);
    let [ta, tb] = [a, b].map(|it| s.tab(it));
    s.does(|d| d.close_tab(ta));
    assert_eq!((s.strip(), s.kept().len()), ("Trip(b) c d e".into(), 0));
    s.does(|d| d.close_tab(tb));
    assert_eq!(s.kept(), ["Trip: b"]);
    // Gone for good, and the page with it out of the list.
    s.does(|d| d.drop_bundle(&trip));
    assert_eq!(s.kept(), [""; 0]);
}

#[test]
fn a_group_is_moved_as_one_and_never_into_another() {
    let (mut s, [a, b, c, d, e]) = stage();
    s.group("Trip", &[a, b]);
    s.group("Work", &[c, d]);
    let [ta, td, te] = [a, d, e].map(|it| s.tab(it));
    s.does(|desk| desk.put_down(Hold::Bundle(ta), Onto::Strip(None)));
    assert_eq!(s.strip(), "Work(c d) e Trip(a b)");
    s.does(|desk| desk.put_down(Hold::Bundle(ta), Onto::Strip(Some(td))));
    assert_eq!(s.strip(), "Trip(a b) Work(c d) e");
    s.does(|desk| desk.put_down(Hold::Bundle(td), Onto::Strip(Some(td))));
    assert_eq!(s.strip(), "Trip(a b) Work(c d) e");
    s.does(|desk| desk.put_down(Hold::Bundle(ta), Onto::Strip(Some(te))));
    assert_eq!(s.strip(), "Work(c d) Trip(a b) e");
}

#[test]
fn what_a_page_of_a_group_opens_is_in_that_group() {
    let (mut s, [a, b, ..]) = stage();
    s.group("Trip", &[a]);
    for (from, name) in [(a, "map"), (b, "other")] {
        s.does(|d| _ = d.page_from(from, format!("https://{name}.example/"), name, true));
    }
    assert_eq!(s.strip(), "Trip(a map) b other c d e");
}

/// Read an hour with 25 tabs: a link that opened behind stood at place 26, and the row shows eleven.
#[test]
fn what_a_page_opens_stands_beside_it_one_after_the_other() {
    let (mut s, [a, b, _, d, _]) = stage();
    let page = |name: &str| Kind::Page { url: format!("https://{name}.example/"), profile: Profile::Mine };
    s.does(|desk| desk.go(View::Thing(b)));
    // With the middle button, twice, and once by the page itself.
    for name in ["one", "two"] {
        s.does(|desk| {
            let stands = desk.opens_in_a_tab(false);
            desk.page_as_tab(b, page(name), name);
            desk.opened_in_a_tab(stands);
        });
    }
    s.does(|desk| _ = desk.page_from(b, "https://three.example/".into(), "three", true));
    assert_eq!(s.strip(), "a b one two three c d e");
    assert_eq!(s.app.desk.front(), View::Thing(b), "one stays where one is");
    // What one of them opens stands beside that one, and the next of the first still behind all of them.
    let two = s.app.desk.tabs().iter().find(|it| it.look.name == "two").unwrap().main.thing().unwrap();
    s.does(|desk| _ = desk.page_from(two, "https://deep.example/".into(), "deep", true));
    s.does(|desk| _ = desk.page_from(b, "https://four.example/".into(), "four", true));
    assert_eq!(s.strip(), "a b one two deep three four c d e");
    // In front it stands there too, and so does what another page opens.
    s.does(|desk| desk.go(View::Thing(d)));
    s.does(|desk| desk.page_as_tab(d, page("front"), "front"));
    assert_eq!(s.strip(), "a b one two deep three four c d front e");
    // One that the person carried away is no neighbour any more.
    let (one, first) = (s.tab(b), s.tab(a));
    s.does(|desk| desk.put_down(Hold::Tab(one), Onto::Strip(Some(first))));
    s.does(|desk| _ = desk.page_from(b, "https://five.example/".into(), "five", true));
    assert_eq!(s.strip(), "b five a one two deep three four c d front e");
    // A new tab that nobody opened from a page stands at the end, as ever.
    s.does(|desk| {
        let new = desk.new_tab(Strip::Browser);
        desk.start(new, Kind::Page { url: "https://last.example/".into(), profile: Profile::Mine }, "last");
    });
    assert!(s.strip().ends_with(" e last"), "{}", s.strip());
}

#[test]
fn a_folded_browser_group_keeps_its_order_and_colour_after_restart() {
    let (mut s, [a, b, _, d, _]) = stage();
    let trip = s.group("Trip", &[d, b, a]);
    s.does(|desk| desk.fold_bundle(&trip));
    s.app.close_and_open(&mut s.pc);
    s.rest();
    assert!(s.app.desk.is_folded(&trip));
    assert_eq!(s.app.desk.bundled(&trip), [d, b, a].map(|page| s.tab(page)));
    s.does(|desk| desk.close_bundle(&trip));
    s.app.close_and_open(&mut s.pc);
    s.rest();
    assert_eq!(s.kept(), ["Trip: d b a"]);
}
