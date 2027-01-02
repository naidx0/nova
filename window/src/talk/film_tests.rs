//! A turn as a film: 60 pictures a second by their own clock, so that a busy computer changes nothing, and beside it where
//! every line of words stands in each of them. `tests/film.py` makes numbers of that.
//!
//! `NOVA_PICTURES=<folder>` and `film_of_a_turn --ignored`, which needs `ffmpeg`, or `numbers_of_a_turn` without the film.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use nova_desk::RowId;
use nova_model::tools::{Did, What};
use nova_model::{
    Body, Call, CallState, Changes, Down, Ended, Item, ItemId, Kind, Mark, Ms, Row, Said, Sent, Thing, ThingId, Tool,
    Who, Work,
};
use serde_json::json;
use stencil_ui::{Document, PointerButton};

use super::tests::{page_png, thing};
use crate::nova::WALL;
use crate::tests::Screen;

mod watch;

const THOUGHT: &str = "The till adds the parts of a basket up and rounds at the end. The receipt rounds each line first and adds \
    then, so both can be right by themselves and still differ by a cent. I look at both places before I change one of them, \
    and at the tests that hold them.";
const AGAIN: &str = "So the receipt is the one that is wrong: it rounds twice. One function for both is the smallest change, \
    and the old tests stay as they are.";
const ANSWER: &str = "## The receipt was one cent off

The till and the receipt rounded in **two different places**. The till added first and rounded once, the receipt rounded each \
line and added then. With three lines of 13.99 that is enough for a cent.

- **One place rounds now.** Both call `roundCents` in [money.ts](src/pay/money.ts), and nobody else does.
- The receipt keeps its lines as they were. Only the total under them is another one.
- Two old tests held the wrong total, so I put the right one in and wrote *why* beside it.

```ts
export function total(lines: Line[]): number {
  const cents = lines.reduce((sum, it) => sum + it.price * it.count, 0);
  return roundCents(cents);
}
```

What the three baskets of the test say, before and after:

| Basket | Till | Receipt before | Receipt now |
| --- | --- | --- | --- |
| Three breads | 41.97 | 41.96 | 41.97 |
| Milk and tea | 8.40 | 8.40 | 8.40 |
| A whole week | 1,203.55 | 1,203.52 | 1,203.55 |

Both now add up the same way:

$$\\text{total} = \\text{round}\\left(\\sum_{i=1}^{n} p_i \\cdot c_i\\right)$$

