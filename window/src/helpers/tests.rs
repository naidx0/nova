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
    assert!(s.all(".computer-sign").is_empty(), "while all are beside this one nobody has a sign");
    turns(&mut s, &[who[1]], 700, |it| it.on = mini(None));
    s.run(300.0);
    let signs = s.all(".helpers-line .helpers-on");
    assert_eq!(signs.len(), 3, "each says it as soon as one is elsewhere");
    let line = s.window.ui.closest(signs[1], ".helpers-line").unwrap();
    assert!(s.window.ui.text_content(line).contains("Part 2"));
    let drawn = s.rect(s.all(".helpers-line .computer-sign .ico")[1]);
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
    assert_eq!(title(&s, s.all(".helpers-on")[1]), "Mac mini");
    s.shot("a-helper-elsewhere");
    // In a narrow list the sign stays, with the short name behind it only where there is room.
    s.window.ui.set_viewport(480.0, 900.0, 1.0);
    s.run(400.0);
    assert_eq!(s.each(".helpers-on .computer-name")[1], "Mini");
    assert_eq!(s.rect(s.all(".helpers-line .computer-sign .ico")[1])[2], 16.0);
    s.shot("a-helper-elsewhere-narrow");
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.run(400.0);
    turns(&mut s, &[who[1]], 701, |it| it.on = mini(Some(5)));
    s.run(300.0);
    // Away it is one sign with its short name, in the place of its computer's name, and neither a word nor a second one.
    let line = s.window.ui.closest(s.one(".helpers-on.gone"), ".helpers-line").unwrap();
    let says = s.window.ui.text_content(line);
    assert!(says.contains("Part 2") && says.contains("Mini") && !says.contains("Away"), "{says}");
    let heard = s.window.ui.attr(line, "aria-label").and_then(|it| it.text().map(|it| it.into_owned()));
    assert!(heard.as_deref().is_some_and(|it| it.contains("Mini is away")), "{heard:?}");
    assert_eq!(s.all(".helpers-line .gone").len(), 1);
    s.shot("a-helper-away");
    // All of them there: each has the sign in that place, for their session is here.
    turns(&mut s, &who, 702, |it| it.on = mini(Some(5)));
    s.run(300.0);
    assert_eq!((s.all(".helpers-where").len(), s.all(".helpers-on.gone").len()), (0, 3));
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
    // It is a sign, and its name is what one hears.
    let heard = s.window.ui.attr(s.one(&button), "aria-label").and_then(|it| it.text().map(|it| it.into_owned()));
    assert_eq!((heard.as_deref(), s.says(&button).trim()), (Some("Runs on Mac mini"), ""));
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
    assert_eq!(s.each(".helpers-word"), ["Needs you", "Thinking", "Waits", "Testing", "Done"]);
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
    let says = |s: &Screen| -> Vec<_> { s.all(".helpers-on").into_iter().map(|it| title(s, it)).collect() };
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
                let it = s.window.ui.query_all_in(line, what).unwrap()[0];
                s.rect(it)
            };
            let (name, on, word) = (part(".helpers-name"), part(".helpers-on"), part(".helpers-word"));
            assert!(name[2] >= 56.0, "{wide}: the name keeps its room: {name:?}");
            assert!(on[0] >= name[0] + name[2] - 8.6 && on[0] + on[2] <= word[0], "{wide}: {on:?} before {word:?}");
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
    assert_eq!((s.all(".helpers-where").len(), s.all(".helpers-on").len()), (0, 3));
}

/// What stands under the pointer there.
fn title(s: &Screen, it: stencil_ui::NodeId) -> String {
    s.window.ui.attr(it, "title").and_then(|it| it.text().map(|it| it.into_owned())).unwrap_or_default()
}

