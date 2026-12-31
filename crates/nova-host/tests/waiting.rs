//! What a person said and nobody has read can be changed where it waits. It is never said half typed, never twice, and what was
//! typed is never lost.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::puppet::{Here, Program, Programs, Puppet, pick_of};
use desk::*;
use nova_agents::{Event, Tell};
use nova_model::{
    waiting::{Held, Words},
    *,
};
use std::time::Duration;
use uuid::Uuid;

/// An agent at work, and two windows of the person.
struct Works {
    w: Window,
    other: Window,
    p: Program,
    thing: ThingId,
    first: String,
    me: Uuid,
    _programs: Programs,
    _host: Here,
    _folder: tempfile::TempDir,
}

async fn works() -> Works {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let first = p.begin().await;
    p.words("a", "I look.").await;
    w.until("it works", |w| w.words(thing).contains(&"I look.")).await;
    let mut other = Window::open(folder.path());
    other.look_at(thing).await;
    Works { w, other, p, thing, first, me: Uuid::from_u128(1), _programs: programs, _host: host, _folder: folder }
}

fn words(text: &str) -> Words {
    Words { text: text.into(), ..Words::default() }
}

impl Works {
    fn does(&self, does: DoWaiting) -> Act {
        Act::Waiting { thing: self.thing, does }
    }

    async fn hold(&mut self, item: ItemId, draft: &str) {
        let act = self.does(DoWaiting::Hold { item, by: self.me, draft: words(draft) });
        self.w.ok(act).await;
    }

    fn keep(&self, item: ItemId, text: &str) -> Act {
        self.does(DoWaiting::Keep { item, by: self.me, words: words(text) })
    }

    async fn steer(&mut self, text: &str) -> (ItemId, String) {
        let (item, act) = say_now(self.thing, text);
        self.w.ok(act).await;
        let told = self.p.hear().await;
        let Tell::Steer { key, .. } = told else { panic!("{told:?}") };
        self.w.until("it is there", |w| w.sent(item) == Some(Sent::Starting)).await;
        (item, key)
    }

    async fn ends(&mut self, key: String, times: usize) {
        self.p.end(key, Why::Done).await;
        // The next one may have begun already.
        let thing = self.thing;
        self.w.until("the end of a turn", |w| w.ends(thing).len() == times).await;
    }

    /// The next message, and that it was taken.
    async fn hears(&mut self) -> (String, String) {
        let told = self.p.hear().await;
        let Tell::Say { key, text, .. } = told else { panic!("{told:?}") };
        self.p.tell(Event::Began(Some(key.clone()))).await;
        (key, text)
    }

    async fn hears_nothing(&mut self) {
        self.w.wait(300).await;
        let told = self.p.told.try_recv();
        assert!(!matches!(told, Ok(Tell::Say { .. } | Tell::Steer { .. })), "{told:?}");
    }

    fn held(&self) -> Option<Held> {
        self.w.thing(self.thing).waiting.held.as_deref().cloned()
    }
}

#[tokio::test]
async fn nobody_reads_a_message_while_it_is_changed_and_those_behind_it_wait_too() {
    let mut s = works().await;
    let one = s.w.say(s.thing, "One").await;
    let two = s.w.say(s.thing, "Two").await;
    s.hold(one, "One and a ha").await;
    s.ends(s.first.clone(), 1).await;
    s.hears_nothing().await;
    assert_eq!((s.w.sent(one), s.w.sent(two)), (Some(Sent::Waiting), Some(Sent::Waiting)));
    assert!(!s.w.busy(s.thing), "nobody works on it meanwhile");
    // The draft is on every computer of the person.
    s.hold(one, "One and a half").await;
    let thing = s.thing;
    let is = |w: &Window| w.thing(thing).waiting.held.as_ref().is_some_and(|it| it.draft.text == "One and a half");
    s.other.until("the draft", is).await;
    let keep = s.keep(one, "One and a half");
    s.w.ok(keep).await;
    let (key, text) = s.hears().await;
    assert_eq!(text, "One and a half");
    assert_eq!(s.held(), None);
    s.ends(key, 2).await;
    assert_eq!(s.hears().await.1, "Two");
}