The [notes on rounding](https://example.com/rounding) say the same for the tax. **All 48 tests pass**, and the receipts of \
last week are right again when somebody prints them anew.";

/// How many letters come at once, as `nova-agents/tests/seen/claude.jsonl` has them from a real turn.
const LETTERS: [usize; 27] =
    [6, 6, 23, 15, 18, 10, 4, 12, 5, 36, 5, 10, 8, 10, 2, 17, 18, 16, 16, 11, 11, 8, 3, 19, 17, 15, 47];
/// Milliseconds before each. Nobody keeps these, so they are the pauses of the pretend agent, and one long one.
const PAUSES: [f64; 17] =
    [30.0, 20.0, 90.0, 45.0, 15.0, 120.0, 60.0, 30.0, 190.0, 20.0, 45.0, 15.0, 60.0, 90.0, 30.0, 45.0, 640.0];

/// What the engine says and when.
struct Reel {
    at: f64,
    wall: Ms,
    thing: Thing,
    rev: u64,
    n: u64,
    all: VecDeque<(f64, String, Down)>,
    /// When each item began.
    began: HashMap<ItemId, Ms>,
    /// What the person presses, and when.
    presses: VecDeque<(f64, &'static str)>,
    /// Where the wheel is turned, when, and how far.
    turns: VecDeque<(f64, &'static str, f32)>,
}

impl Reel {
    fn says(&mut self, what: &str, down: Down) {
        self.all.push_back((self.at, what.into(), down));
    }

    fn marks(&mut self, it: &Thing) {
        self.rev += 1;
        let row = Row::Thing(Thing { rev: self.rev, ..it.clone() });
        self.says("mark", Down::Rows { rev: self.rev, rows: vec![row], anew: false });
    }

    fn works(&mut self, work: Work) {
        self.thing.mark = Mark::Working { work };
        self.marks(&self.thing.clone());
    }

    fn item(&mut self, what: &str, id: ItemId, n: u64, body: Body) {
        self.rev += 1;
        // An engine sends the time at which it began, however much more it says.
        let at = *self.began.entry(id).or_insert(self.wall + self.at as Ms);
        let items = vec![Item { id, thing: self.thing.id, n, rev: self.rev, at, run: None, stands: None, body }];
        self.says(what, Down::Items { thing: self.thing.id, rev: self.rev, items, older: None, anew: false });
    }

    fn next(&mut self) -> (ItemId, u64) {
        self.n += 1;
        (ItemId::new(), self.n)
    }

    /// Words as they come: the first with their item, and all of them once more at the end.
    fn streams(&mut self, what: &str, text: &str, body: impl Fn(String, Option<Ms>) -> Body) {
        self.streams_in(what, text, &LETTERS, &PAUSES, body);
    }

    /// The same in pieces of so many letters, so many milliseconds apart.
    fn streams_in(
        &mut self,
        what: &str,
        text: &str,
        letters: &[usize],
        pauses: &[f64],
        body: impl Fn(String, Option<Ms>) -> Body,
    ) {
        let ((id, n), began, mut had) = (self.next(), self.at, 0);
        for (letters, pause) in letters.iter().cycle().zip(pauses.iter().cycle()) {
            let to = text.ceil_char_boundary((had + letters).min(text.len()));
            if had == 0 {
                self.item(&format!("{what} begins"), id, n, body(text[..to].into(), None));
            } else {
                let (at, text) = (had as u64, text[had..to].to_owned());
                self.says("words", Down::Grow { thing: self.thing.id, item: id, at, text });
            }
            had = to;
            if had == text.len() {
                break;
            }
            self.at += pause;
        }
        self.at += 40.0;
        self.item(&format!("{what} ends"), id, n, body(text.into(), Some((self.at - began) as Ms)));
    }

    fn thinks(&mut self, text: &str) {
        self.works(Work::Think);
        self.streams("thought", text, |text, took| Body::Thought { text, took });
    }

    fn writes(&mut self, what: &str, text: &str) {
        self.streams(what, text, |text, took| Body::Words { text, done: took.is_some() });
    }

    /// A command: what it prints comes in pieces, then how it ended.
    fn runs(&mut self, command: &str, why: &str, prints: &[&str], ms: f64, result: &str) {
        self.works(Work::Run);
        let ((id, n), mut call) = (
            self.next(),
            Call {
                tool: Tool::Run,
                target: command.into(),
                why: why.into(),
                state: CallState::Running,
                ..Call::default()
            },
        );
        self.item("command begins", id, n, Body::Call(call.clone()));
        for line in prints {
            self.at += ms / (prints.len() + 1) as f64;
            call.out += line;
            call.out.push('\n');
            call.said = Some(self.wall + self.at as Ms);
            self.item("command prints", id, n, Body::Call(call.clone()));
        }
        self.at += ms / (prints.len() + 1) as f64;
        (call.state, call.result, call.took) = (CallState::Done, result.into(), Some(ms as Ms));
        self.item("command ends", id, n, Body::Call(call));
    }

    /// The command that ended last did not go well.
    fn fails(&mut self) {
        let Some((_, _, Down::Items { items, .. })) = self.all.back_mut() else { panic!("a command") };
        let Body::Call(call) = &mut items[0].body else { panic!("a command") };
        call.state = CallState::Failed;
    }

    fn helps(&mut self, name: &str, ms: f64) {
        self.works(Work::Help);
        let mut helper =
            Thing::new(ThingId::new(), self.thing.workspace, Kind::Thread { pick: None }, name.into(), self.wall);
        (helper.inside, helper.from) = (true, Some(self.thing.id));
        helper.mark = Mark::Working { work: Work::Read };
        helper.line = "Reads receipt.ts".into();
        let (id, n) = self.next();
        let mut call = Call {
            tool: Tool::Agent,
            target: name.into(),
            kind: "Explore".into(),
            helper: Some(helper.id),
            ..Call::default()
        };
        self.item("helper begins", id, n, Body::Call(call.clone()));
        self.at += 60.0;
        self.marks(&helper);
        self.at += ms / 2.0;
        helper.line = "Reads basket.test.ts".into();
        self.marks(&helper);
        self.at += ms / 2.0;
        helper.mark = Mark::Seen;
        self.marks(&helper);
        (call.state, call.took) = (CallState::Done, Some(ms as Ms));
        call.result = "Both places round, and nobody else does.".into();
        self.item("helper ends", id, n, Body::Call(call));
    }
}

pub(super) fn said(text: &str) -> Body {
    let text = text.into();
    Body::Said(Said {
        by: Who::Me,
        text,
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

/// A talk with something in it, and a question that nobody has answered yet.
fn begins(s: &mut Screen) -> Reel {
    // Its engine rests from here on, so that only what is said here comes.
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.run(1000.0);
    let (wall, thing) = (crate::nova::now(), thing(s));
    WALL.set(Some(wall));
    let days = (1..9).map(|n| format!("{n}. The basket of day {n} is right to the cent.\n")).collect::<String>();
    let before = [
        (ItemId::new(), said("Are the baskets of last week right?")),
        (ItemId::new(), Body::Words { text: format!("I counted all of them again.\n\n{days}"), done: true }),
        (ItemId::new(), Body::Ended(Ended { took: 21_000, ..Ended::default() })),
        (ItemId::new(), said("The total on the receipt is one cent less than at the till. Can you find out why?")),
    ];
    let items = before.into_iter().zip(1..).map(|((id, body), n)| {
        let at = if n == 4 { wall } else { wall - 540_000 };
        Item { id, thing, n, rev: 50, at, run: None, stands: None, body }
    });
    let down = Down::Items { thing, rev: 50, items: items.collect(), older: Some(false), anew: true };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    s.run(400.0);
    let mut it = s.window.nova.desk.thing(thing).unwrap().clone();
    it.name = "Receipt one cent off".into();
    let mut reel = Reel {
        at: 300.0,
        wall,
        rev: it.rev + 1000,
        thing: it,
        n: 4,
        all: VecDeque::new(),
        began: HashMap::new(),
        presses: VecDeque::new(),
        turns: VecDeque::new(),
    };
    reel.works(Work::Think);
    reel.at += 900.0;
    reel
}

/// The turn. The pauses between its steps are the middle ones of 14,000 steps of real sessions.
fn turn(s: &mut Screen) -> Reel {
    let mut reel = begins(s);
    reel.thinks(THOUGHT);
    reel.writes("line", "I look at how the till and the receipt round, then I run what tests them.");
    reel.at += 1300.0;
    reel.runs(
        "rg -n roundCents src",
        "Find who rounds",
        &["src/pay/till.ts:20", "src/pay/receipt.ts:44"],
        300.0,
        "2 lines",
    );
    reel.at += 1100.0;
    let prints = ["pay/till 21 passed", "pay/basket 14 passed", "pay/receipt 11 passed", "2 failed"];
    reel.runs("npm test -- pay", "Run the tests of the till", &prints, 2200.0, "46 passed");
    reel.at += 1100.0;
    reel.runs("git log --oneline -5 -- src/pay/receipt.ts", "See when it began", &["5 commits"], 200.0, "5 lines");
    reel.at += 900.0;
    reel.helps("Who else rounds", 2400.0);
    reel.at += 700.0;
    reel.thinks(AGAIN);
    reel.works(Work::Write);
    reel.writes("answer", ANSWER);
    reel.at += 120.0;
    let (id, n) = reel.next();
    let took = reel.at as Ms;
    reel.item("turn ends", id, n, Body::Ended(Ended { took, ..Ended::default() }));
    reel.thing.mark = Mark::Seen;
    reel.marks(&reel.thing.clone());
    reel
}

/// Thoughts right before steps, as Codex sends them with a bold line and OMP without a word between.
fn thoughts(s: &mut Screen, codex: bool) -> Reel {
    let mut reel = begins(s);
    if codex {
        reel.writes("line", "I look at how the till and the receipt round.");
        reel.runs("rg -n roundCents src", "Find who rounds", &["src/pay/till.ts:20"], 300.0, "1 line");
        reel.at += 300.0;
        reel.thinks(
            "**Checking who rounds**\n\nThe till rounds once at the end. The receipt rounds each line and adds then.",
        );
        reel.at += 700.0;
    } else {
        reel.thinks(THOUGHT);
        reel.at += 200.0;
        reel.runs("rg -n roundCents src", "Find who rounds", &["src/pay/till.ts:20"], 900.0, "1 line");
        reel.at += 200.0;
    }
    reel.runs("npm test -- pay", "Run the tests of the till", &["2 failed"], 1500.0, "46 passed");
    reel.at += 200.0;
    if !codex {
        reel.thinks(AGAIN);
        reel.at += 200.0;
    }
    reel.writes("line", "The receipt rounds twice. I put both in one place.");
    reel.at += 200.0;
    reel.runs("npm test", "Run all tests", &["48 passed"], 700.0, "48 passed");
    reel.at += 300.0;
    reel.writes(
        "answer",
        "Both call one function now, and the receipts of last week are right when somebody prints them anew.",
    );
    reel
}

/// Who works in the story, by what each sends beside a step: OMP a sentence for every one, Claude one for its commands, and
/// Codex a headline for what it thinks.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Omp,
    Claude,
    Codex,
}

impl Reel {
    fn step(&mut self, tool: Tool, target: &str, why: &str, changed: Option<(u32, u32)>, ms: f64) {
        self.works(if tool == Tool::Read { Work::Read } else { Work::Run });
        let (id, n) = self.next();
        let (target, why) = (target.into(), why.into());
        let mut call = Call { tool, target, why, state: CallState::Running, ..Call::default() };
        self.item("step begins", id, n, Body::Call(call.clone()));
        self.at += ms;
        call.changes = changed.map(|(added, removed)| Changes { files: 1, added, removed });
        (call.state, call.took) = (CallState::Done, Some(ms as Ms));
        self.item("step ends", id, n, Body::Call(call));
        self.at += 350.0;
    }
}

/// One turn with many steps in a row, two sentences and an answer. `half`: only until the middle of the work.
fn story(s: &mut Screen, by: By, half: bool) -> Reel {
    let mut reel = begins(s);
    let thinks = |reel: &mut Reel, name: &str, text: &str| {
        let text = if by == By::Codex { format!("**{name}**\n\n{text}") } else { text.to_owned() };
        reel.thinks(&text);
        reel.at += 250.0;
    };
    let says = |tool: &Tool, why: &str| match by {
        By::Omp => why.to_owned(),
        By::Claude if *tool == Tool::Run => why.to_owned(),
        _ => String::new(),
    };
    let first: [(Tool, &str, &str, Option<(u32, u32)>, f64); 12] = [
        (Tool::Search, "roundCents", "Finding who rounds", None, 400.0),
        (Tool::Read, "src/pay/till.ts", "Reading how the till adds", None, 300.0),
        (Tool::Read, "src/pay/receipt.ts", "Reading how the receipt adds", None, 300.0),
        (Tool::Run, "git log --oneline -5 -- src/pay/receipt.ts", "Checking when it began", None, 700.0),
        (Tool::Read, "src/pay/basket.ts", "Reading the basket", None, 300.0),
        (Tool::Read, "tests/basket.test.ts", "Reading the tests of the basket", None, 300.0),
        (Tool::Run, "npm test -- pay", "Running tests of the till", None, 1600.0),
        (Tool::Write, "src/pay/money.ts", "Writing one place that rounds", Some((14, 0)), 500.0),
        (Tool::Write, "src/pay/till.ts", "Using it in the till", Some((3, 5)), 400.0),
        (Tool::Write, "src/pay/receipt.ts", "Using it in the receipt", Some((4, 9)), 400.0),
        (Tool::Run, "npm run lint", "Checking the style", None, 900.0),
        (Tool::Run, "npm test", "Running all tests", None, 1500.0),
    ];
    for (n, (tool, target, why, changed, ms)) in first.into_iter().enumerate() {
        match n {
            0 => thinks(&mut reel, "Looking for who rounds", "The till and the receipt differ by one cent."),
            4 => {
                thinks(&mut reel, "Comparing both places", "The till rounds once, and the receipt rounds each line.");
                thinks(&mut reel, "Choosing the smallest change", "One function for both is enough.");
            }
            6 => reel.helps("Who else rounds", 1400.0),
            10 if half => return reel,
            _ => {}
        }
        let why = says(&tool, why);
        reel.step(tool, target, &why, changed, ms);
    }
    reel.writes("line", "Both places round the same way now. I look at the old receipts as well.");
    reel.at += 500.0;
    for (target, why) in [("docs/rounding.md", "Reading the notes"), ("tests/old.test.ts", "Reading the old receipts")]
    {
        reel.step(Tool::Read, target, &says(&Tool::Read, why), None, 500.0);
    }
    reel.works(Work::Write);
    reel.writes(
        "answer",
        "Both call one function now, and the receipts of last week are right when somebody prints them anew.",
    );
    reel.at += 120.0;
    let (id, n) = reel.next();
    let took = reel.at as Ms;
    reel.item("turn ends", id, n, Body::Ended(Ended { took, ..Ended::default() }));
    reel.thing.mark = Mark::Seen;
    reel.marks(&reel.thing.clone());
    reel
}

impl Reel {
    /// A call as it goes by: what it is, then what came of it.
    fn calls(&mut self, by: By, tool: Tool, target: &str, why: &str, result: &str, ms: f64) {
        let why = if by == By::Claude && tool == Tool::Run { why.into() } else { String::new() };
        self.goes(Call { tool, target: target.into(), why, ..Call::default() }, result, ms);
    }

    fn changes(&mut self, file: &str, out: &str, ms: f64) {
        let lines = |sign| out.lines().filter(|it| it.starts_with(sign)).count() as u32;
        let changes = Some(Changes { files: 1, added: lines('+'), removed: lines('-') });
        self.goes(Call { tool: Tool::Write, target: file.into(), changes, out: out.into(), ..Call::default() }, "", ms);
    }

    fn goes(&mut self, ends: Call, result: &str, ms: f64) {
        self.works(match ends.tool {
            Tool::Read => Work::Read,
            Tool::Write => Work::Write,
            _ => Work::Run,
        });
        let (id, n) = self.next();
        let begins = Call { state: CallState::Running, out: String::new(), changes: None, ..ends.clone() };
        self.item("step begins", id, n, Body::Call(begins));
        self.at += ms;
        let ends = Call { state: CallState::Done, took: Some(ms as Ms), result: result.into(), ..ends };
        self.item("step ends", id, n, Body::Call(ends));
        self.at += if ms < 100.0 { 10.0 } else { 350.0 };
    }

    /// It looks at something, and the picture of that comes a little later.
    fn looks(&mut self, name: &str, picture: String) {
        let (id, n) = self.next();
        for picture in [String::new(), picture] {
            let did = Did {
                what: What::Looked,
                thing: None,
                name: name.into(),
                no: None,
                picture: Some(picture),
                sign_in: None,
                set: None,
                drew: None,
                said: None,
                sorted: None,
                leads: None,
                shown: false,
                url: None,
            };
            self.item("look", id, n, Body::Did(did));
            self.at += 900.0;
        }
    }
}

/// A turn with everything a person wants to see go by: two services, a search, files, changed lines, tests and pictures. Then
/// it is over, and a press opens what it did.
fn work(s: &mut Screen, by: By) -> Reel {
    let shots = [("before", [244, 241, 234, 255]), ("after", [236, 244, 238, 255])]
        .map(|it| page_png(s, &format!("{}.png", it.0), it.1));
    let mut reel = begins(s);
    let thinks = |reel: &mut Reel, name: &str, text: &str| {
        reel.thinks(&if by == By::Codex { format!("**{name}**\n\n{text}") } else { text.to_owned() });
        reel.at += 200.0;
    };
    let [linear, gmail] = match by {
        By::Codex => ["linear get_issue", "codex_apps gmail_search_threads"],
        _ => ["claude_ai_Linear get_issue", "claude_ai_Gmail search_threads"],
    };
    let other = |it: &str| Tool::Other(it.into());
    reel.writes("line", "I'll find where the cent goes missing.");
    reel.at += 500.0;
    reel.calls(by, other(linear), "Receipt is one cent short", "", "In progress", 1100.0);
    reel.calls(by, other(gmail), "receipt cent", "", "3 letters", 1000.0);
    thinks(&mut reel, "Comparing both places", THOUGHT);
    reel.calls(by, Tool::Search, "round(", "", "14 lines", 700.0);
    for file in ["src/till.ts", "src/tax.ts", "src/money.ts"] {
        reel.calls(by, Tool::Read, file, "", "", 40.0);
    }
    reel.calls(by, Tool::Read, "src/receipt.ts", "", "", 500.0);
    reel.calls(by, Tool::Run, "git log --oneline -12 -- src/receipt.ts", "See when it began", "12 lines", 700.0);
    let odd = "node -e \"console.log(require('./dist/till').total([3.35,4.2,2.445]))\"";
    reel.calls(by, Tool::Run, odd, "Add up one receipt both ways", "1 line", 900.0);
    thinks(&mut reel, "Choosing the smallest change", AGAIN);
    reel.changes(
        "src/receipt.ts",
        "@@ Line 24\n   for (const line of lines) {\n-    total += round(line.price * line.count)\n+    total += line.price * line.count\n   }\n-  return total\n+  return round(total)",
        900.0,
    );
    reel.calls(by, Tool::Run, "npm test receipt", "Run the tests of the receipt", "12 passed", 1600.0);
    reel.writes("line", "The tax line has to follow.");
    reel.at += 500.0;
    reel.changes(
        "src/tax.ts",
        "@@ Line 8\n-export const tax = (lines: Line[]) => sum(lines.map((it) => round(it.price * RATE)))\n+export const tax = (total: number) => round(total * RATE)",
        800.0,
    );
    reel.calls(by, Tool::Run, "npm test", "Run all tests", "48 passed", 1700.0);
    reel.calls(by, Tool::Run, "npm run build 2>&1 | tail -5", "Build the shop", "5 lines", 1000.0);
    for (name, shot) in ["Receipt 118", "Receipt 118 on a phone"].into_iter().zip(shots) {
        reel.looks(name, shot);
    }
    thinks(&mut reel, "Checking the receipt", "Both say 10.00 now, and nothing wraps on the phone.");
    reel.calls(by, Tool::Run, "git add src && git commit -m \"fix: round once\"", "Keep it", "3 lines", 600.0);
    reel.works(Work::Write);
    reel.writes(
        "answer",
        "The receipt and the till now show the same total. The receipt rounded each line, now it rounds once at the end. All 48 tests pass, and the receipts of last week are right when somebody prints them anew.",
    );
    reel.at += 120.0;
    let (id, n) = reel.next();
    let took = reel.at as Ms;
    reel.item("turn ends", id, n, Body::Ended(Ended { took, ..Ended::default() }));
    reel.thing.mark = Mark::Seen;
    reel.marks(&reel.thing.clone());
    reel.at += 2200.0;
    reel
}

#[test]
#[ignore = "a film to look at"]
fn film_of_work_claude() {
    film_of("work-claude", 1100.0, 760.0, true, |s| work(s, By::Claude));
}

#[test]
#[ignore = "a film to look at"]
fn film_of_work_codex() {
    film_of("work-codex", 1100.0, 760.0, true, |s| work(s, By::Codex));
}

#[test]
#[ignore = "a film to look at"]
fn film_of_the_story_omp() {
    film_of("story-omp", 1100.0, 760.0, true, |s| story(s, By::Omp, false));
}

#[test]
#[ignore = "a film to look at"]
fn film_of_the_story_claude() {
    film_of("story-claude", 1100.0, 760.0, true, |s| story(s, By::Claude, false));
}

#[test]
#[ignore = "a film to look at"]
fn film_of_the_story_codex() {
    film_of("story-codex", 1100.0, 760.0, true, |s| story(s, By::Codex, false));
}

/// The middle of the work, and the same once a press showed all of it.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_story() {
    for by in [By::Omp, By::Claude, By::Codex] {
        let mut s = Screen::new();
        let reel = story(&mut s, by, true);
        let ends = reel.at;
        WALL.set(Some(reel.wall + ends as Ms));
        let all = reel.all.into_iter().map(|it| it.2).collect();
        s.window.nova.hear(nova_desk::HERE, all);
        s.pictures.invalidate();
        s.run(1500.0);
        let sizes = [(480.0, 800.0), (860.0, 800.0), (1440.0, 900.0)];
        for look in ["night", "ultra"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.shots(&format!("story-{by:?}-{look}").to_lowercase(), &sizes, 600.0);
        }
    }
}

/// Where all words of the talk stand now.
fn seen(doc: &mut Document) -> serde_json::Value {
    let one = |doc: &Document, what| doc.query_all(what).unwrap()[0];
    let (scroll, dock) = (one(doc, ".talk-scroll"), one(doc, ".dock"));
    let (r, ends) = (doc.rect(scroll).raw(), doc.rect(dock).raw().y);
    let (mut words, mut below) = (vec![], vec![]);
    crate::eyes::lines(doc, scroll, [r.x, r.y], [r.y, r.y + r.h], &mut HashSet::new(), &mut words);
    crate::eyes::lines(doc, dock, [r.x, r.y], [r.y, r.y + r.h], &mut HashSet::new(), &mut below);
    let (y, most) = (doc.node(scroll).scroll.y, doc.max_scroll(scroll).y);
    json!({"y": y, "most": most, "ends": ends - r.y, "lines": words, "dock": below})
}

/// What stands there, as it goes to `ffmpeg`.
fn bytes(s: &mut Screen) -> Vec<u8> {
    let pixels = s.image().pixels;
    // SAFETY: `Rgba8` is `repr(transparent)` over four bytes, and the slice ends with the vector it is of.
    unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), pixels.len() * 4) }.to_vec()
}

/// Each system has its own.
const H264: &str = if cfg!(target_os = "macos") { "h264_videotoolbox" } else { "libx264" };

/// With `pictures` it is drawn, which takes minutes. Without there are the numbers.
fn film(wide: f32, high: f32, pictures: bool) {
    film_of(&format!("film-{wide}"), wide, high, pictures, turn);
}

fn film_of(called: &str, wide: f32, high: f32, pictures: bool, turn: impl Fn(&mut Screen) -> Reel) {
    film_in(Screen::new(), called, [wide, high], pictures, turn);
}

/// The same with the agents and looks of this window, which comes back as it is at the end.
fn film_in(
    mut s: Screen,
    called: &str,
    [wide, high]: [f32; 2],
    pictures: bool,
    turn: impl Fn(&mut Screen) -> Reel,
) -> Screen {
    let folder = std::env::var("NOVA_PICTURES").expect("a folder for the film");
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder).unwrap();
    // A red test runs once more, and what the first one made is what one looks at.
    let mut names = (1..).map(|n| if n == 1 { called.to_owned() } else { format!("{called}-again-{n}") });
    let name = names.find(|it| !folder.join(format!("{it}.jsonl")).exists()).unwrap();
    // GitHub's machines have none: then its pictures lie there one by one, 30 for each second, in dots of 100 %.
    let joins = pictures && Command::new("ffmpeg").arg("-version").stdout(Stdio::null()).status().is_ok();
    s.window.ui.set_viewport(wide, high, if pictures && !joins { 1.0 } else { 2.0 });
    s.window.rate.screen = 60.0;
    let mut reel = turn(&mut s);
    s.until("the talk stands", |s| s.says(".answer").contains("day 8"));
    s.run(1500.0);
    let size = format!("{}x{}", wide * 2.0, high * 2.0);
    let mut ffmpeg = joins.then(|| {
        Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-s",
                &size,
                "-r",
                "60",
                "-i",
                "-",
            ])
            .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv", "-c:v", H264, "-b:v", "24M"])
            .args(["-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
            .args(["-movflags", "+faststart"])
            .arg(folder.join(format!("{name}.mp4")))
            .stdin(Stdio::piped())
            .spawn()
            .expect("ffmpeg")
    });
    let mut to = ffmpeg.as_mut().and_then(|it| it.stdin.take());
    let mut numbers = std::fs::File::create(folder.join(format!("{name}.jsonl"))).unwrap();
    let (mut from, ends) = (s.now, reel.at + 2500.0);
    let (mut fed, mut image, mut drawn) = (0, vec![], 0);
    let begun = std::time::Instant::now();
    for n in 0..(ends * 0.06) as usize {
        let at = n as f64 * 1000.0 / 60.0;
        WALL.set(Some(reel.wall + at as Ms));
        let (mut now, mut what) = (vec![], vec![]);
        while reel.all.front().is_some_and(|it| it.0 <= at) {
            let (_, name, down) = reel.all.pop_front().unwrap();
            if let Down::Grow { text, .. } = &down {
                fed += text.len();
            }
            what.push(name);
            now.push(down);
        }
        if !now.is_empty() {
            s.window.nova.hear(nova_desk::HERE, now);
            // As its engine wakes the window.
            s.pictures.invalidate();
        }
        if let Some((_, it)) = reel.presses.pop_front_if(|it| it.0 <= at) {
            // The newest of those in sight.
            let it = *s.all(it).last().unwrap_or_else(|| panic!("no {it} in {}", s.text()));
            s.press_with(it, PointerButton::Primary);
            from = from.max(s.now - at);
        }
        if let Some((_, it, far)) = reel.turns.pop_front_if(|it| it.0 <= at) {
            s.wheel(it, far);
            from = from.max(s.now - at);
        }
        s.frame_at(from + at + 1.0);
        let draws = s.window.ui.needs_paint();
        if let Some(to) = &mut to {
            if draws || image.is_empty() {
                image = bytes(&mut s);
                drawn += 1;
            }
            to.write_all(&image).unwrap();
        } else if pictures && n % 2 == 0 {
            s.shot(&format!("{name}-{:03}", n / 2));
            drawn += 1;
        }
        let line = json!({"ms": at, "drawn": draws, "fed": fed, "what": what, "seen": seen(&mut s.window.ui)});
        writeln!(numbers, "{line}").unwrap();
    }
    drop(to);
    assert!(ffmpeg.is_none_or(|mut it| it.wait().unwrap().success()));
    println!("{wide}: {:.1} s, {drawn} pictures drawn in {:?}", ends / 1000.0, begun.elapsed());
    assert!(s.says(".answer").trim_end().ends_with("prints them anew."), "{}", s.says(".answer"));
    s
}

