//! What Nova learns from what a person clears, opens and answers, over many made-up days.
#![allow(clippy::unwrap_used)]

use nova_brain::{Brain, Came};
use nova_model::brain::{DoTalk, Kind, Look, Stream, Talk};

const NOW: i64 = 1_800_000_000_000;
const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

fn brain() -> (tempfile::TempDir, Brain) {
    let folder = tempfile::tempdir().unwrap();
    let mut it = Brain::open(&folder.path().join("brain.db")).unwrap();
    it.feed("mail", Kind::Mail, "Mail", "").unwrap();
    it.feed("agents", Kind::Agent, "Agents", "").unwrap();
    (folder, it)
}

fn from(who: &str, ext: &str, at: i64) -> Came {
    Came {
        ext: ext.into(),
        talk: ext.into(),
        title: "The new list".into(),
        handle: format!("{}@example.com", who.replace(' ', ".").to_lowercase()),
        name: who.into(),
        at,
        text: "It is out now.".into(),
        ..Came::default()
    }
}

fn answer(to: &Came, at: i64) -> Came {
    Came { ext: format!("{}-mine", to.ext), mine: true, handle: String::new(), name: String::new(), at, ..to.clone() }
}

fn stream(it: &Brain, now: i64) -> Stream {
    it.stream(&Look { count: 10_000, ..Look::default() }, now).unwrap()
}

fn talk(it: &Brain, came: &Came, now: i64) -> Talk {
    let id = it.talk_of(&came.ext).unwrap();
    let all = stream(it, now).talks;
    all.into_iter().find(|it| Some(it.id) == id || it.same == came.talk).unwrap()
}

/// It comes, and this is what is done with it a while later.
fn comes(it: &mut Brain, came: &Came, does: Option<(DoTalk, i64)>) -> (Talk, i64) {
    it.put("mail", std::slice::from_ref(came), None, came.at).unwrap();
    let one = talk(it, came, came.at);
    let batch = does.map_or(0, |(does, after)| it.does(&[one.id], &does, "you", came.at + after).unwrap());
    (one, batch)
}

#[test]
fn who_is_cleared_unread_five_times_in_a_row_goes_to_everything_until_that_is_taken_back() {
    let (_folder, mut it) = brain();
    let mut last = 0;
    for n in 0..5 {
        let (one, batch) =
            comes(&mut it, &from("Shoe fair", &n.to_string(), NOW + n * HOUR), Some((DoTalk::Done, MINUTE)));
        assert!(one.worth, "{n}: so far they are important");
        assert_eq!(stream(&it, NOW + n * HOUR + 2 * MINUTE).habits.len(), usize::from(n == 4), "{n}");
        last = batch;
    }
    let habit = stream(&it, NOW + 5 * HOUR).habits.remove(0);
    assert_eq!((&*habit.who, habit.worth, habit.many), ("Shoe fair", false, 5));
    let (next, _) = comes(&mut it, &from("Shoe fair", "next", NOW + 5 * HOUR), None);
    assert_eq!((next.worth, &*next.why), (false, "You cleared five of theirs unread"));
    // It is said for an hour, and not again with the next one.
    assert!(stream(&it, NOW + 6 * HOUR).habits.is_empty());

    // The last of them is taken back: that were four, and the letter that came since stands where it would have.
    it.undo(last, None).unwrap();
    assert!(talk(&it, &from("Shoe fair", "next", 0), NOW + 6 * HOUR).worth);
    assert!(stream(&it, NOW + 5 * HOUR).habits.is_empty());

    // Learned again, and the person says no: then never again.
    let one = talk(&it, &from("Shoe fair", "next", 0), NOW + 6 * HOUR);
    it.does(&[one.id], &DoTalk::Done, "you", NOW + 6 * HOUR).unwrap();
    let habit = stream(&it, NOW + 6 * HOUR).habits.remove(0);
    it.unlearns(habit.person).unwrap();
    for n in 10..30 {
        let (one, _) = comes(&mut it, &from("Shoe fair", &n.to_string(), NOW + n * HOUR), Some((DoTalk::Done, MINUTE)));
        assert!(one.worth && stream(&it, NOW + n * HOUR + MINUTE).habits.is_empty(), "{n}");
    }
}

