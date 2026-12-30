use std::process::Command;

#[test]
fn idle_days_use_the_same_seed_as_the_rest_of_a_short_run() {
    let out =
        Command::new(env!("CARGO_BIN_EXE_nova-play")).args(["probe", "budget", "431"]).output().expect("one seed");
    let text = String::from_utf8(out.stdout).expect("output");
    assert!(out.status.success(), "{text}\n{}", String::from_utf8_lossy(&out.stderr));
    let seeds: Vec<_> = text.lines().filter(|l| l.starts_with("seed=")).map(|l| l.split_whitespace().next()).collect();
    assert_eq!(seeds, [Some("seed=431"); 3], "{text}");
    assert!(text.contains("caught file"), "{text}");
}

#[test]
fn quiet_worlds_release_their_memory_and_stop_writing() {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play")).arg("budget").output().expect("idle days");
    let text = String::from_utf8(out.stdout).expect("output");
    assert!(out.status.success(), "{text}\n{}", String::from_utf8_lossy(&out.stderr));
    assert!(text.contains("caught heap"), "{text}");
    assert!(text.contains("caught file"), "{text}");
    assert!(text.contains("caught late release"), "{text}");
    let evidence = String::from_utf8(out.stderr).expect("heap measurements");
    let samples: Vec<_> = evidence.lines().filter(|l| l.starts_with("heap at_close=")).collect();
    assert_eq!(samples.len(), 2, "{evidence}");
    let bytes = |s: &str| s.split('=').next_back().unwrap().parse::<usize>().unwrap();
    assert!(bytes(samples[0]) > 2 << 20, "{evidence}");
    assert!(bytes(samples[1]) < 2 << 20, "{evidence}");
    assert!(text.contains("3 idle days passed"), "{text}");
}

#[cfg(unix)]
#[global_allocator]
static HEAP: peak_alloc::PeakAlloc = peak_alloc::PeakAlloc;

#[cfg(unix)]
#[tokio::test]
async fn a_shell_taking_time_to_stop_does_not_keep_its_screen() {
    use nova_host::{Limits, Options};
    use nova_link::{Local, connect};
    use nova_model::{
        Act, ActId, Do, Down, Kind, Outcome, ThingId, Up, WorkspaceId,
        terminal::{Size, TerminalDown, TerminalUp},
    };
    use std::{fs, time::Duration};
    use tokio::time::{sleep, timeout};

    let folder = tempfile::tempdir().expect("project");
    let path = folder.path();
    // Keep the child in its hangup handler until the measurement is done.
    fs::write(
        path.join("counter"),
        "trap ': > stopping; while [ ! -e finish ]; do sleep 0.01; done; : > stopped; exit' HUP\n\
        : > ready\nwhile [ ! -e write ]; do sleep 0.01; done\nprintf '\\033]2;Open\\007'\nread -r line\n",
    )
    .expect("slow counter");
    let wait = |file: &'static str| async move {
        timeout(Duration::from_secs(5), async {
            while !path.join(file).exists() {
                sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect(file)
    };
    let before = HEAP.current_usage();
    let host = tokio::spawn(nova_host::run(Options {
        folder: path.into(),
        name: "Till".into(),
        agents: vec![],
        limits: Limits::default(),
        tools: None,
        outside: vec![],
        keys: None,
    }));
    let (send, mut hear) = connect(Local::of(path).expect("local"), "desk");
    let workspace = WorkspaceId::new();
    let id = ThingId::new();
    let kind = Kind::Terminal { shell: Some("/bin/sh counter".into()) };
    for act in [
        Act::MakeWorkspace { id: workspace, name: "Counter".into(), folder: Some(path.display().to_string()) },
        Act::Make { id, workspace, kind, name: None },
    ] {
        send.send(Up::Do(Do { id: ActId::new(), act })).expect("make");
        timeout(Duration::from_secs(5), async {
            loop {
                if let Down::Done { outcome, .. } = hear.recv().await.expect("reply") {
                    assert_eq!(outcome, Outcome::Ok);
                    break;
                }
            }
        })
        .await
        .expect("saved receipt");
    }
    let up = TerminalUp::Open { size: Size { cols: 60, rows: 8 }, front: true, pen: None };
    send.send(Up::Terminal { thing: id, up }).expect("open");
    wait("ready").await;
    let open = HEAP.current_usage().saturating_sub(before);
    fs::write(path.join("write"), "").expect("let the shell write");
    timeout(Duration::from_secs(5), async {
        loop {
            if let Down::Terminal { down: TerminalDown::Frame(frame), .. } = hear.recv().await.expect("frame")
                && frame.title == "Open"
            {
                break;
            }
        }
    })
    .await
    .expect("the first output on screen");
    let drew = HEAP.current_usage().saturating_sub(before);
    drop((send, hear));
    host.abort();
    assert!(host.await.is_err_and(|e| e.is_cancelled()));
    wait("stopping").await;
    let kept = HEAP.current_usage().saturating_sub(before);
    fs::write(path.join("finish"), "").expect("release child");
    wait("stopped").await;
    eprintln!("heap before output {open}, after first frame {drew}, closing {kept}");
    assert!(open < 2 << 20, "{open} bytes reserved before the shell wrote anything");
    assert!(kept < 2 << 20, "{kept} bytes held while the program was leaving");
}
