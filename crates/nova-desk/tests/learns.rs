//! What the box learns from the person, and what it never does.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::*;
use nova_model::*;
use world::*;

const DAY: Ms = 24 * 3_600_000;

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
}

impl World {
    fn new() -> Self {
        Self::with(&["PC"])
    }

    fn with(computers: &[&str]) -> Self {
        let engine = |(name, seed): (&&str, u64)| {
            let mut c = Engine::new(name, seed);
            (c.calm, c.part) = (true, 1000);
            c
        };
        let all: Vec<_> = computers.iter().zip(7..).map(engine).collect();
        let mut it = Self { app: App::new(all.len(), 1), all, rng: Rng(1) };
        it.rest();
        it
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    fn talk(&mut self, space: WorkspaceId) -> ThingId {
        let talk = self.all[0].thread(space, "A talk");
        self.rest();
        self.app.desk.go(View::Thing(talk));
        self.rest();
        talk
    }

    fn says(&mut self, talk: ThingId, text: &str) {
        self.app.desk.typed_by_hand(talk, text);
        self.app.desk.send(talk, None);
        self.rest();
    }

    /// A turn that ran the tests, or only answered.
    fn ends(&mut self, talk: ThingId, tests: bool, answer: &str, why: Why) {
        if tests {
            let call = Call { tool: Tool::Run, target: "npm test".into(), state: CallState::Done, ..Call::default() };
            self.all[0].add(talk, Body::Call(call));
        }
        if !answer.is_empty() {
            self.all[0].add(talk, Body::Words { text: answer.into(), done: true });
        }
        self.all[0].add(talk, Body::Ended(Ended { why, took: 10, ..Ended::default() }));
        self.app.now += 60_000;
        self.rest();
    }

    /// In so many talks they say this once the tests are through.
    fn often(&mut self, space: WorkspaceId, times: usize, says: &str) {
        for _ in 0..times {
            let talk = self.tested(space);
            self.says(talk, says);
            self.ends(talk, false, "It is so.", Why::Done);
        }
    }

    fn tested(&mut self, space: WorkspaceId) -> ThingId {
        let talk = self.talk(space);
        self.says(talk, "run the tests");
        self.ends(talk, true, "All 48 pass.", Why::Done);
        talk
    }

    /// What is on the disk of it, with what is about to be.
    fn kept(&self) -> String {
        let soon = self.app.soon.get("habits").cloned().flatten();
        String::from_utf8(soon.or_else(|| self.app.disk.get("habits").cloned()).unwrap()).unwrap()
    }

    fn tab(&self, talk: ThingId, text: &str) -> Option<String> {
        let mut near = Near::default();
        near.read(&self.app.desk, talk);
        let it = near.hint(text, text.len())?;
        it.rest.map(|_| format!("{}{}", &text[..it.over.start], it.word))
    }
}

#[test]
fn what_others_wrote_and_what_could_be_a_key_is_not_learned() {
    let mut w = World::new();
    let shop = w.all[0].space("Shop");
    w.often(shop, 5, "the password is rosebud");
    w.often(shop, 5, "use k9f8a7b6c5d4e3f2 here");
    for _ in 0..5 {
        let talk = w.tested(shop);
        w.app.desk.typed(talk, "wibbly wobbly words");
        w.app.desk.send(talk, None);
        w.rest();
        w.ends(talk, false, "It is so.", Why::Done);
    }
    let talk = w.talk(shop);
    assert!(w.tab(talk, "wibb").is_none() && w.tab(talk, "the passw").is_none());
    let kept = w.kept();
    assert!(kept.contains("run the tests"), "the rest is learned: {kept}");
    for word in ["rosebud", "k9f8", "wibbly"] {
        assert!(!kept.contains(word), "{word}");
    }
}

/// Whatever puts words into the box, the hand of the person did not, and nothing of that message is learned.
#[test]
fn only_what_was_written_by_hand_is_learned() {
    let mut w = World::new();
    let shop = w.all[0].space("Shop");
    let talk = w.talk(shop);
    let mut learned = |does: &dyn Fn(&mut Desk)| {
        does(&mut w.app.desk);
        w.app.desk.send(talk, None);
        w.rest();
        let has = w.app.desk.has_habits();
        w.app.desk.forget_habits();
        has
    };
    assert!(learned(&|d| d.typed_by_hand(talk, "show me the page")));
    assert!(!learned(&|d| d.typed(talk, "show me the page")), "it came at once");
    assert!(!learned(&|d| {
        d.typed(talk, "wibbly wobbly words");
        d.typed_by_hand(talk, "wibbly wobbly word");
    }));
    assert!(!learned(&|d| {
        d.typed_by_hand(talk, "look at");
        d.typed(talk, "look at wibbly words");
        d.typed_by_hand(talk, "look at wibbly words ");
    }));
    assert!(
        learned(&|d| {
            d.typed(talk, "wibbly wobbly words");
            d.typed(talk, "");
            d.typed_by_hand(talk, "show me the page");
        }),
        "the box was empty since"
    );
    assert!(
        !learned(&|d| {
            d.typed_by_hand(talk, "show me the page");
            d.back_for(talk, &["Ada"], "wibbly wobbly words");
            let text = d.paper(talk).text.to_owned() + ".";
            d.typed_by_hand(talk, &text);
        }),
        "words that came back"
    );
}

/// Only in these words can the person mean another session without `@`, so what was pasted is never among them.
#[test]
fn a_message_says_which_of_its_words_came_by_hand() {
    let mut w = World::new();
    let shop = w.all[0].space("Shop");
    let talk = w.talk(shop);
    let mut own = |does: &dyn Fn(&mut Desk)| {
        does(&mut w.app.desk);
        let before = w.app.ups.len();
        w.app.desk.send(talk, None);
        w.rest();
        let said = w.app.ups[before..].iter().find_map(|up| match up {
            Up::Do(Do { act: Act::Say { text, by_hand, .. }, .. }) => {
                Some(by_hand.iter().map(|it| text[it.0..it.1].to_owned()).collect::<Vec<_>>())
            }
            _ => None,
        });
        said.expect("nothing was sent")
    };
    let letters = |d: &mut Desk, text: &str| {
        let was = d.paper(talk).text.to_owned();
        for (at, c) in text.char_indices() {
            d.typed_by_hand(talk, &format!("{was}{}", &text[..at + c.len_utf8()]));
        }
    };
    assert_eq!(own(&|d| letters(d, "ask the café 🍞 chat")), ["ask the café 🍞 chat"]);
    assert!(own(&|d| d.typed(talk, "ask that chat")).is_empty(), "it came at once");
    assert!(own(&|d| d.typed_by_hand(talk, "ask that chat")).is_empty(), "a guess that they took whole");
    // Before it, behind it and in the middle of it.
    assert_eq!(
        own(&|d| {
            letters(d, "look at ");
            d.typed(talk, "look at wibbly wobbly words");
            letters(d, " again");
            d.typed_by_hand(talk, "look at wibbly xwobbly words again");
            d.typed_by_hand(talk, "Look at wibbly xwobbly words again");
        }),
        ["Look at ", "x", " again"]
    );
    // What is pasted over what was written takes its place, and what is taken out again is gone.
    assert!(
        own(&|d| {
            letters(d, "ask that chat");
            d.typed(talk, "wibbly");
        })
        .is_empty()
    );
    assert_eq!(
        own(&|d| {
            letters(d, "ask it");
            d.typed(talk, "ask wibbly it");
            d.typed(talk, "ask it");
        }),
        ["ask it"]
    );
    // Words that come back into the box have been anywhere.
    assert_eq!(
        own(&|d| {
            letters(d, "show me");
            d.back_for(talk, &["Ada"], "wibbly wobbly words");
            letters(d, "!");
        }),
        ["!"]
    );
}

#[test]
fn nothing_that_was_pasted_and_taken_out_again_is_on_the_disk() {
    let mut w = World::new();
    let shop = w.all[0].space("Shop");
    let talk = w.talk(shop);
    w.app.desk.typed(talk, "wibblywobbly");
    w.app.desk.typed(talk, "");
    w.app.now += 60_000;
    w.rest();
    let all = w.app.disk.iter().map(|(name, bytes)| (name, Some(bytes)));
    let all: Vec<_> = all.chain(w.app.soon.iter().map(|(name, bytes)| (name, bytes.as_ref()))).collect();
    assert!(!all.is_empty());
    for (name, bytes) in all {
        assert!(!String::from_utf8_lossy(bytes.map_or(&[], |it| it)).contains("wibbly"), "{name}");
    }
}

#[test]
fn what_could_be_a_key_or_a_number_of_the_person_is_never_kept() {
    let mut w = World::new();
    let shop = w.all[0].space("Shop");
    let talk = w.talk(shop);
    let mut kept = |text: &str| {
        w.says(talk, text);
        let has = w.app.desk.has_habits();
        w.app.desk.forget_habits();
        has
    };
    for text in ["show me the page", "make the h1 smaller", "look at src/cart.ts again", "why is it 12 percent off?"] {
        assert!(kept(text), "{text}");
    }
    let made = format!("wJalrXUtnFE{}/K7MDENG/bPxRfiCY{}KEY", "MI", "EXAMPLE");
    let address = format!("postgres://bob:{}@localhost/db", "pw1234");
    let all = [
        &*made,
        "AbCd.EfGh1234567890",
        &*address,
        "hunter2",
        "Tr0ub4dor&3",
        "482913",
        "my pin is 4821",
        "4111 1111 1111 1111",
        "DE00 1234 5678 9012 3456 00",
        "abcdefghijklmnopqrstuvwx",
        "rosebud",
    ];
    for text in all {
        assert!(!kept(text), "{text}");
        assert!(!kept(&format!("please use {text} for it")) || text == "rosebud", "in a sentence: {text}");
    }
}

/// A password of plain words looks like any other sentence. Only what it is an answer to says what it is.
#[test]
fn no_answer_to_who_asks_for_a_password_is_learned() {
    let mut w = World::new();
    let shop = w.all[0].space("Shop");
    let mut learned = |answer: &str| {
        let talk = w.talk(shop);
        w.ends(talk, false, answer, Why::Done);
        w.says(talk, "correct horse battery staple");
        let has = w.app.desk.has_habits();
        w.app.desk.forget_habits();
        has
    };
    for answer in ["It is done.", "I changed the code. All green.", "Shall I go on?"] {
        assert!(learned(answer), "{answer}");
    }
    for answer in [
        "What is the password?",
        "I need the passphrase of your key to go on.",
        "Please enter the code from your phone",
        "The mail has a code in it. Which code is it?",
        "Your PIN:",
        "Wie lautet das Kennwort?",
        "Gib mir bitte den Schlüssel.",
    ] {
        assert!(!learned(answer), "{answer}");
    }
}

/// How often this stands in what went to the computers, as it is written on the line.
fn told(ups: &[Up], what: &str) -> usize {
    ups.iter().map(|up| serde_json::to_string(up).unwrap().to_lowercase().matches(what).count()).sum()
}

/// The settings say "Only on this computer".
#[test]
fn nothing_that_it_learned_goes_to_an_engine() {
    let mut w = World::with(&["PC", "Mac"]);
    let (shop, there) = (w.all[0].space("Shop"), w.all[1].space("There"));
    for _ in 0..3 {
        let talk = w.talk(shop);
        w.says(talk, "look at the wibbleton page");
        w.ends(talk, false, "It is so.", Why::Done);
    }
    assert!(w.kept().contains("wibbleton"), "it is learned");
    assert_eq!(told(&w.app.ups, "wibbleton"), 3, "the messages themselves went");
    w.app.ups.clear();

    // On both computers the word is offered, and nobody takes it.
    let far = w.all[1].thread(there, "Another talk");
    w.rest();
    for other in [w.talk(shop), far] {
        w.app.desk.go(View::Thing(other));
        w.rest();
        w.app.desk.typed_by_hand(other, "look at");
        assert_eq!(w.tab(other, "look at").as_deref(), Some("look at the wibbleton page"));
        w.app.desk.word_was(other, false);
        w.app.now += 60_000;
        w.rest();
        w.says(other, "show me the shop");
        w.ends(other, false, "Here it is.", Why::Done);
    }
    // An agent asks what stands in this window, and how it is set.
    let (id, place) = (uuid::Uuid::nil(), Some(tools::Place::Inbox));
    let show = tools::DoHere { id, deed: tools::Deed::Show, place, what: None, on: None, to: None };
    w.app.desk.hear(&road(0), Down::Here(show));
    w.app.desk.hear(&road(0), Down::SetHere(tools::SetHere { id, key: None, to: None }));
    w.rest();
    let answers = w.app.ups.iter().filter(|up| matches!(up, Up::Paged { .. })).count();
    assert_eq!(answers, 2, "it was answered");
    // The word is offered while the line breaks and as the window closes.
    w.app.desk.go(View::Thing(far));
    w.app.desk.typed_by_hand(far, "look at");
    w.rest();
    w.app.link_anew(&mut w.all, 1);
    w.rest();
    w.app.close_and_open(&mut w.all);
    w.rest();
    w.app.desk.learn_or_not();
    w.app.desk.learn_or_not();
    w.rest();
    assert!(w.kept().contains("wibbleton"), "it was there all the time");
    w.app.desk.forget_habits();
    w.rest();
    assert!(!w.kept().contains("wibbleton"));

    assert!(told(&w.app.ups, "show me the shop") >= 2, "what is sent is heard here");
    assert_eq!(told(&w.app.ups, "wibbleton"), 0);
    // One that has it in it would be seen.
    w.app.ups.push(Up::Get { id: 1, get: Get::Find { text: "Wibbleton".into(), count: 1 } });
    assert_eq!(told(&w.app.ups, "wibbleton"), 1);
}

#[test]
fn it_is_switched_off_and_forgotten() {
    let mut w = World::new();
    let shop = w.all[0].space("Shop");
    w.often(shop, 4, "commit this");
    let talk = w.talk(shop);
    assert_eq!(w.tab(talk, "comm").as_deref(), Some("commit this"));
    w.app.desk.learn_or_not();
    assert_ne!(w.tab(talk, "comm").as_deref(), Some("commit this"));
    w.app.desk.learn_or_not();
    assert!(w.app.desk.has_habits());
    w.app.desk.forget_habits();
    w.rest();
    assert!(!w.app.desk.has_habits());
    assert_ne!(w.tab(talk, "comm").as_deref(), Some("commit this"));
    assert!(!w.kept().contains("commit"), "not on the disk either");
}

#[test]
fn a_whole_message_is_finished_when_it_came_the_same_way_before() {
    let mut w = World::new();
    let shop = w.all[0].space("Shop");
    w.often(shop, 3, "show me how the page looks now");
    let talk = w.talk(shop);
    assert_eq!(w.tab(talk, "sho").as_deref(), Some("show me how the page looks now"));
    assert_ne!(w.tab(talk, "then sho").as_deref(), Some("then show me how the page looks now"));
    w.app.close_and_open(&mut w.all);
    w.rest();
    let talk = w.talk(shop);
    let since = std::time::Instant::now();
    while w.tab(talk, "sho").is_none() && since.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(w.tab(talk, "sho").as_deref(), Some("show me how the page looks now"), "it is kept");
}

/// One key does not do what cannot be taken back, or what others see.
#[test]
fn no_message_is_finished_that_cannot_be_taken_back() {
    let mut w = World::new();
    let shop = w.all[0].space("Shop");
    for says in ["push it to them", "delete the old branch", "schick es ihnen ab"] {
        w.often(shop, 5, says);
        let talk = w.talk(shop);
        assert_ne!(w.tab(talk, &says[..3]).as_deref(), Some(says));
    }
}

/// The list is English. In the first words nothing says the language, and so the last ones do.
#[test]
fn who_writes_german_gets_no_english_words() {
    let mut w = World::new();
    let shop = w.all[0].space("Shop");
    let talk = w.talk(shop);
    assert!(w.tab(talk, "the differ").is_some(), "in English it helps");
    w.says(talk, "kannst du bitte die Tabelle breiter machen und danach nachsehen");
    w.ends(talk, false, "Ist gemacht.", Why::Done);
    for text in ["und das differ", "das differ", "differ"] {
        assert_eq!(w.tab(talk, text), None, "{text}");
    }
    w.says(talk, "please make the header smaller and then look at the page");
    w.ends(talk, false, "Done.", Why::Done);
    assert!(w.tab(talk, "the differ").is_some(), "and in English again");
}

#[test]
fn a_distinct_start_recalls_a_recent_message_up_to_where_they_differ() {
    let mut w = World::new();
    let space = w.all[0].space("Library");
    let talk = w.talk(space);
    w.says(talk, "compare both diagrams");
    let talk = w.talk(space);
    assert_eq!(w.tab(talk, "com").as_deref(), Some("compare both diagrams"));
    w.says(talk, "compare both estimates");
    let talk = w.talk(space);
    assert_eq!(w.tab(talk, "com").as_deref(), Some("compare both"));
    assert_eq!(w.tab(talk, "compare both e").as_deref(), Some("compare both estimates"));
    w.says(talk, "erase both diagrams");
    let talk = w.talk(space);
    assert_ne!(w.tab(talk, "era").as_deref(), Some("erase both diagrams"));
}

#[test]
fn a_long_message_used_once_waits_for_a_word() {
    let mut w = World::new();
    let space = w.all[0].space("Library");
    let talk = w.talk(space);
    let text = "rearrange all the exhibits around the entrance";
    w.says(talk, text);
    let talk = w.talk(space);
    assert_ne!(w.tab(talk, "re").as_deref(), Some(text));
    assert_eq!(w.tab(talk, "rearrange ").as_deref(), Some(text));
}

#[test]
fn many_messages_that_begin_alike_offer_what_they_share() {
    let mut w = World::new();
    let space = w.all[0].space("Library");
    let said = |n| {
        let text = format!("compare the notes from volume {n} with the first edition");
        serde_json::json!({"Said": {"text": text, "project": null, "on": null, "at": w.app.now}})
    };
    let all: Vec<_> = (0..1500).map(said).collect();
    w.app.desk.hear_shared("habits", serde_json::to_vec(&all).unwrap().as_slice());
    let talk = w.talk(space);
    assert_eq!(w.tab(talk, "compare the n").as_deref(), Some("compare the notes from volume"));
}

#[test]
fn a_familiar_message_can_begin_a_new_sentence() {
    let mut w = World::new();
    let space = w.all[0].space("Library");
    let talk = w.talk(space);
    w.says(talk, "rearrange all the exhibits around the entrance");
    let talk = w.talk(space);
    assert_eq!(w.tab(talk, "rea").as_deref(), Some("rearrange"));
    w.says(talk, "compare both diagrams");
    let talk = w.talk(space);
    assert_eq!(w.tab(talk, "All clear. com").as_deref(), Some("All clear. compare both diagrams"));
    assert_ne!(w.tab(talk, "Look at x.com").as_deref(), Some("Look at x.compare both diagrams"));
}

#[test]
fn a_first_letter_can_settle_a_word_pair() {
    let near = Near::default();
    let rest = |text: &str| near.hint(text, text.len()).and_then(|it| it.rest);
    assert_eq!(rest("thank y").as_deref(), Some("ou"));
    assert_eq!(rest("I would l").as_deref(), Some("ike"));
    assert_eq!(rest("the c"), None);
    assert_eq!(rest("please dele"), None);
    assert_eq!(rest("Left, Right"), None, "a whole word has no letter more");
}

/// Who writes programs speaks of tokens all day.
#[test]
fn only_the_sentence_with_a_secret_is_left_out_of_what_is_learned() {
    let mut w = World::new();
    let space = w.all[0].space("Shop");
    let learned = |w: &mut World, answer: &str, typed: &str| {
        let talk = w.talk(space);
        w.ends(talk, false, answer, Why::Done);
        w.tab(talk, typed)
    };
    let all = "The token is read once. Then the wibblymeter turns blue.";
    assert_eq!(learned(&mut w, all, "the wibb").as_deref(), Some("the wibblymeter"));
    let all = "The wibblymeter turns blue.\nEach token has its own line in src/token.rs.";
    assert_eq!(learned(&mut w, all, "the wibb").as_deref(), Some("the wibblymeter"));
    for answer in [
        "The password is wibblymeter.",
        "It asks for the password:\n\nwibblymeter",
        "The token is this: wibblymeter",
        "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7\nwibblymeter\nIt is blue.",
    ] {
        assert_eq!(learned(&mut w, answer, "the wibb"), None, "{answer}");
    }
}
