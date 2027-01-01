//! The work of a turn, opened: what a person wants to see of it stands there, and commands only behind one line.

use nova_model::tools::{Did, What};
use nova_model::{Body, Call, CallState, Changes, Down, Ended, Item, ItemId, Tool, Why};

use super::tests::{page_png, thing};
use crate::tests::Screen;
use stencil_ui::PointerButton;

fn words(text: &str) -> Body {
    Body::Words { text: text.into(), done: true }
}

fn thought(text: &str) -> Body {
    Body::Thought { text: text.into(), took: Some(4_000) }
}

fn call(tool: Tool, target: &str, result: &str) -> Body {
    Body::Call(Call {
        tool,
        target: target.into(),
        result: result.into(),
        state: CallState::Done,
        took: Some(1_200),
        ..Call::default()
    })
}

fn ran(target: &str, result: &str) -> Body {
    call(Tool::Run, target, result)
}

pub fn failed(target: &str, result: &str, out: &str) -> Body {
    let Body::Call(it) = ran(target, result) else { unreachable!() };
    Body::Call(Call { state: CallState::Failed, out: out.into(), ..it })
}

fn reads(files: &[&str]) -> Vec<Body> {
    files.iter().map(|it| call(Tool::Read, it, "")).collect()
}

fn changed(file: &str, out: &str) -> Body {
    let lines = |sign| out.lines().filter(|it| it.starts_with(sign)).count() as u32;
    let changes = Some(Changes { files: 1, added: lines('+'), removed: lines('-') });
    let (tool, target, state) = (Tool::Write, file.into(), CallState::Done);
    Body::Call(Call { tool, target, state, out: out.into(), changes, ..Call::default() })
}

fn saw(s: &Screen, name: &str, dot: [u8; 4]) -> Body {
    let picture = Some(page_png(s, &format!("{}.png", name.replace(' ', "-")), dot));
    Body::Did(Did {
        what: What::Looked,
        thing: None,
        name: name.into(),
        no: None,
        picture,
        sign_in: None,
        set: None,
        drew: None,
        said: None,
        sorted: None,
        leads: None,
        shown: false,
    })
}

const TAX: &str = "The receipt rounds every line first. If I round only at the end, the tax line has to follow, or the parts no longer add up to the total. I look at how the tax is written before I change it, because the letters to the shops show it too.";

