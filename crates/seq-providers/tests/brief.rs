//! The walk-away run (plan slice 3): a brief (an MD file's text) and a project folder go to one agent session, the turn runs to
//! its end (with the turn guard), and one report comes out. Against fake-claude, which answers every prompt with `got: <text>`.
use async_trait::async_trait;
use seq_providers::brief::{
    brief_prompt, brief_prompt_with_skills, report_md, run_brief, run_prompt,
};
use seq_providers::failover::Host;
use seq_providers::test_support::isolated;
use seq_providers::{AccountEnv, Decision, Session, SessionSpec};
use sequence_core::failover::Candidate;
use std::path::{Path, PathBuf};

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

struct Quiet;
#[async_trait]
impl Host for Quiet {
    async fn open(&self, _a: &str, _p: &Path) -> Result<Box<dyn Session>, String> {
        Err("no second session".into())
    }
    async fn approve(&self, _t: &str, _i: serde_json::Value) -> Decision {
        Decision::Allow
    }
    fn account_id(&self, a: &str) -> String {
        format!("acc_{a}")
    }
    async fn candidates(&self, _c: &str) -> Vec<Candidate> {
        vec![]
    }
}

async fn session(tag: &str) -> (Box<dyn Session>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("seqp-brief-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let account = AccountEnv {
        account_id: "acc_claude".into(),
        provider: "claude".into(),
        config_dir: dir.clone(),
        env: vec![(
            "CLAUDE_CONFIG_DIR".into(),
            dir.to_string_lossy().into_owned(),
        )]
        .into(),
    };
    (
        seq_providers::open(isolated(SessionSpec::new(bin("fake-claude"), account)))
            .await
            .unwrap(),
        dir,
    )
}

#[test]
fn the_prompt_is_the_brief_and_the_folder_and_nothing_else() {
    let p = brief_prompt("# Goal\nShip the thing.", Path::new("/work/site")).unwrap();
    assert!(p.contains("Ship the thing.") && p.contains("/work/site"));
    assert!(
        p.len() < "# Goal\nShip the thing.".len() + 400,
        "no rules text: {p}"
    );
    assert!(
        brief_prompt("   \n", Path::new("/work/site")).is_err(),
        "an empty brief is refused"
    );
}

#[tokio::test]
async fn a_brief_runs_to_its_end_and_leaves_one_report() {
    let (s, dir) = session("run").await;
    let project = Path::new("/work/site");
    let out = run_brief(&Quiet, s, "claude", "Fix the footer.", project)
        .await
        .unwrap();
    assert!(
        out.reply.contains("Fix the footer."),
        "the agent got the brief: {}",
        out.reply
    );
    assert!(!out.stopped);
    let md = report_md("claude", project, &out);
    assert!(md.starts_with("# Brief report"));
    assert!(md.contains("finished") && md.contains("Fix the footer."));
    assert!(!md.contains('\u{b7}'));
    let _ = std::fs::remove_dir_all(dir);
}

fn skill(root: &Path, dir: &str, body: &str) {
    let d = root.join(".claude/skills").join(dir);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("SKILL.md"),
        format!("---\nname: {dir}\ndescription: d\n---\n{body}\n"),
    )
    .unwrap();
}

fn skills_project(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("seqp-skills-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (d, b) in [
        ("alpha", "ALPHA-TEXT"),
        ("beta", "BETA-TEXT"),
        ("gamma", "GAMMA-TEXT"),
    ] {
        skill(&root, d, b);
    }
    root
}

#[tokio::test]
async fn a_loadout_puts_only_its_skills_in_the_prompt_the_agent_gets() {
    let root = skills_project("load");
    let names = vec!["alpha".to_string(), "beta".to_string()];
    let prompt = brief_prompt_with_skills("Fix the footer.", &root, &names, None).unwrap();
    let (s, dir) = session("skills").await;
    let out = run_prompt(&Quiet, s, "claude", &prompt).await;
    assert!(
        out.reply.contains("ALPHA-TEXT") && out.reply.contains("BETA-TEXT"),
        "{}",
        out.reply
    );
    assert!(
        !out.reply.contains("GAMMA-TEXT") && !out.reply.contains("gamma"),
        "{}",
        out.reply
    );
    assert!(out.reply.contains("Fix the footer."));
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_profile_without_a_loadout_gets_the_prompt_it_always_did() {
    let root = skills_project("none");
    let plain = brief_prompt("Fix the footer.", &root).unwrap();
    assert_eq!(
        brief_prompt_with_skills("Fix the footer.", &root, &[], None).unwrap(),
        plain
    );
    assert!(!plain.contains("ALPHA-TEXT"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_loadout_over_the_cap_gives_names_and_paths_only() {
    let root = skills_project("cap");
    skill(&root, "huge", &"x".repeat(70 * 1024));
    let names = vec!["alpha".to_string(), "huge".to_string()];
    let p = brief_prompt_with_skills("Go.", &root, &names, None).unwrap();
    assert!(
        !p.contains("ALPHA-TEXT") && !p.contains("xxxx"),
        "no text over the cap"
    );
    for n in ["alpha", "huge"] {
        assert!(
            p.contains(
                // One component per join: the brief prints native separators, so ".claude/skills" never matched on Windows.
                &root
                    .join(".claude")
                    .join("skills")
                    .join(n)
                    .join("SKILL.md")
                    .display()
                    .to_string()
            ),
            "{p}"
        );
    }
    assert!(!p.contains("beta"));
    let _ = std::fs::remove_dir_all(root);
}
