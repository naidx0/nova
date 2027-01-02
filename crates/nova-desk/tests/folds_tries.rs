//! What a person loses sight of when the work of an agent folds itself: read by one who did not build it (99 and 130, #743).

use crate::sees::World;
use nova_desk::*;
use nova_model::{Body, Call, CallState, Changes, Ended, Item, RunId, Said, Sent, ThingId, Tool, Who, Why};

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

fn lines(changes: Option<Changes>) -> String {
    changes.map_or_else(String::new, |it| format!(" +{} -{}", it.added, it.removed))
}

fn helper(target: &str) -> Call {
    Call { tool: Tool::Agent, target: target.into(), behind: true, ..Call::default() }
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

    fn runs(&mut self, call: Call) -> Item {
        self.does(Call { state: CallState::Running, took: None, result: String::new(), out: String::new(), ..call })
    }

    fn says(&mut self, text: &str) {
        self.add(Body::Words { text: text.into(), done: true });
    }

    /// The turn is over, and a second later its work goes into its line, unless the desk says that somebody reads there.
    fn over(&mut self, why: Why) {
        self.add(Body::Ended(Ended { why, took: 9_000, ..Ended::default() }));
        self.folds();
        self.2 = Some(RunId(self.0.all[0].id()));
    }

    fn folds(&mut self) {
        if let Some(from) = self.0.app.desk.ends_from(self.1) {
            self.0.app.desk.stand(self.1, from);
            self.0.act();
        }
    }

    /// The window is at this talk, and has been from its first word on.
    fn reads(&mut self) {
        self.0.app.desk.stand(self.1, 1);
        self.0.act();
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

    fn press(&mut self, says: &str) {
        let at =
            self.sees().iter().position(|it| it.contains(says)).unwrap_or_else(|| panic!("{says}: {:#?}", self.sees()));
        let id = self.0.app.desk.row(self.1, at).unwrap().id;
        self.0.app.desk.unfold(self.1, id);
        self.0.act();
    }
}

/// "What one opened by hand stays open" (99). A step of the turn before is open and read, that turn is over and stands for it. The
/// person goes on, and the end of the next turn shuts it.
#[test]
fn what_somebody_opened_in_the_turn_before_stays_open_when_the_next_one_ends() {
    let mut w = Works::new();
    w.reads();
    w.says("I look at it.");
    w.does(read("src/pay.rs"));
    w.press("Read pay.rs");
    w.says("Both round.");
    w.over(Why::Done);
    let open = ["[over] I look at it.", ". Read pay.rs", "\"Both round.\""];
    assert_eq!(w.sees(), open, "it is open by hand, and stands");
    w.says("I test it.");
    w.does(ran("npm test"));
    w.says("It works.");
    w.over(Why::Done);
    let sees = w.sees();
    assert_eq!(sees[sees.len() - 2..], ["= Ran tests", "\"It works.\""], "{sees:#?}");
    assert_eq!(sees[..3], open, "nobody shut it: {sees:#?}");
}

/// How long a turn took is said once. Its line "Worked for 9 s" says it, and where there is none because a step is open by hand the line of
/// its end does, as before 0.0.15 (LEAD, 2 January, #755).
#[test]
fn how_long_it_took_is_said_also_while_a_step_is_open_by_hand() {
    for why in [Why::Done, Why::Stopped, Why::Failed("The network is gone.".into())] {
        let mut w = Works::new();
        w.reads();
        w.says("I look at it.");
        w.does(read("src/pay.rs"));
        w.press("Read pay.rs");
        w.says("Both round.");
        w.over(why.clone());
        let says = |w: &Works| {
            let (desk, t) = (&w.0.app.desk, w.1);
            let of = |at: usize| {
                let over = match desk.row(t, at).unwrap().is {
                    Is::Over(end, _) => Some(end.says.clone()),
                    Is::Fold { took, .. } => Some(words::worked(took)),
                    _ => None,
                };
                let told = desk.told(t, at).map(|it| match it.end {
                    Some(end) => end.says,
                    // A plain answer has it beside the copy.
                    None if !it.says_took => words::counts(it.took),
                    None => String::new(),
                });
                [over, told]
            };
            (0..desk.rows(t)).flat_map(of).flatten().filter(|it| it.contains("9 s")).collect::<Vec<_>>()
        };
        assert_eq!(says(&w).len(), 1, "{why:?}, open: {:?} {:?}", says(&w), w.sees());
        w.press("Read pay.rs");
        w.0.app.desk.hand_at(w.1, Hand::Away);
        w.folds();
        assert_eq!(says(&w), ["Worked for 9 s"], "{why:?}, shut: {:?}", w.sees());
    }
}

/// "What one opened by hand stays open, also when a message is sent from this window" (LEAD of 31 December, #743). Who leaves the
/// talk and comes back finds it folded.
#[test]
fn what_is_open_stays_when_one_sends_and_not_when_one_leaves() {
    let mut w = Works::new();
    w.reads();
    w.says("I look at it.");
    w.does(read("src/pay.rs"));
    w.press("Read pay.rs");
    w.says("Both round.");
    w.over(Why::Done);
    let open = w.sees();
    // As the window does for a message that it sends.
    w.0.app.desk.stand(w.1, u64::MAX);
    w.0.act();
    assert_eq!(w.sees(), open);
    w.0.app.desk.go(View::Control);
    w.0.act();
    w.0.app.desk.go(View::Thing(w.1));
    w.0.act();
    let folded = ["= Read pay.rs", "\"Both round.\""];
    assert_eq!(w.sees(), folded);
    // It is the same for a turn that ended a moment ago.
    w.says("I test it.");
    w.does(ran("npm test"));
    w.press("Run tests");
    w.says("It works.");
    w.add(Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }));
    w.0.app.desk.go(View::Control);
    w.0.act();
    w.0.app.desk.go(View::Thing(w.1));
    w.0.act();
    assert_eq!(w.sees()[..2], folded);
    assert!(w.sees().contains(&"= Ran tests".to_owned()), "{:#?}", w.sees());
}

