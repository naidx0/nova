//! 878: what an imported session may not bring in. Every folder here is a throwaway home with made-up sessions and
//! made-up key-shaped strings built at run time; nothing of this computer's own agents is read.
use sequence_core::history_import::{import_sessions, Imported};
use sequence_core::proof::{keep_output, redact_secrets, REDACTED};
use sequence_core::setup_import::Source;
use sequence_core::Store;
use serde_json::json;
use std::path::{Path, PathBuf};

const ID_A: &str = "0b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f";
#[cfg(unix)]
const ID_B: &str = "1c7a5d3f-2b3c-4d5e-9fa0-1b2c3d4e5f60";
#[cfg(unix)]
const OUTSIDE: &str = "OUTSIDE-SENTINEL-878";

fn home(tag: &str) -> tempfile::TempDir {
    let prefix = format!("seq-878-{tag}-");
    tempfile::Builder::new().prefix(&prefix).tempdir().unwrap()
}

fn put(at: PathBuf, text: &str) -> PathBuf {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(&at, text).unwrap();
    at
}

/// One Claude Code session: the person's prompt and the agent's reply.
fn session(asked: &str, replied: &str) -> String {
    let user = json!({"type": "user", "cwd": "/Users/sam/app", "timestamp": "2026-03-04T10:00:00Z",
        "message": {"content": asked}});
    let agent = json!({"type": "assistant", "cwd": "/Users/sam/app", "timestamp": "2026-03-04T10:00:05Z",
        "message": {"role": "assistant", "content": [{"type": "text", "text": replied}]}});
    format!("{user}\n{agent}\n")
}

fn claude_file(claude: &Path, project: &str, id: &str) -> PathBuf {
    claude.join(format!("projects/{project}/{id}.jsonl"))
}

fn did(added: usize, skipped_existing: usize, failed: usize) -> Imported {
    Imported {
        added,
        skipped_existing,
        failed,
    }
}

/// Every title, preview and message body the store holds, one per line.
fn shown(store: &Store) -> String {
    let mut all = String::new();
    for t in store.threads().unwrap() {
        all += &format!("{}\n{}\n", t.title, t.preview.unwrap_or_default());
        for m in store.messages(t.id, 0, 1000).unwrap() {
            all += &format!("{}\n", m.body);
        }
    }
    all
}

// ---------- Redaction: the shapes 878 lists, each through a whole import ----------

/// `n` made-up letters and digits.
fn body(n: usize) -> String {
    "aB3dE6gH9jKmN2pQ".repeat(4)[..n].to_string()
}

/// `secret` typed in a prompt and repeated in the reply. The stored turns are what the run log keeps of the same text
/// ([`keep_output`]), and no title, preview or turn holds any six characters of `hidden` in a row.
fn imports_hidden(tag: &str, secret: &str, hidden: &str) {
    let home = home(tag);
    let claude = home.path().join(".claude");
    let asked = format!("Deploy with {secret}");
    let replied = format!("Done, I used {secret}");
    put(
        claude_file(&claude, "-Users-sam-app", ID_A),
        &session(&asked, &replied),
    );
    let store = Store::open(home.path().join("sequence.db")).unwrap();
    assert_eq!(
        import_sessions(&store, Source::Claude, &claude).unwrap(),
        did(1, 0, 0)
    );
    let threads = store.threads().unwrap();
    let bodies = store.messages(threads[0].id, 0, 1000).unwrap();
    let bodies: Vec<String> = bodies.into_iter().map(|m| m.body).collect();
    assert_eq!(
        bodies,
        [keep_output(&asked), keep_output(&replied)],
        "an imported turn is stored as the run log keeps the same text"
    );
    let all = shown(&store);
    for part in hidden.as_bytes().windows(6) {
        let part = std::str::from_utf8(part).unwrap();
        assert!(
            !all.contains(part),
            "{part:?} of the key survives in {all:?}"
        );
    }
    assert_eq!(threads[0].title, format!("Deploy with {REDACTED}"));
    assert_eq!(
        threads[0].preview,
        Some(format!("Done, I used {REDACTED}")),
        "the words around the key are kept"
    );
}

