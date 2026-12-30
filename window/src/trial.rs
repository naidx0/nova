//! A trial, not to stay.
use crate::tests::Screen;
use stencil_ui::{InputEvent, Key, Modifiers};

#[cfg(target_os = "linux")]
fn heap() -> f64 {
    unsafe extern "C" {
        fn mallinfo2() -> [usize; 10];
    }
    // SAFETY: it only counts: `hblkhd` is the fifth, `uordblks` the eighth.
    let it = unsafe { mallinfo2() };
    (it[4] + it[7]) as f64 / 1e6
}

#[cfg(not(target_os = "linux"))]
fn heap() -> f64 {
    0.0
}

#[test]
#[ignore = "started by the trial"]
fn an_engine_by_itself() {
    if let Some(folder) = std::env::var_os("TRIAL_ENGINE") {
        let tools = ["--exact", "--ignored", "tests::the_tools_of_an_agent"].map(|word| format!("--first={word}"));
        let _ = nova_host::program([folder.into_string().unwrap(), "--pretend".into()].into_iter().chain(tools));
    }
}

fn opens(data: &std::path::Path) -> std::process::Child {
    let mut engine = std::process::Command::new(std::env::current_exe().unwrap());
    engine.args(["--exact", "--ignored", "trial::an_engine_by_itself"]).env("TRIAL_ENGINE", data);
    let engine = engine.stdout(std::process::Stdio::null()).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    engine
}

fn tell(s: &mut Screen, name: &str) {
    s.run(300.0);
    let mut gpu = String::new();
    if std::env::var_os("TRIAL_DRAWS").is_some() {
        s.draw();
        let g = s.draws.as_ref().unwrap().1.memory(0);
        let m = |n: u64| n as f64 / 1e6;
        gpu = format!(
            "gpu {:.1}: scratch {:.1} root {:.1} shown {:.1} hidden {:.1} spare {:.1} glyphs {:.1} images {:.1} free {:.1}",
            m(g.total()),
            m(g.scratch.total()),
            m(g.root.total()),
            m(g.shown.total()),
            m(g.hidden.total()),
            m(g.recycler),
            m(g.glyphs),
            m(g.images),
            m(g.free_images)
        );
    }
    let ui = &s.window.ui;
    println!("{name:44} heap {:7.1} MB  nodes {:6}  images {:4}  {gpu}", heap(), ui.nodes.len(), ui.images.len());
}

fn part(kind: &str, n: usize) -> String {
    let f = "```";
    match kind {
        "words" => format!(
            "say **Part {n}** The till was read {n} times, and 20 of 24 were paid back. `cargo test {n}` said so, and see [the shop](https://shop.example/{n}).\\n- one thing {n}\\n- another"
        ),
        "code" => {
            let lang = ["rust", "ts", "python", "go", "css", "html", "sql", "bash", "json", "java"][n % 10];
            format!(
                "say {f}{lang}\\nfn pays_{n}(order: &Order) -> bool {{\\n    let sum = 0x{n:x};\\n    order.all.iter().any(|it| it.sum > sum) // till {n}\\n}}\\n{f}"
            )
        }
        "table" => format!(
            "say | Day | Sum | Who |\\n|---|---|---|\\n{}",
            (0..12).map(|k| format!("| {k}.{n} | {} | Shop {n} |\\n", k * n)).collect::<String>()
        ),
        "diagram" => {
            format!("say {f}mermaid\\nflowchart LR\\nA[Order {n}] --> B[Paid {n}]\\nB --> C[Sent {n}]\\nC --> A\\n{f}")
        }
        "maths" => format!("say $$\\\\sum_{{i=0}}^{{{n}}} x_i^2 = \\\\frac{{{n}}}{{2}}$$"),
        "runs" => {
            format!("ran cargo test {n} => {}", (0..30).map(|k| format!("test till_{n}_{k} ok\\n")).collect::<String>())
        }
        "edits" => format!("edit till-{n}.rs fn a() {{}}\\nfn b() -> u32 {{ {n} }}\\n"),
        _ => unreachable!(),
    }
}

