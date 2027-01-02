//! The heads of the list of sessions stand as the person put them by hand: in every window, after a restart and on all of
//! their computers. Who never took one sees the list as it always was.

use nova_desk::Left;
use nova_model::{Act, Mark, Ms, Row as Fact, Sorted, SortedBy, ThingId};

use crate::sees::World;
use crate::world::App;

/// The heads from top to bottom. The line over what is left out is "...".
fn heads_of(app: &App) -> Vec<String> {
    let d = &app.desk;
    let name = |it: &Left| match *it {
        Left::Default { .. } => Some("Default".into()),
        Left::Group(at) => d.group(at).map(|it| it.name.clone()),
        Left::MoreFolders(_) => Some("...".into()),
        _ => None,
    };
    d.left().iter().filter_map(name).collect()
}

fn heads(w: &World) -> Vec<String> {
    heads_of(&w.app)
}

/// "Default" is the empty name.
fn puts(w: &mut World, name: &str, before: Option<&str>) {
    w.app.desk.put_head(name, before);
    w.act();
}

/// One session in Default, and three groups of the person. The folder here is called "Shop", so none of them is.
fn world(computers: usize) -> World {
    let mut w = World::new(computers);
    for at in 0..computers {
        w.all[at].make_nova();
        w.app.link_anew(&mut w.all, at);
    }
    w.thread(0, "Open");
    for name in ["Print", "Taxes", "Website"] {
        w.app.desk.make_group(name);
    }
    w.rest();
    assert_eq!(heads(&w), ["Default", "Print", "Taxes", "Website"]);
    w
}

/// So many folders, each with one session that is too old for Default. The last one is the newest.
fn folders(w: &mut World, many: usize) {
    let shop = w.all[0].spaces()[0];
    for n in 0..9 {
        let id = w.all[0].thread(shop, &format!("new {n}"));
        w.all[0].change(id, |it| it.moment = Some(it.made + 1_000_000));
    }
    for n in 0..many {
        let space = w.all[0].space(&format!("Folder {n}"));
        w.all[0].thread(space, &format!("old {n}"));
    }
    w.rest();
    // As at the next start: who has a place in Default is looked at anew.
    for _ in 0..2 {
        w.app.desk.more_default();
        w.act();
    }
    assert_eq!(heads(w).iter().filter(|it| it.starts_with("Folder")).count(), many.min(6));
}

fn kept(w: &World, at: usize) -> Option<Sorted> {
    w.all[at].file.rows.values().find_map(|it| if let Fact::Thing(it) = &it.1 { it.heads.clone() } else { None })
}

#[test]
fn a_head_goes_up_and_down_and_over_default() {
    let mut w = world(1);
    puts(&mut w, "Website", Some("Print"));
    assert_eq!(heads(&w), ["Default", "Website", "Print", "Taxes"]);
    puts(&mut w, "Taxes", Some(""));
    assert_eq!(heads(&w), ["Taxes", "Default", "Website", "Print"]);
    puts(&mut w, "Taxes", None);
    assert_eq!(heads(&w), ["Default", "Website", "Print", "Taxes"]);
    puts(&mut w, "", Some("Taxes"));
    assert_eq!(heads(&w), ["Website", "Print", "Default", "Taxes"]);
    w.rest();
    assert_eq!(heads(&w), ["Website", "Print", "Default", "Taxes"]);
}

/// What stands under a head goes with it.
#[test]
fn the_sessions_go_with_their_head() {
    let mut w = world(1);
    let id = w.thread(0, "Count the jars");
    w.app.desk.put_in_group(id, Some("Taxes"));
    w.rest();
    puts(&mut w, "Taxes", Some(""));
    let lines = w.app.desk.left();
    assert!(matches!(lines[..3], [Left::Group(_), Left::In(it), Left::Default { .. }] if it == id), "{lines:?}");
    assert!(matches!(lines[3], Left::One(_)), "{lines:?}");
}

#[test]
fn a_head_that_stays_where_it_is_is_told_to_nobody() {
    let mut w = world(1);
    for (name, before) in [("Print", Some("Taxes")), ("Website", None), ("Print", Some("Print")), ("Nobody", None)] {
        puts(&mut w, name, before);
    }
    w.rest();
    assert_eq!((heads(&w).len(), kept(&w, 0)), (4, None));
}