/// 40 commands, two services, two changes, five thoughts and three pictures, as one of the six writes them.
pub fn a_turn(s: &Screen) -> Vec<Body> {
    let mut all = vec![
        words("I'll find where the cent goes missing."),
        thought(
            "The till adds the parts up and rounds at the end. The receipt rounds every line first, so both can be right and still differ by a cent. That would also be why only long receipts are wrong.",
        ),
        call(Tool::Other("claude_ai_Linear get_issue".into()), "Receipt is one cent short", "In progress"),
        call(Tool::Other("claude_ai_Gmail search_threads".into()), "receipt cent", "3 letters"),
    ];
    all.extend(reads(&[
        "src/receipt.ts",
        "src/till.ts",
        "src/tax.ts",
        "src/money.ts",
        "test/receipt.test.ts",
        "README.md",
    ]));
    all.extend([
        ran("rg -n \"round\\(\" src test --glob '!dist'", "14 lines"),
        ran("rg -n \"toFixed\" src", "3 lines"),
        ran("git log --oneline -12 -- src/receipt.ts src/till.ts", "12 lines"),
        ran("git blame -L 18,44 src/receipt.ts | cut -c1-90", "27 lines"),
        ran("cd /Users/ada/shop && sed -n '1,80p' src/receipt.ts", "80 lines"),
        ran("node -e \"const {total}=require('./dist/till');console.log(total([3.35,4.2,2.445]))\"", "1 line"),
        ran("node -e \"const {total}=require('./dist/receipt');console.log(total([3.35,4.2,2.445]))\"", "1 line"),
        ran("ls -la dist && cat package.json | jq .scripts", "31 lines"),
        words("Now I'll round once, at the end."),
        thought(TAX),
        changed(
            "src/receipt.ts",
            "@@ Line 24\n   for (const line of lines) {\n-    total += round(line.price * line.count)\n+    total += line.price * line.count\n   }\n-  return total\n+  return round(total)",
        ),
        ran("npm test receipt 2>&1 | tail -20", "2 failed"),
        ran("npm test receipt 2>&1 | tail -20", "2 failed"),
        ran("npx tsc --noEmit", "no output"),
        ran("npm test receipt", "12 passed"),
        ran("git diff --stat && git diff src/receipt.ts", "19 lines"),
        words("The tax line has to follow."),
        thought("Tax is taken from each line and rounded there. It has to be taken from the total."),
        changed(
            "src/tax.ts",
            "@@ Line 8\n-export const tax = (lines: Line[]) => sum(lines.map((it) => round(it.price * RATE)))\n+export const tax = (total: number) => round(total * RATE)",
        ),
        ran("sed -i '' 's/tax(lines)/tax(total)/' src/till.ts src/receipt.ts src/letters.ts", "no output"),
        ran("npx tsc --noEmit", "no output"),
        ran("npm test tax", "9 passed"),
        ran("npm test", "48 passed"),
        ran("npm run build 2>&1 | tail -5", "5 lines"),
        words("Let me look at the receipt."),
        ran("npm run dev -- --port 5199 > /tmp/dev.log 2>&1 &", "no output"),
        ran("sleep 2 && curl -s -o /dev/null -w '%{http_code}' localhost:5199/receipt/118", "1 line"),
        saw(s, "Before", [244, 241, 234, 255]),
        saw(s, "After", [236, 244, 238, 255]),
        saw(s, "On a phone", [238, 240, 248, 255]),
        thought("Both say 10.00 now, and nothing wraps on the phone."),
        words("Let me check who else uses the old way."),
        thought("The letters to the shops take the same function, so they are right with it. Only the export for the accountant writes its own sum."),
        ran("rg -l \"from './tax'\" src test", "4 lines"),
        ran("rg -n \"sum\\(\" src/export", "2 lines"),
        ran("node scripts/export.mjs --month 11 --dry-run | head -40", "40 lines"),
        ran("node scripts/compare.mjs --from 2026-11-01 --to 2026-11-30", "2 lines"),
        ran("git stash list", "no output"),
        ran("npm run lint", "no output"),
        ran("npx prettier --check src test", "1 line"),
        ran("npm test", "48 passed"),
        ran("git status --short", "3 lines"),
        ran("git add src/receipt.ts src/tax.ts src/till.ts", "no output"),
        ran("git commit -m \"fix: round a receipt once, at the end\"", "3 lines"),
        ran("git show --stat HEAD", "9 lines"),
        ran("kill %1", "no output"),
        ran("rm -f /tmp/dev.log", "no output"),
        ran("git log --oneline -1", "1 line"),
    ]);
    all
}

/// These are the items of the talk, one every three seconds.
fn hears(s: &mut Screen, all: Vec<Body>) {
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    puts(s, all, 50);
    s.run(400.0);
}

/// All that this talk has from now on.
pub fn puts(s: &mut Screen, all: Vec<Body>, rev: u64) {
    let (thing, run, start) = (thing(s), Some(nova_model::RunId::new()), crate::nova::now() - 248_000);
    let item = |(body, n): (Body, u64)| Item {
        id: ItemId::new(),
        thing,
        n,
        rev,
        at: start + n as i64 * 3_000,
        run,
        stands: None,
        body,
    };
    let items = all.into_iter().zip(1..).map(item).collect();
    let down = Down::Items { thing, rev, items, older: Some(false), anew: true };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
}

fn over(s: &mut Screen) {
    let mut all = a_turn(s);
    all.push(words(
        "The receipt and the till now show the same total. The receipt rounded each line, now it rounds once.",
    ));
    all.push(Body::Ended(Ended { why: Why::Done, took: 248_000, ..Ended::default() }));
    hears(s, all);
    let it = thing(s);
    s.window.nova.act(|d| d.stand(it, u64::MAX));
    s.run(50.0);
}

const LOOKS: [(nova_desk::Ground, &str); 2] =
    [(nova_desk::Ground::Black, "black"), (nova_desk::Ground::Night, "night")];
const SIZES: [f32; 3] = [1440.0, 860.0, 480.0];

