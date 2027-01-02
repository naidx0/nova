//! The line between two computers while a helper works on the other one: it breaks off and comes back, the person takes the
//! pairing or a yes back, and something there waits for a yes that only that computer can give.

use super::goes_on::{count, four_of_six, lets_go, quiet, six};
use super::*;
use nova_model::{
    Fares, Lent, LentId,
    servers::{AskServer, DoServer, May},
};
use std::ops::{Deref, DerefMut};

/// A key at each of them, for a service that agents may use there. It stands nowhere else.
const KEYS: [&str; 2] = ["KEY-of-the-laptop-s3cret-0123456789", "KEY-of-the-desk-s3cret-0123456789"];

/// Whatever happens to the line in these tests, no key goes over it or into a log.
struct Tapped(Two);

impl Deref for Tapped {
    type Target = Two;
    fn deref(&self) -> &Two {
        &self.0
    }
}

impl DerefMut for Tapped {
    fn deref_mut(&mut self) -> &mut Two {
        &mut self.0
    }
}

impl Drop for Tapped {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let holds = |all: &[u8], words: &str| all.windows(words.len()).any(|it| it == words.as_bytes());
        let heard = self.0.wire.heard.lock().unwrap();
        assert!(holds(&heard, "Boss"), "this reads what goes over the line");
        for key in KEYS {
            assert!(!holds(&heard, key), "{key} went over the line");
            for folder in &self.0.folders {
                for log in ["engine.log", "pretend.log"] {
                    let log = std::fs::read(folder.path().join(log)).unwrap_or_default();
                    assert!(!holds(&log, key), "{key} is in a log");
                }
            }
        }
    }
}

async fn two() -> (Tapped, Seat, Seat) {
    let (it, mut near, mut far) = Two::new().await;
    for (which, seat) in [&mut near, &mut far].into_iter().enumerate() {
        let shop = it.work.path().join(format!("shop-{which}"));
        std::fs::create_dir(&shop).unwrap();
        let service = json!({"command": env!("CARGO_BIN_EXE_nova-host"), "args": ["pretend-server", shop],
            "env": {"TOKEN": KEYS[which]}});
        let text = json!({"mcpServers": {format!("shop{which}"): service}}).to_string();
        seat.up(&Up::Get { id: 7, get: Get::Server(AskServer::Add { text, mail: false }) });
        let id = loop {
            match seat.hear().await.unwrap() {
                Down::Got { id: 7, got: Ok(Got::Added(all)) } => break all[0],
                Down::Got { id: 7, got } => panic!("{got:?}"),
                _ => {}
            }
        };
        seat.does(Act::Server(DoServer::May { id, may: May::Agents })).await;
    }
    (Tapped(it), near, far)
}

/// `at`: what it has done of its fourth part when the line breaks off. 0: nothing. 1: it said what came of it, and calls it
/// done in that moment, where nobody hears it. 2: all of it.
async fn breaks_off(at: usize) {
    let (it, mut near, mut far) = two().await;
    near.open(it.boss);
    let mut lines: Vec<String> = six().lines().filter(|it| *it != "hold").map(Into::into).collect();
    lines.insert(6 + at, "hold".into());
    asks(&mut near, it.boss, &starts("Prices", &lines.join("\n"))).await;
    let old = helper(&mut far, it.boss, "Prices").await.id;
    let done = if at == 2 { 4 } else { 3 };
    near.open(old);
    near.until_said(if at == 0 { "Three costs 3 euros" } else { "Four costs 4 euros" }).await;
    until_row(&mut near, old, "what is done is known", |it| it.relay.done == done).await;
    it.wire.cut();
    lets_go(&it, 1);
    let row = until_row(&mut near, old, "Desk is offline", |it| it.on.as_ref().unwrap().away.is_some()).await;
    assert_eq!((row.relay.done, row.relay.of), (done, 6), "what is known stays: {row:?}");
    far.open(old);
    far.until_said("All six are there").await;

    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    until_row(&mut near, new, "the rest is done here", |it| !it.busy() && it.relay.done == 6).await;
    near.open(it.boss);
    until(&mut near, "what came of it", |s| !came(s, it.boss).is_empty()).await;
    it.wire.mend();
    until_row(&mut far, old, "it is put away there", |it| it.settled).await;
    quiet(&mut near).await;
    let all = came(&near, it.boss);
    assert_eq!(all.len(), 1, "{at}: {all:?}");
    for (i, name) in ["One", "Two", "Three", "Four", "Five", "Six"].iter().enumerate() {
        let first = count(&all[0], &format!("{name} costs {} euros", i + 1));
        assert_eq!(first, usize::from((i as u32) < done), "{at}, {name}: {}", all[0]);
        assert!(all[0].contains(name), "{at}: {}", all[0]);
    }
}

