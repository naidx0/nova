//! #1238 review (PR 1255): after `Api::agent_add_local` (add, then point the registry at the data folder), every
//! list the app reads sees the new agent without a restart. The registry is read at "boot" first, like the app does.
//! Its own test binary: it sets SEQUENCE_DATA to a temp folder, so nothing reads ~/.sequence.
use sequence_core::providers::{
    add_local_agent, builtin_registry, registry, set_data_dir, LocalAgent,
};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Windows runs only .exe and .cmd: the fake is a .cmd there.
fn program(dir: &Path) -> String {
    let exe = dir.join(if cfg!(windows) {
        "mine-acp.cmd"
    } else {
        "mine-acp"
    });
    std::fs::write(&exe, "#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    exe.to_string_lossy().into_owned()
}

fn setup() -> &'static (tempfile::TempDir, PathBuf, String) {
    static DATA: OnceLock<(tempfile::TempDir, PathBuf, String)> = OnceLock::new();
    DATA.get_or_init(|| {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().canonicalize().unwrap();
        std::env::set_var("SEQUENCE_DATA", &d);
        // Boot: the app reads the registry and its name list before anyone adds an agent.
        assert!(registry().provider("local-mine").is_none());
        let _ = sequence_core::detect::KNOWN.len();
        let exe = program(&d);
        // What Api::agent_add_local does.
        let a = LocalAgent {
            name: "Mine".into(),
            command: exe.clone(),
            args: vec![],
        };
        add_local_agent(builtin_registry(), &d, a).unwrap();
        set_data_dir(&d);
        (t, d, exe)
    })
}

#[test]
fn k1_registry_and_detection_see_it_at_once() {
    setup();
    assert!(registry().provider("local-mine").is_some(), "registry");
    assert!(
        sequence_core::detect::detect_on(&std::env::var("PATH").unwrap_or_default())
            .iter()
            .any(|f| f.kind == "local-mine"),
        "detect"
    );
}

/// KNOWN feeds Settings > Agents (clis::probe/known), the Pilot's Runs on (agent_page::installed), the "@" list
/// (mention_names), group-chat mentions and every agent-name lookup.
#[test]
fn k2_the_known_list_sees_it_at_once() {
    setup();
    assert!(
        sequence_core::detect::KNOWN
            .iter()
            .any(|k| k.0 == "local-mine"),
        "KNOWN still lists only the boot rows: {:?}",
        sequence_core::detect::KNOWN
            .iter()
            .map(|k| k.0)
            .collect::<Vec<_>>()
    );
}

#[test]
fn k3_the_failover_note_names_it() {
    setup();
    assert_eq!(sequence_core::failover::agent_label("local-mine"), "Mine");
}

/// `seqd --data X` and the app point the registry at their own folder: it reads agents.json there, and a failover
/// note names a local agent in full.
#[test]
fn k4_the_configured_folder_is_the_one_read_and_notes_use_the_full_name() {
    let (_t, d, exe) = setup();
    let other = tempfile::tempdir().unwrap();
    let o = other.path().canonicalize().unwrap();
    std::fs::copy(d.join("agents.json"), o.join("agents.json")).unwrap();
    let a = LocalAgent {
        name: "Two Words".into(),
        command: exe.clone(),
        args: vec![],
    };
    add_local_agent(builtin_registry(), &o, a).unwrap();
    set_data_dir(&o);
    assert!(registry().provider("local-two-words").is_some());
    assert!(sequence_core::failover::note("local-two-words", "claude")
        .starts_with("Two Words hit its limit"));
    std::mem::forget(other);
}