#[test]
#[ignore = "a trial"]
fn trial_of_a_day() {
    let data = tempfile::tempdir().unwrap();
    let mut engine = opens(data.path());
    let kinds = std::env::var("TRIAL_KINDS").unwrap_or("words,code,table,diagram,maths,runs,edits".into());
    let kinds: Vec<_> = kinds.split(',').collect();
    let number = |name: &str, or: usize| std::env::var(name).ok().and_then(|it| it.parse().ok()).unwrap_or(or);
    let (rounds, many) = (number("TRIAL_ROUNDS", 5), number("TRIAL_MANY", 10));
    let mut s = Screen::on(data);
    tell(&mut s, "opened");
    let mut count = 0;
    for round in 0..rounds {
        for _ in 0..many {
            s.press("#new-tab");
            let mut words = String::new();
            for kind in &kinds {
                for _ in 0..3 {
                    count += 1;
                    words += &(part(kind, count) + "\n");
                }
            }
            words += &format!("say Over {count}.");
            s.does(InputEvent::Text(words));
            s.key(Key::Enter, Modifiers::default());
            s.until("the last words", |s| s.says(".answer").contains(&format!("Over {count}.")));
            s.until("it rests", |s| s.window.nova.desk.running().is_empty());
            s.run(500.0);
            if std::env::var_os("TRIAL_DRAWS").is_some() {
                s.draw();
            }
        }
        tell(&mut s, &format!("round {round}: {many} sessions more"));
        let tabs: Vec<_> = s.window.nova.desk.tabs().iter().map(|it| it.id).collect();
        for id in tabs {
            s.window.nova.act(|d| d.close_tab(id));
            s.run(50.0);
        }
        s.jump(700.0);
        s.run(1000.0);
        tell(&mut s, "  all closed, eleven minutes later");
    }
    let _ = (engine.kill(), engine.wait());
    if std::env::var_os("TRIAL_EXIT").is_some() {
        std::process::exit(0);
    }
}

/// What is drawn while nothing changes, by what the window asks for itself.
#[test]
#[ignore = "a trial"]
fn trial_of_stillness() {
    use crate::tests::costs;
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let count = |s: &mut Screen, name: &str| {
        costs(s, false, 40.0);
        let it = costs(s, false, 10.0);
        println!(
            "STILL {name:58} woken {:6.1}  drawn {:6.1} a second  {:7.2} ms, {:7.2} to draw",
            it[0], it[1], it[2], it[3]
        );
    };
    count(&mut s, "nothing open, in front");
    s.window.ui.blur();
    count(&mut s, "nothing open, another program in front");
    s.press("#new-tab");
    s.say("say One.");
    s.until("One.", |s| s.says(".answer").contains("One."));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    count(&mut s, "a talk that is done");
    s.window.ui.blur();
    count(&mut s, "a talk that is done, another program in front");
    s.press(".pane.on .box");
    s.say("say Two.\nwait");
    s.until("Two.", |s| s.says(".answer").contains("Two."));
    s.window.ui.blur();
    count(&mut s, "it works and says nothing, in front");
    s.press("#new-tab");
    s.window.ui.blur();
    count(&mut s, "it works in another tab");
    s.window.rate.covered = Some(|_| true);
    count(&mut s, "it works, behind others");
    s.window.rate.covered = Some(|_| false);
    s.press("#settings");
    s.window.ui.blur();
    count(&mut s, "it works, the settings are open");
}

/// Large pictures, one session after the other.
#[test]
#[ignore = "a trial"]
fn trial_of_pictures() {
    use stencil_ui::color::Rgba8;
    let data = tempfile::tempdir().unwrap();
    let mut engine = opens(data.path());
    let mut s = Screen::on(data);
    s.window.ui.set_viewport(1800.0, 1090.0, 2.0);
    tell(&mut s, "opened, 1800 by 1090");
    let at = s.folder().to_path_buf();
    for n in 0..12_u32 {
        let (w, h) = (3600_u32, 2180_u32);
        let dots: Vec<_> =
            (0..w * h).map(|i| Rgba8([(i / 7 + n * 20) as u8, (i / w) as u8, n as u8 * 20, 255])).collect();
        let mut png = vec![];
        stencil_image::encode_png(w, h, &dots, &mut png).unwrap();
        std::fs::write(at.join(format!("p{n}.png")), png).unwrap();
    }
    for n in 0..12 {
        s.press("#new-tab");
        s.does(InputEvent::Text(format!(
            "say Look {n}: I made [p{n}.png]({}/p{n}.png).\nsay There {n}.",
            at.display()
        )));
        s.key(Key::Enter, Modifiers::default());
        s.until("its words", |s| s.says(".answer").contains(&format!("There {n}.")));
        s.until("it rests", |s| s.window.nova.desk.running().is_empty());
        s.until("the small picture", |s| !s.all(".made-shot").is_empty());
        let card = s.all(".made-go")[0];
        s.press_with(card, stencil_ui::PointerButton::Primary);
        s.until("it is open", |s| s.window.ui.images.len() > 0);
        s.run(1500.0);
        if n == 0 || n == 5 || n == 11 {
            tell(&mut s, &format!("{} sessions with a picture", n + 1));
        }
    }
    s.shot("trial-pictures");
    s.jump(60.0);
    tell(&mut s, "a minute later");
    s.jump(700.0);
    tell(&mut s, "eleven minutes later");
    let _ = (engine.kill(), engine.wait());
}