/// "What is no step stays as it is: a question, a card, pictures and files of the answer, helpers that still work" (99, point 4). One
/// was sent, works on behind the turn, and the turn is over.
#[test]
fn a_helper_that_still_works_is_not_in_the_line_of_a_turn_that_is_over() {
    for many in [1, 2] {
        let mut w = Works::new();
        w.reads();
        w.does(read("src/pay.rs"));
        for n in 0..many {
            w.runs(helper(&format!("Who rounds {n}")));
        }
        let with =
            |w: &Works| w.0.rows(w.1).iter().filter(|it| matches!(it, Is::Rest { .. } | Is::Live { .. })).count();
        assert!(with(&w) > 0, "it stands while the turn works: {:#?}", w.sees());
        w.says("They go on, and I tell you.");
        w.over(Why::Done);
        assert!(with(&w) > 0, "{many} still work, and nobody sees that but in the words of the line: {:#?}", w.sees());
    }
}

/// "What one opened by hand stays open" (99). The line that counts is open, and the agent begins with the next part: the line is still
/// there, and all that stands under it.
#[test]
fn the_line_that_counts_stays_open_when_the_next_part_begins() {
    for says in [false, true] {
        let mut w = Works::new();
        w.reads();
        if says {
            w.says("I look at it.");
        }
        for file in ["src/pay.rs", "src/order.rs"] {
            w.does(read(file));
        }
        w.does(ran("npm test"));
        w.does(read("src/till.rs"));
        for file in ["src/tax.rs", "src/vat.rs"] {
            w.does(read(file));
        }
        w.press("Read 2 files, ran 1 command");
        let is =
            |w: &Works| w.sees().iter().any(|it| it.contains("Read ") && it.contains(" files, ran 1 command, open"));
        assert!(is(&w), "{:#?}", w.sees());
        w.says("Now I mend it.");
        w.does(read("src/sum.rs"));
        assert!(is(&w), "a head over it: {says}, the line that was opened is gone: {:#?}", w.sees());
    }
}