/// For the list that the owner looks at: the turn that is measured and one with forty steps, and each of them opened after it is over
/// (#755, number 182).
#[test]
#[ignore = "a film to look at"]
fn films_of_what_one_watches() {
    let turns: [(&str, fn(&mut Screen) -> Reel); 2] = [("chapters", chapters), ("forty", forty)];
    for (name, turn) in turns {
        for look in ["black", "night"] {
            let mut s = crate::six::with("claude");
            s.window.nova.act(|d| _ = d.set("frame", look));
            let mut s = film_in(s, &format!("{name}-{look}"), [860.0, 620.0], true, turn);
            let opens = *s.all(".took").last().unwrap();
            if s.says(".took.open").is_empty() {
                s.press_with(opens, PointerButton::Primary);
            }
            let still = |s: &mut Screen, what: &str| {
                s.over_nothing();
                s.run(1_000.0);
                s.wheel(".talk-scroll", 9_000.0);
                s.run(1_000.0);
                s.still(&format!("{name}-{look}-{what}"));
            };
            still(&mut s, "opened");
            if let Some(part) = s.all(".told-chapter").get(1).copied() {
                s.press_with(part, PointerButton::Primary);
                still(&mut s, "opened-part");
            }
        }
    }
}

#[test]
#[ignore = "a film to look at"]
fn film_of_a_turn_wide() {
    film(1440.0, 900.0, true);
}

