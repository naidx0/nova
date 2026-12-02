//! R6: a provider's own page says what its runs get, server by server, each with what it last said: Nova's own tools,
//! each connector switched on for it, and the servers its own CLI brings. A throwaway back end on the fake agent CLIs
//! and the repo's fake MCP server: no account, no token, no network.

use std::io::BufRead;
use std::time::{Duration, Instant};

use gpui::{TestAppContext, VisualTestContext};
use nova_data::seq_shell::accounts::NewAccount;
use nova_data::sequence_core::connectors::{Draft, Kind};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// The fake MCP server over HTTP on a free port with 2 tools, stopped when dropped.
struct FakeServer(std::process::Child, u16);

impl FakeServer {
    fn start() -> FakeServer {
        let server = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/fake-mcp/server.mjs");
        let mut cmd = std::process::Command::new("node");
        cmd.args([server, "--http", "--tools", "2"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped());
        nova_data::sequence_core::process::hide_console(&mut cmd);
        let mut child = cmd.spawn().expect("node starts the fake server");
        let mut line = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let port = line.trim().strip_prefix("PORT ").expect("the server says its port").parse().unwrap();
        FakeServer(child, port)
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn sel(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn settle(cx: &mut VisualTestContext, what: &str, done: impl Fn(&mut VisualTestContext) -> bool) {
    let end = Instant::now() + Duration::from_secs(120);
    while !done(cx) {
        assert!(Instant::now() < end, "never happened: {what}");
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[gpui::test]
fn a_providers_page_lists_the_servers_its_runs_get_with_what_each_last_said(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(nova_data::testing::boot_fakes("provider-tools"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    api.accounts_add("claude", "Work", NewAccount::CliSignIn).unwrap();
    let server = FakeServer::start();
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let add = |name: &str, port: u16, who: &str| {
        let draft = Draft { name: name.into(), kind: Kind::Http, command: String::new(), args: vec![], url: format!("http://127.0.0.1:{port}/mcp") };
        let c = nova_data::seq_shell::rt::block_on(api.connector_add(draft, None)).unwrap();
        api.connector_set(c.id.clone(), who.into(), Some(true)).unwrap()
    };
    // On for Claude: one that answers, one where nothing listens. On for Codex only: the control.
    let (up, down, other) = (add("Docs", server.1, "claude"), add("Wiki", dead, "claude"), add("Board", server.1, "codex"));
    let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("providers/claude".into()), Chrome::Mac));
    cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(2400.)));
    let row = |server: &str| format!("provider-claude-tool-{server}");
    settle(cx, "Claude's tools to be read", |cx| cx.debug_bounds(sel(format!("{}-state:Connected", row(&up.server)))).is_some());
    assert!(cx.debug_bounds("provider-detail-heading:Tools").is_some(), "a Tools section on Claude's page");
    assert!(cx.debug_bounds(sel(format!("{}-title:Nova", row("seq")))).is_some(), "Nova's own tools, which every run gets");
    assert!(cx.debug_bounds(sel(format!("{}-state:Connected", row("seq")))).is_some(), "Nova's own tools answer");
    assert!(cx.debug_bounds(sel(format!("{}-title:Docs", row(&up.server)))).is_some(), "the connector that answers, by its name");
    assert!(cx.debug_bounds(sel(format!("{}-state:Not working", row(&down.server)))).is_some(), "the one where nothing listens says so");
    assert!(cx.debug_bounds(sel(row(&other.server))).is_none(), "a connector on for Codex only is not Claude's");
}
