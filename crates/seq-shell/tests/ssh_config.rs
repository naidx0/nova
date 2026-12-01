//! `~/.ssh/config` parsing and SSH host validation at the seq-shell boundary: pure, local and independent of any
//! network or real `ssh` binary.
use seq_shell::peers::devices::{parse_ssh_config_hosts, ssh_server_line, validate_ssh_host};

#[test]
fn ssh_config_host_aliases_are_clean_ordered_and_skip_patterns() {
    let parsed = parse_ssh_config_hosts(
        r#"
# a comment
Host alpha beta  # trailing comment
  Host   alpha   gamma
Host *
Host *.internal ?bad !negated
Host "quoted" 'single'
host lowercase
Host=
Host ""
HostName not-a-host-alias
Match host alpha
"#,
    );
    assert_eq!(
        parsed,
        ["alpha", "beta", "gamma", "quoted", "single", "lowercase"]
    );
}

#[test]
fn ssh_hosts_reject_options_whitespace_controls_and_shell_metacharacters() {
    for host in ["build-box", "user@example.com", "server_1", "2001:db8::1"] {
        validate_ssh_host(host).unwrap();
    }
    for host in [
        "",
        "-oProxyCommand=bad",
        "has space",
        "has\ttab",
        "has\nnewline",
        "has\rcarriage",
        "semi;colon",
        "pipe|bad",
        "amp&bad",
        "dollar$bad",
        "tick`bad",
        "lt<bad",
        "gt>bad",
        "paren(bad",
        "paren)bad",
        "slash\\bad",
        "quote'bad",
        "quote\"bad",
        "ctrl\u{7}bad",
    ] {
        assert!(validate_ssh_host(host).is_err(), "{host:?} must be refused");
    }
}

#[test]
fn the_ssh_install_command_preserves_ssh_stdin_for_the_pairing_answer() {
    let line = ssh_server_line("https://example.test/", "K7M2QX");
    assert!(line.starts_with("exec 3<&0; curl -fsSL https://example.test/install-node.sh | sh -s -- --join K7M2QX --accept-notice"), "{line}");
    let quoted = ssh_server_line("https://example.test/a b&$(bad)", "K7M2QX");
    assert!(
        quoted.contains("curl -fsSL 'https://example.test/a b&$(bad)'/install-node.sh"),
        "{quoted}"
    );
}