#[tokio::test]
async fn left_as_it_was_it_goes_as_it_was_and_one_can_be_sent_past_it() {
    let mut s = works().await;
    let one = s.w.say(s.thing, "One").await;
    let two = s.w.say(s.thing, "Two").await;
    s.hold(one, "One, but").await;
    s.ends(s.first.clone(), 1).await;
    s.hears_nothing().await;
    s.w.ok(Act::SendNow { item: two }).await;
    let (key, text) = s.hears().await;
    assert_eq!(text, "Two");
    s.ends(key, 2).await;
    s.hears_nothing().await;
    let lets_go = s.does(DoWaiting::LetGo { item: one, by: s.me });
    s.w.ok(lets_go).await;
    assert_eq!(s.hears().await.1, "One");
}

#[tokio::test]
async fn one_that_is_in_the_turn_comes_back_to_be_changed() {
    let mut s = works().await;
    let (item, key) = s.steer("The milk").await;
    s.hold(item, "The milk").await;
    assert_eq!(s.p.hear().await, Tell::TakeBack { key: key.clone() });
    // Whoever types fast is done before the program has said whether it was read.
    let keep = s.keep(item, "The oat milk");
    s.w.ok(keep).await;
    assert_eq!(s.w.sent(item), Some(Sent::Starting));
    s.p.tell(Event::Steered { key, taken: false }).await;
    let told = s.p.hear().await;
    assert!(matches!(&told, Tell::Steer { text, .. } if text == "The oat milk"), "{told:?}");
    s.w.until("nobody holds it", |w| w.thing(s.thing).waiting.held.is_none()).await;
}

#[tokio::test]
async fn whoever_can_only_leave_it_out_hears_the_new_words_as_a_message_of_their_own() {
    let mut s = works().await;
    let (item, key) = s.steer("The milk").await;
    s.hold(item, "The milk").await;
    s.p.hear().await;
    s.p.tell(Event::LeftOut(key)).await;
    let thing = s.thing;
    s.w.until("a new one", |w| w.thing(thing).waiting.held.as_ref().is_some_and(|it| it.item != item)).await;
    let new = s.held().unwrap().item;
    s.ends(s.first.clone(), 1).await;
    s.hears_nothing().await;
    // By its old name, too: whoever types fast knows only that one.
    let keep = s.keep(item, "The oat milk");
    s.w.ok(keep).await;
    assert_eq!(s.hears().await.1, "The oat milk");
}

/// The new message stands where the old one stood, so nobody reads the one behind it while it is written in.
#[tokio::test]
async fn one_that_is_left_out_keeps_its_place_before_those_behind_it() {
    for undone in [false, true] {
        let mut s = works().await;
        let (item, key) = s.steer("The milk").await;
        let two = s.w.say(s.thing, "Two").await;
        if undone {
            s.w.ok(Act::TakeBack { item }).await;
        } else {
            s.hold(item, "The milk").await;
        }
        s.p.hear().await;
        s.p.tell(Event::LeftOut(key)).await;
        let thing = s.thing;
        let left = |it: &Item| it.id == item && matches!(&it.body, Body::Said(it) if it.left_out);
        let out = |w: &Window| w.all(thing).any(left);
        s.w.until("it is left out", out).await;
        if undone {
            // Nothing runs that it could go into again, and the one behind it does not go meanwhile.
            s.hold(two, "Two").await;
            s.ends(s.first.clone(), 1).await;
            let back = s.does(DoWaiting::Back { item });
            s.w.ok(back).await;
        } else {
            s.ends(s.first.clone(), 1).await;
            s.hears_nothing().await;
            assert_eq!(s.w.sent(two), Some(Sent::Waiting));
            let keep = s.keep(item, "The oat milk");
            s.w.ok(keep).await;
        }
        let (key, text) = s.hears().await;
        assert_eq!(text, if undone { "The milk" } else { "The oat milk" });
        if undone {
            let keep = s.keep(two, "Two");
            s.w.ok(keep).await;
        }
        s.ends(key, 2).await;
        assert_eq!(s.hears().await.1, "Two");
    }
}

