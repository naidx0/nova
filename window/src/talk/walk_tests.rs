//! One long turn as each of the six sends it, walked through in its real time: what it looks like at four moments and at the
//! end, and beside that every change of what stands there, when, and where each line of words was.
//!
//! What each tells, and how long it thinks, is what real turns of 28 December had: Claude Code, Codex, Grok Build, Antigravity
//! and Devin. Of OMP it is what its driver and `nova-agents/tests/seen` have.

use std::fmt::Write;
use std::time::{Duration, Instant};

use nova_desk::Round;

use super::tests::thing;
use crate::tests::Screen;

const WHY: &str = "The till adds the parts of a basket up and rounds at the end. The receipt rounds each line first and adds \
    then, so both can be right by themselves and still differ by a cent. I look at both places before I change one of them.";
const SO: &str =
    "So the receipt is the one that is wrong: it rounds twice. One function for both is the smallest change.";
const FIRST: &str = "I look at how the till and the receipt round.";
const THEN: &str = "The receipt rounds each line. I put both in one place and run the tests again.";
const ANSWER: &str = "The receipt was **one cent off** because it rounded twice.\\n\\n- The till and the receipt now call \
    `roundCents` in `receipt.ts`\\n- All 48 tests pass\\n\\nThe receipts of last week are right again when somebody prints them.";
const LOOKS: &str = "read till.ts, receipt.ts\nsleep 900";
const TESTS: &str = "run npm test ## Run the tests of the till\nsleep 2600\nran npm test => 46 passed, 2 failed";
const HELPS: &str = "help a asks Explore | Who else rounds | Find all who round.\nsleep 900\nhelp a read basket.ts\nsleep 900\nhelp a read basket.test.ts\nsleep 900\nhelp a done Only these two round.";
const MENDS: &str = "edit receipt.ts export const total = roundCents(sum)\nsleep 700\nrun npm test -- pay\nsleep 1500\nran npm test -- pay => 48 passed";

/// The steps are the same for all of them. What comes between is not.
fn turn(agent: &str) -> String {
    let parts: Vec<String> = match agent {
        // It thinks without a word first, and says what it does between two steps in the form of a thought.
        "claude" => vec![
            "thinks\nsleep 2600".into(),
            format!("ponder {WHY}"),
            format!("notes {FIRST}"),
            LOOKS.into(),
            TESTS.into(),
            HELPS.into(),
            format!("ponder {SO}"),
            format!("notes {THEN}"),
            MENDS.into(),
        ],
        // A bold line and a short summary, or nothing at all of a thought. Its messages stand between the steps.
        "codex" => vec![
            "thinks\nsleep 2600".into(),
            format!("say {FIRST}"),
            LOOKS.into(),
            "thinks\nsleep 600\nponder **Checking who rounds**\\n\\nBoth places round, one of them twice.\nsleep 900"
                .into(),
            TESTS.into(),
            HELPS.into(),
            format!("thinks\nsleep 1200\nsay {THEN}"),
            MENDS.into(),
        ],
        // It rarely tells a thought, and then all of it at once. Its helper is a step like any other.
        "antigravity" => vec![
            format!("sleep 1500\nthink {WHY}\nsleep 120"),
            LOOKS.into(),
            format!("say {FIRST}"),
            TESTS.into(),
            "ran invoke_subagent => Only these two round.\nsleep 1200".into(),
            format!("say {THEN}"),
            MENDS.into(),
        ],
        // It thinks for a second or two before each step, and says one line before it sends somebody.
        "grok" => vec![
            format!("sleep 2600\nponder {WHY}"),
            LOOKS.into(),
            format!("ponder {SO}\nsleep 900"),
            TESTS.into(),
            format!("ponder {WHY}\nsay {FIRST}"),
            HELPS.into(),
            format!("ponder {SO}\nsleep 900"),
            MENDS.into(),
            format!("ponder {SO}\nsleep 600"),
        ],
        "omp" => vec![
            format!("sleep 1200\nponder {WHY}"),
            LOOKS.into(),
            TESTS.into(),
            HELPS.into(),
            format!("ponder {SO}"),
            format!("say {THEN}"),
            MENDS.into(),
        ],
        // Its thoughts are there for a fifth of a second.
        "devin" => vec![
            format!("sleep 2000\nthink {SO}\nsleep 200"),
            LOOKS.into(),
            format!("think {SO}\nsleep 220\nsay {FIRST}"),
            TESTS.into(),
            HELPS.into(),
            format!("think {WHY}\nsleep 270\nsay {THEN}"),
            MENDS.into(),
            "sleep 1500".into(),
        ],
        _ => unreachable!(),
    };
    format!("{}\nsay {ANSWER}", parts.join("\n"))
}

