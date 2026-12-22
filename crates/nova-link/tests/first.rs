//! A person's first minutes against the real engine, on fake computers: no AI tool, one that is signed out, one signed in.
mod world;

use nova_link::model::{Act, Block, EngineState, Event, Install, Opened, SignIn, SignInWay};
use serde_json::json;
use std::path::PathBuf;
use world::{Window, World};

const CODE: &str = "abc#123";

fn claude(world: &World) -> PathBuf {
    world.path(match cfg!(windows) {
        true => "bin/claude.cmd",
        false => "bin/claude",
    })
}

fn signed_in() -> EngineState {
    EngineState::SignedIn { how: None }
}

fn is_signed_in(state: &EngineState) -> bool {
    std::mem::discriminant(state) == std::mem::discriminant(&signed_in())
}

async fn open(world: &World) -> Window {
    let mut window = Window::open(&world.options);
    window.until("the engine", Window::is_ready).await;
    window
}

fn steps(window: &Window) -> Vec<&SignIn> {
    let steps = window.log.iter().filter_map(|e| match e {
        Event::SignIn { engine, step } if engine == "claude" => Some(step),
        _ => None,
    });
    steps.collect()
}

async fn sign_in(window: &mut Window) {
    window.log.clear();
    window.act(Act::SignIn {
        engine: "claude".into(),
        other: false,
    });
}

fn send_code(window: &Window, code: &str) {
    window.act(Act::SignInCode {
        engine: "claude".into(),
        code: code.into(),
    });
}

#[tokio::test]
async fn with_no_tool_the_window_says_how_to_get_one_and_finds_it_once_it_is_there() {
    let world = World::new();
    let (here, away) = (claude(&world), world.path("claude-away.cmd"));
    std::fs::rename(&here, &away).unwrap();
    let mut window = open(&world).await;
    window.look(false).await;
    let ids: Vec<_> = window.engines.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["claude", "codex"]);
    for engine in &window.engines {
        assert_eq!((&engine.state, engine.on), (&EngineState::Missing, false));
    }
    assert!(
        matches!(&window.engine("claude").install, Install::Command(c) if c.contains("https://claude.ai/install"))
    );
    assert_eq!(window.engine("codex").install, Install::Here);

    std::fs::rename(&away, &here).unwrap();
    window.look(true).await;
    let found = window.engine("claude");
    assert!(is_signed_in(&found.state), "{found:?}");
    assert_eq!(found.version.as_deref(), Some("2.1.296"));
    assert!(!found.on, "nothing is used without the person's yes");
    assert!(window.models.is_empty());

    window.act(Act::EnginesOn(vec!["claude".into()]));
    window
        .until("it to be on", |w| {
            w.engine("claude").on && !w.models.is_empty()
        })
        .await;
    window.look(false).await;
    assert!(window.engine("claude").on, "the engine kept it");
}

#[tokio::test]
async fn a_person_signs_in_step_by_step_and_can_stop() {
    let mut world = World::new();
    std::fs::remove_file(world.path("home/.claude/.signed-in")).unwrap();
    world.env("FAKE_LOGIN_CODE", CODE);
    let mut window = open(&world).await;
    window.look(false).await;
    let found = window.engine("claude");
    assert_eq!(found.state, EngineState::SignedOut);
    assert_eq!(found.sign_in, SignInWay::Here);
    let asks = |w: &Window| {
        steps(w)
            .iter()
            .any(|s| matches!(s, SignIn::Paste { url } if url.starts_with("https://claude.ai/")))
    };

    sign_in(&mut window).await;
    window.until("the page's code", asks).await;
    assert_eq!(steps(&window)[0], &SignIn::Starting);
    window.act(Act::SignInStop {
        engine: "claude".into(),
    });
    let gone = || async {
        let list = world.call("accounts_unfinished", json!({})).await;
        list.as_array().is_some_and(Vec::is_empty)
    };
    // It is asked as long as the engine's program takes to end.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let left = || std::fs::read_dir(world.path("data/accounts")).map_or(0, Iterator::count);
    while left() > 0 || !gone().await {
        assert!(
            std::time::Instant::now() < end,
            "the stopped sign-in stayed"
        );
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }

    sign_in(&mut window).await;
    window.until("the code again", asks).await;
    send_code(&window, "wrong-code");
    let failed = |w: &Window| {
        steps(w)
            .iter()
            .any(|s| matches!(s, SignIn::Failed(why) if !why.is_empty()))
    };
    window.until("the refusal", failed).await;
    assert!(!format!("{:?}", window.log).contains("wrong-code"));

    sign_in(&mut window).await;
    window.until("the code once more", asks).await;
    send_code(&window, CODE);
    let done = |w: &Window| steps(w).iter().any(|s| matches!(s, SignIn::Done { .. }));
    window.until("the end", done).await;
    window
        .until("the tool to be on", |w| {
            let claude = w.engine("claude");
            is_signed_in(&claude.state) && claude.on && !w.models.is_empty()
        })
        .await;
    assert!(!format!("{:?}", window.log).contains(CODE));
}