/// Taken away, the others are moved, and it comes back: before those that it stood before.
#[tokio::test]
async fn one_that_comes_back_stands_where_it_stood_also_when_the_others_were_moved() {
    let mut s = works().await;
    let mut all = vec![];
    for text in ["One", "Two", "Three"] {
        all.push(s.w.say(s.thing, text).await);
    }
    s.w.ok(Act::TakeBack { item: all[0] }).await;
    for does in [DoWaiting::Order { items: vec![all[2], all[1]] }, DoWaiting::Back { item: all[0] }] {
        let act = s.does(does);
        s.w.ok(act).await;
    }
    let mut key = s.first.clone();
    for (n, text) in ["One", "Three", "Two"].into_iter().enumerate() {
        s.ends(key, n + 1).await;
        let (next, said) = s.hears().await;
        assert_eq!(said, text);
        key = next;
    }
}

/// Its agent has not said yet whether it read the one that is changed. What another window says waits behind it all the same.
#[tokio::test]
async fn nobody_goes_past_one_that_is_not_back_from_its_agent_yet() {
    for read in [false, true] {
        let mut s = works().await;
        let (item, key) = s.steer("One").await;
        s.hold(item, "One").await;
        assert_eq!(s.p.hear().await, Tell::TakeBack { key: key.clone() });
        s.other.ok(say_now(s.thing, "Two").1).await;
        s.hears_nothing().await;
        let keep = s.keep(item, "One, changed");
        s.w.ok(keep).await;
        s.hears_nothing().await;
        s.p.tell(Event::Steered { key, taken: read }).await;
        let all: &[&str] = if read { &["Two"] } else { &["One, changed", "Two"] };
        for text in all {
            let told = s.p.hear().await;
            assert!(matches!(&told, Tell::Steer { text: it, .. } if it == text), "{text}: {told:?}");
        }
    }
}

/// Both go into the turn when the change is over, and as they stand at the box.
#[tokio::test]
async fn what_waited_for_the_end_of_a_change_goes_behind_it() {
    let mut s = works().await;
    let (item, key) = s.steer("One").await;
    s.hold(item, "One").await;
    s.p.hear().await;
    s.p.tell(Event::Steered { key, taken: false }).await;
    s.w.until("it is back", |w| w.sent(item) == Some(Sent::Waiting)).await;
    s.w.ok(say_now(s.thing, "Two").1).await;
    s.hears_nothing().await;
    let keep = s.keep(item, "One, changed");
    s.w.ok(keep).await;
    for text in ["One, changed", "Two"] {
        let told = s.p.hear().await;
        assert!(matches!(&told, Tell::Steer { text: it, .. } if it == text), "{text}: {told:?}");
    }
}

