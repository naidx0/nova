//! A connector whose command is a `.cmd` shim on the PATH starts by its bare name. npm installs every command that way
//! on Windows (`npx` is `npx.cmd`), and Windows itself starts only `name.exe` by a bare name, so a server run by `npx`
//! never started there: Notion, a hand-added `npx ...` server, an import that used `npx`. The same test stands beside
//! the core's other probe tests; it is here too because this workspace's tests are the ones CI runs on Windows.

#[cfg(windows)]
#[test]
fn a_cmd_shim_on_the_path_starts_a_connectors_server_by_its_bare_name() {
    use nova_data::sequence_core::connectors::list_tools;
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/fake-mcp/server.mjs");
    let dir = std::env::temp_dir().join(format!("nova-connector-shim-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shim = dir.join("fake-mcp-shim.cmd");
    std::fs::write(&shim, format!("@\"node\" \"{server}\" %*\r\n")).unwrap();
    let path = std::env::join_paths(std::iter::once(dir.clone()).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()))).unwrap();
    let env = [("PATH".to_string(), path.to_string_lossy().into_owned())];
    let args = ["--tools".to_string(), "2".to_string()];
    let count = |program: &str| nova_data::seq_shell::rt::block_on(list_tools(program, &args, &env, std::time::Duration::from_secs(30)));
    // Positive control: the shim works when it is named in full.
    let full = count(&shim.to_string_lossy()).expect("the shim starts by its full path");
    assert_eq!(full.tools.len(), 2, "{:?}", full.tools);
    let bare = count("fake-mcp-shim");
    let _ = std::fs::remove_dir_all(&dir);
    let bare = bare.expect("the shim starts by its bare name");
    assert_eq!(bare.tools.len(), 2, "{:?}", bare.tools);
}
