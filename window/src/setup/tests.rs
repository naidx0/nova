//! What a person reads and presses. That there is only one window, and that links reach it, is in
//! `scripts/one_window.py`; that a packed program comes and goes, in `tools/pack_walks.py`.

use nova_setup::{No, Only, Version};

use super::one::One;
use super::{Line, Look, Said, engine::Runs, links};
use crate::tests::Screen;
use stencil_ui::{InputEvent, Key};

#[test]
fn the_bottom_line_says_that_a_new_one_is_ready_and_nothing_of_one_that_was_not_taken() {
    let mut s = Screen::new();
    assert!(s.all(".foot-news").is_empty(), "nothing to say is not said");
    s.window.nova.my::<Said>().line = Line::Ready(Version(0, 3, 0));
    s.run(48.0);
    assert_eq!(s.says(".foot-news"), "Nova 0.3 is readyUpdate");
    // The bars of Usage stand beside the gear since 23 December, and it comes after them.
    let (bars, ready) = (s.one("#usage"), s.one(".foot-news"));
    let (bars, ready) = (s.rect(bars), s.rect(ready));
    assert!(
        ready[0] >= bars[0] + bars[2] && ready[0] < bars[0] + bars[2] + 12.0,
        "beside the bars: {bars:?} {ready:?}"
    );
    // Max on 29 December: nobody can do anything about a list that was not right, so it is no news until it was so for a day.
    let refused = |long| Line::Refused { why: No::Signature.to_string(), long };
    crate::setup::place::tests::here_for_a_test(&s);
    s.window.nova.my::<Said>().line = refused(false);
    s.run(48.0);
    assert!(s.all(".foot-news").is_empty(), "{}", s.says(".foot-news"));
    s.window.nova.my::<Said>().line = refused(true);
    s.run(48.0);
    assert_eq!(s.says(".foot-news"), "Update failedCheck");
}

/// The two draw from one place, so a change that comes while the settings are open is in both at once, and whole.
#[test]
fn the_settings_and_the_bottom_line_change_in_the_same_picture_and_nothing_is_cut_off() {
    let mut s = Screen::new();
    crate::setup::place::tests::here_for_a_test(&s);
    s.window.ui.set_viewport(1100.0, 800.0, 2.0);
    s.sheet("computers");
    s.until("the settings", |s| !s.all("#newer").is_empty());
    let v = Version(0, 0, 9);
    let runs = Runs { threads: 12, programs: vec!["node".into(), "top".into()] };
    let cases: [(&str, &str, &dyn Fn(&mut Said)); 7] = [
        ("Nova 0.0.9 is ready", "Nova 0.0.9 is ready", &|it| it.line = Line::Ready(v)),
        (
            "is waiting for 12 sessions and 2 programs",
            "The update finishes when 12 sessions and 2 programs are done",
            &|it| it.engine = Some(runs.clone()),
        ),
        ("Updated to 0.0.9", "is the latest version", &|it| it.new = Some(v)),
        ("Not enough disk space for the update", "Not enough disk space for the update", &|it| {
            it.line = Line::Full("full".into())
        }),
        ("Update failed", "Couldn't check for updates. Nova tries again automatically", &|it| {
            it.line = Line::Refused { why: "why".into(), long: true }
        }),
        ("0.0.9 didn't start", "0.0.9 didn't start", &|it| it.back = Some((v, false))),
        ("", "Downloading 0.0.9, 40%", &|it| it.look = Look::Comes(v, 40)),
    ];
    for (foot, set, makes) in cases {
        *s.window.nova.my::<Said>() =
            Said { shown: true, listed: true, look: Look::Looked(crate::nova::now()), ..Said::default() };
        makes(s.window.nova.my::<Said>());
        s.run(16.0);
        assert!(
            s.says(".update-stands[role=status]").contains(set),
            "{set}: {}",
            s.says(".update-stands[role=status]")
        );
        assert_eq!(s.all(".foot-news").is_empty(), foot.is_empty(), "{set}");
        if foot.is_empty() {
            continue;
        }
        assert!(s.says(".foot-refused").contains(foot), "{}", s.says(".foot-refused"));
        s.run(400.0);
        let wide = |s: &mut Screen| s.rect(s.one(".foot-refused"))[2];
        let narrow = wide(&mut s);
        s.window.ui.set_viewport(2400.0, 800.0, 2.0);
        s.run(400.0);
        let whole = wide(&mut s);
        assert!((whole - narrow).abs() < 0.5, "{foot} is cut off at 1100: {narrow} of {whole}");
        s.window.ui.set_viewport(1100.0, 800.0, 2.0);
        s.run(400.0);
    }
}