/// The window that kept the new words is gone, and the old ones were read. They are nowhere else, so no other change takes
/// their place until a window has put them into its box.
#[tokio::test]
async fn words_that_nobody_has_got_yet_are_not_written_over() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.ok(say(thing, "say hello").1).await;
    w.ended(thing, 1).await;
    let read = w.all(thing).find(|it| matches!(it.body, Body::Said(_))).unwrap().id;
    let (item, by) = (ItemId::new(), Uuid::from_u128(1));
    let wait = Act::Say {
        thing,
        item,
        text: "say bye".into(),
        files: vec![],
        pick: Some(pick("slow")),
        how: How::Next,
        chosen: vec![],
        by_hand: vec![],
    };
    host.kill();
    {
        let mut store = nova_store::Store::open(&folder.path().join("nova.db")).unwrap();
        let held = Held {
            item: read,
            by,
            at: 1,
            draft: words("say hello there"),
            done: true,
            read: true,
            was: None,
            kept: None,
        };
        let writes = |w: &mut nova_store::Write| w.change_thing(thing, |it| it.waiting.held = Some(Box::new(held)));
        store.write(nova_store::Keep::Disk, writes).unwrap();
    }
    host.start_again();
    w.ok(wait).await;
    let hold = Act::Waiting { thing, does: DoWaiting::Hold { item, by: Uuid::from_u128(2), draft: words("say bye") } };
    assert_eq!(w.no(hold.clone()).await, NoCode::Late);
    assert_eq!(w.thing(thing).waiting.held.as_ref().unwrap().draft.text, "say hello there");
    w.ok(Act::Waiting { thing, does: DoWaiting::LetGo { item: read, by: Uuid::from_u128(2) } }).await;
    w.ok(hold).await;
}

/// Its new words are agreed, and its agent has not said yet whether it read the old ones. Somebody opens it once more and
/// leaves it as it is. What was agreed goes, whenever the agent says it, and when it was too late it is still there.
#[tokio::test]
async fn new_words_that_are_agreed_stay_agreed_when_it_is_opened_once_more() {
    for (taken, before) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut s = works().await;
        let (item, key) = s.steer("The milk").await;
        s.hold(item, "The milk").await;
        s.p.hear().await;
        let keep = s.keep(item, "The oat milk");
        s.w.ok(keep).await;
        s.hold(item, "The oat milk").await;
        let lets_go = s.does(DoWaiting::LetGo { item, by: s.me });
        let says = Event::Steered { key, taken };
        let thing = s.thing;
        if before {
            s.p.tell(says).await;
            let said = if taken { Sent::Taken } else { Sent::Waiting };
            s.w.until("the agent has said it", |w| w.sent(item) == Some(said)).await;
            s.w.ok(lets_go).await;
        } else {
            s.w.ok(lets_go).await;
            s.p.tell(says).await;
        }
        if taken {
            let late = |w: &Window| w.thing(thing).waiting.held.as_ref().is_some_and(|it| it.read && it.done);
            s.w.until("the new words are still there", late).await;
            assert_eq!(s.held().unwrap().draft.text, "The oat milk", "before: {before}");
            // Once a window has them in its box, they are away here.
            let lets_go = s.does(DoWaiting::LetGo { item, by: s.me });
            s.w.ok(lets_go).await;
            assert_eq!(s.held(), None);
        } else {
            let told = s.p.hear().await;
            assert!(matches!(&told, Tell::Steer { text, .. } if text == "The oat milk"), "before: {before}: {told:?}");
            s.w.until("nobody holds it", |w| w.thing(thing).waiting.held.is_none()).await;
        }
    }
}

/// An older Nova wrote it down, and knows of nothing that was kept. Whoever leaves the message leaves it as it was.
#[tokio::test]
async fn a_change_that_an_older_nova_wrote_down_ends_as_before() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.ok(say(thing, "hold").1).await;
    w.until("it works", |w| w.busy(thing)).await;
    let (item, by) = (w.say(thing, "say The milk").await, Uuid::from_u128(1));
    let hold = DoWaiting::Hold { item, by, draft: words("say The oat milk") };
    w.ok(Act::Waiting { thing, does: hold }).await;
    let held = w.thing(thing).waiting.held.clone().unwrap();
    assert!(!serde_json::to_string(&held).unwrap().contains("kept"), "it is written as an older one writes it");
    host.kill();
    host.start_again();
    w.until("it is still held", |w| w.thing(thing).waiting.held.is_some()).await;
    w.ok(Act::Waiting { thing, does: DoWaiting::LetGo { item, by } }).await;
    w.until("nobody holds it", |w| w.thing(thing).waiting.held.is_none()).await;
    let is = |it: &&Item| matches!(&it.body, Body::Said(said) if it.id == item && said.text == "say The milk");
    assert!(w.all(thing).any(|it| is(&it)), "as it was");
}

