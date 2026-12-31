<<<<<<< the-base
use nova_desk::{Ground, HERE, View};
use nova_model::{AskKind, Body, Choice, Down, Mark, Pick, Row, Thing, ThingId, Work};
use stencil_ui::css::Property;
use stencil_ui::{InputEvent, Key, Modifiers, Pointer, PointerButton};

use crate::nova::box_id;
use crate::talk::tests::{asks_for_a_sign_in, hears_in, job, thing};
use crate::tests::Screen;

/// So many in one session, called "Part 1" and so on, sent one after the other, and the list of them beside it.
fn parts(s: &mut Screen, many: usize) -> (ThingId, Vec<ThingId>) {
    let (of, who) = job(s, many, 0);
    for (n, it) in who.iter().enumerate() {
        turns(s, &[*it], 650 + n as u64, |it| (it.name, it.made) = (format!("Part {}", n + 1), it.made + n as i64));
    }
    super::sees(&mut s.window.nova, of);
    s.run(400.0);
    (of, who)
}

fn turns(s: &mut Screen, who: &[ThingId], rev: u64, does: impl Fn(&mut Thing)) {
    let rows = who.iter().map(|it| {
        let mut it = s.window.nova.desk.thing(*it).unwrap().clone();
        it.rev = rev;
        does(&mut it);
        Row::Thing(it)
    });
    let rows = rows.collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev, rows, anew: false }));
    s.frame();
}

fn done(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Seen, "Two places are wrong, and both are mended.".into());
}

fn names(s: &Screen) -> Vec<String> {
    s.each(".helpers-name")
}

/// Whose talk stands there.
fn here(s: &Screen) -> String {
    s.each(".helpers-talk:not(.bye) .helpers-head b").concat()
}

/// A key as the system gives it: its letter comes only when nothing took the key.
fn strikes(s: &mut Screen, letter: char) {
    if !s.takes_key(Key::Char(letter), Modifiers::default()) {
        s.does(InputEvent::Text(letter.to_string()));
    }
    s.run(32.0);
}

fn field(s: &Screen, of: ThingId) -> String {
    s.typed(&format!(".helpers textarea[id=\"{}\"]", box_id(of))).to_owned()
}

fn goes(s: &mut Screen, key: Key) {
    s.key(key, Modifiers::default());
    s.run(300.0);
}

/// The pointer goes off the list, to the left side of the window.
fn leaves(s: &mut Screen) {
    s.does(InputEvent::PointerMove { x: 120.0, y: 300.0, pointer: Pointer::default(), mods: Modifiers::default() });
}

fn away(s: &mut Screen) {
    leaves(s);
    s.frame();
}

/// A press on the line with this name, wherever it stands.
fn chooses(s: &mut Screen, name: &str) {
    let at = names(s).iter().position(|it| it == name).unwrap();
    s.press_with(s.all(".helpers-line")[at], PointerButton::Primary);
    s.run(300.0);
}

fn start(name: &str, words: &str) -> String {
    format!("tool start {{\"words\": \"{words}\", \"name\": \"{name}\"}}\n")
}

fn mini(away: Option<i64>) -> Option<Box<nova_model::afar::On>> {
    let host = nova_model::Host {
        id: nova_model::HostId::new(),
        name: "Mac mini".into(),
        system: "macos".into(),
        laptop: false,
        made: None,
        version: String::new(),
    };
    Some(Box::new(nova_model::afar::On { host, nick: None, away, lost: false }))
}

/// One that works on another computer has the sign of that before its time, in the list of the helpers and in the list of
/// the sessions. The names and the words of all of them stay in line.
#[test]
fn a_helper_on_another_computer_has_its_sign_in_both_lists() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (of, who) = parts(&mut s, 3);
    assert!(s.all(".helper-on").is_empty(), "beside this one nobody has a sign");
    turns(&mut s, &[who[1]], 700, |it| it.on = mini(None));
    s.run(300.0);
    let signs = s.all(".helpers-line .helper-on");
    assert_eq!(signs.len(), 1);
    let line = s.window.ui.closest(signs[0], ".helpers-line").unwrap();
    assert!(s.window.ui.text_content(line).contains("Part 2"));
    let title = |s: &Screen, it| s.window.ui.attr(it, "title").and_then(|it| it.text().map(|it| it.into_owned()));
    assert_eq!(title(&s, signs[0]).as_deref(), Some("Mac mini"));
    let drawn = s.rect(s.one(".helpers-line .helper-on .ico"));
    assert_eq!(drawn[2..], [16.0, 16.0], "the size that it is drawn for");
    let time = s.rect(s.all(".helpers-line .helper-time")[1]);
    assert!(drawn[0] + drawn[2] <= time[0], "{drawn:?} before {time:?}");
    for part in [".helpers-line .helpers-name", ".helpers-line .helpers-word"] {
        let all: Vec<_> = s.all(part).into_iter().map(|it| s.rect(it)[0]).collect();
        assert!(all.len() == 3 && all.iter().all(|it| *it == all[0]), "{part} in one column: {all:?}");
    }
    let entry = s.window.nova.desk.entry(who[1]).unwrap();
    assert_eq!((entry.on, entry.nick.as_str()), ("Mac mini", "Mini"));
    // Its computer has its name there too, and nothing over the list says that all of them are here.
    assert!(s.all(".helpers-where").is_empty());
    assert_eq!(s.each(".helpers-on .wide-name")[1], "Mac mini");
    s.shot("a-helper-elsewhere");
    // In a narrow list the name alone says it, and the model keeps its room.
    s.window.ui.set_viewport(480.0, 900.0, 1.0);
    s.run(400.0);
    assert_eq!(s.each(".helpers-on .short-name")[1], "Mini");
    assert_eq!(s.rect(s.one(".helpers-line .helper-on"))[2], 0.0);
    s.shot("a-helper-elsewhere-narrow");
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.run(400.0);
    turns(&mut s, &[who[1]], 701, |it| it.on = mini(Some(5)));
    s.run(300.0);
    // Away it is one sign with its short name, in the place of its computer's name, and neither a word nor a second one.
    let line = s.window.ui.closest(s.one(".helpers-on .gone"), ".helpers-line").unwrap();
    let says = s.window.ui.text_content(line);
    assert!(says.contains("Part 2") && says.contains("Mini") && !says.contains("Away"), "{says}");
    assert!(s.all(".helpers-line .helper-on").is_empty(), "{says}");
    assert_eq!(s.all(".helpers-line .gone").len(), 1);
    s.shot("a-helper-away");
    // All of them there: each has the sign in that place, for their session is here.
    turns(&mut s, &who, 702, |it| it.on = mini(Some(5)));
    s.run(300.0);
    assert_eq!((s.all(".helpers-where").len(), s.all(".helpers-on .gone").len()), (0, 3));
    s.shot("all-helpers-away");
    // Their session went on there too: one line over the list names the computer, and the sign stands where the word is.
    let there = ran("Mac mini", "fine");
    let on = nova_model::afar::On { host: there.host.clone(), nick: None, away: Some(5), lost: false };
    turns(&mut s, &who, 703, |it| (it.ran, it.on) = (vec![there.clone()], Some(Box::new(on.clone()))));
    // The session is a real one: its engine wrote it later than any of these.
    let later = s.window.nova.desk.thing(of).unwrap().rev + 100;
    turns(&mut s, &[of], later, |it| it.ran = vec![there.clone()]);
    s.run(300.0);
    assert_eq!((s.all(".helpers-where").len(), s.all(".helpers-word .gone").len()), (1, 3));
    assert!(s.each(".helpers-line").iter().all(|it| !it.contains("Away")), "{:?}", s.each(".helpers-line"));
    s.shot("all-helpers-away-with-their-session");
}

/// Under the box of its talk stands the computer that it works on. This one has no numbers of that, and says so.
#[test]
fn under_the_box_of_a_helper_elsewhere_stands_its_computer() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 3);
    turns(&mut s, &[who[1]], 700, |it| it.on = mini(None));
    s.window.nova.act(|d| d.go(View::Thing(who[1])));
    s.run(400.0);
    let button = format!("[id=\"says-computers-{}\"]", who[1]);
    assert_eq!(s.says(&format!("{button} .fades")), "Mac mini");
    s.press(&button);
    s.run(200.0);
    assert_eq!(s.says(".note:not(.bye)"), "It works on Mac mini");
    assert!(s.all(".foot-more").is_empty(), "nothing opens that would be empty");
}