#[test]
fn a_list_goes_after_three_and_whoever_was_opened_answered_or_cleared_with_everybody_does_not() {
    let (_folder, mut it) = brain();
    // The mailbox calls them important, so they stood there.
    for n in 0..4 {
        let list = Came { bulk: true, important: Some(true), ..from("Adverts", &format!("list{n}"), NOW + n * HOUR) };
        assert_eq!(comes(&mut it, &list, Some((DoTalk::Done, MINUTE))).0.worth, n < 3, "{n}");
    }
    // One in between is opened.
    for n in 0..7 {
        let does = if n == 3 { (DoTalk::Seen, 5 * HOUR) } else { (DoTalk::Done, MINUTE) };
        assert!(comes(&mut it, &from("Bo", &format!("bo{n}"), NOW + n * DAY), Some(does)).0.worth, "{n}");
    }
    // Once the person has written to them.
    let first = from("Cleo", "cleo", NOW);
    comes(&mut it, &first, None);
    it.put("mail", &[answer(&first, NOW + HOUR)], None, NOW + HOUR).unwrap();
    for n in 0..8 {
        assert!(
            comes(&mut it, &from("Cleo", &format!("cleo{n}"), NOW + n * DAY), Some((DoTalk::Done, MINUTE))).0.worth
        );
    }
    // A press that clears all says little of each. Six letters of Dan go with one of Ada, twice.
    for n in 0..2 {
        let at = NOW + n * DAY;
        let mut all: Vec<_> = (0..6).map(|k| from("Dan", &format!("dan{n}{k}"), at)).collect();
        all.push(from("Ada", &format!("ada{n}"), at));
        it.put("mail", &all, None, at).unwrap();
        let ids: Vec<_> = all.iter().map(|one| talk(&it, one, at)).map(|one| (one.id, one.worth)).collect();
        assert!(ids.iter().all(|it| it.1), "{n}");
        it.does(&ids.iter().map(|it| it.0).collect::<Vec<_>>(), &DoTalk::Done, "you", at + MINUTE).unwrap();
    }
    assert!(comes(&mut it, &from("Dan", "dan", NOW + 3 * DAY), None).0.worth);
}

#[test]
fn what_was_learned_never_hides_a_question_a_code_or_the_word_of_the_person() {
    let (_folder, mut it) = brain();
    for n in 0..5 {
        comes(&mut it, &from("Tool", &n.to_string(), NOW + n * HOUR), Some((DoTalk::Done, MINUTE)));
    }
    let at = NOW + 6 * HOUR;
    let says =
        |ext: &str, title: &str, text: &str| Came { title: title.into(), text: text.into(), ..from("Tool", ext, at) };
    assert!(!comes(&mut it, &says("plain", "News", "All is well."), None).0.worth);
    for (ext, title, text) in [
        ("asks", "The list", "We print on Monday. Do you want one?"),
        ("code", "Your verification code", "It is 12."),
        ("safe", "New sign-in to your account", "On a phone."),
    ] {
        assert!(comes(&mut it, &says(ext, title, text), None).0.worth, "{title}");
    }
    let plain = talk(&it, &says("plain", "", ""), at);
    it.is_worth(plain.id, true, true).unwrap();
    for n in 10..20 {
        let one = comes(&mut it, &from("Tool", &n.to_string(), NOW + n * HOUR), Some((DoTalk::Done, MINUTE))).0;
        assert!(one.worth, "{n}: the person said so");
    }
}

#[test]
fn who_is_answered_opened_at_once_or_given_to_an_agent_three_times_is_important() {
    for way in ["answers", "opens", "gives"] {
        let (_folder, mut it) = brain();
        let one = |n: i64| Came { aside: true, ..from("Cleo", &n.to_string(), NOW + n * DAY) };
        for n in 0..3 {
            let came = one(n);
            let does = (way == "opens").then_some((DoTalk::Seen, 10 * MINUTE));
            let (talk, _) = comes(&mut it, &came, does);
            assert!(!talk.worth, "{way} {n}: it lies among the lists");
            match way {
                "answers" => _ = it.put("mail", &[answer(&came, came.at + HOUR)], None, came.at + HOUR).unwrap(),
                "gives" => it.given(talk.id, came.at + HOUR).unwrap(),
                _ => {}
            }
        }
        let (next, _) = comes(&mut it, &one(3), None);
        let why = if way == "answers" { "You answered Cleo" } else { "You often open what Cleo sends at once" };
        assert_eq!((next.worth, &*next.why), (true, why), "{way}");
    }
}