#[tokio::test]
async fn it_breaks_off_before_a_part_is_done() {
    breaks_off(0).await;
}

#[tokio::test]
async fn it_breaks_off_in_the_moment_in_which_a_part_is_done() {
    breaks_off(1).await;
}

#[tokio::test]
async fn it_breaks_off_right_after_a_part_is_done() {
    breaks_off(2).await;
}

/// The line comes back before anybody pressed. It goes on as if nothing had been, and what was said to it meanwhile comes
/// once and in its order.
#[tokio::test]
async fn it_comes_back_before_anybody_pressed() {
    let (it, mut near, mut far) = two().await;
    let old = four_of_six(&it, &mut near, &mut far).await;
    let says = |n: usize| tool("say", json!({"to": old.0, "words": format!("say Heard {n}")}));
    asks(&mut near, it.boss, &format!("{}\n{}", says(1), says(2))).await;
    until(&mut near, "both were said", |s| answers(s).matches("\"Prices\".").count() == 2).await;
    it.wire.mend();
    until_row(&mut near, old, "it is there again", |it| it.on.as_ref().unwrap().away.is_none()).await;
    lets_go(&it, 1);
    it.wire.hiccup();
    let row = until_row(&mut near, old, "it is done", |it| !it.busy() && it.relay.done == 6).await;
    assert_eq!((row.relay.done, row.relay.of, row.relay.to), (6, 6, None));
    quiet(&mut near).await;
    assert_eq!(helpers(&near, it.boss).len(), 1);
    far.open(old);
    let said = |s: &Seat| -> Vec<String> {
        let of = |it: Item| match it.body {
            Body::Said(said) if it.thing == old => Some(said.text),
            Body::Words { text, .. } if it.thing == old => Some(text),
            _ => None,
        };
        s.items().into_iter().filter_map(of).collect()
    };
    until(&mut far, "both came", |s| said(s).iter().any(|it| it == "say Heard 2")).await;
    quiet(&mut far).await;
    let all = said(&far);
    let once = ["Four costs 4 euros", "Five costs 5 euros", "All six are there", "say Heard 1", "say Heard 2"];
    for what in once {
        assert_eq!(all.iter().filter(|it| *it == what).count(), 1, "{what}: {all:?}");
    }
    let place = |what: &str| all.iter().position(|it| it == what);
    assert!(place("say Heard 1") < place("say Heard 2"));
}

/// Somebody pressed while the line was gone, and nobody stopped the first one before. When the line is back it hears the stop
/// before all else.
#[tokio::test]
async fn it_comes_back_after_somebody_pressed() {
    let (it, mut near, mut far) = two().await;
    let old = four_of_six(&it, &mut near, &mut far).await;
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    until_row(&mut near, new, "it is done here", |it| !it.busy() && it.relay.done == 6).await;
    quiet(&mut near).await;
    let before = near.talk().len();
    it.wire.mend();
    until_row(&mut far, old, "it is stopped there", |it| !it.busy() && it.settled).await;
    lets_go(&it, 1);
    quiet(&mut far).await;
    far.open(old);
    until(&mut far, "its talk", |s| s.items().iter().any(|it| it.thing == old)).await;
    let more = |it: &Item| matches!(&it.body, Body::Words { text, .. } if text.contains("Five costs"));
    assert!(!far.items().iter().any(more), "it did more after the stop");
    quiet(&mut near).await;
    assert_eq!(near.talk().len(), before, "{:?}", near.talk());
}

