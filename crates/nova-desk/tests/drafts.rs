//! What is typed at one device is in the box of the others, and nothing is lost without a press. Several windows over the
//! same computer, some of them asleep.
//!
//! Another storm: `NOVA_SEED=7 cargo nextest run -p nova-desk -E 'test(nothing_is_lost_without_a_press::a)'`.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::*;
use nova_model::*;
use std::collections::BTreeSet;
use world::*;

const DESK: usize = 0;
const PHONE: usize = 1;

struct World {
    apps: Vec<App>,
    awake: Vec<bool>,
    all: Vec<Engine>,
    rng: Rng,
    home: ThingId,
    other: ThingId,
}

impl World {
    fn new(devices: usize) -> Self {
        let mut c = Engine::new("PC", 7);
        (c.calm, c.part) = (true, 1000);
        let space = c.space("Shop");
        let (home, other) = (c.thread(space, "Open on Sundays"), c.thread(space, "The page"));
        let apps: Vec<App> = (0..devices).map(|at| App::new(1, 1 + at as u64)).collect();
        let mut it = Self { awake: vec![true; devices], apps, all: vec![c], rng: Rng(1), home, other };
        it.rest();
        for at in 0..devices {
            it.go(at, View::Thing(home));
        }
        it.rest();
        it
    }

    /// Everything arrives everywhere where somebody is awake.
    fn rest(&mut self) {
        for _ in 0..4 {
            for at in (0..self.apps.len()).filter(|at| self.awake[*at]) {
                self.apps[at].settle(&mut self.all, &mut self.rng);
            }
        }
    }

    /// Time goes by, and what is due then is done.
    fn wait(&mut self, ms: Ms) {
        self.rest();
        for _ in 0..ms / 100 {
            for at in 0..self.apps.len() {
                self.apps[at].now += 100;
            }
            self.all[0].now += 100;
            self.rest();
        }
    }

    fn act(&mut self, at: usize) {
        self.apps[at].act(&mut self.all);
    }

    fn go(&mut self, at: usize, view: View) {
        self.apps[at].desk.go(view);
        self.act(at);
    }

    fn types(&mut self, at: usize, text: &str) {
        let home = self.home;
        let app = &mut self.apps[at];
        app.desk.time(app.now);
        app.desk.typed(home, text);
        self.act(at);
    }

    fn sends(&mut self, at: usize) {
        let home = self.home;
        self.apps[at].desk.send(home, None);
        self.act(at);
    }

    fn sleeps(&mut self, at: usize) {
        self.apps[at].cut(&mut self.all, 0);
        self.act(at);
        self.awake[at] = false;
    }

    fn wakes(&mut self, at: usize) {
        self.awake[at] = true;
        self.wait(1_500);
    }

    fn text(&self, at: usize) -> &str {
        self.apps[at].desk.paper(self.home).text
    }

    fn texts(&self) -> Vec<&str> {
        (0..self.apps.len()).map(|at| self.text(at)).collect()
    }

    fn also(&self, at: usize) -> Option<&str> {
        self.apps[at].desk.also(self.home).map(|it| it.text.as_str())
    }

    fn press(&mut self, at: usize, with: With) {
        let home = self.home;
        let desk = &mut self.apps[at].desk;
        let it = desk.also(home).unwrap();
        desk.take_draft(home, (it.id, it.rev), with);
        self.wait(1_500);
    }

    fn kept(&self) -> Vec<String> {
        let mut all: Vec<_> = self.all[0].drafts(self.home).into_iter().map(|it| it.text).collect();
        all.sort();
        all
    }

    fn line(&self, at: usize, thing: ThingId) -> String {
        self.apps[at].desk.entry(thing).unwrap().line
    }

    /// What the person said there.
    fn said(&self) -> Vec<&str> {
        let all = self.all[0].file.items.get(&self.home).into_iter().flatten();
        all.filter_map(|i| if let Body::Said(said) = &i.body { Some(said.text.as_str()) } else { None }).collect()
    }

    /// Words whose thread is gone, as Control shows them.
    fn typed_for_nothing(&self, at: usize) -> usize {
        self.apps[at].desk.needs().iter().filter(|need| matches!(need, Need::Typed(_))).count()
    }

    fn wrote(&self, at: usize) -> usize {
        self.apps[at].ups.iter().filter(|up| matches!(up, Up::Do(it) if matches!(it.act, Act::Draft(_)))).count()
    }
}

#[test]
fn half_a_sentence_at_the_desk_is_finished_and_sent_on_the_phone() {
    let mut w = World::new(2);
    w.types(DESK, "Half a");
    w.wait(1_500);
    assert_eq!(w.texts(), ["Half a", "Half a"]);
    assert_eq!((w.also(DESK), w.also(PHONE)), (None, None), "these are the same words");
    w.types(PHONE, "Half a sentence");
    w.wait(1_500);
    assert_eq!((w.texts(), w.kept()), (vec!["Half a sentence"; 2], vec!["Half a sentence".into()]));
    // And back again: whoever types last has it.
    w.types(DESK, "Half a sentence, whole");
    w.wait(1_500);
    assert_eq!((w.texts(), w.kept().len()), (vec!["Half a sentence, whole"; 2], 1));
    w.sends(PHONE);
    w.rest();
    assert_eq!((w.texts(), w.kept().len()), (vec!["", ""], 0));
    assert_eq!(w.said(), ["Half a sentence, whole"]);
    w.wait(3_000);
    assert_eq!((w.texts(), w.kept().len()), (vec!["", ""], 0), "and it stays so");
}

#[test]
fn it_comes_up_when_the_thread_is_opened_later_and_the_list_says_draft() {
    let mut w = World::new(2);
    let (home, other) = (w.home, w.other);
    w.go(PHONE, View::Thing(other));
    assert_eq!(w.line(PHONE, home), "");
    w.types(DESK, "Half a");
    w.wait(1_500);
    assert_eq!(w.line(PHONE, home), "Draft");
    assert_eq!(w.line(DESK, home), "", "it is in front of them");
    assert!(w.apps[PHONE].shows.contains(&Show::Thing(home)), "the line at the left was not drawn again");
    w.go(DESK, View::Thing(other));
    assert_eq!(w.line(DESK, home), "Draft");
    // Something goes on there: that counts more.
    w.all[0].change(home, |t| (t.mark, t.line) = (Mark::Working { work: Work::Read }, "Reads".into()));
    w.rest();
    assert_eq!((w.line(PHONE, home), w.line(DESK, home)), ("Reads".into(), "Reads".into()));
    // One that was never there before.
    w.apps.push(App::new(1, 9));
    w.awake.push(true);
    w.rest();
    w.go(2, View::Thing(home));
    assert_eq!(w.text(2), "Half a");
    // Taken out of the box on one, it is gone on all.
    w.types(2, "");
    w.rest();
    assert_eq!((w.texts(), w.kept().len()), (vec!["", "", ""], 0));
}