/// A line has a sign, a name, the agent with its model, one word and the time. In a line there is nothing else to press, and what
/// the list is called stands in its tab alone.
#[test]
fn a_line_says_who_it_is_and_what_it_does_in_one_word() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 5);
    let model = |agent: &str, model: &str| Pick { agent: agent.into(), model: Some(model.into()), effort: None };
    turns(&mut s, &who[..1], 700, done);
    turns(&mut s, &who[1..2], 701, |it| it.mark = Mark::Working { work: Work::Think });
    turns(&mut s, &who[2..3], 702, |it| (it.waits, it.answers) = (true, Some(model("codex", "gpt-6.3-astra"))));
    turns(&mut s, &who[3..4], 703, |it| it.mark = Mark::Asks);
    away(&mut s);
    assert_eq!(names(&s), ["Part 4", "Part 2", "Part 3", "Part 5", "Part 1"]);
    assert_eq!(s.each(".helpers-word"), ["Needs you", "Thinking", "Waiting", "Testing", "Done"]);
    assert!(s.all(".helpers-all .helpers-head").is_empty());
    assert_eq!(s.each(".helpers-line .helpers-model")[2], "GPT-6.3 Astra");
    assert!(s.each(".helpers-line .helpers-model").iter().all(|it| !it.is_empty()));
    assert!(s.all(".helpers-line .helper-time").iter().all(|it| !s.window.ui.text_content(*it).is_empty()));
    let lines = s.all(".helpers-line");
    assert!(
        lines.len() == 5 && s.all(".helpers button").len() == 6,
        "a button for each, and the one that stops them all"
    );
    assert!(lines.iter().all(|it| s.rect(*it)[3] == 38.0));
    assert!(s.all(".helpers textarea").is_empty(), "who wants to say something to all says it to the session");
}

fn ran(name: &str, model: &str) -> nova_model::Ran {
    let id = nova_model::HostId(uuid::Uuid::from_u128(name.len() as u128));
    let (made, version) = (None, String::new());
    let host = nova_model::Host { id, name: name.into(), system: "windows".into(), laptop: false, made, version };
    let pick = Pick { agent: "claude".into(), model: Some(model.into()), effort: None };
    nova_model::Ran {
        at: 1,
        host,
        pick,
        model: None,
        folder: "/work/shop".into(),
        lies: None,
        rights: None,
        account: None,
    }
}

/// Where they ran is said once over the list while it is one place for all, and by each as soon as it is not.
#[test]
fn the_list_says_where_they_ran_once_or_in_each_line() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (of, who) = parts(&mut s, 3);
    let here = s.window.nova.desk.thing(of).unwrap().ran.clone();
    assert_eq!(here.len(), 1, "its engine said where it ran");
    turns(&mut s, &who, 700, |it| it.ran = here.clone());
    turns(&mut s, &who[..1], 701, done);
    away(&mut s);
    assert_eq!(
        (s.each(".helpers-where"), s.all(".says-where").len()),
        (vec![format!("All on {}", nova_desk::words::this_one(std::env::consts::OS))], 0)
    );
    let (over, first) = (s.rect(s.one(".helpers-where")), s.rect(s.all(".helpers-line")[0]));
    assert!(over[1] + over[3] <= first[1], "{over:?} over {first:?}");
    s.still("where-once");

    turns(&mut s, &who[1..2], 702, |it| it.ran = vec![ran("DESKTOP", "claude-opus-5-6")]);
    turns(&mut s, &who[..1], 703, |it| it.ran = vec![]);
    away(&mut s);
    let says = |s: &Screen| s.each(".helpers-on .wide-name");
    assert_eq!(
        (s.all(".helpers-where").len(), says(&s)),
        (0, ["DESKTOP", "MacBook Pro", "Not known"].map(String::from).into())
    );
    for wide in [1600.0, 860.0, 480.0, 440.0, 400.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        s.still(&format!("where-each-{wide}"));
        for line in s.all(".helpers-line") {
            let mut part = |what: &str| {
                let all = s.window.ui.query_all_in(line, what).unwrap();
                let seen: Vec<_> = all.into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 0.0).collect();
                assert_eq!(seen.len(), 1, "{wide}: {what}");
                seen[0]
            };
            let (name, on, word) = (part(".helpers-name"), part(".helpers-on > span"), part(".helpers-word"));
            assert!(name[2] >= 56.0, "{wide}: the name keeps its room: {name:?}");
            assert!(on[0] >= name[0] + name[2] && on[0] + on[2] <= word[0], "{wide}: {on:?} before {word:?}");
            let text = s.window.ui.query_all_in(line, ".helpers-on > span > span").unwrap();
            let cut =
                text.into_iter().map(|it| s.rect(it)).any(|it| it[2] > 0.0 && it[0] + it[2] > on[0] + on[2] + 0.6);
            assert!(!cut, "{wide}: cut");
        }
    }
}

/// Right after the update: what is the same for all is said once, and the lines look as they did.
#[test]
fn a_list_of_before_says_once_that_nobody_knows_where_they_ran() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 3);
    turns(&mut s, &who, 700, done);
    turns(&mut s, &who, 701, |it| it.ran = vec![]);
    away(&mut s);
    let says = |s: &Screen| (s.each(".helpers-where"), s.all(".says-where").len());
    assert_eq!(says(&s), (vec!["Where they ran is not known".into()], 0));
    for wide in [1600.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        s.still(&format!("where-nobody-{wide}"));
    }
    turns(&mut s, &who[..1], 702, |it| it.ran = vec![ran("DESKTOP", "claude-opus-5-6")]);
    away(&mut s);
    assert_eq!((s.all(".helpers-where").len(), s.each(".helpers-on .wide-name").len()), (0, 3));
}

/// Both stand on its page and in the hover over its line, in the order in which they ran.
#[test]
fn after_a_switch_both_models_stand_there_in_order() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 2);
    let all = || ["claude-opus-5-6", "claude-sonnet-5-6"].map(|it| ran("DESKTOP", it)).to_vec();
    turns(&mut s, &who[..1], 700, |it| it.ran = all());
    away(&mut s);
    let both = "Opus 5.6, then Sonnet 5.6";
    let title = s.window.ui.attr(s.all(".helpers-line")[0], "title").and_then(|it| it.text().map(|it| it.into_owned()));
    assert!(title.as_ref().is_some_and(|it| it.contains("Part 1") && it.contains(both)), "{title:?}");
    chooses(&mut s, "Part 1");
    assert_eq!(s.says(".helpers-talk:not(.bye) .helpers-head .helpers-model"), both);
    s.still("ran-as-both");
}

/// With forty at work nobody presses forty times. The way stands behind the last line, and only while more than one is at work.
#[test]
fn all_who_are_at_work_are_stopped_with_one_press() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.say(&format!("{}{}say They are at it.", start("Till", "wait"), start("Bank", "wait")));
    let of = thing(&s);
    let at_work = |s: &Screen| s.window.nova.desk.helpers_of(of).iter().filter(|it| it.took.is_none()).count();
    s.until("two at work", |s| at_work(s) == 2 && s.says(".answer").contains("They are at it."));
    super::sees(&mut s.window.nova, of);
    s.run(400.0);
    let last = s.rect(s.all(".helpers-line")[1]);
    let stop = s.rect(s.one("#helpers-stop"));
    assert_eq!(s.says("#helpers-stop"), "Stop all");
    assert!(stop[1] >= last[1] + last[3], "{stop:?} under {last:?}");
    s.still("stop-all");
    s.press("#helpers-stop");
    s.until("both have ended", |s| at_work(s) == 0);
    s.frame();
    assert!(s.all("#helpers-stop").is_empty(), "nobody is at work any more");
}

#[test]
fn one_that_works_alone_has_no_button_for_all() {
    let mut s = Screen::new();
    let (_, who) = parts(&mut s, 2);
    turns(&mut s, &who[..1], 700, done);
    assert_eq!((s.all(".helpers-line").len(), s.all("#helpers-stop").len()), (2, 0));
}

/// Nothing comes from its computer then, so the list looks again by itself.
#[test]
fn a_line_says_by_itself_that_one_has_gone_quiet() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 2);
    let soon = s.window.nova.desk.now() - nova_model::SILENT + 1_500;
    turns(&mut s, &who[..1], 700, |it| (it.mark, it.did) = (Mark::Working { work: Work::Think }, Some(soon)));
    away(&mut s);
    assert_eq!(s.each(".helpers-word")[0], "Thinking");
    let rests = |s: &Screen| !s.window.ui.query_all_in(s.all(".helpers-line")[0], ".who.rests").unwrap().is_empty();
    assert!(!rests(&s));
    s.until("it has gone quiet", |s| s.each(".helpers-word")[0] == "Quiet");
    s.still("gone-quiet");
    assert!(rests(&s), "its sign stands still");
}

