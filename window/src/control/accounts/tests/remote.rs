#![cfg(target_os = "macos")]

//! A real window and two separate engines with only one installed program apiece.
//! The native drivers have to discover the catalog and use the selected home on every run.
use std::{env, fs, os::unix::fs::PermissionsExt, path::Path, process::Command, rc::Rc, sync::Arc};

use nova_desk::Reach;
use nova_host::{Options, Within};
use nova_model::{DoAccount, How};
use stencil_ui::{Key, Modifiers, PointerButton};

use super::Screen;

fn install(at: &Path, installed: &str) {
    let bin = at.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let program = bin.join(installed);
    fs::write(&program, include_str!("../../../../tests/remote_models.py")).unwrap();
    fs::set_permissions(program, fs::Permissions::from_mode(0o700)).unwrap();
}

fn computer(at: &Path, name: &str) -> Within {
    let bin = at.join("bin");
    Within::new(
        Options {
            folder: at.into(),
            name: name.into(),
            limits: Default::default(),
            tools: None,
            outside: vec![],
            keys: None,
            agents: vec![
                Arc::new(nova_agents::Claude::new(bin.join("claude"))),
                Arc::new(nova_agents::Codex { program: bin.join("codex"), home: None }),
            ],
        },
        None,
    )
}

fn received(at: &Path) -> String {
    fs::read_to_string(at.join("bin/received")).unwrap_or_default()
}

fn attach(s: &mut Screen, desktop: &Path) {
    s.window.nova.link("desktop", |hear| crate::engine::Talk::start(nova_link::Local::of(desktop)?, hear));
}

fn which(s: &Screen, road: &str) -> usize {
    s.window.nova.desk.own_computers().into_iter().find(|(_, c)| c.road == Some(road)).unwrap().0
}