#[test]
#[ignore = "a film to look at"]
fn film_of_a_turn_narrow() {
    film(860.0, 900.0, true);
}

#[test]
#[ignore = "a film to look at"]
fn film_of_thoughts_codex() {
    film_of("thoughts-codex", 1100.0, 760.0, true, |s| thoughts(s, true));
}

#[test]
#[ignore = "a film to look at"]
fn film_of_thoughts_omp() {
    film_of("thoughts-omp", 1100.0, 760.0, true, |s| thoughts(s, false));
}

#[test]
#[ignore = "numbers to look at"]
fn numbers_of_a_turn_wide() {
    film(1440.0, 900.0, false);
}

#[test]
#[ignore = "numbers to look at"]
fn numbers_of_a_turn_narrow() {
    film(860.0, 900.0, false);
}

/// The same moments of the same turn in every version, so that one can lay them side by side. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn photos_of_a_turn() {
    for look in ["night", "black"] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.window.rate.screen = 60.0;
        s.window.nova.act(|d| _ = d.set("frame", look));
        let mut reel = turn(&mut s);
        s.until("the talk stands", |s| s.says(".answer").contains("day 8"));
        s.run(1500.0);
        // So many milliseconds after each of these.
        let mut moments = VecDeque::from([
            ("thought begins", 1300.0, "1-thinks"),
            ("command prints", 600.0, "2-runs"),
            ("helper begins", 900.0, "3-helps"),
            ("answer begins", 4000.0, "4-writes"),
            ("turn ends", 1500.0, "5-done"),
        ]);
        let (from, ends) = (s.now, reel.at + 2500.0);
        let mut due: Option<(f64, &str)> = None;
        for n in 0..(ends * 0.06) as usize {
            let at = n as f64 * 1000.0 / 60.0;
            WALL.set(Some(reel.wall + at as Ms));
            let mut now = vec![];
            while reel.all.front().is_some_and(|it| it.0 <= at) {
                let (_, name, down) = reel.all.pop_front().unwrap();
                if due.is_none() && moments.front().is_some_and(|it| it.0 == name) {
                    due = moments.pop_front().map(|it| (at + it.1, it.2));
                }
                now.push(down);
            }
            if !now.is_empty() {
                s.window.nova.hear(nova_desk::HERE, now);
                s.pictures.invalidate();
            }
            s.frame_at(from + at + 1.0);
            if let Some((_, called)) = due.take_if(|it| it.0 <= at) {
                s.shot(&format!("turn-{look}-{called}"));
            }
        }
        WALL.set(None);
        assert!(moments.is_empty() && due.is_none(), "{look}: {moments:?}");
    }
}

/// A turn in which the tests fail, what is wrong is mended and they pass. `red`: they fail once more at its end.
fn mends(s: &mut Screen, red: bool) -> Reel {
    let mut reel = begins(s);
    reel.writes("line", "I'll run the tests of the receipt first.");
    reel.at += 400.0;
    reel.calls(By::Claude, Tool::Search, "round(", "", "14 matches", 500.0);
    reel.calls(By::Claude, Tool::Read, "src/receipt.ts", "", "", 300.0);
    let lines = [
        "> shop@4.1.0 test",
        "> node --test test",
        "ok 1 - adds up the lines",
        "ok 2 - takes the tax",
        "not ok 3 - ends as the till does",
        "  expected 10.00, got 9.99",
    ];
    reel.runs("npm test receipt", "Run the tests of the receipt", &lines, 2400.0, "1 failed");
    reel.fails();
    reel.at += 1500.0;
    reel.changes(
        "src/receipt.ts",
        "@@ Line 24\n   for (const line of lines) {\n-    total += round(line.price * line.count)\n+    total += line.price * line.count\n   }\n-  return total\n+  return round(total)",
        900.0,
    );
    reel.at += 900.0;
    let good = ["ok 1 - adds up the lines", "ok 2 - takes the tax", "ok 3 - ends as the till does"];
    reel.runs("npm test receipt", "Run the tests of the receipt", &good, 1500.0, "48 passed");
    reel.at += 1500.0;
    if red {
        reel.runs("npm test", "Run all tests", &lines, 1200.0, "1 failed");
        reel.fails();
    }
    reel.works(Work::Write);
    reel.writes(
        "answer",
        "The receipt rounds once at the end now, and it is the same as what the till prints them anew.",
    );
    reel.at += 120.0;
    let ((id, n), took) = (reel.next(), reel.at as Ms);
    reel.item("turn ends", id, n, Body::Ended(Ended { took, ..Ended::default() }));
    reel.thing.mark = Mark::Seen;
    reel.marks(&reel.thing.clone());
    reel.at += 1500.0;
    reel
}

impl Reel {
    /// The answer, and the end of the turn.
    fn ends(&mut self, answer: &str) {
        self.works(Work::Write);
        self.writes("answer", answer);
        self.at += 120.0;
        let ((id, n), took) = (self.next(), self.at as Ms);
        self.item("turn ends", id, n, Body::Ended(Ended { took, ..Ended::default() }));
        self.thing.mark = Mark::Seen;
        self.marks(&self.thing.clone());
        self.at += 1500.0;
    }
}

const SHORT: &str = "The receipt rounds once at the end now, and it is the same as what the till prints. All 48 tests pass, and the receipts of \
    last week are right when somebody prints them anew.";