/// The block in the talk counts what the lines beside it say, however they are. Who was set aside is no failure in either.
#[test]
fn the_block_in_the_talk_counts_what_the_lines_beside_it_say() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 5);
    away(&mut s);
    let agree = |s: &Screen| {
        let words = s.each(".helpers-word");
        let mut lines = std::collections::BTreeMap::new();
        for it in &words {
            let part = match it.as_str() {
                "Needs you" => "needs you",
                "Waiting" => "wait",
                "Done" => "done",
                "Failed" => "failed",
                "Stopped" => "stopped",
                "Set aside" => "set aside",
                _ => "at work",
            };
            *lines.entry(part.to_owned()).or_insert(0) += 1;
        }
        let head = format!("{}, {}", s.says(".job-asks").trim(), s.says(".job-done").trim());
        let parts = head.split(", ").filter_map(|it| it.trim().split_once(' '));
        let block = parts.map(|(many, says)| {
            let says = if says == "waits" { "wait" } else { says };
            (says.to_owned(), many.parse::<i32>().unwrap())
        });
        assert_eq!((s.says(".job-name").as_str(), block.collect()), ("5 helpers", lines), "{head}: {words:?}");
        words
    };
    agree(&s);
    turns(&mut s, &who[3..], 700, |it| it.waits = true);
    agree(&s);
    turns(&mut s, &who[..1], 701, |it| it.mark = Mark::Asks);
    agree(&s);
    turns(&mut s, &who[1..2], 702, done);
    agree(&s);
    turns(&mut s, &who[2..3], 703, |it| it.mark = Mark::Stopped);
    agree(&s);
    turns(&mut s, &who[4..], 704, |it| (it.waits, it.mark, it.line) = (false, Mark::Seen, nova_model::STOPPED.into()));
    let words = agree(&s);
    assert!(words.contains(&"Failed".into()) && words.contains(&"Stopped".into()), "{words:?}");
    turns(&mut s, &who[2..3], 705, |it| (it.settled, it.without) = (true, true));
    let words = agree(&s);
    assert!(words.contains(&"Set aside".into()) && !words.contains(&"Failed".into()), "{words:?}");
}

/// Where the talk is painted, picture by picture, for as long as it is there.
fn way(s: &mut Screen) -> Vec<f32> {
    let mut all = vec![];
    for _ in 0..40 {
        s.frame_at(s.now + 1000.0 / 120.0);
        let Some(it) = s.all(".helpers-talk").first().copied() else { break };
        all.push(s.window.ui.rect_now(it).raw().x);
    }
    all
}

/// A press brings the talk over the list, in every width. The arrow at the top left and Escape go back to the list, which
/// stands where it was, with the keyboard on the same line. One more step leads to the session.
#[test]
fn a_press_goes_to_that_talk_and_the_arrow_back_to_the_list() {
    for (width, high) in [(1600.0, 900.0), (400.0, 700.0)] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(width, high, 1.0);
        let (of, who) = parts(&mut s, 40);
        let list = s.one(".helpers-list");
        s.window.ui.set_scroll(list, 0.0, 300.0);
        s.run(100.0);
        let far = s.window.ui.node(list).scroll.y;
        assert!(far > 100.0);
        let line = s.all(".helpers-line")[14];
        s.press_with(line, PointerButton::Primary);
        let comes = way(&mut s);
        let [there, top, wide, _] = s.rect(s.one(".helpers"));
        assert!(comes[0] > there + 20.0 && comes.windows(2).all(|it| it[0] >= it[1]), "from the right: {comes:?}");
        assert_eq!(comes.last(), Some(&there));
        assert_eq!((here(&s), s.window.nova.desk.looked_at(of)), ("Part 15".into(), Some(who[14])));
        let arrow = s.rect(s.one(".helpers-back"));
        assert!(arrow[0] < there + 16.0 && arrow[1] < top + 16.0, "{arrow:?}");
        let field = s.one(&format!(".helpers-talk [id=\"{}\"]", box_id(who[14])));
        assert_eq!(s.window.ui.focused(), Some(field));
        s.press(".helpers-back");
        let goes_back = way(&mut s);
        assert!(goes_back[0] < there + wide - 20.0 && goes_back.windows(2).all(|it| it[0] <= it[1]), "{goes_back:?}");
        s.run(100.0);
        assert!(s.all(".helpers-talk").is_empty());
        assert_eq!((s.window.ui.node(list).scroll.y, s.window.ui.focused()), (far, Some(line)));
        // The same with the keyboard.
        goes(&mut s, Key::Down);
        goes(&mut s, Key::Enter);
        assert_eq!(here(&s), "Part 16");
        goes(&mut s, Key::Escape);
        assert_eq!((here(&s), s.all(".helpers-list").len()), (String::new(), 1));
        goes(&mut s, Key::Escape);
        assert!(s.all(".helpers").is_empty());
        assert_eq!(s.window.nova.desk.front(), View::Thing(of));
    }
}

/// The list stands there until it is covered, and is not drawn under the talk.
#[test]
fn the_list_goes_only_when_the_talk_covers_it() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    parts(&mut s, 5);
    let shows = |s: &Screen| {
        let list = s.window.ui.node(s.one(".helpers-all")).style();
        list.computed.number(Property::Opacity).unwrap_or(1.0)
    };
    s.press_with(s.all(".helpers-line")[1], PointerButton::Primary);
    assert_eq!(shows(&s), 1.0);
    s.run(400.0);
    assert_eq!(shows(&s), 0.0);
}

/// Later than all that the engine says of them itself.
const LATER: u64 = 1 << 40;

/// What one began to write to one comes back with it. Who begins, asks or ends meanwhile takes nobody's place.
#[test]
fn half_typed_words_come_back_with_their_helper() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    // The engine knows all of them. What one types to somebody whom it does not know is gone soon, as with a session that
    // was deleted elsewhere.
    let all: String = (1..=5).map(|n| start(&format!("Part {n}"), "wait")).collect();
    s.say(&format!("{all}say They are at it."));
    let of = thing(&s);
    s.until("all are there", |s| s.window.nova.desk.helpers_of(of).len() == 5 && s.says(".answer").contains("at it."));
    super::sees(&mut s.window.nova, of);
    s.run(400.0);
    let id = |n: usize| {
        let mut all = s.window.nova.desk.things().filter(|it| it.from == Some(of));
        all.find(|it| it.name == format!("Part {n}")).unwrap().id
    };
    let who: Vec<_> = (1..=5).map(id).collect();
    chooses(&mut s, "Part 2");
    s.types("The bl");
    turns(&mut s, &who[..2], LATER, done);
    turns(&mut s, &who[4..], LATER + 1, |it| it.mark = Mark::Asks);
    s.run(300.0);
    assert_eq!((here(&s), field(&s, who[1])), ("Part 2".into(), "The bl".into()));
    s.press(".helpers-back");
    s.run(300.0);
    chooses(&mut s, "Part 3");
    assert_eq!(field(&s, who[2]), "");
    s.press(".helpers-back");
    s.run(300.0);
    chooses(&mut s, "Part 2");
    assert_eq!(field(&s, who[1]), "The bl");
}

/// Nothing changes places under the pointer. When it left all of it goes to its place in one movement.
#[test]
fn the_order_holds_under_the_pointer() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.window.rate.screen = 120.0;
    let (_, who) = parts(&mut s, 5);
    s.over(s.all(".helpers-line")[3]);
    turns(&mut s, &who[..2], 700, done);
    turns(&mut s, &who[4..], 701, |it| it.mark = Mark::Asks);
    s.run(1_000.0);
    assert_eq!(names(&s), ["Part 1", "Part 2", "Part 3", "Part 4", "Part 5"]);
    let last = s.all(".helpers-row")[4];
    let stood = s.rect(last)[1];
    leaves(&mut s);
    let mut way = vec![];
    for _ in 0..40 {
        s.frame_at(s.now + 1000.0 / 120.0);
        way.push(s.rect(last)[1]);
    }
    assert_eq!(names(&s), ["Part 5", "Part 3", "Part 4", "Part 1", "Part 2"]);
    assert!(way.windows(2).all(|it| it[1] <= it[0] + 0.1), "{way:?}");
    assert!((stood - way[39] - 4.0 * 38.0).abs() < 1.0, "{stood} {way:?}");
    let steps = way.windows(2).filter(|it| it[0] - it[1] > 0.5).count();
    assert!(steps > 6, "it is seen on its way: {way:?}");
}