/// Opens a talk whose one turn has so many items, a paragraph and then three steps, and goes up in it to its beginning.
/// Gives how long the slowest answer took the desk.
fn goes_up(many: usize, over: bool, steps: bool) -> [f64; 2] {
    let mut w = World::new(1);
    let space = w.all[0].spaces()[0];
    let (t, run) = (w.all[0].thread(space, "Long"), Some(RunId(w.all[0].id())));
    let one = |n: usize| match if steps { n % 4 } else { 0 } {
        0 => Body::Words { text: format!("Now I look at part {n}:"), done: true },
        1 => Body::Call(ran(&format!("cargo test part_{n}"))),
        2 => Body::Call(read(&format!("src/part_{n}.rs"))),
        _ => Body::Call(call(Tool::Search, &format!("src/part_{n}.rs"), "")),
    };
    let ended = Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
    let all: Vec<_> = (0..many).map(one).chain(over.then_some(ended)).collect();
    let items = all.into_iter().map(|body| w.all[0].item(t, run, body)).collect();
    w.all[0].write(vec![], items);
    w.rest();
    w.app.desk.go(View::Thing(t));
    let (mut most, mut sum) = (0.0_f64, 0.0);
    let mut turn = |w: &mut World| {
        let began = std::time::Instant::now();
        w.rest();
        let took = began.elapsed().as_secs_f64() * 1000.0;
        (most, sum) = (most.max(took), sum + took);
    };
    turn(&mut w);
    while w.app.desk.around(t).older {
        w.app.desk.scrolled_up(t);
        turn(&mut w);
    }
    [most, sum]
}

#[test]
#[ignore = "a measurement"]
fn how_long_it_takes_to_go_up_in_a_long_turn() {
    for (over, steps) in [(false, true), (true, true), (false, false), (true, false)] {
        for many in [500, 1_000, 2_000, 4_000] {
            let [most, sum] = goes_up(many, over, steps);
            println!("over {over}, steps {steps}, {many} items: {most:.0} ms for the slowest, {sum:.0} ms in all");
        }
    }
}

/// What is put away of a turn is worked out once for all its rows. Else twice as many paragraphs take four times as long, and
/// a page that came is not shown for half a second.
#[test]
fn a_turn_of_many_paragraphs_does_not_hold_up_who_goes_up_in_it() {
    let least = |many| (0..3).map(|_| goes_up(many, true, false)[0]).fold(f64::MAX, f64::min);
    let (few, many) = (least(250), least(1_000));
    assert!(many < 9.0 * few, "{many:.0} ms for the slowest page of 1,000 paragraphs, and {few:.0} ms for 250");
}

/// "An opened line that counts stays" (LEAD, 31 December, #743), also when one opens a step in it, whichever that is, and the next
/// message is there already. It went with the first one, and all under it came up by its height, away from under the pointer.
#[test]
fn the_line_that_counts_stays_whichever_step_in_it_is_opened() {
    let steps = ["npm run one", "npm run two", "Read pay.rs", "npm run three"];
    for step in steps {
        let mut w = Works::new();
        w.reads();
        w.does(ran("npm run one"));
        w.does(ran("npm run two"));
        w.does(read("src/pay.rs"));
        // One step is read already, and then the line before it is opened.
        w.press("Read pay.rs");
        w.does(ran("npm run three"));
        w.does(ran("npm run last"));
        w.press("Ran ");
        w.does(read("src/till.rs"));
        w.does(read("src/tax.rs"));
        w.says("It works.");
        w.over(Why::Done);
        w.add(said("And now the next thing."));
        w.does(ran("npm run four"));
        let open = w.sees();
        assert!(open[0].starts_with("Ran 4 commands") && open[0].ends_with(", open"), "{open:#?}");
        // Who presses it has the pointer there.
        let at = open.iter().position(|it| it.contains(step)).unwrap();
        let hand = w.0.app.desk.row(w.1, at).unwrap().id;
        w.0.app.desk.hand_at(w.1, Hand::At(hand));
        for _ in 0..2 {
            w.press(step);
            assert_eq!(w.sees(), open, "{step}");
        }
    }
}