#[test]
fn typed_on_both_while_apart_the_box_keeps_its_own_and_a_line_says_so() {
    let apart = || {
        let mut w = World::new(2);
        w.sleeps(PHONE);
        w.types(DESK, "At the desk");
        w.types(PHONE, "On the phone");
        w.wait(1_500);
        w.wakes(PHONE);
        assert_eq!(w.texts(), ["At the desk", "On the phone"]);
        assert_eq!((w.also(DESK), w.also(PHONE)), (Some("On the phone"), Some("At the desk")));
        assert_eq!(w.kept(), ["At the desk", "On the phone"]);
        w
    };
    let mut w = apart();
    w.press(DESK, With::Take);
    assert_eq!((w.texts(), w.kept()), (vec!["On the phone"; 2], vec!["On the phone".into()]));
    assert_eq!((w.also(DESK), w.also(PHONE)), (None, None));

    let mut w = apart();
    w.press(DESK, With::Both);
    assert_eq!(w.texts(), ["At the desk\n\nOn the phone"; 2]);
    assert_eq!((w.kept().len(), w.also(DESK), w.also(PHONE)), (1, None, None));

    // Left where it is: it is still on the phone, and nobody asks again here.
    let mut w = apart();
    w.press(DESK, With::Leave);
    assert_eq!((w.texts(), w.also(DESK)), (vec!["At the desk", "On the phone"], None));
    w.sends(DESK);
    w.wait(1_500);
    assert_eq!((w.texts(), w.also(PHONE)), (vec!["", "On the phone"], None));
    w.types(PHONE, "On the phone, more");
    w.wait(1_500);
    assert_eq!(w.text(PHONE), "On the phone, more");
}

#[test]
fn a_press_belongs_to_the_revision_that_was_offered() {
    for (with, expected, writes) in [(With::Take, "B", 1), (With::Both, "Here\n\nB", 1), (With::Leave, "Here", 0)] {
        for reconnect in [false, true] {
            let mut w = World::new(2);
            let home = w.home;
            w.types(DESK, "Here");
            w.types(PHONE, "A");
            w.wait(1_500);
            let offered = |w: &World| {
                let it = w.apps[DESK].desk.also(home).unwrap();
                (it.id, it.rev)
            };
            assert_eq!(w.also(DESK), Some("A"));
            let a = offered(&w);
            if reconnect {
                w.sleeps(DESK);
            }
            w.types(PHONE, "B");
            w.wait(1_500);
            if reconnect {
                w.wakes(DESK);
            }
            let b = offered(&w);
            assert_eq!(a.0, b.0);
            assert_ne!(a.1, b.1);
            assert_eq!(w.also(DESK), Some("B"));
            let before = w.wrote(DESK);
            let desk = &mut w.apps[DESK].desk;
            desk.take_draft(home, a, with);
            let out = desk.take();
            assert!(out.is_empty(), "{with:?}, reconnect {reconnect}: {out:?}");
            w.wait(1_500);
            assert_eq!(w.texts(), ["Here", "B"]);
            assert_eq!(offered(&w), b);
            assert_eq!(w.wrote(DESK), before);
            assert!(w.said().is_empty());

            w.press(DESK, with);
            assert_eq!(w.text(DESK), expected);
            assert_eq!(w.also(DESK), None);
            assert_eq!(w.wrote(DESK), before + writes);
            assert!(w.said().is_empty());
        }
    }
}

#[test]
fn the_box_that_was_just_emptied_is_not_filled_with_what_stood_beside_it() {
    let mut w = World::new(2);
    w.sleeps(PHONE);
    w.types(DESK, "At the desk");
    w.types(PHONE, "On the phone");
    w.wakes(PHONE);
    w.sends(DESK);
    w.wait(1_500);
    assert_eq!((w.text(DESK), w.also(DESK)), ("", Some("On the phone")), "the line still offers it");
    w.press(DESK, With::Take);
    assert_eq!((w.texts(), w.kept().len()), (vec!["On the phone"; 2], 1));
}

#[test]
fn a_device_that_slept_drops_what_was_sent_meanwhile() {
    let mut w = World::new(2);
    w.types(DESK, "Half a");
    w.wait(1_500);
    w.sleeps(DESK);
    w.types(PHONE, "Half a sentence");
    w.sends(PHONE);
    // A day.
    w.wait(2_000);
    w.apps[DESK].now += 24 * 3_600_000;
    w.wakes(DESK);
    assert_eq!((w.texts(), w.kept().len()), (vec!["", ""], 0));

    // The same, and a little more was typed before the lid closed.
    let mut w = World::new(2);
    w.types(DESK, "Half a");
    w.wait(1_500);
    w.sleeps(DESK);
    w.types(DESK, "Half a sen");
    w.types(PHONE, "Half a sentence");
    w.sends(PHONE);
    w.wakes(DESK);
    assert_eq!((w.texts(), w.kept().len()), (vec!["", ""], 0), "all of it was sent");

    // Something that nobody sent stays.
    let mut w = World::new(2);
    w.types(DESK, "Half a");
    w.wait(1_500);
    w.sleeps(DESK);
    w.types(DESK, "Half a loaf");
    w.types(PHONE, "Half a sentence");
    w.sends(PHONE);
    w.wakes(DESK);
    assert_eq!(w.texts(), ["Half a loaf", "Half a loaf"]);
}

fn lose_list(app: &mut App) {
    app.flush();
    app.disk.retain(|name, _| !name.starts_with("host-"));
    app.die();
}

// A copied talk was pasted into the box on the phone. The desk saw it and kept
// its copy, but its file with the list of sessions did not survive the restart.
fn copied_talk(edit: &str) -> (World, String) {
    let mut w = World::new(2);
    let question = words::with_open("What changed?", "The page", w.other);
    let text = format!("{question}\n\n{}\n\nThe shop now opens on Sundays.", words::worked(9_000));
    w.types(PHONE, &text);
    w.wait(1_500);
    assert_eq!(w.text(DESK), text);
    w.sleeps(DESK);
    let local = format!("{text}{edit}");
    if !edit.is_empty() {
        w.types(DESK, &local);
    }
    lose_list(&mut w.apps[DESK]);
    assert_eq!(w.text(DESK), local);
    (w, local)
}

#[test]
fn a_copied_talk_seen_on_the_phone_is_not_an_unsent_message_here_while_offline() {
    let (mut w, text) = copied_talk("");
    w.apps[DESK].desk.hear(&road(0), Down::Bye { words: "Offline".into() });
    w.act(DESK);
    assert_eq!(w.typed_for_nothing(DESK), 0);
    // Exactly the same bytes are still recoverable where they were typed.
    w.sleeps(PHONE);
    lose_list(&mut w.apps[PHONE]);
    w.apps[PHONE].desk.hear(&road(0), Down::Bye { words: "Offline".into() });
    w.act(PHONE);
    assert_eq!(w.typed_for_nothing(PHONE), 1);
    assert_eq!(w.text(PHONE), text);
    w.wakes(DESK);
    assert_eq!(w.text(DESK), text);
    assert_eq!(w.typed_for_nothing(DESK), 0);
    assert!(w.said().is_empty());
}