/// Two ask, and each is answered in its own talk.
#[test]
fn an_answer_goes_to_the_one_it_was_asked_by() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.say(&format!(
        "{}{}{}say They ask.",
        start("Till", "wait"),
        start("Letter", "choose Send it, Not yet, Never"),
        start("Stock", "choose Count it, Leave it, Burn it")
    ));
    let of = thing(&s);
    let asks = |s: &Screen| {
        let all = s.window.nova.desk.helpers_of(of);
        all.into_iter().filter(|it| it.asks).map(|it| it.does).collect::<Vec<_>>()
    };
    s.until("both ask", |s| asks(s).len() == 2);
    super::sees(&mut s.window.nova, of);
    s.until("both say so", |s| s.each(".calls-you .helpers-word") == ["Needs you", "Needs you"]);
    chooses(&mut s, "Stock");
    s.until("its question", |s| s.says(".helpers .question").contains("Burn it"));
    s.press_with(s.all(".helpers .question .pill")[2], PointerButton::Primary);
    s.until("one is left", |s| asks(s) == ["Letter"]);
    s.press(".helpers-back");
    s.run(300.0);
    chooses(&mut s, "Letter");
    s.until("the other question", |s| s.says(".helpers .question").contains("Not yet"));
    s.press_with(s.all(".helpers .question .pill")[1], PointerButton::Primary);
    s.until("nobody asks", |s| asks(s).is_empty());
    s.until("it heard that", |s| s.each(".helpers .answered").iter().any(|it| it.contains("Not yet")));
}

/// The number of a choice and Enter answer it, as in every talk, also for one within the program of its session. Until Enter it
/// is only lit.
#[test]
fn a_digit_chooses_an_answer_as_in_every_talk() {
    for inside in [false, true] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1600.0, 900.0, 1.0);
        let (of, helper) = if inside {
            let (of, who) = job(&mut s, 1, 0);
            (of, who[0])
        } else {
            s.say(&format!("{}say It asks.", start("Stock", "choose Count it, Leave it")));
            let of = thing(&s);
            s.until("it helps", |s| !s.window.nova.desk.helpers_of(of).is_empty());
            (of, s.window.nova.desk.helpers_of(of)[0].thing.unwrap())
        };
        if inside {
            turns(&mut s, &[helper], 700, |it| it.inside = true);
            let Body::Ask(mut ask) = asks_for_a_sign_in() else { unreachable!() };
            let choice = |label: &str| Choice { label: label.into(), note: String::new() };
            let options = ["Count it", "Leave it"].map(choice).into();
            (ask.kind, ask.text) = (AskKind::Choice { options, many: false, free: false }, "What now?".into());
            (ask.helper, ask.wants) = (Some(helper), nova_model::Wants::Word);
            hears_in(&mut s, of, [Body::Ask(ask)]);
        }
        super::goes(&mut s.window.nova, of, helper);
        s.until("its question", |s| s.all(".helpers .question .pill").len() == 2);
        assert_eq!(s.all(".helpers .looks-on").len(), usize::from(inside));
        s.run(700.0);
        strikes(&mut s, '2');
        assert_eq!(s.each(".helpers .question .lit-one span"), ["Leave it"]);
        goes(&mut s, Key::Enter);
        // The engine never asked the made-up one, so it may say at once that this answer came to nothing: it was given.
        s.until("it is answered", |s| {
            s.all(".helpers .question:not(.question-goes)").is_empty()
                || inside && s.window.nova.note().is_some_and(|it| it.contains("did not arrive"))
        });
        assert_eq!(s.typed(".helpers textarea.field"), "");
        assert!(s.window.nova.desk.waits_to_be_told(helper).is_empty(), "it is no message");
    }
}

/// What wants to run a command or to use a sign-in is allowed by a press. A digit is a word in the box, as in every talk.
#[test]
fn no_digit_allows_what_a_helper_wants_to_do() {
    for (signs, answers) in [(false, &["Allow", "Do not allow"][..]), (true, &nova_model::SITE_MAY[..])] {
        let mut s = Screen::new();
        s.asks_first();
        s.window.ui.set_viewport(1600.0, 900.0, 1.0);
        s.say(&format!("{}say It asks.", start("Cleaner", "ask rm -r old")));
        let of = thing(&s);
        s.until("it asks", |s| s.window.nova.desk.helpers_of(of).iter().any(|it| it.asks));
        let helper = s.window.nova.desk.helpers_of(of)[0].thing.unwrap();
        super::goes(&mut s.window.nova, of, helper);
        s.until("its question", |s| !s.all(".helpers .question .pill").is_empty());
        if signs {
            hears_in(&mut s, helper, [asks_for_a_sign_in()]);
            s.until("the other question", |s| s.all(".helpers .question:not(.question-goes) .pill").len() == 3);
        }
        s.run(700.0);
        assert_eq!(s.each(".helpers .question .pill"), answers);
        // Nothing was written there yet, so a digit that is an answer would be given now.
        strikes(&mut s, '1');
        s.run(300.0);
        assert_eq!((s.window.nova.desk.questions(helper).len(), s.typed(".helpers textarea.field")), (1, "1"));
    }
}

/// Three help. Each of them leads to its own talk and to no other: over the box, from the list, and from one to the next.
#[test]
fn a_press_on_each_of_three_opens_exactly_that_talk() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (of, who) = job(&mut s, 3, 0);
    let name = |s: &Screen, it: ThingId| s.window.nova.desk.thing(it).unwrap().name.clone();
    let stands = |s: &Screen, it: ThingId, from: &str| {
        assert_eq!((s.window.nova.desk.looked_at(of), here(s)), (Some(it), name(s, it)), "{from}");
        assert_eq!(s.all(&format!(".helpers-talk:not(.bye) [id=\"{}\"]", box_id(it))).len(), 1, "{from}: its box");
    };
    s.watch();
    for it in who.iter().chain([&who[0]]).copied() {
        let its = name(&s, it);
        let lines = s.all(".crew-glass .helper");
        assert_eq!(lines.len(), 3);
        let line = lines.into_iter().find(|it| s.window.ui.text_content(*it).contains(&its)).unwrap();
        s.press_with(line, PointerButton::Primary);
        s.run(300.0);
        stands(&s, it, "over the box");
    }
    for it in who.iter().copied() {
        s.press(".helpers-back");
        // The next press comes while the last talk still leaves.
        s.run(40.0);
        let line = s.one(&format!("[id=\"{}\"]", super::line_id(it)));
        s.press_with(line, PointerButton::Primary);
        s.run(300.0);
        stands(&s, it, "the list");
    }
}

/// While one works the light of the line under it goes over its words, and never over its sign. Who asks or is done has none.
#[test]
fn over_the_box_the_light_goes_over_the_words_of_who_works() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = job(&mut s, 3, 0);
    s.watch();
    turns(&mut s, &who[..1], 700, |it| it.mark = Mark::Asks);
    s.run(300.0);
    let lit = s.all(".crew-glass .step-lit");
    assert_eq!(lit.len(), 2, "{:?}", s.each(".crew-glass .helper"));
    for it in lit {
        let light = format!("{:?}", s.window.ui.node(it).style().computed.get(Property::AnimationName));
        assert!(light.contains("at-work"), "{light}");
        assert!(s.window.ui.closest(it, ".helper-sign").is_none());
    }
    turns(&mut s, &who[1..], 701, done);
    s.run(300.0);
    assert!(s.all(".crew-glass .step-lit").is_empty());
}