macro_rules! a_key_is_hidden {
    ($($name:ident: $prefix:expr, $n:expr;)*) => {$(
        #[test]
        fn $name() {
            let hidden = body($n);
            imports_hidden(stringify!($name), &format!("{}{hidden}", $prefix), &hidden);
        }
    )*};
}

// Lengths are the shortest each provider issues (gitleaks: gitlab-pat, stripe-access-token, huggingface-organization-
// api-token; Google's OAuth access tokens start `ya29.`).
a_key_is_hidden! {
    an_imported_gitlab_token_is_stored_redacted: "glpat-", 20;
    an_imported_stripe_live_key_is_stored_redacted: ["sk", "live", ""].join("_"), 24;
    an_imported_stripe_restricted_live_key_is_stored_redacted: ["rk", "live", ""].join("_"), 24;
    an_imported_google_oauth_access_token_is_stored_redacted: "ya29.", 40;
    an_imported_hugging_face_org_token_is_stored_redacted: "api_org_", 34;
}

/// A private key pasted with the dashes after its BEGIN label cut off, and no END line.
#[test]
fn an_imported_private_key_whose_begin_line_lost_its_dashes_is_stored_redacted() {
    let hidden = format!("b3BlbnNz{}", body(40));
    let key = format!("-----BEGIN OPENSSH PRIVATE KEY\n{hidden}\n{hidden}");
    imports_hidden("pem", &key, &hidden);
}

/// The control: a body one short of the provider's length is not a key, and the words stay as they were typed.
#[test]
fn a_key_prefix_with_too_short_a_body_is_left_as_typed() {
    for (prefix, n) in [("glpat-", 19), ("ya29.", 19), ("api_org_", 33)] {
        let text = format!("see {prefix}{} here", body(n));
        assert_eq!(redact_secrets(&text), text);
    }
    let prose = "The file starts with -----BEGIN OPENSSH PRIVATE KEY and then the key itself.";
    assert_eq!(redact_secrets(prose), prose);
}

// ---------- The walk: no link is followed out of the agent's folder ----------

#[cfg(unix)]
mod walk {
    use super::*;
    use sequence_core::history_import::{read_session, session_count, session_files};
    use std::os::unix::fs::symlink;

    /// The agent's `projects` folder is a link out of its folder: nothing behind it is imported, listed or counted.
    #[test]
    fn a_session_folder_that_is_a_link_out_of_the_agents_folder_is_not_walked() {
        let home = home("folder-link");
        let claude = home.path().join(".claude");
        let outside = home.path().join("outside");
        put(
            outside.join(format!("-Users-sam-app/{ID_A}.jsonl")),
            &session(OUTSIDE, "ok"),
        );
        std::fs::create_dir_all(&claude).unwrap();
        symlink(&outside, claude.join("projects")).unwrap();
        let store = Store::open(home.path().join("sequence.db")).unwrap();
        assert_eq!(
            import_sessions(&store, Source::Claude, &claude).unwrap(),
            did(0, 0, 0),
            "nothing behind the link is imported"
        );
        assert_eq!(shown(&store), "");
        assert_eq!(
            session_files(Source::Claude, &claude),
            Vec::<PathBuf>::new()
        );
        assert_eq!(session_count(Source::Claude, &claude), 0);
    }

    /// A home with one real session, and a project folder beside it that is a link to a folder outside the agent's.
    fn linked_project(tag: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let home = home(tag);
        let claude = home.path().join(".claude");
        put(
            claude_file(&claude, "-Users-sam-app", ID_A),
            &session("Real question", "Real answer"),
        );
        let outside = home.path().join("outside/-Users-sam-other");
        put(
            outside.join(format!("{ID_B}.jsonl")),
            &session(OUTSIDE, "ok"),
        );
        symlink(&outside, claude.join("projects/-Users-sam-other")).unwrap();
        (home, claude, outside)
    }

    #[test]
    fn a_project_folder_that_is_a_link_is_not_walked_and_the_session_beside_it_comes_in() {
        let (home, claude, _outside) = linked_project("project-link");
        let store = Store::open(home.path().join("sequence.db")).unwrap();
        assert_eq!(
            import_sessions(&store, Source::Claude, &claude).unwrap(),
            did(1, 0, 0)
        );
        let all = shown(&store);
        assert!(
            all.contains("Real answer") && !all.contains(OUTSIDE),
            "{all}"
        );
    }

