//! What a person reads and presses. That there is only one window, and that links reach it, is in
//! `scripts/one_window.py`; that a packed program comes and goes, in `tools/pack_walks.py`.

use nova_setup::{No, Only, Version};

use super::one::One;
use super::{Line, Said, engine::Runs, links};
use crate::tests::Screen;

#[test]
fn the_bottom_line_says_that_a_new_one_is_ready_and_why_another_was_not_taken() {
    let mut s = Screen::new();
    assert!(s.all(".foot-news").is_empty(), "nothing to say is not said");
    s.window.nova.my::<Said>().line = Line::Ready(Version(0, 3, 0));
    s.run(48.0);
    assert_eq!(s.says("#ready"), "Nova 0.3 is ready");
    // The bars of Usage stand beside the gear since 23 December, and it comes after them.
    let (bars, ready) = (s.one("#usage"), s.one("#ready"));
    let (bars, ready) = (s.rect(bars), s.rect(ready));
    assert!(
        ready[0] >= bars[0] + bars[2] && ready[0] < bars[0] + bars[2] + 12.0,
        "beside the bars: {bars:?} {ready:?}"
    );
    s.window.nova.my::<Said>().line = Line::Refused(No::Signature.to_string());
    s.run(48.0);
    assert!(s.says(".foot-news").contains("without Nova's signature"));
    assert!(s.all("#ready").is_empty());
}

#[test]
fn what_an_update_waits_for_is_said_once_by_name_and_then_only_in_the_settings() {
    let runs =
        |threads, programs: &[&str]| Runs { threads, programs: programs.iter().map(|it| (*it).into()).collect() };
    let words = |it: Runs, sessions: &[&str]| it.words(sessions.iter().map(|it| (*it).into()).collect());
    assert_eq!(words(runs(1, &[]), &["Fix the login"]), "The update waits for Fix the login");
    assert_eq!(words(runs(1, &["node"]), &["Fix the login"]), "The update waits for Fix the login and node");
    assert_eq!(words(runs(2, &["node", "top"]), &["One", "Two"]), "The update waits for One, Two and 2 more");
    assert_eq!(words(runs(2, &[]), &["One"]), "The update waits for 2 sessions", "one works that has no row");

    let mut s = Screen::new();
    super::waits(&mut s.window.nova, Some(runs(0, &["node"])));
    s.run(48.0);
    assert_eq!(s.says(".foot-news"), "The update waits for nodeFinish now");
    let (words, says) = (s.one("#engine-changes"), s.one("#foot-says"));
    let (words, says) = (s.rect(words), s.rect(says));
    assert!(words[0] + words[2] <= says[0], "it stands on nothing: {words:?} {says:?}");
    s.window.nova.my::<Said>().told = true;
    super::waits(&mut s.window.nova, None);
    super::waits(&mut s.window.nova, Some(runs(0, &["top"])));
    s.run(48.0);
    assert!(s.all(".foot-news").is_empty(), "it was said");
    s.press("#settings");
    s.until("the way to it", |s| s.says("#update-now") == "Finish now");
    assert!(s.text().contains("The update waits for top"));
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
            s.until("that it waits", |s| s.says(".foot-news").starts_with("The update waits for sleep"));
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
    s.until("the choice", |s| s.says(".foot-news").starts_with("The update waits for a terminal"));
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
    s.until("that it is gone", |s| s.window.nova.note() == Some("What this link names is not here any more."));
    assert_eq!(s.window.nova.here(), Some(one));

    // One that starts the window is there before anything else is.
    s.press("#new-tab");
    let mut s = s.again_with(|window| links(&mut window.nova, &link));
    s.until("the first session again", |s| s.window.nova.here() == Some(one));
}

/// So it is with a newer program that lies in a folder of its own and was only opened there.
#[test]
fn a_newer_program_waits_for_the_turn_of_the_old_engine_and_then_that_one_goes() {
    let mut s = Screen::new();
    s.say("say So far\nask touch a.txt\nsay The end");
    s.until("the question", |s| !s.all(".asks").is_empty());
    let newer = s.folder().join("newer");
    std::fs::write(&newer, "another program").unwrap();
    super::change_engine(&s.window.nova, newer);
    s.until("that it waits", |s| s.says(".foot-news").starts_with("The update waits for "));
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
    let refused = || Line::Refused(No::Signature.to_string());
    for (name, line, engine) in
        [("ready", ready(), None), ("both", ready(), runs.clone()), ("refused", refused(), None)]
    {
        (s.window.nova.my::<Said>().line, s.window.nova.my::<Said>().engine) = (line, engine);
        s.shots(&format!("setup-{name}"), &[(600.0, 500.0), (1440.0, 500.0)], 400.0);
    }
}