/// What nobody moved stands as it always did, behind what was: folders by their last day, a new group by its name.
#[test]
fn what_i_never_moved_stands_as_before_behind_what_i_did() {
    let mut w = world(1);
    folders(&mut w, 3);
    let was = heads(&w);
    assert_eq!(was[..4], ["Default", "Print", "Taxes", "Website"]);
    puts(&mut w, "Website", Some(""));
    assert_eq!(heads(&w)[..4], ["Website", "Default", "Print", "Taxes"]);
    assert_eq!(heads(&w)[4..], was[4..]);
    w.app.desk.make_group("Kitchen");
    w.rest();
    assert_eq!(heads(&w)[..5], ["Website", "Default", "Kitchen", "Print", "Taxes"]);
}

/// While the pointer is over the list nothing moves by itself. What I put there does, at once.
#[test]
fn under_the_pointer_only_my_own_hand_moves_a_head() {
    let mut w = world(1);
    let mut other = App::new(1, 17);
    other.settle(&mut w.all, &mut w.rng);
    ["Print", "Taxes", "Website"].iter().for_each(|it| _ = other.desk.make_group(it));
    other.settle(&mut w.all, &mut w.rng);
    w.app.desk.hold(true);
    w.act();
    other.now += 1_000;
    other.act(&mut w.all);
    other.desk.put_head("Website", Some("Print"));
    other.settle(&mut w.all, &mut w.rng);
    w.rest();
    assert_eq!(heads(&w), ["Default", "Print", "Taxes", "Website"], "it waits for the pointer");
    w.app.desk.hold(false);
    w.rest();
    assert_eq!(heads(&w), ["Default", "Website", "Print", "Taxes"]);
    w.app.desk.hold(true);
    w.act();
    puts(&mut w, "Taxes", Some(""));
    assert_eq!(heads(&w), ["Taxes", "Default", "Website", "Print"]);
}

#[test]
fn after_a_restart_they_stand_as_i_put_them_also_before_any_computer_answers() {
    let mut w = world(1);
    puts(&mut w, "Website", Some(""));
    w.rest();
    w.app.close_and_open(&mut w.all);
    w.app.cut(&mut w.all, 0);
    w.act();
    let early = heads(&w);
    assert_eq!(early.iter().filter(|it| *it != "Default").collect::<Vec<_>>(), ["Website", "Print", "Taxes"]);
    w.rest();
    assert_eq!(heads(&w), ["Website", "Default", "Print", "Taxes"]);
}

/// Of two windows that put something at once the later one counts, whichever of them hears first.
#[test]
fn all_windows_have_one_order() {
    for turned in [false, true] {
        let mut w = world(1);
        let mut other = App::new(1, 17);
        other.settle(&mut w.all, &mut w.rng);
        for app in [&mut w.app, &mut other] {
            app.desk.shares("taste", &[]);
        }
        ["Print", "Taxes", "Website"].iter().for_each(|it| _ = other.desk.make_group(it));
        other.act(&mut w.all);
        other.desk.shares("taste", &[]);
        other.now = w.app.now + 500;
        other.act(&mut w.all);
        w.app.desk.put_head("Website", Some(""));
        other.desk.put_head("Taxes", Some(""));
        (w.act(), other.act(&mut w.all));
        let news = [&mut w.app, &mut other].map(|it| it.desk.shares("taste", &[]).expect("news"));
        if turned {
            other.desk.hear_shared("taste", &news[0]);
            w.app.desk.hear_shared("taste", &news[1]);
        } else {
            w.app.desk.hear_shared("taste", &news[1]);
            other.desk.hear_shared("taste", &news[0]);
        }
        (w.act(), other.act(&mut w.all));
        for app in [&w.app, &other] {
            assert_eq!(heads_of(app), ["Taxes", "Default", "Print", "Website"], "turned {turned}");
        }
        w.rest();
        other.settle(&mut w.all, &mut w.rng);
        assert_eq!(heads_of(&other), heads(&w));
    }
}

/// On each of my computers, also on one that was off when I did it, and the later word counts.
#[test]
fn as_i_put_them_they_stand_on_all_my_computers() {
    let mut w = world(2);
    puts(&mut w, "Taxes", Some(""));
    w.rest();
    let hand = |it: Option<Sorted>| it.map(|it| it.hand).unwrap_or_default();
    assert_eq!([0, 1].map(|at| hand(kept(&w, at))), [["Taxes"], ["Taxes"]]);
    w.app.cut(&mut w.all, 1);
    w.app.now += 1_000;
    w.act();
    puts(&mut w, "Website", Some("Taxes"));
    assert_eq!(hand(kept(&w, 1)), ["Taxes"]);
    w.rest();
    assert_eq!([0, 1].map(|at| hand(kept(&w, at))), [["Website", "Taxes"], ["Website", "Taxes"]]);
    // A window at the other computer, which has nothing of this one, shows the same.
    let mut there = App::new(2, 23);
    there.settle(&mut w.all, &mut w.rng);
    ["Print", "Taxes", "Website"].iter().for_each(|it| _ = there.desk.make_group(it));
    there.settle(&mut w.all, &mut w.rng);
    assert_eq!(heads_of(&there), ["Website", "Taxes", "Default", "Print"]);
}

