//! What one session can have at the same time: a turn that was opened, what an agent made, who helps, what runs and what is
//! kept over the box. `NOVA_PICTURES=<folder>`, run with `--ignored`: each alone, and all of them together.

use std::path::PathBuf;

use nova_model::{Down, Job, JobId, JobKind, JobState, Port, ThingId};
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use crate::talk::tests::thing;
use crate::tests::Screen;

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (900.0, 700.0)];
const REPORT: &[u8] = b"# The shop in winter\n\nWhat sold, and what did not.\n\n| Month | Sold |\n|---|---|\n| October | 41 |\n| November | 58 |\n\nTea sold best.\n";
const CHART: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 160"><rect width="480" height="160" fill="#242424"/><path d="M24 120 L150 84 L280 96 L456 32" fill="none" stroke="#f5f5f5" stroke-width="4"/></svg>"##;
const MADE: [(&str, &[u8]); 9] = [
    ("chart.svg", CHART),
    ("report.md", REPORT),
    ("the numbers of the whole winter.csv", b"month,tea\nOctober,41\nNovember,58\n"),
    ("shop.html", b"<body style='background:#fff'><h1>Shop</h1>"),
    ("notes.md", b"# Notes\n\nTea first."),
    ("cups.csv", b"month,cups\nOctober,3\n"),
    ("tea.svg", CHART),
    ("letter.md", b"# To all customers\n\nWe are open."),
    ("plan.md", b"# Plan\n\nMore tea."),
];

/// A session in a project that has all of `MADE`.
fn shop() -> (Screen, PathBuf) {
    let mut s = Screen::new();
    let work = s.folder().join("shop");
    std::fs::create_dir_all(&work).unwrap();
    let work = nova_model::files::real(work).unwrap();
    // As if the turn that names them wrote them, however long one types before it begins.
    let soon = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    MADE.iter().for_each(|(name, bytes)| {
        std::fs::write(work.join(name), bytes).unwrap();
        std::fs::File::options().write(true).open(work.join(name)).unwrap().set_modified(soon).unwrap();
    });
    let (it, folder) = (thing(&s), work.to_string_lossy().into_owned());
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(folder));
        d.choose_project(it, project);
    });
    s.run(48.0);
    (s, work)
}

fn named(many: usize) -> String {
    MADE[..many].iter().map(|it| format!("[{0}](<{0}>)", it.0)).collect::<Vec<_>>().join(", ")
}

/// A turn of so many things it set out to do. What the third tried failed and was never put right.
fn turn(chapters: usize, end: &str) -> String {
    let says = [
        "I will look at where the order is sent first.",
        "Let me check the reader before I change it.",
        "Let me try it on a phone.",
        "Now I'll count a press once.",
        "Now let me run all tests.",
    ];
    let mut all = String::new();
    for n in 0..chapters {
        all += &format!(
            "say {}\n",
            says.get(n).map_or_else(|| format!("Let me go through part {n} of the shop."), |it| (*it).to_owned())
        );
        all += &format!("read src/a{n}.ts\nread src/b{n}.ts\n");
        all += &if n == 2 {
            "ran adb install app => 1 failed\n".into()
        } else {
            format!("edit src/pay{n}.ts one\\ntwo\nran npm test => {} passed\n", 14 + n)
        };
    }
    format!("{all}say {end}")
}

fn rests(s: &mut Screen, says: &str) {
    s.until("it rests", |s| {
        s.all(".answer").last().is_some_and(|it| s.window.ui.text_content(*it).contains(says))
            && s.window.nova.desk.running().is_empty()
    });
    let it = thing(s);
    s.window.nova.act(|d| d.stand(it, u64::MAX));
    s.run(300.0);
}

/// So many who help, and what they do.
pub fn helpers(many: usize) -> String {
    let jobs = [
        "Check the prices",
        "Write the letter to all customers",
        "Read the till",
        "Look at the tests",
        "Round the numbers",
        "Count the cups",
        "Find the old orders",
        "Compare the shops",
    ];
    let kinds = ["Explore", "general-purpose", "reviewer"];
    let asks = (0..many).map(|n| {
        format!(
            "help h{n} asks {} | {} | x\n",
            kinds[n % 3],
            if n < 8 { jobs[n].to_owned() } else { format!("Read part {n}") }
        )
    });
    let does = (0..many).map(|n| match n % 4 {
        0 => format!("help h{n} run npm run prices\n"),
        1 => format!("help h{n} read src/letter{n}.ts\n"),
        2 => format!("help h{n} say I look.\n"),
        _ => format!("help h{n} run npm test -- --watch=false\n"),
    });
    asks.chain(does).collect()
}