#[test]
fn that_a_new_one_did_not_open_goes_from_the_bottom_line_at_a_press_and_stays_in_the_settings() {
    let mut s = Screen::new();
    crate::setup::place::tests::here_for_a_test(&s);
    let said = s.window.nova.my::<Said>();
    (said.back, said.look) = (Some((Version(0, 0, 9), false)), Look::Looked(crate::nova::now()));
    s.run(48.0);
    let words = format!("0.0.9 didn't start, so {} is back", super::place::built());
    assert_eq!(s.says(".foot-news"), format!("{words}OK"));
    s.press("#news-does");
    s.run(48.0);
    assert!(s.all(".foot-news").is_empty(), "{}", s.says(".foot-news"));
    s.sheet("computers");
    s.until("the settings", |s| !s.all("#newer-tells").is_empty());
    assert!(s.text().contains(&words));
}

/// Everybody looks for it under the program's own name.
#[test]
fn the_menu_of_the_mac_says_what_a_press_on_it_finds_and_leads_to_the_row() {
    let label = |ready| super::bar(ready).action(super::MENU).unwrap().label.clone();
    assert_eq!(label(None), "Check for Updates…");
    assert_eq!(label(Some(Version(0, 0, 9))), "Update to 0.0.9…");
    let (own, all) = (super::bar(None), stencil_platform::Menu::standard());
    assert_eq!(own.items[1..], all.items[1..], "the other menus stay as every program has them");

    let mut s = Screen::new();
    crate::setup::place::tests::here_for_a_test(&s);
    s.window.nova.my::<Said>().line = Line::Ready(Version(0, 0, 9));
    super::asked(&mut s.window.nova);
    let on = |s: &Screen| {
        let focused = s.window.ui.focused()?;
        s.window.ui.attr(focused, "id")?.text().map(|it| it.into_owned())
    };
    s.until("the button", |s| on(s).as_deref() == Some("newer-opens"));
    s.run(500.0);
    let (page, it) = (s.rect(s.one(".set-page")), s.rect(s.one("#newer-opens")));
    assert!(it[1] >= page[1] && it[1] + it[3] <= page[1] + page[3], "it is in sight: {it:?} in {page:?}");
    // Nothing to press while it is on its way: the switch beside it is as near as one comes.
    s.key(stencil_ui::Key::Escape, Default::default());
    let said = s.window.nova.my::<Said>();
    (said.line, said.look) = (Line::Nothing, Look::Comes(Version(0, 0, 9), 40));
    super::asked(&mut s.window.nova);
    s.until("the switch", |s| on(s).as_deref() == Some("newer"));
    // Nor does whoever asked for a look stand on what stops the sessions.
    s.key(stencil_ui::Key::Escape, Default::default());
    let said = s.window.nova.my::<Said>();
    (said.look, said.engine) = (Look::Not, Some(Runs { threads: 1, programs: vec![] }));
    super::asked(&mut s.window.nova);
    s.until("the settings", |s| !s.all("#update-now").is_empty());
    s.run(500.0);
    assert_eq!(on(&s).as_deref(), Some("newer"));
}