/// Three chapters of a turn: four files read one after the other, a step that takes eight seconds, tests that fail and are put
/// right (LEAD, 30 December, 23:44, #730).
fn chapters(s: &mut Screen) -> Reel {
    let by = By::Claude;
    let mut reel = begins(s);
    reel.writes("line", "I'll look where the two totals part.");
    reel.at += 400.0;
    reel.calls(by, Tool::Search, "round(", "", "14 matches", 500.0);
    for file in ["src/receipt.ts", "src/till.ts", "src/tax.ts", "src/money.ts"] {
        reel.calls(by, Tool::Read, file, "", "", 450.0);
    }
    reel.thinks(AGAIN);
    reel.at += 300.0;
    reel.writes("line", "Now the receipt rounds once, at the end.");
    reel.at += 300.0;
    reel.changes(
        "src/receipt.ts",
        "@@ Line 24\n   for (const line of lines) {\n-    total += round(line.price * line.count)\n+    total += line.price * line.count\n   }\n-  return total\n+  return round(total)",
        900.0,
    );
    reel.changes(
        "src/tax.ts",
        "@@ Line 8\n-export const tax = (lines: Line[]) => sum(lines.map((it) => round(it.price * RATE)))\n+export const tax = (total: number) => round(total * RATE)",
        800.0,
    );
    let red = [
        "ok 1 - adds up the lines",
        "ok 2 - takes the tax",
        "not ok 3 - ends as the till does",
        "  expected 10.00, got 9.99",
    ];
    reel.runs("npm test receipt", "Run the tests of the receipt", &red, 1800.0, "1 failed");
    reel.fails();
    reel.at += 900.0;
    reel.changes(
        "src/receipt.ts",
        "@@ Line 31\n-  return round(total) + round(tax(total))\n+  return round(total + tax(total))",
        800.0,
    );
    let good = ["ok 1 - adds up the lines", "ok 2 - takes the tax", "ok 3 - ends as the till does"];
    reel.runs("npm test receipt", "Run the tests of the receipt", &good, 1500.0, "12 passed");
    reel.at += 400.0;
    reel.writes("line", "The whole shop has to agree with it.");
    reel.at += 300.0;
    let all: Vec<_> =
        (1..=24).map(|n| format!("ok {n} - {}", ["prices", "baskets", "receipts", "letters"][n % 4])).collect();
    let all: Vec<_> = all.iter().map(|it| &**it).collect();
    reel.runs("npm test", "Run all tests", &all, 8_000.0, "48 passed");
    reel.at += 300.0;
    reel.runs("npm run build", "Build the shop", &["vite v7.1", "built in 0.9 s"], 1_200.0, "no output");
    reel.calls(by, Tool::Run, "git diff --stat", "See what changed", "2 files", 400.0);
    reel.ends(SHORT);
    // "One second after a turn all its work is one line over the answer" (LEAD, 31 December, #743). One press opens it, one shuts it.
    reel.at += 1500.0;
    for _ in 0..2 {
        reel.presses.push_back((reel.at, ".took"));
        reel.at += 1500.0;
    }
    reel
}

/// Forty steps, one after the other, with one in the middle that fails and that nobody puts right.
fn forty(s: &mut Screen) -> Reel {
    let by = By::Claude;
    let mut reel = begins(s);
    let parts = ["prices", "baskets", "receipts", "letters", "export"];
    for (n, part) in parts.into_iter().enumerate() {
        reel.writes("line", &format!("I'll go through the {part}."));
        reel.at += 250.0;
        reel.calls(by, Tool::Search, &format!("round{n}("), "", &format!("{} matches", n + 2), 260.0);
        for file in ["index", "total", "lines"] {
            reel.calls(by, Tool::Read, &format!("src/{part}/{file}.ts"), "", "", 220.0);
        }
        reel.changes(&format!("src/{part}/total.ts"), "@@ Line 4\n-  return total\n+  return round(total)", 420.0);
        reel.changes(&format!("src/{part}/total.ts"), "@@ Line 9\n-  old()\n+  one()\n+  two()", 420.0);
        if n == 2 {
            let red = ["ok 1 - adds up", "not ok 2 - ends as the till does", "  expected 10.00, got 9.99"];
            reel.runs(&format!("npm test {part}"), "Run the tests of the receipts", &red, 900.0, "1 failed");
            reel.fails();
            reel.at += 500.0;
        } else {
            reel.runs(
                &format!("npm test {part}"),
                "",
                &["ok 1 - adds up", "ok 2 - ends as the till does"],
                900.0,
                "2 passed",
            );
        }
        reel.calls(by, Tool::Run, &format!("npx prettier --check src/{part}"), "", "no output", 260.0);
    }
    reel.ends(SHORT);
    reel
}

/// "When it's running a command, a long command, what's that going to look like?" (54): 3,000 lines in nine seconds. The person
/// opens the step, goes back a little so that it prints behind the box, and has words in the box.
fn long_command(s: &mut Screen) -> Reel {
    let mut reel = begins(s);
    s.types("Take the smaller change first, and say what it costs.");
    reel.writes("line", "I run all of the tests, with every basket of the last years.");
    let one = |n: usize| format!("ok {n} - the basket of day {n} is right to the cent ({} ms)", n * 7 % 90);
    let prints: Vec<_> =
        (0..180).map(|n| (0..17).map(|it| one(n * 17 + it + 1)).collect::<Vec<_>>().join("\n")).collect();
    let begins = reel.at;
    reel.runs("npm test", "", &prints.iter().map(|it| &**it).collect::<Vec<_>>(), 9_000.0, "3060 passed");
    reel.presses.push_back((begins + 1_200.0, ".told-runs > .told-does"));
    reel.turns.push_back((begins + 2_200.0, ".told-runs > .told-does", -200.0));
    reel.ends(SHORT);
    reel
}

#[test]
#[ignore = "a film to look at"]
fn film_of_a_long_command_behind_the_box() {
    for look in ["night", "black"] {
        film_of(&format!("command-{look}"), 1440.0, 900.0, true, |s| {
            s.window.nova.act(|d| _ = d.set("frame", look));
            long_command(s)
        });
    }
}

/// The same as a test: while 3,000 lines go by behind the box its words are read in each picture, nothing in it flickers, and
/// neither the box nor the talk above it moves.
#[test]
fn a_long_command_behind_the_box_leaves_it_to_be_read_and_moves_nothing() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1100.0, 800.0, 2.0);
    let reel = long_command(&mut s);
    let opens = reel.presses[0].0;
    let ends = reel.all.iter().find(|it| it.1 == "command ends").unwrap().0;
    let stands = |s: &mut Screen| [".dock .box", ".told-runs > .told-does"].map(|it| s.rect(s.one(it)));
    let (mut done, mut first, mut last, mut seen, mut printed) = (0, None, None, 0, std::collections::HashSet::new());
    plays(&mut s, Reel { presses: VecDeque::new(), turns: VecDeque::new(), ..reel }, |s, at| {
        if done == 0 && at >= opens {
            let it = s.one(".told-runs > .told-does");
            s.press_with(it, PointerButton::Primary);
            done = 1;
        } else if done == 1 && at >= opens + 1_000.0 {
            s.wheel(".told-runs > .told-does", -200.0);
            s.over_nothing();
            done = 2;
        }
        if at < opens + 2_000.0 || at > ends - 100.0 || (at * 0.06).round() as usize % 6 != 0 {
            return;
        }
        let [x, y, w, h] = s.rect(s.one(".dock .box"));
        let [_, top, _, high] = s.rect(s.one(".told-runs .told-out pre"));
        assert!(top < y && top + high > y + h / 2.0, "it prints behind the box: {top} and {high}, and the box at {y}");
        let stand = stands(s);
        assert_eq!(*first.get_or_insert(stand), stand, "at {at}");
        printed.insert(s.window.ui.text_content(s.one(".told-runs .told-out pre")).len());
        // Beside its words, between them and its foot.
        let dots = crate::tests::dots(&s.image(), [x + w * 0.62, y + 8.0, w * 0.3, h * 0.4]);
        let paper = *dots.iter().max_by_key(|it| it.0[1]).unwrap();
        let style = &s.window.ui.node(s.one(".dock .field")).style().computed;
        let [typed, quiet] = ["--words", "--words3"].map(|it| style.var_color(it).unwrap().to_rgba8().rgb());
        assert!(quiet.contrast(paper.rgb()) >= 4.5 && typed.contrast(paper.rgb()) >= 9.0, "at {at}: on {paper:?}");
        let was = last.replace(dots.clone()).unwrap_or_else(|| dots.clone());
        let flickers = dots.iter().zip(&was).map(|(a, b)| a.0[1].abs_diff(b.0[1])).max().unwrap();
        assert!(flickers <= 4, "at {at} a dot in the box goes {flickers} up or down in a tenth of a second");
        seen += 1;
    });
    assert!(done == 2 && seen > 40 && printed.len() >= 5, "{seen} pictures looked at, {printed:?}");
}

/// How wide the lead's own film is.
const NARROW: f32 = 620.0;

fn black(s: &mut Screen, turn: impl Fn(&mut Screen) -> Reel) -> Reel {
    s.window.nova.act(|d| _ = d.set("frame", "black"));
    turn(s)
}

#[test]
#[ignore = "a film to look at"]
fn film_of_chapters() {
    film_of("chapters-black", NARROW, 860.0, true, |s| black(s, chapters));
}

#[test]
#[ignore = "a film to look at"]
fn film_of_work_narrow() {
    film_of("work-black", NARROW, 860.0, true, |s| black(s, |s| work(s, By::Claude)));
}

#[test]
#[ignore = "a film to look at"]
fn film_of_forty_steps() {
    film_of("forty-black", NARROW, 860.0, true, |s| black(s, forty));
}

/// A step as Claude Code tells of one: nothing of what it prints comes before its end.
impl Reel {
    fn runs_silent(&mut self, command: &str, why: &str, out: &str, ms: f64, result: &str, well: bool) {
        self.works(Work::Run);
        let (id, n) = self.next();
        let mut call = Call {
            tool: Tool::Run,
            target: command.into(),
            why: why.into(),
            state: CallState::Running,
            ..Call::default()
        };
        self.item("command begins", id, n, Body::Call(call.clone()));
        self.at += ms;
        call.out = out.into();
        (call.state, call.result, call.took) =
            (if well { CallState::Done } else { CallState::Failed }, result.into(), Some(ms as Ms));
        self.item("command ends", id, n, Body::Call(call));
    }
}

const FOLD: &str = ".told-quiet[aria-expanded=false]";