/// What an engine says that runs of this session.
fn runs(s: &mut Screen, of: ThingId, many: usize) {
    let all = [
        ("npm run dev", 5173, Some("Shop")),
        ("npm run docs", 4000, Some("Docs of the shop")),
        ("node tools/mcp.js", 7001, None),
        ("cargo watch -x test", 0, None),
        ("tail -f server.log", 0, None),
    ];
    let jobs = all[..many].iter().zip(1..).map(|((words, port, page), n)| Job {
        id: JobId(uuid::Uuid::from_u128(n)),
        thing: of,
        kind: if *port > 0 { JobKind::Server } else { JobKind::Command },
        words: (*words).into(),
        folder: "/shop".into(),
        call: None,
        terminal: None,
        ports: (*port > 0).then(|| Port { port: *port, page: page.map(Into::into) }).into_iter().collect(),
        since: crate::nova::now() - 180_000 + n as i64,
        state: JobState::Runs,
        settled: false,
    });
    let jobs = jobs.collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Jobs(jobs)));
    s.run(200.0);
}

fn both(s: &mut Screen, name: &str) {
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(500.0);
        std::thread::sleep(std::time::Duration::from_millis(300));
        s.still(&format!("{name}-{wide}"));
        println!("ROOM {name}-{wide}: {}", room(s, high));
    }
}

/// How much of the window is left for the words of the talk.
fn room(s: &mut Screen, high: f32) -> String {
    let Some(talk) = s.all(".pane.on .talk-scroll, .talk-scroll").first().copied() else { return "no talk".into() };
    let top = s.rect(talk)[1];
    let mut first = |of: &str| s.all(of).first().copied().map(|it| s.rect(it)).filter(|it| it[3] > 0.0);
    let (paper, above) = (first(".box"), first(".box-above:not(:empty)"));
    let end = above.or(paper).map_or(high, |it| it[1]);
    format!("{:.0} of {high:.0} ({:.0} %), from {top:.0} to {end:.0}", end - top, (end - top) / high * 100.0)
}

fn unwatched(s: &mut Screen) {
    if !s.all(".crew-glass").is_empty() {
        s.press(".crew-switch");
        s.over_nothing();
        s.run(300.0);
    }
}

fn press(s: &mut Screen, it: NodeId) {
    s.press_with(it, PointerButton::Primary);
    s.over_nothing();
    s.run(400.0);
}

/// Two of three have ended, one of them badly.
fn one_failed() -> Screen {
    let mut s = Screen::new();
    s.say(&format!(
        "say I put 3 on it.\n{}help h1 done Two are wrong.\nhelp h2 fail The till is shut.\nwait",
        helpers(3)
    ));
    s.watch();
    s.until("two have ended", |s| s.all(".helps.broke").len() == 1 && s.all(".helps.crew-over").len() == 1);
    s.run(300.0);
    s
}

#[test]
fn the_name_of_a_helper_stands_apart_from_its_kind() {
    let mut s = one_failed();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
    s.watch();
    // In its card over the box, and in the talk, where one that ended is a step of the work.
    // Who was sent has one line while one of them is at work, and it opens into them.
    s.press(".helpers-sent");
    s.run(300.0);
    for at in [".helps.broke", ".helped.broke"] {
        let [name, kind] = [".helper-name .fades", ".helper-role"].map(|it| s.rect(s.one(&format!("{at} {it}"))));
        // The last 14 of a name are the room in which it would fade.
        assert!(kind[2] > 0.0 && kind[0] - name[0] - (name[2] - 14.0) >= 7.0, "{at}: {name:?} and {kind:?}");
    }
}

