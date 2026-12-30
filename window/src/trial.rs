//! A trial, not to stay.
use crate::tests::Screen;
use nova_desk::View;
use stencil_ui::{InputEvent, Key, Modifiers};

fn heap() -> f64 {
    // SAFETY: it only counts.
    let it = unsafe { libc::mallinfo2() };
    (it.uordblks + it.hblkhd) as f64 / 1e6
}

#[test]
#[ignore = "started by the trial"]
fn an_engine_by_itself() {
    if let Some(folder) = std::env::var_os("TRIAL_ENGINE") {
        let tools = ["--exact", "--ignored", "tests::the_tools_of_an_agent"].map(|word| format!("--first={word}"));
        let _ = nova_host::program([folder.into_string().unwrap(), "--pretend".into()].into_iter().chain(tools));
    }
}

#[test]
#[ignore = "a trial"]
fn trial_of_a_day() {
    let data = tempfile::tempdir().unwrap();
    let me = std::env::current_exe().unwrap();
    let mut engine = std::process::Command::new(me)
        .args(["--exact", "--ignored", "trial::an_engine_by_itself"])
        .env("TRIAL_ENGINE", data.path())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let draws = std::env::var_os("TRIAL_DRAWS").is_some();
    let mut s = Screen::on(data);
    let tell = |s: &mut Screen, name: &str| {
        s.run(300.0);
        if draws {
            s.draw();
        }
        let gpu = s.draws.as_ref().map(|it| it.1.memory(0));
        let gpu = gpu.map_or(String::new(), |g| {
            let m = |n: u64| n as f64 / 1e6;
            format!(
                "gpu {:.1}: root {:.1} shown {:.1} hidden {:.1} spare {:.1} glyphs {:.1} images {:.1} free {:.1}",
                m(g.total()),
                m(g.root.total()),
                m(g.shown.total()),
                m(g.hidden.total()),
                m(g.recycler),
                m(g.glyphs),
                m(g.images),
                m(g.free_images)
            )
        });
        let ui = &s.window.ui;
        println!("{name:44} heap {:7.1} MB  nodes {:6}  images {:4}  {gpu}", heap(), ui.nodes.len(), ui.images.len());
    };
    tell(&mut s, "opened");
    let words = |n: usize| {
        let mut all = String::new();
        for k in 0..12 {
            all += &format!(
                "say **Part {n}.{k}** The till was read once, and 20 of 24 were paid back. `cargo test {k}` said so, and see [the shop](https://shop.example/{n}/{k}).\n"
            );
            all += &format!("say - one thing {k}\\n- another thing {n}\\n- and the third\n");
        }
        all
    };
    let many = 12;
    let mut all = vec![];
    for n in 0..many {
        s.press("#new-tab");
        s.does(InputEvent::Text(words(n)));
        s.key(Key::Enter, Modifiers::default());
        s.until("the last words", |s| s.says(".answer").contains(&format!("Part {n}.11")));
        s.until("it rests", |s| s.window.nova.desk.running().is_empty());
        all.push(s.window.nova.desk.front().thing().unwrap());
        if n == 0 {
            tell(&mut s, "one session");
        }
    }
    tell(&mut s, "12 sessions in 12 tabs");
    for round in 0..6 {
        for id in &all {
            s.window.nova.act(|d| d.go(View::Thing(*id)));
            s.run(100.0);
            if draws {
                s.draw();
            }
        }
        tell(&mut s, &format!("each looked at, round {round}"));
    }
    s.jump(700.0);
    tell(&mut s, "eleven minutes later");
    let tabs: Vec<_> = s.window.nova.desk.tabs().iter().map(|it| it.id).collect();
    for id in tabs {
        s.window.nova.act(|d| d.close_tab(id));
        s.run(50.0);
    }
    s.jump(700.0);
    tell(&mut s, "all closed, eleven minutes later");
    let _ = engine.kill();
    let _ = engine.wait();
}
