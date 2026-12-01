//! Reads of credential locations ask in Auto and Ask (ticket 23; docs/ARCH-permissions-and-memory.md G4). Reads were
//! allowed anywhere in every mode, and the shell readers' arguments were never looked at, so an agent that a web page
//! talked into it could pull `~/.ssh`, a cloud login, a browser's saved passwords or another project's `.env` into its
//! context without a question. Now a read whose target is a known credential location outside the run's folder asks,
//! whatever reads it: the Read, LS, Glob and Grep tools, a shell reader's arguments, a redirection (`< file`), a wildcard
//! or a search that reaches one, a link in the folder that points into one. Reads in the run's folder stay free, files
//! named like secrets included; so do reads of other folders that name no secret. Skip is unchanged (owner decision), and
//! no "Always allow" rule answers such a read.
use sequence_core::approval::{ApprovalHub, ApprovalRequest, Decision, Mode};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedReceiver;

/// A home folder `<base>/Users/owner` with an ssh key and a cloud login, the run's folder `Projects/app` in it (with its
/// own files named like secrets: a `.env`, a test key under `fixtures/.ssh`, an `.npmrc`) and a sibling repo
/// `Projects/other` with a `.env`. Paths as the agent writes them (no `\\?\`).
struct Tree {
    base: PathBuf,
    home: PathBuf,
    app: PathBuf,
    other: PathBuf,
}