/// Whatever one presses leads to the one place where their talks are, with the arrow back. Only with Cmd one gets a tab of its
/// own, and then it is gone to there.
#[test]
fn every_press_on_one_leads_to_its_talk_beside_the_session() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (of, who) = job(&mut s, 3, 0);
    let tabs = s.window.nova.desk.tabs().len();
    let stands = |s: &Screen, it: ThingId| {
        let d = &s.window.nova.desk;
        assert_eq!((d.looked_at(of), d.tabs().len(), s.all(".helpers-back").len()), (Some(it), tabs, 1));
        assert!(d.tab().is_some_and(|it| it.pane_of(View::Helpers(of)).is_some() && it.views().len() == 2));
    };
    s.press_with(s.all(".job .helper")[1], PointerButton::Primary);
    s.run(300.0);
    stands(&s, who[1]);
    goes(&mut s, Key::Escape);
    goes(&mut s, Key::Escape);
    s.watch();
    let name = s.window.nova.desk.thing(who[2]).unwrap().name.clone();
    let line = s.all(".crew-glass .helper").into_iter().find(|it| s.window.ui.text_content(*it).contains(&name));
    s.goes_to(line.unwrap());
    s.run(300.0);
    stands(&s, who[2]);
    super::shows(&mut s.window.nova, of, who[0]);
    s.run(300.0);
    stands(&s, who[0]);
    goes(&mut s, Key::Escape);
    let cmd = Modifiers { primary: true, ..Modifiers::default() };
    s.press_modified(s.one(&format!("[id=\"{}\"]", super::line_id(who[1]))), PointerButton::Primary, cmd);
    s.run(300.0);
    assert_eq!(s.window.nova.desk.tabs().len(), tabs + 1);
    assert_eq!(s.window.nova.desk.looked_at(of), None, "the list stands where it stood");
    s.window.nova.act_then_type(|d| d.shut_tool(View::Helpers(of)));
    super::shows(&mut s.window.nova, of, who[1]);
    s.run(300.0);
    assert_eq!((s.window.nova.desk.front(), s.window.nova.desk.tabs().len()), (View::Thing(who[1]), tabs + 1));
}

/// `NOVA_PICTURES=<folder>`: three, twelve and a hundred, and one that is gone to, wide and narrow, in three looks.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_those_who_help() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").expect("a folder for the pictures"));
    let runs = [("claude", "claude-opus-5-6"), ("codex", "gpt-6.3-astra"), ("antigravity", "neon"), ("grok", "neon")];
    let names = [
        "Prices", "Till", "Letter", "Receipts", "Phone", "Stock", "Bank", "Search", "Photos", "Refunds", "Mail",
        "Delivery",
    ];
    for many in [3, 12, 100] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        let (_, who) = parts(&mut s, many);
        away(&mut s);
        for (n, it) in who.iter().enumerate() {
            let (agent, model) = runs[n % runs.len()];
            turns(&mut s, &[*it], 900 + n as u64, |it| {
                it.name = names[n % names.len()].into();
                it.answers = Some(Pick { agent: agent.into(), model: Some(model.into()), effort: None });
                (it.mark, it.line, it.waits) = match n % 5 {
                    0 if n == 0 => (Mark::Asks, "May I change prices.ts?".into(), false),
                    1 => (Mark::Working { work: Work::Think }, String::new(), false),
                    2 => (Mark::Working { work: Work::Write }, "Editing letter.md".into(), false),
                    3 => (Mark::Working { work: Work::Run }, "Running npm test".into(), false),
                    4 if n < 50 => (Mark::Working { work: Work::Think }, String::new(), true),
                    _ => (Mark::Seen, "Fine.".into(), false),
                };
            });
        }
        // One ran elsewhere and was switched, and of one nobody knows it.
        turns(&mut s, &who[1..2], 1100, |it| {
            it.ran = vec![ran("DESKTOP", "claude-opus-5-6"), ran("DESKTOP", "claude-sonnet-5-6")];
        });
        turns(&mut s, &who[2..3], 1101, |it| (it.mark, it.ran) = (Mark::Seen, vec![]));
        for ground in Ground::ALL {
            crate::looks_tests::wears(&mut s, ground);
            let look = ground.key();
            for (wide, high) in [(1440.0, 900.0), (860.0, 800.0), (480.0, 800.0)] {
                s.window.ui.set_viewport(wide, high, 2.0);
                s.run(500.0);
                away(&mut s);
                s.picture(&folder.join(format!("{many}-{look}-{wide}.png")));
                s.press_with(s.all(".helpers-line")[1], PointerButton::Primary);
                away(&mut s);
                s.run(500.0);
                s.picture(&folder.join(format!("{many}-{look}-{wide}-one.png")));
                s.press(".helpers-back");
                s.run(500.0);
            }
        }
    }
}

/// `NOVA_PICTURES=<folder>`: one with a long name failed, and the pointer is on it, in the list and over the box.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_one_that_failed_under_the_pointer() {
    for (name, wide) in [("wide", 1440.0), ("narrow", 400.0)] {
        for list in [true, false] {
            let mut s = Screen::new();
            s.window.ui.set_viewport(wide, 800.0, 2.0);
            let (_, who) = if list { parts(&mut s, 3) } else { job(&mut s, 3, 0) };
            let long = "Compare the prices of all suppliers with those of the last three years";
            turns(&mut s, &who[1..2], 900, |it| {
                (it.name, it.mark, it.line) = (long.into(), Mark::Stopped, "No answer from the shop".into());
            });
            let lines = if list {
                ".helpers-line"
            } else {
                s.watch();
                ".crew-glass .helper"
            };
            s.run(400.0);
            let line =
                s.all(lines).into_iter().find(|it| s.window.ui.text_content(*it).contains("Compare the")).unwrap();
            s.over(line);
            s.run(500.0);
            s.shot(&format!("failed-{}-{name}", if list { "list" } else { "box" }));
        }
    }
}

/// Five times to one and back, and one that finishes. 120 pictures a second: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "a film to look at"]
fn film_of_going_to_one_and_back() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").expect("a folder for the film"));
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 820.0, 2.0);
    s.window.rate.screen = 120.0;
    let (_, who) = parts(&mut s, 5);
    away(&mut s);
    for n in 0..620_usize {
        match (n / 100, n % 100) {
            (at @ 0..=4, 24) => s.press_with(s.all(".helpers-line")[at], PointerButton::Primary),
            (0..=4, 74) => s.press(".helpers-back"),
            (5, 10) => leaves(&mut s),
            (5, 40) => turns(&mut s, &who[..1], 700, done),
            _ => {}
        }
        s.frame_at(s.now + 1000.0 / 120.0);
        s.picture(&folder.join(format!("goes-{n:04}.png")));
    }
}

/// Five write at once beside the list, and one goes to each and back: how long a picture takes. In a release build.
#[test]
#[ignore = "a measurement"]
fn what_the_list_costs_while_five_write() {
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 2.0);
    s.window.rate.screen = 120.0;
    let (_, who) = parts(&mut s, 5);
    let mut took = vec![];
    for n in 0..1_200_usize {
        let from = std::time::Instant::now();
        if n % 4 == 0 {
            turns(&mut s, &who[n / 4 % 5..][..1], 1_000 + n as u64, |it| {
                (it.mark, it.line) = (Mark::Working { work: Work::Run }, format!("Reading page {n}"));
            });
        }
        match n % 120 {
            30 => s.press_with(s.all(".helpers-line")[n / 120 % 5], PointerButton::Primary),
            90 => s.press(".helpers-back"),
            _ => {}
        }
        s.frame_at(s.now + 1000.0 / 120.0);
        s.window.ui.scene(&gpu, &mut renderer);
        took.push(from.elapsed().as_secs_f64() * 1_000.0);
    }
    took.sort_unstable_by(f64::total_cmp);
    println!("PANE {:.2} ms at 95 of 100, {:.2} ms at most", took[1_140], took[1_199]);
}

/// One goes on without a helper that failed. At once its line says so in quiet words, and where one opens it it can start again.
#[test]
fn who_one_goes_on_without_is_quiet_in_the_list_and_starts_again_from_its_page() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.say(&format!("{}{}say They are at it.", start("Till", "wait"), start("Bank", "fail No answer")));
    let of = thing(&s);
    let bank = |s: &Screen| s.window.nova.desk.helpers_of(of).into_iter().find(|it| it.does == "Bank");
    s.until("one failed", |s| bank(s).is_some_and(|it| it.failed));
    super::sees(&mut s.window.nova, of);
    s.until("the list says so", |s| s.each(".helpers-line.broke .helpers-word") == ["Failed"]);
    let id = bank(&s).unwrap().thing.unwrap();
    s.window.nova.act(|d| d.settle(id, true));
    s.frame();
    assert_eq!(
        (s.each(".helpers-word").last().cloned(), s.all(".helpers .broke").len()),
        (Some("Set aside".into()), 0)
    );
    assert!(s.all(".helpers-list :is(.sign-wrong, .sign-done)").is_empty());
    let mut s = s.again();
    // Nova begins without the list, as with every view that belongs to a talk.
    super::sees(&mut s.window.nova, of);
    s.run(400.0);
    s.until("the same in a new window", |s| s.each(".helpers-word").last().is_some_and(|it| it == "Set aside"));
    chooses(&mut s, "Bank");
    s.until("its page has the way", |s| s.all(".helpers-talk [data-does=again]").len() == 1);
    s.press(".helpers-talk [data-does=again]");
    s.until("it was told", |s| s.window.nova.desk.thing(id).is_some_and(|it| !it.settled));
}
||||||| 993d694b1b
=======
use nova_desk::{HERE, View};
use nova_model::{Down, Mark, Row, Thing, ThingId, Work};
use stencil_ui::css::Property;
use stencil_ui::{InputEvent, Key, Modifiers, Pointer, PointerButton};