/// An engine from before says no to it. Nobody has to read that, and here it holds all the same.
#[test]
fn beside_an_older_nova_it_holds_here_and_nobody_is_told_off() {
    let mut w = world(2);
    w.all.iter_mut().for_each(|it| it.old = true);
    (0..2).for_each(|at| w.app.link_anew(&mut w.all, at));
    w.rest();
    w.app.notes.clear();
    puts(&mut w, "Taxes", Some(""));
    w.rest();
    assert_eq!(heads(&w), ["Taxes", "Default", "Print", "Website"]);
    assert_eq!((&w.app.notes, kept(&w, 0)), (&vec![], None));
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(heads(&w), ["Taxes", "Default", "Print", "Website"]);
    // Once it is a newer one it gets the order, and says it to the others.
    w.all[1].old = false;
    w.app.link_anew(&mut w.all, 1);
    w.rest();
    assert_eq!(kept(&w, 1).map(|it| it.hand), Some(vec!["Taxes".into()]));
}

#[test]
fn a_group_keeps_its_place_with_another_name_and_leaves_none_when_it_goes() {
    let mut w = world(1);
    let id = w.thread(0, "Count the jars");
    w.app.desk.put_in_group(id, Some("Taxes"));
    w.rest();
    puts(&mut w, "Taxes", Some(""));
    w.app.desk.rename_group("Taxes", "Year 2026");
    w.rest();
    assert_eq!(heads(&w), ["Year 2026", "Default", "Print", "Website"]);
    // Into one that has its own place.
    puts(&mut w, "Print", Some(""));
    w.app.desk.rename_group("Year 2026", "Print");
    w.rest();
    assert_eq!(heads(&w), ["Print", "Default", "Website"]);
    w.app.desk.drop_group("Print");
    w.rest();
    assert_eq!(heads(&w), ["Default", "Website"]);
    w.app.desk.make_group("Print");
    w.rest();
    assert_eq!(heads(&w), ["Default", "Print", "Website"], "it is a new one");
}

#[test]
fn a_folder_has_its_place_with_another_name_and_again_when_it_comes_back() {
    let mut w = world(1);
    folders(&mut w, 2);
    puts(&mut w, "Folder 0", Some(""));
    assert_eq!(heads(&w)[..2], ["Folder 0", "Default"]);
    let space = w.app.desk.projects().iter().find(|it| it.name == "Folder 0").unwrap().id;
    w.app.desk.rename_project(space, "Garden");
    w.rest();
    assert_eq!(heads(&w)[..2], ["Garden", "Default"]);
    let old: Vec<ThingId> = w.app.desk.things().filter(|it| it.name == "old 0").map(|it| it.id).collect();
    w.app.desk.settle(old[0], true);
    w.rest();
    assert!(!heads(&w).contains(&"Garden".into()), "{:?}", heads(&w));
    // Others are put meanwhile.
    puts(&mut w, "Website", Some(""));
    w.app.now += 9 * 24 * 3_600_000;
    w.app.desk.settle(old[0], false);
    w.rest();
    assert_eq!(heads(&w)[..3], ["Garden", "Website", "Default"]);
}

/// Of many folders only a few show. One that I put somewhere always does.
#[test]
fn a_folder_that_i_put_somewhere_is_never_left_out() {
    let mut w = world(1);
    folders(&mut w, 12);
    let short = heads(&w);
    assert_eq!(short.last().unwrap(), "...");
    w.app.desk.more_folders();
    w.act();
    let whole = heads(&w);
    let out = whole.iter().find(|it| !short.contains(it)).unwrap().clone();
    puts(&mut w, &out, Some(""));
    w.app.desk.more_folders();
    w.act();
    assert_eq!(heads(&w)[0], out);
    assert_eq!(heads(&w).last().unwrap(), "...");
}

