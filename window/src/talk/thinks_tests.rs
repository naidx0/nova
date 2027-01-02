//! What the agent thinks, while it does and when it is over.

use nova_desk::Round;

use super::tests::{later, opens_work, thing};
use crate::tests::Screen;

/// Two thoughts with work between them, as Claude and Codex send theirs: word by word, and with a bold first line.
const TURN: &str = "ponder The rows come **twice**, so somebody asks for them twice. It is either the reader in `src/till/orders.ts` or whoever calls it. The reader keeps no list, so a second call reads all of them again and adds them behind the first ones.\\n\\n\\n\\nI look at the reader first, then at its tests, and only then at the page that shows them.\nread src/till/orders.ts\nsleep 500\nponder **Asking once is enough**\\n\\nThe page asks when it opens and once more when its size is known.\nsleep 900\nran npm test => 12 passed\nsleep 500\nsay The page asked twice, and now it asks once.";

fn ends(s: &Screen) -> bool {
    s.window.nova.desk.button(thing(s)) == Round::Rests
}

/// Like `Screen::until`, with as much time gone in there as here. A thought opens by the clock of the window and is over by that of
/// the engine: where pictures take long, the window's would fall behind, and the thought would be over before it opens.
fn in_time(s: &mut Screen, what: &str, so: impl Fn(&Screen) -> bool) {
    let (from, start) = (std::time::Instant::now(), s.now);
    while !so(s) {
        assert!(s.keeps_time(from, start) < 20_000.0, "never: {what}\n{}", s.text());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn a_thought_reads_like_an_answer() {
    let mut s = Screen::new();
    s.say(&format!("{}\nhold\nread b.ts", TURN.lines().next().unwrap()));
    s.until("all of it", |s| s.says(".told-thought.live").contains("page that shows them"));
    let says = s.says(".told-thinks");
    assert!(!says.contains(['`', '*']), "raw marks: {says}");
    assert!(s.says(".told-thinks .link-to").contains("orders.ts"), "a file is a link: {says}");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it is over", ends);
    later(&mut s);
    opens_work(&mut s);
    assert!(s.says(".told-thought").starts_with("The rows come twice"), "its line says what it was about");
    let whole = s.says(".told-thinks");
    assert!(whole.contains("page that shows them") && !whole.contains(['`', '*']), "raw marks: {whole}");
    assert!(s.says(".told-thought .link-to").contains("orders.ts"));
}

/// What it thought is words. The sign before a line says what was done, and nothing was.
#[test]
fn a_thought_that_stands_alone_has_no_sign() {
    let mut s = Screen::new();
    s.say("think The rows come twice.\nsay I look at the reader.\nwait");
    s.until("what it says", |s| s.says(".row-answer").contains("the reader"));
    s.run(500.0);
    assert_eq!(s.each(".told-thinks"), ["The rows come twice."], "{}", s.text());
    assert!(s.all(".told-thought .ico, .row-work .work-line > .ico").is_empty(), "{}", s.text());
}

/// Told by a person, 27 December: they asked something while it worked, and the answer stood grey among its thoughts.
/// Claude Code sends both alike, and says a moment later which was for them.
#[test]
fn what_it_says_between_two_steps_reads_like_an_answer() {
    let mut s = Screen::new();
    s.say("think They ask what we do, so I say it first.\nnotes We work on the **till**, and `src/till/orders.ts` is next.\nread src/till/orders.ts\nthink Where are the prices?\nhold\nsay All of it is done.");
    s.until("the next thought", |s| s.says(".told-thought.live").contains("Where are the prices"));
    s.run(300.0);
    let said = s.says(".told-name");
    assert_eq!(said, "We work on the till, and src/till/orders.ts is next.");
    let grey = s.each(".told-thinks");
    assert_eq!(grey, ["Where are the prices?"], "the one before is in the fold (99, #743)");
    let colour =
        |s: &Screen, it: &str| s.window.ui.node(s.one(it)).style().computed.color(stencil_ui::css::Property::Color);
    let (bright, dim) = (colour(&s, ".told-name p"), colour(&s, ".told-thought.live"));
    assert_ne!(bright, dim);
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it is over", ends);
    // Its work goes into one line when one comes back later. In there it is the head of what came under it, in its own words (#755, number 182).
    later(&mut s);
    assert_eq!(s.each(".answer"), ["All of it is done."]);
    assert_ne!(colour(&s, ".row-answer p"), dim, "nothing that is said to a person is grey");
    opens_work(&mut s);
    assert_eq!(
        (s.each(".told-chapter").len(), s.says(".told-name").starts_with("We work on the till")),
        (1, true),
        "{}",
        s.text()
    );
    assert_eq!(colour(&s, ".told-name p"), bright);
}

/// What a person sees who asks something in the middle of the work: as it goes, when it is over, and that opened.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_it_says_between_two_steps() {
    let steps = "say I look why an order is sent twice.\nread src/till/orders.ts, src/till/send.ts\nran npm test => 2 failed\nthink The rows come twice, so somebody asks for them twice. It is either the reader or whoever calls it.\nread src/till/orders.test.ts\nran npm run build => built in 4 s\n";
    let answer = "think They ask what we do. The build still runs, so I answer now, briefly, and go on with the check behind it.\nnotes We are on step 3 of 7: an order that is sent twice is now counted once. **14 of 16 tests pass**, and I look at the last two while the build runs.\nread src/till/prices.ts\nran npm test => 14 passed\nthink The two that are left ask for a price that nobody has set. I look at where it comes from.\n";
    for dark in ["night", "ultra"] {
        let mut s = Screen::new();
        assert!(s.window.nova.act(|d| d.set("frame", dark)) || dark == "night");
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.say(&format!("{steps}{answer}hold\nsay An order is counted once now, and all 16 tests pass."));
        s.until("the thought behind it", |s| s.says(".told-thought.live").contains("nobody has set"));
        let sizes = [(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0)];
        s.shots(&format!("notes-{dark}-now"), &sizes, 500.0);
        std::fs::write(s.folder().join("go"), "").unwrap();
        s.until("it is over", ends);
        s.shots(&format!("notes-{dark}-over"), &sizes, 500.0);
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        // What is in sight when it is over stays unfolded.
        if !s.all(".took").is_empty() {
            s.press(".took");
        }
        s.shots(&format!("notes-{dark}-open"), &sizes, 500.0);
    }
}

/// "Thoughts stream whole, quiet and grey, in their place between the steps" (LEAD, #730): each where it came, and there it stays
/// when something newer comes. Nothing over it comes down when a thought ends, a step begins, the next thought comes or the answer
/// starts.
#[test]
fn thoughts_stream_where_they_came_and_move_nothing() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 520.0, 1.0);
    let before = "say One.\nread a.ts\nsay Two.\nread b.ts\nsay Three.\nread c.ts\nsay Four.\nread d.ts\nsay Five.\n";
    s.say(&format!("{before}{TURN}"));
    in_time(&mut s, "a thought", |s| !s.all(".told-thought").is_empty());
    // The parts before it are folded, and what stands over one that folds comes down (99, #743). This one is open.
    let five = s.all(".row-heads").into_iter().find(|it| s.window.ui.text_content(*it).contains("Five.")).unwrap();
    let mut stood = f32::INFINITY;
    let (mut saw, mut came) = (vec![], vec![]);
    let (from, start) = (std::time::Instant::now(), s.now);
    while !ends(&s) || s.says(".row-answer:last-child").is_empty() {
        assert!(s.keeps_time(from, start) < 30_000.0, "never over: {}", s.text());
        std::thread::sleep(std::time::Duration::from_millis(5));
        let y = s.rect(five)[1];
        let rows: Vec<_> = s
            .all(".talk-row")
            .into_iter()
            .rev()
            .take(4)
            .map(|it| (s.window.ui.text_content(it), s.rect(it)[3]))
            .collect();
        came.push((y - stood, s.says(".talk-now"), rows));
        stood = y;
        assert!(s.all(".told-thought.live").len() < 2, "two at once");
        let says = s.says(".told-thought.live");
        for it in ["The rows come", "Asking once is enough"] {
            if says.contains(it) && saw.last() != Some(&it) {
                saw.push(it);
            }
        }
    }
    assert_eq!(saw, ["The rows come", "Asking once is enough"], "each thought was seen in its time");
    let down = came.iter().position(|it| it.0.is_finite() && it.0 > 0.6);
    assert!(down.is_none(), "what one reads came down: {:#?}", down.map(|at| &came[at.saturating_sub(1)..=at]));
    s.run(600.0);
    let all = s.says(".talk-rows");
    let mut at = 0;
    for next in ["Five.", "The rows come", "orders.ts", "Asking once", "Run tests", "The page asked twice"] {
        let from = all[at..].find(next);
        assert!(from.is_some(), "{next} stands where it came: {all}");
        at += from.unwrap();
    }
}