/// A button that does nothing hurts more than none.
#[test]
fn no_button_about_updates_is_ever_dead() {
    let mut s = Screen::new();
    crate::setup::place::tests::here_for_a_test(&s);
    s.sheet("computers");
    s.until("the settings", |s| !s.all("#newer").is_empty());
    // They come up from below, and what moves with them did not jump.
    s.run(600.0);
    let (mut news, height) = (None, s.rect(s.one(".foot"))[3]);
    for (name, makes) in states() {
        makes(&mut s);
        s.run(48.0);
        if ["newest", "not-checked", "checking", "getting"].contains(&name) {
            let [at, y] = [s.rect(s.one(&format!("#{}", super::NEWS)))[0], s.rect(s.one("#newer"))[1]];
            let (x, top) = *news.get_or_insert((at, y));
            assert!((at - x).abs() < 0.5, "{name}: what is beside the button jumps to {at}");
            assert!((y - top).abs() < 0.5, "{name}: what is under it jumps to {y}");
        }
        assert!(s.all(".update-does[disabled], .foot-news button[disabled]").is_empty(), "{name}");
        let filled = s.each(".update-does.main");
        assert_eq!(filled, if name == "ready" { vec!["Update"] } else { vec![] }, "{name}");
        // Below as well one sees what can be pressed: the one that brings the new version most of all.
        assert_eq!(s.each(".foot-news .act.main"), filled, "{name}");
        let words = s.each(".foot-news .act.bare");
        assert_eq!(words, if name == "new" { vec!["What's new"] } else { vec![] }, "{name}");
        assert_eq!(s.rect(s.one(".foot"))[3], height, "{name}: the line keeps its height");
        for it in s.all(".foot-news .act") {
            let ([_, y, _, h], [_, top, _, all]) = (s.rect(it), s.rect(s.one(".foot")));
            assert!(y >= top && y + h <= top + all, "{name}: the button is whole");
        }
    }
    // Something else is said at the bottom while one comes, and then it was read.
    for (new, back) in [(Some(Version(0, 0, 8)), None), (None, Some((Version(0, 0, 9), false)))] {
        let look = Look::Comes(Version(0, 0, 10), 40);
        *s.window.nova.my::<Said>() = Said { shown: true, listed: true, look, new, back, ..Said::default() };
        s.run(48.0);
        assert!(!s.all(".foot-news").is_empty());
        let at = s.rect(s.one(&format!("#{}", super::NEWS)))[0];
        assert_eq!(Some(at), news.map(|it| it.0), "what is beside the button keeps its place");
    }
}

type Makes = fn(&mut Screen);

/// All that can be known about versions, each as it is told to the window.
fn states() -> Vec<(&'static str, Makes)> {
    fn is(s: &mut Screen, makes: impl FnOnce(&mut Said)) {
        let said = s.window.nova.my::<Said>();
        *said = Said { shown: true, listed: true, look: Look::Looked(crate::nova::now()), ..Said::default() };
        makes(said);
    }
    const V: Version = Version(0, 0, 9);
    vec![
        ("newest", |s| is(s, |_| ())),
        ("not-checked", |s| is(s, |it| it.look = Look::Not)),
        ("checking", |s| is(s, |it| it.look = Look::Looks)),
        ("getting", |s| is(s, |it| it.look = Look::Comes(V, 40))),
        ("ready", |s| is(s, |it| it.line = Line::Ready(V))),
        ("waits", |s| is(s, |it| it.engine = Some(Runs { threads: 2, programs: vec![] }))),
        ("new", |s| is(s, |it| it.new = Some(V))),
        ("away", |s| is(s, |it| it.look = Look::Away)),
        ("refused", |s| is(s, |it| it.line = Line::Refused { why: No::Signature.to_string(), long: false })),
        ("refused-a-day", |s| is(s, |it| it.line = Line::Refused { why: No::Signature.to_string(), long: true })),
        ("full", |s| is(s, |it| it.line = Line::Full(No::Full.to_string()))),
        ("did-not-open", |s| is(s, |it| it.back = Some((V, false)))),
    ]
}

/// `NOVA_PICTURES=<folder>`: every state, with the settings and the bottom line in sight.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_settings_and_the_bottom_line() {
    let mut s = Screen::new();
    crate::setup::place::tests::here_for_a_test(&s);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.sheet("computers");
    s.until("the settings", |s| !s.all("#newer").is_empty());
    for (at, (name, makes)) in states().into_iter().enumerate() {
        makes(&mut s);
        s.run(100.0);
        s.window.ui.scroll_into_view(s.one("#newer"), stencil_ui::ScrollBlock::Center);
        s.run(600.0);
        s.still(&format!("update-{:02}-{name}", at + 1));
    }
}

