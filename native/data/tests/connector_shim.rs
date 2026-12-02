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

/// A server that is a script with a `#!` line, the usual shape of a plugin's entry, starts on Windows under the
/// interpreter that line names. Windows itself refuses the file ("not a valid Win32 application"), so a plugin whose
/// entry was a script installed and then never started.
#[cfg(windows)]
#[test]
fn a_script_with_a_shebang_line_starts_under_the_interpreter_it_names() {
    use nova_data::sequence_core::connectors::list_tools;
    const SCRIPT: &str = r#"#!/usr/bin/env node
const lines = require("node:readline").createInterface({ input: process.stdin });
lines.on("line", (line) => {
  let m;
  try { m = JSON.parse(line); } catch { return; }
  if (m.id === undefined) return;
  const result = m.method === "initialize"
    ? { protocolVersion: "2025-06-18", capabilities: { tools: {} }, serverInfo: { name: "script", version: "1" } }
    : { tools: [{ name: "ping", description: "Ping.", inputSchema: { type: "object" } }] };
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: m.id, result }) + "\n");
});
"#;
    let dir = std::env::temp_dir().join(format!("nova-connector-script-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let script = dir.join("bin").join("plugin");
    std::fs::write(&script, SCRIPT).unwrap();
    let script = script.to_string_lossy().into_owned();
    let count = |program: &str, args: &[String]| nova_data::seq_shell::rt::block_on(list_tools(program, args, &[], std::time::Duration::from_secs(30)));
    // Positive control: the script is a working server when its interpreter is named.
    let named = count("node", std::slice::from_ref(&script)).expect("node runs the script");
    assert_eq!(named.tools.len(), 1, "{:?}", named.tools);
    let own = count(&script, &[]);
    let _ = std::fs::remove_dir_all(&dir);
    let own = own.expect("the script starts by itself");
    assert_eq!(own.tools.len(), 1, "{:?}", own.tools);
}

/// When a `#!` script's interpreter is not installed, the reason names that interpreter, not the script that is there.
#[cfg(windows)]
#[test]
fn a_script_whose_interpreter_is_missing_names_the_interpreter() {
    use nova_data::sequence_core::connectors::{not_started, spawn_server};
    let dir = std::env::temp_dir().join(format!("nova-connector-interp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("plugin");
    std::fs::write(&script, "#!/usr/bin/env no-such-interpreter-5521\n").unwrap();
    let script = script.to_string_lossy().into_owned();
    let why = |program: &str| nova_data::seq_shell::rt::block_on(async { match spawn_server(program, &[], &[]) { Ok(_) => panic!("{program} started"), Err(e) => not_started("Plugin", program, &[], &e) } });
    let script_why = why(&script);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(script_why.contains("no command named no-such-interpreter-5521"), "{script_why}");
    // Control: a bare command that is not there is still named itself.
    assert_eq!(why("no-such-command-5521"), "Plugin did not start: this computer has no command named no-such-command-5521.");
}
