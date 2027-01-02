//! What goes on beside a talk, in every state that it can have: who helps, the pages and the commands. Each is a sign, its name
//! with how it stands under it, and what one can press at the right.

use nova_desk::{HERE, View};
use nova_model::{
    Copied, Copying, Down, Job, JobId, JobKind, JobState, Lacks, Mark, Row, STOPPED, Thing, ThingId, Work,
};
use stencil_ui::NodeId;

use super::tests::job;
use crate::pages::tests::{hears_its_own, left_there, talk_at_work, works_on};
use crate::tests::Screen;

/// So many dots to a point, and the two sizes in which the owner looks at it.
const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];
const MINUTE: i64 = 60_000;

fn works(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Working { work: Work::Run }, "Running npm test".into());
}

fn asks(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Asks, "Which of the two lists is the right one?".into());
}

fn stopped(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Seen, STOPPED.into());
}

fn at_limit(it: &mut Thing) {
    (it.mark, it.line, it.limit) = (Mark::Stopped, "The plan plan limit reached".into(), Some(Default::default()));
}

fn failed(it: &mut Thing) {
    it.fails("No answer from the shop".into());
}

fn in_line(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Working { work: Work::Think }, "Waiting for free memory, 2 ahead".into());
    (it.waits, it.lacks) = (true, Some(Lacks::Memory));
}

fn away(it: &mut Thing) {
    works(it);
    let host = nova_model::Host {
        id: nova_model::HostId::new(),
        name: "Desk".into(),
        system: "windows".into(),
        laptop: false,
        made: None,
        version: String::new(),
    };
    let gone = Some(crate::nova::now() - 12 * MINUTE);
    it.on = Some(Box::new(nova_model::afar::On { host, nick: None, away: gone, lost: false }));
}

fn changed(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Seen, "Both are mended.".into());
    it.copy = Some(Copied { is: Copying::There, changed: 3, ..Copied::default() }.into());
}

fn taken(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Seen, "Both are mended.".into());
    let now = Some(crate::nova::now());
    it.copy = Some(Copied { is: Copying::Taken, changed: 2, taken: now, ..Copied::default() }.into());
}

type State = (&'static str, fn(&mut Thing));

/// Every state of one that helps, each with a name that says which one it is.
const STATES: [State; 9] = [
    ("Runs the tests", works),
    ("Compares the two lists", asks),
    ("Reads the old receipts", stopped),
    ("Writes the letter to the bank", at_limit),
    ("Asks the shop for its prices", failed),
    ("Counts the stock", in_line),
    ("Draws the page", away),
    ("Mends the till", changed),
    ("Tidies the folder", taken),
];

/// These states, each of one that helps the same session, over the box.
fn all_of(s: &mut Screen, states: &[State]) -> (ThingId, Vec<ThingId>) {
    let (of, who) = job(s, states.len(), 0);
    let rev = s.window.nova.desk.thing(of).unwrap().rev + 1_000;
    let mut rows = vec![];
    for (n, (id, (name, is))) in who.iter().zip(states).enumerate() {
        let mut it = s.window.nova.desk.thing(*id).unwrap().clone();
        (it.rev, it.name, it.made) = (rev, (*name).into(), it.made + n as i64);
        is(&mut it);
        rows.push(Row::Thing(it));
    }
    let mut own = s.window.nova.desk.thing(of).unwrap().clone();
    (own.rev, own.mark) = (rev, Mark::Working { work: Work::Think });
    rows.push(Row::Thing(own));
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev, rows, anew: false }));
    s.run(300.0);
    (of, who)
}

fn command(n: u128, thing: ThingId, words: &str, state: JobState) -> Job {
    Job {
        id: JobId(uuid::Uuid::from_u128(n)),
        thing,
        kind: JobKind::Command,
        words: words.into(),
        folder: "/home/shop".into(),
        call: None,
        terminal: None,
        ports: vec![],
        since: crate::nova::now() - 9 * MINUTE,
        state,
        settled: false,
        idle: None,
    }
}

/// Pages and commands of one session: one page that its agent works on, one that the person has, one that waits for them and one
/// of an earlier turn. A command that runs, one that is being stopped and one that was.
fn pages_and_commands(s: &mut Screen) -> ThingId {
    use nova_pages::{Holder, News, Turn};
    let talk = talk_at_work(s);
    let sites = [
        ("https://shop.example/list", "All tables", "Compares prices"),
        ("https://bank.example", "Your account", "Reads the last month"),
        ("https://post.example/send", "Send a letter", "Fills in the form"),
    ];
    let all = works_on(s, talk, &sites);
    hears_its_own(s, all[1], News::Held(Holder::Person));
    hears_its_own(s, all[2], News::YourTurn { words: "Sign in to the post".into(), reason: Turn::SignIn });
    hears_its_own(s, all[2], News::Held(Holder::Person));
    left_there(s, talk, &["https://docs.example/tills"]);
    let jobs = vec![
        Job {
            ports: vec![nova_model::Port { port: 5173, page: Some("Shop".into()) }],
            ..command(1, talk, "", JobState::Runs)
        },
        command(2, talk, "cargo watch -x test", JobState::Stopping),
        command(3, talk, "tail server.log", JobState::Runs),
    ];
    s.window.nova.act(|d| d.hear(HERE, Down::Jobs(jobs.clone())));
    // Only what was stopped here can be started again here.
    let last = jobs[2].id;
    s.window.nova.act(|d| d.turn_job(talk, last, false));
    let stopped = jobs.into_iter().map(|it| if it.id == last { Job { state: JobState::Stopped, ..it } } else { it });
    let stopped = stopped.collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Jobs(stopped)));
    s.run(300.0);
    talk
}