#[tokio::test]
async fn a_lost_sign_in_is_named_where_the_words_went() {
    let world = World::new();
    let mut window = world.ready().await;
    let id = window.start("SIGNED OUT").await;
    let named = |b: &Block| matches!(b, Block::Problem { signed_out: Some(engine), .. } if engine == "claude");
    window
        .until("which tool it was", |w| {
            w.chats.get(&id).is_some_and(|c| c.iter().any(named))
        })
        .await;
}

#[tokio::test]
async fn a_folder_a_new_project_and_a_clone_each_become_a_project() {
    let world = World::new();
    let old = world.path("Old work");
    std::fs::create_dir_all(&old).unwrap();
    let log = world.path("home/.claude/projects/old");
    std::fs::create_dir_all(&log).unwrap();
    let said = |role: &str, text: &str| {
        json!({"type":role,"sessionId":"a1223344-5566-7788-9900-aabbccddeeff","cwd":old,
            "timestamp":"2026-12-10T10:00:00Z","message":{"role":role,"content":text}})
    };
    let rows = format!(
        "{}\n{}\n",
        said("user", "How should we handle empty search results?"),
        said("assistant", "Keep the query in place.")
    );
    std::fs::write(log.join("a1223344-5566-7788-9900-aabbccddeeff.jsonl"), rows).unwrap();

    let mut window = open(&world).await;
    window.act(Act::FoldersBefore);
    let before = |e: &Event| match e {
        Event::FoldersBefore(list) => Some(list.clone()),
        _ => None,
    };
    window
        .until("old folders", |w| w.log.iter().any(|e| before(e).is_some()))
        .await;
    let folders = window.log.iter().find_map(before).unwrap();
    let folder = |path: &PathBuf| path.to_string_lossy().into_owned();
    assert_eq!(folders, [folder(&old)]);

    let into = folder(&world.path("home"));
    let acts = [
        Act::Open {
            id: "gone".into(),
            folder: folder(&world.path("nowhere")),
        },
        Act::Open {
            id: "old".into(),
            folder: folder(&old),
        },
        Act::NewProject {
            id: "new".into(),
            name: "Fresh".into(),
            into: into.clone(),
        },
        Act::Clone {
            id: "clone".into(),
            from: folder(&world.path("home/Fresh")),
            into: folder(&world.path("tmp")),
        },
    ];
    for act in acts {
        let (Act::Open { id, .. } | Act::NewProject { id, .. } | Act::Clone { id, .. }) = &act
        else {
            unreachable!()
        };
        let id = id.clone();
        window.act(act);
        let came = |w: &Window| {
            w.log.iter().find_map(|e| match e {
                Event::Opened { id: of, what } if *of == id => Some(what.clone()),
                _ => None,
            })
        };
        window.until(&id, |w| came(w).is_some()).await;
        match came(&window).unwrap() {
            Opened::Failed(why) => {
                assert_eq!(id, "gone", "{why}");
                assert!(why.ends_with("is not a folder"), "{why}");
            }
            Opened::Ready { project, .. } => {
                assert_ne!(id, "gone");
                window
                    .until("the project", |w| {
                        w.projects.iter().any(|p| p.id == project)
                    })
                    .await;
            }
        }
    }
    let names: Vec<_> = window.projects.iter().map(|p| p.name.clone()).collect();
    assert_eq!(
        names.iter().filter(|n| *n == "Fresh").count(),
        2,
        "{names:?}"
    );
    assert!(names.contains(&"Old work".into()));
}