use super::{FEW, NARROW};
use crate::nova::box_id;
use crate::talk::tests::{job, thing};
use crate::tests::Screen;

/// So many in one session, called "Part 1" and so on, and the list of them beside it.
fn parts(s: &mut Screen, many: usize) -> (ThingId, Vec<ThingId>) {
    let (of, who) = job(s, many, 0);
    let named = who.iter().enumerate();
    named.for_each(|(n, it)| turns(s, &[*it], 650 + n as u64, |it| it.name = format!("Part {}", n + 1)));
    s.window.nova.act_then_type(|d| d.view_beside(of, View::Helpers(of)));
    s.run(400.0);
    (of, who)
}

fn turns(s: &mut Screen, who: &[ThingId], rev: u64, does: impl Fn(&mut Thing)) {
    let rows = who.iter().map(|it| {
        let mut it = s.window.nova.desk.thing(*it).unwrap().clone();
        it.rev = rev;
        does(&mut it);
        Row::Thing(it)
    });
    let rows = rows.collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev, rows, anew: false }));
    s.frame();
}

fn done(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Seen, "Two places are wrong, and both are mended.".into());
}

fn names(s: &Screen) -> Vec<String> {
    s.each(".helpers-line .helper-name .fades")
}

fn here(s: &Screen) -> String {
    s.each(".helpers-line.on .helper-name .fades").concat()
}

/// A key as the system gives it: its letter comes only when nothing took the key.
fn strikes(s: &mut Screen, letter: char) {
    if !s.takes_key(Key::Char(letter), Modifiers::default()) {
        s.does(InputEvent::Text(letter.to_string()));
    }
    s.run(32.0);
}

fn field(s: &Screen, of: ThingId) -> String {
    s.typed(&format!(".helpers textarea[id=\"{}\"]", box_id(of))).to_owned()
}

fn goes(s: &mut Screen, key: Key) {
    s.key(key, Modifiers::default());
    s.run(60.0);
}

/// The pointer goes off the list, to the left side of the window.
fn leaves(s: &mut Screen) {
    s.does(InputEvent::PointerMove { x: 120.0, y: 300.0, pointer: Pointer::default(), mods: Modifiers::default() });
}

fn away(s: &mut Screen) {
    leaves(s);
    s.frame();
}

/// A press on the line with this name, wherever it stands.
fn chooses(s: &mut Screen, name: &str) {
    let at = names(s).iter().position(|it| it == name).unwrap();
    s.press_with(s.all(".helpers-line .helper")[at], PointerButton::Primary);
}

fn start(name: &str, words: &str) -> String {
    format!("tool start {{\"words\": \"{words}\", \"name\": \"{name}\"}}\n")
}

/// Up and down go from one to the next, and its talk stands below at once. What one began to write to one comes back with it.
#[test]
fn half_typed_words_come_back_with_their_helper() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 5);
    assert_eq!(names(&s), ["Part 1", "Part 2", "Part 3", "Part 4", "Part 5"]);
    assert_eq!((here(&s), s.says(".helpers-many")), ("Part 1".into(), "5 helpers5 at work".into()));
    goes(&mut s, Key::Down);
    assert_eq!(here(&s), "Part 2");
    s.types("The bl");
    goes(&mut s, Key::Down);
    assert_eq!(here(&s), "Part 2", "with words in the box the key is the caret's");
    s.press_with(s.all(".helpers-line .helper")[2], PointerButton::Primary);
    s.run(100.0);
    assert_eq!((here(&s), field(&s, who[2])), ("Part 3".into(), String::new()));
    s.types("Yes, and");
    s.press_with(s.all(".helpers-line .helper")[1], PointerButton::Primary);
    s.run(100.0);
    assert_eq!(field(&s, who[1]), "The bl");
    s.press_with(s.all(".helpers-line .helper")[2], PointerButton::Primary);
    s.run(100.0);
    assert_eq!(field(&s, who[2]), "Yes, and");
}

/// The one whose talk one reads stays, whoever begins, asks or ends meanwhile. Its line may stand elsewhere then.
#[test]
fn the_choice_stays_while_others_finish() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (of, who) = parts(&mut s, 5);
    goes(&mut s, Key::Down);
    away(&mut s);
    turns(&mut s, &who[..1], 700, done);
    turns(&mut s, &who[4..], 701, |it| it.mark = Mark::Asks);
    s.run(300.0);
    assert_eq!(names(&s), ["Part 5", "Part 2", "Part 3", "Part 4", "Part 1"]);
    assert_eq!((here(&s), s.window.nova.desk.looked_at(of)), ("Part 2".into(), Some(who[1])));
    assert_eq!(s.says(".helpers-many"), "5 helpers1 needs you, 3 at work, 1 done");
    assert_eq!(s.says(".helpers-line .calls-you .helper-now"), "Needs you", "what it asks is not known yet");
    let ground = s.rect(s.one(".helpers-ground"));
    assert_eq!(ground, s.rect(s.one(".helpers-line.on")), "the ground lies under its line");
}

/// The block in the talk and the list beside it stand over the same helpers, so they say the same of them, however they are.
#[test]
fn both_heads_say_the_same_of_those_who_help() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 5);
    let heads = |s: &Screen| {
        let list = (s.says(".helpers-many b"), s.says(".helpers-many .fades"));
        let says = [s.says(".job-asks"), s.says(".job-done")].map(|it| it.trim().to_owned());
        let says = crate::marks::listed(&says.each_ref().map(String::as_str));
        assert_eq!((s.says(".job-name"), says), list);
        list
    };
    let is = |name: &str, says: &str| (name.to_owned(), says.to_owned());
    assert_eq!(heads(&s), is("5 helpers", "5 at work"));
    turns(&mut s, &who[3..], 700, |it| it.waits = true);
    assert_eq!(heads(&s), is("5 helpers", "3 at work, 2 wait"), "who waits for a place is not at work");
    turns(&mut s, &who[..1], 701, |it| it.mark = Mark::Asks);
    assert_eq!(heads(&s), is("5 helpers", "1 needs you, 2 at work, 2 wait"));
    turns(&mut s, &who[1..2], 702, done);
    assert_eq!(heads(&s), is("5 helpers", "1 needs you, 1 at work, 2 wait, 1 done"));
    turns(&mut s, &who[2..3], 703, |it| it.mark = Mark::Stopped);
    assert_eq!(heads(&s), is("5 helpers", "1 needs you, 1 failed, 2 wait, 1 done"));
    turns(&mut s, &who[4..], 704, |it| (it.waits, it.mark, it.line) = (false, Mark::Seen, nova_model::STOPPED.into()));
    assert_eq!(heads(&s), is("5 helpers", "1 needs you, 1 failed, 1 waits, 1 done, 1 stopped"));
    for (n, it) in [who[0], who[3]].into_iter().enumerate() {
        turns(&mut s, &[it], 705 + n as u64, |it| {
            it.waits = false;
            done(it);
        });
    }
    let (name, says) = heads(&s);
    assert_eq!(name, "3 of 5 helpers done");
    assert!(says.starts_with("1 failed, 1 stopped, "), "and how long it took: {says}");
}

/// Nothing changes places under the pointer. When it left all of it goes to its place in one movement.
#[test]
fn the_order_holds_under_the_pointer() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.window.rate.screen = 120.0;
    let (_, who) = parts(&mut s, 5);
    s.over(s.all(".helpers-line .helper")[3]);
    turns(&mut s, &who[..2], 700, done);
    turns(&mut s, &who[4..], 701, |it| it.mark = Mark::Asks);
    s.run(1_000.0);
    assert_eq!(names(&s), ["Part 1", "Part 2", "Part 3", "Part 4", "Part 5"]);
    let last = s.all(".helpers-line")[4];
    let stood = s.rect(last)[1];
    leaves(&mut s);
    let (mut way, mut grounds) = (vec![], vec![]);
    for _ in 0..40 {
        s.frame_at(s.now + 1000.0 / 120.0);
        way.push(s.rect(last)[1]);
        grounds.push(s.window.ui.node(last).style().computed.color(Property::BackgroundColor).a());
    }
    assert!(grounds[2] > 0.9 && grounds[39] < 0.01, "it goes over the others, and no words mix: {grounds:?}");
    assert_eq!(names(&s), ["Part 5", "Part 3", "Part 4", "Part 1", "Part 2"]);
    assert!(way.windows(2).all(|it| it[1] <= it[0] + 0.1), "{way:?}");
    assert!((stood - way[39] - 4.0 * 32.0).abs() < 1.0, "{stood} {way:?}");
    let steps = way.windows(2).filter(|it| it[0] - it[1] > 0.5).count();
    assert!(steps > 6, "it is seen on its way: {way:?}");
}

