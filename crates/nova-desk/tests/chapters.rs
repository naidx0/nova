//! What an agent says before it begins with something is the head of what it does then, and what repeats is one row (#730): "read this
//! and this file" instead of "read this, then read this".

use crate::sees::World;
use nova_desk::*;
use nova_model::tools::{Did, What};
use nova_model::{Body, Call, CallState, Changes, Ended, Item, RunId, ThingId, Tool, Why};

struct Works(World, ThingId, Option<RunId>);

fn call(tool: Tool, target: &str, result: &str) -> Call {
    Call {
        tool,
        target: target.into(),
        result: result.into(),
        state: CallState::Done,
        took: Some(1_200),
        ..Call::default()
    }
}

fn ran(target: &str) -> Call {
    call(Tool::Run, target, "")
}

fn read(file: &str) -> Call {
    call(Tool::Read, file, "")
}

fn changed(file: &str, added: u32, removed: u32) -> Call {
    Call { changes: Some(Changes { files: 1, added, removed }), ..call(Tool::Write, file, "") }
}

fn lines(changes: Option<Changes>) -> String {
    changes.map_or_else(String::new, |it| format!(" +{} -{}", it.added, it.removed))
}

impl Works {
    fn new() -> Self {
        let mut w = World::new(1);
        let (t, run) = (w.thread(0, "Uploads"), Some(RunId(w.all[0].id())));
        Self(w, t, run)
    }

    fn add(&mut self, body: Body) -> Item {
        let Self(w, t, run) = self;
        w.all[0].now += 1_000;
        w.app.now += 1_000;
        let item = w.all[0].item(*t, *run, body);
        w.all[0].write(vec![], vec![item]);
        w.rest();
        w.all[0].file.items[t].last().unwrap().clone()
    }

    fn does(&mut self, call: Call) -> Item {
        self.add(Body::Call(call))
    }

    fn passes(&mut self, ms: i64) {
        self.0.app.now += ms;
        self.0.all[0].now += ms;
        let now = self.0.app.now;
        self.0.app.desk.time(now);
        self.0.rest();
    }

    /// Right after the one before, sooner than one can read that.
    fn does_at_once(&mut self, call: Call) -> Item {
        let Self(w, t, run) = self;
        let item = w.all[0].item(*t, *run, Body::Call(call));
        w.all[0].write(vec![], vec![item]);
        w.rest();
        w.all[0].file.items[t].last().unwrap().clone()
    }

    fn runs(&mut self, call: Call) -> Item {
        self.does(Call { state: CallState::Running, took: None, result: String::new(), out: String::new(), ..call })
    }

    fn ends(&mut self, item: &Item, call: Call) {
        self.0.all[0].write(vec![], vec![Item { body: Body::Call(call), ..item.clone() }]);
        self.0.rest();
    }

    fn says(&mut self, text: &str) {
        self.add(Body::Words { text: text.into(), done: true });
    }

    fn over(&mut self) {
        // The window says that somebody saw it from its beginning on, so that it stands as it was.
        self.0.app.desk.stand(self.1, 1);
        self.0.act();
        self.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    }

    /// Each row by what it says. A head begins with its sign, what stands under it with a dot for each step in.
    fn sees(&self) -> Vec<String> {
        let desk = &self.0.app.desk;
        let row = |at| {
            let row = desk.row(self.1, at).unwrap();
            let under = if row.headed { ". " } else { "" };
            let says = match row.is {
                Is::Words { text, .. } => format!("\"{text}\""),
                Is::Head { says, works, wrong, figure, changes, open } => {
                    let sign = if works {
                        "works"
                    } else if wrong {
                        "wrong"
                    } else {
                        "over"
                    };
                    let shut = if open { "" } else { ", shut" };
                    let came = [figure.to_owned(), lines(changes)].concat();
                    format!("[{sign}{shut}] {says} | {}", came.trim())
                }
                Is::Live { it, .. } => {
                    let end = format!("{}{}{}", it.wrong, it.came, lines(it.changes));
                    format!("{}{} | {}", it.words(), if it.runs { "..." } else { "" }, end.trim())
                }
                Is::Thinks { text, .. } => format!("({text})"),
                Is::Quiet { says, figure, wrong, open, .. } => {
                    format!(
                        "{}{says}{} | {figure}",
                        if wrong { "[wrong] " } else { "" },
                        if open { ", open" } else { "" }
                    )
                }
                Is::Fold { about, failed, open, .. } => {
                    format!("= {about}{} | {failed}", if open { ", open" } else { "" })
                }
                other => format!("{other:?}"),
            };
            format!("{under}{says}").trim_end_matches(" | ").trim_end_matches(" |").to_owned()
        };
        (0..desk.rows(self.1)).map(row).collect()
    }

    /// What was done as the line that counts opens into it: three more run, and have their lines for themselves.
    fn opened(&mut self) -> Vec<String> {
        (0..3).for_each(|n| drop(self.runs(call(Tool::Web, &format!("https://example.com/next{n}"), ""))));
        let line =
            self.0.rows(self.1).iter().position(|it| matches!(it, Is::Quiet { .. })).expect("a line that counts");
        let id = self.0.app.desk.row(self.1, line).unwrap().id;
        self.0.app.desk.unfold(self.1, id);
        self.0.act();
        let all = self.sees();
        all[line + 1..all.len() - 3].to_vec()
    }

    fn press(&mut self, says: &str) {
        let at =
            self.sees().iter().position(|it| it.contains(says)).unwrap_or_else(|| panic!("{says}: {:#?}", self.sees()));
        let id = self.0.app.desk.row(self.1, at).unwrap().id;
        self.0.app.desk.unfold(self.1, id);
        self.0.act();
    }
}

/// "A step is said once, and its words do not change. The last three stay in sight, the next one pushes the oldest up into the one line
/// that counts. That line comes with the fourth step" (#755, number 182). Until 0.0.14 it was "Reading pay.rs", then "Read pay.rs", and
/// then in "Read pay.rs, order.rs and 3 more".
#[test]
fn a_step_has_one_short_form_and_goes_into_the_line_that_counts() {
    let mut w = Works::new();
    w.does(read("src/pay.rs"));
    let next = w.runs(read("src/order.rs"));
    assert_eq!(w.sees(), ["Read pay.rs", "Read order.rs..."]);
    w.ends(&next, read("src/order.rs"));
    assert_eq!(w.sees(), ["Read pay.rs", "Read order.rs"]);
    w.does(read("src/pay.rs"));
    assert_eq!(w.sees(), ["Read pay.rs", "Read order.rs", "Read pay.rs"], "three are in sight");
    w.does(read("src/tax.rs"));
    let id = w.0.app.desk.row(w.1, 0).unwrap().id;
    assert_eq!(id.part, Part::Past, "the fourth one brings the line that counts");
    assert_eq!(
        w.sees(),
        ["Read pay.rs", "Read order.rs", "Read pay.rs", "Read tax.rs"],
        "one alone keeps its words there"
    );
    w.does(read("src/sum.rs"));
    w.does(read("src/till.rs"));
    assert_eq!(
        w.sees(),
        ["Read 2 files", "Read tax.rs", "Read sum.rs", "Read till.rs"],
        "one that is read again is no third"
    );
    assert_eq!(w.0.app.desk.row(w.1, 0).unwrap().id, id, "the row above changes its words, and stays the same row");
    let all = ["pay", "order", "pay", "tax", "sum", "till"].map(|it| format!("Read {it}.rs"));
    assert_eq!(w.opened(), all, "it opens into what stood there");
}

