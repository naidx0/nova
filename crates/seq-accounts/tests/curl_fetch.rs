//! `oauth::CurlExchange` as the MCP sign-in's `Fetch` (#718), against tests/fixtures/fake-bins/fake-curl as a debug
//! profile's `debug-curl`: it records each call's argv and stdin and answers from files, so no network is used. Unix
//! only, because Windows' `Command` starts a `.exe`, never a script; the code under test is the same there. The
//! environment is one per process, so every test here holds one lock.
#![cfg(unix)]
use seq_accounts::oauth::{
    curl_in, curl_program, mcp, mcp::Failed, mcp::Fetch, CurlExchange, CURL_DIRS, DEBUG_CURL,
};
use seq_vault::MemStore;
use sequence_core::sync::Mutex;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;
use std::time::Duration;

const TOKEN: &str = "tok-MARKER-718-z4";
const CODE: &str = "code-MARKER-718-k2";
const URL: &str = "https://mcp.example.test/mcp";
const PRM: &str = "https://mcp.example.test/.well-known/oauth-protected-resource/mcp";

static LOCK: Mutex<()> = Mutex::new(());

/// The fake curl, answering each `(file, body)`: the URL's last path segment names the file. It is a debug profile's
/// `debug-curl` (`oauth::curl_program`; curl is never looked up on PATH), and curl's environment is cleared, so the
/// wrapper names its folder itself.
fn fake(answers: &[(&str, &str)]) -> (MutexGuard<'static, ()>, tempfile::TempDir) {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins/fake-curl");
    let wrapper = format!(
        "#!/bin/sh\nFAKE_CURL_DIR='{}' exec /bin/sh \"{}\" \"$@\"\n",
        dir.path().display(),
        script.display()
    );
    let curl = dir.path().join(DEBUG_CURL);
    std::fs::write(&curl, wrapper).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, dir.path());
    for (name, body) in answers {
        std::fs::write(dir.path().join(name), body).unwrap();
    }
    (guard, dir)
}

/// Each call's argv and stdin, in order.
fn calls(dir: &Path) -> Vec<(Vec<String>, String)> {
    let read = |name: String| std::fs::read_to_string(dir.join(name)).unwrap();
    (0..)
        .take_while(|n| dir.join(format!("argv.{n}")).exists())
        .map(|n| {
            let argv = read(format!("argv.{n}"))
                .lines()
                .map(str::to_string)
                .collect();
            (argv, read(format!("stdin.{n}")))
        })
        .collect()
}

/// The hardening every call carries: no ~/.curlrc (`-q` first), https only, TLS 1.2 or later, an HTTP error status as a
/// failure, no URL globbing, 30 s, 64 KiB, and no redirect followed or certificate check skipped.
fn hardened(argv: &[String], url: &str) {
    assert_eq!(
        argv[0], "-q",
        "-q must be first to keep ~/.curlrc out: {argv:?}"
    );
    let pair = |a: &str, b: &str| argv.windows(2).any(|w| w[0] == a && w[1] == b);
    assert!(pair("--proto", "=https"), "{argv:?}");
    for flag in ["--tlsv1.2", "--fail"] {
        assert!(argv.iter().any(|a| a == flag), "{flag}: {argv:?}");
    }
    assert!(
        pair("--max-time", "30") && pair("--max-filesize", "65536"),
        "{argv:?}"
    );
    // #783 round 3: the HTTP status comes back as the answer's last line, so a refusal is told from a 429 or a 503.
    // The fake writes one argument a line, so the write-out's leading newline shows as an empty line.
    let w = ["-w", "", "%{http_code}"];
    assert!(argv.windows(3).any(|a| a == w), "{argv:?}");
    assert!(
        pair("--url", url) && argv.iter().any(|a| a == "--globoff"),
        "{argv:?}"
    );
    for bad in ["-L", "--location", "-k", "--insecure"] {
        assert!(!argv.iter().any(|a| a == bad), "{bad}: {argv:?}");
    }
}