/// Two ask, and each is answered at its own box. The first that needs the person stands there when the list opens.
#[test]
fn an_answer_goes_to_the_one_it_was_asked_by() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.say(&format!(
        "{}{}{}say They ask.",
        start("Till", "wait"),
        start("Letter", "choose Send it, Not yet, Never"),
        start("Stock", "choose Count it, Leave it, Burn it")
    ));
    let of = thing(&s);
    s.until("both ask", |s| {
        s.window.nova.desk.helpers_of(of).iter().filter(|it| it.asks).count() == 2 && !s.all(".question").is_empty()
    });
    s.until("a card calls", |s| !s.all(".call").is_empty());
    s.window.nova.act_then_type(|d| d.view_beside(of, View::Helpers(of)));
    s.until("the first that asks", |s| !s.all(".helpers .question .pill").is_empty());
    assert_eq!(here(&s), "Letter");
    assert_eq!(s.each(".helpers .question kbd"), ["1", "2", "3"]);
    // The question stands in the line of who asks, and no card says it once more over the list.
    let says = s.each(".helpers-line .calls-you .helper-now");
    assert!(says.len() == 2 && says.iter().all(|it| !it.is_empty() && it != "Needs you"), "{says:?}");
    // Right after another one was chosen a digit does nothing: it was meant for what stood there before.
    s.run(700.0);
    assert!(s.all(".call").is_empty());
    goes(&mut s, Key::Down);
    s.until("the other", |s| here(s) == "Stock" && s.says(".helpers .question").contains("Burn it"));
    strikes(&mut s, '3');
    let asks = |s: &Screen| s.window.nova.desk.helpers_of(of).iter().filter(|it| it.asks).count();
    assert_eq!((asks(&s), s.typed(".helpers textarea.field")), (2, ""), "too soon, and it is no word either");
    s.run(600.0);
    // One wrote something there and took it back: the digit is the beginning of a sentence.
    s.types("H");
    s.backspace();
    strikes(&mut s, '1');
    assert_eq!((asks(&s), s.typed(".helpers textarea.field")), (2, "1"));
    s.backspace();
    s.press_with(s.all(".helpers .question .pill")[0], PointerButton::Primary);
    s.until("one is left", |s| asks(s) == 1);
    let name = |s: &Screen| {
        s.window.nova.desk.helpers_of(of).into_iter().find(|it| it.asks).map(|it| it.does).unwrap_or_default()
    };
    assert_eq!(name(&s), "Letter");
    // With an empty box in which nothing was written it answers.
    chooses(&mut s, "Letter");
    s.until("its question", |s| here(s) == "Letter" && s.says(".helpers .question").contains("Not yet"));
    s.run(700.0);
    strikes(&mut s, '2');
    s.until("nobody asks", |s| asks(s) == 0);
    s.until("it heard that", |s| s.each(".helpers .answered").iter().any(|it| it.contains("Not yet")));
}

/// Seen is only one whose talk stands there, and in a pane that is too low none does.
#[test]
fn one_is_seen_when_its_talk_stands_there_and_not_in_a_pane_too_low() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.window.nova.act(|d| d.focus(true));
    let (_, who) = parts(&mut s, 3);
    goes(&mut s, Key::Down);
    // From a pane with room to one in which the box covers the talk, in small steps.
    let mut cases = [0; 3];
    for step in 0..30 {
        s.window.ui.set_viewport(1600.0, 560.0 - 10.0 * step as f32, 1.0);
        s.run(100.0);
        let [talk, box_] = [".helpers-below .talk-scroll", ".helpers-below .dock"].map(|it| s.rect(s.one(it))[3]);
        let sight = talk - box_;
        let drawn = s.window.nova.desk.helpers_read().collect::<Vec<_>>();
        assert_eq!(drawn, if sight >= 48.0 { vec![who[1]] } else { vec![] }, "one sees {sight} of it");
        cases[if sight >= 48.0 { 0 } else { usize::from(sight <= 0.0) + 1 }] += 1;
    }
    assert!(cases.iter().all(|it| *it > 0), "with room, with a strip of it, and with none: {cases:?}");
}

/// Where the talk is painted, picture by picture, for as long as it is there.
fn way(s: &mut Screen) -> Vec<f32> {
    let mut all = vec![];
    for _ in 0..40 {
        s.frame_at(s.now + 1000.0 / 120.0);
        let Some(it) = s.all(".helpers-below").first().copied() else { break };
        all.push(s.window.ui.rect_now(it).raw().x);
    }
    all
}

/// In a narrow pane the list stands alone. Going to one slides it over the list, and Escape goes back, step by step.
#[test]
fn in_a_narrow_pane_one_slides_over_the_list_and_back() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(400.0, 860.0, 1.0);
    let (of, _) = parts(&mut s, 5);
    let wide = s.rect(s.one(".helpers"))[2];
    assert!(wide <= NARROW, "{wide}");
    assert!(s.all(".helpers-below").is_empty() && s.all(".helpers-all").len() == 1);
    s.press_with(s.all(".helpers-line .helper")[1], PointerButton::Primary);
    let shows = |s: &Screen| {
        let list = s.window.ui.node(s.one(".helpers-list")).style();
        list.computed.number(Property::Opacity).unwrap_or(1.0)
    };
    assert_eq!(shows(&s), 1.0, "the list stands there until it is covered");
    let comes = way(&mut s);
    assert_eq!(shows(&s), 0.0, "and is not drawn under it");
    let [there, _, its, _] = s.rect(s.one(".helpers-below"));
    assert!(comes[0] > there + 20.0 && comes.windows(2).all(|it| it[0] >= it[1]), "from the right: {comes:?}");
    assert_eq!((comes.last(), its), (Some(&there), wide));
    assert!(s.says(".helpers-head").starts_with("Part 2") && !s.says(".helpers-head").contains("5 helpers"));
    s.press(".helpers-back");
    let goes_back = way(&mut s);
    assert!(goes_back[0] < there + wide - 20.0 && goes_back.windows(2).all(|it| it[0] <= it[1]), "{goes_back:?}");
    s.run(100.0);
    assert!(s.all(".helpers-below").is_empty() && s.says(".helpers-many").contains("5 helpers"));
    s.press_with(s.all(".helpers-line .helper")[1], PointerButton::Primary);
    s.run(300.0);
    goes(&mut s, Key::Escape);
    s.run(300.0);
    assert!(s.all(".helpers-below").is_empty() && s.all(".helpers").len() == 1);
    goes(&mut s, Key::Escape);
    s.run(300.0);
    assert!(s.all(".helpers").is_empty());
    assert_eq!(s.window.nova.desk.front(), View::Thing(of));
}

/// When all are done the list says of each what it was asked and what came of it. All of them go into the box of the session
/// with one press, and nothing is sent.
#[test]
fn when_all_are_done_it_is_a_report_that_goes_into_the_talk() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (of, who) = parts(&mut s, 3);
    turns(&mut s, &who, 700, done);
    s.run(200.0);
    assert_eq!((here(&s), s.all(".helpers-came").len()), ("Part 1".into(), 0), "nothing jumps while one reads");
    goes(&mut s, Key::Escape);
    assert_eq!(s.all(".helpers-came").len(), 3);
    assert_eq!(s.each(".helpers-asked")[0], "Look at reads the till and say what is wrong there");
    assert_eq!(s.each(".helpers-says")[0], "Two places are wrong, and both are mended.");
    assert_eq!(s.says(".helpers-many b"), "3 helpers done");
    s.press("#helpers-take");
    s.run(200.0);
    assert_eq!(s.window.nova.desk.front(), View::Thing(of));
    assert_eq!(s.window.nova.desk.paper(of).files.len(), 3);
    let field = s.one(&format!("[id=\"{}\"]", box_id(of)));
    assert_eq!(s.window.ui.focused(), Some(field));
}

