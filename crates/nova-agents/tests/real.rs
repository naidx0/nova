//! For one look on a machine of GitHub, never to be joined: the real OMP without an account, with made-up keys. A session with a
//! plan that nobody signed in to is refused before anything goes out.

use nova_agents::{Agent, Event, Omp, Start, Tell};
use nova_model::{Pick, Rights, Why};
use std::{path::PathBuf, process::Command, time::Duration};

const FILE: &str = if cfg!(windows) { "omp-windows-x64.exe" } else { "omp-darwin-arm64" };

fn start(folder: &std::path::Path, model: &str) -> Start {
    Start {
        folder: folder.into(),
        pick: Pick { agent: "omp".into(), model: Some(model.into()), effort: None },
        resume: None,
        about: String::new(),
        skills: Default::default(),
        tools: None,
        guarded: false,
        others: false,
        rights: Rights::Asks,
        offers: false,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn look_the_real_omp_takes_no_key_for_a_plan() {
    let folder = tempfile::tempdir().unwrap();
    let program = std::env::var_os("NOVA_REAL_OMP").map(PathBuf::from).unwrap_or_else(|| {
        let file = folder.path().join(if cfg!(windows) { "omp.exe" } else { "omp" });
        let from = format!("https://github.com/can1357/oh-my-pi/releases/download/v19.9.0/{FILE}");
        let got = Command::new("curl").args(["-fsSL", "--retry", "3", "-o"]).arg(&file).arg(from).status().unwrap();
        assert!(got.success(), "{got}");
        #[cfg(unix)]
        std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        file
    });
    for name in ["ANTHROPIC_API_KEY", "ANTHROPIC_OAUTH_TOKEN", "GEMINI_API_KEY", "XAI_API_KEY"] {
        unsafe { std::env::set_var(name, "made-up") };
    }
    // As a project has it. OMP reads that of its folder, and the last look is made in the folder of temporary files.
    std::fs::write(folder.path().join(".env"), "ANTHROPIC_API_KEY=made-up\n").unwrap();
    let omp = Omp { program };
    // Once more: what it unpacks at its first start takes longer than a look waits.
    let first = omp.look().await;
    let info = omp.look().await;
    let uses: Vec<_> = nova_model::services(&info.models).into_iter().map(|it| it.1).collect();
    println!("first {:?} {}, then {:?} {} {uses:?}", first.version, first.models.len(), info.version, info.models.len());
    let has = |name: &str| uses.iter().any(|it| it == name);
    assert!(has("Gemini by key") && has("xAI by key"), "{:?} {uses:?}", info.version);
    assert!(!uses.iter().any(|it| it.starts_with("Claude") || it.starts_with("SuperGrok")), "{uses:?}");
    for model in ["anthropic/claude-opus-5-6", "xai-oauth/grok-4.6"] {
        let mut session = omp.start(start(folder.path(), model)).await;
        let pick = Pick { agent: "omp".into(), model: Some(model.into()), effort: None };
        _ = session.tell.send(Tell::Say { key: "1".into(), text: "Say hello".into(), files: vec![], pick }).await;
        let ends = async {
            while let Some(event) = session.events.recv().await {
                if let Event::Ended(_, why) = event {
                    return format!("{why:?}");
                }
            }
            String::new()
        };
        let why = tokio::time::timeout(Duration::from_secs(60), ends).await.expect("it says no");
        println!("{model}: {why}");
        let plan = model.split('/').next().unwrap();
        assert!(why.contains(&format!("No API key found for {plan}")), "{model}: {why}");
        _ = Why::Done;
    }
}