/// As the list always was: what happens in it moves no head, with the pointer there and without.
#[test]
fn who_never_moved_one_has_the_list_as_it_was() {
    let mut w = world(1);
    folders(&mut w, 3);
    let was = heads(&w);
    // Not one that stands in its folder: that comes to Default when it asks, as it always did.
    let there = w.app.desk.left().iter().filter_map(|it| if let Left::One(id) = it { Some(*id) } else { None });
    let ids: Vec<ThingId> = there.filter(|id| w.app.desk.thing(*id).unwrap().name.starts_with("new")).collect();
    for (n, hold) in [true, false, true, false].into_iter().enumerate() {
        w.app.desk.hold(hold);
        w.act();
        let marks = [Mark::Fresh, Mark::Asks, Mark::Seen, Mark::Idle];
        w.all[0].change(ids[n], |it| (it.mark, it.touched) = (marks[n], it.touched + n as Ms));
        w.rest();
        assert_eq!(heads(&w), was, "step {n}");
    }
    assert!(!w.app.ups.iter().any(|it| matches!(it, nova_model::Up::Do(it) if matches!(it.act, Act::Heads { .. }))));
}

/// Nothing is sent, and nothing is kept, that only an older Nova would trip over.
#[test]
fn an_older_nova_reads_the_row_and_a_newer_one_reads_the_old() {
    let mut w = world(1);
    let id = w.app.desk.nova().unwrap();
    let old = serde_json::to_value(w.app.desk.thing(id).unwrap()).unwrap();
    assert!(old.get("heads").is_none(), "{old}");
    puts(&mut w, "Taxes", Some(""));
    let new = w.app.desk.thing(id).unwrap().heads.clone().expect("at once");
    assert_eq!((new.by, new.hand), (SortedBy::Hand, vec!["Taxes".to_owned()]));
    let read: nova_model::Thing = serde_json::from_value(old).unwrap();
    assert_eq!(read.heads, None);
}

/// Two windows that do not hear of each other, each at one of my computers, put something in the same moment.
#[test]
fn of_two_orders_of_the_same_moment_all_take_the_same_one() {
    for turned in [false, true] {
        let mut w = world(2);
        let mut other = App::new(2, 17);
        other.settle(&mut w.all, &mut w.rng);
        ["Print", "Taxes", "Website"].iter().for_each(|it| _ = other.desk.make_group(it));
        other.settle(&mut w.all, &mut w.rng);
        w.app.cut(&mut w.all, 1);
        other.cut(&mut w.all, 0);
        other.now = other.now.max(w.app.now) + 1_000;
        w.app.now = other.now;
        (w.act(), other.act(&mut w.all));
        let (one, two) = if turned { ("Website", "Taxes") } else { ("Taxes", "Website") };
        w.app.desk.put_head(one, Some(""));
        other.desk.put_head(two, Some(""));
        (w.act(), other.act(&mut w.all));
        let at = |app: &App| app.desk.own_novas().find_map(|it| it.1.heads.as_ref().map(|it| it.at));
        assert!(at(&w.app).is_some() && at(&w.app) == at(&other), "the same moment");
        for _ in 0..2 {
            w.rest();
            other.settle(&mut w.all, &mut w.rng);
        }
        assert_eq!(kept(&w, 0), kept(&w, 1), "turned {turned}");
        let mut new = App::new(2, 23);
        new.settle(&mut w.all, &mut w.rng);
        ["Print", "Taxes", "Website"].iter().for_each(|it| _ = new.desk.make_group(it));
        new.settle(&mut w.all, &mut w.rng);
        for app in [&w.app, &other, &new] {
            assert_eq!(heads_of(app), ["Website", "Default", "Print", "Taxes"], "turned {turned}");
        }
    }
}

/// A time that no clock shows would be the last word for good.
#[test]
fn an_order_from_the_end_of_all_time_is_none() {
    for from_a_window in [false, true] {
        let mut w = world(1);
        let heads_then = Sorted { by: SortedBy::Hand, hand: vec!["Taxes".into()], at: Ms::MAX, rev: 0 };
        if from_a_window {
            let bytes = serde_json::to_vec(&serde_json::json!({ "heads": heads_then })).unwrap();
            w.app.desk.hear_shared("taste", &bytes);
        } else {
            let nova = w.app.desk.nova().unwrap();
            w.all[0].change(nova, |it| it.heads = Some(heads_then));
        }
        w.rest();
        puts(&mut w, "Website", Some(""));
        w.rest();
        assert_eq!(heads(&w), ["Website", "Default", "Print", "Taxes"], "{from_a_window}");
        assert_eq!(kept(&w, 0).map(|it| it.hand), Some(vec!["Website".into()]), "{from_a_window}");
    }
}