/// The person takes the pairing back while a helper works there: it is stopped there, also when the line was gone in that
/// moment. What came until then stays here. Paired again, nothing of before goes on by itself.
async fn takes_back(away: bool) {
    let (it, mut near, mut far) = two().await;
    let old = if away {
        four_of_six(&it, &mut near, &mut far).await
    } else {
        near.open(it.boss);
        asks(&mut near, it.boss, &starts("Prices", &six())).await;
        let old = helper(&mut far, it.boss, "Prices").await.id;
        until_row(&mut near, old, "four are done", |it| it.relay.done == 4).await;
        old
    };
    it.wire.paired.store(false, SeqCst);
    until_row(&mut far, old, "it is stopped there", |it| matches!(it.stands(0), Fares::Stopped { .. })).await;
    it.wire.mend();
    let row = until_row(&mut near, old, "it is known here", |it| it.on.as_ref().unwrap().lost).await;
    assert_eq!((row.mark, &*row.line, row.relay.done), (Mark::Stopped, "Desk is not paired any more", 4));
    near.open(old);
    until(&mut near, "what came until then", |s| answers(s).contains("Four costs 4 euros")).await;
    asks(&mut near, it.boss, &starts("More", "say No")).await;
    until(&mut near, "no", |s| answers(s).contains("There is no computer desk")).await;

    it.wire.paired.store(true, SeqCst);
    until_row(&mut near, old, "it is paired again", |it| !it.on.as_ref().unwrap().lost).await;
    lets_go(&it, 1);
    quiet(&mut near).await;
    quiet(&mut far).await;
    assert!(!rows(&far)[&old].busy() && !rows(&near)[&old].busy(), "nothing begins by itself");
    far.open(old);
    until(&mut far, "its talk", |s| s.items().iter().any(|it| it.thing == old)).await;
    assert!(!answers(&far).contains("Five costs") && !answers(&far).contains("All six"), "{}", answers(&far));
    // The person can.
    near.does(Act::GoOn { thing: old, new: ThingId::new(), on: None }).await;
}

#[tokio::test]
async fn a_pairing_that_is_taken_back_stops_what_works_there() {
    takes_back(false).await;
}

#[tokio::test]
async fn a_pairing_that_is_taken_back_while_the_line_is_gone_stops_it_too() {
    takes_back(true).await;
}

/// A yes for always that is taken back here counts there no more from the next step on.
#[tokio::test]
async fn a_yes_for_always_that_is_taken_back_here_is_asked_for_there() {
    let (it, mut near, mut far) = two().await;
    near.open(it.boss);
    near.does(Act::RightsHere { thing: it.boss, rights: Some(Rights::Asks) }).await;
    asks(&mut near, it.boss, &starts("Clears", "ask rm -r old\nhold\nask rm -r old\nsay Gone")).await;
    let there = helper(&mut far, it.boss, "Clears").await.id;
    near.open(there);
    until(&mut near, "the question", |s| question(s, there).is_some()).await;
    let first = question(&near, there).unwrap();
    near.does(Act::Answer { ask: first, answer: Answer::AllowAlways }).await;
    until_row(&mut near, there, "it may", |it| it.allowed && it.busy() && it.mark != Mark::Asks).await;
    near.does(Act::Disallow { thing: there }).await;
    until_row(&mut near, there, "it may no more", |it| !it.allowed).await;
    lets_go(&it, 1);
    until(&mut near, "it asks again", |s| question(s, there).is_some_and(|it| it != first)).await;
}