/// "One that is over with more than six lines shows its first six and more" (#730). It goes there from its lower edge, and what
/// comes under it goes along with that edge.
#[test]
fn what_is_over_goes_to_six_lines_and_the_words_under_it_follow() {
    for wide in [860.0, 1440.0] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, 1100.0, 1.0);
        let long = "It asks once more, and then again. ".repeat(40);
        s.say(&format!("think {long}\nsleep 6000\nsay The list asks twice.\nhold\nread a.ts\nsay So it is."));
        in_time(&mut s, "all of it", |s| s.says(".told-thinks").matches("then again").count() == 40);
        s.run(300.0);
        let place = s.one(".told-thinks");
        let [x, y, _, high] = s.rect(place);
        assert!(high > 7.0 * 22.0, "whole while it comes: {high}");
        s.until("something newer", |s| s.all(".told-thought.live").is_empty());
        let mut ways = vec![];
        for _ in 0..60 {
            s.run(8.0);
            let now = s.rect(place);
            assert!((now[0] - x).abs() < 0.6 && (now[1] - y).abs() < 0.6, "it stays where it stood: {y} to {now:?}");
            let words = s.all(".row-answer").last().map(|it| s.rect(*it)[1]);
            ways.push((now[1] + now[3], words));
        }
        assert!((s.rect(place)[3] - 132.0).abs() < 1.0, "six lines: {:?}", s.rect(place));
        assert!(ways.windows(2).filter(|it| it[0].0 - it[1].0 > 0.1).count() > 5, "on its way: {ways:?}");
        assert!(ways.windows(2).all(|it| it[1].0 <= it[0].0 + 0.1), "never down: {ways:?}");
        let off: Vec<_> = ways.iter().filter_map(|it| Some(it.1? - it.0)).collect();
        assert!(off.len() > 20 && off.iter().all(|it| (it - off[off.len() - 1]).abs() < 1.5), "they follow: {off:?}");
        // With the rest it goes into the line of its turn.
        std::fs::write(s.folder().join("go"), "").unwrap();
        s.until("it is over", ends);
        s.run(300.0);
        assert!(s.all(".told-thought:not(.bye)").is_empty(), "the next step has its place (99): {}", s.text());
        later(&mut s);
        assert!(s.all(".told-thought").is_empty(), "{}", s.text());
        opens_work(&mut s);
        assert!(s.says(".told-thought").contains("It asks once more"), "{}", s.text());
    }
}