/// Whether the words of this one go into the edge where they fade.
fn cut(s: &mut Screen, it: stencil_ui::NodeId) -> bool {
    let [x, _, w, _] = s.rect(it);
    let ui = &s.window.ui;
    let Some(text) = ui.children(it).first().copied() else { return false };
    let [from, to] = [0, ui.text_content(text).len()].map(|at| stencil_ui::TextPos::new(ui, text, at));
    ui.text_rects(from, to).iter().any(|it| it.x + it.w > x + w - 13.4)
}

/// One that only watches has the sign of the computer that it watches, with an arrow, and one at the maker of its agent a cloud.
#[test]
fn one_that_follows_and_one_in_the_cloud_say_so() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 3);
    turns(&mut s, &who[..1], 700, |it| it.follows = Some("DESKTOP".into()));
    turns(&mut s, &who[1..2], 701, |it| (it.ran, it.cloud) = (vec![], true));
    away(&mut s);
    let on: Vec<_> = s.all(".helpers-on").into_iter().map(|it| title(&s, it)).collect();
    assert!(on.contains(&"Follows DESKTOP".into()) && on.contains(&"Cloud".into()), "{on:?}");
    let line = title(&s, s.all(".helpers-line")[0]);
    assert!(line.contains("\nFollows DESKTOP\n") && line.contains("may do everything"), "{line}");
    // Its page has where it ran and what it follows, each as a sign, in the one line of its run.
    chooses(&mut s, "Part 1");
    assert_eq!((s.all(".helper-run").len(), s.all(".run-on .computer-sign").len()), (1, 2));
    assert_eq!(s.all(".run-on .follows").len(), 1);
    assert!(title(&s, s.one(".helper-run")).contains("Follows DESKTOP"));
    s.press(".helpers-back");
    s.run(400.0);
    chooses(&mut s, "Part 2");
    assert_eq!(s.all(".helper-run .run-on .in-cloud").len(), 1);
}

/// Both stand on its page, each in a line, and in the hover over its line in the list, in the order in which they ran.
#[test]
fn after_a_switch_both_models_stand_there_in_order() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 2);
    let all = || ["claude-opus-5-6", "claude-sonnet-5-6"].map(|it| ran("DESKTOP", it)).to_vec();
    turns(&mut s, &who[..1], 700, |it| it.ran = all());
    away(&mut s);
    let line = s.all(".helpers-line")[0];
    let heard = s.window.ui.attr(line, "aria-label").unwrap().text().unwrap().into_owned();
    assert!(heard.contains("Part 1") && heard.contains("Opus 5.6, then Sonnet 5.6"), "{heard}");
    let over = title(&s, line);
    assert!(
        !over.contains(", then ") && over.find("Opus 5.6 on DESKTOP") < over.find("Sonnet 5.6 on DESKTOP"),
        "{over}"
    );
    chooses(&mut s, "Part 1");
    assert_eq!(s.each(".helper-run .run-with"), ["Opus 5.6", "Sonnet 5.6"]);
    let (head, first) = (s.rect(s.one(".helpers-head")), s.rect(s.all(".helper-run")[0]));
    assert!(first[1] >= head[1] + head[3] - 0.6, "{first:?} under {head:?}");
}