/// Each part of the talk that is higher than the window, one window after the other.
pub fn whole(s: &mut Screen, name: &str) {
    s.wheel(".talk-scroll", -100_000.0);
    s.run(500.0);
    let mut was = f32::MIN;
    for part in 1..=5 {
        let list = s.one(".talk-scroll");
        let at = s.window.ui.node(list).scroll.y;
        if at <= was {
            break;
        }
        was = at;
        s.still(&format!("{name}-{part}"));
        s.wheel(".talk-scroll", 640.0);
        s.run(500.0);
    }
}

/// Every command of the turn that begins to stand in a line of the talk itself as if it were words, and not in the block behind
/// one. In the letters of code it may: "a command without words of its own shows itself" (LEAD, 31 December, #730).
fn raw(s: &Screen, all: &[Body]) -> Vec<String> {
    let commands: Vec<&str> = all
        .iter()
        .filter_map(|it| if let Body::Call(Call { tool: Tool::Run, target, .. }) = it { Some(&**target) } else { None })
        .collect();
    let rows = s.all(".talk-row").into_iter().filter(|it| !s.window.ui.has_class(*it, "inside-3"));
    let rows = rows.filter(|it| s.window.ui.query_all_in(*it, ".told-command").unwrap().is_empty());
    let says = rows.map(|it| s.window.ui.text_content(it));
    says.filter(|it| commands.iter().any(|command| it.contains(command))).collect()
}

/// While it works and once it is over, at every step of it and with every chapter open.
#[test]
fn a_command_stands_there_as_it_was_typed_only_in_the_letters_of_code() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(860.0, 4_000.0, 1.0);
    let whole = a_turn(&s);
    for n in (4..=whole.len()).step_by(5) {
        let mut all = whole[..n].to_vec();
        if let Some(Body::Call(it)) = all.last_mut() {
            it.state = CallState::Running;
        }
        if n == 4 {
            hears(&mut s, all.clone())
        } else {
            puts(&mut s, all.clone(), 50 + n as u64)
        }
        s.run(900.0);
        // What is done is folded, and what one opened stays open (99, #743).
        while let Some(it) = s.all(":is(.told-chapter, .told-head, .told-quiet)[aria-expanded=\"false\"]").first() {
            s.window.ui.click(*it);
            s.run(300.0);
        }
        assert_eq!(raw(&s, &all), [""; 0], "after {n} steps");
        // Each call has its row, or is said in one with those of its kind (LEAD, 30 December, #730): none is missing, none twice.
        let calls = all.iter().filter(|it| matches!(it, Body::Call(_))).count();
        let rows = s.window.nova.desk.talk(thing(&s));
        let said: usize =
            rows.filter_map(|it| if let nova_desk::Is::Live { it, .. } = it.is { Some(it.many) } else { None }).sum();
        assert_eq!(said, calls, "after {n} steps: {:?} {}", s.each(".told-what"), s.text());
    }
    // Its steps begin where the sign before what it said does, at the edge of the words (decided 64).
    let left = |s: &mut Screen, what: &str| s.all(what).into_iter().map(|it| s.rect(it)[0]).collect::<Vec<_>>();
    let edge = left(&mut s, ".told-does")[0];
    let says = left(&mut s, ".told-chapter .told-sign");
    assert!(!says.is_empty() && says.iter().all(|it| (it - edge).abs() < 0.5), "{says:?} beside {edge}");
    // The scan finds one where it is.
    let mut s = Screen::new();
    over(&mut s);
    super::tests::opens_work(&mut s);
    assert!(!s.all(".told-step").is_empty());
}

/// Which services a stretch used is to be seen without opening it.
#[test]
fn a_chapter_that_is_shut_shows_the_signs_of_the_services_it_used() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(860.0, 4_000.0, 1.0);
    over(&mut s);
    s.press(".took");
    s.run(400.0);
    let first = s.all(".told-head")[0];
    if s.window.ui.has_class(first, "open") {
        assert!(s.all(".told-signs").is_empty(), "open its lines have them");
        s.press_with(first, PointerButton::Primary);
        s.run(400.0);
    }
    assert_eq!(s.all(".told-signs .ico").len(), 2, "Linear and Gmail, and of no other chapter any");
}

#[test]
#[ignore = "for looking at"]
fn pictures_of_work_that_was_opened() {
    let mut s = Screen::new();
    over(&mut s);
    for name in ["shut", "over"] {
        if name == "over" {
            s.press(".took");
            s.run(400.0);
        }
        for (ground, look) in LOOKS {
            assert!(s.window.nova.act(|d| d.set("frame", ground.key())));
            for wide in SIZES {
                s.window.ui.set_viewport(wide, 900.0, 2.0);
                s.run(400.0);
                whole(&mut s, &format!("{name}-{look}-{wide}"));
            }
        }
    }
}