#[test]
fn a_copied_talk_with_a_late_edit_or_attachment_needs_recovery_only_while_the_edit_remains() {
    let (mut w, text) = copied_talk("");
    w.apps[DESK].desk.hear(&road(0), Down::Bye { words: "Offline".into() });
    w.act(DESK);
    let home = w.home;
    w.types(DESK, &format!("{text}!"));
    assert_eq!(w.typed_for_nothing(DESK), 1);
    w.types(DESK, &text);
    assert_eq!(w.typed_for_nothing(DESK), 0);
    w.apps[DESK].desk.attach(home, vec!["hours.txt".into()]);
    w.act(DESK);
    assert_eq!(w.typed_for_nothing(DESK), 1);
    w.apps[DESK].desk.attach(home, vec![]);
    w.act(DESK);
    assert_eq!(w.typed_for_nothing(DESK), 0);
    w.apps[DESK].desk.write_on(home, vec![LineNote { words: "Check this".into(), ..LineNote::default() }]);
    w.act(DESK);
    assert_eq!(w.typed_for_nothing(DESK), 1);
    assert_eq!(w.text(DESK), text);
}

#[test]
fn a_copied_talk_sent_on_the_phone_does_not_fill_both_boxes_after_a_full_refresh() {
    let (mut w, text) = copied_talk("");
    w.sends(PHONE);
    w.wait(1_500);
    assert_eq!(w.said(), [text.as_str()]);
    assert!(w.kept().is_empty());
    w.wakes(DESK);
    assert!(w.kept().is_empty(), "the desktop put the sent talk back on the host");
    assert_eq!(w.texts(), ["", ""]);
    assert_eq!(w.said(), [text.as_str()]);
}

#[test]
fn a_copied_talk_the_host_lost_without_a_send_is_restored_after_a_full_refresh() {
    let (mut w, text) = copied_talk("");
    w.sleeps(PHONE);
    let id = w.all[0].drafts(w.home)[0].id;
    w.all[0].write(vec![nova_model::Row::Gone(Gone::Draft(id))], vec![]);
    assert!(w.kept().is_empty());
    w.wakes(DESK);
    assert_eq!(w.kept(), [text.as_str()]);
    assert_eq!(w.text(DESK), text);
    assert!(w.said().is_empty());
}

#[test]
fn a_merge_sent_elsewhere_before_the_receipt_stays_sent_after_restart() {
    for seed in 1..=100 {
        let mut w = World::new(2);
        w.rng = Rng(seed);
        w.types(DESK, "Here");
        w.types(PHONE, "There");
        w.apps[PHONE].now += 1_500;
        w.rest();
        assert_eq!(w.wrote(DESK), 0);
        let desk = &mut w.apps[DESK].desk;
        let it = desk.also(w.home).unwrap();
        desk.take_draft(w.home, (it.id, it.rev), With::Both);
        w.act(DESK);
        let draft = |up: &Up| match up {
            Up::Do(Do { id, act: Act::Draft(act) }) => Some((*id, act.clone())),
            _ => None,
        };
        let (id, act) = w.apps[DESK].ups.iter().find_map(draft).unwrap();
        assert!(!act.again);
        let merged = "Here\n\nThere";
        assert_eq!(act.text, merged);
        // Commit just the request. The desk never hears the rows or the receipt.
        assert_eq!(w.all[0].act(Do { id, act: Act::Draft(act.clone()) }), Outcome::Ok);
        assert_eq!(w.kept(), [merged]);
        w.apps[DESK].flush();
        w.apps[DESK].die();
        w.awake[DESK] = false;
        w.rest();
        assert_eq!(w.text(PHONE), merged);
        w.sends(PHONE);
        w.rest();
        assert!(w.kept().is_empty());
        w.wakes(DESK);
        assert_eq!(w.texts(), ["", ""], "seed {seed}");
        assert!(w.kept().is_empty());
        assert_eq!(w.said(), [merged]);
        assert_eq!(w.apps[DESK].ups.iter().filter_map(draft).nth(1), Some((id, act)));
    }
}

#[test]
fn replay_of_an_unanswered_edit_ignores_a_send_before_the_saved_prefix() {
    for (sent, expected) in [("Check the price", "Check the hours"), ("Check the hours today", "")] {
        let mut w = World::new(2);
        let text = "Check the hours";
        w.types(DESK, text);
        w.sends(DESK);
        w.wait(1_500);
        w.types(DESK, "Check");
        w.wait(1_500);
        assert_eq!(w.texts(), ["Check", "Check"]);
        let before = w.wrote(DESK);
        w.types(DESK, text);
        w.apps[DESK].now += 1_500;
        w.act(DESK);
        assert_eq!(w.wrote(DESK), before + 1);
        assert_eq!(w.kept(), ["Check"]);
        w.apps[DESK].die();
        w.awake[DESK] = false;
        w.types(PHONE, sent);
        w.sends(PHONE);
        w.wait(1_500);
        assert!(w.kept().is_empty());
        w.wakes(DESK);
        assert_eq!(w.said(), [text, sent]);
        assert_eq!(w.texts(), [expected; 2]);
        assert_eq!(w.kept(), if expected.is_empty() { vec![] } else { vec![text] });
    }
}

#[test]
fn first_save_replay_checks_only_sends_since_typing_began() {
    let original = "Check the hours";
    for (edit, expected) in [("Check", ""), ("Check the", ""), ("", ""), (original, original)] {
        let mut w = World::new(2);
        w.types(DESK, original);
        w.sends(DESK);
        w.wait(1_500);
        w.types(DESK, "Check");
        w.apps[DESK].now += 1_500;
        w.act(DESK);
        let draft = |up: &Up| match up {
            Up::Do(Do { id, act: Act::Draft(act) }) => Some((*id, act.clone())),
            _ => None,
        };
        let (id, act) = w.apps[DESK].ups.iter().find_map(draft).unwrap();
        assert!(!act.again);
        assert_eq!(act.text, "Check");
        // Only the host sees the save. The desk dies before hearing its row or receipt.
        assert_eq!(w.all[0].act(Do { id, act: Act::Draft(act.clone()) }), Outcome::Ok);
        assert_eq!(w.kept(), ["Check"]);
        w.types(DESK, edit);
        assert_eq!(w.wrote(DESK), 1);
        lose_list(&mut w.apps[DESK]);
        w.awake[DESK] = false;
        assert_eq!(w.text(DESK), edit);
        w.rest();
        assert_eq!(w.text(PHONE), "Check");
        w.types(PHONE, "Check the price");
        w.sends(PHONE);
        w.wait(1_500);
        assert!(w.kept().is_empty());
        w.wakes(DESK);
        assert_eq!(w.apps[DESK].ups.iter().filter_map(draft).nth(1), Some((id, act)));
        assert_eq!(w.said(), [original, "Check the price"]);
        assert_eq!(w.texts(), [expected; 2], "edited to {edit:?}");
        assert_eq!(w.kept(), if expected.is_empty() { vec![] } else { vec![edit] });
    }
}