/// The same of searches and of pages, and nothing of a pattern that only a program reads.
#[test]
fn a_search_says_what_for_and_no_pattern_of_a_program() {
    let mut w = Works::new();
    for what in ["round", "round(", "round\\(.*\\)"] {
        w.does(call(Tool::Search, what, "3 matches"));
    }
    w.does(call(Tool::Web, "https://example.com/tax", ""));
    let all = ["Search for round", "Search for round(", "Search the project", "Open example.com/tax"];
    assert_eq!(w.opened(), all, "and not how many it found");
}

/// The same file changed again is another step, each with its own lines.
#[test]
fn each_change_of_a_file_says_its_lines() {
    let mut w = Works::new();
    w.does(changed("src/pay.rs", 14, 9));
    w.does(changed("src/pay.rs", 5, 1));
    w.does(changed("src/order.rs", 2, 2));
    assert_eq!(w.opened(), ["Edit pay.rs | +14 -9", "Edit pay.rs | +5 -1", "Edit order.rs | +2 -2"]);
}

/// Each run of the tests is a step with what came of it, and nothing else says what came of it.
#[test]
fn each_run_of_the_tests_says_what_came_of_it() {
    let mut w = Works::new();
    for passed in ["44 passed", "45 passed", "46 passed"] {
        w.does(call(Tool::Run, "npm test", passed));
    }
    w.does(Call { out: "a.rs\nb.rs\n".into(), ..call(Tool::Run, "git status", "2 lines") });
    let tests = ["44", "45", "46"].map(|it| format!("Run tests | {it} passed"));
    assert_eq!(w.opened(), [&tests[..], &["Use Git".to_owned()]].concat());
}

/// "Worked in the terminal says nothing. A command without words of its own shows itself, in the letters of code. Nothing that looks
/// like a key stands in it, and what is known by name keeps its words"
/// (LEAD, 31 December, #730).
#[test]
fn a_command_without_words_of_its_own_shows_itself() {
    let code = |w: &Works| {
        let one = |it| if let Is::Live { it, .. } = it { Some((it.words().to_owned(), it.code.clone())) } else { None };
        w.0.rows(w.1).into_iter().filter_map(one).collect::<Vec<_>>()
    };
    let both = |says: &str, code: &str| (says.to_owned(), code.to_owned());
    let (long, shown) = (
        "cd /home/shop && npx prettier --check src/prices src/till src/receipts --token abc 2>&1",
        "npx prettier --check src/prices src/till src/receipts --token ***",
    );
    let mut w = Works::new();
    let next = w.runs(ran(long));
    assert_eq!(code(&w), [both(shown, shown)], "while it runs");
    w.ends(&next, ran(long));
    assert_eq!(code(&w), [both(shown, shown)], "and when it is over");
    w.does(ran(long));
    w.does(ran("npm test"));
    w.does(ran("git status"));
    w.opened();
    let known = [both(shown, shown), both(shown, shown), both("Run tests", ""), both("Use Git", "")];
    assert_eq!(code(&w)[..4], known, "what is known by name keeps its words");
    let why = Call { why: "Look at the prices".into(), ..ran(long) };
    let mut w = Works::new();
    w.does(why);
    assert_eq!(code(&w), [both("Look at the prices", "")], "nor what its agent says it is for");
}

/// Three steps stand for themselves, whatever they are. From the fourth on those before the last three are in the one line.
#[test]
fn the_line_that_counts_comes_with_the_fourth_step() {
    let mut w = Works::new();
    let parts = |w: &Works| w.0.app.desk.row_ids(w.1).map(|it| it.0.part).collect::<Vec<_>>();
    for (n, it) in ["git status", "npm run build", "rg round", "git diff", "npm ci"].into_iter().enumerate() {
        w.does(ran(it));
        let all = [&[Part::Past][..usize::from(n > 2)], &[Part::Live; 3][..(n + 1).min(3)]].concat();
        assert_eq!(parts(&w), all, "{:?}", w.sees());
    }
    assert_eq!(w.sees(), ["Ran 2 commands", "Search the project", "Use Git", "Install packages"]);
}

/// Three that were over before one could read them keep their places for a second. What comes meanwhile is not seen until one is free, and
/// then it comes at the bottom: it never stands over older ones, and the line that counts holds none that runs (LEAD, 2 January, #755).
#[test]
fn a_new_step_never_stands_over_older_ones() {
    for runs in [true, false] {
        let mut w = Works::new();
        for n in 0..3 {
            w.does_at_once(read(&format!("{n}.ts")));
        }
        let state = if runs { CallState::Running } else { CallState::Failed };
        w.does_at_once(Call { state, result: if runs { "" } else { "1 failed" }.into(), ..ran("npm test") });
        assert_eq!(w.sees(), ["Read 0.ts", "Read 1.ts", "Read 2.ts"], "it waits for a place");
        w.does_at_once(read("4.ts"));
        assert_eq!(w.sees(), ["Read 0.ts", "Read 1.ts", "Read 2.ts"], "and so does the next");
        w.passes(2_000);
        let sees = w.sees();
        assert_eq!(
            (sees.len(), &*sees[0], &*sees[1], &*sees[3]),
            (4, "Read 2 files", "Read 2.ts", "Read 4.ts"),
            "{sees:?}"
        );
        assert!(sees[2].contains("Run tests"), "{sees:?}");
    }
}

/// What an agent shows is the card while it goes on. No line says that step once more, and the line that counts what was done before the
/// last three does not count it. What was shown before that is done like all else.
#[test]
fn what_it_shows_is_the_card_in_the_place_of_its_step_and_no_line_counts_it() {
    let shows = |name: &str| {
        let did = Did {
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
            shown: true,
            url: Some(format!("file:///shop/{name}")),
        };
        Body::Did(did)
    };
    for words in [None, Some("I build the shop:")] {
        let mut w = Works::new();
        if let Some(it) = words {
            w.says(it);
        }
        // The lines of the steps and the card, from top to bottom.
        let rows = |w: &Works| -> Vec<String> {
            let desk = &w.0.app.desk;
            let all = (0..desk.rows(w.1)).filter_map(|at| desk.row(w.1, at));
            let line = |it: Row| match it.is {
                Is::Made(it) => Some(format!("card of {}", it.shown.as_deref()?.rsplit('/').next()?)),
                Is::Quiet { says, .. } => Some(says.to_owned()),
                Is::Live { it, .. } => Some(it.words().to_owned()),
                Is::Work(it) => Some(format!("{} {}", it.verb, it.thing)),
                _ => None,
            };
            all.filter_map(line).collect()
        };
        for n in 0..2 {
            w.does(read(&format!("{n}.ts")));
        }
        w.add(shows("draft.html"));
        assert_eq!(rows(&w), ["Read 0.ts", "Read 1.ts", "card of draft.html"]);
        for n in 2..7 {
            w.does(read(&format!("{n}.ts")));
        }
        w.passes(2_000);
        let under = ["card of draft.html", "Read 4.ts", "Read 5.ts", "Read 6.ts"];
        assert_eq!(rows(&w), [&["Read 4 files"][..], &under].concat());
        w.add(shows("shop.html"));
        w.passes(2_000);
        let all = rows(&w);
        assert_eq!(all.iter().filter(|it| it.starts_with("card")).collect::<Vec<_>>(), ["card of shop.html"]);
        assert_eq!(all[1..], ["Read 4.ts", "Read 5.ts", "Read 6.ts", "card of shop.html"], "{all:?}");
        w.add(Body::Ended(Ended { shown: Some("file:///shop/shop.html".into()), ..Ended::default() }));
        assert_eq!(rows(&w).iter().filter(|it| it.starts_with("card")).count(), 1);
    }
}

