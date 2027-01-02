use nova_link::{Local, Out, Road};
use nova_model::Rights;
use nova_model::door::{Call, PLACE, Reply, VERSION};

use crate::tests::Screen;

/// Another program at the door: it says this, and gives each answer until the line ends.
fn other(folder: &std::path::Path, call: Call) -> std::sync::mpsc::Receiver<Reply> {
    let (tell, hear) = std::sync::mpsc::channel();
    let folder = folder.join(PLACE);
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        runtime.block_on(async move {
            let stream = Local::of(&folder).unwrap().dial().await.expect("the door is open");
            let (mut ear, line, send) = nova_link::open(stream);
            tokio::spawn(send);
            line.send(Out::words(&call).unwrap());
            while let Ok(reply) = ear.next::<Reply>().await {
                if tell.send(reply).is_err() {
                    break;
                }
            }
        });
    });
    hear
}

/// Whatever is further down in the settings comes into sight first.
fn press(s: &mut Screen, what: &str) {
    let node = s.one(what);
    s.window.ui.scroll_into_view(node, stencil_ui::ScrollBlock::Center);
    s.run(300.0);
    s.press(what);
}

fn opens(s: &mut Screen) {
    super::to_setting(&mut s.window.nova, "programs-open");
    s.until("the settings", |s| !s.all("#programs-open").is_empty());
    s.run(400.0);
    press(s, "#programs-open");
    s.until("it is open", |s| s.window.nova.desk.doors().first().is_some_and(|it| it.door.open));
    s.until("how a program asks", |s| !s.all("#programs-how").is_empty());
}

fn takes(s: &mut Screen, from: &std::sync::mpsc::Receiver<Reply>) -> Reply {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        match from.try_recv() {
            Ok(it) => return it,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => panic!("its line ended without a word"),
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        assert!(std::time::Instant::now() < end, "no answer came to the program");
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// One place: open it, say yes to the digits that the program shows, see it, change what it may, take it back.
#[test]
fn a_program_comes_in_is_seen_and_loses_it_all_with_one_press() {
    let mut s = Screen::new();
    opens(&mut s);
    assert!(s.all(".program-one, .program-asks").is_empty());

    let folder = s.folder().to_owned();
    press(&mut s, "#programs-how");
    let copied = s.clipboard().unwrap_or_default();
    assert!(copied.contains(" ask ") && copied.contains(&folder.display().to_string()), "{copied}");
    let asks = other(&folder, Call::Knock { version: VERSION, name: "My editor".into() });
    let Reply::Asks { code, .. } = takes(&mut s, &asks) else { panic!("it could not ask") };
    s.until("who asks", |s| !s.all(".program-asks").is_empty());
    // It waits for a yes, so it stands there at once, and no line pretends to put it away.
    super::open(&mut s.window.nova, super::List::Appearance);
    s.run(300.0);
    super::open(&mut s.window.nova, super::List::Sessions);
    s.run(600.0);
    assert!(!s.says("#settings-more").contains("other programs"), "{}", s.says(".settings-page"));
    let says = s.says(".program-asks");
    assert!(says.contains("My editor") && says.contains(&code), "{says}");
    assert!(
        says.contains("Its sessions can't use your Inbox or connected services."),
        "who says yes does not read what it gets: {says}"
    );
    press(&mut s, ".program-asks .program-yes");
    let Reply::Key { key, .. } = takes(&mut s, &asks) else { panic!("no key came") };
    s.until("it is in", |s| s.all(".program-one").len() == 1 && s.all(".program-asks").is_empty());
    assert!(!s.text().contains(&key), "nobody sees the key");
    assert!(s.says(".program-one").contains("Ask before commands"), "without more it asks first");

    let works = other(&folder, Call::Enter { version: VERSION, key });
    assert!(matches!(takes(&mut s, &works), Reply::In { .. }));
    s.until("it is here", |s| s.says(".program-one").contains("Connected now"));
    press(&mut s, ".program-may");
    s.until("what it may", |s| !s.all(".pop:not(.closing) .mi").is_empty());
    s.run(300.0);
    // Behind its name stands what it means.
    let auto = s.all(".pop:not(.closing) .mi").into_iter().find(|it| s.window.ui.text_content(*it).starts_with("Auto"));
    s.press_with(auto.expect("Auto is offered"), stencil_ui::PointerButton::Primary);
    let may = |s: &Screen| s.window.nova.desk.doors()[0].door.programs[0].may;
    s.until("it may more", |s| may(s) == Rights::Auto);
    s.run(300.0);

    press(&mut s, ".program-end");
    assert!(matches!(takes(&mut s, &works), Reply::Bye(_)), "its line ends at once");
    s.until("it is gone", |s| s.all(".program-one").is_empty());
}

/// A name with everything in it that could look like Nova's own words, in a narrow window.
#[test]
fn no_is_no_and_the_words_fit_in_a_narrow_window() {
    let mut s = Screen::new();
    opens(&mut s);
    let high = s.window.ui.viewport.h;
    s.window.ui.set_viewport(420.0, high, 1.0);
    let name = "A program with a name that is far too long for one line of a small window";
    let asks = other(s.folder(), Call::Knock { version: VERSION, name: name.into() });
    assert!(matches!(takes(&mut s, &asks), Reply::Asks { .. }));
    s.until("who asks", |s| !s.all(".program-asks").is_empty());
    s.run(300.0);
    for what in ["#programs-how", ".program-asks", ".program-yes", ".program-no"] {
        let node = s.one(what);
        let [x, _, w, _] = s.rect(node);
        assert!(x >= 0.0 && x + w <= 420.0, "{what} reaches {}", x + w);
    }
    press(&mut s, ".program-no");
    assert!(matches!(takes(&mut s, &asks), Reply::Bye(_)));
    s.until("nobody asks", |s| s.all(".program-asks").is_empty());
}
