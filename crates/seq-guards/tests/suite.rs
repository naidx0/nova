// Single integration test binary for all source guards: avoids linking 39 separate executables per cold worktree.

#[path = "agents_md.rs"]
mod agents_md;
#[path = "api_surface.rs"]
mod api_surface;
#[path = "bots_engine_gone.rs"]
mod bots_engine_gone;
#[path = "bounded_io.rs"]
mod bounded_io;
#[path = "bridge_session.rs"]
mod bridge_session;
#[path = "conpty_orphans.rs"]
mod conpty_orphans;
#[path = "desktop.rs"]
mod desktop;
#[path = "duration_literals.rs"]
mod duration_literals;
#[path = "fake_bin_wrappers.rs"]
mod fake_bin_wrappers;
#[path = "guards.rs"]
mod guards;
#[path = "insecure_relay_tls.rs"]
mod insecure_relay_tls;
#[path = "line_endings.rs"]
mod line_endings;
#[path = "local_relay_ca.rs"]
mod local_relay_ca;
#[path = "member_loopback.rs"]
mod member_loopback;
#[path = "mojibake.rs"]
mod mojibake;
#[path = "native_emoji_table.rs"]
mod native_emoji_table;
#[path = "native_image_codecs.rs"]
mod native_image_codecs;
#[path = "native_lock_current.rs"]
mod native_lock_current;
#[path = "native_release_features.rs"]
mod native_release_features;
#[path = "native_tests_never_run_alone.rs"]
mod native_tests_never_run_alone;
#[path = "nightly_tests_exist.rs"]
mod nightly_tests_exist;
#[path = "no_cube_icon.rs"]
mod no_cube_icon;
#[path = "no_doc_tests.rs"]
mod no_doc_tests;
#[path = "no_middle_dot.rs"]
mod no_middle_dot;
#[path = "no_person.rs"]
mod no_person;
#[path = "no_store_lock_on_ui_thread.rs"]
mod no_store_lock_on_ui_thread;
#[path = "no_tauri.rs"]
mod no_tauri;
#[path = "no_token_reads.rs"]
mod no_token_reads;
#[path = "one_detector.rs"]
mod one_detector;
#[path = "outbound_hosts.rs"]
mod outbound_hosts;
#[path = "perf_probe_drift.rs"]
mod perf_probe_drift;
#[path = "pinned_actions.rs"]
mod pinned_actions;
#[path = "poison_free_locks.rs"]
mod poison_free_locks;
#[path = "raw_colours.rs"]
mod raw_colours;
#[path = "raw_corners.rs"]
mod raw_corners;
#[path = "raw_layers.rs"]
mod raw_layers;
#[path = "raw_shadows.rs"]
mod raw_shadows;
#[path = "raw_type.rs"]
mod raw_type;
#[path = "row_parts.rs"]
mod row_parts;
#[path = "sample_only_draws.rs"]
mod sample_only_draws;
#[path = "scene_sizes.rs"]
mod scene_sizes;
#[path = "secure_fields.rs"]
mod secure_fields;
#[path = "single_agent_start.rs"]
mod single_agent_start;
#[path = "single_generate_context.rs"]
mod single_generate_context;
#[path = "source_scans.rs"]
mod source_scans;
#[path = "spacing_grid.rs"]
mod spacing_grid;
#[path = "sync_commands.rs"]
mod sync_commands;
#[path = "team_no_chat_content.rs"]
mod team_no_chat_content;
#[path = "temp_dirs.rs"]
mod temp_dirs;
#[path = "test_agent_limiter.rs"]
mod test_agent_limiter;
#[path = "test_sleeps.rs"]
mod test_sleeps;
#[path = "token_map.rs"]
mod token_map;
#[path = "tos_lint.rs"]
mod tos_lint;
#[path = "type_sizes.rs"]
mod type_sizes;
#[path = "vault_isolation.rs"]
mod vault_isolation;
#[path = "windows_spawn_flags.rs"]
mod windows_spawn_flags;
#[path = "workflow_rules.rs"]
mod workflow_rules;

fn registered(src: &str, name: &str) -> bool {
    src.contains(&format!("#[path = \"{name}\"]"))
}

#[test]
fn every_folded_test_file_is_registered_in_suite() {
    assert!(registered("#[path = \"a.rs\"]\nmod a;", "a.rs"));
    assert!(!registered("#[path = \"a.rs\"]\nmod a;", "b.rs"));

    let guards = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = guards.join("../..");
    let suites = [
        (guards.to_path_buf(), "suite.rs"),
        (root.join("crates/core"), "suite.rs"),
        (root.join("crates/seq-peer"), "peer_suite.rs"),
        (root.join("crates/seq-providers"), "providers_suite.rs"),
        (root.join("crates/daemon"), "daemon_suite.rs"),
        (root.join("crates/seq-shell"), "shell_suite.rs"),
        (root.join("crates/seq-clis"), "clis_suite.rs"),
        (root.join("crates/seq-usage"), "usage_suite.rs"),
        (root.join("crates/seq-accounts"), "accounts_suite.rs"),
        (root.join("crates/seq-mcp"), "mcp_suite.rs"),
    ];
    let mut missing = Vec::new();
    for (krate, suite) in suites {
        let dir = krate.join("tests");
        let src = std::fs::read_to_string(dir.join(suite)).expect("read suite");
        let manifest = std::fs::read_to_string(krate.join("Cargo.toml")).expect("read manifest");
        let separate: Vec<String> = manifest
            .lines()
            .filter_map(|l| l.trim().strip_prefix("path = \"tests/"))
            .filter_map(|rest| rest.split_once('"').map(|(name, _)| name.to_string()))
            .filter(|name| name != suite)
            .collect();
        for entry in std::fs::read_dir(&dir).expect("read tests dir") {
            let path = entry.expect("dir entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == suite || separate.iter().any(|s| s == name) {
                continue;
            }
            if !registered(&src, name) {
                missing.push(format!("{}:{name}", krate.display()));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "unregistered folded test files: {missing:?}"
    );
}