#[test]
fn a_letter_of_what_one_works_on_is_important_and_says_which_session() {
    let (_folder, mut it) = brain();
    it.projects([("7".to_owned(), "Harbour".to_owned())].into_iter());
    let session = |ext: &str, title: &str, space: &str, ago: i64| Came {
        title: title.into(),
        space: Some(space.into()),
        seen: true,
        ..from("Agent", ext, NOW - ago)
    };
    let all = [
        session("s1", "Checkout", "1", DAY),
        session("s2", "Look at SHOP-41 again", "1", DAY),
        session("s3", "Fix the slow page", "7", DAY),
        session("s4", "Orchard", "1", 20 * DAY),
    ];
    it.put("agents", &all, None, NOW).unwrap();
    // This mailbox says what is important, and says it of none of these.
    let of = |ext: &str, title: &str| Came { title: title.into(), important: Some(false), ..from("Dan", ext, NOW) };
    for (n, (title, why)) in [
        ("Re: The checkout, once more", "It names what the session Checkout is about"),
        ("SHOP-41 is open again", "It names what the session Look at SHOP-41 again is about"),
        ("Plans of the harbour", "It names what the session Fix the slow page is about"),
        ("Checkouts in the hotel", ""),
        ("A slow page", ""),
        ("The orchard", ""),
    ]
    .into_iter()
    .enumerate()
    {
        let one = comes(&mut it, &of(&n.to_string(), title), None).0;
        assert_eq!((one.worth, &*one.why), (!why.is_empty(), why), "{title}");
    }
    let machine = |ext: &str, title: &str| Came { auto: true, ..of(ext, title) };
    assert!(!comes(&mut it, &machine("m1", "Checkout is down"), None).0.worth);
    assert!(comes(&mut it, &machine("m2", "SHOP-41 was closed"), None).0.worth);
}

/// A session is often called after the agent that it is about. A letter of that agent is no letter of that work.
#[test]
fn the_name_of_an_agent_is_nothing_that_one_works_on() {
    let (_folder, mut it) = brain();
    let all = [("claude", "Claude Code"), ("codex", "Codex"), ("antigravity", "Antigravity"), ("grok", "Grok Build")];
    it.agents(all.into_iter().map(|(name, label)| (name.to_owned(), label.to_owned())));
    let session = |ext: &str, title: &str| Came { title: title.into(), seen: true, ..from("Agent", ext, NOW - DAY) };
    let titles =
        ["Compare Codex with Antigravity", "Grok Build", "Claude Code", "Ask Claude about it", "Ask Marlow about it"];
    for (n, title) in titles.iter().enumerate() {
        it.put("agents", &[session(&format!("s{n}"), title)], None, NOW).unwrap();
    }
    for (n, (title, worth)) in [
        ("What is new in Codex", false),
        ("Antigravity has a new version", false),
        ("Grok Build has a new version", false),
        ("Your week with Claude Code", false),
        ("Lunch with Marlow", true),
    ]
    .into_iter()
    .enumerate()
    {
        let one = Came { title: title.into(), important: Some(false), ..from("Dan", &n.to_string(), NOW) };
        assert_eq!(comes(&mut it, &one, None).0.worth, worth, "{title}");
    }
}

#[test]
fn whoever_writes_in_a_conversation_of_the_person_is_important() {
    let (_folder, mut it) = brain();
    let first = from("Cleo", "a", NOW);
    it.put("mail", &[first.clone(), answer(&first, NOW + HOUR)], None, NOW + HOUR).unwrap();
    let other = Came { talk: "a".into(), aside: true, ..from("Dan", "b", NOW + 2 * HOUR) };
    it.put("mail", &[other], None, NOW + 2 * HOUR).unwrap();
    let one = talk(&it, &first, NOW + 2 * HOUR);
    assert_eq!((one.worth, &*one.why), (true, "You wrote in this conversation"));
}

/// Five of them are cleared unread, an hour apart.
fn clears_five(it: &mut Brain, who: &str, from_hour: i64) -> Vec<i64> {
    let one = |n: i64| from(who, &format!("{who}{}", from_hour + n), NOW + (from_hour + n) * HOUR);
    (0..5).map(|n| comes(it, &one(n), Some((DoTalk::Done, MINUTE))).1).collect()
}

#[test]
fn undo_puts_a_letter_where_the_mailbox_had_it() {
    // An advert that is important for a while, and an important list that is not.
    let advert = Came { aside: true, ..Came::default() };
    let list = Came { bulk: true, important: Some(true), ..Came::default() };
    for (kind, does, why) in [
        (advert, (DoTalk::Seen, MINUTE), "Your mailbox has it among adverts, networks and lists"),
        (list, (DoTalk::Done, MINUTE), "Your mailbox calls it important"),
    ] {
        let (_folder, mut it) = brain();
        let of = |n: i64| {
            let one = from("Orchard", &n.to_string(), NOW + n * HOUR);
            Came {
                ext: one.ext,
                talk: one.talk,
                title: one.title,
                handle: one.handle,
                name: one.name,
                at: one.at,
                text: one.text,
                ..kind.clone()
            }
        };
        for n in 0..3 {
            comes(&mut it, &of(n), Some(does.clone()));
        }
        let was = kind.important == Some(true);
        assert_eq!(comes(&mut it, &of(3), None).0.worth, !was, "it was learned");
        let person = stream(&it, NOW + 2 * HOUR + 2 * MINUTE).habits.remove(0).person;
        it.unlearns(person).unwrap();
        let one = talk(&it, &of(3), NOW + 4 * HOUR);
        assert_eq!((one.worth, &*one.why), (was, why));
    }
}