/// A line says the sign of its state, the name, the agent's sign with the model, the computer by its name and when it ended. The
/// green check says "Done", so no word does, and no program's name stands where the model is known.
#[test]
fn one_that_is_done_says_its_model_its_computer_and_when() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 3);
    let now = crate::nova::now();
    let bare = || Some(Pick { agent: "claude".into(), model: None, effort: None });
    for (n, id) in who.iter().enumerate() {
        turns(&mut s, &[*id], 700 + n as u64, |it| {
            done(it);
            it.kind = nova_model::Kind::Thread { pick: bare() };
            (it.answers, it.at_it) = (None, None);
            it.ran = vec![ran("Office PC", ["claude-opus-5-6", "claude-sonnet-5-6", "claude-opus-5-6"][n])];
            (it.follows, it.cloud) = ((n == 1).then(|| "Mac mini".into()), n == 2);
            (it.made, it.touched) = (now - 40 * 60_000, now - (11 + 3 * n as i64) * 60_000);
            it.times = Default::default();
        });
    }
    // The one in the cloud wrote nothing down but what it was given.
    turns(&mut s, &who[2..], 710, |it| {
        (it.ran, it.answers) = (vec![], Some(Pick { model: Some("claude-opus-5-6".into()), ..bare().unwrap() }));
    });
    away(&mut s);
    for wide in [1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        s.still(&format!("one-line-{wide}"));
        assert_eq!(s.each(".helpers-line .model-words"), ["Opus 5.6", "Sonnet 5.6", "Opus 5.6"]);
        assert_eq!(s.each(".helpers-word"), ["", "", ""], "the green check says it");
        assert_eq!(s.each(".helpers-on .computer-name"), ["Office PC", "Office PC", "Cloud"]);
        assert_eq!(s.each(".helper-time"), ["11 min ago", "14 min ago", "17 min ago"]);
        assert!(s.all(".follows-mark").is_empty(), "no arrow at a computer");
        for line in s.all(".helpers-line") {
            let part = |s: &Screen, what: &str| s.window.ui.query_all_in(line, what).unwrap()[0];
            for (what, within) in [(".model-words", ".helpers-model"), (".computer-name", ".helpers-on")] {
                let (words, cell) = (s.rect(part(&s, what)), s.rect(part(&s, within)));
                assert!(words[1] < cell[1] + cell[3], "{wide}: {what} is there: {words:?} in {cell:?}");
            }
        }
    }
    // Under the pointer stands the time by the clock, and who hears the line is told how it ended.
    let ended = s.window.nova.desk.at_the_wall(now - 11 * 60_000);
    let time = s.all(".helpers-line .helper-time")[0];
    assert_eq!(title(&s, time), format!("Ended {ended}"));
    let heard = s.window.ui.attr(s.all(".helpers-line")[0], "aria-label").unwrap().text().unwrap().into_owned();
    assert!(heard.contains("Done") && heard.contains("Office PC"), "{heard}");
    // What it watches is still told, under the pointer.
    assert!(title(&s, s.all(".helpers-line")[1]).contains("Follows Mac mini"));
}

/// Who still works, waits for the person or failed says so in a word, as before.
#[test]
fn only_done_has_no_word() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 3);
    turns(&mut s, &who[..1], 700, done);
    turns(&mut s, &who[1..2], 701, |it| it.mark = Mark::Stopped);
    turns(&mut s, &who[2..], 702, |it| it.mark = Mark::Asks);
    away(&mut s);
    assert_eq!(s.each(".helpers-word"), ["Needs you", "Failed", ""]);
}