/// Its buttons came under the pointer in the moment one pressed the card to read why, and the helper was dropped. Now they stand
/// under its reason all the time, and a press on the line opens it.
#[test]
fn a_press_on_who_failed_opens_it_and_its_buttons_stand_under_it() {
    let mut s = one_failed();
    let [line, acts] = [".broke .helper", ".broke .goes-on"].map(|it| s.rect(s.one(it)));
    assert!(acts[1] >= line[1] + line[3] && acts[3] >= 20.0, "{acts:?} under {line:?}");
    s.goes_to(s.one(".broke .helper"));
    s.until("its page", |s| s.all(".talk").len() == 2);
    assert_eq!(s.all(".talk .helps.broke").len(), 1, "it is still there");
    let mut s = one_failed();
    s.press(".broke [data-does=\"without\"]");
    s.until("nobody asks for it", |s| s.all(".helps.broke").is_empty());
}

/// Small, it said "1 at work" and nothing of the one that failed.
#[test]
fn the_sign_of_who_helps_says_that_one_failed() {
    let mut s = one_failed();
    unwatched(&mut s);
    assert_eq!((s.says(".over-sign.broke"), s.all(".helps").len()), ("1 failed".into(), 0));
}

/// They are over the box, with the sign of work. In the talk it is a step like the others.
#[test]
fn that_helpers_were_sent_has_no_second_sign_of_work() {
    let mut s = one_failed();
    s.watch();
    assert_eq!(
        (s.says(".helpers-done").as_str(), s.all(".helpers-done .glyph").len(), s.all(".crew-glass .who").len()),
        ("Sent helpers, 1 failed", 0, 1)
    );
    s.shot("helpers-two-ended");
}

/// In a narrow pane "Running npm run build" was an R, and the words of the step stood beside it.
#[test]
fn beside_the_signs_what_is_done_now_stays_and_the_step_is_its_number() {
    let mut s = Screen::new();
    s.say(&format!(
        "plan Look at the till, Check the prices, Run it\nsay Three are on it.\n{}run npm run build\nwait",
        helpers(3)
    ));
    s.watch();
    s.until("all of it", |s| s.all(".helps").len() == 3 && s.says(".told-now:not(.bye)").contains("Building it"));
    unwatched(&mut s);
    let clocks = s.all(".talk-now .clock").into_iter().filter(|it| s.rect(*it)[2] > 0.0).count();
    assert_eq!(clocks, 1, "one time in one line");
    s.press(".side-turns");
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    s.run(400.0);
    let says = s.one(".talk-says");
    let wide = s.rect(s.all(".talk")[0])[2];
    assert!(
        wide < 560.0 && s.window.ui.max_scroll(says).x < 1.0,
        "{:?} in {wide}, {} are cut",
        s.rect(says),
        s.window.ui.max_scroll(says).x
    );
    assert_eq!(s.sees(".step-now > *").concat(), "2 of 3");
}

#[test]
fn a_box_without_a_session_has_no_line_of_its_context() {
    let mut s = Screen::new();
    s.until("the box", |s| !s.all(".box").is_empty());
    assert!(s.all(".edge").is_empty(), "a new tab");
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good"));
    assert_eq!(s.all(".edge").len(), 1);
    s.press(".side-turns");
    s.run(300.0);
    assert_eq!((s.all(".box").len(), s.all(".edge").len()), (2, 1), "a new tab beside it");
}