/// Which lines of words went down, against the way that a talk goes.
fn fell(was: &[(String, f32)], now: &[(String, f32)]) -> Vec<String> {
    let of = |all: &[(String, f32)], words: &str| all.iter().filter(|it| it.0 == words).map(|it| it.1).next();
    now.iter()
        .filter_map(|(words, y)| Some((words, y - of(was, words)?)))
        .filter(|(_, by)| *by > 1.5)
        .map(|(words, by)| format!("{by:.0} {}", words.chars().take(40).collect::<String>()))
        .collect()
}

fn walk(agent: &str) {
    let mut s = crate::six::with(agent);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    // The talk has something in it already, so that what comes has something to move.
    s.say("say The baskets of last week are right to the cent.");
    s.until("the first answer", |s| {
        s.says(".answer").contains("to the cent") && s.window.nova.desk.running().is_empty()
    });
    s.run(1200.0);
    std::fs::write(
        s.folder().join("plays.json"),
        serde_json::json!({"Why is the receipt one cent less than the till?": turn(agent)}).to_string(),
    )
    .unwrap();
    s.say("Why is the receipt one cent less than the till?");
    let (it, began, start) = (thing(&s), Instant::now(), s.now);
    let (mut told, mut was, mut stood) = (String::new(), (String::new(), String::new()), vec![]);
    let mut moments = [1_800u128, 4_600, 8_600, 12_600].into_iter().enumerate().peekable();
    let ends = |s: &Screen| {
        s.window.nova.desk.button(it) == Round::Rests && s.says(".talk-scroll").contains("last week are right again")
    };
    while !ends(&s) {
        assert!(began.elapsed() < Duration::from_secs(60), "{agent}: {told}");
        s.keeps_time(began, start);
        let at = began.elapsed().as_millis();
        let works = s.window.nova.desk.at_work(it).map_or_else(String::new, |it| it.1);
        let lines: Vec<_> = s
            .all(
                ".talk-scroll .row-answer p, .talk-scroll :is(.work-line, .told-quiet, .told-now:not(.bye)), .talk-scroll .told-thinks, .talk-scroll .row-said",
            )
            .into_iter()
            .map(|it| (s.window.ui.text_content(it), s.rect(it)[1]))
            .collect();
        let all = lines.iter().map(|it| &*it.0).collect::<Vec<_>>().join(" | ");
        for line in fell(&stood, &lines) {
            _ = writeln!(told, "{at:>6} DOWN {line}");
        }
        if (&works, &all) != (&was.0, &was.1) {
            let grows = works == was.0 && all.starts_with(&*was.1);
            if !grows {
                _ = writeln!(
                    told,
                    "{at:>6} [{works}] {}",
                    all.chars().rev().take(260).collect::<Vec<_>>().into_iter().rev().collect::<String>()
                );
            }
            was = (works, all);
        }
        stood = lines;
        if let Some((n, _)) = moments.next_if(|it| at >= it.1) {
            s.shot(&format!("walk-{agent}-{}", n + 1));
        }
        std::thread::sleep(Duration::from_millis(6));
    }
    s.run(900.0);
    s.shot(&format!("walk-{agent}-5-over"));
    _ = writeln!(told, "over: {}", s.says(".talk-scroll"));
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        std::fs::write(std::path::Path::new(&folder).join(format!("walk-{agent}.txt")), told).unwrap();
    }
}