/// Who asks for the pictures while an agent works: each kind of movement taken away by itself.
#[test]
#[ignore = "a trial"]
fn trial_of_who_moves() {
    use crate::tests::costs;
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.press("#new-tab");
    s.say("say Two.\nwait");
    s.until("Two.", |s| s.says(".answer").contains("Two."));
    s.window.ui.blur();
    s.draw();
    costs(&mut s, false, 40.0);
    let mut line = String::new();
    for _ in 0..30 {
        line += &format!("{:.0} ", costs(&mut s, false, 0.5)[1]);
    }
    println!("MOVES a second, each half second: {line}");
    for (name, sheet) in [
        ("as it is", ""),
        ("without the light over the words", ".talk-says { animation: none !important; background: none !important; }"),
        ("without the light along the line", ".edge-light { display: none !important; }"),
        ("without the list", "#left { display: none !important; }"),
        ("without the tabs", "#top { display: none !important; }"),
        ("without what the talk says now", ".talk-now { display: none !important; }"),
        ("without all of these", ".talk-now, .edge-light, #left, #top { display: none !important; }"),
    ] {
        s.window.ui.add_sheet("trial", sheet);
        s.run(300.0);
        costs(&mut s, false, 3.0);
        let it = costs(&mut s, false, 24.0);
        println!("MOVES {name:44} woken {:5.1} drawn {:5.1} a second", it[0], it[1]);
    }
}

/// Pictures that are the same as the one before, point by point, and where the others differ.
#[test]
#[ignore = "a trial"]
fn trial_of_same_pictures() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1280.0, 800.0, 1.0);
    let measure = |s: &mut Screen, name: &str| {
        s.run(3000.0);
        let (mut drawn, mut same, mut at) = (0, 0, std::collections::BTreeMap::<String, usize>::new());
        let mut last = s.image();
        let end = s.now + 24_000.0;
        while let Some(due) = s.window.ui.next_timer_due().filter(|at| *at < end) {
            // A screen of 60 a second.
            s.frame_at(due.max(s.now + 1000.0 / 60.0));
            if !s.window.ui.needs_paint() {
                continue;
            }
            drawn += 1;
            let now = s.image();
            let mut boxed = [u32::MAX, u32::MAX, 0, 0];
            for (i, (a, b)) in now.pixels.iter().zip(&last.pixels).enumerate() {
                if a != b {
                    let (x, y) = (i as u32 % now.width, i as u32 / now.width);
                    boxed = [boxed[0].min(x), boxed[1].min(y), boxed[2].max(x), boxed[3].max(y)];
                }
            }
            if boxed[2] == 0 {
                same += 1;
            } else {
                // By tens, so that what moves is one place.
                *at.entry(format!("{:?}", boxed.map(|it| it / 40 * 40))).or_default() += 1;
            }
            last = now;
        }
        s.now = end;
        let mut at: Vec<_> = at.into_iter().collect();
        at.sort_by_key(|it| std::cmp::Reverse(it.1));
        at.truncate(8);
        println!(
            "SAME {name:34} {:5.1} a second, {same} of {drawn} the same as before; the others in {at:?}",
            drawn as f64 / 24.0
        );
    };
    s.press("#new-tab");
    s.say("say Two.\nwait");
    s.until("Two.", |s| s.says(".answer").contains("Two."));
    s.window.ui.blur();
    measure(&mut s, "it works, in front");
    s.shot("trial-works");
    s.press("#new-tab");
    s.window.ui.blur();
    measure(&mut s, "it works in another tab");
    s.press("#settings");
    s.window.ui.blur();
    measure(&mut s, "it works, settings open");
}