/// What is seen of these in this row, as [x, y, wide, high].
fn seen_in(s: &mut Screen, row: NodeId, what: &str) -> Vec<[f32; 4]> {
    let all = s.window.ui.query_all_in(row, what).unwrap();
    all.into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 0.0 && it[3] > 0.0).collect()
}

/// Each of these rows is as high as the others, its signs and names stand under each other, and what one can press ends at one
/// edge at the right, in the middle of the row and on nothing.
fn all_have_one_form(s: &mut Screen, rows: &str, [sign, name, under, press]: [&str; 4], at: &str) {
    let all = s.all(rows);
    assert!(all.len() > 1, "{at}: {}", s.text());
    let mut edges: [Vec<f32>; 3] = Default::default();
    for row in all {
        let says = s.window.ui.text_content(row);
        let [x, y, wide, high] = s.rect(row);
        assert!((high - 42.0).abs() < 0.6, "{at}: {says} is {high} high");
        let (sign, name) = (seen_in(s, row, sign)[0], seen_in(s, row, name)[0]);
        let under = seen_in(s, row, under);
        assert!(under.len() == 1 && under[0][1] >= name[1] + name[3] - 1.0, "{at}: {says}: {under:?} under {name:?}");
        assert!((under[0][0] - name[0]).abs() < 0.6, "{at}: {says}: {under:?} under {name:?}");
        assert!(name[1] >= y && under[0][1] + under[0][3] <= y + high, "{at}: {says}: {name:?} and {under:?} in {y}");
        edges[0].push(sign[0] + sign[2] / 2.0 - x);
        edges[1].push(name[0] - x);
        let all = seen_in(s, row, press);
        for it in &all {
            assert!((it[1] + it[3] / 2.0 - y - high / 2.0).abs() < 1.1, "{at}: {says}: {it:?} in {y} and {high}");
            for words in [name, under[0]] {
                assert!(words[0] + words[2] <= it[0] + 0.6, "{at}: {says}: {words:?} under {it:?}");
            }
        }
        edges[2].extend(all.iter().map(|it| x + wide - it[0] - it[2]).reduce(f32::min));
    }
    for (what, edges) in ["sign", "name", "press"].iter().zip(&edges) {
        assert!(edges.iter().all(|it| (it - edges[0]).abs() < 1.1), "{at}: each {what} at its own place, {edges:?}");
    }
}

/// Over the box a stopped one was three lines high, with its press alone on the third, further in than its name.
#[test]
fn every_one_that_helps_has_two_lines_and_its_press_at_the_right() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 1400.0, 1.0);
    all_of(&mut s, &STATES);
    s.watch();
    for wide in [1440.0, 860.0, 480.0, 360.0] {
        s.window.ui.set_viewport(wide, 1400.0, 2.0);
        s.over_nothing();
        s.run(400.0);
        let parts = [".helper-sign", ".helper-name", ".helper-now", ".helper-acts .act, .helper-stop"];
        all_have_one_form(&mut s, ".crew-glass .helps", parts, &format!("{wide}"));
        assert_eq!(s.all(".crew-glass .helps").len(), STATES.len());
        // Who it is comes before what one can do with it.
        for name in s.all(".crew-glass .helper-name .fades").into_iter().filter(|_| wide >= 480.0) {
            assert!(s.window.ui.max_scroll(name).x < 1.0, "{wide}: {} is cut", s.window.ui.text_content(name));
        }
    }
}

/// At the foot of its icon what was stopped has the sign that its turn has in the talk, and one at a limit that of the limit. Only
/// what failed is red.
#[test]
fn each_state_of_one_that_helps_has_its_sign_wherever_it_is_listed() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 1400.0, 1.0);
    let (of, _) = all_of(&mut s, &[STATES[0], STATES[2], STATES[3], STATES[4]]);
    let signs = |s: &Screen, rows: &str, of: &str| {
        let row = s.all(rows).into_iter().find(|it| s.window.ui.text_content(*it).contains(of));
        let row = row.unwrap_or_else(|| panic!("no {of} in {rows}: {}", s.text()));
        let has = |it: &str| !s.window.ui.query_all_in(row, &format!(".helper-sign {it}")).unwrap().is_empty();
        [".who.works", ".sign-stopped", ".held", ".sign-wrong"].into_iter().filter(|it| has(it)).collect::<Vec<_>>()
    };
    let all_say = |s: &Screen, rows: &str| {
        assert_eq!(signs(s, rows, "Runs the tests"), [".who.works"], "{rows}");
        assert_eq!(signs(s, rows, "Reads the old receipts"), [".sign-stopped"], "{rows}");
        assert_eq!(signs(s, rows, "Writes the letter"), [".held"], "{rows}");
        assert_eq!(signs(s, rows, "Asks the shop"), [".sign-wrong"], "{rows}");
    };
    all_say(&s, ".job .helps");
    s.watch();
    all_say(&s, ".crew-glass .helps");
    s.window.nova.act(|d| d.view_beside(of, View::Helpers(of)));
    s.run(600.0);
    all_say(&s, ".helpers-line");
}