/// Its window is gone, and its agent has read the old words. Another window has the new ones at once, and one press counts.
#[tokio::test]
async fn new_words_that_came_too_late_go_once_or_away() {
    for goes in [true, false] {
        let mut s = works().await;
        let (item, key) = s.steer("The milk").await;
        s.hold(item, "The milk").await;
        s.p.hear().await;
        let keep = s.keep(item, "The oat milk");
        s.w.ok(keep).await;
        let act = s.does(DoWaiting::TooLate { item, goes });
        assert_eq!(s.other.no(act.clone()).await, NoCode::Late, "nobody knows yet whether it was read");
        s.p.tell(Event::Steered { key, taken: true }).await;
        let thing = s.thing;
        let read = |w: &Window| w.thing(thing).waiting.held.as_ref().is_some_and(|it| it.read);
        s.other.until("it was read", read).await;
        s.other.ok(act.clone()).await;
        assert_eq!(s.w.no(act).await, NoCode::Late);
        s.w.until("nobody holds it", |w| w.thing(thing).waiting.held.is_none()).await;
        if goes {
            let told = s.p.hear().await;
            assert!(matches!(&told, Tell::Steer { text, .. } if text == "The oat milk"), "{told:?}");
        } else {
            s.hears_nothing().await;
        }
    }
}

/// Only what is new has to be decided about.
#[tokio::test]
async fn one_that_was_opened_and_not_changed_leaves_nothing_behind() {
    let mut s = works().await;
    let (item, key) = s.steer("The milk").await;
    s.hold(item, "The milk").await;
    s.p.hear().await;
    s.p.tell(Event::Steered { key, taken: true }).await;
    let thing = s.thing;
    s.w.until("nobody holds it", |w| w.sent(item) == Some(Sent::Taken) && w.thing(thing).waiting.held.is_none()).await;
}

/// The new words are refused, and "Send now" comes right behind them. The old ones do not go.
#[tokio::test]
async fn new_words_that_are_refused_are_not_sent_as_the_old_ones() {
    let mut s = works().await;
    let one = s.w.say(s.thing, "One").await;
    s.hold(one, "One").await;
    let keep = s.keep(one, &"a".repeat((1 << 20) + 1));
    assert_eq!(s.w.no(keep).await, NoCode::Invalid);
    assert_eq!(s.w.no(Act::SendNow { item: one }).await, NoCode::Late);
    s.hears_nothing().await;
    assert_eq!(s.w.sent(one), Some(Sent::Waiting));
}

/// Whoever types fast has not heard yet that its words are in another message by now, and removes the one they know.
#[tokio::test]
async fn one_that_was_left_out_and_is_removed_a_moment_later_is_gone() {
    let mut s = works().await;
    let (item, key) = s.steer("The milk").await;
    s.hold(item, "The milk").await;
    s.p.hear().await;
    s.p.tell(Event::LeftOut(key)).await;
    let thing = s.thing;
    s.w.until("a new one", |w| w.thing(thing).waiting.held.as_ref().is_some_and(|it| it.item != item)).await;
    let new = s.held().unwrap().item;
    s.w.ok(Act::TakeBack { item }).await;
    s.w.until("it is gone", |w| w.sent(new) == Some(Sent::TakenBack)).await;
    assert_eq!(s.held(), None);
    s.ends(s.first.clone(), 1).await;
    s.hears_nothing().await;
}

#[tokio::test]
async fn when_it_was_read_a_moment_before_the_new_words_are_still_there() {
    let mut s = works().await;
    let (item, key) = s.steer("The milk").await;
    s.hold(item, "The oat mi").await;
    s.p.hear().await;
    s.p.tell(Event::Steered { key, taken: true }).await;
    s.w.until("it was read", |w| w.sent(item) == Some(Sent::Taken)).await;
    let keep = s.keep(item, "The oat milk");
    assert_eq!(s.w.no(keep).await, NoCode::Late);
    assert_eq!(s.held().unwrap().draft.text, "The oat mi", "until a window has put it into its box");
    let lets_go = s.does(DoWaiting::LetGo { item, by: s.me });
    s.w.ok(lets_go).await;
    assert_eq!(s.held(), None);
    s.ends(s.first.clone(), 1).await;
    s.hears_nothing().await;
}

