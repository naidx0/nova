//! A test is its own agent. The installed commands live only under this test's private bin folder.
#[path = "acp.rs"]
mod fake;
use std::{env, fs, path::Path};

pub fn protocol() {
    protocol_with(None);
}

pub fn protocol_with(tool: Option<fn(&serde_json::Value, &str) -> String>) {
    if let Some(profile) = env::args().find_map(|it| it.strip_prefix("--skip=run-as-acp-").map(String::from)) {
        fake::named(&profile, tool);
    }
}

pub fn command(test: &str, profile: &str) -> String {
    let me = env::current_exe().unwrap();
    format!(r#""{}" --exact {test} --nocapture --quiet --skip=run-as-acp-{profile}"#, me.display())
}

pub fn install(data: &Path, name: &str, test: &str, profile: &str) {
    let bin = data.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let path = bin.join(format!("{name}-acp"));
    let line = command(test, profile);
    #[cfg(windows)]
    fs::write(path.with_extension("cmd"), format!("@echo off\n{line}\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::write(&path, format!("#!/bin/sh\nexec {line}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
}