/// A command of a little more than two seconds opens the place for what it says and is over. That stands for a second then, and three
/// quick steps do not take it away sooner (LEAD, 2 January, #755).
#[test]
fn what_a_command_said_stands_for_a_second_after_its_end() {
    for (took, stands) in [(2_100, true), (1_500, false)] {
        let mut w = Works::new();
        let t = w.1;
        let item = w.does_at_once(Call { state: CallState::Running, out: "one\ntwo".into(), ..ran("npm run pay") });
        let says = |w: &Works| {
            let desk = &w.0.app.desk;
            (0..desk.rows(t)).find_map(|i| match desk.row(t, i)?.is {
                Is::Live { it, .. } if it.words().contains("npm run pay") => Some(it.last.clone()),
                _ => None,
            })
        };
        w.passes(took);
        let body = Call { out: "one\ntwo".into(), ..ran("npm run pay") };
        w.ends(&item, body);
        for n in 0..3 {
            w.does_at_once(read(&format!("{n}.ts")));
        }
        assert_eq!(says(&w), stands.then(|| vec!["two".to_owned()]), "{took}");
        w.passes(900);
        assert_eq!(says(&w), stands.then(|| vec!["two".to_owned()]), "{took}");
        w.passes(200);
        assert_eq!(says(&w), None, "{took}");
    }
}

/// A clock that somebody sets back holds no step in its place: the new one stands there at once, and not in an hour.
#[test]
fn a_step_takes_its_place_also_when_the_clock_was_set_back() {
    let mut w = Works::new();
    for n in 0..4 {
        w.does(ran(&format!("make {n}")));
    }
    for now in [&mut w.0.app.now, &mut w.0.all[0].now] {
        *now -= 3_600_000;
    }
    let now = w.0.app.now;
    w.0.app.desk.time(now);
    w.does(ran("make 4"));
    assert_eq!(w.sees(), ["Ran 2 commands", "make 2", "make 3", "make 4"]);
}

/// "What failed and nobody put right is folded too, with its red sign and "1 failed" in the line" (99, #743). Until then it stood for
/// itself, open, for as long as nobody put it right.
#[test]
fn what_failed_among_forty_steps_is_always_said() {
    let mut w = Works::new();
    for n in 0..40 {
        w.does(if n == 20 { broken("npm run deploy") } else { ran(&format!("make {n}")) });
        let sees = w.sees();
        let says =
            sees.iter().any(|it| it.ends_with("| exit 2") || it.starts_with("[wrong] ") && it.ends_with(" | 1 failed"));
        assert_eq!(says, n >= 20, "after {n}: {sees:#?}");
        // It is a line as the others are.
        let open = (0..w.0.app.desk.rows(w.1)).filter_map(|at| w.0.app.desk.row(w.1, at));
        let open = open.filter(|row| matches!(row.is, Is::Live { it, .. } if !it.last.is_empty())).count();
        assert!(open <= 1, "after {n}: {sees:#?}");
    }
    assert_eq!(w.sees(), ["[wrong] Ran 37 commands | 1 failed", "make 37", "make 38", "make 39"]);
    // Once the same went well it is no fault any more.
    w.does(ran("npm run deploy"));
    assert_eq!(w.sees(), ["Ran 38 commands", "make 38", "make 39", "npm run deploy"]);
}

/// Forty of one kind, and forty of all kinds, are few rows, and no step is missing in what they open into.
#[test]
fn forty_steps_are_few_rows_and_all_of_them_are_there_with_one_press() {
    let mut w = Works::new();
    for n in 0..40 {
        w.does(read(&format!("src/part{n}.rs")));
    }
    assert_eq!(w.sees(), ["Read 37 files", "Read part37.rs", "Read part38.rs", "Read part39.rs"]);
    let all: Vec<_> = (0..40).map(|n| format!("Read part{n}.rs")).collect();
    assert_eq!(w.opened(), all);
}

/// "One press opens it: each step with its line and its output."
#[test]
fn a_step_in_the_line_that_counts_opens_to_its_own_output() {
    let mut w = Works::new();
    for n in 0..5 {
        w.does(Call { out: format!("this is {n}\n"), ..ran(&format!("make {n}")) });
    }
    w.opened();
    let step = |w: &Works, n: usize| {
        let row = w.0.app.desk.row(w.1, 1 + n).unwrap();
        assert_eq!(row.id.part, Part::Live);
        let Is::Live { it, .. } = row.is else { panic!("{row:?}") };
        it.open.as_ref().map(|it| (it.whole.clone(), it.out.clone()))
    };
    assert_eq!(step(&w, 1), None);
    let id = w.0.app.desk.row(w.1, 2).unwrap().id;
    w.0.app.desk.unfold(w.1, id);
    w.0.act();
    assert_eq!(step(&w, 1), Some(("make 1".into(), "this is 1".into())));
    assert_eq!(step(&w, 0), None);
}

/// What somebody opened they read: it stays a row of its own, whatever comes behind it.
#[test]
fn a_step_that_somebody_opened_stays_out_of_the_line_that_counts() {
    let mut w = Works::new();
    w.does(read("src/pay.rs"));
    w.press("pay.rs");
    for it in ["order", "tax", "sum", "till"] {
        w.does(read(&format!("src/{it}.rs")));
    }
    let stands = ["Read pay.rs", "Read order.rs", "Read tax.rs", "Read sum.rs", "Read till.rs"];
    assert_eq!(w.sees(), stands, "and it is not folded (99)");
    assert_eq!(w.0.app.desk.row(w.1, 1).unwrap().id.part, Part::Past, "the one behind it is");
    // "Never under a hand" (LEAD, 31 December, #743): who shut it has the pointer there, and then it goes.
    w.0.app.desk.hand_at(w.1, Hand::Above);
    w.0.act();
    w.press("Read pay.rs");
    assert_eq!(w.sees(), stands, "nothing folds for who reads further up");
    w.0.app.desk.hand_at(w.1, Hand::Away);
    w.0.act();
    assert_eq!(w.sees(), ["Read 2 files", "Read tax.rs", "Read sum.rs", "Read till.rs"]);
}

/// A window keeps what one reads in its place when something goes into the line over it, and hears of each step that does: also of
/// one that waited there because somebody shut it.
#[test]
fn a_window_hears_of_each_step_that_goes_into_the_line() {
    let mut w = Works::new();
    w.does(read("src/pay.rs"));
    w.does(ran("npm run shop"));
    w.press("npm run shop");
    w.does(read("src/tax.rs"));
    w.does(read("src/a.rs"));
    w.does(read("src/b.rs"));
    w.press("npm run shop");
    let (stands, went) = (w.sees(), w.0.app.desk.went_in(w.1));
    assert_eq!(stands.len(), 5, "it waits under the pointer: {stands:?}");
    w.0.app.desk.hand_at(w.1, Hand::Away);
    w.0.act();
    assert_eq!(w.sees(), ["Read 1 file, ran 1 command", "Read tax.rs", "Read a.rs", "Read b.rs"]);
    assert_ne!(w.0.app.desk.went_in(w.1), went);
}