/// An engine takes two thousand names. Those that do not show go first, and not what I put there now.
#[test]
fn names_that_are_gone_make_room_for_those_that_show() {
    let mut w = world(1);
    let (nova, at) = (w.app.desk.nova().unwrap(), w.app.now);
    let hand = (0..2_000).map(|n| format!("Gone {n}")).collect();
    w.all[0].change(nova, |it| it.heads = Some(Sorted { by: SortedBy::Hand, hand, at, rev: 0 }));
    w.rest();
    puts(&mut w, "", None);
    w.rest();
    assert_eq!(heads(&w), ["Print", "Taxes", "Website", "Default"]);
    assert_eq!(kept(&w, 0).map(|it| it.hand.len()), Some(2_000));
}

#[test]
fn default_has_its_place_also_behind_more_groups_than_there_is_room_for() {
    let mut w = world(1);
    for n in 0..2_000 {
        w.app.desk.make_group(&format!("A {n:04}"));
    }
    w.rest();
    puts(&mut w, "", None);
    w.rest();
    let hand = kept(&w, 0).expect("an order").hand;
    assert_eq!((hand.len(), hand.last().map(String::as_str)), (2_000, Some("")));
    assert!(heads(&w).iter().position(|it| it == "Default") > Some(1_900));
}

/// Whatever is closed or cut off in the list: only what would have no line in a group begins none.
#[test]
fn what_can_be_in_a_group_does_not_depend_on_what_one_sees() {
    let mut w = world(1);
    let [plain, closed, pinned, settled, boss, helper, worker, inside] =
        ["plain", "closed", "pinned", "settled", "boss", "helper", "worker", "inside"].map(|it| w.thread(0, it));
    let nova = w.app.desk.nova().unwrap();
    w.app.desk.put_in_group(closed, Some("Taxes"));
    w.app.desk.pin(pinned, true);
    w.app.desk.settle(settled, true);
    w.all[0].change(helper, |it| it.from = Some(boss));
    w.all[0].change(worker, |it| it.from = Some(nova));
    w.all[0].change(inside, |it| it.inside = true);
    w.rest();
    if w.app.desk.is_unfolded(Some("Taxes")) {
        w.app.desk.fold_group("Taxes");
    }
    w.rest();
    assert!(!w.app.desk.left().iter().any(|it| *it == Left::In(closed)), "nobody sees it");
    let can = |id| w.app.desk.can_group(id);
    assert_eq!([plain, closed, pinned, boss, worker].map(can), [true; 5]);
    assert_eq!([settled, helper, inside, nova, ThingId::new()].map(can), [false; 5]);
}

/// The last valid millisecond must remain a manual order after any move, lower-sorting rename, or removal.
#[test]
fn heads_at_the_last_valid_millisecond_stay_valid() {
    for case in ["move-higher", "move-default", "rename-higher", "rename-lower", "drop"] {
        let mut w = world(1);
        let nova = w.app.desk.nova().unwrap();
        let last = Sorted::LAST;
        let order = Sorted { by: SortedBy::Hand, hand: vec!["Print".into()], at: last, rev: 0 };
        w.all[0].change(nova, |it| it.heads = Some(order));
        w.rest();
        match case {
            "move-higher" => puts(&mut w, "Website", Some("Print")),
            "move-default" => puts(&mut w, "", Some("Print")),
            "rename-higher" => {
                w.app.desk.rename_group("Print", "Zebra");
                w.act();
            }
            "rename-lower" => {
                w.app.desk.rename_group("Print", "Apple");
                w.act();
            }
            "drop" => {
                w.app.desk.drop_group("Print");
                w.act();
            }
            _ => unreachable!(),
        }
        w.rest();
        let order = kept(&w, 0).expect("the engine kept the manual order");
        assert_eq!((order.at, order.rev), (last, 1), "{case}: advance rev at LAST");
        assert!(order.rank().is_some(), "{case}: a manual order still counts");
        match case {
            "move-higher" => assert_eq!(order.hand, ["Website", "Print"]),
            "move-default" => assert_eq!(order.hand, ["", "Print"]),
            "rename-higher" => assert_eq!(order.hand, ["Zebra"]),
            "rename-lower" => assert_eq!(order.hand, ["Apple"]),
            "drop" => assert!(order.hand.is_empty(), "{order:?}"),
            _ => unreachable!(),
        }
    }
    let saturated = Sorted { by: SortedBy::Hand, hand: vec!["Print".into()], at: Sorted::LAST, rev: u64::MAX };
    assert!(saturated.rank().is_none(), "an exhausted revision counts nowhere");
}