/// Opened it is like every session: its name, and then the talk. Each run is one quiet line in it, where it began.
#[test]
fn an_opened_helper_has_no_table_and_a_quiet_line_where_each_run_began() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 2);
    turns(&mut s, &who[..1], 700, |it| {
        done(it);
        it.ran = ["claude-opus-5-6", "claude-sonnet-5-6"].map(|it| ran("Office PC", it)).to_vec();
        for (ran, at) in it.ran.iter_mut().zip([2, 5]) {
            (ran.at, ran.lies) = (at, Some(nova_model::Lies::Project));
            (ran.pick.effort, ran.rights) = (Some("high".into()), Some(nova_model::Rights::Asks));
        }
    });
    let me = |text: &str| {
        let (by, sent) = (nova_model::Who::Me, nova_model::Sent::Taken);
        let (pick, files, answers, chosen) = (None, vec![], vec![], vec![]);
        Body::Said(nova_model::Said { by, text: text.into(), files, pick, sent, answers, left_out: false, chosen })
    };
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let next = Pick { agent: "claude".into(), model: Some("claude-sonnet-5-6".into()), effort: None };
    away(&mut s);
    chooses(&mut s, "Part 1");
    // One millisecond lies between them, so the first run began before the second of these and the next one before the fifth.
    hears_in(
        &mut s,
        who[0],
        [me("Mend it"), words("One"), words("Two"), me("And now?"), Body::Speaks(next), words("Three")],
    );
    for wide in [1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        s.still(&format!("opened-{wide}"));
        assert!(s.all(".helpers-how, .helper-run, .helpers-head .helpers-model").is_empty());
        assert_eq!(s.says(".helpers-head").trim(), "Part 1");
        let lines = s.all(".helpers-talk .began-run");
        let says: Vec<_> = lines.iter().map(|it| s.window.ui.text_content(*it)).collect();
        assert_eq!(says, ["Opus 5.6 on Office PC, in shop", "Sonnet 5.6 on Office PC, in shop"]);
        assert!(title(&s, lines[0]).contains("Asks before commands"), "{}", title(&s, lines[0]));
        // Between the words of the person and the first of the agent.
        let y = |s: &mut Screen, it| s.rect(it)[1];
        let (mine, answers) = (s.all(".helpers-talk .row-mine"), s.all(".helpers-talk .row-answer .md"));
        let [first, second] = [0, 1].map(|n| y(&mut s, lines[n]));
        assert!(y(&mut s, mine[0]) < first && first < y(&mut s, answers[0]), "{wide}");
        assert!(y(&mut s, mine[1]) < second && second < y(&mut s, answers[2]), "{wide}");
        // It says what the line about another model would, so that one is not there.
        assert!(s.all(".helpers-talk .speaks").into_iter().all(|it| s.rect(it)[3] == 0.0), "{wide}");
    }
    s.press(".helpers-back");
    s.run(400.0);
}

/// A session of the person's own says nothing of it, as before.
#[test]
fn a_session_of_ones_own_has_no_line_for_its_runs() {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    assert!(!s.window.nova.desk.thing(thing(&s)).unwrap().ran.is_empty());
    assert!(s.all(".began-run").is_empty());
}