/// Who reads further up has all of it stand. Two that they shut there, one after the other, both go into the line once nobody is
/// there any more, and not only the last one.
#[test]
fn two_steps_that_one_shut_further_up_both_go_into_the_line() {
    let mut w = Works::new();
    w.does(read("src/pay.rs"));
    for step in ["npm run shop", "npm run till"] {
        // One opens it while it is the newest, and then it stays a row of its own.
        w.does(ran(step));
        w.press(step);
    }
    w.does(read("src/tax.rs"));
    w.does(read("src/a.rs"));
    w.does(read("src/b.rs"));
    w.0.app.desk.hand_at(w.1, Hand::Above);
    w.0.act();
    for step in ["npm run shop", "npm run till"] {
        w.press(step);
    }
    let (stands, went) = (w.sees(), w.0.app.desk.went_in(w.1));
    assert!(stands.len() > 4, "nothing folds for who reads further up: {stands:?}");
    w.0.app.desk.hand_at(w.1, Hand::Away);
    w.0.act();
    assert_eq!(w.sees(), ["Read 1 file, ran 2 commands", "Read tax.rs", "Read a.rs", "Read b.rs"]);
    assert_ne!(w.0.app.desk.went_in(w.1), went, "and the window hears of it");
}

/// Whoever shuts the line that counts means all in it. A step that they opened and shut in there goes along, also while they read
/// further up, and does not stay behind as a row of its own.
#[test]
fn a_line_that_one_shuts_takes_along_what_one_shut_in_it() {
    let mut w = Works::new();
    w.does(read("src/pay.rs"));
    w.does(ran("npm run shop"));
    w.does(ran("npm run till"));
    w.does(read("src/tax.rs"));
    w.does(read("src/a.rs"));
    w.does(read("src/b.rs"));
    let line = "Read 1 file, ran 2 commands";
    assert_eq!(w.sees(), [line, "Read tax.rs", "Read a.rs", "Read b.rs"]);
    w.0.app.desk.hand_at(w.1, Hand::Above);
    w.0.act();
    w.press(line);
    let open = w.sees();
    for _ in 0..2 {
        w.press("npm run shop");
    }
    assert_eq!(w.sees(), open, "it is shut again, and stands where it stood");
    w.press(line);
    assert_eq!(w.sees(), [line, "Read tax.rs", "Read a.rs", "Read b.rs"]);
}

/// Each of them waits for its own hand, also where something was said between them: the one that the pointer is at stays, and the
/// other one goes into its line.
#[test]
fn of_two_steps_that_one_shut_only_the_one_under_the_pointer_waits() {
    let mut w = Works::new();
    w.does(read("src/pay.rs"));
    w.does(ran("npm run shop"));
    w.press("npm run shop");
    w.says("Two things are open:\n\n- the tax\n- the total");
    w.does(read("src/tax.rs"));
    w.does(ran("npm run till"));
    w.press("npm run till");
    w.does(read("src/sum.rs"));
    w.does(read("src/a.rs"));
    w.does(read("src/b.rs"));
    w.0.app.desk.hand_at(w.1, Hand::Above);
    w.0.act();
    for step in ["npm run shop", "npm run till"] {
        w.press(step);
    }
    let at = |w: &Works, step: &str| w.sees().iter().position(|it| it == step);
    assert!(at(&w, "npm run shop").is_some() && at(&w, "npm run till").is_some(), "{:#?}", w.sees());
    let till = w.0.app.desk.row(w.1, at(&w, "npm run till").unwrap()).unwrap().id;
    w.0.app.desk.hand_at(w.1, Hand::At(till));
    w.0.act();
    assert!(at(&w, "npm run shop").is_none() && at(&w, "npm run till").is_some(), "{:#?}", w.sees());
    w.0.app.desk.hand_at(w.1, Hand::Away);
    w.0.act();
    assert!(at(&w, "npm run till").is_none(), "{:#?}", w.sees());
}

/// Two that go in at one time, each in a part of its own. The window hears of it also when the last of them alone would say no
/// more than what stood there before.
#[test]
fn the_window_hears_of_steps_that_one_shut_in_two_parts() {
    let mut w = Works::new();
    w.does(read("src/pay.rs"));
    w.does(ran("npm run shop"));
    w.press("npm run shop");
    w.does(read("src/tax.rs"));
    w.says("Two things are open:\n\n- the tax\n- the total");
    w.does(read("src/sum.rs"));
    w.does(ran("npm run till"));
    w.press("npm run till");
    w.says("Two more are open:\n\n- the van\n- the key");
    w.does(read("src/van.rs"));
    w.says("One is left:\n\n- the bread");
    w.does(read("src/bread.rs"));
    w.0.app.desk.hand_at(w.1, Hand::Above);
    w.0.act();
    for step in ["npm run till", "npm run shop"] {
        w.press(step);
    }
    let stand = |w: &Works| w.sees().iter().filter(|it| it.starts_with("npm run ")).count();
    assert_eq!(stand(&w), 2, "{:#?}", w.sees());
    let went = w.0.app.desk.went_in(w.1);
    w.0.app.desk.hand_at(w.1, Hand::Away);
    w.0.act();
    assert_eq!(stand(&w), 0, "{:#?}", w.sees());
    assert_ne!(w.0.app.desk.went_in(w.1), went, "and the window hears of it");
}

/// "A command that runs on shows one line of its output under it, the newest, in place. What failed shows why" (#755, number 182). One
/// that is over says what came of it at its right.
#[test]
fn a_command_shows_its_newest_line_while_it_runs_and_why_it_failed() {
    let mut w = Works::new();
    let run = |state, result: &str| Call {
        out: "ok 1\nok 2\nnot ok 3\n  got 9.99\n".into(),
        state,
        ..call(Tool::Run, "npm test", result)
    };
    let item = w.add(Body::Call(run(CallState::Running, "")));
    let last = |w: &Works| {
        let row = w.0.app.desk.row(w.1, 0).unwrap();
        let Is::Live { it, .. } = row.is else { panic!("{row:?}") };
        (it.came.clone(), it.wrong.clone(), it.last.join("|"))
    };
    assert_eq!(last(&w), (String::new(), String::new(), "  got 9.99".into()));
    w.ends(&item, run(CallState::Done, "46 passed"));
    assert_eq!(last(&w), ("46 passed".into(), String::new(), String::new()));
    w.ends(&item, run(CallState::Failed, "2 failed"));
    assert_eq!(last(&w), (String::new(), "2 failed".into(), "not ok 3|  got 9.99".into()));
}

/// "What the agent says before it begins with something is the head of a chapter: its own sentence. The Comb while it is at work and
/// a tick when it is over, and at its right edge what came of it."
#[test]
fn what_it_says_before_it_begins_is_the_head_of_what_it_does_then() {
    let mut w = Works::new();
    w.says("I look at how both round.");
    assert_eq!(w.sees(), ["\"I look at how both round.\""], "until something comes under them they are words");
    w.does(read("src/pay.rs"));
    w.does(read("src/order.rs"));
    let sees = w.sees();
    assert_eq!(sees, ["[works] I look at how both round.", ". Read pay.rs", ". Read order.rs"]);
    w.says("Now I mend it.");
    assert!(w.sees()[0].starts_with("[over] "), "{:?}", w.sees());
    w.does(changed("src/pay.rs", 19, 10));
    assert_eq!(w.sees()[1..], ["[works] Now I mend it.", ". Edit pay.rs | +19 -10"]);
    w.says("I run the tests.");
    w.does(call(Tool::Run, "npm test", "46 passed"));
    w.says("Both round once now.");
    w.over();
    assert_eq!(
        w.sees()[..5],
        [
            "[over, shut] I look at how both round. | 2 files read",
            "[over, shut] Now I mend it. | +19 -10",
            "[over] I run the tests.",
            ". Run tests | 46 passed",
            "\"Both round once now.\"",
        ]
    );
}