/// "i like this folded section thing […] just what happens when its unfolded is a little flawed sometimes with test being ran
/// and so on" (the owner, 1 January, 17:46Z). Somebody opens the line of a section while its tests run, fail, are mended and
/// run again.
fn open_fold(s: &mut Screen, silent: bool, opens: usize) -> Reel {
    let by = By::Claude;
    let mut reel = begins(s);
    reel.writes("line", "I'll look where the two totals part.");
    reel.at += 400.0;
    reel.calls(by, Tool::Search, "round(", "", "14 matches", 500.0);
    for file in ["src/receipt.ts", "src/till.ts", "src/tax.ts"] {
        reel.calls(by, Tool::Read, file, "", "", 450.0);
    }
    reel.at += 500.0;
    let long = |to: usize, red: bool| -> Vec<String> {
        let mut all: Vec<_> =
            (1..=to).map(|n| format!("ok {n} - {}", ["prices", "baskets", "receipts", "letters"][n % 4])).collect();
        if red {
            all.push("not ok 31 - ends as the till does".into());
            all.push("  expected 10.00, got 9.99".into());
        }
        all
    };
    let runs = |reel: &mut Reel, command: &str, why: &str, to: usize, ms: f64, result: &str, well: bool| {
        let all = long(to, !well);
        if silent {
            reel.runs_silent(command, why, &all.join("\n"), ms, result, well);
        } else {
            reel.runs(command, why, &all.iter().map(|it| &**it).collect::<Vec<_>>(), ms, result);
            if !well {
                reel.fails();
            }
        }
    };
    let begins = reel.at;
    runs(&mut reel, "npm test receipt", "Run the tests of the receipt", 30, 4_000.0, "1 failed", false);
    // Before the tests, while they run, or a step that runs itself.
    let press = [begins - 300.0, begins + 2_000.0, begins + 2_000.0][opens];
    reel.presses.push_back((press, if opens == 2 { ".told-runs > .told-does" } else { FOLD }));
    reel.at += 900.0;
    reel.calls(by, Tool::Read, "src/money.ts", "", "", 400.0);
    reel.changes(
        "src/receipt.ts",
        "@@ Line 24\n   for (const line of lines) {\n-    total += round(line.price * line.count)\n+    total += line.price * line.count\n   }\n-  return total\n+  return round(total)",
        900.0,
    );
    reel.at += 700.0;
    runs(&mut reel, "npm test receipt", "Run the tests of the receipt", 31, 3_500.0, "31 passed", true);
    reel.at += 900.0;
    reel.writes("line", "The whole shop has to agree with it.");
    reel.at += 300.0;
    runs(&mut reel, "npm test", "Run all tests", 60, 5_000.0, "60 passed", true);
    reel.at += 600.0;
    reel.calls(by, Tool::Run, "git diff --stat", "See what changed", "2 files", 400.0);
    reel.ends(SHORT);
    reel
}

#[test]
#[ignore = "a film to look at"]
fn film_of_an_open_fold() {
    let all = std::env::var("NOVA_FILMS").unwrap_or("wide,narrow".into());
    for (size, wide, high) in [("wide", 1440.0, 900.0), ("narrow", NARROW, 860.0)] {
        for (how, silent) in [("prints", false), ("silent", true)] {
            for (when, opens) in [("before", 0), ("meanwhile", 1), ("step", 2)] {
                let name = format!("fold-{size}-{how}-{when}");
                if all.split(',').any(|it| name.contains(it)) {
                    film_of(&name, wide, high, std::env::var("NOVA_ONLY_NUMBERS").is_err(), |s| {
                        black(s, |s| open_fold(s, silent, opens))
                    });
                }
            }
        }
    }
}

/// How far the end of the last row is under the upper edge of the box.
fn hides(s: &mut Screen) -> f32 {
    let rows = s.all(".talk-row");
    let end = rows.into_iter().map(|it| s.rect(it)).map(|it| it[1] + it[3]).fold(f32::NEG_INFINITY, f32::max);
    end - s.rect(s.one(".dock"))[1]
}

/// Presses the newest of these and gives its row, how high the line stood, and how far it may go up for the press alone: until
/// three lines of what it opens are in sight, when there was no room for one.
fn opens_line(s: &mut Screen, what: &str) -> (RowId, f32, f32) {
    let line = *s.all(what).last().unwrap_or_else(|| panic!("no {what} in {}", s.text()));
    let [_, y, _, high] = s.rect(line);
    let room = s.rect(s.one(".dock"))[1] - y - high;
    let row = s.window.ui.closest(line, ".talk-row").and_then(|it| super::rows::line_of(&s.window.ui, it)).unwrap().0;
    s.press_with(line, PointerButton::Primary);
    (row, y, if room < 24.0 { 73.0 - room } else { 1.0 })
}

fn line_in(s: &mut Screen, row: RowId) -> f32 {
    // A line with one step alone gives its place to that step.
    let gave = s.window.nova.desk.gave_place(thing(s)).filter(|it| it.0 == row);
    let row = gave.map_or(row, |it| it.1);
    let all = s.all(".talk-row");
    let row = all.into_iter().find(|it| super::rows::line_of(&s.window.ui, *it).is_some_and(|it| it.0 == row)).unwrap();
    let line = s.window.ui.query_all_in(row, "[aria-expanded]").unwrap()[0];
    s.rect(line)[1]
}

/// From the press on the talk stood still for the rest of the turn: what ran, why it failed, the second run and the answer came
/// under the box, where nobody saw them. The line that was pressed stays under the pointer (130), and what comes after that is in
/// sight together with it.
#[test]
fn who_opens_a_line_while_tests_run_sees_what_comes_after_it() {
    for (wide, high) in [(NARROW, 860.0), (1440.0, 900.0), (NARROW, 560.0)] {
        for (silent, opens) in [(false, 0), (true, 1), (false, 2), (true, 2)] {
            let mut s = Screen::new();
            s.window.ui.set_viewport(wide, high, 1.0);
            s.window.rate.screen = 60.0;
            let reel = open_fold(&mut s, silent, opens);
            let (due, what) = reel.presses[0];
            // What is new once the line has opened.
            let news = reel.all.iter().find(|it| it.1 != "mark" && it.0 > due + 400.0).unwrap().0;
            let how = format!("{wide} wide, prints: {}, opens {what}", !silent);
            let (mut line, mut under, mut longest) = (None, 0, (0, 0.0_f64));
            plays(&mut s, Reel { presses: VecDeque::new(), ..reel }, |s, at| {
                if at < due {
                    return;
                }
                let (row, was, may) = *line.get_or_insert_with(|| opens_line(s, what));
                if at < due + 250.0 || at < news && silent {
                    let now = line_in(s, row);
                    assert!((now - was).abs() <= may, "{how}, at {at}: the line went from {was} to {now}");
                } else if at > news {
                    under = if hides(s) > 1.0 { under + 1 } else { 0 };
                    if under > longest.0 {
                        longest = (under, at);
                    }
                    if at < news + 1_500.0 {
                        let (now, top) = (line_in(s, row), s.rect(s.one(".talk-scroll"))[1]);
                        let dock = s.rect(s.one(".dock"))[1];
                        // Both have room, with what stands free over the line and under the last of it.
                        let fits = hides(s) + dock - now < dock - top - 36.0;
                        assert!(
                            now >= top || !fits,
                            "{how}, at {at}: what was opened is in sight too, {now} under {top}"
                        );
                    }
                }
            });
            assert!(
                longest.0 < 45,
                "{how}: for {} pictures, until {:.0}, what came was under the box",
                longest.0,
                longest.1
            );
            assert!(hides(&mut s) <= 1.0 && s.says(".answer").ends_with("prints them anew."), "{how}: {}", s.text());
        }
    }
}

/// Who opened more than a page holds reads that, and nothing that comes leads them away from it (130).
#[test]
fn who_opens_more_than_a_page_holds_reads_it_in_peace() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1100.0, 760.0, 1.0);
    s.window.rate.screen = 60.0;
    let mut reel = begins(&mut s);
    reel.writes("line", "I'll go through all of the shop.");
    reel.at += 250.0;
    for n in 0..16 {
        reel.changes(&format!("src/part-{n}.ts"), "@@ Line 4\n-  return total\n+  return round(total)", 60.0);
        reel.calls(By::Claude, Tool::Run, &format!("npx prettier --check src/part-{n}"), "", "no output", 60.0);
    }
    let due = reel.at + 300.0;
    reel.at += 600.0;
    let prints: Vec<_> = (1..=40).map(|n| format!("ok {n} - the basket of day {n}")).collect();
    reel.runs("npm test", "Run all tests", &prints.iter().map(|it| &**it).collect::<Vec<_>>(), 3_000.0, "40 passed");
    reel.changes("src/last.ts", "@@ Line 4\n-  return total\n+  return round(total)", 400.0);
    reel.ends(SHORT);
    let mut line = None;
    plays(&mut s, reel, |s, at| {
        if at < due {
            return;
        }
        let (row, was, may) = *line.get_or_insert_with(|| opens_line(s, FOLD));
        let now = line_in(s, row);
        assert!((now - was).abs() <= may, "at {at}: the line went from {was} to {now}");
    });
    assert!(hides(&mut s) > 300.0, "all that came is under it");
}

/// Every second of these turns, to look at one after the other. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn photos_of_chapters() {
    for (called, look, wide, turn) in [
        ("chapters", "black", NARROW, chapters as fn(&mut Screen) -> Reel),
        ("chapters", "night", 1440.0, chapters),
        ("chapters", "black", 480.0, chapters),
        ("forty", "black", NARROW, forty),
    ] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, 860.0, 2.0);
        s.window.rate.screen = 60.0;
        s.window.nova.act(|d| _ = d.set("frame", look));
        let reel = turn(&mut s);
        plays(&mut s, reel, |s, at| {
            // The first picture of each second and a half.
            if (at % 1_500.0) < 16.0 {
                s.shot(&format!("{called}-{look}-{wide}-{:02}", (at / 1_500.0) as usize));
            }
        });
    }
}