/// The name comes first. Each is whole while anything beside it can still give way, and the name of a computer stands beside its
/// sign only behind that. With the keys the line that one is at has it too.
#[test]
fn names_are_whole_and_where_it_runs_is_a_sign() {
    const NAMES: [&str; 3] = ["Mends the rounding", "Watches the release", "Writes the letter"];
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 3);
    let more = |it: &mut Thing, n: usize| {
        done(it);
        it.name = NAMES[n].into();
        it.ran = vec![ran("Office PC", "claude-sonnet-5-6")];
        it.answers = Some(Pick { agent: "claude".into(), model: Some("Claude Code".into()), effort: None });
        (it.follows, it.cloud) = ((n == 1).then(|| "Office PC".into()), n == 2);
    };
    for (n, id) in who.iter().enumerate() {
        turns(&mut s, &[*id], 700 + n as u64, |it| more(it, n));
    }
    away(&mut s);
    for wide in [1600.0, 1440.0, 1200.0, 860.0, 480.0, 400.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        s.still(&format!("names-first-{wide}"));
        // The line that the keyboard is at has the name anyway.
        for line in s.all(".helpers-line:not(:focus-visible)") {
            let part = |s: &Screen, what: &str| s.window.ui.query_all_in(line, what).unwrap()[0];
            let name = part(&s, ".helpers-name");
            let says = s.window.ui.text_content(name);
            assert!(!cut(&mut s, name), "{wide}: {says} is whole in {:?}", s.rect(name));
            let model = part(&s, ".helpers-model .model-words");
            assert_eq!(s.window.ui.text_content(model), "Claude Code");
            let ([x, y, w, h], words) = (s.rect(part(&s, ".helpers-model")), s.rect(model));
            let (seen, whole) = (words[1] < y + h, words[0] + words[2] <= x + w + 0.6);
            assert!(!seen || whole, "{wide}: the model is whole or not there: {words:?} in {:?}", [x, y, w, h]);
            assert!(seen || ![1440.0, 480.0].contains(&wide), "{wide}: it has the room that is there");
            let sign = part(&s, ".helpers-on .computer-sign");
            let (sign, on) = (s.rect(sign), s.rect(part(&s, ".helpers-on")));
            assert!(sign[2] >= 14.0 && sign[1] < on[1] + on[3], "{wide}: {says} has its sign: {sign:?} in {on:?}");
            // Its name is there as a whole or not at all.
            let called = s.rect(part(&s, ".helpers-on .computer-name"));
            let seen = called[1] < on[1] + on[3];
            assert!(!seen || called[0] + called[2] <= on[0] + on[2] + 8.6, "{wide}: {called:?} in {on:?}");
            assert!(!seen || wide > 480.0, "{wide}: {says}: {called:?} in {on:?}");
        }
        let all = s.all(".helpers-on .computer-sign");
        let all: Vec<_> = all.into_iter().map(|it| s.rect(it)[0]).collect();
        assert!(all.len() == 3 && all.iter().all(|it| (it - all[0]).abs() < 0.1), "{wide}: one column: {all:?}");
    }
    let all = s.all(".helpers-on");
    let says: Vec<_> = all.iter().map(|it| title(&s, *it)).collect();
    assert_eq!(says, ["Office PC", "Follows Office PC", "Cloud"]);
    assert_eq!((s.all(".helpers-on .follows").len(), s.all(".helpers-on .in-cloud").len()), (1, 1));
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    let first = s.all(".helpers-line")[0];
    s.window.ui.focus(first);
    goes(&mut s, Key::Down);
    let line = s.all(".helpers-line")[1];
    assert_eq!(s.window.ui.focused(), Some(line));
    let on = s.rect(s.all(".helpers-on")[1]);
    let called = s.rect(s.all(".helpers-on .computer-name")[1]);
    assert!(called[1] < on[1] + on[3] && called[0] + called[2] <= on[0] + on[2] + 8.6, "{called:?} in {on:?}");
    s.still("names-first-keys");
    // Also where the name of the computer takes its room, the model is whole or only its sign is there.
    for at in [1, 2] {
        for wide in [1440.0, 860.0, 480.0, 400.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            s.run(400.0);
            assert_eq!(s.window.ui.focused(), Some(s.all(".helpers-line")[at]));
            let (cell, words) = (s.all(".helpers-line .helpers-model")[at], s.all(".helpers-line .model-words")[at]);
            let ([x, y, w, h], words) = (s.rect(cell), s.rect(words));
            let seen = words[1] < y + h;
            assert!(!seen || words[0] + words[2] <= x + w + 0.6, "{wide}: {words:?} in {:?}", [x, y, w, h]);
            // "Cloud" is short, and only its own room is taken.
            assert!(seen || at == 1 || wide != 1440.0, "{wide}: {words:?} in {:?}", [x, y, w, h]);
            let sign = s.rect(s.all(".helpers-line .helpers-model .ico")[at]);
            assert!(sign[1] >= y && sign[1] + sign[3] <= y + h, "{wide}: its sign stays: {sign:?}");
        }
        goes(&mut s, Key::Down);
    }
}