/// Only its last sentence is the head. What it said before that stays what it is: words of an answer.
#[test]
fn of_several_sentences_the_last_one_is_the_head() {
    let mut w = Works::new();
    w.says("The till rounds at the end. The receipt rounds each line.\n\nI mend the receipt:");
    w.does(changed("src/pay.rs", 1, 1));
    assert_eq!(
        w.sees(),
        [
            "\"The till rounds at the end. The receipt rounds each line.\"",
            "[works] I mend the receipt:",
            ". Edit pay.rs | +1 -1"
        ]
    );
    // A list or code has no sentence to be a head.
    w.says("Two things are open:\n\n- the tax\n- the total");
    w.does(read("src/tax.rs"));
    assert_eq!(w.sees()[2..], ["\"Two things are open:\n\n- the tax\n- the total\"", "Read tax.rs"]);
}

/// "A failed test run that nobody put right: an exclamation sign and 1 test fails" (LEAD, 30 December, #730). Another test that
/// passed later puts nothing right, and a run of all of them does.
#[test]
fn a_test_that_nobody_put_right_is_said_at_the_end() {
    for (then, says) in [
        ("npm test export", (true, "1 test failed")),
        ("npm test receipt", (false, "2 tests passed")),
        ("npm test", (false, "2 tests passed")),
    ] {
        let mut w = Works::new();
        w.does(Call { state: CallState::Failed, ..call(Tool::Run, "npm test receipt", "1 failed") });
        w.does(call(Tool::Run, then, "2 passed"));
        w.says("That is all.");
        w.over();
        let end = (0..w.0.rows(w.1).len()).find_map(|row| w.0.app.desk.told(w.1, row)?.end).expect("its end");
        assert_eq!((end.is != End::Done, &*end.tests), says, "{then}: {end:?}");
    }
}

/// "An agent that says nothing between its steps has none, and its steps stand as they do now."
#[test]
fn who_says_nothing_has_no_head() {
    let mut w = Works::new();
    w.does(read("src/pay.rs"));
    w.does(changed("src/pay.rs", 1, 1));
    assert_eq!(w.sees(), ["Read pay.rs", "Edit pay.rs | +1 -1"]);
}

/// One press on a head folds that chapter, one more opens it. "What one opened by hand stays open" (99, #743), and what one shut stays
/// shut while more comes. Until then nothing folded by itself while the turn ran.
#[test]
fn one_press_on_a_head_folds_its_chapter_and_one_more_opens_it() {
    let mut w = Works::new();
    w.says("I look at how both round.");
    w.does(read("src/pay.rs"));
    w.press("I look");
    let shut = "[works, shut] I look at how both round.";
    assert_eq!(w.sees(), [shut]);
    w.does(read("src/pay.rs"));
    assert_eq!(w.sees(), [shut], "it stays shut while more comes");
    w.press("I look");
    assert_eq!(w.sees().len(), 3, "{:?}", w.sees());
    w.says("Now I mend it.");
    w.does(changed("src/pay.rs", 19, 10));
    // One that is over shows all of its steps to who opens it, and no second line to press.
    assert_eq!((w.sees().len(), &*w.sees()[1]), (5, ". Read pay.rs"), "{:?}", w.sees());
    w.press("I look");
    let shut = "[over, shut] I look at how both round. | 1 file read";
    assert_eq!(w.sees()[..2], [shut, "[works] Now I mend it."]);
}

/// A head says it in red as long as something in it is broken, also when it is shut.
#[test]
fn a_head_says_what_failed_in_it() {
    let mut w = Works::new();
    w.says("I run the tests.");
    w.does(Call { state: CallState::Failed, ..call(Tool::Run, "npm test", "1 failed") });
    w.says("I look why.");
    w.does(read("src/pay.rs"));
    assert_eq!(w.sees()[0], "[wrong, shut] I run the tests. | 1 failed");
    w.does(call(Tool::Run, "npm test", "46 passed"));
    assert_eq!(w.sees()[0], "[over, shut] I run the tests.", "the same went well since");
}

/// What stands in sight without a press holds no key, whichever kind of step says it. Who opens it reads all.
#[test]
fn what_a_step_says_without_a_press_holds_no_key() {
    let key = "made-up-9f8e7d";
    let said = [
        (
            Call { state: CallState::Failed, ..ran("cat .env") },
            format!("PORT=3000\nSHOP_API_KEY={key}\n"),
            &["PORT=3000", "SHOP_API_KEY=***"][..],
        ),
        // What a file or a search holds is not shown before a press.
        (changed(".env", 2, 0), format!("@@ 1\n+PORT=3000\n+SHOP_API_KEY={key}\n"), &[]),
        (call(Tool::Search, "SHOP", "2 matches"), format!(".env:1:PORT=3000\n.env:2:SHOP_API_KEY={key}\n"), &[]),
    ];
    for (call, out, shown) in said {
        let mut w = Works::new();
        let what = call.target.clone();
        w.does(Call { out: out.clone(), ..call });
        let now = |w: &Works| {
            let Is::Live { it, .. } = w.0.app.desk.row(w.1, 0).unwrap().is else { panic!("{what}") };
            (it.last.clone(), it.open.clone().map(|it| it.out))
        };
        assert_eq!(now(&w), (shown.iter().map(|it| (*it).to_owned()).collect(), None), "{what}");
        let id = w.0.app.desk.row(w.1, 0).unwrap().id;
        w.0.app.desk.unfold(w.1, id);
        w.0.act();
        assert_eq!(now(&w).1.as_deref(), Some(out.trim_end()), "{what}: who opens it reads all");
    }
}

/// So does what comes in colours: that line has none then, and the others keep theirs.
#[test]
fn a_line_in_colours_holds_no_key_either() {
    let mut w = Works::new();
    let (out, inked) = ("all fine\nSHOP_API_KEY=made-up-9f8e7d", ["^2all fine^0", "SHOP_API_KEY=^3made-up-9f8e7d^0"]);
    let inked = inked.map(|it| it.replace('^', "\u{1b}")).to_vec();
    w.does(Call { out: out.into(), inked: inked.clone(), state: CallState::Failed, ..ran("printenv") });
    let Is::Live { it, .. } = w.0.app.desk.row(w.1, 0).unwrap().is else { panic!("a step") };
    assert_eq!(it.last, ["all fine", "SHOP_API_KEY=***"]);
    assert_eq!(it.inked, [&*inked[0], "SHOP_API_KEY=***"]);
}