/// The same rules for each of the six, whatever it sends. `thinks`: whether a thought of it is ever there long enough to open.
fn keeps_the_rules(agent: &str, thinks: bool) {
    let mut s = crate::six::with(agent);
    s.window.ui.set_viewport(1100.0, 900.0, 1.0);
    let brisk: Vec<_> = turn(agent)
        .lines()
        .map(|it| match it.strip_prefix("sleep ").and_then(|it| it.parse::<u32>().ok()) {
            Some(ms) => format!("sleep {}", if ms == 900 { 900 } else { ms.min(400) }),
            None => it.to_owned(),
        })
        .collect();
    std::fs::write(s.folder().join("plays.json"), serde_json::json!({"Why?": brisk.join("\n")}).to_string()).unwrap();
    s.say("Why?");
    let (it, began, start) = (thing(&s), Instant::now(), s.now);
    let (mut stood, mut opened, mut folds): (Vec<(String, f32)>, _, _) = (vec![], 0, 0.0);
    // The thought that is the newest, since when, and how long one was that at the most: the Mac may be busy.
    let (mut newest, mut longest) = (None, Duration::ZERO);
    let colour = |s: &Screen, it| s.window.ui.node(it).style().computed.color(stencil_ui::css::Property::Color);
    while s.window.nova.desk.button(it) != Round::Rests || !s.says(".talk-scroll").contains("last week are right again")
    {
        assert!(began.elapsed() < Duration::from_secs(60), "{agent} is never over: {}", s.text());
        // A picture is made in less time than it stands for, and a thought would be there for longer than it is.
        s.keeps_time(began, start);
        let now = s.window.nova.desk.thinks(it).map(|it| it.id);
        newest = now.map(|id| newest.filter(|was: &(_, Instant)| was.0 == id).unwrap_or((id, Instant::now())));
        longest = longest.max(newest.map_or(Duration::ZERO, |it| it.1.elapsed()));
        let open = s.all(".told-thought.live");
        let works = s.says(".talk-says");
        if let [open] = open[..] {
            opened += 1;
            let y = s.rect(open)[1];
            let own = s.window.ui.closest(open, ".talk-row");
            let rows = s.all(".talk-rows .talk-row").into_iter().filter(|it| Some(*it) != own);
            let below: Vec<_> = rows.filter(|it| s.rect(*it)[1] > y).collect();
            assert!(below.is_empty(), "{agent}: a thought that comes stands over something newer: {}", s.text());
            assert!(
                !works.starts_with("Running") && !works.starts_with("Waiting for Who"),
                "{agent}: open beside {works}"
            );
            let grey = colour(&s, open);
            for head in s.all(".told-thought strong") {
                assert_eq!(colour(&s, head), grey, "{agent}: only what is said to the person is bright");
            }
        }
        // What it does now keeps the room of its line from the first step on, so no step goes down for that.
        let lines: Vec<_> = s
            .all(".talk-scroll .row-answer p, .talk-scroll :is(.work-line, .told-quiet, .told-now:not(.bye)), .talk-scroll .row-said")
            .into_iter()
            .map(|it| (s.window.ui.text_content(it), s.rect(it)[1]))
            .collect();
        // What stands over lines that fold comes down to what stands under them (99, #743), and that does not.
        if stood.iter().any(|was| lines.iter().all(|it| it.0 != was.0)) {
            folds = s.now + 300.0;
        }
        let fell = fell(&stood, if s.now < folds { &lines[lines.len().saturating_sub(1)..] } else { &lines });
        assert!(fell.is_empty(), "{agent}: {fell:?}: {stood:?} {lines:?} {}", s.says(".talk-rows"));
        stood = lines;
        assert!(!s.says(".over-signs").contains("done"), "{agent}: {}", s.says(".over-signs"));
        std::thread::sleep(Duration::from_millis(4));
    }
    s.run(400.0);
    // "Thoughts stream in their place" (#730), also one that is over in a moment. Until then only a long one opened.
    assert!(opened > 0 || !thinks, "{agent}: {opened} times open, {longest:?} at the most");
    // "After a step is done it should be folded, right?" (99, #743): all of it is one line, and a press shows what it thought.
    s.run(900.0);
    assert_eq!((s.all(".took").len(), s.all(".in-story").len()), (1, 0), "{agent}: {}", s.text());
    super::tests::opens_work(&mut s);
    let own = s.all(".told-thought:not(.no-words)").len();
    assert!((own > 0) == (opened > 0), "{agent}: {own} thoughts, {opened} times open");
    for line in s.all(".talk-rows :is(.work-line, .told-quiet)") {
        let opens = s.window.ui.attr(line, "aria-expanded").is_some();
        let arrows = s.window.ui.query_all_in(line, ".arrow").unwrap().len();
        assert_eq!(arrows, usize::from(opens), "{agent}: {}", s.window.ui.text_content(line));
    }
}