/// It lay on "1 failed", at the end of the lines, and in a narrow pane the pill of what is kept lay there as well.
#[test]
fn the_way_to_the_end_and_what_is_kept_leave_the_figures_free() {
    let (mut s, _) = shop();
    s.say(&turn(12, &format!("A second tap is ignored now: {}.", named(4))));
    rests(&mut s, "A second tap");
    s.until("the row", |s| !s.all(".made-one").is_empty());
    let keeps = s.all(".made-keeps")[1];
    press(&mut s, keeps);
    crate::talk::tests::later(&mut s);
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        s.wheel(".talk-scroll", 9000.0);
        s.run(400.0);
        assert!(s.rect(s.one(".kept-pill"))[2] > 90.0, "at the end it says its name");
        s.press(".took");
        s.over_nothing();
        s.run(400.0);
        let [way, paper, pill] = [".looks-up .to-end", ".box", ".kept-pill"].map(|it| s.rect(s.one(it)));
        assert!(
            (way[0] + way[2] / 2.0 - paper[0] - paper[2] / 2.0).abs() < 1.0 && way[1] + way[3] <= paper[1],
            "{way:?} over {paper:?}"
        );
        assert!((way[1] + way[3] / 2.0 - pill[1] - pill[3] / 2.0).abs() < 1.0, "one line: {way:?} {pill:?}");
        let on = |it: [f32; 4], other: [f32; 4]| {
            it[0] < other[0] + other[2]
                && other[0] < it[0] + it[2]
                && it[1] < other[1] + other[3]
                && other[1] < it[1] + it[3]
        };
        let figures: Vec<_> =
            s.all(":is(.told-head, .told-quiet) .told-result").into_iter().map(|it| s.rect(it)).collect();
        assert!(!figures.iter().any(|it| on(*it, way)), "{way:?} lies on one");
        assert!(
            pill[2] < 34.0 && (4.0..12.0).contains(&(pill[0] - way[0] - way[2])),
            "{pill:?} beside {way:?} at {wide}"
        );
        assert!(!figures.iter().any(|it| on(*it, pill)), "{pill:?} lies on one at {wide}");
        // A little before the end there is no way to it yet, and the whole pill lay on the name of a file.
        s.wheel(".talk-scroll", 9000.0);
        s.run(400.0);
        s.wheel(".talk-scroll", -60.0);
        s.run(400.0);
        assert!(s.all(".looks-up").is_empty() && s.rect(s.one(".kept-pill"))[2] < 34.0, "60 before the end at {wide}");
        s.wheel(".talk-scroll", -300.0);
        s.run(400.0);
        let node = s.one(".kept-pill");
        s.over(node);
        s.run(200.0);
        let whole = s.rect(node);
        assert!(whole[2] > 90.0 && !on(whole, way), "{whole:?} beside {way:?}");
        s.over_nothing();
        // Its last chapters stand open now, so it is further up than one sees.
        let took = s.one(".took");
        s.window.ui.click(took);
        s.run(400.0);
        assert!(s.all(".took.open").is_empty());
    }
}

/// At 900 a card said "Check t..." and "2 s".
#[test]
fn in_a_narrow_pane_the_name_in_a_card_goes_before_its_time() {
    let mut s = one_failed();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    s.run(300.0);
    s.watch();
    // The second card. Who has ended is a step of the talk as well, with a name of its own there.
    let name = s.all(".helps .helper-name .fades")[1];
    assert_eq!(s.window.ui.text_content(name), "Check the prices");
    assert!(s.window.ui.max_scroll(name).x < 1.0, "{:?}", s.rect(name));
}

/// The tab and the list say how a session is called. A third time stood in the head of its pane, which took 48 of the talk.
#[test]
fn a_talk_alone_has_no_head_and_its_buttons_lie_over_it() {
    let mut s = Screen::new();
    s.say(&format!("say {}", "Here is one more thought about the shop and the till in it.\\n\\n".repeat(30)));
    rests(&mut s, "one more thought");
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    s.run(400.0);
    let tops = |s: &mut Screen| [".pane", ".talk-scroll"].map(|it| s.rect(s.all(it)[0])[1]);
    let [pane, talk] = tops(&mut s);
    assert_eq!((talk - pane, s.all(".pane-head h2").len()), (0.0, 0));
    let floats = s.rect(s.one(".pane-head"));
    assert!(floats[1] - pane == 8.0 && floats[2] < 90.0 && floats[3] == 32.0, "{floats:?}");
    // Wherever one is in it, they are not on what the person said.
    let mine = s.rect(s.one(".row-mine .bubble"));
    assert!(mine[0] + mine[2] <= floats[0], "{mine:?} under {floats:?}");
    // One reads further up. A side comes and goes again: each pane has its name, and nothing one reads moves by itself.
    s.window.ui.set_viewport(1440.0, 700.0, 1.0);
    s.run(400.0);
    let buttons = s.rect(s.one(".side-turns"));
    s.wheel(".talk-scroll", -300.0);
    s.run(400.0);
    let line = s.all(".answer p").into_iter().find(|it| s.rect(*it)[1] > 300.0).unwrap();
    let was = s.rect(line)[1];
    let goes = |s: &mut Screen| {
        s.press(".side-turns");
        for _ in 0..30 {
            s.frame();
            let now = s.rect(line)[1];
            assert!((now - was).abs() < 1.5, "it stood at {was} and now at {now}");
        }
    };
    goes(&mut s);
    let [pane, talk] = tops(&mut s);
    assert_eq!((talk - pane, s.all(".pane").len(), s.all(".pane-head h2").len()), (48.0, 2, 1));
    goes(&mut s);
    let [pane, talk] = tops(&mut s);
    assert_eq!((talk - pane, s.rect(s.one(".side-turns"))), (0.0, buttons));
}

