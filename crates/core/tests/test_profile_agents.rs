//! A test profile finds agent CLIs only on its own PATH. A built-in agent's fixed install path (Devin's app bundle)
//! names the real program installed on this computer: found there, a walk on fakes ran it, and it reached the network.
use sequence_core::providers::{
    add_local_agent, builtin_registry, reload_registry, LocalAgent, Provider,
};
use std::path::Path;

/// A program named by a full path, as detection takes it: on Windows a rooted path with no drive
/// (`/Applications/Devin.app/...`) is one too, though `is_absolute` says no.
fn fixed(p: &Provider) -> Vec<&String> {
    p.bin
        .iter()
        .filter(|b| Path::new(b).is_absolute() || Path::new(b).has_root())
        .collect()
}

/// In a test profile the built-in agents keep only their names, looked up on the profile's PATH; an agent the person
/// added in that profile (an absolute program they picked) is still theirs. Control: a normal run keeps the fixed
/// install paths.
#[test]
fn a_test_profile_finds_built_in_agents_only_on_its_path() {
    let data = tempfile::tempdir().unwrap();
    // Windows runs only .exe and .cmd files: the agent's program is a .cmd there.
    let program = data.path().join(if cfg!(windows) {
        "my-agent.cmd"
    } else {
        "my-agent"
    });
    std::fs::write(&program, "#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mine = LocalAgent {
        name: "My Agent".into(),
        command: program.to_string_lossy().into_owned(),
        args: vec!["acp".into()],
    };
    add_local_agent(builtin_registry(), data.path(), mine).unwrap();
    std::env::set_var("SEQUENCE_DATA", data.path());

    std::env::remove_var("SEQUENCE_DEBUG_PROFILE");
    let normal = reload_registry();
    let devin = normal.provider("devin").unwrap();
    assert!(
        !fixed(devin).is_empty(),
        "control: a normal run looks in Devin's app bundle"
    );

    std::env::set_var("SEQUENCE_DEBUG_PROFILE", data.path());
    let test = reload_registry();
    for p in test.providers.iter().filter(|p| !p.local) {
        assert!(
            fixed(p).is_empty(),
            "{} keeps a fixed install path: {:?}",
            p.id,
            p.bin
        );
    }
    assert_eq!(
        test.provider("devin").unwrap().bin,
        ["devin"],
        "still found by name on the PATH"
    );
    let local = test
        .provider("local-my-agent")
        .expect("the profile's own agent stays");
    assert_eq!(local.bin, [program.to_string_lossy().into_owned()]);
}