fn send_during_first_save(saved: &str, fresh: &str, restart: bool) {
    let mut w = World::new(2);
    let sent = "Check the price";
    w.types(DESK, saved);
    w.rest();
    w.apps[DESK].now = w.apps[DESK].desk.drafts_due().unwrap();
    w.act(DESK);
    let Some(Up::Do(Do { act: Act::Draft(first), .. })) = w.apps[DESK].ups.last() else { panic!("no save") };
    assert!(!first.again);
    assert_eq!(first.text, saved);
    // Deliver just the save. Its row and receipt are still on the way back.
    assert!(w.apps[DESK].step(&mut w.all, 0, &mut w.rng));
    assert_eq!(w.kept(), [saved]);
    if saved != sent {
        w.types(DESK, sent);
    }
    w.sends(DESK);
    assert_eq!(w.text(DESK), "");
    w.types(DESK, fresh);
    assert_eq!(w.texts(), [fresh, ""]);
    assert_eq!(w.wrote(DESK), 1);
    assert!(w.apps[DESK].desk.is_saying(w.home));
    assert!(w.said().is_empty());

    // This step delivers Send to the host ahead of either reply to the desk.
    assert!(w.apps[DESK].step(&mut w.all, 0, &mut Rng(2)));
    assert_eq!(w.said(), [sent]);
    assert!(w.kept().is_empty());
    if restart {
        w.apps[DESK].flush();
        w.apps[DESK].die();
        assert_eq!(w.text(DESK), fresh);
    }
    w.wait(4_000);
    assert_eq!(w.said(), [sent]);
    assert_eq!(w.all[0].taken.len(), 1);
    assert_eq!(w.texts(), [fresh; 2]);
    assert_eq!(w.kept(), [fresh]);
}

#[test]
fn unrelated_typing_after_send_survives_the_first_save_receipt() {
    send_during_first_save("Check the price", "Open tomorrow?", false);
}

#[test]
fn a_fresh_prefix_after_send_survives_the_first_save_receipt() {
    send_during_first_save("Check the price", "Check", false);
}

#[test]
fn a_fresh_prefix_matching_the_unanswered_save_survives_send() {
    send_during_first_save("Check", "Check", false);
}

#[test]
fn a_fresh_prefix_after_send_survives_restart_before_both_receipts() {
    send_during_first_save("Check the price", "Check", true);
}

#[test]
fn sent_copy_retyped_after_a_refused_clear_is_a_new_draft() {
    let mut w = World::new(2);
    let text = "Check the price";
    w.types(PHONE, text);
    w.wait(1_500);
    assert_eq!(w.texts(), [text; 2]);
    w.all[0].reject_drafts = true;
    w.sends(DESK);
    w.rest();
    assert_eq!(w.said(), [text]);
    assert!(w.kept().is_empty());
    assert!(w.apps[DESK].notes.iter().any(|note| note == "It cannot be done."));
    w.all[0].reject_drafts = false;
    w.types(DESK, text);
    assert_eq!(w.text(DESK), text);
    w.wait(1_500);
    assert_eq!(w.kept(), [text]);
    assert_eq!(w.texts(), [text; 2]);
}

#[test]
fn sent_copy_fresh_prefix_survives_a_refused_save_and_reconnect() {
    let mut w = World::new(2);
    w.types(PHONE, "Check the price");
    w.wait(1_500);
    assert_eq!(w.text(DESK), "Check the price");
    w.all[0].reject_drafts = true;
    w.sends(DESK);
    w.types(DESK, "Check");
    w.wait(1_500);
    assert_eq!(w.texts(), ["Check", ""]);
    assert!(w.kept().is_empty());
    assert!(w.apps[DESK].notes.iter().any(|note| note == "It cannot be done."));
    w.sleeps(DESK);
    w.all[0].reject_drafts = false;
    w.wakes(DESK);
    assert_eq!(w.said(), ["Check the price"]);
    assert_eq!(w.kept(), ["Check"]);
    assert_eq!(w.texts(), ["Check"; 2]);
}

#[test]
fn a_second_send_replayed_before_its_unsaved_draft_never_refills_the_phone() {
    let mut w = World::new(2);
    let pick = Pick { agent: "Test".into(), model: None, effort: None };
    w.all[0].change(w.home, |t| t.kind = Kind::Thread { pick: Some(pick) });
    w.rest();
    w.types(DESK, "First");
    w.wait(1_500);
    assert_eq!(w.kept(), ["First"]);
    w.sends(DESK);
    w.types(DESK, "Second");
    w.apps[DESK].now += 1_500;
    w.act(DESK);
    assert!(matches!(w.apps[DESK].ups.last(), Some(Up::Do(Do { act: Act::Draft(d), .. })) if d.text == "Second"));
    w.sends(DESK);
    assert!(w.said().is_empty());
    w.apps[DESK].flush();
    w.apps[DESK].die();
    // The desk can lose its link after any host write, before a compensating clear.
    w.act(DESK);
    while w.apps[DESK].step(&mut w.all, 0, &mut w.rng) {
        if w.said().len() == 2 && !w.kept().is_empty() {
            w.sleeps(DESK);
            break;
        }
        w.act(DESK);
    }
    w.rest();
    assert_eq!(w.said(), ["First", "Second"]);
    assert_eq!(w.text(PHONE), "");
    assert!(w.kept().is_empty());
}

#[test]
fn replaying_a_broadcast_never_clears_the_phone_copy() {
    let mut w = World::new(2);
    w.types(PHONE, "Check");
    w.wait(1_500);
    assert_eq!(w.texts(), ["Check"; 2]);
    w.apps[DESK].flush();
    w.apps[DESK].desk.say_to_all(&[w.home], "Check the price");
    w.act(DESK);
    assert_eq!(w.text(DESK), "Check");
    // Only the synchronous write ahead of the message survived.
    w.apps[DESK].die();
    w.wait(1_500);
    assert_eq!(w.said(), ["Check the price"]);
    assert_eq!(w.kept(), ["Check"]);
    assert_eq!(w.texts(), ["Check"; 2]);
}

#[test]
fn a_broadcast_leaves_line_notes_in_the_box() {
    let mut w = World::new(1);
    let note = LineNote { lines: "a.rs".into(), words: "Why one?".into(), ..LineNote::default() };
    w.apps[DESK].desk.write_on(w.home, vec![note.clone()]);
    w.apps[DESK].desk.say_to_all(&[w.home], "Status?");
    w.act(DESK);
    w.rest();
    assert_eq!(w.said(), ["Status?"]);
    assert_eq!(w.apps[DESK].desk.notes(w.home), &[note]);
}

/// Its session stands still until the helper is done. Where the program takes words for one helper, they do not wait for that,
/// and each of several hears its own.
#[test]
fn words_for_a_helper_that_hears_them_itself_do_not_wait_for_its_session() {
    for hears in [false, true] {
        let mut w = World::new(1);
        let pick = nova_model::Pick { agent: "omp".into(), model: None, effort: None };
        w.all[0].agents = vec![nova_model::AgentInfo {
            name: "omp".into(),
            version: Some("1".into()),
            can: nova_model::Can { tells_helper: hears, steer: true, ..Default::default() },
            ..Default::default()
        }];
        w.apps[DESK].die();
        let space = w.all[0].spaces()[0];
        let all = ["Till", "Tea"].map(|name| {
            let id = ThingId::new();
            let new = Thing::new(id, space, Kind::Thread { pick: Some(pick.clone()) }, name.into(), w.all[0].now);
            let mark = Mark::Working { work: Work::Run };
            w.all[0].put(Thing { from: Some(w.home), inside: true, mark, ..new });
            id
        });
        w.rest();
        w.apps[DESK].desk.say_to_all(&all, "Status?");
        w.act(DESK);
        w.rest();
        let both = [for_helpers(&["Till", "Tea"], true, "Status?")];
        let each = ["Till", "Tea"].map(|it| for_helpers(&[it], true, "Status?"));
        assert_eq!(w.said(), if hears { each.to_vec() } else { both.to_vec() });
        assert!(!w.apps[DESK].desk.hears_itself(all[0], "/clear"), "that would be a command there");
    }
}