/// At the very top of a talk its first line has to make room for the head. It goes there with it and does not jump.
#[test]
fn a_head_comes_over_a_short_talk_in_one_movement() {
    let mut s = Screen::new();
    s.say("say Good");
    rests(&mut s, "Good");
    let stands = |s: &mut Screen| s.rect(s.one(".row-mine .bubble"))[1];
    let first = stands(&mut s);
    for (from, to) in [(first, first + 48.0), (first + 48.0, first)] {
        let node = s.one(".side-turns");
        let (x, y) = s.middle(node);
        s.press_at(x, y, PointerButton::Primary);
        // A press lets 64 ms go by here, and the whole way takes 140.
        let between = stands(&mut s);
        assert!((between - from).abs() > 1.0 && (between - to).abs() > 1.0, "at {between} between {from} and {to}");
        s.run(300.0);
        assert!((stands(&mut s) - to).abs() < 0.5, "{} and not {to}", stands(&mut s));
    }
}

/// Forty bright chapters were louder than the answer under them.
#[test]
fn chapters_that_are_done_are_quieter_than_the_answer() {
    let mut s = Screen::new();
    s.say(&turn(5, "A second tap is ignored now."));
    rests(&mut s, "A second tap");
    crate::talk::tests::later(&mut s);
    s.press(".took");
    s.over_nothing();
    s.run(300.0);
    let light = |s: &Screen, it: NodeId| {
        s.window.ui.node(it).style().computed.color(stencil_ui::css::Property::Color).to_rgba8().rgb().0[0]
    };
    let answer = s.all(".row-answer.row-last .answer p, .row-answer .answer p").pop().map(|it| light(&s, it)).unwrap();
    let names = |s: &Screen| s.all(".told-head").into_iter().map(|it| light(s, it)).collect::<Vec<_>>();
    // Those with something to see stand open now. Shut they are all quieter, but for the one that failed.
    for it in s.all(".told-head.open") {
        press(&mut s, it);
    }
    s.over_nothing();
    s.run(300.0);
    let all = names(&s);
    assert!(
        all.len() == 5 && all.iter().enumerate().all(|(n, it)| (*it > answer) == (n == 2)),
        "{all:?} over an answer of {answer}"
    );
    let first = s.all(".told-head")[0];
    s.over(first);
    s.run(200.0);
    assert!(names(&s)[0] > answer, "under the pointer");
    press(&mut s, first);
    assert!(names(&s)[0] > answer, "and while it is open");
}

/// The third one fell alone into a second line.
#[test]
fn the_files_of_the_last_turn_stay_in_one_line_and_a_press_shows_all() {
    let mut s = Screen::new();
    s.say("edit src/pay0.ts one\nedit src/pay1.ts one\nedit src/the_prices_of_winter.ts one\nsay Done.");
    rests(&mut s, "Done.");
    s.press(".side-turns");
    // Since 28 December they have a line of their own, without the kinds before them: at 900 a second name has room.
    for (wide, files, more) in [(1920.0, 3, ""), (900.0, 2, "1 more"), (1920.0, 3, ""), (900.0, 2, "1 more")] {
        s.window.ui.set_viewport(wide, 700.0, 1.0);
        s.run(400.0);
        let line = s.one(".made-line");
        let (high, room) = (s.rect(line)[3], s.window.ui.max_scroll(line).x);
        assert_eq!(
            (s.sees(".made-last").len(), s.sees(".made-rest > *").concat().as_str(), high),
            (files, more, 32.0),
            "at {wide}"
        );
        assert!(room < 1.0, "{room} hang out at {wide}");
    }
    s.press(".made-rest");
    s.run(200.0);
    assert_eq!((s.sees(".made-last").len(), s.sees(".made-rest").len()), (3, 0));
}