/// A search that found nothing did not fail. The tests did, and nobody put that right.
fn a_turn_that_failed() -> Vec<Body> {
    vec![
        words("I look who still uses the old way."),
        ran("rg -n \"roundEach\" src", "no matches"),
        call(Tool::Read, "src/export.ts", ""),
        words("Now I'll round the export as well."),
        changed(
            "src/export.ts",
            "@@ Line 12\n-  const total = lines.reduce(add, 0)\n+  const total = round(lines.reduce(add, 0))",
        ),
        ran("npx tsc --noEmit", "no output"),
        failed(
            "npm test -- export",
            "2 failed, 9 passed",
            "test/export.test.ts\n  writes one line for each shop\n    expected 10.00, got 9.99\n    at export.test.ts:41\n2 failed, 9 passed",
        ),
        words("The export still differs by a cent, and two of its tests fail. I left it as it is."),
        Body::Ended(Ended { why: Why::Done, took: 48_000, ..Ended::default() }),
    ]
}

/// Shut its line is red. Opened there is one cross, at the command that failed, and only there stands what became of it.
#[test]
fn a_turn_that_failed_is_red_when_it_is_shut_and_has_one_cross() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(860.0, 900.0, 1.0);
    hears(&mut s, a_turn_that_failed());
    super::tests::later(&mut s);
    s.run(600.0);
    assert_eq!(s.each(".row-fold .told-wrong"), ["2 failed"], "{}", s.text());
    let red = |s: &Screen, it| s.window.ui.node(it).style().computed.color(stencil_ui::css::Property::Color);
    let (wrong, says) = (s.one(".row-fold .told-wrong"), s.one(".took"));
    assert_ne!(red(&s, wrong), red(&s, says));
    super::tests::opens_work(&mut s);
    let crosses = s.all(".talk-row:not(.row-fold) .told-cross").len();
    assert_eq!((crosses, s.all(".told-step.wrong").len()), (1, 1), "{}", s.text());
    assert!(s.each(".told-head, .told-quiet").iter().all(|it| !it.contains("failed")), "{}", s.text());
    assert_eq!(s.each(".told-step.wrong .told-result"), ["2 failed, 9 passed"], "{}", s.text());
    assert_eq!(s.all(".told-head.wrong").len(), 1, "a search without a result did not fail");
}

/// A turn of many kinds of steps, with whole addresses in the one line that it becomes.
fn a_turn_that_says_much() -> Vec<Body> {
    let opened = |name: &str| {
        Body::Did(Did {
            what: What::Opened,
            thing: None,
            name: name.into(),
            no: None,
            picture: None,
            sign_in: None,
            set: None,
            drew: None,
            said: None,
            sorted: None,
            leads: None,
            shown: false,
        })
    };
    let change = "@@ Line 12\n-  return sum\n+  return round(sum)";
    let mut all = vec![changed("src/export.ts", change), changed("src/till.ts", change)];
    all.extend(
        [
            "https://shop.example/docs/deployments/managing-deployments",
            "https://docs.harbour.example/reference/deployments-of-the-week",
            "https://example.com/prices",
            "https://example.com/receipts",
        ]
        .map(opened),
    );
    all.extend((0..40).map(|n| ran(&format!("node part-{n}.mjs"), "ok")));
    all.extend((0..3).map(|n| failed(&format!("node last-{n}.mjs"), "exit code 1", "It is not there.")));
    all.push(words(
        "The receipt and the till now show the same total. The receipt rounded each line, now it rounds once, and the \
         export does the same from today on.",
    ));
    all.push(Body::Ended(Ended { why: Why::Done, took: 248_000, ..Ended::default() }));
    all
}