/// The film of Codex, 28 December: "Ran  rg -n roundCents src  1 line" lost its colours, its gap and its figure when the
/// thought after it went in. Nobody had touched it.
#[test]
fn a_step_stays_to_the_dot_when_a_thought_goes_in() {
    for wide in [860.0, 1440.0] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, 760.0, 1.0);
        let long = "It asks once more, and then again. ".repeat(6);
        s.say(&format!("ran rg -n roundCents src => 1 line\nsleep 400\nthink {long}\nsleep 1200\nhold\nrun npm test\nsleep 4000\nsay So it is."));
        s.until("it is open", |s| s.all(".told-thought").len() == 1);
        s.run(400.0);
        let looks = |s: &mut Screen| -> Vec<(String, [f32; 4], String)> {
            // It is done, and stands there in the same words as one of the last three (#755, number 182).
            let line = s.all(".told-does")[0];
            std::iter::once(line)
                .map(|it| {
                    let colour = s.window.ui.node(it).style().computed.color(stencil_ui::css::Property::Color);
                    let [x, y, w, h] = s.rect(it);
                    (s.window.ui.text_content(it), [x, y, w, h], format!("{colour:?}"))
                })
                .collect()
        };
        let was = looks(&mut s);
        assert!(
            was[0].0 == "Search the project" && !was[0].0.contains("exit 0"),
            "that it went well is not said: {was:?}"
        );
        for _ in 0..40 {
            assert_eq!(looks(&mut s), was, "while it thinks, at {wide}");
            s.run(8.0);
        }
        std::fs::write(s.folder().join("go"), "").unwrap();
        s.until("something newer", |s| s.all(".told-now:not(.bye)").len() == 2);
        // Only the newest is bright.
        let stands = |all: Vec<(String, [f32; 4], String)>| all.into_iter().map(|it| (it.0, it.1)).collect::<Vec<_>>();
        for _ in 0..40 {
            assert_eq!(stands(looks(&mut s)), stands(was.clone()), "at {wide}");
            s.run(8.0);
        }
        // The line of its work opens into both.
        s.until("it is over", ends);
        later(&mut s);
        opens_work(&mut s);
        assert!(s.each(".told-what").contains(&"Search the project".to_owned()), "{}", s.text());
        assert!(s.says(".told-thought").contains("It asks once more"), "{}", s.text());
    }
}