#[test]
#[ignore = "pictures to look at"]
fn a_turn_that_was_opened() {
    for many in [3, 12, 40] {
        let mut s = Screen::new();
        s.say(&turn(many, "A second tap is ignored now, so nobody pays twice."));
        rests(&mut s, "A second tap");
        crate::talk::tests::later(&mut s);
        both(&mut s, &format!("a-{many}-closed"));
        s.press(".took");
        s.over_nothing();
        s.run(400.0);
        both(&mut s, &format!("a-{many}-opened"));
        let line = s.all(".told-head")[1];
        press(&mut s, line);
        both(&mut s, &format!("a-{many}-chapter"));
        let wrong = s.all(".told-head.wrong").first().copied();
        if let Some(line) = wrong {
            press(&mut s, line);
            both(&mut s, &format!("a-{many}-failed"));
        }
    }
}

#[test]
#[ignore = "pictures to look at"]
fn what_an_agent_made() {
    for many in [1, 4, 9] {
        let (mut s, work) = shop();
        s.say(&format!("say It is ready. Tea sold best in every month: {}.", named(many)));
        rests(&mut s, "It is ready");
        s.until("the row", |s| !s.all(".made-one").is_empty());
        both(&mut s, &format!("b-{many}"));
        if many == 4 {
            let keeps = s.all(".made-keeps")[1];
            press(&mut s, keeps);
            both(&mut s, "b-4-kept");
            std::fs::remove_file(work.join("chart.svg")).unwrap();
            s.until("gone", |s| s.each(".made-kind").iter().any(|it| it == "Gone"));
            both(&mut s, "b-4-gone");
        }
    }
}

/// What one reads beside what one looks at, in a half and in a whole screen.
#[test]
#[ignore = "pictures to look at"]
fn what_an_agent_wrote() {
    for (name, picked) in [
        ("one", &[1][..]),
        ("four", &[1, 4, 7, 2]),
        ("two-seen", &[0, 6, 1, 4, 7]),
        ("nine", &[0, 1, 2, 3, 4, 5, 6, 7, 8]),
    ] {
        let (mut s, _) = shop();
        s.say(&format!(
            "say It is ready. Tea sold best in every month: {}.",
            picked.iter().map(|n| format!("[{0}](<{0}>)", MADE[*n].0)).collect::<Vec<_>>().join(", ")
        ));
        rests(&mut s, "It is ready");
        // With more than two pictures the names are behind the count, too.
        s.until("the names", |s| !s.all(".made-one").is_empty());
        for wide in [900.0, 1500.0] {
            s.window.ui.set_viewport(wide, 700.0, 2.0);
            s.run(500.0);
            std::thread::sleep(std::time::Duration::from_millis(300));
            s.still(&format!("{name}-{wide}"));
        }
        if name == "four" {
            let first = s.all(".made-go")[0];
            s.over(first);
            s.run(300.0);
            s.still("four-under-the-pointer");
        }
    }
}

#[test]
#[ignore = "pictures to look at"]
fn who_helps() {
    for many in [1, 3, 8, 40] {
        let mut s = Screen::new();
        s.say(&format!(
            "say I put {many} on it.\n{}help h1 done Two are wrong.\nhelp h2 fail The till is shut.\nwait",
            helpers(many)
        ));
        s.watch();
        s.until("they help", |s| s.says(".answer").contains("on it"));
        s.run(1500.0);
        unwatched(&mut s);
        both(&mut s, &format!("c-{many}-small"));
        s.watch();
        s.over_nothing();
        s.run(400.0);
        both(&mut s, &format!("c-{many}-open"));
        if many == 3 {
            s.goes_to(s.all(".crew-list .helper")[0]);
            s.until("its page", |s| s.all(".talk").len() == 2);
            s.over_nothing();
            both(&mut s, "c-page");
        }
    }
}

#[test]
#[ignore = "pictures to look at"]
fn what_runs_at_the_side() {
    let mut s = Screen::new();
    s.say("say The shop runs at [localhost:5173](http://127.0.0.1:5173/).");
    rests(&mut s, "The shop runs");
    let of = thing(&s);
    runs(&mut s, of, 5);
    s.press(".side-turns");
    s.over_nothing();
    both(&mut s, "d-new");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.press("#new-terminal");
    s.run(600.0);
    both(&mut s, "d-terminal");
}