/// It wants a window of that computer, and only who sits there can give one. It waits for that, past every patience, and
/// nobody here answers it. When that computer goes away and comes back it waits still.
#[tokio::test]
async fn a_yes_that_only_that_computer_can_give_waits_there() {
    let (mut it, mut near, mut far) = two().await;
    near.open(it.boss);
    let borrow = tool("borrow", json!({"window": "Invoices", "why": "The numbers are only there."}));
    // It uses the key of that computer before it asks.
    asks(&mut near, it.boss, &starts("Clerk", &format!("use shop1 key {{}}\n{borrow}"))).await;
    let there = helper(&mut far, it.boss, "Clerk").await.id;
    near.open(there);
    until(&mut near, "the question", |s| question(s, there).is_some()).await;
    let ask = question(&near, there).unwrap();
    assert!(answers(&near).contains("The key is right"), "{}", answers(&near));
    for answer in [Answer::Picked(vec![0]), Answer::Picked(vec![1]), Answer::Deny] {
        let Outcome::No(no) = near.act(Act::Answer { ask, answer }).await else { panic!("it was answered from here") };
        assert_eq!((no.code, &*no.words), (NoCode::Forbidden, "This yes is given on Desk."));
    }
    // Longer than anybody holds a call.
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert_eq!(question(&near, there), Some(ask));

    it.ends(1);
    until_row(&mut near, there, "Desk is offline", |it| it.on.as_ref().unwrap().away.is_some()).await;
    it.starts(1);
    let mut far = it.seat(1).await;
    until_row(&mut near, there, "Desk is back", |it| it.on.as_ref().unwrap().away.is_none()).await;
    quiet(&mut near).await;
    assert_eq!(question(&near, there), Some(ask), "it still waits, and is not asked anew");
    assert_eq!(rows(&near)[&there].mark, Mark::Asks);

    far.open(there);
    until(&mut far, "the question there", |s| question(s, there) == Some(ask)).await;
    let lent = Lent {
        id: LentId::new(),
        to: there,
        name: "Invoices 2026".into(),
        program: "Ledger".into(),
        tab: false,
        needs: None,
        whole: false,
    };
    far.up(&Up::Lent(vec![lent]));
    far.does(Act::Answer { ask, answer: Answer::Picked(vec![0]) }).await;
    until_row(&mut near, there, "it goes on by itself", |it| it.stands(0) == Fares::Done).await;
    until(&mut near, "the answer", |s| answers(s).contains("The answer: Share window")).await;
    assert!(it.told(1).contains("Invoices 2026"), "it knows which window it has");
}

/// It has something new every second, and the line is gone. That the pairing was taken back is seen all the same.
#[tokio::test]
async fn one_that_never_rests_is_stopped_too() {
    let (it, mut near, mut far) = two().await;
    let words: String = (0..60).map(|n| format!("say Step {n}\nsleep 900\n")).collect();
    asks(&mut near, it.boss, &starts("Counts", &words)).await;
    let there = helper(&mut far, it.boss, "Counts").await.id;
    until_row(&mut near, there, "it works", |it| it.busy() && !it.line.starts_with("On its way")).await;
    it.wire.cut();
    until_row(&mut near, there, "Desk is offline", |it| it.on.as_ref().unwrap().away.is_some()).await;
    it.wire.paired.store(false, SeqCst);
    until_row(&mut far, there, "it is stopped there", |it| matches!(it.stands(0), Fares::Stopped { .. })).await;
}

/// It waits for a yes there when the pairing is taken back. Nobody waits for that yes any more.
#[tokio::test]
async fn a_yes_that_waits_there_ends_with_the_pairing() {
    let (it, mut near, mut far) = two().await;
    asks(&mut near, it.boss, &starts("Clerk", &tool("borrow", json!({"window": "Invoices"})))).await;
    let there = helper(&mut far, it.boss, "Clerk").await.id;
    far.open(there);
    until(&mut far, "the question", |s| question(s, there).is_some()).await;
    until_row(&mut near, there, "it is known here", |it| it.mark == Mark::Asks).await;
    it.wire.paired.store(false, SeqCst);
    until(&mut far, "nobody asks any more", |s| question(s, there).is_none()).await;
    until_row(&mut far, there, "it is stopped there", |it| !it.busy()).await;
}