#[test]
fn remote_model_the_desktop_answers_after_a_steer_switch_stop_and_restart() {
    // Even the programs' default homes are disposable. Keep the test runner's own environment unchanged.
    if env::var_os("NOVA_TEST_REMOTE_HOME").is_none() {
        let root = tempfile::tempdir_in("/tmp").unwrap();
        let mut run = Command::new(env::current_exe().unwrap());
        run.args(["--exact", std::thread::current().name().unwrap(), "--nocapture"])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("NOVA_TEST_REMOTE_HOME", root.path());
        for key in ["HOME", "CFFIXED_USER_HOME", "TMPDIR"] {
            run.env(key, root.path());
        }
        if let Some(path) = env::var_os("NOVA_PICTURES") {
            run.env("NOVA_PICTURES", path);
        }
        if env::var_os("NOVA_TEST_DUPLICATE").is_some() {
            run.env("NOVA_TEST_DUPLICATE", "1");
        }
        assert!(run.status().unwrap().success());
        assert!(root.path().join("passed").exists());
        return;
    }
    let laptop = Rc::new(tempfile::tempdir().unwrap());
    let desktop = tempfile::tempdir().unwrap();
    let pc = desktop.path();
    install(laptop.path(), "codex");
    install(pc, "claude");
    let mut near = computer(laptop.path(), "Laptop");
    let mut far = computer(pc, "Desktop");
    let mut s = Screen::on(laptop.clone());
    attach(&mut s, pc);
    let h = which(&s, "desktop");
    let installed = |s: &Screen, at, agent: &str| {
        s.window.nova.desk.agents_at(at).is_some_and(|all| {
            all.iter().any(|it| it.name == agent && !it.models.is_empty() && it.signed_in == Some(true))
        })
    };
    s.until("both catalogs", |s| installed(s, 0, "codex") && installed(s, h, "claude"));
    let t = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        d.begin_with(0, "codex");
        assert_eq!(d.pick_of(t).unwrap().model.as_deref(), Some("local"));
        d.choose_computer(t, h);
        assert_eq!(d.pick_of(t).unwrap().model.as_deref(), Some("opus"));
        assert!(d.wrong(t).is_none());
    });
    s.run(240.0);
    s.say("Check the shop");
    s.until("desktop working", |s| s.text().contains("Looking at the shop.") && s.window.nova.desk.paper(t).works);
    s.window.nova.act(|d| {
        d.typed(t, "Start with the cart");
        d.send(t, Some(How::Now));
    });
    s.until("steer answered", |s| s.text().contains("I checked the cart.") && !s.window.nova.desk.paper(t).works);
    assert_eq!(received(pc), "first opus shop\nfirst opus cart steer\n");
    let add = |s: &mut Screen, id: &str| {
        s.window.nova.act(|d| d.do_account(h, DoAccount::New { agent: "claude".into(), account: id.into() }))
    };
    add(&mut s, "2");
    let second = pc.join("accounts/claude-2");
    s.until("a new home", |_| second.is_dir());
    fs::write(second.join("in"), "").unwrap();
    add(&mut s, "2");
    s.until("the desktop offers the third account", |s| {
        s.window.nova.desk.accounts(h, "claude").is_some_and(|a| a.next.id == "3")
    });
    add(&mut s, "3");
    s.until("one signed in and one unavailable", |s| {
        s.window.nova.desk.accounts(h, "claude").is_some_and(|a| {
            a.get("2").and_then(|it| it.signed_in) == Some(true)
                && a.get("3").and_then(|it| it.signed_in) == Some(false)
        })
    });
    s.press("#usage");
    s.until("switch on Desktop", |s| !s.all("[id^=\"plan-more-\"]").is_empty());
    s.press("[id^=\"plan-more-\"]");
    // What signs in, signs out or removes runs at that computer and not here.
    // To ask it again does nothing to a sign-in, and that computer answers.
    // Out of Nova it goes everywhere at once, so that can be said here.
    assert_eq!(s.each("[role=\"menuitem\"]"), ["Check again", "Switch account", "Remove"]);
    s.choose("Switch account");
    let sizes = [(900.0, 700.0), (1440.0, 900.0)];
    s.shots("remote-accounts", &sizes, 400.0);
    assert!(s.all("#account-new").is_empty() && s.all(".account-more").is_empty(), "no remote login commands here");
    assert!(s.says(".accounts-of").contains("Desktop"));
    assert!(s.says("#account-3").contains("not signed in"));
    let row = s.rect(s.one(".account.on"));
    let status = s.rect(s.one(".account.on .account-about"));
    assert!(row[0] + row[2] - status[0] - status[2] >= 9.5, "the plan needs space inside the row");
    s.press("#account-3");
    assert_eq!(super::chosen(&s), ["Account 1"]);
    s.press("#account-2");
    s.until("the desktop account changed", |s| s.window.nova.desk.account_in_use(h, "claude") == Some("Account 2"));
    s.window.nova.act_then_type(|d| d.go(nova_desk::View::Thing(t)));
    s.run(300.0);
    s.press(".model");
    s.until("desktop models", |s| s.each(".model-one").iter().any(|it| it == "Sonnet 5.6"));
    assert!(s.each(".model-one").iter().all(|m| m != "Laptop model"));
    s.shots("remote-models", &sizes, 400.0);
    let row = s.all(".model-one").into_iter().find(|it| s.window.ui.text_content(*it) == "Sonnet 5.6").unwrap();
    s.press_with(row, PointerButton::Primary);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.say("Watch the orders until I say stop");
    s.until("second account works", |s| s.text().contains("Watching the orders.") && s.window.nova.desk.paper(t).works);
    s.window.nova.act(|d| d.stop(t));
    s.until("stopped", |s| !s.window.nova.desk.paper(t).works);
    assert_eq!(received(pc), "first opus shop\nfirst opus cart steer\nclaude-2 sonnet stop\nstopped\n");
    far.end();
    s.until("desktop away", |s| s.window.nova.desk.computer_at("desktop").is_some_and(|c| c.reach == Reach::Away));
    s.window.nova.act(|d| {
        d.typed(t, "Finish the checkout");
        d.send(t, Some(How::Next));
    });
    s.run(500.0);
    assert!(!received(pc).contains("checkout"));
    drop(s);
    near.end();
    // Now even the last local program is gone. The remote thread still has its own choice.
    fs::remove_file(laptop.path().join("bin/codex")).unwrap();
    let _near = computer(laptop.path(), "Laptop");
    let mut s = Screen::on(laptop.clone());
    s.until("queued across restart", |s| s.text().contains("Finish the checkout"));
    assert_eq!(s.window.nova.desk.pick_of(t).unwrap().model.as_deref(), Some("sonnet"));
    let _far = computer(pc, "Desktop");
    attach(&mut s, pc);
    s.until("resumed on Desktop", |s| {
        s.text().contains("I checked the checkout.") && !s.window.nova.desk.paper(t).works
    });
    s.until("no local agent", |s| {
        s.window
            .nova
            .desk
            .agents_at(which(s, nova_desk::HERE))
            .is_some_and(|a| a.len() == 2 && a.iter().all(|it| it.version.is_none()))
    });
    assert_eq!(s.window.nova.desk.account_of(t), Some("Account 2"));
    assert!(s.window.nova.desk.wrong(t).is_none());
    assert!(s.all(".cannot").is_empty());
    s.say("Check the receipt");
    s.until("answered without any local model", |s| {
        s.text().contains("I checked the receipt.") && !s.window.nova.desk.paper(t).works
    });
    assert_eq!(
        received(pc),
        "first opus shop\nfirst opus cart steer\nclaude-2 sonnet stop\nstopped\nclaude-2 sonnet checkout\nclaude-2 sonnet receipt\n"
    );
    assert_eq!(received(laptop.path()), "");
    s.shots("remote-resumed", &sizes, 400.0);
    fs::write(Path::new(&env::var_os("NOVA_TEST_REMOTE_HOME").unwrap()).join("passed"), "").unwrap();
}