/// It went three hundred points past the words under it in the talk of a helper (the owner, 1 January 2027).
#[test]
fn the_line_of_a_turn_ends_where_its_words_end_however_much_it_says() {
    let mut s = Screen::new();
    hears(&mut s, a_turn_that_says_much());
    super::tests::later(&mut s);
    for wide in SIZES {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        let mut ends = |what: &str| {
            let it = s.one(what);
            let [x, _, w, _] = s.rect(it);
            (x + w, w)
        };
        let column = ends(".row-answer .answer").0;
        for what in [".took", ".took .arrow", ".took .told-wrong"] {
            let (at, w) = ends(what);
            assert!(w > 0.0 && at <= column + 0.6, "{wide}: {what} ends at {at}, the words under it at {column}");
        }
        assert_eq!(s.each(".took .told-wrong"), ["3 failed"], "{}", s.text());
    }
}

#[test]
#[ignore = "for looking at"]
fn pictures_of_a_line_that_says_much() {
    let mut s = Screen::new();
    hears(&mut s, a_turn_that_says_much());
    super::tests::later(&mut s);
    for (ground, look) in LOOKS {
        assert!(s.window.nova.act(|d| d.set("frame", ground.key())));
        for wide in SIZES {
            s.window.ui.set_viewport(wide, 700.0, 2.0);
            s.run(600.0);
            s.still(&format!("much-{look}-{wide}"));
        }
    }
}

/// What came of each chapter and of each line in it ends at one edge, however narrow the window is.
#[test]
fn the_figures_of_an_opened_turn_end_at_one_edge() {
    let mut s = Screen::new();
    over(&mut s);
    s.press(".took");
    for wide in SIZES {
        s.window.ui.set_viewport(wide, 4_000.0, 1.0);
        s.run(400.0);
        let ends = |s: &mut Screen, what: &str| -> Vec<f32> {
            let all = s.all(what).into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 20.0);
            all.map(|it| it[0] + it[2]).collect()
        };
        // What came of a part stands beside it as long as it is shut (99, #743).
        let heads = ends(&mut s, ".told-head .told-figure");
        super::tests::opens_parts(&mut s);
        let lines = ends(&mut s, ".told-quiet .told-figure");
        for it in s.all(".told-head[aria-expanded=\"true\"]") {
            s.window.ui.click(it);
            s.run(100.0);
        }
        assert!(!heads.is_empty() && lines.len() > 2, "{heads:?} {lines:?}");
        assert!(heads.iter().chain(&lines).all(|it| (it - heads[0]).abs() < 0.6), "{wide}: {heads:?} and {lines:?}");
    }
}

#[test]
#[ignore = "for looking at"]
fn pictures_of_work_that_failed() {
    let mut s = Screen::new();
    hears(&mut s, a_turn_that_failed());
    super::tests::later(&mut s);
    for name in ["failed-shut", "failed-over", "failed-steps"] {
        match name {
            "failed-over" => s.press(".took"),
            "failed-steps" => super::tests::opens_work(&mut s),
            _ => {}
        }
        for (ground, look) in LOOKS {
            assert!(s.window.nova.act(|d| d.set("frame", ground.key())));
            for wide in SIZES {
                s.window.ui.set_viewport(wide, 900.0, 2.0);
                s.run(600.0);
                s.still(&format!("{name}-{look}-{wide}"));
            }
        }
    }
}

#[test]
#[ignore = "for looking at"]
fn pictures_of_work_that_goes_on() {
    let mut s = Screen::new();
    let mut all = a_turn(&s);
    let last = all.iter().position(|it| matches!(it, Body::Thought { text, .. } if text == TAX)).unwrap();
    all.truncate(last + 7);
    let mut runs = ran("npm test", "");
    if let Body::Call(it) = &mut runs {
        (it.state, it.took) = (CallState::Running, None);
    }
    all.push(runs);
    hears(&mut s, all);
    s.run(900.0);
    for (ground, look) in LOOKS {
        assert!(s.window.nova.act(|d| d.set("frame", ground.key())));
        for wide in SIZES {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(400.0);
            s.still(&format!("live-{look}-{wide}"));
        }
    }
}

/// "212 passed" stood at the head, behind its only step, and as what that printed.
#[test]
fn what_the_head_says_its_only_step_does_not_say_once_more() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(860.0, 2_000.0, 1.0);
    let end = || Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
    hears(&mut s, vec![words("I run all tests:"), ran("npm test", "212 passed"), words("They are green."), end()]);
    super::tests::opens_work(&mut s);
    assert!(s.text().contains("Ran the tests"), "{}", s.text());
    assert_eq!(s.text().matches("212 passed").count(), 1, "{}", s.text());
}