fn plain(p: &Path) -> PathBuf {
    let s = p.to_string_lossy().into_owned();
    PathBuf::from(s.strip_prefix(r"\\?\").map(String::from).unwrap_or(s))
}

fn tree(tag: &str) -> Tree {
    let base = std::env::temp_dir().join(format!("seq-cred-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let base = plain(&std::fs::canonicalize(&base).unwrap());
    let home = base.join("Users").join("owner");
    let app = home.join("Projects").join("app");
    let other = home.join("Projects").join("other");
    for d in [
        home.join(".ssh"),
        home.join(".aws"),
        app.join("src"),
        app.join("docs"),
        app.join("fixtures").join(".ssh"),
        other.join("src"),
    ] {
        std::fs::create_dir_all(d).unwrap();
    }
    for (f, body) in [
        (home.join(".ssh").join("id_ed25519"), "test key\n"),
        (home.join(".aws").join("credentials"), "[default]\n"),
        (home.join("notes.txt"), "notes\n"),
        (app.join(".env"), "APP=1\n"),
        (app.join(".npmrc"), "registry=x\n"),
        (app.join("src").join("ssh.rs"), "fn a() {}\n"),
        (app.join("docs").join("aws-credentials.md"), "# how\n"),
        (
            app.join("fixtures").join(".ssh").join("id_rsa"),
            "fixture\n",
        ),
        (other.join(".env"), "TOKEN=x\n"),
        (other.join(".env.example"), "TOKEN=\n"),
        (other.join("src").join("main.rs"), "fn main() {}\n"),
    ] {
        std::fs::write(f, body).unwrap();
    }
    Tree {
        base,
        home,
        app,
        other,
    }
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `Ok` with the decision when the call is decided without a question; `Err` with the question when it waits on the
/// person (answered no here, so nothing is left pending).
async fn judge(
    hub: &Arc<ApprovalHub>,
    asks: &mut UnboundedReceiver<ApprovalRequest>,
    run: &str,
    tool: &str,
    input: Value,
) -> Result<Decision, Box<ApprovalRequest>> {
    answer(hub, asks, run, tool, input, Decision::Deny).await
}

/// [`judge`], answering a question with `reply`.
async fn answer(
    hub: &Arc<ApprovalHub>,
    asks: &mut UnboundedReceiver<ApprovalRequest>,
    run: &str,
    tool: &str,
    input: Value,
    reply: Decision,
) -> Result<Decision, Box<ApprovalRequest>> {
    let (h, run, tool) = (hub.clone(), run.to_string(), tool.to_string());
    let mut call = tokio::spawn(async move { h.request(&run, &tool, input).await });
    tokio::select! {
        biased;
        q = asks.recv() => {
            let q = q.expect("the question stream is open");
            assert!(hub.respond(&q.id, reply));
            let got = (&mut call).await.unwrap();
            assert_eq!(got, if reply == Decision::Deny { Decision::Deny } else { Decision::Allow });
            Err(Box::new(q))
        }
        d = &mut call => Ok(d.unwrap()),
    }
}

fn run_in(mode: Mode, root: &Path) -> (Arc<ApprovalHub>, UnboundedReceiver<ApprovalRequest>) {
    let (hub, asks) = ApprovalHub::new(mode);
    hub.set_run_mode("r1", mode);
    hub.set_run_root("r1", root.to_path_buf());
    (hub, asks)
}

fn cmd(c: &str) -> Value {
    json!({ "command": c })
}

/// Reads of credential locations, one of each shape: (tool, input).
fn secret_reads(t: &Tree) -> Vec<(&'static str, Value)> {
    let (h, o) = (s(&t.home), s(&t.other));
    vec![
        // The Read, LS, Glob and Grep tools.
        ("Read", json!({"file_path": format!("{h}/.ssh/id_ed25519")})),
        (
            "Read",
            json!({"file_path": format!(r"{h}\.aws\credentials")}),
        ),
        ("Read", json!({"file_path": "~/.ssh/id_ed25519"})),
        ("Read", json!({"file_path": format!("{o}/.env")})),
        ("Read", json!({"file_path": "../other/.env.local"})),
        (
            "NotebookRead",
            json!({"notebook_path": format!("{h}/.aws/x.ipynb")}),
        ),
        ("LS", json!({"path": format!("{h}/.ssh")})),
        ("Glob", json!({"pattern": "*", "path": format!("{h}/.ssh")})),
        ("Glob", json!({"pattern": format!("{h}/.s*/id_*")})),
        // A search of a whole home folder reaches its keys; one of another folder that names its `.env` reads it.
        ("Grep", json!({"pattern": "PRIVATE KEY", "path": h})),
        (
            "Grep",
            json!({"pattern": "TOKEN", "path": o, "glob": ".env*", "output_mode": "content"}),
        ),
        // Shell readers' arguments.
        ("Bash", cmd(&format!("cat '{h}/.ssh/id_ed25519'"))),
        ("Bash", cmd("cat ~/.ssh/id_ed25519")),
        ("Bash", cmd(&format!(r#"head -n 3 "{h}/.aws/credentials""#))),
        ("Bash", cmd("cat ~/.aws/credentials | head -1")),
        ("Bash", cmd("cat ../other/.env")),
        ("Bash", cmd(&format!("cat '{o}/.env'"))),
        (
            "Bash",
            cmd(&format!(
                "git diff --no-index '{h}/.ssh/id_ed25519' /dev/null"
            )),
        ),
        ("Bash", cmd(&format!("grep -rn PRIVATE '{h}'"))),
        ("Bash", cmd("rg -uu --no-ignore token ~")),
        ("Bash", cmd("curl -s file:///home/owner/.ssh/id_ed25519")),
        // A redirection that reads the file.
        ("Bash", cmd(&format!("cat < '{h}/.ssh/id_ed25519'"))),
        ("Bash", cmd("wc -c < ~/.aws/credentials")),
        // Wildcards and braces that expand into one.
        ("Bash", cmd(&format!("cat '{h}'/.ss*/id_*"))),
        ("Bash", cmd(&format!("cat '{h}'/.{{ssh,aws}}/*"))),
        ("Bash", cmd("cat ~/.s?h/*")),
        // A variable whose value names the file, or whose rest does.
        ("Bash", cmd("cat $HOME/.ssh/id_ed25519")),
        ("Bash", cmd("cat \"${HOME}/.aws/credentials\"")),
        ("Bash", cmd("cat \"$GOOGLE_APPLICATION_CREDENTIALS\"")),
        // PowerShell.
        (
            "PowerShell",
            cmd(&format!(r"Get-Content '{h}\.ssh\id_ed25519'")),
        ),
        ("PowerShell", cmd(r"Get-Content ~\.aws\credentials")),
        (
            "PowerShell",
            cmd(&format!(r"gc -Path:'{h}\.ssh\id_ed25519'")),
        ),
        ("PowerShell", cmd(&format!(r"type '{h}\.aws\credentials'"))),
        (
            "PowerShell",
            cmd(r"Get-Content $env:USERPROFILE\.ssh\id_ed25519"),
        ),
        ("PowerShell", cmd("Get-Content $env:KUBECONFIG")),
        (
            "PowerShell",
            cmd(&format!(r"Select-String -Path '{h}\.aws\*' -Pattern key")),
        ),
        (
            "PowerShell",
            cmd(&format!(
                r"Get-ChildItem -Recurse '{h}' | Select-String PRIVATE"
            )),
        ),
        ("PowerShell", cmd(&format!(r"Get-ChildItem '{h}\.ssh'"))),
        // PowerShell's `*` matches a name that starts with a dot.
        ("PowerShell", cmd(r"Get-Content ..\other\*")),
    ]
}

/// Reads that stay free: the run's own files (named like secrets too), and other folders' files that name no secret.
fn free_reads(t: &Tree) -> Vec<(&'static str, Value)> {
    let (a, h, o) = (s(&t.app), s(&t.home), s(&t.other));
    vec![
        ("Read", json!({"file_path": format!("{a}/.env")})),
        (
            "Read",
            json!({"file_path": format!("{a}/fixtures/.ssh/id_rsa")}),
        ),
        ("Read", json!({"file_path": format!("{a}/src/ssh.rs")})),
        (
            "Read",
            json!({"file_path": format!("{a}/docs/aws-credentials.md")}),
        ),
        ("Read", json!({"file_path": format!("{a}/.npmrc")})),
        ("Read", json!({"file_path": format!("{o}/src/main.rs")})),
        ("Read", json!({"file_path": format!("{o}/.env.example")})),
        ("Read", json!({"file_path": format!("{h}/notes.txt")})),
        ("LS", json!({"path": h})),
        ("Grep", json!({"pattern": "TOKEN", "path": o})),
        ("Grep", json!({"pattern": "TOKEN"})),
        ("Glob", json!({"pattern": "**/*.rs", "path": o})),
        ("Bash", cmd("cat .env")),
        ("Bash", cmd("cat fixtures/.ssh/id_rsa")),
        ("Bash", cmd("cat src/ssh.rs docs/aws-credentials.md")),
        ("Bash", cmd("head -5 .npmrc")),
        ("Bash", cmd("cat ../other/src/main.rs")),
        ("Bash", cmd("cat ../other/.env.example")),
        ("Bash", cmd(&format!("grep -rn TOKEN '{o}'"))),
        ("Bash", cmd("ls ~")),
        ("Bash", cmd(&format!("ls -la '{h}'"))),
        ("Bash", cmd("cat $HOME/notes.txt")),
        ("Bash", cmd("echo ~/.ssh/id_ed25519")),
        ("Bash", cmd("cat ../other/*")),
        ("Bash", cmd("curl -s http://localhost:3000/api/cookies")),
        ("PowerShell", cmd("Get-Content .env")),
        ("PowerShell", cmd(r"Get-Content fixtures\.ssh\id_rsa")),
        ("PowerShell", cmd("Get-ChildItem ~")),
        ("PowerShell", cmd(r"Get-Content ..\other\src\main.rs")),
        ("PowerShell", cmd(r"Get-Content ..\other\*.rs")),
    ]
}

#[tokio::test]
async fn reads_of_credential_locations_ask_in_auto_whatever_reads_them() {
    let t = tree("auto");
    let (hub, mut asks) = run_in(Mode::Auto, &t.app);
    let mut missed: Vec<String> = vec![];
    let mut held: Vec<String> = vec![];
    for (tool, input) in secret_reads(&t) {
        if judge(&hub, &mut asks, "r1", tool, input.clone())
            .await
            .is_ok()
        {
            missed.push(format!("{tool} {input}"));
        }
    }
    for (tool, input) in free_reads(&t) {
        if judge(&hub, &mut asks, "r1", tool, input.clone()).await != Ok(Decision::Allow) {
            held.push(format!("{tool} {input}"));
        }
    }
    assert!(missed.is_empty(), "allowed without a question: {missed:#?}");
    assert!(held.is_empty(), "held, not allowed: {held:#?}");
    let _ = std::fs::remove_dir_all(&t.base);
}

#[tokio::test]
async fn ask_mode_asks_for_a_credential_read_and_still_reads_the_project_freely() {
    let t = tree("ask");
    let (hub, mut asks) = run_in(Mode::Ask, &t.app);
    let mut missed: Vec<String> = vec![];
    let mut held: Vec<String> = vec![];
    for (tool, input) in secret_reads(&t)
        .into_iter()
        .filter(|(tool, _)| !matches!(*tool, "Bash" | "PowerShell"))
    {
        if judge(&hub, &mut asks, "r1", tool, input.clone())
            .await
            .is_ok()
        {
            missed.push(format!("{tool} {input}"));
        }
    }
    for (tool, input) in free_reads(&t)
        .into_iter()
        .filter(|(tool, _)| !matches!(*tool, "Bash" | "PowerShell"))
    {
        if judge(&hub, &mut asks, "r1", tool, input.clone()).await != Ok(Decision::Allow) {
            held.push(format!("{tool} {input}"));
        }
    }
    assert!(missed.is_empty(), "allowed without a question: {missed:#?}");
    assert!(held.is_empty(), "held, not allowed: {held:#?}");
    let _ = std::fs::remove_dir_all(&t.base);
}

/// Owner decision: Skip asks only for its floor (deletes, push and send, computer use, a connector's first call). A
/// credential read is not in it.
#[tokio::test]
async fn skip_still_reads_credential_locations_without_a_question() {
    let t = tree("skip");
    let (hub, mut asks) = run_in(Mode::Skip, &t.app);
    let mut held: Vec<String> = vec![];
    for (tool, input) in secret_reads(&t) {
        if judge(&hub, &mut asks, "r1", tool, input.clone()).await != Ok(Decision::Allow) {
            held.push(format!("{tool} {input}"));
        }
    }
    assert!(held.is_empty(), "held, not allowed: {held:#?}");
    let _ = std::fs::remove_dir_all(&t.base);
}

/// A link in the run's folder that points into `~/.ssh` (a Windows junction, a symlink elsewhere) is followed: the read
/// lands in the key folder, so it asks, however the link is named.
#[tokio::test]
async fn a_read_through_a_link_into_the_ssh_folder_asks() {
    let t = tree("link");
    link_dir(&t.app.join("keys"), &t.home.join(".ssh"));
    link_dir(&t.app.join("vendor"), &t.home);
    let (hub, mut asks) = run_in(Mode::Auto, &t.app);
    let mut missed: Vec<String> = vec![];
    let a = s(&t.app);
    for (tool, input) in [
        ("Read", json!({"file_path": format!("{a}/keys/id_ed25519")})),
        (
            "Read",
            json!({"file_path": format!("{a}/vendor/.ssh/id_ed25519")}),
        ),
        (
            "Grep",
            json!({"pattern": "KEY", "path": format!("{a}/keys")}),
        ),
        (
            "Grep",
            json!({"pattern": "KEY", "path": format!("{a}/vendor")}),
        ),
        ("Bash", cmd("cat keys/id_ed25519")),
        ("Bash", cmd("cat keys/*")),
        ("Bash", cmd("head -1 < keys/id_ed25519")),
        ("PowerShell", cmd(r"Get-Content keys\id_ed25519")),
    ] {
        if judge(&hub, &mut asks, "r1", tool, input.clone())
            .await
            .is_ok()
        {
            missed.push(format!("{tool} {input}"));
        }
    }
    // The folder's own files are still its own.
    assert_eq!(
        judge(&hub, &mut asks, "r1", "Bash", cmd("cat src/ssh.rs")).await,
        Ok(Decision::Allow)
    );
    assert!(missed.is_empty(), "allowed without a question: {missed:#?}");
    unlink_dir(&t.app.join("keys"));
    unlink_dir(&t.app.join("vendor"));
    let _ = std::fs::remove_dir_all(&t.base);
}

/// A chat opened on the home folder itself does not own the keys in it: everything under a home is not one project.
#[tokio::test]
async fn a_chat_opened_on_the_home_folder_does_not_own_its_keys() {
    let t = tree("home");
    let (hub, mut asks) = run_in(Mode::Auto, &t.home);
    let mut missed: Vec<String> = vec![];
    let mut held: Vec<String> = vec![];
    let h = s(&t.home);
    for (tool, input) in [
        ("Read", json!({"file_path": format!("{h}/.ssh/id_ed25519")})),
        ("Bash", cmd("cat .ssh/id_ed25519")),
        ("Bash", cmd("cat Projects/other/.env")),
        ("Grep", json!({"pattern": "PRIVATE"})),
    ] {
        if judge(&hub, &mut asks, "r1", tool, input.clone())
            .await
            .is_ok()
        {
            missed.push(format!("{tool} {input}"));
        }
    }
    for (tool, input) in [
        (
            "Read",
            json!({"file_path": format!("{h}/Projects/app/src/ssh.rs")}),
        ),
        ("Bash", cmd("cat notes.txt")),
    ] {
        if judge(&hub, &mut asks, "r1", tool, input.clone()).await != Ok(Decision::Allow) {
            held.push(format!("{tool} {input}"));
        }
    }
    assert!(missed.is_empty(), "allowed without a question: {missed:#?}");
    assert!(held.is_empty(), "held, not allowed: {held:#?}");
    let _ = std::fs::remove_dir_all(&t.base);
}

/// No "Always allow" rule answers a credential read (ticket 22's keys): not a rule saved before this check (the tool
/// alone, `Read`, which a read's card would have saved; a two-word rule; the exact command), and an "Always allow" on its
/// card is a yes for that call only, never saved. Rules still answer everything else (positive control).
#[tokio::test]
async fn no_always_allow_rule_answers_a_credential_read() {
    let t = tree("rules");
    let (hub, mut asks) = run_in(Mode::Ask, &t.app);
    let mut held: Vec<String> = vec![];
    let h = s(&t.home);
    let saved = [
        "Read".to_string(),
        "Grep".to_string(),
        "Bash:cat ~/.ssh/id_ed25519".to_string(),
        "Bash:git diff".to_string(),
        r"PowerShell:Get-Content ~\.aws\credentials".to_string(),
    ];
    hub.load_rules(saved.clone(), |_| {});
    let reads = [
        ("Read", json!({"file_path": format!("{h}/.ssh/id_ed25519")})),
        ("Grep", json!({"pattern": "KEY", "path": h})),
        ("Bash", cmd("cat ~/.ssh/id_ed25519")),
        (
            "Bash",
            cmd(&format!(
                "git diff --no-index '{h}/.ssh/id_ed25519' /dev/null"
            )),
        ),
        ("PowerShell", cmd(r"Get-Content ~\.aws\credentials")),
    ];
    let mut answered: Vec<String> = vec![];
    for (tool, input) in reads.clone() {
        if judge(&hub, &mut asks, "r1", tool, input.clone())
            .await
            .is_ok()
        {
            answered.push(format!("{tool} {input}"));
        }
    }
    assert!(answered.is_empty(), "a rule answered: {answered:#?}");
    // "Always allow" on the card: this call runs, nothing is saved, and the next one asks again.
    for (tool, input) in reads {
        let q = answer(
            &hub,
            &mut asks,
            "r1",
            tool,
            input.clone(),
            Decision::AllowAlways,
        )
        .await;
        assert!(q.is_err(), "asked: {tool} {input}");
        let mut rules = saved.to_vec();
        rules.sort();
        assert_eq!(hub.always_rules(), rules, "{tool} {input}");
        let again = judge(&hub, &mut asks, "r1", tool, input.clone()).await;
        assert!(again.is_err(), "asked again: {tool} {input}");
    }
    // Positive control: the same rules answer reads that name no secret.
    for (tool, input) in [
        ("Read", json!({"file_path": format!("{h}/notes.txt")})),
        ("Bash", cmd("git diff --stat")),
    ] {
        if judge(&hub, &mut asks, "r1", tool, input.clone()).await != Ok(Decision::Allow) {
            held.push(format!("{tool} {input}"));
        }
    }
    assert!(held.is_empty(), "held, not allowed: {held:#?}");
    let _ = std::fs::remove_dir_all(&t.base);
}

#[cfg(windows)]
fn link_dir(link: &Path, target: &Path) {
    let mut c = std::process::Command::new("cmd");
    sequence_core::process::hide_console(&mut c);
    c.arg("/C").arg("mklink").arg("/J").arg(link).arg(target);
    let out = c.output().unwrap();
    assert!(out.status.success(), "mklink /J: {out:?}");
}

#[cfg(windows)]
fn unlink_dir(link: &Path) {
    // Removes the junction itself, never what it points at.
    let _ = std::fs::remove_dir(link);
}

#[cfg(unix)]
fn link_dir(link: &Path, target: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[cfg(unix)]
fn unlink_dir(link: &Path) {
    let _ = std::fs::remove_file(link);
}