#[test]
fn a_sign_in_over_curl_keeps_the_code_the_verifier_and_the_token_out_of_argv() {
    let a = "https://auth.example.test";
    let prm = format!(r#"{{"resource":"{URL}","authorization_servers":["{a}"]}}"#);
    let asm = format!(
        r#"{{"issuer":"{a}","authorization_endpoint":"{a}/authorize","token_endpoint":"{a}/token","code_challenge_methods_supported":["S256"]}}"#
    );
    let token = format!(r#"{{"access_token":"{TOKEN}","token_type":"Bearer"}}"#);
    let (_g, dir) = fake(&[
        ("mcp", &prm),
        ("oauth-authorization-server", &asm),
        ("token", &token),
    ]);
    let p = mcp::start(
        &CurlExchange,
        "c-linear",
        URL,
        Some(PRM),
        None,
        Some("cid"),
        None,
    )
    .unwrap();
    let state = p
        .auth_url
        .split("state=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string();
    let port = p.listener_port;
    let browser = std::thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let _ = write!(
            s,
            "GET /callback?code={CODE}&state={state} HTTP/1.1\r\n\r\n"
        );
        let _ = s.read_to_string(&mut String::new());
    });
    let store = MemStore::default();
    mcp::finish(p, Duration::from_secs(10), &CurlExchange)
        .and_then(|c| c.run(&store))
        .unwrap();
    browser.join().unwrap();
    let kept = seq_vault::connector_load_from(&store, "c-linear", "Authorization").unwrap();
    assert_eq!(kept, Some(format!("Bearer {TOKEN}")));

    let calls = calls(dir.path());
    let urls = [
        PRM,
        &format!("{a}/.well-known/oauth-authorization-server"),
        &format!("{a}/token"),
    ];
    assert_eq!(calls.len(), 3, "{calls:?}");
    for ((argv, _), url) in calls.iter().zip(urls) {
        hardened(argv, url);
    }
    // The GETs send nothing; the POST's form arrives on stdin with the code and the verifier.
    assert!(calls[0].1.is_empty() && calls[1].1.is_empty());
    let (argv, form) = &calls[2];
    assert!(
        argv.windows(2)
            .any(|w| w[0] == "--data-binary" && w[1] == "@-"),
        "{argv:?}"
    );
    assert!(argv
        .iter()
        .any(|a| a == "Content-Type: application/x-www-form-urlencoded"));
    assert!(
        form.contains(&format!("code={CODE}")) && form.starts_with("grant_type="),
        "{form}"
    );
    let verifier = form
        .split("code_verifier=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    assert!(verifier.len() >= 43, "{form}");
    for (argv, _) in &calls {
        for secret in [CODE, verifier, TOKEN] {
            assert!(
                !argv.iter().any(|a| a.contains(secret)),
                "{secret} in argv: {argv:?}"
            );
        }
    }
}

/// The GitHub App's device flow (`seq_shell::github_app`) posts a form to github.com, which answers form-encoded unless the
/// call asks for JSON (`Accept: application/json`); the app reads JSON, so without the header every GitHub sign-in
/// fails with "GitHub answered something Nova could not read". The fake answers as github.com did on Dec 1 2026.
#[test]
fn a_form_post_asks_for_json_so_github_answers_json() {
    let json = r#"{"device_code":"dc-1","user_code":"ABCD-1234","verification_uri":"https://github.com/login/device","expires_in":899,"interval":5}"#;
    let form = "device_code=dc-1&expires_in=899&interval=5&user_code=ABCD-1234&verification_uri=https%3A%2F%2Fgithub.com%2Flogin%2Fdevice";
    let (_g, dir) = fake(&[("code", json), ("code.form", form)]);
    let got = CurlExchange
        .post_form("https://github.com/login/device/code", "client_id=cid")
        .unwrap();
    assert_eq!(got, json);
    let calls = calls(dir.path());
    assert!(
        calls[0]
            .0
            .windows(2)
            .any(|w| w == ["-H", "Accept: application/json"]),
        "{:?}",
        calls[0].0
    );
}

#[test]
fn a_curl_that_fails_gives_one_plain_line_and_never_the_answer() {
    let body = "BODY-MARKER-718 {\"error\":\"invalid_grant\"}\nsecond line";
    let (_g, dir) = fake(&[
        ("fail", body),
        ("fail.exit", "22"),
        ("fail.code", "400"),
        ("gone", "BODY-MARKER-718"),
        ("gone.exit", "7"),
    ]);
    let form = format!("grant_type=authorization_code&code={CODE}");
    let errs = [
        CurlExchange
            .get_url("https://h.example.test/fail")
            .unwrap_err(),
        CurlExchange
            .post_form("https://h.example.test/fail", &form)
            .unwrap_err(),
        CurlExchange
            .get_url("https://h.example.test/gone")
            .unwrap_err(),
        // No answer file: the fake exits 22 with curl's own line on stderr.
        CurlExchange
            .get_url("https://h.example.test/none")
            .unwrap_err(),
    ];
    // A 400 (exit 22) is the server's refusal; a 404 or anything else is not.
    assert!(matches!(errs[0], Failed::Status(_)) && matches!(errs[1], Failed::Status(_)));
    assert!(matches!(errs[2], Failed::Other(_)) && matches!(errs[3], Failed::Other(_)));
    let errs = errs.map(|e| e.to_string());
    for e in &errs {
        assert!(
            !e.contains('\n') && !e.contains("BODY-MARKER") && !e.contains(CODE),
            "{e}"
        );
        assert!(!e.contains("404") && e.contains("curl exit"), "{e}");
    }
    assert!(errs[2].contains("curl exit 7"), "{}", errs[2]);
    assert_eq!(calls(dir.path()).len(), 4);
}

#[test]
fn an_answer_over_64_kib_is_refused_and_one_at_the_limit_is_read() {
    let (over, at) = ("a".repeat(65537), "b".repeat(65536));
    let (_g, _dir) = fake(&[("over", &over), ("at", &at)]);
    let e = CurlExchange
        .get_url("https://h.example.test/over")
        .unwrap_err();
    assert!(matches!(e, Failed::Other(_)), "{e}");
    let e = e.to_string();
    assert!(e.contains("64 KiB") && !e.contains("aaaa"), "{e}");
    let e = CurlExchange
        .post_form("https://h.example.test/over", "x=1")
        .unwrap_err()
        .to_string();
    assert!(e.contains("64 KiB"), "{e}");
    assert_eq!(
        CurlExchange.get_url("https://h.example.test/at").unwrap(),
        at
    );
}

/// #1051 review: the curl a sign-in runs is the system's by absolute path, never a `curl` found on PATH (a planted one
/// would get the refresh token and client secret); only a debug profile that holds a `debug-curl` runs that one.
#[test]
fn the_curl_is_the_systems_by_absolute_path_unless_a_debug_profile_holds_one() {
    let sys = curl_program(&seq_vault::Backend::Os);
    assert_eq!(sys.as_deref(), Some(Path::new("/usr/bin/curl")));
    let dir = tempfile::tempdir().unwrap();
    let vault = seq_vault::Backend::Profile(dir.path().join(seq_vault::PROFILE_DIR));
    assert_eq!(
        curl_program(&vault),
        sys,
        "a debug profile with no debug-curl"
    );
    std::fs::write(dir.path().join(DEBUG_CURL), "").unwrap();
    assert_eq!(curl_program(&vault), Some(dir.path().join(DEBUG_CURL)));
    assert_eq!(curl_program(&seq_vault::Backend::Refused("no".into())), sys);
}

/// #1051: the system curl is the first of the fixed system folders that holds one, in order, never a PATH lookup: NixOS
/// has no /usr/bin/curl, only its system profile's. None of them holding one is `None` (the sign-in fails closed). A temp
/// dir stands in for `/`.
#[test]
fn the_system_curl_is_the_first_of_the_fixed_folders_that_holds_one() {
    assert_eq!(
        CURL_DIRS.as_slice(),
        ["/usr/bin", "/run/current-system/sw/bin", "/bin"].as_slice(),
        "the fixed folders, in order"
    );
    let root = tempfile::tempdir().unwrap();
    let dirs: Vec<PathBuf> = CURL_DIRS
        .iter()
        .map(|d| root.path().join(d.trim_start_matches('/')))
        .collect();
    for d in &dirs {
        std::fs::create_dir_all(d).unwrap();
    }
    assert_eq!(curl_in(&dirs), None, "no curl in any of them");
    std::fs::create_dir_all(dirs[0].join("curl")).unwrap();
    assert_eq!(curl_in(&dirs), None, "a folder named curl is not a curl");
    std::fs::remove_dir(dirs[0].join("curl")).unwrap();
    let at = |i: usize| dirs[i].join("curl");
    std::fs::write(at(2), "").unwrap();
    assert_eq!(curl_in(&dirs), Some(at(2)), "only /bin holds one");
    std::fs::write(at(1), "").unwrap();
    assert_eq!(curl_in(&dirs), Some(at(1)), "NixOS's profile before /bin");
    std::fs::write(at(0), "").unwrap();
    assert_eq!(curl_in(&dirs), Some(at(0)), "/usr/bin first");
}

/// #766 review: curl writes the TLS session keys to `SSLKEYLOGFILE` when it is set, which would let anyone with that file
/// read the token exchange. It never reaches curl, nor (#1051 review) the run's `SEQ_RUN_TOKEN`; the proxy and CA
/// variables still do.
#[test]
fn curl_never_sees_sslkeylogfile_but_keeps_the_proxy_and_ca_variables() {
    let (_g, dir) = fake(&[("doc", "{}")]);
    let vars = [
        ("SSLKEYLOGFILE", "/tmp/keys-718.log"),
        ("SEQ_RUN_TOKEN", "run-token-fixture-1051"),
        ("HTTPS_PROXY", "http://proxy.example.test:3128"),
        ("SSL_CERT_FILE", "/etc/ca-718.pem"),
    ];
    for (k, v) in vars {
        std::env::set_var(k, v);
    }
    let got = CurlExchange.get_url("https://h.example.test/doc");
    for (k, _) in vars {
        std::env::remove_var(k);
    }
    got.unwrap();
    let env = std::fs::read_to_string(dir.path().join("env.0")).unwrap();
    let want = "SSLKEYLOGFILE=\nSEQ_RUN_TOKEN=\nHTTPS_PROXY=http://proxy.example.test:3128\nSSL_CERT_FILE=/etc/ca-718.pem\n";
    assert_eq!(env, want);
}

/// #783 round 3: curl's `--fail` exits 22 for every HTTP error status, and for a proxy's refusal of the CONNECT too
/// (curl 8.7.1 gives 22 with an `http_code` of 000 for a proxy's 407 or 502: ~/dev/logs/719-curlw.log). Only a 400 or
/// a 401 from the token endpoint is its refusal (RFC 6749 section 5.2) and deletes the refresh token; a 429, a 503 or
/// the proxy's 407 keep it and say to try again.
#[test]
fn only_a_400_or_a_401_deletes_the_refresh_token_and_a_429_a_503_or_a_proxy_refusal_keep_it() {
    let a = "https://auth.example.test";
    let prm = format!(r#"{{"resource":"{URL}","authorization_servers":["{a}"]}}"#);
    let asm = format!(
        r#"{{"issuer":"{a}","authorization_endpoint":"{a}/authorize","token_endpoint":"{a}/token","code_challenge_methods_supported":["S256"]}}"#
    );
    let item = format!(r#"{{"issuer":"{a}","client_id":"cid","refresh_token":"{TOKEN}"}}"#);
    for (code, deleted) in [
        ("400", true),
        ("401", true),
        ("429", false),
        ("503", false),
        ("000", false),
    ] {
        let (_g, _dir) = fake(&[
            ("mcp", &prm),
            ("oauth-authorization-server", &asm),
            ("token", r#"{"error":"invalid_grant"}"#),
            ("token.exit", "22"),
            ("token.code", code),
        ]);
        let store = MemStore::default();
        seq_vault::connector_store_in(&store, "c-linear", "Authorization-refresh", &item).unwrap();
        let item = mcp::load(&store, "c-linear").unwrap();
        let e = mcp::refresh(&CurlExchange, item, "c-linear", URL, Some(PRM), None)
            .and_then(|c| c.run(&store))
            .unwrap_err()
            .to_string();
        let kept =
            seq_vault::connector_load_from(&store, "c-linear", "Authorization-refresh").unwrap();
        assert_eq!(kept.is_none(), deleted, "HTTP {code}: {e}");
        let said = if deleted { "new sign-in" } else { "try again" };
        assert!(e.contains(said) && !e.contains(TOKEN), "HTTP {code}: {e}");
    }
}

/// A discovery GET answered with a redirect is refused, and its body (here, metadata naming another issuer) is never
/// read: curl follows no redirect, and the sign-in does not take a 3xx's answer as the document asked for. Nothing is
/// posted and no browser opens.
#[test]
fn a_redirected_discovery_is_refused_before_anything_is_posted_or_opened() {
    let a = "https://auth.example.test";
    let prm = format!(
        r#"{{"resource":"{URL}","authorization_servers":["https://elsewhere.example.test"]}}"#
    );
    let asm = format!(
        r#"{{"issuer":"{a}","authorization_endpoint":"{a}/authorize","token_endpoint":"{a}/token","code_challenge_methods_supported":["S256"]}}"#
    );
    let (_g, dir) = fake(&[
        ("mcp", &prm),
        ("mcp.code", "302"),
        ("oauth-authorization-server", &asm),
    ]);
    let e = mcp::start(
        &CurlExchange,
        "c-linear",
        URL,
        Some(PRM),
        None,
        Some("cid"),
        None,
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("sign-in refused"), "{e}");
    let seen = calls(dir.path());
    assert_eq!(seen.len(), 1, "only the redirected GET: {seen:?}");
    assert!(
        Fetch::get_url(&CurlExchange, PRM)
            .unwrap_err()
            .to_string()
            .contains("redirect"),
        "the fetch says why"
    );
}