/// "Every step stays, and everything that happens streams" (#730): also one that is over in a moment stands where it came.
#[test]
fn a_short_thought_has_its_place_as_well() {
    let mut s = Screen::new();
    s.say(
        "think Where is it? In the list.\nsleep 250\nsay I look there.\nread a.ts, b.ts\nsleep 1200\nthink It is there. I take it.\nhold",
    );
    s.until("the second one", |s| s.says(".told-thought.live").contains("I take it."));
    // "The thought has one place. The next one takes its turn there, all of them are in the fold" (99, #743).
    assert_eq!(s.each(".told-thinks"), ["It is there. I take it."]);
}

/// What the person opened stays open when a step comes, and when it speaks. It is in the line of its work once one comes back.
#[test]
fn a_thought_that_was_opened_stays_open() {
    let mut s = Screen::new();
    let long = "It asks once more, and then again. ".repeat(40);
    s.say(&format!("read 0.ts\nthink {long}The end.\nread a.ts\nedit 1.ts one\nread 2.ts\nhold\nedit b.ts one\nsleep 1500\nsay Good."));
    // It is in the line that counts with the step before it, and that is opened first (#755, number 182).
    s.until("it is over", |s| s.text().contains("2.ts") && !s.all(".told-quiet").is_empty());
    s.run(500.0);
    s.press(".told-quiet");
    s.run(500.0);
    let high = |s: &mut Screen| s.rect(s.one(".told-thinks"))[3];
    assert!((high(&mut s) - 132.0).abs() < 1.0, "six lines: {}", high(&mut s));
    s.press(".told-thought");
    s.run(500.0);
    let open = high(&mut s);
    assert!(open > 7.0 * 22.0, "all of it: {open}");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("something newer", |s| s.says(".talk-rows").contains("b.ts"));
    s.run(400.0);
    assert!((high(&mut s) - open).abs() < 0.6);
    s.until("its words", |s| s.says(".answer").contains("Good.") && ends(s));
    s.run(400.0);
    assert!((high(&mut s) - open).abs() < 0.6, "nothing folds at the end: {}", s.text());
    // What one opened stays open until one leaves.
    let it = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.go(nova_desk::View::Control));
    s.run(300.0);
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(it)));
    s.run(400.0);
    assert!(s.all(".told-thought").is_empty(), "{}", s.text());
    opens_work(&mut s);
    assert!(s.says(".told-thought").contains("The end."), "{}", s.text());
}

/// Who reads further up sees nothing move, whatever goes on at the end.
#[test]
fn a_thought_that_goes_moves_nothing_for_who_reads_further_up() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 480.0, 1.0);
    let before: String = (0..14).map(|n| format!("say Part {n} is right.\nread {n}.ts\n")).collect();
    let long = "It asks once more, and then again. ".repeat(12);
    s.say(&format!("{before}think {long}\nhold\nsay So.\nread a.ts, b.ts\nsleep 400\nsay All of it is done."));
    s.until("it is open", |s| s.all(".told-thought").len() == 1);
    s.run(600.0);
    s.wheel(".talk-scroll", -300.0);
    s.run(600.0);
    let top = s.rect(s.one(".talk-scroll"))[1];
    let reads = s.all(".row-heads").into_iter().find(|it| s.rect(*it)[1] > top + 20.0).unwrap();
    let y = s.rect(reads)[1];
    std::fs::write(s.folder().join("go"), "").unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !ends(&s) {
        assert!(std::time::Instant::now() < end, "never over");
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let now = s.rect(reads)[1];
        assert!((now - y).abs() < 1.0, "it went from {y} to {now}");
    }
}