/// Twenty five have groups, each with its number. Those that wait are one line, and of those that are done eight have one.
#[test]
fn many_stand_in_groups() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 25);
    away(&mut s);
    turns(&mut s, &who[..1], 700, |it| it.mark = Mark::Asks);
    turns(&mut s, &who[7..13], 701, |it| it.waits = true);
    turns(&mut s, &who[13..], 702, done);
    s.run(300.0);
    assert_eq!(s.each(".helpers-group"), ["Needs you1", "At work6", "Wait for a place6", "Done12"]);
    assert_eq!(s.each(".helpers-pile .fades"), ["Part 8, Part 9, Part 10, Part 11, Part 12, Part 13"]);
    assert_eq!((names(&s).len(), s.says(".helpers .job-more")), (7 + FEW, "4 more".into()));
    let [list, all] = [".helpers-list", ".helpers"].map(|it| s.rect(s.one(it))[3]);
    assert!(list <= all / 2.0 + 0.5, "{list} of {all}");
    s.window.ui.scroll_into_view(s.one(".helpers .job-more"), stencil_ui::ScrollBlock::Nearest);
    s.press(".helpers .job-more");
    s.run(100.0);
    assert_eq!(names(&s).len(), 7 + 12);
}

/// "To all 5" is a choice in the box, and what one began to write to all of them stays there.
#[test]
fn words_to_all_are_a_choice_in_the_box() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.say(&format!("{}{}say They are at it.", start("Till", "wait"), start("Stock", "wait")));
    let of = thing(&s);
    s.until("both work", |s| s.window.nova.desk.helpers_of(of).iter().filter(|it| it.took.is_none()).count() == 2);
    s.window.nova.act_then_type(|d| d.view_beside(of, View::Helpers(of)));
    s.until("one of them", |s| here(s) == "Till");
    s.run(200.0);
    assert_eq!(s.says(".helpers-to"), "To Till");
    s.press(".helpers-to");
    s.choose("To all 2");
    s.run(200.0);
    assert!(s.all(".helpers-below").is_empty());
    s.types("Only the front");
    goes(&mut s, Key::Escape);
    s.window.nova.act_then_type(|d| d.view_beside(of, View::Helpers(of)));
    s.run(200.0);
    super::tells_all(&mut s.window.nova, of);
    s.run(200.0);
    assert_eq!(s.typed(".helpers-all textarea"), "Only the front");
    goes(&mut s, Key::Enter);
    let said = |s: &Screen, it: ThingId| s.window.nova.desk.rows(it) > 0;
    let who: Vec<_> = s.window.nova.desk.helpers_of(of).into_iter().filter_map(|it| it.thing).collect();
    s.window.nova.act(|d| d.go(View::Thing(who[0])));
    s.until("the first has it", |s| said(s, who[0]) && s.text().contains("Only the front"));
    s.window.nova.act(|d| d.go(View::Thing(who[1])));
    s.until("and the other", |s| said(s, who[1]) && s.text().contains("Only the front"));
}

/// Enter with an empty box opens the one that is looked at whole, beside its session.
#[test]
fn enter_with_an_empty_box_opens_it_whole() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 3);
    goes(&mut s, Key::Down);
    goes(&mut s, Key::Enter);
    s.run(200.0);
    assert_eq!(s.window.nova.desk.front(), View::Thing(who[1]));
}

/// `NOVA_PICTURES=<folder>`: five at work, one that asks, twenty five, all done, wide, a half and 400.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_those_who_help() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").expect("a folder for the pictures"));
    for (kind, many) in [("five", 5), ("many", 25), ("done", 5)] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1920.0, 900.0, 2.0);
        let (of, who) = parts(&mut s, many);
        away(&mut s);
        match kind {
            "done" => {
                turns(&mut s, &who, 700, done);
                super::tells_all(&mut s.window.nova, of);
            }
            "many" => {
                turns(&mut s, &who[..1], 700, |it| {
                    (it.mark, it.line) = (Mark::Asks, "May I change the prices?".into())
                });
                turns(&mut s, &who[7..13], 701, |it| it.waits = true);
                turns(&mut s, &who[13..], 702, done);
            }
            _ => turns(&mut s, &who[3..], 700, |it| (it.waits, it.line) = (true, "Waits for a place".into())),
        }
        for (wide, high) in [(1920.0, 900.0), (1440.0, 900.0), (1000.0, 800.0), (400.0, 860.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(500.0);
            s.picture(&folder.join(format!("{kind}-{wide}.png")));
        }
    }
    let mut s = Screen::new();
    s.window.ui.set_viewport(1920.0, 900.0, 2.0);
    s.say(&format!(
        "{}{}{}say They look at it.",
        start("Till", "read pay.ts\\nsay The till rounds twice.\\nrun npm test\\nwait"),
        start("Prices", "read prices.ts\\nsay The till takes the prices from this file and rounds them once more.\\nask npm run prices"),
        start("Letter", "say Two groups name the same gap.\\nwait")
    ));
    let of = thing(&s);
    s.until("one asks", |s| s.window.nova.desk.helpers_of(of).iter().any(|it| it.asks));
    s.window.nova.act_then_type(|d| d.view_beside(of, View::Helpers(of)));
    s.until("its question", |s| !s.all(".helpers .question").is_empty());
    away(&mut s);
    for (wide, high) in [(1920.0, 900.0), (1440.0, 900.0), (400.0, 860.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(400.0);
        if wide < 500.0 {
            s.picture(&folder.join("asks-400-list.png"));
            s.press_with(s.all(".helpers-line .helper")[0], PointerButton::Primary);
            s.run(400.0);
            away(&mut s);
        }
        s.picture(&folder.join(format!("asks-{wide}.png")));
    }
}

/// Going from one to the next, and one that finishes. 120 pictures a second: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "a film to look at"]
fn film_of_going_from_one_to_the_next() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").expect("a folder for the film"));
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 820.0, 2.0);
    s.window.rate.screen = 120.0;
    let (_, who) = parts(&mut s, 5);
    away(&mut s);
    for n in 0..300_usize {
        match n {
            24 | 84 => {
                s.press_with(s.all(".helpers-line .helper")[if n == 24 { 1 } else { 3 }], PointerButton::Primary)
            }
            100 => leaves(&mut s),
            150 => turns(&mut s, &who[..1], 700, done),
            220 => turns(&mut s, &who[4..], 701, |it| it.mark = Mark::Asks),
            _ => {}
        }
        s.frame_at(s.now + 1000.0 / 120.0);
        s.picture(&folder.join(format!("goes-{n:04}.png")));
    }
    assert_eq!(names(&s), ["Part 5", "Part 2", "Part 3", "Part 4", "Part 1"]);
}

/// In a narrow pane: one comes over the list and goes back. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "a film to look at"]
fn film_of_one_that_comes_over_the_list() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").expect("a folder for the film"));
    let mut s = Screen::new();
    s.window.ui.set_viewport(400.0, 700.0, 2.0);
    s.window.rate.screen = 120.0;
    parts(&mut s, 5);
    for n in 0..150_usize {
        match n {
            24 => s.press_with(s.all(".helpers-line .helper")[1], PointerButton::Primary),
            84 => s.press(".helpers-back"),
            _ => {}
        }
        s.frame_at(s.now + 1000.0 / 120.0);
        s.picture(&folder.join(format!("over-{n:04}.png")));
    }
}

/// Five write at once beside the list, and one goes from one to the next: how long a picture takes. In a release build.
#[test]
#[ignore = "a measurement"]
fn what_the_list_costs_while_five_write() {
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 2.0);
    s.window.rate.screen = 120.0;
    let (_, who) = parts(&mut s, 5);
    let mut took = vec![];
    for n in 0..1_200_usize {
        let from = std::time::Instant::now();
        if n % 4 == 0 {
            turns(&mut s, &who[n / 4 % 5..][..1], 1_000 + n as u64, |it| {
                (it.mark, it.line) = (Mark::Working { work: Work::Run }, format!("Reading page {n}"));
            });
        }
        if n % 60 == 30 {
            s.key(if n / 240 % 2 == 0 { Key::Down } else { Key::Up }, Modifiers::default());
        }
        s.frame_at(s.now + 1000.0 / 120.0);
        s.window.ui.scene(&gpu, &mut renderer);
        took.push(from.elapsed().as_secs_f64() * 1_000.0);
    }
    took.sort_unstable_by(f64::total_cmp);
    println!("PANE {:.2} ms at 95 of 100, {:.2} ms at most", took[1_140], took[1_199]);
}
>>>>>>> as-it-was