/// The turn, picture by picture. `each` is told how far it is.
fn plays(s: &mut Screen, reel: Reel, each: impl FnMut(&mut Screen, f64)) {
    plays_and_presses(s, Reel { presses: VecDeque::new(), ..reel }, each);
}

/// The same with what the person presses, as in a film.
fn plays_and_presses(s: &mut Screen, mut reel: Reel, mut each: impl FnMut(&mut Screen, f64)) {
    s.until("the talk stands", |s| s.says(".answer").contains("day 8"));
    s.run(1500.0);
    let (mut from, ends) = (s.now, reel.at + 1000.0);
    for n in 0..(ends * 0.06) as usize {
        let at = n as f64 * 1000.0 / 60.0;
        WALL.set(Some(reel.wall + at as Ms));
        let mut now = vec![];
        while reel.all.front().is_some_and(|it| it.0 <= at) {
            now.push(reel.all.pop_front().unwrap().2);
        }
        if !now.is_empty() {
            s.window.nova.hear(nova_desk::HERE, now);
            s.pictures.invalidate();
        }
        if let Some((_, it)) = reel.presses.pop_front_if(|it| it.0 <= at) {
            let it = *s.all(it).last().unwrap_or_else(|| panic!("no {it} in {}", s.text()));
            s.press_with(it, PointerButton::Primary);
            from = from.max(s.now - at);
        }
        s.frame_at(from + at + 1.0);
        each(s, at);
    }
    WALL.set(None);
}

/// "It was really good, 0.09, 0.010, about how fast it came out, how the tool calls appeared" (the owner of 0.0.11, 31 December).
/// In this very turn 0.0.10 slid the page three times, and 0.0.11 nineteen: a line for each step and each thought, and each of
/// them pushed all of it up. What is over goes into one line, so the page stands still while its agent works.
#[test]
fn the_page_stands_still_while_its_agent_works() {
    for by in [By::Claude, By::Codex, By::Omp] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1100.0, 760.0, 1.0);
        s.window.rate.screen = 60.0;
        let reel = story(&mut s, by, false);
        let when = |what: &str| reel.all.iter().find(|it| it.1 == what).unwrap().0;
        let work = when("thought begins")..when("answer begins");
        let (mut was, mut moves, mut slides, mut pictures) = (None, false, 0, 0);
        plays(&mut s, reel, |s, at| {
            if work.contains(&at) {
                let y = s.window.ui.node(s.one(".talk-scroll")).scroll.y;
                let now = was.replace(y).is_some_and(|was: f32| (was - y).abs() > 0.01);
                slides += usize::from(now && !moves);
                pictures += usize::from(now);
                moves = now;
            }
        });
        let motion = pictures as f64 / 60.0;
        assert!(
            slides <= 6 && motion <= 2.5,
            "{by:?}: the page slides {slides} times, {motion:.1} s of them in motion"
        );
    }
}

/// "Nothing above the running step moves when the step changes" (99, 8264642872, #743). The rule of 30 December (#730) was that each
/// row stands from its first picture to the end of the turn, and the owner does not want that: "Right now everything's unfolded".
/// What stays of it: the order in which they came, no row goes over another one, and none comes down. Only a part that is over and
/// folds into its head may bring down what stands over it, and never what stands under it.
#[test]
fn nothing_over_the_step_that_runs_moves_when_the_step_changes() {
    for wide in [620.0, 1440.0] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.window.rate.screen = 60.0;
        let mut reel = mends(&mut s, false);
        s.until("the talk stands", |s| s.says(".answer").contains("day 8"));
        s.run(1500.0);
        let thing = reel.thing.id;
        let (from, ends) = (s.now, reel.at + 1000.0);
        let list = s.one(".talk-rows");
        let mut stood: Vec<(nova_desk::RowId, f32, f32)> = vec![];
        let mut ids: Vec<nova_desk::RowId> = vec![];
        let (mut folds, mut shut, mut steps, mut was) = (0.0, 0, 0, String::new());
        let mut way = vec![];
        for n in 0..(ends * 0.06) as usize {
            let at = n as f64 * 1000.0 / 60.0;
            WALL.set(Some(reel.wall + at as Ms));
            let mut now = vec![];
            while reel.all.front().is_some_and(|it| it.0 <= at) {
                now.push(reel.all.pop_front().unwrap().2);
            }
            if !now.is_empty() {
                s.window.nova.hear(nova_desk::HERE, now);
                s.pictures.invalidate();
            }
            s.frame_at(from + at + 1.0);
            let all: Vec<_> = s.window.nova.desk.row_ids(thing).map(|it| it.0).collect();
            // "What the agent says before it begins with something is the head" of that, in its place. What is done goes into the
            // line over it (99, #743). All else keeps its order, and nothing comes between.
            let is = |a: &nova_desk::RowId, b: &nova_desk::RowId| a.item == b.item;
            let mut items: Vec<_> = all.iter().map(|it| it.item).collect();
            items.dedup();
            let mut had: Vec<_> = ids.iter().filter(|it| all.iter().any(|now| is(it, now))).map(|it| it.item).collect();
            had.dedup();
            assert!(items.starts_with(&had), "{wide}, {at:.0} ms: {ids:?} {all:?}");
            let heads = s.all(":is(.told-head[aria-expanded=false], .row-fold)").len();
            if std::mem::replace(&mut shut, heads) != heads {
                folds = at + 250.0;
            } else if had.len() < ids.len() {
                steps += 1;
            }
            ids = all;
            let nodes = s.window.ui.children(list).to_vec();
            let row = |node| Some((super::rows::line_of(&s.window.ui, node)?.0, node));
            let nodes: Vec<_> = nodes.into_iter().filter_map(row).collect();
            let mut rows: Vec<_> = nodes
                .into_iter()
                .filter_map(|(id, node)| {
                    let it = s.window.ui.rect_now(node).raw();
                    Some((ids.iter().position(|one| *one == id)?, id, it.y, it.h))
                })
                .collect();
            rows.sort_by_key(|it| it.0);
            for two in rows.windows(2) {
                assert!(
                    two[0].2 + two[0].3 <= two[1].2 + 1.0,
                    "{wide}, {at:.0} ms: a row lies over the next one: {two:?}\n{}",
                    s.text()
                );
            }
            way.extend(rows.last().map(|it| (at as u32, rows[0].2, it.0, it.2, it.3)));
            // What stands there goes up by as much as all over it, and never comes down.
            let ways: Vec<_> = rows
                .iter()
                .filter_map(|it| stood.iter().find(|old| old.0 == it.1).map(|old| (it.0, it.2 - old.1)))
                .collect();
            // Only what stands over a part that folds comes down to what stands under it.
            let last = ways.last().map(|it| it.0);
            for (row, by) in ways.iter().filter(|it| at > folds || Some(it.0) == last) {
                assert!(
                    *by <= 0.6,
                    "{wide}, {at:.0} ms: row {row} came down by {by}: {ways:?}\n{:?}\nbefore: {was}\nnow: {}",
                    &way[way.len().saturating_sub(12)..],
                    s.text()
                );
            }
            stood = rows.into_iter().map(|it| (it.1, it.2, it.3)).collect();
            was = s.text();
        }
        WALL.set(None);
        assert!(reel.all.is_empty() && steps > 0, "{steps} steps went into the line that counts");
        // What proves the work stands where "Done in" did (61).
        assert!(s.says(".proof-tests").contains("passed") && s.all(".told-end").is_empty(), "{}", s.text());
        s.run(1000.0);
        assert_eq!((s.all(".told-now").len(), s.all(".row-fold").len()), (0, 1), "{}", s.text());
    }
}

/// How each row stands now, from the top, and in whole pixels.
fn stand(s: &mut Screen) -> Vec<(nova_desk::RowId, f32)> {
    let list = s.one(".talk-rows");
    let nodes = s.window.ui.children(list).to_vec();
    let row = |node| Some((super::rows::line_of(&s.window.ui, node)?.0, s.window.ui.rect_now(node).raw().y));
    let mut all: Vec<_> = nodes.into_iter().filter_map(row).collect();
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    all
}

/// "After a step is done it should be folded, right? Right now everything's unfolded. It gets really messy." "Nothing folds after
/// finishing." (99, #743). One part is open, the one that runs, and in it one line that counts what is done. A second after the end
/// all of it is one line over the answer, in one movement of at most 200 ms, and the answer stands still for it.
#[test]
fn what_is_done_folds_itself_and_the_answer_stands_still() {
    for (wide, turn, parts) in [
        (480.0, chapters as fn(&mut Screen) -> Reel, 3),
        (620.0, chapters, 3),
        (1440.0, chapters, 3),
        (620.0, forty, 5),
    ] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, 860.0, 1.0);
        s.window.rate.screen = 60.0;
        let reel = turn(&mut s);
        let thing = reel.thing.id;
        let (mut most, mut over, mut fold, mut was) = (0, None, None, vec![]);
        let (mut answer, mut moved, mut opened) = (None, 0.0_f64, 0);
        plays(&mut s, reel, |s, at| {
            if s.window.nova.desk.thing(thing).is_some_and(|it| matches!(it.mark, Mark::Working { .. })) {
                most = most.max(s.all(".in-story").len());
                opened = opened.max(s.all(".told-head[aria-expanded=true]").len());
            } else if over.is_none() && at > 5_000.0 {
                over = Some(at);
            }
            if over.is_none() {
                return;
            }
            if fold.is_none() && !s.all(".row-fold").is_empty() {
                fold = Some(at);
            }
            let now = stand(s);
            let last = *s.all(".answer").last().unwrap();
            let y = s.window.ui.rect_now(last).raw().y;
            if let Some(fold) = fold {
                let before = answer.replace(y).unwrap_or(y);
                assert!((y - before).abs() <= 1.0, "{wide}, {at:.0} ms: the answer went from {before} to {y}");
                if now != was {
                    moved = moved.max(at - fold);
                }
            } else {
                answer = Some(y);
            }
            was = now;
        });
        let (over, fold) =
            (over.expect("it ends"), fold.unwrap_or_else(|| panic!("{wide}: nothing folds: {}", s.text())));
        assert!((950.0..1_150.0).contains(&(fold - over)), "{wide}: it folds {} ms after the end", fold - over);
        assert!(moved <= 200.0, "{wide}: that moves for {moved} ms");
        assert!(most <= parts + 2, "{wide}: {most} lines of work at once");
        assert!(opened <= 1, "{wide}: {opened} parts are open at once");
        assert_eq!((s.all(".row-fold").len(), s.all(".in-story").len()), (1, 0), "{}", s.text());
        // "The time stands once in a turn, there or under the answer, not twice" (99). It stands under it, with what proves the work.
        let under = s.all(".told-end").len() + s.all(".proof-line").len();
        assert!(under == 1 && !s.says(".took").contains("Done in"), "the time stands once: {}", s.text());
    }
}