#[test]
fn claude_code_keeps_the_rules_of_a_turn() {
    keeps_the_rules("claude", true);
}

#[test]
fn codex_keeps_the_rules_of_a_turn() {
    keeps_the_rules("codex", true);
}

#[test]
fn antigravity_keeps_the_rules_of_a_turn() {
    keeps_the_rules("antigravity", false);
}

#[test]
fn grok_build_keeps_the_rules_of_a_turn() {
    keeps_the_rules("grok", true);
}

#[test]
fn omp_keeps_the_rules_of_a_turn() {
    keeps_the_rules("omp", true);
}

#[test]
fn devin_keeps_the_rules_of_a_turn() {
    keeps_the_rules("devin", false);
}

/// As from another computer or from the cloud: what the engine says comes one by one, and a picture is made between any two.
fn slowly(agent: &str, thinks: bool) {
    // SAFETY: each test has its process for itself, and nothing else of it runs yet.
    unsafe { std::env::set_var("NOVA_APART", "8") };
    keeps_the_rules(agent, thinks);
}

#[test]
fn claude_code_keeps_the_rules_over_a_slow_line() {
    slowly("claude", true);
}

#[test]
fn codex_keeps_the_rules_over_a_slow_line() {
    slowly("codex", true);
}

#[test]
fn antigravity_keeps_the_rules_over_a_slow_line() {
    slowly("antigravity", false);
}

#[test]
fn grok_build_keeps_the_rules_over_a_slow_line() {
    slowly("grok", true);
}

#[test]
fn omp_keeps_the_rules_over_a_slow_line() {
    slowly("omp", true);
}

#[test]
fn devin_keeps_the_rules_over_a_slow_line() {
    slowly("devin", false);
}

/// The one that is open, in the darkest look and in a narrow window.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_walk_dark_and_narrow() {
    for (agent, until, name) in [
        ("omp", "still differ by a cent", "open"),
        ("codex", "Both places round", "headline"),
        ("claude", "last week are right again", "over"),
    ] {
        let mut s = crate::six::with(agent);
        assert!(s.window.nova.act(|d| d.set("frame", "ultra")));
        s.window.ui.set_viewport(860.0, 900.0, 2.0);
        std::fs::write(s.folder().join("plays.json"), serde_json::json!({"Why?": turn(agent)}).to_string()).unwrap();
        s.say("Why?");
        s.until(until, |s| s.says(".talk-scroll").contains(until));
        s.run(300.0);
        s.shot(&format!("walk-black-860-{agent}-{name}"));
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_walk_claude() {
    walk("claude");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_walk_codex() {
    walk("codex");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_walk_antigravity() {
    walk("antigravity");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_walk_grok() {
    walk("grok");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_walk_omp() {
    walk("omp");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_walk_devin() {
    walk("devin");
}

/// The lines of the only file are said once, those of two at both places.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_an_answer_changed() {
    for (name, files) in [("one", &["pay.ts"][..]), ("two", &["pay.ts", "till.ts"][..])] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        let steps: String =
            files.iter().map(|it| format!("say I mend {it}.\nedit {it} export const cents = 1\n")).collect();
        s.say(&format!("{steps}say Both places round the same way now."));
        s.until("its files", |s| !s.all(".proof-lines").is_empty() && s.window.nova.desk.running().is_empty());
        s.run(900.0);
        s.shot(&format!("changed-{name}-gray-1440"));
    }
}