#[tokio::test]
async fn of_two_windows_one_changes_it_and_the_other_hears_that() {
    let mut s = works().await;
    let one = s.w.say(s.thing, "One").await;
    s.hold(one, "One, from here").await;
    let by = Uuid::from_u128(2);
    for does in [
        DoWaiting::Hold { item: one, by, draft: words("One, from there") },
        DoWaiting::Keep { item: one, by, words: words("One, from there") },
        DoWaiting::LetGo { item: one, by },
    ] {
        let act = s.does(does);
        assert_eq!(s.other.no(act).await, NoCode::Late);
    }
    let keep = s.keep(one, "One, from here");
    s.w.ok(keep).await;
    s.ends(s.first.clone(), 1).await;
    assert_eq!(s.hears().await.1, "One, from here");
}

#[tokio::test]
async fn they_go_in_the_order_of_the_person_joined_or_back_again() {
    let mut s = works().await;
    let mut all = vec![];
    for text in ["One", "Two", "Three", "Four"] {
        all.push(s.w.say(s.thing, text).await);
    }
    for does in [
        DoWaiting::Order { items: vec![all[3], all[0], all[1], all[2]] },
        DoWaiting::Join { item: all[2], with: all[1] },
    ] {
        let act = s.does(does);
        s.w.ok(act).await;
    }
    s.w.ok(Act::TakeBack { item: all[0] }).await;
    let back = s.does(DoWaiting::Back { item: all[0] });
    s.w.ok(back).await;
    let mut key = s.first.clone();
    for (n, text) in ["Four", "One", "Two\n\nThree"].into_iter().enumerate() {
        s.ends(key, n + 1).await;
        let (next, said) = s.hears().await;
        assert_eq!(said, text);
        key = next;
    }
    s.ends(key, 4).await;
    s.hears_nothing().await;
}

/// Taken away while it is changed: those behind it waited only for that.
#[tokio::test]
async fn when_the_changed_one_is_taken_away_the_next_one_goes() {
    let mut s = works().await;
    let one = s.w.say(s.thing, "One").await;
    s.w.say(s.thing, "Two").await;
    s.hold(one, "").await;
    s.ends(s.first.clone(), 1).await;
    s.hears_nothing().await;
    s.w.ok(Act::TakeBack { item: one }).await;
    assert_eq!((s.hears().await.1.as_str(), s.held()), ("Two", None));
}

/// It was to go into the running turn, and what is joined to it goes there with it.
#[tokio::test]
async fn one_that_is_joined_with_another_still_goes_into_the_turn() {
    let mut s = works().await;
    let one = s.w.say(s.thing, "One").await;
    s.hold(one, "One").await;
    let (two, act) = say_now(s.thing, "Two");
    s.w.ok(act).await;
    let three = s.w.say(s.thing, "Three").await;
    s.hears_nothing().await;
    let join = s.does(DoWaiting::Join { item: three, with: two });
    s.w.ok(join).await;
    let keep = s.keep(one, "One, changed");
    s.w.ok(keep).await;
    let told = s.p.hear().await;
    assert!(matches!(&told, Tell::Steer { text, .. } if text == "Two\n\nThree"), "{told:?}");
}