/// A bold first line comes word by word like the rest, and the sign never stands there alone.
#[test]
fn a_heading_comes_word_by_word_with_its_sign() {
    let mut s = Screen::new();
    s.say("think **Asking\nsleep 2000\nthink  once is enough**\nhold");
    in_time(&mut s, "its first word", |s| s.says(".told-thinks") == "Asking");
    assert!(s.all(".told-thought.no-words").is_empty() && !s.all(".told-thinks strong").is_empty());
    assert!(s.all(".told-thought .ico").is_empty(), "a thought has no sign");
    s.until("all of it", |s| s.says(".told-thinks") == "Asking once is enough");
    let mut s = Screen::new();
    s.say("think **\nhold");
    s.until("it thinks", |s| s.says(".talk-now").contains("Thinking"));
    s.run(300.0);
    assert!(s.all(".told-thought:not(.no-words)").is_empty(), "nothing to read yet: {}", s.text());
}

/// A program that only says that it thinks has a word in the line over the box, and no empty place.
#[test]
fn only_a_sign_has_no_place() {
    let mut s = Screen::new();
    s.say("thinks\nhold");
    s.until("it says so", |s| s.says(".talk-now").contains("Thinking"));
    s.run(300.0);
    assert!(s.all(".told-thought").is_empty() && s.all(".work-line").is_empty(), "{}", s.text());
}

/// In whatever pieces a program sends a thought, and whatever stands before its first word: no picture has a place for it without
/// a word that one can read.
#[test]
fn the_place_of_a_thought_opens_with_its_first_word() {
    use nova_model::{Body, Down, Item, ItemId};
    let ways: [&[&str]; 8] = [
        // All at once, and word by word.
        &["The receipt rounds twice."],
        &["The", " receipt", " rounds", " twice."],
        // Empty, and then over.
        &[""],
        &["\n", "\n\n", " "],
        &["\u{200b}", "\u{a0}\n"],
        // Only a bold title, letter by letter, and only marks.
        &["*", "*", "R", "ounding", "*", "*"],
        &["**", "**", "\n\n", "---", "\n\n", "<!-- -->"],
        &["\n\n", "# ", "Rounding", "\n\n", "It is the receipt."],
    ];
    let mut alone: Vec<String> = vec![];
    for (n, way) in ways.into_iter().enumerate() {
        let mut s = Screen::new();
        s.say("say Good");
        s.until("it rests", |s| s.says(".answer").contains("Good") && ends(s));
        let thing = thing(&s);
        let (id, at) = (ItemId::new(), crate::nova::now() - 5_000);
        let hears = |s: &mut Screen, rev, text: &str, took| {
            let one = |id, n, body| Item { id, thing, n, rev, at, run: None, stands: None, body };
            let before = Body::Words { text: "I look at it.".into(), done: true };
            let items = vec![one(ItemId(thing.0), 1, before), one(id, 2, Body::Thought { text: text.into(), took })];
            let down = Down::Items { thing, rev, items, older: Some(false), anew: true };
            s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
        };
        let mut looks = |s: &mut Screen, so_far: &str| {
            for _ in 0..12 {
                s.run(16.0);
                for place in s.all(".told-thought") {
                    let (says, high) = (s.says(".told-thinks"), s.rect(place)[3]);
                    let sign = !s.window.ui.has_class(place, "no-words");
                    if (sign || high > 1.0) && !says.contains(char::is_alphanumeric) {
                        alone.push(format!("{so_far:?}: {high} high, its sign {sign}"));
                    }
                }
            }
        };
        let mut text = String::new();
        hears(&mut s, 60, "", None);
        looks(&mut s, "");
        for (piece, rev) in way.iter().zip(61..) {
            text += piece;
            hears(&mut s, rev, &text, None);
            looks(&mut s, &text);
        }
        s.still(&format!("thought-{n}"));
        hears(&mut s, 90, &text, Some(900));
        looks(&mut s, &text);
        let has = text.replace("<!-- -->", "").contains(char::is_alphanumeric);
        if !has && !(s.window.nova.desk.rows(thing) == 1 && s.all(".row-work").is_empty()) {
            alone.push(format!("{text:?}: a gap is left"));
        }
    }
    alone.dedup();
    assert!(alone.is_empty(), "{}", alone.join("\n"));
}