/// Everything that lane by lane was only looked at alone.
#[test]
#[ignore = "pictures to look at"]
fn all_of_it_at_once() {
    let (mut s, _) = shop();
    s.say(&turn(5, &format!("A second tap is ignored now. Here is all of it: {}.", named(4))));
    rests(&mut s, "A second tap");
    s.until("the row", |s| !s.all(".made-one").is_empty());
    let of = thing(&s);
    runs(&mut s, of, 5);
    crate::talk::tests::later(&mut s);
    s.press(".took");
    s.run(400.0);
    let keeps = s.all(".made-keeps")[1];
    press(&mut s, keeps);
    both(&mut s, "e-0-rests");
    s.say(&format!("full 62\nplan Look at the till, Check the prices, Write to the customers, Run it\nsay I put three on it and go on with the rounding.\n{}read pay.ts\nrun npm run build\nwait", helpers(3)));
    s.watch();
    s.until("they help", |s| s.all(".helps").len() == 3);
    s.run(1500.0);
    runs(&mut s, of, 5);
    s.over_nothing();
    both(&mut s, "e-1-works-open");
    unwatched(&mut s);
    both(&mut s, "e-2-works-small");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.press(".side-turns");
    s.over_nothing();
    both(&mut s, "e-3-side");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.watch();
    both(&mut s, "e-4-side-open");
}

#[test]
#[ignore = "pictures to look at"]
fn settled_slim_and_alone() {
    let mut s = Screen::new();
    for name in ["Count the cups", "Write the letter", "Look at the till", "Round the prices"] {
        s.press("#new-tab");
        s.say(&format!("say {name}"));
        s.until("it rests", |s| s.says(".pane.on .answer").contains(name) && s.window.nova.desk.running().is_empty());
    }
    s.run(400.0);
    s.key(Key::Char('e'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(400.0);
    both(&mut s, "f-settled");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.window.nova.act(|d| d.make_slim(true));
    both(&mut s, "f-slim");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.key(Key::Enter, Modifiers { primary: true, shift: true, ..Modifiers::default() });
    s.run(400.0);
    both(&mut s, "f-alone");
}

/// How a talk stands: its rows, those in sight, where it is scrolled to and how far it goes, and where its first and last
/// row lie.
fn stands_now(s: &mut Screen) -> String {
    let at = s.one(".talk-scroll");
    let ([_, top, _, tall], rows) = (s.rect(at), s.all(".talk-row"));
    let all: Vec<_> = rows.iter().map(|it| s.rect(*it)).map(|[_, y, _, h]| [y - top, h]).collect();
    let seen = all.iter().filter(|[y, h]| *h > 0.0 && *y < tall && y + h > 0.0).count();
    format!(
        "{} rows, {seen} in sight, at {} of {}, view {tall}, first {:?} last {:?}, took {}, told {}",
        rows.len(),
        s.window.ui.node(at).scroll.y,
        s.window.ui.max_scroll(at).y,
        all.first(),
        all.last(),
        s.all(".took").len(),
        s.all(".told-head").len()
    )
}

/// A look: what a long turn leaves on the screen once it is folded.
#[test]
fn look_blank_talk() {
    let mut blank = 0;
    for n in 0..12 {
        let (mut s, _) = shop();
        if n >= 4 {
            s.window.ui.set_viewport(700.0 + 90.0 * n as f32, 500.0 + 40.0 * n as f32, 1.0);
        }
        eprintln!("--- {n}: less motion {}", s.window.ui.reduced_motion);
        s.say(&turn([5, 12][n % 2], &format!("A second tap is ignored now: {}.", named(4))));
        s.until("it rests", |s| {
            s.all(".answer").last().is_some_and(|it| s.window.ui.text_content(*it).contains("A second tap"))
                && s.window.nova.desk.running().is_empty()
        });
        eprintln!("it rests: {}", stands_now(&mut s));
        let it = thing(&s);
        s.window.nova.act(|d| d.stand(it, u64::MAX));
        for ms in [16.0, 16.0, 16.0, 50.0, 100.0, 300.0, 1000.0, 3000.0] {
            s.run(ms);
            eprintln!("{ms} on: {}", stands_now(&mut s));
        }
        blank += usize::from(stands_now(&mut s).contains(" 0 in sight"));
        if let Some(took) = s.all(".took").pop() {
            press(&mut s, took);
            for ms in [16.0, 16.0, 50.0, 300.0, 1000.0] {
                s.run(ms);
                eprintln!("pressed, {ms} on: {}", stands_now(&mut s));
            }
        }
    }
    panic!("look: {blank} blank");
}