    /// What a folder swapped for a link after the listing leads to: the session's path runs through a link. The open
    /// goes down from the agent's folder one handle at a time and refuses it. The control: the same file under its
    /// own folders is read.
    #[test]
    fn a_session_whose_folder_became_a_link_is_refused_when_it_is_opened() {
        let (_home, claude, outside) = linked_project("open-claude");
        let through = claude_file(&claude, "-Users-sam-other", ID_B);
        assert_eq!(read_session(Source::Claude, &through), Err("link"));
        let real = read_session(Source::Claude, &outside.join(format!("{ID_B}.jsonl")));
        assert_eq!(real.unwrap().unwrap().lines[0].text, OUTSIDE);
    }

    /// The same for Codex, whose rollouts sit under year, month and day folders: the month is the link.
    #[test]
    fn a_rollout_whose_date_folder_became_a_link_is_refused_when_it_is_opened() {
        let home = home("open-codex");
        let codex = home.path().join(".codex");
        let rollout = format!(
            "{}\n{}\n",
            json!({"timestamp": "2026-03-05T09:00:00Z", "type": "session_meta", "payload": {"id": "x", "cwd": "/Users/sam/app"}}),
            json!({"timestamp": "2026-03-05T09:00:01Z", "type": "event_msg", "payload": {"type": "user_message", "message": OUTSIDE}})
        );
        let name = format!("05/rollout-2026-03-05T09-00-00-{ID_A}.jsonl");
        let real = put(home.path().join("a/b/c/elsewhere").join(&name), &rollout);
        std::fs::create_dir_all(codex.join("sessions/2026")).unwrap();
        symlink(
            home.path().join("a/b/c/elsewhere"),
            codex.join("sessions/2026/03"),
        )
        .unwrap();
        let through = codex.join("sessions/2026/03").join(&name);
        assert_eq!(read_session(Source::Codex, &through), Err("link"));
        assert!(read_session(Source::Codex, &real).unwrap().is_some());
        assert_eq!(session_count(Source::Codex, &codex), 0);
    }

    /// A session's file replaced by a link to a file outside: refused, counted failed and never as imported, and its
    /// text stays out. The session beside it still comes in.
    #[test]
    fn a_session_file_replaced_by_a_link_is_refused_and_not_counted_as_imported() {
        let home = home("file-link");
        let claude = home.path().join(".claude");
        put(
            claude_file(&claude, "-Users-sam-app", ID_A),
            &session("Real question", "Real answer"),
        );
        let swapped = put(
            claude_file(&claude, "-Users-sam-app", ID_B),
            &session("Second question", "Second answer"),
        );
        let outside = put(home.path().join("outside.jsonl"), &session(OUTSIDE, "ok"));
        std::fs::remove_file(&swapped).unwrap();
        symlink(&outside, &swapped).unwrap();
        let store = Store::open(home.path().join("sequence.db")).unwrap();
        assert_eq!(
            import_sessions(&store, Source::Claude, &claude).unwrap(),
            did(1, 0, 1)
        );
        assert_eq!(session_count(Source::Claude, &claude), 1);
        assert_eq!(read_session(Source::Claude, &swapped), Err("link"));
        let all = shown(&store);
        assert!(
            all.contains("Real answer") && !all.contains(OUTSIDE),
            "{all}"
        );
    }

    /// The control for the whole walk: the agent's folder itself may be a link (a dotfiles setup), and its sessions
    /// still come in.
    #[test]
    fn the_agents_folder_itself_may_be_a_link() {
        let home = home("root-link");
        let kept = home.path().join("dotfiles/claude");
        put(
            claude_file(&kept, "-Users-sam-app", ID_A),
            &session("Real question", "Real answer"),
        );
        let claude = home.path().join(".claude");
        symlink(&kept, &claude).unwrap();
        let store = Store::open(home.path().join("sequence.db")).unwrap();
        assert_eq!(
            import_sessions(&store, Source::Claude, &claude).unwrap(),
            did(1, 0, 0)
        );
        assert!(shown(&store).contains("Real answer"));
    }
}