#[test]
fn what_an_update_waits_for_is_said_once_by_name_and_then_only_in_the_settings() {
    let runs =
        |threads, programs: &[&str]| Runs { threads, programs: programs.iter().map(|it| (*it).into()).collect() };
    let words = |it: Runs, sessions: &[&str]| it.words(sessions.iter().map(|it| (*it).into()).collect());
    assert_eq!(words(runs(1, &[]), &["Fix the login"]), "The update is waiting for Fix the login");
    assert_eq!(words(runs(1, &["node"]), &["Fix the login"]), "The update is waiting for Fix the login and node");
    assert_eq!(words(runs(2, &["node", "top"]), &["One", "Two"]), "The update is waiting for One, Two and 2 more");
    assert_eq!(words(runs(2, &[]), &["One"]), "The update is waiting for 2 sessions", "one works that has no row");

    let mut s = Screen::new();
    super::waits(&mut s.window.nova, Some(runs(0, &["node"])));
    s.run(48.0);
    assert_eq!(s.says(".foot-news"), format!("{} is waiting for 1 programUpdate now", super::place::built()));
    let (words, says) = (s.one("#engine-changes"), s.one("#foot-says"));
    let (words, says) = (s.rect(words), s.rect(says));
    assert!(words[0] + words[2] <= says[0], "it stands on nothing: {words:?} {says:?}");
    s.window.nova.my::<Said>().told = true;
    super::waits(&mut s.window.nova, None);
    super::waits(&mut s.window.nova, Some(runs(0, &["top"])));
    s.run(48.0);
    assert!(s.all(".foot-news").is_empty(), "it was said");
    s.sheet("computers");
    s.until("the way to it", |s| s.says("#update-now") == "Update now");
    assert!(s.text().contains("The update finishes when 1 program is done"));
    // On a Mac each thing that Nova may do there says how it stands, too.
    let about = s.one(".update-stands[role=status]");
    let names = s.window.ui.attr(about, "title").and_then(|it| it.text());
    assert_eq!(
        names.as_deref(),
        Some("The update is waiting for top. Updating now stops that."),
        "the names are under the pointer"
    );
    s.press("#update-now");
    s.until("one press is enough", |s| s.all("#update-now").is_empty());
}

/// The person has a terminal open for days, and nothing runs in it. Then something does.
#[test]
#[cfg(unix)]
fn a_shell_in_which_nothing_runs_does_not_hold_up_an_update_and_a_program_in_it_does() {
    for runs in [false, true] {
        let mut s = Screen::new();
        crate::terminal::tests::shell(&mut s);
        if runs {
            s.types("sleep 300");
            s.key(stencil_ui::Key::Enter, Default::default());
            s.until("the program", |_| {
                nova_terminal::pty::shells(std::process::id()).unwrap().iter().any(|it| it.runs.is_some())
            });
        }
        let newer = s.folder().join("newer");
        std::fs::write(&newer, "another program").unwrap();
        super::change_engine(&s.window.nova, newer);
        if runs {
            s.until("that it waits", |s| s.says(".foot-news").contains(" is waiting for 1 program"));
            assert!(!nobody(s.folder()));
            s.press("#engine-changes");
        }
        s.until("the old engine to go", |s| nobody(s.folder()) && s.all(".foot-news").is_empty());
    }
}

/// `NOVA_OLDER=<nova-host of an older version, with its feature pretend> cargo test -- --ignored --exact setup::tests::from_an_older_engine`
#[test]
#[cfg(unix)]
#[ignore = "wants the engine of an older version"]
fn from_an_older_engine() {
    use crate::terminal::tests::{screen, shell};
    let data = std::rc::Rc::new(tempfile::tempdir().unwrap());
    let place = tempfile::tempdir().unwrap();
    let place = place.path().canonicalize().unwrap();
    let mut old = std::process::Command::new(std::env::var("NOVA_OLDER").unwrap())
        .arg(data.path())
        .arg("--pretend")
        .spawn()
        .unwrap();
    let mut s = Screen::on(data.clone());
    let it = shell(&mut s);
    s.types(&format!("cd '{}'; echo was $((40 + 2))", place.display()));
    s.key(stencil_ui::Key::Enter, Default::default());
    s.until("its words", |s| screen(s, it).contains("\nwas 42"));
    // It keeps a screen every five seconds at the most.
    std::thread::sleep(std::time::Duration::from_secs(6));
    let began = std::time::Instant::now();
    super::change_engine(&s.window.nova, std::env::current_exe().unwrap());
    // This engine cannot recheck idle shells. Only a person can tell it to finish with one still open.
    s.until("the choice", |s| s.says(".foot-news").contains(" is waiting for 1 program"));
    assert!(!nobody(s.folder()));
    s.press("#engine-changes");
    s.until("the old engine to go", |s| nobody(s.folder()) && s.all(".foot-news").is_empty());
    assert!(old.wait().unwrap().success());
    println!("it went after {:?}", began.elapsed());
    crate::tests::engine(&data);
    let prompts = |s: &Screen| screen(s, it).matches('$').count();
    let before = prompts(&s);
    s.until("a new shell under its words", |s| prompts(s) > before);
    s.window.nova.focus_box();
    s.run(500.0);
    s.types("pwd; echo new $((1 + 1))");
    s.key(stencil_ui::Key::Enter, Default::default());
    s.until("it answers", |s| screen(s, it).contains("\nnew 2"));
    let words = screen(&s, it);
    println!("{words}");
    assert!(words.contains("\nwas 42") && words.contains(&format!("\n{}\n", place.display())), "{words}");
}