/// The engine is ended with a message in the hand. It is there again as it was, and still nobody reads it.
#[tokio::test]
async fn a_dead_engine_loses_nothing_of_a_change_and_sends_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    let (item, by) = (ItemId::new(), Uuid::from_u128(1));
    let say = Act::Say {
        thing,
        item,
        text: "say hello".into(),
        files: vec![],
        pick: Some(pick("slow")),
        how: How::Next,
        chosen: vec![],
        by_hand: vec![],
    };
    w.ok(say).await;
    let hold = DoWaiting::Hold { item, by, draft: words("say hello th") };
    w.ok(Act::Waiting { thing, does: hold }).await;
    std::fs::write(folder.path().join("go"), "").unwrap();
    let starts = w.starts.len();
    host.kill_and_start();
    w.until("the engine again", |w| w.starts.len() > starts).await;
    w.wait(500).await;
    assert_eq!((times_told(folder.path(), "say hello"), w.sent(item)), (0, Some(Sent::Waiting)));
    assert_eq!(w.thing(thing).waiting.held.as_ref().unwrap().draft.text, "say hello th");
    // The answer is lost with the engine, so the window says the same once more.
    let (id, keep) = (ActId::new(), DoWaiting::Keep { item, by, words: words("say hello there") });
    let keep = Act::Waiting { thing, does: keep };
    w.send(Up::Do(Do { id, act: keep.clone() }));
    host.kill_and_start();
    assert_eq!(w.act_as(id, keep).await, Outcome::Ok);
    w.ended(thing, 1).await;
    assert_eq!(w.words(thing), ["hello there"]);
    assert_eq!(times_told(folder.path(), "say hello"), 1);
}

/// `NOVA_SEED=7` for another one. Two windows change, move, join, send and take back what waits, while the agent reads it.
#[tokio::test]
async fn in_a_storm_every_message_is_read_once_and_as_it_was_kept_last() {
    let seed = std::env::var("NOVA_SEED").ok().and_then(|it| it.parse().ok()).unwrap_or(1u64);
    for round in 0..12 {
        storm(seed * 1000 + round).await;
    }
}

async fn storm(seed: u64) {
    println!("NOVA_SEED {seed}");
    let mut luck = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut to = |most: usize| {
        luck ^= luck << 13;
        luck ^= luck >> 7;
        luck ^= luck << 17;
        (luck >> 33) as usize % most
    };
    let mut s = works().await;
    let ids = [Uuid::from_u128(1), Uuid::from_u128(2)];
    // What each will say, as the engine has agreed. A joined one says nothing of its own.
    let mut all: Vec<(ItemId, String)> = vec![];
    let (mut key, mut read, mut ends) = (s.first.clone(), vec![], 0);
    for step in 0..60 {
        too_late(&mut s, &mut all, seed).await;
        let who = to(2);
        let some = (!all.is_empty()).then(|| all[to(all.len())].0);
        // What this window is at itself. As `Desk` does it: that comes first, and words that it is done with are what it
        // begins with when it opens that message again.
        let own = [&s.w, &s.other][who].thing(s.thing).waiting.held.as_deref().filter(|it| it.by == ids[who]).cloned();
        let act = match (to(8), some) {
            (0 | 1, _) | (_, None) => {
                let (item, act) = say(s.thing, &format!("m{step}"));
                all.push((item, format!("m{step}")));
                act
            }
            (2 | 5, Some(_)) if let Some(Held { item, draft, done: true, .. }) = own => {
                s.does(DoWaiting::Hold { item, by: ids[who], draft })
            }
            (2, Some(item)) if let Some(own) = own.filter(|it| it.item != item) => {
                s.does(DoWaiting::LetGo { item: own.item, by: ids[who] })
            }
            (2, Some(item)) => s.does(DoWaiting::Hold { item, by: ids[who], draft: words("half") }),
            (3 | 4, Some(item)) => s.does(DoWaiting::Keep { item, by: ids[who], words: words(&format!("k{step}")) }),
            (5, Some(item)) => s.does(DoWaiting::LetGo { item, by: ids[who] }),
            (6, Some(item)) => {
                let mut items: Vec<_> = all.iter().map(|it| it.0).rev().collect();
                items.retain(|it| *it != item);
                s.does(DoWaiting::Order { items })
            }
            (_, Some(item)) => Act::SendNow { item },
        };
        // The agent comes to its end in the same moment.
        let over = to(3) == 0;
        if over {
            s.p.end(key.clone(), Why::Done).await;
        }
        let done = [&mut s.w, &mut s.other][who].act(act.clone()).await;
        if let (Outcome::Ok, Act::Waiting { does: DoWaiting::Keep { item, words, .. }, .. }) = (done, &act) {
            all.iter_mut().filter(|it| it.0 == *item).for_each(|it| it.1.clone_from(&words.text));
        }
        if over {
            ends += 1;
            while let Some(next) = goes_on(&mut s, &mut read).await {
                key = next;
                if to(2) == 0 {
                    break;
                }
                s.p.end(key.clone(), Why::Done).await;
                ends += 1;
            }
        }
    }
    let _ = ends;
    // Everybody lets go, and all that is left is read.
    for _ in 0..200 {
        // Only now this window hears what the other one still holds, and what was read meanwhile.
        s.w.wait(20).await;
        too_late(&mut s, &mut all, seed).await;
        let held = s.w.thing(s.thing).waiting.held.as_deref().cloned();
        if let Some(Held { item, by, .. }) = held.clone().filter(|it| !it.done) {
            let act = s.does(DoWaiting::LetGo { item, by });
            let _ = s.w.act(act).await;
        }
        s.p.end(key.clone(), Why::Done).await;
        match goes_on(&mut s, &mut read).await {
            Some(next) => key = next,
            None if held.is_none() && all.iter().all(|it| s.w.sent(it.0) == Some(Sent::Taken)) => break,
            None => {}
        }
    }
    let mut said: Vec<_> = all.iter().map(|it| it.1.clone()).collect();
    said.sort();
    read.sort();
    assert_eq!(read, said, "{seed}: each once, and as it was kept last");
}