/// Neither does the word at the end of a line, nor the last lines of what failed in a turn that is over.
#[test]
fn what_came_of_a_step_and_why_it_failed_hold_no_key() {
    let mut w = Works::new();
    let key = "made-up-9f8e7d";
    w.does(call(Tool::Run, "npm run token", &format!("token: {key}")));
    assert_eq!(w.sees(), ["npm run token"]);
    let out = format!("no such user\nSHOP_API_KEY={key}\n");
    w.does(Call { state: CallState::Failed, out, ..call(Tool::Run, "make", "exit 1") });
    w.says("It has no user yet.");
    w.over();
    // The next time one looks all of it is behind one line. A press on each that is shut, until both steps are there.
    w.0.app.desk.stand(w.1, u64::MAX);
    w.0.act();
    for _ in 0..3 {
        let desk = &mut w.0.app.desk;
        let shut = |is: &Is| matches!(is, Is::Fold { open: false, .. } | Is::Quiet { open: false, .. });
        let rows = (0..desk.rows(w.1)).filter_map(|at| desk.row(w.1, at));
        let ids: Vec<_> = rows.filter(|row| shut(&row.is)).map(|row| row.id).collect();
        ids.into_iter().for_each(|id| desk.unfold(w.1, id));
        w.0.act();
    }
    let desk = &w.0.app.desk;
    let steps: Vec<_> = (0..desk.rows(w.1))
        .filter_map(|at| if let Is::Live { it, .. } = desk.row(w.1, at)?.is { Some(it) } else { None })
        .map(|it| (it.says.clone(), format!("{}{}", it.came, it.wrong), it.last.join("|")))
        .collect();
    let failed = ("make".to_owned(), "exit 1".to_owned(), "no such user|SHOP_API_KEY=***".to_owned());
    assert_eq!(steps, [("npm run token".into(), String::new(), String::new()), failed]);
}

/// A step of each kind, so that none of them goes into a line with another.
fn one(n: usize) -> Call {
    match n % 4 {
        0 => read(&format!("src/a{n}.rs")),
        1 => ran(&format!("make {n}")),
        2 => changed(&format!("src/b{n}.rs"), 1, 0),
        _ => call(Tool::Search, &format!("word{n}"), "3 matches"),
    }
}

fn broken(target: &str) -> Call {
    Call { state: CallState::Failed, out: "error: no".into(), ..call(Tool::Run, target, "exit 2") }
}

/// "After a step is done it should be folded, right? Right now everything's unfolded. It gets really messy" (99, #743). One chapter is
/// open, the one that runs: the one before folds with the first step of the next, and not with its words.
#[test]
fn the_chapter_before_folds_with_the_first_step_of_the_next() {
    let mut w = Works::new();
    w.says("I look at how both round.");
    w.does(read("src/pay.rs"));
    w.says("Now I mend it.");
    assert_eq!(w.sees()[..2], ["[over] I look at how both round.", ". Read pay.rs"], "until then it stands");
    w.does(changed("src/pay.rs", 19, 10));
    let shut = "[over, shut] I look at how both round. | 1 file read";
    assert_eq!(w.sees(), [shut, "[works] Now I mend it.", ". Edit pay.rs | +19 -10"]);
    w.says("And I run the tests.");
    w.does(call(Tool::Run, "npm test", "46 passed"));
    let sees = w.sees();
    assert_eq!((sees.len(), &*sees[0], &*sees[1]), (4, shut, "[over, shut] Now I mend it. | +19 -10"), "{sees:#?}");
}

/// "The last three steps of the part that runs stay in sight, the next one pushes the oldest up into the one line that counts" (LEAD,
/// 1 January, #755). In 0.0.14 only the newest stood there, and one could not see what it had done (99, #743).
#[test]
fn what_is_done_is_one_line_that_counts_and_the_last_three_stand_under_it() {
    for says in [true, false] {
        let mut w = Works::new();
        let head = usize::from(says);
        if says {
            w.says("I go through all of it.");
        }
        for n in 0..12 {
            let it = w.runs(one(n));
            let sees = w.sees();
            assert_eq!(sees.len(), head + (n + 1).min(4), "{n} are done: {sees:#?}");
            w.ends(&it, one(n));
            assert_eq!(w.sees().len(), sees.len(), "it stands until the next one is there");
        }
        let sees = w.sees();
        assert!(sees.last().unwrap().contains("word11"), "{sees:#?}");
        assert!(sees[head].contains("ead 3 files") && !sees[head].contains("more"), "{sees:#?}");
        let line = sees[head].trim_start_matches(". ").to_owned();
        w.press(&line);
        assert_eq!(w.sees().len(), head + 13, "{:#?}", w.sees());
        w.press(&line);
        assert_eq!(w.sees(), sees);
    }
}

/// A turn of 200 steps is as long on the page as one of three, also while it works, and what is known of its rows stays small.
#[test]
fn a_turn_of_two_hundred_steps_is_four_rows_and_weighs_little() {
    let mut w = Works::new();
    let known = |w: &Works| w.0.app.desk.weighs().iter().find(|it| it.what == "session rows").map_or(0, |it| it.bytes);
    for n in 0..200 {
        w.does(one(n));
    }
    let (rows, bytes) = (w.sees().len(), known(&w));
    println!("200 steps: {rows} rows and {bytes} bytes while it works");
    assert!(rows == 4 && bytes < 400_000, "{rows} rows, {bytes} bytes");
}

/// A step that somebody opened stays where it is, and the line that counts those after it opens under it (99, #743). It went over that
/// step with the press, away from under the pointer.
#[test]
fn the_line_that_counts_opens_where_it_stands_under_a_step_that_is_open() {
    let mut w = Works::new();
    w.does(read("src/pay.rs"));
    w.press("Read pay.rs");
    // Two, for "with one step alone it should open that step with one press" (LEAD, 1 January, #743).
    w.does(ran("npm test"));
    w.does(ran("npm run lint"));
    w.does(read("src/till.rs"));
    w.does(read("src/a.rs"));
    w.does(read("src/b.rs"));
    let place = |w: &Works| w.sees().iter().position(|it| it.contains("Ran 2 commands")).unwrap();
    let was = w.sees();
    assert!(was[0].contains("pay.rs") && place(&w) > 0, "{was:#?}");
    let line = was[place(&w)].clone();
    w.press(&line);
    assert!(w.sees()[0].contains("pay.rs") && w.sees().len() > was.len(), "{:#?}", w.sees());
    w.press(&line);
    assert_eq!(w.sees(), was);
}

/// Who was sent takes the place of the step before, and works on over the next ones: that step is done all the same (99, #743).
#[test]
fn a_step_before_a_helper_that_works_is_in_the_line_that_counts() {
    let mut w = Works::new();
    w.does(read("src/pay.rs"));
    for n in 1..4 {
        w.does(one(n));
    }
    let asks = |state| Call { tool: Tool::Agent, target: "Who else rounds".into(), state, ..Call::default() };
    let helper = w.runs(asks(CallState::Running));
    // The last three stay, and the one before them goes in also while somebody works on under all of them (#755, number 182).
    let counts = "Read pay.rs";
    let sees = w.sees();
    assert!(sees.len() == 5 && sees[0] == counts && sees[4].contains("Started a helper"), "{sees:#?}");
    w.does(changed("src/pay.rs", 1, 1));
    let sees = w.sees();
    assert!(sees.len() == 5 && sees[0] == "Read 1 file, ran 1 command", "{sees:#?}");
    assert!(sees[4].contains("Started a helper"), "{sees:#?}");
    w.ends(&helper, asks(CallState::Done));
    w.does(read("src/till.rs"));
    assert_eq!(w.sees().len(), 4, "{:#?}", w.sees());
}