/// A long one that is over opens in its place on a press, and closes on the next.
#[test]
fn a_press_shows_all_of_a_thought() {
    let mut s = Screen::new();
    let more = "It asks for them once more there, too. ".repeat(20);
    s.say(&format!("{} {more}The end.\nsay I look.\nhold", TURN.lines().next().unwrap()));
    s.until("it is over", |s| !s.all(".told-thought.long:not(.live)").is_empty());
    s.run(500.0);
    let high = |s: &mut Screen| s.rect(s.one(".told-thinks"))[3];
    let low = high(&mut s);
    assert!(s.says(".told-rest") == "more" && (low - 132.0).abs() < 1.0, "{low}");
    s.press(".told-thought");
    s.run(500.0);
    assert!(high(&mut s) > low + 20.0, "{low} to {}", high(&mut s));
    s.press(".told-thought");
    s.run(500.0);
    assert_eq!(high(&mut s), low);
}

/// Over the box a long one goes along with its newest words, as what a command prints does.
#[test]
fn the_glass_goes_along_with_a_long_thought() {
    let mut s = Screen::new();
    s.say(&format!(
        "ponder One.\nsleep 1500\nthink {} The end.\nhold",
        "\\n\\nIt asks once more, and then again.".repeat(30)
    ));
    s.until("a thought", |s| !s.all(".told-thought").is_empty());
    s.press(".talk-runs");
    s.until("all of it", |s| s.says(".prints-out").contains("The end."));
    s.run(400.0);
    let list = s.one(".prints-out");
    let (y, end) = (s.window.ui.node(list).scroll.y, s.window.ui.max_scroll(list).y);
    assert!(end > 100.0 && end - y < 1.0, "it stands at {y} of {end}");
}

/// Thirty lines at once, and then it goes on thinking.
fn long() -> String {
    format!("think {}The end.\nhold", "It asks once more, and then again.\\n\\n".repeat(30))
}

/// Where the talk stands in this picture and in the four after it: on GitHub's Windows one was wrong that is right elsewhere.
fn goes_on_as(s: &mut Screen) -> String {
    let mut all = vec![];
    for _ in 0..5 {
        let list = s.one(".talk-scroll");
        let ui = &s.window.ui;
        let (y, most) = (ui.node(list).scroll.y, ui.max_scroll(list).y);
        all.push(format!("{y} of {most}, hidden: {}, unseen: {}", ui.occluded(), s.window.nova.unseen));
        s.frame();
    }
    all.join("; ")
}

/// The newest line of a long thought stands in sight, in this picture and in all that follow.
fn stands_at_its_end(s: &mut Screen) {
    for n in 0..20 {
        assert!(s.says(".told-thinks").ends_with("The end."), "picture {n}: {}", s.says(".told-thinks"));
        let ends = |s: &mut Screen, what: &str| {
            let it = s.one(what);
            let it = s.window.ui.rect(it).raw();
            it.y + it.h
        };
        // It stands whole in the talk, and the talk goes along with its newest line.
        let (words, place) = (ends(s, ".told-thinks"), ends(s, ".talk-scroll"));
        let box_ = s.rect(s.one(".dock"))[1];
        assert!(
            words <= box_ + 1.0 && words > box_ - 160.0,
            "picture {n}: its end is at {words}, the box at {box_}, {place}; {}",
            goes_on_as(s)
        );
        s.frame();
    }
}