/// One line for each time, in the size of the list: signs, the folder or the branch, when it began and how long it took. What is
/// as it was the time before is not said again.
#[test]
fn the_page_of_a_helper_has_one_line_of_signs_for_each_run() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 2);
    let now = s.window.nova.desk.now();
    turns(&mut s, &who[..1], 700, |it| {
        done(it);
        let all = ["claude-opus-5-6", "claude-sonnet-5-6", "claude-sonnet-5-6"].map(|it| ran("DESKTOP", it));
        it.ran = all.to_vec();
        for (n, ran) in it.ran.iter_mut().enumerate() {
            ran.at = now - (30 - 10 * n as i64) * 60_000;
            (ran.lies, ran.rights) = (Some(nova_model::Lies::Project), Some(nova_model::Rights::Asks));
        }
        it.ran[2].folder = format!("/nova/copies/{}", it.id);
        it.ran[2].lies = Some(nova_model::Lies::Copy);
        (it.branch, it.touched) = (Some("fix/rounding".into()), now - 60_000);
        it.times = Default::default();
    });
    away(&mut s);
    s.run(600.0);
    chooses(&mut s, "Part 1");
    for wide in [1440.0, 860.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        s.still(&format!("runs-{wide}"));
        let lines = s.all(".helper-run");
        assert_eq!(lines.len(), 3, "{:?}", s.window.nova.desk.thing(who[0]).unwrap().ran);
        let has = |what: &str| -> Vec<bool> {
            lines.iter().map(|it| !s.window.ui.query_all_in(*it, what).unwrap().is_empty()).collect()
        };
        assert_eq!(has(".run-with .ico"), [true, true, false], "the agent with its model");
        assert_eq!(has(".run-on .computer-sign"), [true, false, false]);
        assert_eq!(has(".run-in .ico"), [true, false, true]);
        assert_eq!(has(".run-may .ico"), [true, false, false]);
        let texts = |what: &str| s.each(what);
        assert_eq!(texts(".run-with"), ["Opus 5.6", "Sonnet 5.6", ""]);
        assert_eq!(texts(".run-in"), ["shop", "", "fix/rounding"]);
        assert_eq!(texts(".run-took"), ["10 min", "10 min", "9 min"]);
        assert!(texts(".run-began").iter().all(|it| it.contains(':')), "{:?}", texts(".run-began"));
        for (n, line) in lines.iter().enumerate() {
            let rect = s.rect(*line);
            assert!(rect[3] < 30.0, "{wide}: one line: {rect:?}");
            let took = s.rect(s.all(".run-took")[n]);
            assert!(took[0] + took[2] <= rect[0] + rect[2] + 0.6, "{wide}: {took:?} in {rect:?}");
        }
        for what in [".run-on", ".run-in", ".run-may", ".run-began"] {
            let all: Vec<_> = s.all(what).into_iter().map(|it| s.rect(it)[0]).collect();
            assert!(all.iter().all(|it| *it == all[0]), "{wide}: {what} in one column: {all:?}");
        }
        for text in s.all(".run-with .fades, .run-in .fades") {
            assert!(!cut(&mut s, text), "{wide}: {} is whole", s.window.ui.text_content(text));
        }
    }
    // Under the pointer and for who hears it, each line says all of it.
    for it in s.all(".helper-run") {
        for says in ["title", "aria-label"] {
            let says = s.window.ui.attr(it, says).unwrap().text().unwrap().into_owned();
            assert!(
                ["Claude Code", "DESKTOP, Windows", "Asks before commands"].iter().all(|it| says.contains(it)),
                "{says}"
            );
        }
    }
}