/// "Never under a hand: not while the pointer or the keys are at it, something in it is chosen, or one reads further up. It does so
/// when that is over." (99, #743).
#[test]
fn what_is_done_does_not_fold_under_a_hand() {
    for hand in ["pointer", "above"] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(620.0, 420.0, 1.0);
        s.window.rate.screen = 60.0;
        let reel = chapters(&mut s);
        let thing = reel.thing.id;
        let mut there = false;
        plays(&mut s, reel, |s, at| {
            let works = s.window.nova.desk.thing(thing).is_some_and(|it| matches!(it.mark, Mark::Working { .. }));
            if works || at < 5_000.0 {
                return;
            }
            let first = !std::mem::replace(&mut there, true);
            match hand {
                // It stays at the row, also while the answer comes and that goes up.
                "pointer" => {
                    let row = *s.all(".in-story").last().unwrap_or_else(|| panic!("{at:.0} ms: {}", s.text()));
                    s.over(row);
                }
                _ if first => s.wheel(".talk", -300.0),
                _ => {}
            }
        });
        assert!(there);
        assert!(s.all(".row-fold").is_empty() && !s.all(".in-story").is_empty(), "{hand}: {}", s.text());
        match hand {
            "pointer" => s.over_nothing(),
            _ => s.wheel(".talk", 3_000.0),
        }
        s.run(600.0);
        assert_eq!((s.all(".row-fold").len(), s.all(".in-story").len()), (1, 0), "{hand}: {}", s.text());
    }
}

/// The moments of a step, as `photos_of_a_turn` has those of a turn: it prints, it failed, what it changes, it is right, and
/// the end of a turn whose tests pass and of one whose tests fail. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn photos_of_a_step() {
    let ran = |n, after, called| ("command ends", n, after, called);
    for (look, wide, red) in
        [("night", 1440.0, false), ("night", 480.0, false), ("black", 1440.0, false), ("black", 480.0, true)]
    {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.window.rate.screen = 60.0;
        s.window.nova.act(|d| _ = d.set("frame", look));
        let mut reel = mends(&mut s, red);
        s.until("the talk stands", |s| s.says(".answer").contains("day 8"));
        s.run(1500.0);
        let moments = [
            ("command prints", 5, 250.0, "1-prints"),
            ran(1, 1000.0, "2-failed"),
            ("step ends", 3, 200.0, "3-changes"),
            ran(2, 1200.0, "4-right"),
            ("turn ends", 1, 1500.0, "5-over"),
        ];
        let (from, ends) = (s.now, reel.at + 1000.0);
        let (mut seen, mut due) = (HashMap::<&str, usize>::new(), vec![]);
        for n in 0..(ends * 0.06) as usize {
            let at = n as f64 * 1000.0 / 60.0;
            WALL.set(Some(reel.wall + at as Ms));
            let mut now = vec![];
            while reel.all.front().is_some_and(|it| it.0 <= at) {
                let (_, name, down) = reel.all.pop_front().unwrap();
                if let Some((known, _, _, _)) = moments.iter().find(|it| it.0 == name) {
                    let nth = seen.entry(known).or_default();
                    *nth += 1;
                    due.extend(moments.iter().filter(|it| it.0 == name && it.1 == *nth).map(|it| (at + it.2, it.3)));
                }
                now.push(down);
            }
            if !now.is_empty() {
                s.window.nova.hear(nova_desk::HERE, now);
                s.pictures.invalidate();
            }
            s.frame_at(from + at + 1.0);
            for (_, called) in due.extract_if(.., |it| it.0 <= at).collect::<Vec<_>>() {
                s.shot(&format!("step-{look}-{wide}-{called}"));
            }
        }
        WALL.set(None);
        assert!(due.is_empty() && seen.len() == 4, "{look}: {seen:?} {due:?}");
    }
}

/// The same answer from an agent that sends a line each half second, as it came until 0.0.10 and as it comes now: two films
/// of the same length, to lay side by side.
#[test]
#[ignore = "a film to look at"]
fn film_of_words_before_and_now() {
    for (name, before) in [("words-before", true), ("words-now", false)] {
        crate::flow::AS_BEFORE.set(before);
        film_of(name, 860.0, 900.0, true, |s| {
            let mut reel = begins(s);
            reel.works(Work::Write);
            reel.streams_in("answer", ANSWER, &[120], &[500.0], |text, took| Body::Words {
                text,
                done: took.is_some(),
            });
            reel
        });
    }
}

/// Twelve short thoughts with a step or two behind each, as most turns of Claude Code are, then the answer.
fn stretch(s: &mut Screen) -> Reel {
    let mut reel = begins(s);
    let read = |file: &'static str| (Tool::Read, file, "", 260.0);
    let run = |command: &'static str, came: &'static str, ms: f64| (Tool::Run, command, came, ms);
    let look = |what: &'static str| (Tool::Search, what, "4 lines", 320.0);
    let all: [(&str, &[(Tool, &str, &str, f64)]); 12] = [
        (
            "The total on the receipt is one cent less than at the till. So two places add up, or one of them rounds twice.",
            &[look("roundCents")],
        ),
        (
            "Two files call it. I read the till first, because its total is the one that is right.",
            &[read("src/pay/till.ts")],
        ),
        (
            "The till adds first and rounds once at the end. That is as it should be.",
            &[read("src/pay/receipt.ts"), read("src/pay/money.ts")],
        ),
        (
            "Here it is: the receipt rounds each line, and adds then. Three lines of 13.99 are enough to lose a cent.",
            &[run("git log --oneline -5 -- src/pay/receipt.ts", "5 lines", 400.0)],
        ),
        (
            "It came with the change that brought the tax line. Somebody wanted the lines to look right.",
            &[read("tests/receipt.test.ts")],
        ),
        (
            "Two tests hold the wrong total. They were written from what came out, and not from what should.",
            &[run("npm test -- pay", "2 failed", 1500.0)],
        ),
        (
            "The smallest change is one function for both. The lines keep how they look, and only the total under them is another one.",
            &[read("src/pay/tax.ts")],
        ),
        (
            "The tax is taken of the rounded total. It has to follow, or it would be off by a cent as well.",
            &[run("npx tsc --noEmit", "no output", 900.0)],
        ),
        ("Types are fine.", &[read("src/pay/basket.ts")]),
        (
            "Does anybody else round? The export for the books could.",
            &[look("Math.round"), read("src/export/books.ts")],
        ),
        (
            "The books take the total of the till, so they were right all along. Nothing to do there.",
            &[run("npm test -- pay", "46 passed", 1500.0)],
        ),
        (
            "All of them pass. One look at the receipts of last week, and then I say what it was.",
            &[run("node tools/week.js", "118 receipts", 700.0)],
        ),
    ];
    for (n, (thought, steps)) in all.into_iter().enumerate() {
        reel.thinks(thought);
        reel.at += 120.0;
        for (tool, target, came, ms) in steps {
            reel.goes(Call { tool: tool.clone(), target: (*target).into(), ..Call::default() }, came, *ms);
        }
        // Its model takes a moment before it thinks on, and now and then a longer one.
        reel.at += [250.0, 600.0, 350.0, 1100.0][n % 4];
    }
    reel.works(Work::Write);
    reel.writes(
        "answer",
        "Both call one function now, and the receipts of last week are right when somebody prints them anew.",
    );
    reel.at += 120.0;
    let (id, n) = reel.next();
    let took = reel.at as Ms;
    reel.item("turn ends", id, n, Body::Ended(Ended { took, ..Ended::default() }));
    reel.thing.mark = Mark::Seen;
    reel.marks(&reel.thing.clone());
    reel
}

#[test]
#[ignore = "a film to look at"]
fn film_of_a_stretch() {
    film_of("stretch", 1100.0, 760.0, true, stretch);
}

/// How often what somebody reads there moves, in a turn of twelve short thoughts and steps.
#[test]
#[ignore = "numbers to look at"]
fn numbers_of_a_stretch() {
    film_of("stretch-numbers", 1100.0, 760.0, false, stretch);
}

/// One turn of three parts for the page with everything new: in the middle of it, and when it is over. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn photos_of_a_turn_that_folds() {
    let ultra = |s: &mut Screen| {
        s.window.nova.act(|d| _ = d.set("frame", "ultra"));
        let mut reel = chapters(s);
        reel.presses.clear();
        reel
    };
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.window.rate.screen = 60.0;
    let reel = ultra(&mut s);
    plays(&mut s, reel, |s, at| {
        if (22_500.0..22_516.0).contains(&at) {
            s.shot("folds-1");
        }
    });
    s.run(2_500.0);
    s.shot("folds-2");
    film_of("folds", 1440.0, 900.0, true, ultra);
}