#[test]
fn on_another_device_a_long_thought_stands_at_its_end_at_once() {
    let mut s = Screen::new();
    s.say(&long());
    s.until("all of it", |s| s.says(".told-thinks").contains("The end."));
    let mut other = s.beside();
    let it = thing(&s);
    other.until("its list", |s| s.window.nova.desk.thing(it).is_some());
    other.window.nova.act(|d| d.go(nova_desk::View::Thing(it)));
    other.until("the thought", |s| !s.all(".told-thought").is_empty());
    stands_at_its_end(&mut other);
}

/// One was in another session while it went on.
#[test]
fn a_session_one_comes_back_to_shows_the_end_of_its_thought_at_once() {
    let mut s = Screen::new();
    s.say(&format!("think One.\\n\\n\nsleep 1500\n{}", long()));
    s.until("its first words", |s| s.says(".told-thinks").contains("One."));
    let it = thing(&s);
    s.window.nova.act(|d| d.go(nova_desk::View::Usage));
    // Meanwhile it thinks on.
    s.live(3_000.0, |_, _| ());
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(it)));
    s.until("the thought", |s| s.says(".told-thinks").ends_with("The end."));
    stands_at_its_end(&mut s);
}

/// Nobody saw the window meanwhile, and it got no pictures.
#[test]
fn what_was_thought_while_nobody_looked_does_not_run_through() {
    let mut s = Screen::new();
    s.say(&format!("think One.\\n\\n\nsleep 600\n{}", long()));
    s.until("its first words", |s| s.says(".told-thinks").contains("One."));
    // Just opened a talk stands at its end anyway: only on a slow machine this was asked at all, and there it was red.
    s.run(500.0);
    s.window.ui.set_occluded(true);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < end {
        stencil_window::Doc::refresh(&mut s.window);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    s.window.ui.set_occluded(false);
    s.frame();
    stands_at_its_end(&mut s);
}

/// A long turn, picture by picture.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_it_thinks() {
    let Ok(folder) = std::env::var("NOVA_PICTURES") else { return };
    let folder = std::path::PathBuf::from(folder);
    for dark in ["", "ultra"] {
        let mut s = Screen::new();
        if !dark.is_empty() {
            assert!(s.window.nova.act(|d| d.set("frame", dark)));
        }
        s.window.ui.set_viewport(860.0, 700.0, 1.0);
        s.say(&format!("say I look why the rows come twice.\n{TURN}"));
        let mut strip = vec![];
        let begun = std::time::Instant::now();
        while begun.elapsed().as_secs() < 30 && !ends(&s) {
            s.frame();
            let at = begun.elapsed().as_millis();
            if at >= strip.len() as u128 * 100 {
                strip.push((at, s.image()));
            }
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        s.run(600.0);
        strip.push((begun.elapsed().as_millis(), s.image()));
        for (n, (at, image)) in strip.iter().enumerate() {
            let name = format!("thinks{dark}-{n:03}-{at}.png");
            stencil_image::write_png(&folder.join(name), image.width, image.height, &image.pixels).unwrap();
        }
        opens_work(&mut s);
        s.shots(&format!("thinks{dark}-open"), &[(860.0, 700.0), (1440.0, 900.0)], 400.0);
    }
}

/// Forty thoughts between forty steps: at work, with its line open, and when one looks back.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_many_thoughts() {
    let step = |n: usize| {
        let does =
            if n % 3 == 0 { format!("ran npm test -- part-{n} => 12 passed") } else { format!("read src/part-{n}.ts") };
        format!("think Part {n} keeps a list of its own. It asks for `rows` again.\n{does}\n")
    };
    let mut s = Screen::new();
    s.say(&format!(
        "say I look at each part.\n{}hold\nsay Three parts ask twice.",
        (0..40).map(step).collect::<String>()
    ));
    s.until("all steps", |s| s.says(".talk-row:not(.row-mine)").contains("part-39"));
    let sizes = [(1440.0, 900.0), (860.0, 900.0), (400.0, 900.0)];
    s.shots("many-now", &sizes, 500.0);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it is over", ends);
    let it = thing(&s);
    s.window.nova.act(|d| d.stand(it, u64::MAX));
    s.until("it is put away", |s| !s.all(".took").is_empty());
    s.press(".took");
    s.shots("many-over", &sizes, 500.0);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    opens_work(&mut s);
    s.shots("many-over-open", &sizes, 500.0);
}
