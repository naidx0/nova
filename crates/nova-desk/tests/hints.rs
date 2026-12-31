//! What the box offers while a person writes, and what Tab makes of it.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::*;
use nova_model::*;
use world::*;

/// The text after Tab at its end, when something was offered there.
fn tab(near: &Near, text: &str) -> Option<String> {
    let it = near.hint(text, text.len())?;
    let mut text = text.to_string();
    text.replace_range(it.over.clone(), &it.puts(&text));
    Some(text)
}

fn alone(text: &str) -> Option<String> {
    tab(&Near::default(), text)
}

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
    talk: ThingId,
}

impl World {
    fn new(files: &[&str]) -> Self {
        let mut c = Engine::new("PC", 7);
        (c.calm, c.part) = (true, 1000);
        c.names = files.iter().map(ToString::to_string).collect();
        let space = c.space("Shop");
        let talk = c.thread(space, "Open on Sundays");
        let mut it = Self { app: App::new(1, 1), all: vec![c], rng: Rng(1), talk };
        it.app.desk.go(View::Thing(talk));
        it.rest();
        it
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    fn says(&mut self, text: &str) {
        self.all[0].add(self.talk, Body::Words { text: text.into(), done: true });
        self.ends(Why::Done);
    }

    fn ends(&mut self, why: Why) {
        self.all[0].add(self.talk, Body::Ended(Ended { why, took: 10, ..Ended::default() }));
        self.rest();
    }

    fn near(&mut self) -> Near {
        let mut near = Near::default();
        near.read(&self.app.desk, self.talk);
        near
    }
}

#[test]
fn the_rest_of_a_word_comes_from_what_stands_before_it() {
    assert_eq!(alone("thank you very mu").unwrap(), "thank you very much ");
    assert_eq!(alone("Please chan").unwrap(), "Please change ");
    assert_eq!(alone("what is the differ").unwrap(), "what is the difference ");
    assert_eq!(alone("see you on mond").unwrap(), "see you on Monday ");
    assert_eq!(alone("THE DIFFER").unwrap(), "THE DIFFERENCE ");
}

#[test]
fn what_is_offered_stays_while_one_types_through_it() {
    let near = Near::default();
    for (text, word) in [("what is the difference", "difference"), ("I would like more information", "information")] {
        let start = text.len() - word.len();
        let mut seen: Option<String> = None;
        for end in start + 2..text.len() - 1 {
            let now = near.hint(&text[..end], end).filter(|it| it.rest.is_some()).map(|it| it.word);
            if let Some(was) = &seen {
                assert!(
                    !word.starts_with(was.as_str()) || now.as_ref() == Some(was),
                    "{:?} after {was}: {now:?}",
                    &text[..end]
                );
            }
            seen = now;
        }
        assert_eq!(seen.unwrap(), word);
    }
}

#[test]
fn nothing_is_offered_where_it_would_be_in_the_way() {
    for quiet in [
        // The last two could go on in many ways, and a wrong word costs a look.
        "",
        "a",
        "I ",
        "the",
        "we saw a co",
        "they are pr",
        "it is done.",
        "/hel",
        "```\nlet differ",
        "use `differ",
        "ich habe gestern die ganze zeit mit dem differ",
        "https://example.com/differ",
    ] {
        assert_eq!(alone(quiet), None, "{quiet:?}");
    }
    let text = "what is the differ of these";
    assert_eq!(Near::default().hint(text, 18), None, "words follow");
    assert!(Near::default().hint("what is the differ\nof these", 18).is_some(), "the next line is not in the way");
}

#[test]
fn a_slip_is_put_right_once_the_word_has_ended() {
    for (wrong, right) in [
        ("fix teh ", "fix the "),
        ("I recieve ", "I receive "),
        ("I recieve", "I receive "),
        ("do it becuase ", "do it because "),
        ("a seperate file, definately ", "a seperate file, definitely "),
        ("Thier ", "Their "),
        ("it dosn't work, wich ", "it dosn't work, which "),
        ("this dont.", "this don't."),
        ("the enviroment ", "the environment "),
    ] {
        assert_eq!(alone(wrong).as_deref(), Some(right), "{wrong:?}");
    }
}

/// The text after the space at its end, when that put its last word right.
fn mended(text: &str) -> Option<String> {
    let it = Near::default().mends(text, text.len())?;
    Some(format!("{}{}{}", &text[..it.over.start], it.word, &text[it.over.end..]))
}

#[test]
fn a_clear_slip_is_put_right_by_itself_and_an_unclear_one_is_not() {
    for (wrong, right) in [
        ("fix teh ", "fix the "),
        ("I recieve, ", "I receive, "),
        ("do it becuase ", "do it because "),
        ("Thier ", "Their "),
        ("this dont ", "this don't "),
        ("send it to this adress. ", "send it to this address. "),
    ] {
        assert_eq!(mended(wrong).as_deref(), Some(right), "{wrong:?}");
    }
    for left in [
        // The word goes on, or it is a name, a path, code or another language.
        "fix teh",
        "look at src/teh ",
        "run `teh ",
        "/teh ",
        "ask Teh ",
        "ich habe gestern die ganze zeit teh ",
        // Two words are as near.
        "ask wether ",
        // As right as another way to write it.
        "the owner's ",
        "the owners' ",
        "he lets ",
        "it is centred ",
        "the serde ",
    ] {
        assert_eq!(mended(left), None, "{left:?}");
    }
}

/// `NOVA_TEXTS` names files that are written right, with a semicolon between them. Every word is written as it stands, and
/// once with each kind of slip.
#[test]
fn a_word_of_british_english_is_right() {
    let all = "centre centred centring centres metres theatre fibres calibre colour colours coloured colouring favourite behaviour \
        behaviours honour neighbours labour flavour armour rumours humour labelled labelling travelled travelling cancelled \
        cancelling modelled modelling signalled levelled traveller counsellor organise organised organising organisation recognise \
        recognised optimise optimised optimising optimisation realise realised initialise initialised normalise serialise \
        serialised customise customised prioritise summarise summarised analyse analysed catalogue dialogue defence offence \
        licence licences practise judgement acknowledgement fulfil fulfils enrol skilful instalment jewellery ageing cheque \
        programme programmes grey greyed learnt spelt burnt dreamt whilst amongst towards artefact artefacts sceptical";
    let wrong: Vec<_> = all.split_whitespace().filter_map(|word| mended(&format!("this is {word} "))).collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
#[ignore = "a measurement"]
fn how_often_a_slip_is_put_right_and_a_right_word_is_not_left_alone() {
    let near = Near::default();
    let (mut words, mut wrong, mut luck) = (0, vec![], 7usize);
    let mut slips = [("swapped", 0, 0, 0), ("left out", 0, 0, 0), ("twice", 0, 0, 0), ("another", 0, 0, 0)];
    for file in std::env::var("NOVA_TEXTS").expect("some files").split(';') {
        for line in std::fs::read_to_string(file).unwrap().lines() {
            for (end, _) in line.match_indices(' ') {
                words += 1;
                wrong.extend(near.mends(line, end + 1).map(|it| (line[it.over.clone()].to_owned(), it.word)));
                let from = line[..end].rfind(' ').map_or(0, |at| at + 1);
                let word = &line[from..end];
                if word.len() < 5 || !word.bytes().all(|b| b.is_ascii_lowercase()) {
                    continue;
                }
                luck = luck.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7FFF_FFFF;
                let at = 1 + (luck >> 8) % (word.len() - 2);
                let old = word.as_bytes();
                for (kind, slip) in slips.iter_mut().enumerate() {
                    let mut new = old.to_vec();
                    match kind {
                        0 => new.swap(at, at + 1),
                        1 => _ = new.remove(at),
                        2 => new.insert(at, old[at]),
                        _ => new[at] = b'a' + (luck >> 4) as u8 % 26,
                    }
                    if new == old {
                        continue;
                    }
                    let text = format!("{}{} ", &line[..from], String::from_utf8(new).unwrap());
                    slip.1 += 1;
                    match near.mends(&text, text.len()) {
                        Some(it) if it.word == word => slip.2 += 1,
                        Some(_) => slip.3 += 1,
                        None => {}
                    }
                }
            }
        }
    }
    println!("{words} words that were right, {} of them changed: {wrong:?}", wrong.len());
    for (kind, all, right, other) in slips {
        println!("{kind}: {all}, put right {right}, made another word of {other}");
    }
}

#[test]
fn what_is_no_slip_is_left_alone() {
    let real = "The causal parser is idempotent and serde rebases a mutex, then the daemon forks GitHub PRs via gRPC. \
                Ask Kaspar about foo_bar, src/mian.rs or v2. We ought to grep stdout, chmod it and curl localhost. ";
    let near = Near::default();
    for (end, _) in real.match_indices(' ') {
        let it = near.hint(&real[..=end], end + 1);
        assert_eq!(it, None, "{:?}", &real[..=end]);
    }
    assert_eq!(alone("und dann habe ich nicht gewust "), None, "another language");
}

#[test]
fn words_of_the_talk_come_before_those_of_the_list() {
    let mut w = World::new(&[]);
    assert_ne!(tab(&w.near(), "then the sten").as_deref(), Some("then the StencilKit "));
    w.says("The StencilKit reconciler draws it, and `nova_desk::hints` decides. The StencilKit is pinned.");
    let near = w.near();
    assert_eq!(tab(&near, "then the sten").unwrap(), "then the StencilKit ");
    assert_eq!(tab(&near, "ask the reconc").unwrap(), "ask the reconciler ");
    assert_eq!(tab(&near, "look at `nova_d").unwrap(), "look at `nova_desk::hints ");
    assert_eq!(tab(&near, "the reconcielr "), None, "one that was said once is no authority");
}

/// What was said in this talk before goes on behind the same words, and stays while one types through it.
#[test]
fn words_that_were_said_before_go_on_as_they_did() {
    let mut w = World::new(&[]);
    assert_eq!(tab(&w.near(), "then turn the button off"), None);
    w.says("I would turn the button off while it waits. The bank answers later, `turn the button` red.");
    let near = w.near();
    let whole = "then turn the button off while it waits ";
    let rest = |text: &str| near.hint(text, text.len()).and_then(|it| it.rest);
    for at in ["then turn the button off".len(), "then turn the button off ".len(), whole.len() - 9, whole.len() - 4] {
        assert_eq!(tab(&near, &whole[..at]).as_deref(), Some(whole), "after {}", &whole[..at]);
    }
    assert_eq!(rest("then turn the button off").unwrap(), " while it waits");
    assert_eq!(rest("then turn the button off wh").unwrap(), "ile it waits");
    assert_eq!(rest("it waits"), None, "not beyond the end of a sentence");
    assert_ne!(rest("the off").as_deref(), Some(" while it waits"), "one word is not enough");
    assert_eq!(rest("turn the button off, "), None, "another sentence");
}

/// The steps the agent wrote down for itself are words of the talk too.
#[test]
fn the_steps_of_its_list_go_on_as_well() {
    let mut w = World::new(&[]);
    let step = |text: &str| Step { text: text.into(), state: StepState::Todo, at: None };
    let steps = vec![step("See it on the page"), step("Turn the button off while it waits")];
    w.all[0].add(w.talk, Body::Plan(Plan { phases: vec![Phase { name: String::new(), steps }] }));
    w.rest();
    assert_eq!(tab(&w.near(), "then turn the button off").unwrap(), "then turn the button off while it waits ");
}

/// Two ways it went on say nothing, and what could be a key is never shown.
#[test]
fn what_went_on_in_many_ways_or_could_be_a_key_is_not_offered() {
    let mut w = World::new(&[]);
    w.says("Then send the letter today.");
    w.says("Then send the letter tomorrow.");
    w.says("Then send the letter back.");
    w.says("Set the shop key sk-9f8a7b6c5d4e3f2a now.");
    let near = w.near();
    assert_eq!(near.hint("so send the letter", 18), None);
    assert_eq!(near.hint("set the shop key", 16), None);
}

#[test]
fn files_of_the_project_are_finished_and_asked_for_when_one_begins_to_write() {
    let mut w = World::new(&["window/src/talk/compose.rs", "docs/plans/talk-next.md"]);
    assert_ne!(tab(&w.near(), "open compos").as_deref(), Some("open compose.rs "));
    w.app.desk.typed(w.talk, "o");
    w.rest();
    let near = w.near();
    assert_eq!(tab(&near, "open compos").unwrap(), "open compose.rs ");
    assert_eq!(tab(&near, "see talk-n").unwrap(), "see talk-next.md ");
    assert_eq!(tab(&near, "see docs/pl").unwrap(), "see docs/plans/talk-next.md ");
}

#[test]
fn a_late_list_of_files_stays_with_the_project_it_was_asked_for() {
    let mut w = World::new(&["notes/zinnias.md"]);
    let garden = w.all[0].space("Garden");
    let roses = w.all[0].thread(garden, "Water the roses");
    w.rest();
    w.app.desk.typed(roses, "o");
    w.rest();
    // The talk moves there while the list of its old project is on the way.
    w.all[0].names = vec!["notes/quarks.md".into()];
    w.app.desk.typed(w.talk, "o");
    w.app.desk.move_to(w.talk, garden);
    w.rest();
    let near = w.near();
    assert_eq!(tab(&near, "see zinni").as_deref(), Some("see zinnias.md "));
    assert_ne!(tab(&near, "see quark").as_deref(), Some("see quarks.md "));
}

#[test]
fn what_an_answer_offers_is_what_one_could_say_next() {
    let mut w = World::new(&[]);
    for (answer, next) in [
        ("All green.\n\nWant me to run the tests?", Some("Yes, run the tests")),
        ("Done. Should I also update your docs?", Some("Yes, update my docs")),
        ("It works.\n\nIf you want, I can add a dark mode.", Some("Yes, add a dark mode")),
        ("Would you like me to write `main.rs` anew?", Some("Yes, write `main.rs` anew")),
        ("Should I use Postgres or SQLite?", None),
        ("Which colour do you want?", None),
        ("Want me to go on?\n\nI did it already.", None),
        ("It is done.", None),
        ("Shall I push it??", Some("Yes, push it")),
    ] {
        w.says(answer);
        assert_eq!(w.app.desk.next(w.talk).map(|it| it.1).as_deref(), next, "{answer:?}");
    }
}

/// What Claude Code thinks of comes a moment after the end. Yes to an offer was there before, and stays.
#[test]
fn what_its_program_thinks_of_is_offered_when_the_answer_offers_nothing() {
    let mut w = World::new(&[]);
    let mut after = |answer: &str| {
        w.all[0].add(w.talk, Body::Words { text: answer.into(), done: true });
        w.all[0].add(
            w.talk,
            Body::Ended(Ended { why: Why::Done, offers: Some("run the test".into()), ..Ended::default() }),
        );
        w.rest();
        w.app.desk.next(w.talk).map(|it| it.1)
    };
    assert_eq!(after("It is done.").as_deref(), Some("run the test"));
    assert_eq!(after("Done. Should I also update your docs?").as_deref(), Some("Yes, update my docs"));
    w.says("It is done, too.");
    assert_eq!(w.app.desk.next(w.talk), None, "that was for the answer before");
}

#[test]
fn it_is_silent_while_something_is_typed_or_was_stopped_or_is_switched_off() {
    let mut w = World::new(&[]);
    w.says("Want me to run the tests?");
    assert!(w.app.desk.next(w.talk).is_some());
    w.app.desk.typed(w.talk, "no");
    assert_eq!(w.app.desk.next(w.talk), None, "something is typed");
    w.app.desk.typed(w.talk, "");
    w.app.desk.help_or_not(Help::Next);
    assert_eq!(w.app.desk.next(w.talk), None, "it is off");
    assert!(w.app.desk.helps(Help::Words), "the other is not");
    w.rest();
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert!(!w.app.desk.helps(Help::Next), "and stays off");
    w.app.desk.help_or_not(Help::Next);
    w.app.desk.go(View::Thing(w.talk));
    w.rest();
    assert!(w.app.desk.next(w.talk).is_some());
    w.ends(Why::Stopped);
    assert_eq!(w.app.desk.next(w.talk), None, "it was stopped");
}

/// `cargo test -p nova-desk --release --test hints -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn how_long_a_key_takes() {
    let files: Vec<String> = (0..5_000).map(|n| format!("crates/part-{}/src/file_{n}.rs", n % 40)).collect();
    let mut w = World::new(&files.iter().map(|it| &**it).collect::<Vec<_>>());
    w.says(&"Words of a talk with some_names in it and a long tail of others. ".repeat(4_000));
    w.app.desk.typed(w.talk, "o");
    w.rest();
    let begun = std::time::Instant::now();
    let mut near = w.near();
    eprintln!("the first key, the list and the talk read: {:?}", begun.elapsed());
    let line =
        "please chek the difference between these two crates and tell me wich one is definately smaller becuase ";
    let text = line.repeat(100);
    let mut all = vec![];
    for end in text.len() - 2 * line.len()..text.len() {
        let begun = std::time::Instant::now();
        near.read(&w.app.desk, w.talk);
        std::hint::black_box(near.hint(&text[..end], end));
        all.push(begun.elapsed());
    }
    all.sort();
    eprintln!(
        "a key with 10 KB in the box: half {:?}, most {:?}, worst {:?}",
        all[all.len() / 2],
        all[all.len() * 95 / 100],
        all[all.len() - 1]
    );
}

/// Also when many words of one message were passed over: that is one message.
#[test]
fn words_that_nobody_takes_rest_until_the_next_day() {
    let mut w = World::new(&[]);
    let mut message = |seen: bool, taken: bool| {
        w.app.desk.typed(w.talk, "what is the difference");
        assert!(!w.app.desk.word_seen(w.talk), "it is another message");
        if seen {
            (0..12).for_each(|_| w.app.desk.word_was(w.talk, false));
        }
        if taken {
            w.app.desk.word_was(w.talk, true);
            w.app.desk.word_was(w.talk, false);
        }
        w.app.desk.send(w.talk, None);
        w.rest();
        w.app.desk.offers_words()
    };
    for n in 0..30 {
        assert!(message(false, false), "{n}: nothing was offered");
    }
    for _ in 0..9 {
        assert!(message(true, false));
    }
    assert!(message(true, true), "one was taken");
    for n in 0..9 {
        assert!(message(true, false), "{n}, and it counts anew");
    }
    assert!(!message(true, false), "ten in a row");
    assert!(w.app.desk.helps(Help::Words), "the switch of the person stands as it was");
    w.app.now += 24 * 3_600_000;
    w.rest();
    assert!(w.app.desk.offers_words(), "the next day");
}

/// A guess is seldom typed letter for letter, so one that was passed over says little. Ten in a row do.
#[test]
fn guesses_that_nobody_takes_rest_until_the_next_day() {
    let mut w = World::new(&[]);
    let mut turn = |says: &str| {
        w.app.desk.typed(w.talk, says);
        w.app.desk.send(w.talk, None);
        w.rest();
        w.all[0].add(w.talk, Body::Words { text: "It is done.".into(), done: true });
        let offers = Some("run the test".into());
        w.all[0].add(w.talk, Body::Ended(Ended { why: Why::Done, offers, ..Ended::default() }));
        w.rest();
        w.app.desk.next(w.talk).map(|it| it.1)
    };
    let guess = Some("run the test".to_owned());
    assert_eq!(turn("begin"), guess, "the first is shown at once");
    for n in 0..9 {
        assert_eq!(turn("something else"), guess, "{n}");
    }
    assert_eq!(turn("run the test and tell me"), guess, "it was taken, and written on");
    for n in 0..9 {
        assert_eq!(turn("something else"), guess, "{n}, and it counts anew");
    }
    assert_eq!(turn("something else"), None, "ten in a row");
    assert_eq!(turn("something else"), None);
    w.app.now += 24 * 3_600_000;
    w.rest();
    assert_eq!(w.app.desk.next(w.talk).map(|it| it.1), guess, "the next day");
}
