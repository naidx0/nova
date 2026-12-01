//! Typed notes and secrets (nightly ticket 50, P1): when the person saves a note they typed (Remember, the Rules page) and
//! it holds a secret, the app warns at save and the person picks Remove secret (the text with the existing `[redacted]`
//! marker) or Keep as typed. The detector is the one agent-written notes use (`proof::redact`, ticket 25) minus email
//! addresses: a client's address in a note is on purpose. Nothing here rewrites a note the person did not choose to change.
//!
//! Every secret below is an obviously fake test value.
use sequence_core::proof::{redact, redact_secrets, scan_secrets};
use sequence_core::Store;

const FAKE_KEY: &str = "sk-test-0000000000000000";
const FAKE_GH: &str = "ghp_FAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKE";

fn typed() -> String {
    format!("Deploy with {FAKE_KEY} then mail ann@example.com")
}

fn body_of(s: &Store, key: &str) -> String {
    s.recall("", 50)
        .unwrap()
        .into_iter()
        .find(|m| m.key == key)
        .unwrap_or_else(|| panic!("note {key} was stored"))
        .body
}

#[test]
fn the_scan_finds_a_key_and_cleans_it_with_the_existing_marker() {
    let scan = scan_secrets(&typed());
    assert_eq!(scan.count, 1);
    assert_eq!(
        scan.cleaned,
        "Deploy with [redacted] then mail ann@example.com"
    );
}

#[test]
fn an_email_address_alone_is_not_a_secret() {
    let text = "Client is ann@example.com, call her on Monday";
    let scan = scan_secrets(text);
    assert_eq!(scan.count, 0);
    assert_eq!(scan.cleaned, text);
    // Agent notes still lose the address: the secrets-only detector is the narrower one.
    assert!(!redact(text).contains("ann@example.com"));
    assert_eq!(redact_secrets(text), text);
}

#[test]
fn a_note_without_secrets_comes_back_byte_for_byte() {
    for text in [
        "Plain note",
        "  padded\r\n\ttabbed  \n",
        "The token budget is 4000 and the password policy lives in Settings",
        "",
    ] {
        let scan = scan_secrets(text);
        assert_eq!(scan.count, 0, "{text:?}");
        assert_eq!(scan.cleaned, text);
    }
}

#[test]
fn it_counts_each_secret_and_each_shape() {
    let text = format!("a {FAKE_KEY} b {FAKE_GH} c DB_PASSWORD=hunter2fake d");
    let scan = scan_secrets(&text);
    assert_eq!(scan.count, 3);
    assert_eq!(
        scan.cleaned,
        "a [redacted] b [redacted] c DB_PASSWORD=[redacted] d"
    );
    let pem = "-----BEGIN RSA PRIVATE KEY-----\nMIIFAKE\n-----END RSA PRIVATE KEY-----";
    assert_eq!(scan_secrets(pem).count, 1);
}

#[test]
fn a_marker_the_person_already_typed_is_not_counted() {
    let scan = scan_secrets("the key was [redacted] last week");
    assert_eq!(scan.count, 0);
}

/// Detector reuse: the secrets-only scan finds exactly what the agent-note detector finds, and the only difference between
/// the two is the email pass. Derived from one list of shapes, so a shape added to `proof` shows here once listed there.
#[test]
fn it_is_the_agent_note_detector_without_the_email_pass() {
    let shapes = [
        FAKE_KEY,
        FAKE_GH,
        "sk-ant-api03-FAKEFAKEFAKEFAKEFAKE",
        "github_pat_FAKEFAKEFAKEFAKEFAKEFAKE",
        "xoxb-0000000000-FAKE",
        "AKIAFAKEFAKEFAKEFAKE",
        "eyJFAKEFAKEFAKE.eyJFAKEFAKEFAKE.FAKEFAKEFAKE",
        "api_key: fakefake123",
        "--password=hunter2fake",
        "client_secret=\"fakefake123\"",
    ];
    for s in shapes {
        let text = format!("x {s} y");
        let scan = scan_secrets(&text);
        // No email in the sample: both detectors give one answer.
        assert_eq!(scan.cleaned, redact(&text), "{s}");
        assert_eq!(scan.cleaned, redact_secrets(&text), "{s}");
        assert_eq!(scan.count, 1, "{s}");
        // With an address beside it: the address is the only difference.
        let both = format!("{text} ann@example.com");
        assert_eq!(redact(&scan_secrets(&both).cleaned), redact(&both), "{s}");
        assert!(
            scan_secrets(&both).cleaned.contains("ann@example.com"),
            "{s}"
        );
    }
}

#[test]
fn remove_secret_stores_the_cleaned_text_and_keep_stores_it_as_typed() {
    let s = Store::memory_db().unwrap();
    let text = typed();
    // Remove secret: what the warning offers is what is stored, the rest of the sentence untouched.
    s.remember("workspace", "removed", &scan_secrets(&text).cleaned, "you")
        .unwrap();
    assert_eq!(
        body_of(&s, "removed"),
        "Deploy with [redacted] then mail ann@example.com"
    );
    // Keep as typed: the save is exactly what the person typed. The store never rewrites a typed note by itself.
    s.remember("workspace", "kept", &text, "you").unwrap();
    assert_eq!(body_of(&s, "kept"), text);
}
