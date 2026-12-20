//! The workspace contract's where-you-are block over ACP (slice W6): a session gets the stable rules and
//! the card once, on its first prompt; a card that changed is sent again alone — the rules never are —
//! and a new session gets the whole block again. The fake ACP agent echoes every prompt back ("got:
//! <text>"), so the sent text is what the chat shows. No real CLI, account or network.
use seq_providers::{acp, AccountEnv, AgentEvent, Session, SessionSpec, WhereBlock};
use sequence_core::sync::Mutex;
use sequence_core::whereami::RULES;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("seqp-where-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn account(d: &TempDir) -> AccountEnv {
    AccountEnv {
        account_id: "acc_gemini".into(),
        provider: "gemini".into(),
        config_dir: d.0.clone(),
        env: vec![("HOME".into(), d.0.to_string_lossy().into())].into(),
    }
}

async fn until(s: &mut dyn Session, stop: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
    let mut seen = vec![];
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(60), s.events().recv())
            .await
            .expect("timed out waiting for event")
            .expect("event stream closed");
        let done = stop(&ev);
        seen.push(ev);
        if done {
            return seen;
        }
    }
}

fn text(evs: &[AgentEvent]) -> String {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::Text { delta, .. } => Some(delta.as_str()),
            _ => None,
        })
        .collect()
}

fn is_done(e: &AgentEvent) -> bool {
    matches!(e, AgentEvent::Done { .. })
}

const CARD: &str = "Where you are:\n- workspace: Alpha\n- place: chat \"x\"\n";

/// The block a run's source gives, as `whereami::where_you_are` returns it: the rules, a blank line,
/// the card.
fn block(card: &str) -> String {
    format!("{RULES}\n\n{card}")
}

fn spec(d: &TempDir, source: WhereBlock) -> SessionSpec {
    let mut spec = SessionSpec::new(bin("fake-acp"), account(d));
    spec.where_block = Some(source);
    spec
}

fn fixed(card: &'static str) -> WhereBlock {
    Arc::new(move || Some(block(card)))
}

#[tokio::test]
async fn block_sent_once_per_session() {
    let d = TempDir::new("once");
    let mut s = acp::AcpSession::start(spec(&d, fixed(CARD))).await.unwrap();
    s.prompt("first ask").await.unwrap();
    let first = text(&until(&mut s, is_done).await);
    s.prompt("second ask").await.unwrap();
    let second = text(&until(&mut s, is_done).await);
    s.prompt("third ask").await.unwrap();
    let third = text(&until(&mut s, is_done).await);
    assert!(first.contains(RULES), "the first prompt carries the rules");
    assert!(first.contains("- workspace: Alpha"), "{first}");
    assert_eq!(
        format!("{first}{second}{third}")
            .matches("How work shows here:")
            .count(),
        1,
        "the rules reach the agent exactly once"
    );
    assert!(
        !second.contains("Where you are") && !third.contains("Where you are"),
        "the card is not repeated while it is the same"
    );
    s.close().await;
}

#[tokio::test]
async fn second_prompt_carries_no_block() {
    let d = TempDir::new("second");
    let mut s = acp::AcpSession::start(spec(&d, fixed(CARD))).await.unwrap();
    s.prompt("one").await.unwrap();
    until(&mut s, is_done).await;
    s.prompt("two").await.unwrap();
    let second = text(&until(&mut s, is_done).await);
    assert!(second.contains("got: two"), "{second}");
    assert!(!second.contains("Where you are"), "no card: {second}");
    assert!(
        !second.contains("How work shows here"),
        "no rules: {second}"
    );
    s.close().await;
}

#[tokio::test]
async fn changed_card_is_resent_without_the_rules() {
    let d = TempDir::new("changed");
    let card = Arc::new(Mutex::new(
        "Where you are:\n- workspace: Alpha\n".to_string(),
    ));
    let source = {
        let card = card.clone();
        Arc::new(move || Some(block(&card.lock().unwrap())))
    };
    let mut s = acp::AcpSession::start(spec(&d, source)).await.unwrap();
    s.prompt("one").await.unwrap();
    let first = text(&until(&mut s, is_done).await);
    assert!(first.contains("- workspace: Alpha"), "{first}");
    *card.lock().unwrap() = "Where you are:\n- workspace: Beta\n".to_string();
    s.prompt("two").await.unwrap();
    let second = text(&until(&mut s, is_done).await);
    assert!(
        second.contains("- workspace: Beta"),
        "the changed card goes with the next prompt: {second}"
    );
    assert!(
        !second.contains("How work shows here"),
        "the stable rules are not sent again: {second}"
    );
    s.prompt("three").await.unwrap();
    let third = text(&until(&mut s, is_done).await);
    assert!(
        !third.contains("Where you are"),
        "an unchanged card is not sent again: {third}"
    );
    s.close().await;
}

#[tokio::test]
async fn a_new_session_gets_the_block_again() {
    let d = TempDir::new("again");
    let source = fixed(CARD);
    let mut s = acp::AcpSession::start(spec(&d, source.clone()))
        .await
        .unwrap();
    s.prompt("one").await.unwrap();
    let first = text(&until(&mut s, is_done).await);
    assert!(first.contains("How work shows here"), "{first}");
    s.close().await;
    let mut s = acp::AcpSession::start(spec(&d, source)).await.unwrap();
    s.prompt("two").await.unwrap();
    let second = text(&until(&mut s, is_done).await);
    assert!(
        second.contains("How work shows here"),
        "the new session gets the whole block again: {second}"
    );
    assert!(second.contains("- workspace: Alpha"), "{second}");
    s.close().await;
}

/// The agent's own command goes out as written, first prompt of a fresh session or of a loaded one: nothing in front of
/// it. What was owed (the notice, the rules and card) rides on the next ordinary prompt.
#[tokio::test]
async fn a_command_goes_first_as_written_and_the_block_waits_for_the_next_prompt() {
    for loaded in [false, true] {
        let d = TempDir::new(if loaded { "cmd-load" } else { "cmd-new" });
        let mut spec = spec(&d, fixed(CARD));
        spec.instructions = Some("NOTICE-TEXT".into());
        if loaded {
            spec.resume = Some("acp-old".into());
            spec.account.env = vec![
                ("HOME".into(), d.0.to_string_lossy().into()),
                ("FAKE_ACP_LOAD".into(), "1".into()),
            ]
            .into();
        }
        let mut s = acp::AcpSession::start(spec).await.unwrap();
        s.prompt_as_written("/review the branch").await.unwrap();
        let first = text(&until(&mut s, is_done).await);
        assert!(
            first.contains("got: /review the branch"),
            "{loaded}: as written: {first}"
        );
        assert!(
            !first.contains("How work shows here") && !first.contains("<sequence>"),
            "{loaded}: {first}"
        );
        s.prompt("and then this").await.unwrap();
        let next = text(&until(&mut s, is_done).await);
        assert!(
            next.contains(RULES) && next.contains("- workspace: Alpha"),
            "{loaded}: the block, owed: {next}"
        );
        assert_eq!(
            next.contains("NOTICE-TEXT"),
            !loaded,
            "{loaded}: the notice, owed to a session it did not resume: {next}"
        );
        s.close().await;
    }
}