#[test]
fn a_broadcast_to_a_helper_preserves_its_parents_draft() {
    let mut w = World::new(2);
    let space = w.all[0].spaces()[0];
    let helper = ThingId::new();
    let new = Thing::new(helper, space, Kind::Thread { pick: None }, "Till".into(), w.all[0].now);
    let mark = Mark::Working { work: Work::Run };
    w.all[0].put(Thing { from: Some(w.home), inside: true, mark, ..new });
    w.rest();
    w.types(PHONE, "Pass");
    w.wait(1_500);
    assert_eq!(w.texts(), ["Pass"; 2]);
    w.apps[DESK].desk.say_to_all(&[helper], "Status?");
    w.act(DESK);
    w.wait(1_500);
    assert_eq!(w.said(), [for_helpers(&["Till"], true, "Status?").as_str()]);
    assert_eq!(w.kept(), ["Pass"]);
}

#[test]
fn retyping_a_copy_after_a_refused_manual_clear_and_phone_send_is_fresh() {
    let mut w = World::new(2);
    w.types(PHONE, "Check");
    w.wait(1_500);
    assert_eq!(w.texts(), ["Check"; 2]);
    w.all[0].reject_drafts = true;
    w.types(DESK, "");
    w.rest();
    assert!(w.apps[DESK].notes.iter().any(|note| note == "It cannot be done."));
    w.all[0].reject_drafts = false;
    w.sends(PHONE);
    w.wait(1_500);
    assert_eq!(w.said(), ["Check"]);
    assert!(w.kept().is_empty());
    w.types(DESK, "Check");
    w.wait(1_500);
    assert_eq!(w.texts(), ["Check"; 2]);
    assert_eq!(w.kept(), ["Check"]);
}

fn check_offline_clear(full: bool) {
    for retyped in [false, true] {
        let mut w = World::new(2);
        let text = "Check the hours";
        w.types(PHONE, text);
        w.wait(1_500);
        assert_eq!(w.texts(), [text; 2]);
        w.sleeps(DESK);
        w.sends(PHONE);
        w.rest();
        assert_eq!(w.said(), [text]);
        assert!(w.kept().is_empty());
        assert_eq!(w.text(DESK), text);

        // Only the explicit empty box distinguishes a new draft from the sleeping copy.
        if retyped {
            w.types(DESK, "");
            assert_eq!(w.text(DESK), "");
            w.types(DESK, text);
        }
        assert_eq!(w.wrote(DESK), 0);
        if full {
            lose_list(&mut w.apps[DESK]);
            // Starting the queued message rewrites it without sending a second message.
            let item = w.all[0].taken[0];
            let queued = &w.all[0].file.items[&w.home][0];
            assert!(matches!(&queued.body, Body::Said(s) if s.sent == Sent::Waiting));
            w.apps[PHONE].desk.send_now(w.home, item);
            w.wait(1_500);
            let started = &w.all[0].file.items[&w.home][0];
            assert_eq!(started.id, item);
            assert!(matches!(&started.body, Body::Said(s) if s.sent == Sent::Taken));
        }
        assert_eq!(w.text(DESK), text);
        w.wakes(DESK);
        w.wait(1_500);
        assert_eq!(w.said(), [text]);
        let expected = if retyped { text } else { "" };
        assert_eq!(w.texts(), [expected; 2], "retyped={retyped}");
        assert_eq!(w.kept(), if retyped { vec![text] } else { vec![] });
    }
}

#[test]
fn clearing_and_retyping_offline_survives_deletion_of_the_old_copy() {
    check_offline_clear(false);
}

#[test]
fn clearing_and_retyping_offline_survives_a_full_refresh_after_the_queue_starts() {
    check_offline_clear(true);
}

#[test]
fn say_to_all_preserves_a_saved_prefix_in_the_selected_thread() {
    let mut w = World::new(2);
    w.types(DESK, "Check");
    w.wait(1_500);
    assert_eq!(w.texts(), ["Check"; 2]);
    w.apps[DESK].desk.say_to_all(&[w.home], "Check the price");
    w.act(DESK);
    w.wait(1_500);
    assert_eq!(w.said(), ["Check the price"]);
    assert_eq!(w.texts(), ["Check"; 2]);
    assert_eq!(w.kept(), ["Check"]);
}

#[test]
fn a_fresh_prefix_typed_after_send_before_its_echo_stays_in_the_box() {
    let mut w = World::new(2);
    w.types(DESK, "Check the price");
    w.sends(DESK);
    // The person pressed Send before starting this draft. No echo has reached the desk.
    w.types(DESK, "Check");
    w.wait(4_000);
    assert_eq!(w.said(), ["Check the price"]);
    assert_eq!(w.texts(), ["Check", "Check"]);
    assert_eq!(w.kept(), ["Check"]);
}

#[test]
fn new_offline_typing_after_an_unseen_phone_send_stays_separate() {
    let mut w = World::new(2);
    w.sleeps(DESK);
    w.types(PHONE, "Check the price");
    w.sends(PHONE);
    w.wait(1_500);
    assert_eq!(w.said(), ["Check the price"]);
    w.types(DESK, "Check");
    w.wakes(DESK);
    w.wait(3_000);
    assert_eq!(w.said(), ["Check the price"]);
    assert_eq!(w.texts(), ["Check", "Check"]);
    assert_eq!(w.kept(), ["Check"]);
}

#[test]
fn first_save_marks_only_its_own_slot_at_the_revision_before_typing() {
    let mut w = World::new(2);
    w.all[0].change(w.home, |t| t.line = "Before".into());
    w.rest();
    let before = w.all[0].file.rev;
    w.types(DESK, "Check");
    w.types(PHONE, "Unrelated");
    w.apps[PHONE].now += 1_500;
    w.rest();
    assert_eq!(w.kept(), ["Unrelated"]);
    assert_eq!(w.also(DESK), Some("Unrelated"));
    w.types(DESK, "Check the hours");
    w.wait(1_500);
    assert_eq!(w.kept(), ["Check the hours", "Unrelated"]);
    let act = w.apps[DESK]
        .ups
        .iter()
        .find_map(|up| match up {
            Up::Do(Do { act: Act::Draft(act), .. }) => Some(act),
            _ => None,
        })
        .unwrap();
    assert_eq!(act.over, [(act.draft, before)]);
}

