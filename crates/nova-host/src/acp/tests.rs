use super::*;

fn put(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(if cfg!(windows) { format!("{name}.exe") } else { name.to_owned() });
    fs::write(&path, b"not a program").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

#[test]
fn known_installed_programs_are_offered_with_their_acp_switch() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("programs here");
    fs::create_dir(&dir).unwrap();
    let examples = [
        ("goose", "Goose", "acp"),
        ("kimi", "Kimi CLI", "acp"),
        ("kilo", "Kilo", "acp"),
        ("opencode", "OpenCode", "acp"),
        ("vtcode", "VT Code", "acp"),
        ("stakpak", "Stakpak", "acp"),
        ("crow-cli", "crow-cli", "acp"),
        ("cursor-agent", "Cursor", "acp"),
        ("autohand", "Autohand Code", "--acp"),
        ("junie", "Junie", "--acp=true"),
        ("gemini", "Gemini CLI", "--acp"),
        ("qwen", "Qwen Code", "--acp"),
        ("copilot", "GitHub Copilot", "--acp"),
    ];
    let expected: Vec<_> = examples.into_iter().map(|(file, label, arg)| (put(&dir, file), label, arg)).collect();
    put(&dir, "other");
    put(&dir, "opencode-old");
    put(&dir, "goose.backup");
    put(&dir, "my-agent-acp");
    let all = offers(vec![dir], &[], &[]);
    let parsed: Vec<_> = all.into_iter().map(|it| command(it, &[]).unwrap()).collect();
    assert!(parsed.iter().any(|it| it.label == "my-agent" && it.args.is_empty()));
    for (file, label, arg) in expected {
        let it = parsed.iter().find(|it| it.program == file).unwrap_or_else(|| panic!("missing {label}"));
        assert_eq!(it.label, label);
        assert_eq!(it.args, [arg]);
    }
    assert_eq!(parsed.len(), examples.len() + 1);
}

#[test]
fn listed_agents_use_path_order_and_hide_only_the_saved_command() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let winner = put(first.path(), "kilo");
    put(second.path(), "kilo");
    let dirs = vec![first.path().to_owned(), second.path().to_owned()];
    let mut listed = offers(dirs.clone(), &[], &[]);
    assert_eq!(listed.len(), 1);
    let mut saved = command(listed.remove(0), &[]).unwrap();
    assert_eq!(saved.program, winner);
    assert!(offers(dirs.clone(), &[Arc::new(saved.clone())], &[]).is_empty());
    saved.args.insert(0, "--offline".into());
    assert_eq!(offers(dirs, &[Arc::new(saved)], &[]).len(), 1);
}

#[test]
fn more_installed_commands_preserve_multiple_arguments_and_known_adapter_names() {
    let folder = tempfile::tempdir().unwrap();
    let cases = [
        ("amp-acp", "Amp", ""),
        ("bob", "Bob", "acp"),
        ("cline", "Cline", "--acp"),
        ("code-acp", "MiniMax Code", "acp"),
        ("codebuddy", "Codebuddy Code", "--acp"),
        ("cortex", "Cortex Code", "acp serve"),
        ("deepagents-acp", "DeepAgents", ""),
        ("dimcode", "DimCode", "acp"),
        ("dirac", "Dirac", "--acp"),
        ("glm-acp-agent", "GLM Agent", ""),
        ("harn", "Harn", "serve acp"),
        ("kimchi", "Kimchi", "--mode acp"),
        ("kiro-cli", "Kiro CLI", "acp"),
        ("muse", "Muse Code", "acp"),
        ("pi-acp", "pi ACP", ""),
        ("qodercli", "Qoder CLI", "--acp"),
        ("vibe-acp", "Mistral Vibe", ""),
    ];
    let files: Vec<_> = cases.iter().map(|(name, _, _)| put(folder.path(), name)).collect();
    put(folder.path(), "nova");
    put(folder.path(), "cortex-old");
    let all = offers(vec![folder.path().to_owned()], &[], &[]);
    let parsed: Vec<_> = all.into_iter().map(|it| command(it, &[]).unwrap()).collect();
    for ((_, label, args), file) in cases.iter().zip(&files) {
        let it = parsed.iter().find(|it| &it.program == file).unwrap_or_else(|| panic!("missing {label}"));
        assert_eq!(it.label, *label);
        assert_eq!(it.args, args.split_ascii_whitespace().collect::<Vec<_>>());
    }
    assert_eq!(parsed.len(), cases.len());
    let saved = parsed.into_iter().map(Arc::new).collect::<Vec<_>>();
    assert!(offers(vec![folder.path().to_owned()], &saved, &[]).is_empty());
}

#[test]
fn a_suggestion_can_be_added_even_if_an_inactive_builtin_has_that_name() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "opencode");
    put(dir.path(), "copilot");
    put(dir.path(), "goose");
    let builtins = nova_agents::agents(vec![]);
    let all = offers(vec![dir.path().to_owned()], &[], &builtins);
    assert_eq!(all.len(), 3);
    for offer in all {
        let selected = command(offer, &[]).unwrap();
        assert!(
            !builtins.iter().any(|it| it.label().eq_ignore_ascii_case(&selected.label)),
            "reserved: {}",
            selected.label
        );
        if selected.program.file_stem().unwrap() == "goose" {
            assert_eq!(selected.label, "Goose");
        }
    }
}

#[cfg(windows)]
#[test]
fn a_saved_windows_command_has_one_identity_under_either_spelling() {
    let dir = tempfile::tempdir().unwrap();
    let file = put(dir.path(), "Maple-acp");
    let dirs = vec![dir.path().to_owned()];
    let first = offers(dirs.clone(), &[], &[]);
    assert_eq!(first.len(), 1);
    let added = command(AcpCommand { label: "North".into(), command: "maple-acp".into() }, &dirs).unwrap();
    assert_eq!(added.program.file_name().unwrap(), "maple-acp.exe");
    assert_eq!(nova_model::files::real(file).unwrap(), nova_model::files::real(&added.program).unwrap());
    assert!(offers(dirs, &[Arc::new(added)], &[]).is_empty());
}