/// It said what it had in hand when its computer went away, with a light over it, as if it were still at it.
#[test]
fn one_whose_computer_is_away_says_that_over_the_box() {
    let mut s = Screen::new();
    let (of, _) = all_of(&mut s, &[STATES[0], STATES[6]]);
    s.watch();
    let row =
        s.all(".crew-glass .helps").into_iter().find(|it| s.window.ui.text_content(*it).contains("Draws the page"));
    let row = row.expect("its row");
    let says = s.window.ui.text_content(row);
    assert!(says.contains("Desk") && !says.contains("Running"), "{says}");
    let has = |it: &str| s.window.ui.query_all_in(row, it).unwrap().len();
    assert_eq!((has(".gone"), has(".helper-stop"), has(".step-lit")), (1, 0, 0), "nobody can stop it there");
    assert!(says.contains("Continue here"), "what one can do in the talk can be done here too: {says}");
    // In a narrow list of them its computer has no name, and the words say why its line is pale.
    s.window.nova.act(|d| d.view_beside(of, View::Helpers(of)));
    for wide in [1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 800.0, 2.0);
        s.run(600.0);
        let sign = s.rect(s.one(".helpers-line .gone .gone-is"));
        assert!(sign[2] > 10.0 && sign[0] + sign[2] < wide, "{wide}: {sign:?}");
        let line = s.window.ui.closest(s.one(".helpers-line .gone"), ".helpers-line").unwrap();
        let now = s.window.ui.query_all_in(line, ".helpers-word").unwrap()[0];
        assert_eq!(s.window.ui.text_content(now), "Offline", "{wide}");
        assert!(s.rect(now)[2] > 60.0, "{wide}");
    }
}

/// The pages and the commands beside a talk have the same two lines, and the press at the same place.
#[test]
fn pages_and_commands_have_the_form_of_those_who_help() {
    let mut s = Screen::new();
    let talk = pages_and_commands(&mut s);
    for runs in [false, true] {
        for wide in [1440.0, 480.0, 360.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(400.0);
            s.press(&format!("[id=\"{}\"]", super::going::button(talk, runs)));
            s.over_nothing();
            s.run(400.0);
            let parts = [".going-go > .ico", ".going-name", ".going-says", ".going-end"];
            all_have_one_form(&mut s, ".going-line", parts, &format!("{wide}, commands: {runs}"));
            s.key(stencil_ui::Key::Escape, stencil_ui::Modifiers::default());
            s.run(300.0);
        }
    }
}

/// `NOVA_PICTURES=<folder>`: every state side by side, in each place where it is seen, wide and narrow.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_every_state_of_what_goes_on() {
    for look in ["ultra", "night"] {
        for (wide, high) in SIZES {
            let size = format!("{look}-{wide}");
            let mut s = Screen::new();
            s.window.ui.set_viewport(wide, 1400.0, 2.0);
            s.window.nova.act(|d| _ = d.set("frame", look));
            let (of, _) = all_of(&mut s, &STATES);
            s.watch();
            s.over_nothing();
            s.run(400.0);
            s.still(&format!("states-box-{size}"));
            let few = [STATES[0], STATES[2], STATES[3], STATES[4]];
            s.window.nova.act(|d| d.view_beside(of, View::Helpers(of)));
            s.run(600.0);
            s.over_nothing();
            s.still(&format!("states-page-{size}"));
            // What the owner sees: four of them, over the box of their own window.
            let mut s = Screen::new();
            s.window.ui.set_viewport(wide, high, 2.0);
            s.window.nova.act(|d| _ = d.set("frame", look));
            all_of(&mut s, &few);
            s.watch();
            s.over_nothing();
            s.run(400.0);
            s.still(&format!("stopped-box-{size}"));
            let mut s = Screen::new();
            s.window.ui.set_viewport(wide, high, 2.0);
            s.window.nova.act(|d| _ = d.set("frame", look));
            let talk = pages_and_commands(&mut s);
            for (what, runs) in [("pages", false), ("commands", true)] {
                s.press(&format!("[id=\"{}\"]", super::going::button(talk, runs)));
                s.over_nothing();
                s.run(400.0);
                s.still(&format!("states-{what}-{size}"));
                s.key(stencil_ui::Key::Escape, stencil_ui::Modifiers::default());
                s.run(300.0);
            }
        }
    }
}