#[test]
fn each_that_was_learned_is_said_and_any_of_the_five_can_be_taken_back() {
    let (_folder, mut it) = brain();
    let at = NOW + 6 * HOUR;
    for who in ["Shoe fair", "Till news"] {
        let all: Vec<_> = (0..5).map(|n| from(who, &format!("{who}{n}"), at)).collect();
        it.put("mail", &all, None, at).unwrap();
        let ids: Vec<_> = all.iter().map(|one| talk(&it, one, at).id).collect();
        it.does(&ids, &DoTalk::Done, "you", at + MINUTE).unwrap();
    }
    let said: Vec<_> = stream(&it, at + 2 * MINUTE).habits.into_iter().map(|it| it.who).collect();
    assert_eq!(said, ["Shoe fair", "Till news"]);

    // The fourth of five, after the fifth.
    let (_folder, mut it) = brain();
    let batches = clears_five(&mut it, "Bo", 0);
    assert!(!comes(&mut it, &from("Bo", "next", at), None).0.worth);
    it.undo(batches[3], None).unwrap();
    assert!(talk(&it, &from("Bo", "next", at), at).worth, "four are left");
    assert!(comes(&mut it, &from("Bo", "after", at + HOUR), None).0.worth);
}

/// Six were cleared, and five are enough. What was learned stays as it was, with what came since, and is said once.
#[test]
fn what_is_left_of_six_is_enough_and_of_five_it_is_not() {
    let (_folder, mut it) = brain();
    let mut batches = clears_five(&mut it, "Bo", 0);
    let six = from("Bo", "Bo5", NOW + 5 * HOUR);
    batches.push(comes(&mut it, &six, Some((DoTalk::Done, MINUTE))).1);
    let at = NOW + 6 * HOUR;
    let next = from("Bo", "next", at);
    assert!(!comes(&mut it, &next, None).0.worth);
    let said = |it: &Brain| stream(it, NOW + 4 * HOUR + 2 * MINUTE).habits;
    let was = said(&it);
    it.undo(batches[2], None).unwrap();
    let one = talk(&it, &next, at);
    assert_eq!((one.worth, &*one.why), (false, "You cleared five of theirs unread"));
    assert_eq!((was.len(), said(&it)), (1, was));
    assert!(stream(&it, at).habits.is_empty(), "it is no news");
    // The sixth took the place of the third. Without it four are left.
    it.undo(batches[5], None).unwrap();
    assert!(talk(&it, &next, at).worth);

    // One that was opened since ends the row, and what was learned before that stays when a later press is taken back.
    let (_folder, mut it) = brain();
    clears_five(&mut it, "Bo", 0);
    comes(&mut it, &from("Bo", "opened", at), Some((DoTalk::Seen, 2 * HOUR)));
    let (_, last) = comes(&mut it, &from("Bo", "last", at + 3 * HOUR), Some((DoTalk::Done, MINUTE)));
    it.undo(last, None).unwrap();
    assert!(!comes(&mut it, &from("Bo", "after", at + 4 * HOUR), None).0.worth);
}

#[test]
fn whoever_is_written_to_after_that_is_heard_again() {
    let (_folder, mut it) = brain();
    clears_five(&mut it, "Bo", 0);
    let last = from("Bo", "Bo4", NOW + 4 * HOUR);
    it.put("mail", &[answer(&last, NOW + 5 * HOUR)], None, NOW + 5 * HOUR).unwrap();
    let one = comes(&mut it, &from("Bo", "next", NOW + 6 * HOUR), None).0;
    assert_eq!((one.worth, &*one.why), (true, "You have written to them"));
}