/// "The thought has one place. The next one takes its turn there, all of them are in the fold. No line for each" (99, #743).
#[test]
fn a_thought_stands_where_the_step_stood_and_the_next_takes_its_turn() {
    let mut w = Works::new();
    let thinks = |w: &mut Works, text: &str| w.add(Body::Thought { text: text.into(), took: Some(900) });
    let thoughts = |w: &Works| w.0.rows(w.1).iter().filter(|it| matches!(it, Is::Thinks { .. })).count();
    thinks(&mut w, "Who rounds?");
    assert_eq!(w.sees(), ["(Who rounds?)"]);
    w.does(read("src/pay.rs"));
    assert_eq!(w.sees(), ["Read pay.rs"]);
    thinks(&mut w, "Both of them.");
    assert_eq!(w.sees(), ["Read pay.rs", "(Both of them.)"]);
    thinks(&mut w, "So once is enough.");
    assert_eq!(w.sees(), ["Read pay.rs", "(So once is enough.)"]);
    w.does(changed("src/pay.rs", 1, 1));
    assert_eq!((w.sees().len(), thoughts(&w)), (2, 0), "{:?}", w.sees());
    w.opened();
    assert_eq!(thoughts(&w), 3, "all of them are in the fold: {:?}", w.sees());
}

/// Nova makes up no head. Steps that nothing was said before are one line once the next begins.
#[test]
fn steps_without_a_head_are_one_line_once_the_next_begin() {
    let mut w = Works::new();
    for n in 0..3 {
        w.does(one(n));
    }
    w.says("Now I mend it.");
    w.does(changed("src/pay.rs", 1, 1));
    assert_eq!(
        w.sees(),
        ["Read 1 file, ran 1 command, changed 1 file", "[works] Now I mend it.", ". Edit pay.rs | +1 -1"]
    );
}

/// "What failed and nobody put right is folded too, with its red sign and "1 failed" in the line" (99).
#[test]
fn what_failed_is_folded_and_its_line_says_so() {
    let mut w = Works::new();
    w.says("I go through all of it.");
    w.does(broken("npm run deploy"));
    for n in 0..5 {
        w.does(one(n));
    }
    let line = w.sees()[1].clone();
    assert!(line.starts_with(". [wrong] Ran ") && line.ends_with(" | 1 failed"), "{line}");
    w.says("Now I mend it.");
    w.does(changed("src/pay.rs", 1, 1));
    assert_eq!(w.sees()[0], "[wrong, shut] I go through all of it. | 1 failed");
    w.says("Nearly all of it is done.");
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    let sees = w.sees();
    assert_eq!(sees[1], "\"Nearly all of it is done.\"", "{sees:#?}");
    assert!(sees[0].starts_with("= ") && sees[0].ends_with(" | 1 failed"), "{sees:#?}");
    // "A press opens the chapters, each shut, and a press on one opens it."
    w.press("= ");
    let sees = w.sees();
    // What is open under it says so itself, and it is said once (LEAD, 2 January, #755).
    assert!(sees[0].starts_with("= ") && sees[0].ends_with(", open"), "{sees:#?}");
    assert_eq!(
        sees[1..3],
        ["[wrong, shut] I go through all of it. | 1 failed", "[over, shut] Now I mend it. | +1 -1"],
        "{sees:#?}"
    );
    w.press("Now I mend it");
    assert!(w.sees().iter().any(|it| it == "[over] Now I mend it. | +1 -1"), "{:#?}", w.sees());
}

/// It stood there three times in red, at the head, at the line that counts and at the step itself ("when its unfolded is a little
/// flawed sometimes with test being ran", the owner of 0.0.13, 1 January). What is shut says it, and what is open shows it.
#[test]
fn what_failed_is_said_once() {
    let mut w = Works::new();
    let all = |w: &Works| {
        let sees = w.sees();
        sees.into_iter().filter(|it| it.ends_with("1 failed") || it.ends_with("exit 2")).collect::<Vec<_>>()
    };
    w.says("I go through all of it.");
    w.does(broken("npm run deploy"));
    for n in 0..5 {
        w.does(one(n));
    }
    let line = all(&w);
    assert!(line.len() == 1 && line[0].starts_with(". [wrong] Ran "), "the line says it: {:#?}", w.sees());
    w.press(". [wrong] Ran ");
    let step = all(&w);
    assert!(step.len() == 1 && step[0].contains("npm run deploy | exit 2"), "the step says it: {:#?}", w.sees());
    w.press(". [wrong] Ran ");
    w.press("I go through");
    assert_eq!(w.sees(), ["[works, shut] I go through all of it. | 1 failed"]);
    w.press("I go through");
    w.says("Now I mend it.");
    w.does(changed("src/pay.rs", 1, 1));
    w.says("All the others work.");
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.press("= ");
    // It was opened by hand, so it is open in the turn as well.
    assert!(w.sees().contains(&"[wrong] I go through all of it.".to_owned()), "{:#?}", w.sees());
    w.press("I go through all of it");
    assert!(w.sees().contains(&"[wrong, shut] I go through all of it. | 1 failed".to_owned()), "{:#?}", w.sees());
}

/// "What failed is never lost: its red words stand where it failed, its reason under it" (#755, number 182), for as long as its line is
/// in sight. Then the line that counts says it.
#[test]
fn why_it_failed_stands_there_until_its_line_goes() {
    let mut w = Works::new();
    w.does(broken("npm run deploy"));
    let shows = |w: &Works| {
        let rows = (0..w.0.app.desk.rows(w.1)).filter_map(|at| w.0.app.desk.row(w.1, at));
        rows.map(|row| matches!(row.is, Is::Live { it, .. } if !it.last.is_empty())).collect::<Vec<_>>()
    };
    let long = |n| Call { out: "all of it\n".into(), took: Some(3_000), ..ran(&format!("make {n}")) };
    w.does(long(0));
    w.does(long(1));
    assert_eq!(shows(&w), [true, false, false], "{:#?}", w.sees());
    w.does(long(2));
    w.does(long(3));
    assert!(w.sees()[0].starts_with("[wrong] ") && w.sees()[0].ends_with("1 failed"), "{:#?}", w.sees());
    assert_eq!(shows(&w), [false; 4], "{:#?}", w.sees());
}

/// The same goes well since: nothing failed any more.
#[test]
fn what_was_put_right_is_no_fault_of_the_line() {
    let mut w = Works::new();
    w.does(broken("npm run deploy"));
    w.does(one(0));
    w.does(ran("npm run deploy"));
    for n in 2..6 {
        w.does(one(n));
    }
    let sees = w.sees();
    assert!(sees.len() == 4 && !sees[0].contains("failed"), "{sees:#?}");
}

/// "Never under a hand", and "it does so when that is over" (99).
#[test]
fn nothing_folds_where_somebody_is_at_it() {
    let mut w = Works::new();
    w.says("I look at how both round.");
    w.does(read("src/pay.rs"));
    let id = |w: &Works, at| w.0.app.desk.row(w.1, at).unwrap().id;
    let at = Hand::At(id(&w, 1));
    w.0.app.desk.hand_at(w.1, at);
    w.says("Now I mend it.");
    w.does(changed("src/pay.rs", 1, 1));
    w.says("I test it.");
    w.does(ran("npm test"));
    assert_eq!(w.sees().len(), 6, "{:#?}", w.sees());
    w.0.app.desk.hand_at(w.1, Hand::Away);
    w.0.act();
    assert_eq!(w.sees().len(), 4, "{:#?}", w.sees());
    // The same of the lines of one chapter, and for who reads further up.
    for hand in [Hand::At(id(&w, 3)), Hand::Above] {
        w.0.app.desk.hand_at(w.1, hand);
        let was = w.sees().len();
        for n in 0..6 {
            w.does(one(n));
        }
        assert_eq!(w.sees().len(), was + 6, "{hand:?}: {:#?}", w.sees());
        w.0.app.desk.hand_at(w.1, Hand::Away);
        w.0.act();
        assert_eq!(w.sees().len(), 7, "{hand:?}: {:#?}", w.sees());
    }
    // Who is at the newest line keeps that one, and none of those over it.
    let last = w.sees().len() - 1;
    let at = Hand::At(id(&w, last));
    w.0.app.desk.hand_at(w.1, at);
    w.does(one(6));
    assert_eq!(w.sees().len(), 7, "{:#?}", w.sees());
}