#[test]
fn newer_words_survive_a_replayed_save_that_the_phone_already_sent() {
    let sent = "Check the price";
    let original = "Check the hours";
    for (edit, expected) in [(original, original), ("Check the", ""), ("", "")] {
        let mut w = World::new(2);
        w.types(DESK, original);
        w.sends(DESK);
        w.wait(1_500);
        w.types(DESK, "Check");
        w.wait(1_500);
        assert_eq!(w.texts(), ["Check"; 2]);
        let before = w.wrote(DESK);
        w.types(DESK, sent);
        w.apps[DESK].now += 1_500;
        w.act(DESK);
        w.types(DESK, edit);
        assert_eq!(w.wrote(DESK), before + 1);
        assert_eq!(w.kept(), ["Check"]);
        w.apps[DESK].flush();
        w.apps[DESK].die();
        w.awake[DESK] = false;
        assert_eq!(w.text(DESK), edit);
        w.types(PHONE, sent);
        w.sends(PHONE);
        w.wait(1_500);
        assert!(w.kept().is_empty());
        w.wakes(DESK);
        assert_eq!(w.said(), [original, sent]);
        assert_eq!(w.texts(), [expected; 2], "edited to {edit:?}");
        assert_eq!(w.kept(), if expected.is_empty() { vec![] } else { vec![edit] });
    }
}

#[test]
fn an_offline_edit_of_a_phone_copy_only_returns_if_it_was_not_sent() {
    for (edit, expected) in [("Half a sen", ""), ("Half a loaf", "Half a loaf")] {
        let mut w = World::new(2);
        w.types(PHONE, "Half a");
        w.wait(1_500);
        assert_eq!(w.text(DESK), "Half a");
        w.sleeps(DESK);
        w.types(DESK, edit);
        w.types(PHONE, "Half a sentence");
        w.sends(PHONE);
        w.wait(1_500);
        assert!(w.kept().is_empty());
        w.wakes(DESK);
        assert_eq!(w.said(), ["Half a sentence"]);
        assert_eq!(w.texts(), [expected; 2]);
        assert_eq!(w.kept(), if expected.is_empty() { vec![] } else { vec![edit] });
    }
}

#[test]
fn a_slip_without_a_revision_picks_it_up_from_the_saved_row() {
    let mut w = World::new(1);
    w.types(DESK, "Before the update");
    w.wait(1_500);
    let rev = w.all[0].drafts(w.home)[0].rev;
    w.sleeps(DESK);
    let app = &mut w.apps[DESK];
    app.flush();
    let name = format!("slip-{}", w.home.0);
    let bytes = app.disk.get_mut(&name).unwrap();
    let mut saved: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    let known = saved["slip"]["known"].as_object_mut().unwrap();
    assert_eq!(known.remove("rev"), Some(rev.into()));
    *bytes = serde_json::to_vec(&saved).unwrap();
    app.die();
    assert_eq!(w.text(DESK), "Before the update");
    w.wakes(DESK);
    w.apps[DESK].flush();
    let saved: serde_json::Value = serde_json::from_slice(&w.apps[DESK].disk[&name]).unwrap();
    assert_eq!(saved["slip"]["known"]["rev"], rev);
    assert_eq!(w.kept(), ["Before the update"]);
}

#[test]
fn rollback_before_thread_creation_keeps_the_writers_cached_draft_in_the_inbox() {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    w.all[0].back_up();
    let home = w.all[0].thread(space, "After backup");
    w.home = home;
    w.rest();
    w.go(DESK, View::Thing(home));
    w.types(DESK, "Keep the original words");
    w.wait(1_500);
    assert_eq!(w.kept(), ["Keep the original words"]);
    w.sleeps(DESK);
    w.all[0].go_back();
    assert!(w.apps[DESK].desk.thing(home).is_some());
    w.wakes(DESK);
    let desk = &mut w.apps[DESK].desk;
    assert!(desk.thing(home).is_none());
    assert!(desk.needs().contains(&Need::Typed(home)));
    desk.rescue(home);
    let View::New(new) = desk.front() else { panic!("missing new session") };
    assert_eq!(desk.paper(new).text, "Keep the original words");
}

#[test]
fn a_rejected_save_waits_for_reconnect_and_retries_without_an_edit() {
    let mut w = World::new(2);
    w.all[0].reject_drafts = true;
    w.types(DESK, "Keep trying");
    w.wait(4_000);
    assert_eq!(w.wrote(DESK), 1);
    assert_eq!(w.texts(), ["Keep trying", ""]);
    assert!(w.kept().is_empty());
    assert_eq!(w.apps[DESK].desk.drafts_due(), None);
    assert!(w.apps[DESK].notes.iter().any(|note| note == "It cannot be done."));
    w.sleeps(DESK);
    w.all[0].reject_drafts = false;
    w.wakes(DESK);
    assert_eq!(w.kept(), ["Keep trying"]);
    assert_eq!(w.texts(), ["Keep trying"; 2]);
    assert_eq!(w.wrote(DESK), 2);
}

#[test]
fn clearing_and_retyping_refused_words_retries_once_without_reconnecting() {
    let mut w = World::new(2);
    let text = "Keep trying";
    w.all[0].reject_drafts = true;
    w.types(DESK, text);
    w.wait(4_000);
    assert_eq!(w.wrote(DESK), 1);
    assert_eq!(w.texts(), [text, ""]);
    assert!(w.kept().is_empty());
    assert_eq!(w.apps[DESK].desk.drafts_due(), None);
    w.all[0].reject_drafts = false;
    w.types(DESK, text);
    w.wait(1_500);
    assert_eq!(w.wrote(DESK), 1);
    w.types(DESK, "");
    assert_eq!(w.wrote(DESK), 1);
    w.types(DESK, text);
    w.wait(4_000);
    assert_eq!(w.wrote(DESK), 2);
    assert_eq!(w.kept(), [text]);
    assert_eq!(w.texts(), [text; 2]);
    assert_eq!(w.apps[DESK].desk.drafts_due(), None);
}

#[test]
fn the_writer_recovers_repeated_unsent_words_after_a_host_rollback() {
    let mut w = World::new(1);
    let text = "Check the hours";
    w.types(DESK, text);
    w.sends(DESK);
    w.wait(1_500);
    w.all[0].back_up();
    w.types(DESK, text);
    w.wait(1_500);
    assert_eq!(w.kept(), [text]);
    w.sleeps(DESK);
    w.all[0].go_back();
    assert!(w.kept().is_empty());
    lose_list(&mut w.apps[DESK]);
    w.wakes(DESK);
    assert_eq!(w.said(), [text]);
    assert_eq!(w.text(DESK), text);
    assert_eq!(w.kept(), [text]);
}

#[test]
fn a_copied_talk_repeated_after_an_older_send_survives_restoring_an_old_host_file() {
    let mut w = World::new(2);
    let text = "Check the hours";
    w.types(PHONE, text);
    w.sends(PHONE);
    w.wait(1_500);
    w.all[0].back_up();
    w.types(PHONE, text);
    w.wait(1_500);
    assert_eq!(w.text(DESK), text);
    w.sleeps(PHONE);
    w.sleeps(DESK);
    w.all[0].go_back();
    assert!(w.kept().is_empty());
    lose_list(&mut w.apps[DESK]);
    w.wakes(DESK);
    assert_eq!(w.said(), [text]);
    assert_eq!(w.text(DESK), text);
    assert_eq!(w.kept(), [text]);
}