/// The same where only one step stands open and the line over it is shut: it says no less when one presses there.
#[test]
fn a_line_of_a_turn_before_counts_the_same_while_a_hand_is_under_it() {
    let mut w = Works::new();
    w.reads();
    for file in ["one", "two", "three", "four"] {
        w.does(read(&format!("src/{file}.rs")));
        w.does(ran(&format!("npm run {file}")));
        if file == "two" {
            w.press("npm run two");
        }
    }
    w.says("It works.");
    w.over(Why::Done);
    w.add(said("And now the next thing."));
    w.does(ran("npm run five"));
    let open = w.sees();
    let at = open.iter().position(|it| it.contains("npm run two")).unwrap();
    assert!(at == 1 && open[0].starts_with("Read 4 files, ran 3 commands"), "{open:#?}");
    let hand = w.0.app.desk.row(w.1, at).unwrap().id;
    w.0.app.desk.hand_at(w.1, Hand::At(hand));
    // Something in that turn is drawn anew: the line itself is opened and shut.
    w.press("Read 4 files");
    w.press("Read 4 files");
    assert_eq!(w.sees(), open);
}

/// "The line that counts with one step alone should open that step with one press" (LEAD, 1 January, #743). It opened to a row that
/// said the same once more, and only a press on that one showed what came out.
#[test]
fn a_line_with_one_step_alone_opens_that_step_with_one_press() {
    for later in [false, true] {
        let mut w = Works::new();
        w.reads();
        w.does(Call { out: "46 passed".into(), ..ran("npm test") });
        w.does(read("src/a.rs"));
        w.does(read("src/b.rs"));
        w.runs(read("src/till.rs"));
        let was = w.sees();
        let at =
            |w: &Works| w.sees().iter().position(|it| it.contains("npm test") || it.contains("Run tests")).unwrap();
        let line = at(&w);
        let press = |w: &mut Works| {
            let id = w.0.app.desk.row(w.1, line).unwrap().id;
            w.0.app.desk.unfold(w.1, id);
            w.0.act();
        };
        press(&mut w);
        let open = |w: &Works| {
            (0..w.0.app.desk.rows(w.1))
                .filter_map(|at| match w.0.app.desk.row(w.1, at)?.is {
                    Is::Live { it, .. } => it.open.as_ref().map(|it| (at, it.out.clone())),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(open(&w), [(line, "46 passed".to_owned())], "where the line stood: {:#?}", w.sees());
        assert_eq!(w.sees().len(), was.len(), "nothing says it twice: {:#?}", w.sees());
        if later {
            // Another one is done: what is open stays, and the line counts the rest.
            w.does(ran("npm run lint"));
            assert_eq!(open(&w).len(), 1, "{:#?}", w.sees());
        }
        // Once more, and with the hand gone, it is the line again.
        press(&mut w);
        w.0.app.desk.hand_at(w.1, Hand::Away);
        w.0.act();
        assert_eq!(open(&w), [], "{:#?}", w.sees());
        if !later {
            assert_eq!(w.sees(), was);
        }
    }
}

/// "One press opens a line with one step alone" (99, #743), also when words and two more steps came after it. The part that they are in
/// is looked at by itself then, and the line before it was no longer known as one of a single step: the press opened the line alone.
#[test]
fn a_line_with_one_step_alone_opens_it_also_when_more_came_after_it() {
    let mut w = Works::new();
    w.reads();
    w.does(ran("npm run shop"));
    w.says("It goes on.");
    w.does(read("src/last.ts"));
    // With this one only the last part is looked at anew.
    w.does(read("src/more.ts"));
    w.press("npm run shop");
    let step = w.0.app.desk.gave_place(w.1).unwrap_or_else(|| panic!("the line alone is open: {:#?}", w.sees()));
    let rows = (0..w.0.app.desk.rows(w.1)).filter_map(|at| w.0.app.desk.row(w.1, at));
    let open: Vec<_> =
        rows.filter(|it| matches!(&it.is, Is::Live { it, .. } if it.open.is_some())).map(|it| it.id).collect();
    assert_eq!(open, [step.1], "{:#?}", w.sees());
}

/// A line with one step alone gives its place to that step, and the desk says so. The step over it, that one shut before, is the line of
/// its part then, with the same name: the window took that line for the one that was pressed (99, #743, storm 50).
#[test]
fn a_line_with_one_step_alone_says_which_step_takes_its_place() {
    let mut w = Works::new();
    w.reads();
    let first = w.does(read("src/first.ts"));
    w.press("Read first.ts");
    let second = w.does(ran("npm run shop"));
    for file in ["src/a.ts", "src/b.ts", "src/last.ts"] {
        w.does(read(file));
    }
    let row = |w: &Works, says: &str| {
        let at = w.sees().iter().position(|it| it.contains(says)).unwrap_or_else(|| panic!("{says}: {:#?}", w.sees()));
        w.0.app.desk.row(w.1, at).unwrap().id
    };
    w.0.app.desk.hand_at(w.1, Hand::At(row(&w, "first.ts")));
    w.press("Read first.ts");
    assert_eq!(w.0.app.desk.gave_place(w.1), None, "a step stands for itself");
    let line = row(&w, "npm run shop");
    w.press("npm run shop");
    w.0.app.desk.hand_at(w.1, Hand::At(row(&w, "npm run shop")));
    w.0.act();
    let step = row(&w, "npm run shop");
    assert_eq!((step.item, line.part), (second.id, Part::Past), "{:#?}", w.sees());
    assert_eq!(w.0.app.desk.gave_place(w.1), Some((line, step)));
    assert_eq!(row(&w, "first.ts"), RowId { item: first.id, part: Part::Past }, "{:#?}", w.sees());
}

/// "Never under a hand" and "who presses a line keeps that line under the pointer" (LEAD, 31 December, #743). One shuts a step and is
/// still there: it went into the line over it with that press, and something else stood under the pointer. It goes when the hand does.
#[test]
fn a_step_that_one_shuts_goes_into_its_line_when_the_hand_is_gone() {
    for over in [false, true] {
        let mut w = Works::new();
        w.reads();
        w.does(read("src/one.rs"));
        w.does(ran("npm run one"));
        w.does(ran("npm run two"));
        w.press("npm run two");
        w.does(read("src/three.rs"));
        w.does(ran("npm run three"));
        w.press("npm run three");
        w.does(read("src/four.rs"));
        if over {
            w.says("It works.");
            w.over(Why::Done);
            w.add(said("And now the next thing."));
            w.does(ran("npm run five"));
        }
        let open = w.sees();
        let at = open.iter().position(|it| it.contains("npm run two")).unwrap();
        let hand = w.0.app.desk.row(w.1, at).unwrap().id;
        // The window says where the hand is a moment before the press or after it.
        for before in [true, false] {
            let hands = |w: &mut Works, hand| {
                w.0.app.desk.hand_at(w.1, hand);
                w.0.act();
            };
            if before {
                hands(&mut w, Hand::At(hand));
            }
            w.press("npm run two");
            hands(&mut w, Hand::At(hand));
            assert_eq!(w.sees(), open, "{over} {before}");
            hands(&mut w, Hand::Away);
            let gone = w.sees();
            assert!(gone.len() < open.len() && !gone.iter().any(|it| it.contains("npm run two")), "{over}: {gone:#?}");
            // Opened again it stands where it stood.
            w.press(&gone[0].clone());
            w.press("npm run two");
            w.press(&w.sees()[0].clone());
            assert_eq!(w.sees(), open, "{over} {before}");
        }
    }
}

fn said(text: &str) -> Body {
    Body::Said(Said {
        by: Who::Me,
        text: text.into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}