/// The name, and one short line for each run with what the signs do not say. Who hears it is told all of it.
#[test]
fn under_the_pointer_each_run_is_one_short_line() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 2);
    let now = s.window.nova.desk.now();
    let runs = |s: &mut Screen, rev, many: usize| {
        turns(s, &who[..1], rev, |it| {
            done(it);
            it.ran = (0..many).map(|n| ran("Office PC", ["claude-opus-5-6", "claude-sonnet-5-6"][n % 2])).collect();
            for (n, ran) in it.ran.iter_mut().enumerate() {
                ran.at = now - (many - n) as i64 * 10 * 60_000;
                (ran.lies, ran.rights) = (Some(nova_model::Lies::Project), Some(nova_model::Rights::Asks));
                ran.pick.effort = Some("high".into());
            }
            it.ran[many - 1].folder = format!("/nova/copies/{}", it.id);
            it.ran[many - 1].lies = Some(nova_model::Lies::Copy);
            it.ran[many - 1].rights = Some(nova_model::Rights::Reads);
            (it.branch, it.touched, it.times) = (Some("fix/rounding".into()), now - 4 * 60_000, Default::default());
        });
        away(s);
        s.run(600.0);
        let at = names(s).iter().position(|it| it == "Part 1").unwrap();
        let line = s.all(".helpers-line")[at];
        (title(s, line), s.window.ui.attr(line, "aria-label").unwrap().text().unwrap().into_owned())
    };
    let (over, heard) = runs(&mut s, 700, 2);
    let (_, lines) = over.split_once('\n').unwrap();
    assert_eq!(
        lines,
        "Opus 5.6 on Office PC, in shop, 10 min\nSonnet 5.6 on Office PC, on fix/rounding, only reads, 6 min"
    );
    let all = [
        "Claude Code, Opus 5.6, High",
        "Office PC, Windows",
        "Folder shop",
        "Asks before commands",
        "Its own copy",
        "Began",
    ];
    for it in all {
        assert!(heard.contains(it), "{it} is heard: {heard}");
    }
    let (over, heard) = runs(&mut s, 701, 6);
    let lines: Vec<_> = over.lines().skip(1).collect();
    assert_eq!(lines.len(), 4, "{over}");
    assert!(lines[2].contains("on fix/rounding") && lines[3] == "and 3 before", "{over}");
    assert_eq!(heard.matches("Began").count(), 6, "{heard}");
}

/// Also when it ran on another day, and when the names are in capitals: all of it is whole, and the day is said once.
#[test]
fn a_run_of_another_day_and_a_name_in_capitals_are_whole() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 2);
    let now = s.window.nova.desk.now();
    turns(&mut s, &who, 700, |it| {
        done(it);
        it.name = if it.id == who[0] { "MENDS THE ROUNDING" } else { "WATCHES WWW" }.into();
        it.ran = ["claude-opus-5-6", "claude-sonnet-5-6"].map(|it| ran("DESKTOP", it)).to_vec();
        for (n, ran) in it.ran.iter_mut().enumerate() {
            // Both on one day, whatever time it is now.
            ran.at = now - now.rem_euclid(86_400_000) - (36 * 60 - 10 * n as i64) * 60_000;
            ran.pick.effort = Some("high".into());
        }
        it.branch = Some("fix/rounding".into());
    });
    away(&mut s);
    s.run(600.0);
    for name in s.all(".helpers-name") {
        assert!(!cut(&mut s, name), "{}", s.window.ui.text_content(name));
    }
    for (on, name) in s.all(".helpers-on").into_iter().zip(s.all(".helpers-on .computer-name")) {
        let (on, name) = (s.rect(on), s.rect(name));
        assert!(name[1] > on[1] + on[3] || name[0] + name[2] <= on[0] + on[2] + 0.6, "{name:?} in {on:?}");
    }
    chooses(&mut s, "MENDS THE ROUNDING");
    for wide in [1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        s.still(&format!("runs-another-day-{wide}"));
        for text in s.all(".run-with .fades, .run-in .fades") {
            assert!(!cut(&mut s, text), "{wide}: {} is whole", s.window.ui.text_content(text));
        }
    }
    let began = s.each(".run-began");
    assert!(began[0].contains(' ') && !began[1].contains(' '), "{began:?}");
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
                "Waits" => "wait",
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