#[test]
fn a_link_from_outside_shows_what_it_names_and_waits_for_the_list() {
    let mut s = Screen::new();
    s.say("say One is here");
    s.until("the first answer", |s| s.says(".talk").contains("One is here"));
    let one = s.window.nova.here().unwrap();
    s.press("#new-tab");
    assert_ne!(s.window.nova.here(), Some(one));
    let id = one.0.simple().to_string();
    let link = [format!("nova://{}/", &id[id.len() - 6..])];
    links(&mut s.window.nova, &link);
    s.until("the first session", |s| s.window.nova.here() == Some(one));
    links(&mut s.window.nova, &["nova://000000".into()]);
    s.until("that it is gone", |s| s.window.nova.note() == Some("No longer available"));
    assert_eq!(s.window.nova.here(), Some(one));

    // One that starts the window is there before anything else is.
    s.press("#new-tab");
    let mut s = s.again_with(|window| links(&mut window.nova, &link));
    s.until("the first session again", |s| s.window.nova.here() == Some(one));
}

/// The window knows its sessions from the last time before the engine has said what there is.
#[test]
fn a_link_that_is_typed_in_goes_to_a_known_session_before_the_engine_answers() {
    let mut s = Screen::new();
    s.say("say One is here");
    s.until("the first answer", |s| s.says(".talk").contains("One is here"));
    let one = s.window.nova.here().unwrap();
    s.press("#new-tab");
    let new = s.window.nova.here();
    // The engine of this test did answer and says more at any time. No picture lies between these, so it is not heard there.
    let early = |s: &mut Screen| {
        let enter = InputEvent::KeyDown {
            key: Key::Enter,
            mods: Default::default(),
            repeat: false,
            physical: Default::default(),
        };
        s.window.nova.my::<Said>().listed = false;
        s.takes(enter);
        assert!(!s.window.nova.see::<Said>().listed, "the engine answered meanwhile");
        (s.window.nova.here(), s.window.nova.note().map(str::to_owned))
    };
    s.types("nova://abcdef");
    s.for_an_agent();
    assert_eq!(early(&mut s), (new, Some(super::NOT_YET.to_owned())));
    s.run(300.0);
    let field = s.one(&format!("#{}", crate::nova::box_id(new.unwrap())));
    assert_eq!(s.window.ui.input_value(field), "nova://abcdef", "it stays, for one more press");
    s.instead(&format!("nova://{}", nova_model::tools::short(one.0)));
    assert_eq!(early(&mut s).0, Some(one));
    s.run(300.0);
    assert_eq!(s.window.nova.here(), Some(one));
    // Nothing is left that jumps somewhere later on.
    s.press("#new-tab");
    let new = s.window.nova.here();
    s.window.nova.my::<Said>().listed = false;
    super::listed(&mut s.window.nova);
    s.run(300.0);
    assert_eq!(s.window.nova.here(), new);
}

/// So it is with a newer program that lies in a folder of its own and was only opened there.
#[test]
fn a_newer_program_waits_for_the_turn_of_the_old_engine_and_then_that_one_goes() {
    let mut s = Screen::new();
    s.asks_first();
    s.say("say So far\nask touch a.txt\nsay The end");
    s.until("the question", |s| !s.all(".asks").is_empty());
    let newer = s.folder().join("newer");
    std::fs::write(&newer, "another program").unwrap();
    super::change_engine(&s.window.nova, newer);
    s.until("that it waits", |s| s.says(".foot-news").contains(" is waiting for 1 session"));
    assert!(!s.says(".answer").contains("The end"), "it is said while the turn runs");
    s.press(".talk .pill.main");
    s.until("the end of the turn", |s| s.says(".answer").contains("The end"));
    s.until("the old engine to go", |s| s.all(".foot-news").is_empty() && nobody(s.folder()));
}