/// The agent had one already and read its old words, though new ones were agreed: `Held::done`. Then the new ones, and no
/// others, have to be there still. They are sent as a message of their own, which is read once like every other.
async fn too_late(s: &mut Works, all: &mut Vec<(ItemId, String)>, seed: u64) {
    let Some(held) = s.w.thing(s.thing).waiting.held.as_deref().filter(|it| it.read).cloned() else { return };
    let old = s.w.all(s.thing).find(|it| it.id == held.item).unwrap();
    let Body::Said(Said { text: old, .. }) = old.body.clone() else { panic!("{old:?}") };
    let at = all.iter().position(|it| it.0 == held.item).unwrap();
    let new = all[at].1 != old;
    if new {
        assert_eq!(held.draft.text, all[at].1, "{seed}: what was agreed is still there");
    }
    // Nothing was agreed beside what it read, so what was typed goes into the box of its window.
    let act = s.does(DoWaiting::TooLate { item: held.item, goes: new });
    s.w.ok(act).await;
    if new {
        let is = |it: &&Item| matches!(&it.body, Body::Said(it) if it.text == held.draft.text);
        let id = s.w.all(s.thing).find(is).expect("a message of its own").id;
        all[at].1 = old;
        all.push((id, held.draft.text));
    }
}

/// Takes whatever its program is told next, if that comes soon.
async fn goes_on(s: &mut Works, read: &mut Vec<String>) -> Option<String> {
    let until = tokio::time::Instant::now() + Duration::from_millis(80);
    while let Ok(told) = tokio::time::timeout_at(until, s.p.told.recv()).await {
        match told.expect("its program goes on") {
            Tell::Say { key, text, .. } => {
                read.push(text);
                s.p.tell(Event::Began(Some(key.clone()))).await;
                return Some(key);
            }
            Tell::Steer { key, text, .. } => {
                read.push(text);
                s.p.tell(Event::Steered { key, taken: true }).await;
            }
            // It has read them all.
            Tell::Stop => return None,
            _ => {}
        }
    }
    None
}