/// "What one opened by hand stays open" (99).
#[test]
fn what_somebody_opened_stays_open() {
    let mut w = Works::new();
    w.says("I look at how both round.");
    w.does(read("src/pay.rs"));
    w.press("Read pay.rs");
    for n in 0..6 {
        w.does(one(n));
    }
    let sees = w.sees();
    assert!(sees.len() == 6 && sees[1] == ". Read pay.rs", "{sees:#?}");
    w.says("Now I mend it.");
    w.does(changed("src/pay.rs", 1, 1));
    assert!(w.sees()[0].starts_with("[over] "), "{:#?}", w.sees());
    w.press("Read pay.rs");
    assert!(w.sees()[0].starts_with("[over, shut] "), "{:#?}", w.sees());
    // A chapter by its head as well, while more of them come.
    w.press("I look at");
    w.says("I test it.");
    w.does(ran("npm test"));
    assert!(w.sees()[0].starts_with("[over] "), "{:#?}", w.sees());
}

/// "One second after the end of a turn all of its work is one line" (99): the desk says so with the end, and nobody has to say anything
/// first. Also of one that was stopped. Not as long as something in it is open by hand.
#[test]
fn the_work_of_a_turn_can_go_into_its_line_with_its_end() {
    for why in [Why::Done, Why::Stopped] {
        let mut w = Works::new();
        w.0.app.desk.stand(w.1, 1);
        w.says("I look at how both round.");
        w.does(read("src/pay.rs"));
        w.does(changed("src/pay.rs", 1, 1));
        w.says("Both round once now.");
        assert_eq!(w.0.app.desk.ends_from(w.1), None);
        w.add(Body::Ended(Ended { why: why.clone(), took: 9_000, ..Ended::default() }));
        assert!(w.sees()[0].starts_with("[over] "), "it stands until the window says so: {:#?}", w.sees());
        w.press("Read pay.rs");
        assert_eq!(w.0.app.desk.ends_from(w.1), None, "somebody reads that");
        w.press("Read pay.rs");
        let from = w.0.app.desk.ends_from(w.1).expect("it is over");
        w.0.app.desk.stand(w.1, from);
        w.0.act();
        assert_eq!(
            w.sees()[..2],
            ["= Edited pay.rs, read pay.rs", "\"Both round once now.\""],
            "{why:?}: {:#?}",
            w.sees()
        );
        assert_eq!(w.0.app.desk.ends_from(w.1), None);
    }
}

/// "One paragraph of the agent is one thing: it is the heading as a whole, or it is an answer as a whole" (LEAD, 31 December, #747).
/// "Good." stood alone over the rest of its own line.
#[test]
fn a_paragraph_is_the_head_as_a_whole_or_an_answer_as_a_whole() {
    let short = "Good. Three photos at first, and the map comes after the payment.";
    let long = "The photos are most of it: 48 of them load at once, though a phone shows three. I load three now, and the rest as one swipes.";
    let sees = |says: &str| {
        let mut w = Works::new();
        w.says(says);
        w.does(read("src/pay.rs"));
        w.does(ran("npm test"));
        w.sees()
    };
    let heads = |all: &[String], says: &str| all.iter().any(|it| it.starts_with('[') && it.contains(says));
    let all = sees(short);
    assert!(heads(&all, short) && !all.iter().any(|it| it.contains("Good.") && !it.contains("payment")), "{all:#?}");
    let all = sees(long);
    assert!(
        !heads(&all, "I load three now") && all.iter().any(|it| it.contains("48 of them") && it.contains("swipes")),
        "{all:#?}"
    );
    // What stands in a paragraph before it is an answer, as it was.
    let all = sees(&format!("{long}\n\n{short}"));
    assert!(heads(&all, short) && !heads(&all, "swipes"), "{all:#?}");
}

/// "If it's like 'read this and this file' instead of 'read this, then read this', there can be some type of intuitive folding for
/// repeats" (#730). While it works the line that counts does that. In a part that one opens three or more of a kind in a row are one
/// line, and that opens (LEAD, 1 January, #755).
#[test]
fn in_a_part_that_one_opens_three_of_a_kind_in_a_row_are_one_line() {
    let mut w = Works::new();
    w.says("I look at how both round.");
    for n in 0..5 {
        w.does(read(&format!("src/{n}.rs")));
    }
    w.does(ran("npm run one"));
    w.does(ran("npm run two"));
    for n in 0..3 {
        w.does(changed(&format!("src/b{n}.rs"), 2, 1));
    }
    // What failed and what the tests say is never in such a line, and a thought parts them.
    w.does(ran("npm run three"));
    w.does(Call { state: CallState::Failed, ..call(Tool::Run, "npm run four", "exit 2") });
    w.does(call(Tool::Run, "npm test", "46 passed"));
    w.does(ran("npm run five"));
    w.does(read("src/c.rs"));
    w.add(Body::Thought { text: "Hm.".into(), took: Some(900) });
    w.does(read("src/d.rs"));
    w.does(read("src/e.rs"));
    let works = w.sees();
    assert!(works[1].contains("Read 5 files, ran 6 commands, changed 3 files"), "{works:#?}");
    w.says("Both round once now.");
    w.0.app.desk.stand(w.1, u64::MAX);
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.press("= ");
    w.press("I look at how both round.");
    let all = |open: &str, files: &[&str]| {
        let before = ["I look at how both round.".to_owned(), format!(". Read 5 files{open}")];
        let after = [
            ". npm run one",
            ". npm run two",
            ". Changed 3 files +6 -3",
            ". npm run three",
            ". npm run four | exit 2",
            ". Run tests | 46 passed",
            ". npm run five",
            ". Read c.rs",
            ". (Hm.)",
            ". Read d.rs",
            ". Read e.rs",
        ];
        before.into_iter().chain(files.iter().chain(&after).map(|it| (*it).to_owned())).collect::<Vec<_>>()
    };
    let sees = |w: &Works| {
        let all = w.sees();
        let from = all.iter().position(|it| it.contains("I look at how")).unwrap();
        let head = "I look at how both round.".to_owned();
        [&[head][..], &all[from + 1..all.iter().position(|it| it.contains("once now")).unwrap()]].concat()
    };
    let shut = all("", &[]);
    assert_eq!(sees(&w), shut);
    w.press("Read 5 files");
    let files = [". Read 0.rs", ". Read 1.rs", ". Read 2.rs", ". Read 3.rs", ". Read 4.rs"];
    assert_eq!(sees(&w), all(", open", &files));
    // One of them is opened and shut in it, and the line stays where it is.
    w.press("Read 3.rs");
    w.press("Read 3.rs");
    assert_eq!(sees(&w), all(", open", &files));
    // Shut it has none of them, also the one that somebody opened, and that one is shut when they come again.
    w.press("Read 3.rs");
    w.press("Read 5 files");
    assert_eq!(sees(&w), shut);
    w.press("Read 5 files");
    assert_eq!(sees(&w), all(", open", &files));
    w.press("Read 5 files");
    assert_eq!(sees(&w), shut);
}