#[test]
fn a_copied_talk_sent_on_the_phone_is_not_recovered_from_a_missing_session_list() {
    let (mut w, text) = copied_talk("");
    w.sends(PHONE);
    w.wait(1_500);
    assert_eq!(w.said(), [text.as_str()]);
    w.apps[PHONE].desk.delete(w.home);
    w.wait(1_500);
    w.wakes(DESK);
    assert_eq!(w.apps[DESK].desk.computers()[0].reach, Reach::Here);
    assert!(w.apps[DESK].desk.thing(w.home).is_none());
    assert_eq!(w.typed_for_nothing(DESK), 0);
    assert_eq!(w.text(DESK), text, "the local copy is still intact");
}

#[test]
fn a_copied_talk_edited_here_can_be_recovered_in_full_after_the_phone_deletes_it() {
    let (mut w, text) = copied_talk("\n\nCheck the hours too.");
    w.apps[PHONE].desk.delete(w.home);
    w.wait(1_500);
    w.wakes(DESK);
    assert_eq!(w.typed_for_nothing(DESK), 1);
    let desk = &mut w.apps[DESK].desk;
    desk.rescue(w.home);
    let View::New(new) = desk.front() else { panic!("missing new session") };
    assert_eq!(desk.paper(new).text, text);
    assert!(w.said().is_empty());
}

#[test]
fn finishing_a_reconnect_puts_a_deleted_threads_draft_in_the_inbox() {
    let mut w = World::new(2);
    w.sleeps(PHONE);
    w.types(PHONE, "From the platform");
    let host = w.all[0].me.clone();
    let start = w.all[0].start;
    let nova = ThingId(host.id.0);
    let desk = &mut w.apps[PHONE].desk;
    desk.hear(&road(0), Down::Welcome { protocol: PROTOCOL, host, start, nova });
    let id = desk
        .take()
        .into_iter()
        .find_map(|out| match out {
            Out::Say { up: Up::Get { id, get: Get::Older { count: 0, .. } }, .. } => Some(id),
            _ => None,
        })
        .unwrap();
    let rows = vec![nova_model::Row::Gone(Gone::Thing(w.home))];
    desk.hear(&road(0), Down::Rows { rev: w.all[0].file.rev + 1, rows, anew: false });
    desk.take();
    assert_eq!(desk.computers()[0].reach, Reach::Coming);
    assert!(!desk.needs().contains(&Need::Typed(w.home)));
    desk.hear(&road(0), Down::Got { id, got: Ok(Got::Older { items: vec![], older: false }) });
    desk.take();
    assert_eq!(desk.computers()[0].reach, Reach::Here);
    assert!(desk.needs().contains(&Need::Typed(w.home)));
    assert_eq!(desk.paper(w.home).text, "From the platform");
}

#[test]
fn a_receipt_for_a_draft_that_arrived_after_deletion_does_not_erase_the_only_copy() {
    let mut w = World::new(2);
    let home = w.home;
    w.types(PHONE, "Keep these words");
    w.apps[PHONE].now += 1_500;
    w.act(PHONE);
    let Some(Up::Do(Do { id, act: Act::Draft(_) })) = w.apps[PHONE].ups.last() else { panic!("no draft") };
    let id = *id;
    // The host accepts the late save as a no-op. The changed list follows its receipt.
    let app = &mut w.apps[PHONE];
    app.desk.hear(&road(0), Down::Done { id, outcome: Outcome::Ok });
    let rows = vec![nova_model::Row::Gone(Gone::Thing(home))];
    app.desk.hear(&road(0), Down::Rows { rev: w.all[0].file.rev + 1, rows, anew: false });
    w.act(PHONE);
    assert_eq!((w.kept().len(), w.typed_for_nothing(PHONE), w.text(PHONE)), (0, 1, "Keep these words"));
    w.apps[PHONE].desk.rescue(home);
    let View::New(new) = w.apps[PHONE].desk.front() else { panic!("missing new session") };
    assert_eq!(w.apps[PHONE].desk.paper(new).text, "Keep these words");
    assert!(w.said().is_empty());
}

#[test]
fn a_pending_delete_does_not_refill_the_box_from_the_original_or_a_copy() {
    for writer in [DESK, PHONE] {
        let mut w = World::new(2);
        w.types(writer, "Copied talk");
        w.wait(1_500);
        assert_eq!(w.text(DESK), "Copied talk");
        w.apps[DESK].desk.delete(w.home);
        assert_eq!(w.text(DESK), "");
        w.act(DESK);
        assert_eq!(w.kept(), ["Copied talk"], "Delete has not reached the host yet");
        assert_eq!(w.text(DESK), "", "refilled from device {writer}");
        w.wait(1_500);
        assert!(w.kept().is_empty());
        w.apps[DESK].flush();
        w.apps[DESK].die();
        w.wait(1_500);
        assert_eq!((w.typed_for_nothing(DESK), w.text(DESK)), (0, ""));
    }
}

#[test]
fn a_thread_that_is_deleted_takes_it_along_but_not_what_only_this_device_has() {
    let mut w = World::new(2);
    let home = w.home;
    w.types(DESK, "Half a");
    w.wait(1_500);
    w.apps[PHONE].desk.delete(home);
    w.act(PHONE);
    w.wait(1_500);
    assert_eq!((w.kept().len(), w.typed_for_nothing(DESK), w.typed_for_nothing(PHONE)), (0, 0, 0));
    assert!(w.apps[DESK].notes.is_empty(), "{:?}", w.apps[DESK].notes);

    let mut w = World::new(2);
    let home = w.home;
    w.sleeps(DESK);
    w.types(DESK, "Nobody knows this");
    w.apps[PHONE].desk.delete(home);
    w.act(PHONE);
    w.wakes(DESK);
    assert_eq!((w.kept().len(), w.typed_for_nothing(DESK)), (0, 1));
}

#[test]
fn it_goes_out_once_a_second_and_when_the_window_goes() {
    let mut w = World::new(2);
    let mut text = String::new();
    for _ in 0..50 {
        text.push('a');
        w.types(DESK, &text);
        w.wait(100);
    }
    let wrote = w.wrote(DESK);
    assert!((4..=5).contains(&wrote), "{wrote} times in five seconds");
    // The app knows when to wake up, and does not wake up for nothing.
    w.types(DESK, "The last words");
    let due = w.apps[DESK].desk.drafts_due().unwrap();
    assert!(due > w.apps[DESK].now && due <= w.apps[DESK].now + 1_000);
    w.wait(1_500);
    assert_eq!((w.apps[DESK].desk.drafts_due(), w.text(PHONE)), (None, "The last words"));
    w.types(DESK, "The very last words");
    w.apps[DESK].desk.leave();
    w.act(DESK);
    w.rest();
    assert_eq!(w.text(PHONE), "The very last words");
    // Thousands of acts would be remembered for months otherwise.
    assert_eq!(w.wrote(DESK), wrote + 2);
}