/// It rested for a while before it got more to do. It is seen all the same that it works for a computer that was taken away.
#[tokio::test]
async fn one_that_began_again_later_is_stopped_too() {
    let (it, mut near, mut far) = two().await;
    asks(&mut near, it.boss, &starts("Clerk", "say Ready")).await;
    let there = helper(&mut far, it.boss, "Clerk").await.id;
    until_row(&mut near, there, "it rests", |it| !it.busy() && it.line == "Ready").await;
    // Longer than from one look to the next, so nobody looks any more when it begins.
    tokio::time::sleep(Duration::from_secs(6)).await;
    near.does(say(there, "wait", How::Next)).await;
    until_row(&mut near, there, "it works", |it| it.busy() && !it.line.starts_with("On its way")).await;
    it.wire.cut();
    until_row(&mut near, there, "Desk is offline", |it| it.on.as_ref().unwrap().away.is_some()).await;
    it.wire.paired.store(false, SeqCst);
    until_row(&mut far, there, "it is stopped there", |it| matches!(it.stands(0), Fares::Stopped { .. })).await;
}

/// The pairing goes while something runs there behind the turn that left it. That ends as well, and nobody goes on with what
/// came of it. `words`: how the helper there comes to it, given what runs. `who`: whose it is.
#[cfg(unix)]
async fn ends_whole(who: &str, words: impl Fn(&str) -> String, is: impl Fn(&Thing) -> bool) {
    let (it, mut near, mut far) = two().await;
    let file = |name: &str| it.work.path().join(name);
    let runs = format!(
        "$ touch {}; until test -f {}; do sleep 0.1; done; touch {}",
        file("runs").display(),
        file("may-end").display(),
        file("ended").display()
    );
    asks(&mut near, it.boss, &starts("Tests", &words(&tool("open", json!({"what": runs, "wake": true}))))).await;
    let root = helper(&mut far, it.boss, "Tests").await.id;
    let named = |s: &Seat| rows(s).into_values().find(|it| it.name == who && it.is_thread()).map(|it| it.id);
    until(&mut far, "whose it is", |s| named(s).is_some()).await;
    let there = named(&far).unwrap();
    until_row(&mut far, there, "it stands as it should", is).await;
    until_row(&mut near, root, "it is known here", |it| !it.line.starts_with("On its way")).await;
    let begun = std::time::Instant::now();
    while !file("runs").exists() {
        assert!(begun.elapsed() < LONG_ENOUGH, "it never ran");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    it.wire.paired.store(false, SeqCst);
    until_row(&mut far, there, "nothing of it is left", |it| !it.busy() && !it.waits()).await;
    far.open(there);
    quiet(&mut far).await;
    let ends = |s: &Seat| {
        s.items().iter().filter(|it| it.thing == there && matches!(it.body, Body::Said(_) | Body::Ended(_))).count()
    };
    let before = ends(&far);
    std::fs::write(file("may-end"), "").unwrap();
    quiet(&mut far).await;
    assert!(!file("ended").exists(), "what it left ran on to its end");
    assert_eq!((ends(&far), rows(&far)[&there].busy()), (before, false), "{:?}", far.talk());
}

#[tokio::test]
#[cfg(unix)]
async fn what_rests_there_for_a_computer_that_is_taken_away_ends_whole() {
    ends_whole("Tests", |runs| format!("{runs}\nsay Half of it"), |it| !it.busy() && !it.commands.is_empty()).await;
}

#[tokio::test]
#[cfg(unix)]
async fn what_works_there_for_a_computer_that_is_taken_away_ends_whole() {
    ends_whole("Tests", |runs| format!("{runs}\nhold"), Thing::busy).await;
}

#[tokio::test]
#[cfg(unix)]
async fn what_was_started_there_for_a_computer_that_is_taken_away_ends_whole() {
    let words = |runs: &str| {
        let under = format!("{runs}\nsay Half of it");
        format!("{}\nsay On it", tool("start", json!({"name": "Under", "words": under})))
    };
    ends_whole("Under", words, |it| !it.busy() && !it.commands.is_empty()).await;
}