/// `NOVA_PICTURES=<folder>`: three helpers and the pages of each, with the same rows in every version. A Nova of before does not
/// know what stands more in them, and leaves it out.
#[test]
#[ignore = "pictures to look at"]
fn photos_of_who_helps() {
    use serde_json::{Value, json};
    for look in ["night", "ultra"] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.window.nova.act(|d| _ = d.set("frame", look));
        let (_, who) = parts(&mut s, 3);
        let now = s.window.nova.desk.now();
        let host = |name: &str, system: &str| json!({"id": uuid::Uuid::from_u128(name.len() as u128), "name": name, "system": system, "version": "0.0.10"});
        let ran = |ago: i64, model: &str, folder: &str, lies: &str| {
            json!({"at": now - ago * 60_000, "host": host("DESKTOP", "windows"), "folder": folder, "lies": lies, "rights": "asks",
                "pick": {"agent": "claude", "model": model, "effort": "high"}})
        };
        let own = format!("C:\\nova\\copies\\{}", who[0].0);
        let more = [
            json!({"name": "Prices", "branch": "naid/prices", "ran": [ran(42, "claude-opus-5-6", "C:\\work\\shop", "project"), ran(17, "claude-sonnet-5-6", &own, "copy")]}),
            json!({"name": "Release", "follows": "DESKTOP", "ran": [ran(9, "claude-sonnet-5-6", "C:\\work\\shop", "project")]}),
            json!({"name": "Letter", "cloud": true, "ran": []}),
        ];
        for (n, more) in more.into_iter().enumerate() {
            turns(&mut s, &who[n..=n], 700 + n as u64, |it| {
                let mut row = serde_json::to_value(&*it).unwrap();
                let Value::Object(more) = more.clone() else { unreachable!() };
                row.as_object_mut().unwrap().extend(more);
                *it = serde_json::from_value(row).unwrap();
                it.answers =
                    Some(Pick { agent: "claude".into(), model: Some("claude-sonnet-5-6".into()), effort: None });
                done(it);
            });
        }
        for wide in [1440.0, 480.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(500.0);
            away(&mut s);
            s.still(&format!("helpers-{look}-{wide}-list"));
            for name in ["Prices", "Release", "Letter"] {
                chooses(&mut s, name);
                away(&mut s);
                s.run(400.0);
                s.still(&format!("helpers-{look}-{wide}-{name}"));
                s.press(".helpers-back");
                s.run(500.0);
            }
        }
    }
}

/// A helper is a session: its line is taken as a row of the list is, and a press still goes to it.
#[test]
fn a_helper_is_taken_from_its_line_and_stands_beside() {
    let mut s = Screen::new();
    let (_, who) = parts(&mut s, 2);
    let line = s.all(".helpers-line")[0];
    let from = s.middle(line);
    let pane = s.one(".pane.on");
    let [x, y, w, h] = s.rect(pane);
    s.pulls(from, (x + w * 0.97, y + h * 0.5));
    s.run(400.0);
    assert_eq!(s.all(".pane").len(), 3, "the session, the list of its helpers, and this one");
    let there = s.window.nova.desk.tab().unwrap().panes().iter().map(|it| it.view.thing()).collect::<Vec<_>>();
    assert!(who.iter().any(|it| there.contains(&Some(*it))), "{there:?}");
}

/// Without a hand too, by the keys: it opens, or another session gets it.
#[test]
fn a_helper_is_given_by_the_keys_of_its_line() {
    let mut s = Screen::new();
    let (_, who) = parts(&mut s, 2);
    let line = s.all(".helpers-line")[0];
    s.window.ui.focus(line);
    s.key(Key::F(10), Modifiers { shift: true, ..Modifiers::default() });
    s.run(300.0);
    assert_eq!(s.each(".pop:not(.closing) .mi"), ["Open", "Give to\u{2026}"]);
    s.choose("Give to\u{2026}");
    s.run(300.0);
    let first = s.each(".pop:not(.closing) .mi").remove(0);
    s.choose(&first);
    s.run(300.0);
    let said = s.window.nova.note().unwrap_or_default().to_owned();
    assert_eq!(said, format!("Given to {first}"));
    assert!(who.iter().all(|it| s.window.nova.desk.paper(*it).files.is_empty()), "not to itself");
}