#[test]
fn what_was_learned_goes_with_its_mailbox_and_along_with_its_person() {
    let (_folder, mut it) = brain();
    clears_five(&mut it, "Bo", 0);
    it.drop_feed("mail").unwrap();
    it.feed("mail", Kind::Mail, "Mail", "").unwrap();
    for who in ["Cleo", "Dan", "Ada"] {
        assert!(comes(&mut it, &from(who, who, NOW + 9 * HOUR), None).0.worth, "{who} is somebody new");
    }

    // An older address of the same name. The person had said no to what was learned of the newer one.
    let (_folder, mut it) = brain();
    comes(&mut it, &Came { handle: "bo@old.example".into(), ..from("Bo Ek", "old", NOW - HOUR) }, None);
    clears_five(&mut it, "Bo Ek", 0);
    let person = stream(&it, NOW + 4 * HOUR + 2 * MINUTE).habits.remove(0).person;
    it.unlearns(person).unwrap();
    it.dream(&[], NOW + 5 * HOUR).unwrap();
    clears_five(&mut it, "Bo Ek", 10);
    let later = NOW + 15 * HOUR;
    assert!(stream(&it, later).habits.is_empty() && comes(&mut it, &from("Bo Ek", "next", later), None).0.worth);
}

/// Who writes to somebody, how often in ten days, and what they do with it.
struct Sender {
    who: &'static str,
    often: i64,
    bulk: bool,
    aside: bool,
    answers: bool,
}

const fn person(who: &'static str, often: i64) -> Sender {
    Sender { who, often, bulk: false, aside: false, answers: true }
}
const fn noise(who: &'static str, often: i64) -> Sender {
    Sender { who, often, bulk: false, aside: false, answers: false }
}

/// The same as before anything was learned.
fn before(came: &Came, wrote: bool) -> bool {
    !came.aside && !came.bulk && (wrote || !came.auto)
}

/// `NOVA_PICTURES=<folder>`: the numbers go there.
/// Sixty days of three people. What they answer stood under Important more often than before, and less of what they only clear.
#[test]
fn over_sixty_days_more_of_what_is_answered_is_important_and_no_question_is_moved() {
    let shop = [
        Sender { aside: true, ..person("Paper mill", 4) },
        person("Bo Ek", 5),
        noise("Till news", 6),
        noise("Shoe fair", 5),
        noise("Bank notes", 3),
    ];
    let developer = [
        Sender { bulk: true, ..person("Build list", 8) },
        person("Cleo Marsh", 6),
        noise("Cloud status", 12),
        noise("Meetup", 3),
        noise("Offers", 7),
    ];
    let adverts = [
        person("Dan Oduya", 3),
        Sender { aside: true, ..person("Choir", 3) },
        noise("Sale one", 190),
        noise("Sale two", 190),
        noise("Sale three", 190),
    ];
    let mut numbers = String::new();
    for (name, all) in [("a shop", &shop), ("a developer", &developer), ("400 adverts a week", &adverts)] {
        let (_folder, mut it) = brain();
        let (mut answered, mut was, mut is) = (0, 0, 0);
        let (mut cleared, mut loud, mut quiet, mut asked) = (0, 0, 0, 0);
        for sender in all.iter() {
            let mut wrote = false;
            for n in 0..sender.often * 6 {
                let at = NOW + n * 10 * DAY / sender.often;
                // Now and then also one of those who are only cleared asks something.
                let asks = n % 9 == 8;
                let text = if asks { "We are nearly there. Can you come on Monday?" } else { "It is out now." };
                let came = Came {
                    text: text.into(),
                    bulk: sender.bulk,
                    aside: sender.aside,
                    ..from(sender.who, &format!("{}{n}", sender.who), at)
                };
                it.put("mail", std::slice::from_ref(&came), None, at).unwrap();
                let one = talk(&it, &came, at);
                let old = before(&came, wrote);
                if asks && old {
                    asked += 1;
                    assert!(one.worth, "{name}: {} asked", sender.who);
                }
                if sender.answers {
                    (answered, was, is) = (answered + 1, was + i32::from(old), is + i32::from(one.worth));
                    it.put("mail", &[answer(&came, at + HOUR)], None, at + HOUR).unwrap();
                    wrote = true;
                } else {
                    (cleared, loud, quiet) = (cleared + 1, loud + i32::from(old), quiet + i32::from(one.worth));
                }
                it.does(&[one.id], &DoTalk::Done, "you", at + 2 * HOUR).unwrap();
            }
        }
        numbers += &format!(
            "{name}: of {answered} answered, important {was} before and {is} now; of {cleared} only cleared, {loud} before and \
             {quiet} now; {asked} asked and none was moved\n"
        );
        assert!(is > was && is * 10 >= answered * 7, "{name}: {is} of {answered}, before {was}");
        assert!(quiet * 2 < loud, "{name}: {quiet} of {cleared}, before {loud}");
        assert!(asked > 0, "{name}");
    }
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        std::fs::write(std::path::Path::new(&folder).join("sixty-days.txt"), numbers).unwrap();
    }
}
