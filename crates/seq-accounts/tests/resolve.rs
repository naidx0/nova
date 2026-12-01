/// Owner machine, Oct 22 2026: codex is an npm `.cmd` shim, so spawning the bare name `codex` never
/// ran `codex login status` and the plan stayed unknown (file-existence sign-in only).
#[test]
fn bare_program_names_resolve_to_cmd_shims_in_path_order() {
    use seq_accounts::resolve_in;
    let _dir = tempfile::Builder::new()
        .prefix("seq-resolve-")
        .tempdir()
        .unwrap();
    let root = _dir.path().to_path_buf();
    let (npm, native) = (root.join("npm"), root.join("native"));
    std::fs::create_dir_all(&npm).unwrap();
    std::fs::create_dir_all(&native).unwrap();
    std::fs::write(npm.join("codex.cmd"), "@echo off").unwrap();
    std::fs::write(native.join("codex.exe"), "x").unwrap();
    let path = std::env::join_paths([&npm, &native]).unwrap();
    let exts = ["exe", "cmd", "bat"];
    // PATH order wins over extension order: the npm shim comes first on this PATH.
    assert_eq!(
        resolve_in(std::path::Path::new("codex"), &path, &exts),
        npm.join("codex.cmd")
    );
    let reversed = std::env::join_paths([&native, &npm]).unwrap();
    assert_eq!(
        resolve_in(std::path::Path::new("codex"), &reversed, &exts),
        native.join("codex.exe")
    );
    // Negative controls: a name with an extension or a directory, and one that is not found, stay as given.
    assert_eq!(
        resolve_in(std::path::Path::new("codex.cmd"), &path, &exts),
        std::path::Path::new("codex.cmd")
    );
    assert_eq!(
        resolve_in(&npm.join("codex"), &path, &exts),
        npm.join("codex")
    );
    assert_eq!(
        resolve_in(std::path::Path::new("nothing"), &path, &exts),
        std::path::Path::new("nothing")
    );
    let _ = std::fs::remove_dir_all(&root);
}
