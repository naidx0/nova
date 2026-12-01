//! Review 1084 (ticket 1063): written from the done-when before reading the builder's tests.
//! The toast line is always a plain sentence; raw text goes whole into the detail.

use nova_data::{plain_error, PLAIN_ERROR};

fn raw(m: &str) {
    let (line, detail) = plain_error(m);
    assert_eq!(line, PLAIN_ERROR, "raw text must not reach the line: {m:?}");
    assert_eq!(detail.as_deref(), Some(m), "the detail keeps the raw text whole: {m:?}");
}

fn kept(m: &str) {
    let (line, detail) = plain_error(m);
    assert_eq!(line, m, "an honest sentence stays as it is: {m:?}");
    assert_eq!(detail, None, "{m:?}");
}

#[test]
fn raw_database_and_os_errors_go_to_the_detail() {
    for m in [
        "unable to open database file",
        "attempt to write a readonly database",
        "Error code 14: unable to open database file",
        "/Users/devuser/Library/Application Support/nova/store.db",
        "~/Library/nova/store.db",
        "C:/Users/pcuser/store.db",
        "C:\\Users\\pcuser\\store.db",
        "No such file or directory (os error 2)",
        "Permission denied (os error 13)",
        "Io error: Permission denied (os error 13)",
        "Failed to open /Users/devuser/x.db: Permission denied",
        "store: no such column: thread_id",
        "UNIQUE constraint failed: teammates.id",
        "database is locked",
        "SELECT id FROM tickets WHERE id = ?",
        "  unable to open database file",
        "",
    ] {
        raw(m);
    }
}

#[test]
fn honest_sentences_stay_on_the_line() {
    for m in [
        "A teammate is already called @iris.",
        "@iris is already a teammate.",
        "Only a queued ticket moves to Later.",
        "Select a ticket from the list.",
        "Update the setting first.",
        "Write something first, then turn it into tickets.",
        "Keep at least one ticket.",
    ] {
        kept(m);
    }
}

/// Regressions found by deriving the callers' messages (expected RED on b6cee5cdf). Each is an honest refusal a
/// real flow toasts through `plain_error`, which now reads "Something went wrong reading your data.":
/// - Settings > Where > Add a sandbox (where_.rs:270 -> backend::fail): crates/core/src/sandboxes.rs:168, :354.
/// - Settings > People/Devices, join by code (people.rs:111 -> fail, which keeps only `.0`, so the reason is lost
///   entirely): crates/seq-shell/src/peers/commands.rs:823, :831; crates/seq-peer/src/iroh.rs:1254.
/// - Peer chat, share a picked file (chat/peer.rs:727, `.0` only): crates/seq-shell/src/peers/ops.rs:1165.
#[test]
fn honest_refusals_from_real_flows_stay_on_the_line() {
    for m in [
        "There is no folder /Users/devuser/code/app on this computer.",
        "There is no folder ~/code/app on this computer.",
        "local is what this computer is called here; choose another name.",
        "the code's maker did not answer: is their app open?",
        "nobody answered at this code: check it, or ask for a new one",
        "that type of file cannot be shared",
    ] {
        kept(m);
    }
}