#[test]
fn nothing_is_lost_when_the_program_dies_or_the_computer_forgets() {
    let mut w = World::new(1);
    w.types(DESK, "Half a");
    w.apps[DESK].flush();
    w.apps[DESK].die();
    w.wait(1_500);
    assert_eq!((w.text(DESK), w.kept()), ("Half a", vec!["Half a".to_owned()]));
    // An old copy of its file is put back, in which nobody had typed anything.
    let mut w = World::new(1);
    w.all[0].back_up();
    w.types(DESK, "Half a");
    w.wait(1_500);
    w.all[0].go_back();
    w.apps[DESK].cut(&mut w.all, 0);
    w.wait(1_500);
    assert_eq!((w.text(DESK), w.kept()), ("Half a", vec!["Half a".to_owned()]));
}

#[test]
fn a_new_thread_and_the_computer_of_somebody_else_hear_nothing_of_it() {
    let mut w = World::new(1);
    let new = w.apps[DESK].desk.new_tab(Strip::Agent);
    w.apps[DESK].desk.typed(new, "Half a");
    w.wait(2_000);
    assert_eq!((w.apps[DESK].desk.paper(new).text, w.wrote(DESK)), ("Half a", 0));
    let mut w = World::new(1);
    w.all[0].room = true;
    w.apps[DESK].link_anew(&mut w.all, 0);
    w.rest();
    w.types(DESK, "Not yours");
    w.wait(2_000);
    assert_eq!((w.text(DESK), w.wrote(DESK)), ("Not yours", 0));
}

/// Three devices type, send, sleep, crash, press and take apart what they like. In the end every word is in a box, in a
/// message, or somebody took it out with a key or a press.
fn storm(seed: u64) {
    let mut w = World::new(3);
    let home = w.home;
    w.rng = Rng(seed);
    let mut count = 0;
    // Words that must be somewhere.
    let mut must: BTreeSet<String> = BTreeSet::new();
    let words = |text: &str| text.split_whitespace().map(String::from).collect::<Vec<_>>();
    for _ in 0..120 {
        let at = w.rng.to(3);
        match w.rng.to(12) {
            // Types on.
            0..5 => {
                count += 1;
                let text = format!("{} w{count}", w.text(at)).trim().to_owned();
                must.insert(format!("w{count}"));
                w.types(at, &text);
            }
            5 => {
                w.sends(at);
            }
            6 => {
                // Takes everything out of the box.
                must.retain(|word| !words(w.text(at)).contains(word));
                w.types(at, "");
            }
            7 => {
                if w.awake[at] {
                    w.sleeps(at);
                } else {
                    w.awake[at] = true;
                }
            }
            8 if w.also(at).is_some() => {
                let with = [With::Take, With::Both, With::Leave][w.rng.to(3)];
                if with == With::Take {
                    let with = words(w.also(at).unwrap());
                    must.retain(|word| with.contains(word) || !words(w.text(at)).contains(word));
                }
                let desk = &mut w.apps[at].desk;
                let it = desk.also(home).unwrap();
                desk.take_draft(home, (it.id, it.rev), with);
                w.act(at);
            }
            9 => {
                w.apps[at].flush();
                w.apps[at].die();
                w.awake[at] = true;
            }
            10 => {
                w.all[0].restart();
            }
            _ => {}
        }
        // Not everything arrives before the next one does something.
        let few = w.rng.to(12);
        for _ in 0..few {
            let at = w.rng.to(3);
            if w.awake[at] {
                w.act(at);
                let World { apps, all, rng, .. } = &mut w;
                apps[at].step(all, 0, rng);
            }
        }
        let ms = w.rng.to(900) as Ms;
        w.apps.iter_mut().for_each(|app| app.now += ms);
    }
    w.awake = vec![true; 3];
    w.wait(5_000);
    let mut has: BTreeSet<String> = w.said().into_iter().flat_map(words).collect();
    has.extend(w.texts().into_iter().flat_map(words));
    let lost: Vec<_> = must.difference(&has).collect();
    assert!(lost.is_empty(), "seed {seed}: {lost:?} of {:?} and {:?}", w.texts(), w.said());
    // What the computer keeps is what the boxes say, and each box says what its device has there.
    let boxes: BTreeSet<_> = w.texts().into_iter().filter(|t| !t.is_empty()).map(String::from).collect();
    let kept: BTreeSet<_> = w.kept().into_iter().collect();
    assert_eq!(boxes, kept, "seed {seed}");
}

/// Three hundred storms take 40 s on a core that has nothing else to do. In one test they were cut off after five minutes
/// beside a build, so each tenth is a test of its own.
mod nothing_is_lost_without_a_press {
    fn part(nth: u64) {
        let seed = std::env::var("NOVA_SEED").ok().and_then(|s| s.parse().ok());
        let seeds = seed.map_or(nth * 30 + 1..=nth * 30 + 30, |s: u64| s..=s);
        seeds.for_each(super::storm);
    }

    macro_rules! parts {
        ($($name:ident: $nth:literal),*) => { $(#[test] fn $name() { part($nth) })* };
    }
    parts!(a: 0, b: 1, c: 2, d: 3, e: 4, f: 5, g: 6, h: 7, i: 8, j: 9);
}

// ---- What the second reader of #667 tried.

/// The words of another device came into the box. Nobody chose anything in them.
#[test]
fn r667_the_words_of_another_device_are_not_what_was_chosen_here() {
    use nova_model::rooms::{Called, Guest, May, Person, Room, See};
    let mut w = World::new(2);
    let (id, home) = (RoomId::of(w.home), w.home);
    let who = |n: u128, name: &str| Person { id: PersonId(uuid::Uuid::from_u128(n)), name: name.into() };
    let guest = Guest { workspace: false, who: who(1, "claude"), may: May::Ask, see: See::All, came: 1 };
    let owner = Person { id: PersonId(id.0), name: "Owner".into() };
    let room = Room {
        id,
        rev: 0,
        thing: home,
        owner,
        guests: vec![guest],
        shared: vec![],
        agents: None,
        open: vec![],
        me: None,
    };
    w.all[0].write(vec![nova_model::Row::Room(room)], vec![]);
    w.rest();
    // At the desk the person is chosen.
    let desk = &mut w.apps[DESK].desk;
    let all = desk.room_names(desk.room(home).unwrap(), "cl", false);
    let it = all.into_iter().find(|it| matches!(it.is, Offered::Calls(Called::Person(_)))).unwrap();
    desk.typed(home, "@cl");
    desk.chooses(home, 0, &it);
    w.types(DESK, "@claude ");
    w.wait(1_500);
    // On the phone all of it is deleted, and the agent is called by hand.
    w.types(PHONE, "");
    w.wait(1_500);
    println!("{:?}", w.texts());
    w.types(PHONE, "@claude build it");
    w.wait(1_500);
    if w.also(DESK).is_some() {
        println!("pressed");
        w.press(DESK, With::Take);
    }
    assert_eq!(w.texts(), ["@claude build it"; 2]);
    w.sends(DESK);
    w.rest();
    assert_eq!(w.all[0].chosen.last().unwrap(), &vec![], "nobody chose a person in these words");
}