fn nobody(folder: &std::path::Path) -> bool {
    use nova_link::Road;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async { nova_link::Local::of(folder).unwrap().dial().await.is_err() })
}

/// What a program holds is one thing for all tests in it.
static HOLDS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn file(folder: &std::path::Path, name: &str) -> std::fs::File {
    std::fs::File::options().write(true).create(true).truncate(false).open(folder.join(name)).unwrap()
}

/// Somebody closes Nova and opens it again while the old window still keeps things and answers nobody. Then once more.
#[test]
fn who_opens_while_the_old_one_goes_is_the_one_from_then_on() {
    let _alone = HOLDS.lock().unwrap_or_else(|e| e.into_inner());
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str| file(folder.path(), name);
    let old = ["window.lock", "hears.lock"].map(file);
    old.iter().for_each(|it| it.lock().unwrap());
    let new = One::of(folder.path(), &[]);
    assert!(new.claim(), "nobody answers, so it opens");
    new.hears();
    drop(old);
    let taken = |name: &str| file(name).try_lock().is_err();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !(taken("window.lock") && taken("hears.lock")) {
        assert!(std::time::Instant::now() < until, "a third one finds the place free and opens beside it");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    super::closes();
    assert!(!taken("hears.lock") && taken("window.lock"), "while it closes it is told nothing, and nobody opens yet");
    super::leaves();
    assert!(!taken("window.lock"));
}

/// A window is gone, but its program needs seconds to end, and until then the kit keeps the name for it.
#[test]
fn the_next_one_can_be_told_something_before_the_old_program_has_ended() {
    let _alone = HOLDS.lock().unwrap_or_else(|e| e.into_inner());
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str| file(folder.path(), name);
    let told = || std::fs::read_to_string(folder.path().join("hears")).unwrap_or_default();
    for name in ["0", "1"] {
        let one = One::of(folder.path(), &[]);
        assert!(one.claim());
        one.hears();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while file("hears.lock").try_lock_shared().is_ok() {
            assert!(std::time::Instant::now() < until, "nobody can tell it anything");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(told(), format!("{name} {}", std::process::id()));
        super::closes();
        super::leaves();
    }
}

/// Two wait for the place, and both look whether somebody can be told something.
#[test]
fn who_waits_does_not_take_another_one_that_waits_for_the_window() {
    let _alone = HOLDS.lock().unwrap_or_else(|e| e.into_inner());
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str| file(folder.path(), name);
    let (goes, looks) = (file("window.lock"), file("hears.lock"));
    goes.lock().unwrap();
    looks.lock_shared().unwrap();
    std::thread::scope(|all| {
        let one = all.spawn(|| One::of(folder.path(), &[]).claim());
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!one.is_finished(), "it waits until the window that goes has kept everything");
        drop(goes);
        assert!(one.join().unwrap());
    });
    assert!(file("window.lock").try_lock().is_err(), "and has the place then");
    super::leaves();
}

#[test]
fn who_makes_room_can_be_followed_at_once() {
    let _alone = HOLDS.lock().unwrap_or_else(|e| e.into_inner());
    let folder = tempfile::tempdir().unwrap();
    let (old, new) = (One::of(folder.path(), &[]), One::of(folder.path(), &[]));
    assert!(old.claim());
    old.release();
    assert!(new.claim(), "the next one is it");
    new.release();
}

#[test]
#[ignore = "pictures to look at"]
fn pictures() {
    let mut s = Screen::new();
    s.until("the computer was looked at", |s| !s.all("#says-memory").is_empty());
    let runs = Some(Runs { threads: 2, programs: vec!["node".into()] });
    let ready = || Line::Ready(Version(0, 3, 0));
    let refused = || Line::Refused { why: No::Signature.to_string(), long: true };
    for (name, line, engine) in
        [("ready", ready(), None), ("both", ready(), runs.clone()), ("refused", refused(), None)]
    {
        (s.window.nova.my::<Said>().line, s.window.nova.my::<Said>().engine) = (line, engine);
        s.shots(&format!("setup-{name}"), &[(600.0, 500.0), (1440.0, 500.0)], 400.0);
    }
}
