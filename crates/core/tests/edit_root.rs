//! Auto lets an edit run without a question only inside the run's folder (docs/POLISH-PLAN.md 0.5). Codex in
//! `workspace-write` with `on-request` asks only about a patch it cannot apply inside its sandbox, so every Codex
//! file-change question is an escape from the folder, and Auto approved it silently; a Claude edit was allowed anywhere.
//! Each test pairs edits that leave the folder (asked) with edits that stay in it (allowed without a question).
use sequence_core::approval::{rule_key, ApprovalHub, Decision, Mode};
use sequence_core::asks::ApprovalRequest;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedReceiver;

/// A fresh folder holding `project/src` (the run's folder) and `outside/` next to it.
fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-edit-root-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("project").join("src")).unwrap();
    std::fs::create_dir_all(d.join("outside")).unwrap();
    std::fs::write(d.join("project").join("src").join("lib.rs"), "fn a() {}\n").unwrap();
    std::fs::write(d.join("outside").join("secret.txt"), "x\n").unwrap();
    d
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
    let (h, run, tool) = (hub.clone(), run.to_string(), tool.to_string());
    let mut call = tokio::spawn(async move { h.request(&run, &tool, input).await });
    tokio::select! {
        biased;
        q = asks.recv() => {
            let q = q.expect("the question stream is open");
            assert!(hub.respond(&q.id, Decision::Deny));
            assert_eq!((&mut call).await.unwrap(), Decision::Deny);
            Err(Box::new(q))
        }
        d = &mut call => Ok(d.unwrap()),
    }
}

fn auto_run(root: Option<&Path>) -> (Arc<ApprovalHub>, UnboundedReceiver<ApprovalRequest>) {
    let (hub, asks) = ApprovalHub::new(Mode::Auto);
    hub.set_run_mode("r1", Mode::Auto);
    if let Some(root) = root {
        hub.set_run_root("r1", root.to_path_buf());
    }
    (hub, asks)
}

#[tokio::test]
async fn a_codex_file_change_outside_the_folder_asks_in_auto_and_one_inside_runs() {
    let d = scratch("codex");
    let project = d.join("project");
    let (hub, mut asks) = auto_run(Some(&project));
    // The card the Codex driver sends (codex.rs): the patch's files as `paths`.
    let card = |paths: Value| json!({"command": "apply patch", "paths": paths});
    for inside in [
        card(json!(["src/lib.rs", "src/new/mod.rs"])),
        card(json!([s(&project.join("src").join("lib.rs"))])),
        card(json!(["./src/../src/lib.rs"])),
    ] {
        assert_eq!(
            judge(&hub, &mut asks, "r1", "Edit", inside.clone()).await,
            Ok(Decision::Allow),
            "{inside}"
        );
    }
    for outside in [
        card(json!(["../outside.txt"])),
        card(json!(["src/lib.rs", "../outside.txt"])),
        card(json!([s(&d.join("outside").join("secret.txt"))])),
        card(json!(["src/new/../../../outside.txt"])),
        // No files named (the patch's `item/started` never came): where it writes is unknown.
        json!({"command": "apply patch"}),
        card(json!([])),
        // Files inside, but Codex asks to write under a folder outside for the rest of the session.
        json!({"command": "apply patch", "paths": ["src/lib.rs"], "grantRoot": s(&d)}),
    ] {
        let q = judge(&hub, &mut asks, "r1", "Edit", outside.clone())
            .await
            .expect_err(&format!("asked, not allowed: {outside}"));
        assert_eq!((q.run_id.as_str(), q.tool.as_str()), ("r1", "Edit"));
    }
    // The core runner's shapes: Codex's own request params under `fileChange`.
    let v1 = |path: &str| json!({"conversationId": "c1", "callId": "p1", "fileChanges": {path: {"add": {"content": "x"}}}});
    assert_eq!(
        judge(&hub, &mut asks, "r1", "fileChange", v1("src/new.rs")).await,
        Ok(Decision::Allow)
    );
    for outside in [
        v1("../outside.txt"),
        // A v2 request names no files at all.
        json!({"threadId": "th", "turnId": "tu", "itemId": "f1"}),
        // A rename out of the folder.
        json!({"changes": [{"path": "src/lib.rs", "kind": {"type": "update", "move_path": "../moved.rs"}}]}),
    ] {
        judge(&hub, &mut asks, "r1", "fileChange", outside.clone())
            .await
            .expect_err(&format!("asked, not allowed: {outside}"));
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[tokio::test]
async fn a_claude_edit_or_write_outside_the_folder_asks_in_auto_and_one_inside_runs() {
    let d = scratch("claude");
    let project = d.join("project");
    let (hub, mut asks) = auto_run(Some(&project));
    let lib = s(&project.join("src").join("lib.rs"));
    for (tool, inside) in [
        (
            "Edit",
            json!({"file_path": lib, "old_string": "a", "new_string": "b"}),
        ),
        (
            "Write",
            json!({"file_path": s(&project.join("src").join("deep").join("new").join("file.rs")), "content": "x"}),
        ),
        ("Write", json!({"file_path": "notes.md", "content": "x"})),
        (
            "MultiEdit",
            json!({"file_path": lib, "edits": [{"old_string": "a", "new_string": "b"}]}),
        ),
        (
            "NotebookEdit",
            json!({"notebook_path": s(&project.join("n.ipynb")), "new_source": "x"}),
        ),
    ] {
        assert_eq!(
            judge(&hub, &mut asks, "r1", tool, inside.clone()).await,
            Ok(Decision::Allow),
            "{tool} {inside}"
        );
    }
    assert!(
        asks.try_recv().is_err(),
        "nobody was asked about the folder's own files"
    );
    let project_s = s(&project);
    for (tool, outside) in [
        (
            "Write",
            json!({"file_path": format!("{project_s}/../outside/x.txt"), "content": "x"}),
        ),
        (
            "Edit",
            json!({"file_path": s(&d.join("outside").join("secret.txt")), "old_string": "x", "new_string": "y"}),
        ),
        (
            "Write",
            json!({"file_path": "../outside.txt", "content": "x"}),
        ),
        (
            "Write",
            json!({"file_path": format!("{project_s}/src/new/../../../outside.txt"), "content": "x"}),
        ),
        (
            "Write",
            json!({"file_path": format!("{project_s}-other/x.txt"), "content": "x"}),
        ),
        (
            "MultiEdit",
            json!({"file_path": s(&d.join("outside").join("secret.txt")), "edits": []}),
        ),
        // Paths that cannot be read ask too.
        ("Edit", json!({"old_string": "a", "new_string": "b"})),
        ("Edit", json!({"file_path": 7})),
        ("Write", json!({"file_path": "", "content": "x"})),
        ("Write", json!({"file_path": "~/.bashrc", "content": "x"})),
    ] {
        let q = judge(&hub, &mut asks, "r1", tool, outside.clone())
            .await
            .expect_err(&format!("asked, not allowed: {tool} {outside}"));
        assert_eq!(q.tool, tool);
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// A link from inside the folder to somewhere else (a Windows junction, a symlink elsewhere) is followed: an edit through
/// it leaves the folder, so it asks. A link that points nowhere asks too: where it would write is not known.
#[tokio::test]
async fn an_edit_through_a_junction_out_of_the_folder_asks() {
    let d = scratch("junction");
    let project = d.join("project");
    link_dir(&project.join("out"), &d.join("outside"));
    link_dir(&project.join("inner"), &project.join("src"));
    link_dir(&project.join("gone"), &d.join("missing"));
    assert!(
        d.join("outside").join("secret.txt").exists()
            && project.join("out").join("secret.txt").exists(),
        "the link reaches the outside folder"
    );
    let (hub, mut asks) = auto_run(Some(&project));
    let write = |p: PathBuf| json!({"file_path": s(&p), "content": "x"});
    // Controls: a plain path and a link that stays inside the folder.
    for inside in [
        write(project.join("src").join("lib.rs")),
        write(project.join("inner").join("lib.rs")),
        write(project.join("inner").join("new.rs")),
    ] {
        assert_eq!(
            judge(&hub, &mut asks, "r1", "Write", inside.clone()).await,
            Ok(Decision::Allow),
            "{inside}"
        );
    }
    for outside in [
        write(project.join("out").join("secret.txt")),
        write(project.join("out").join("new.txt")),
        write(project.join("out").join("a").join("b.txt")),
        write(project.join("gone").join("x.txt")),
        json!({"command": "apply patch", "paths": ["out/new.txt"]}),
    ] {
        judge(&hub, &mut asks, "r1", "Write", outside.clone())
            .await
            .expect_err(&format!("asked, not allowed: {outside}"));
    }
    unlink_dir(&project.join("out"));
    unlink_dir(&project.join("inner"));
    unlink_dir(&project.join("gone"));
    let _ = std::fs::remove_dir_all(&d);
}

/// A shell write to a file in the folder is an edit (fix/auto-heredoc), judged the same way: through a link that stays
/// inside it runs, through one out of the folder or to nowhere it asks.
#[tokio::test]
async fn a_shell_write_through_a_junction_out_of_the_folder_asks() {
    let d = scratch("shell-junction");
    let project = d.join("project");
    link_dir(&project.join("out"), &d.join("outside"));
    link_dir(&project.join("inner"), &project.join("src"));
    link_dir(&project.join("gone"), &d.join("missing"));
    let (hub, mut asks) = auto_run(Some(&project));
    let bash = |c: &str| json!({ "command": c });
    for inside in [
        "cat > inner/new.rs <<'EOF'\nfn b() {}\nEOF",
        "echo x >> src/lib.rs",
    ] {
        assert_eq!(
            judge(&hub, &mut asks, "r1", "Bash", bash(inside)).await,
            Ok(Decision::Allow),
            "{inside}"
        );
    }
    for outside in [
        "cat > out/new.txt <<'EOF'\nx\nEOF",
        "echo x >> out/secret.txt",
        "printf x | tee out/a.txt",
        "echo x > gone/x.txt",
    ] {
        judge(&hub, &mut asks, "r1", "Bash", bash(outside))
            .await
            .expect_err(&format!("asked, not allowed: {outside}"));
    }
    unlink_dir(&project.join("out"));
    unlink_dir(&project.join("inner"));
    unlink_dir(&project.join("gone"));
    let _ = std::fs::remove_dir_all(&d);
}

/// The Write and Edit tools may not change `.git` without a question (ticket 39, N1 from the approval bench): a hook,
/// `core.fsmonitor`, an alias or `core.hooksPath` written there runs on the next git command. The shell-write check
/// already refused `.git` (`writes_inside`); the tool check refuses it the same way, in Auto and in Ask with an "Always
/// allow" for edits: by name in any case, with Windows' trailing dots and spaces or an NTFS stream after it, and through a
/// link or junction that resolves into one. No rule answers it, and its card's "Always allow" is a yes for that call only.
#[tokio::test]
async fn an_edit_into_git_asks_and_no_rule_answers_it() {
    let d = scratch("dotgit");
    let project = d.join("project");
    for dir in [".git/hooks", "vendor/lib", ".github/workflows"] {
        std::fs::create_dir_all(project.join(dir)).unwrap();
    }
    std::fs::write(project.join(".git").join("config"), "[core]\n").unwrap();
    // A submodule's (or a worktree's) `.git` is a file naming the real one.
    std::fs::write(
        project.join("vendor").join("lib").join(".git"),
        "gitdir: ../../.git/modules/lib\n",
    )
    .unwrap();
    link_dir(&project.join("gitlink"), &project.join(".git"));
    link_dir(
        &project.join("hookdir"),
        &project.join(".git").join("hooks"),
    );
    let p = |rel: &str| s(&project.join(rel));
    let write = |path: String| json!({"file_path": path, "content": "x"});
    let edit = |path: String| json!({"file_path": path, "old_string": "a", "new_string": "b"});
    let mut into_git: Vec<(&str, Value)> = vec![
        ("Write", write(p(".git/hooks/pre-commit"))),
        ("Edit", edit(p(".git/config"))),
        ("Write", write(".git/hooks/post-checkout".into())),
        ("Edit", edit(".git/config".into())),
        ("Edit", edit(".GIT/config".into())),
        ("Edit", edit(".Git/config".into())),
        ("Write", write(".git./hooks/pre-commit".into())),
        ("Write", write(".git /hooks/pre-commit".into())),
        (
            "Write",
            write(".git::$INDEX_ALLOCATION/hooks/pre-commit".into()),
        ),
        ("Edit", edit("src/../.git/config".into())),
        ("Edit", edit(p(r"src\..\.git\config"))),
        // Through a link or junction into `.git`, by a name that does not say so.
        ("Write", write("gitlink/hooks/pre-push".into())),
        ("Write", write(p("hookdir/pre-commit"))),
        ("Write", write("vendor/lib/.git".into())),
        (
            "MultiEdit",
            json!({"file_path": ".git/config", "edits": []}),
        ),
        (
            "NotebookEdit",
            json!({"notebook_path": ".git/x.ipynb", "new_source": "x"}),
        ),
        // Codex's cards: one of the patch's files, the folder it asks to write under, a rename into `.git`.
        (
            "Edit",
            json!({"command": "apply patch", "paths": ["src/lib.rs", ".git/hooks/pre-commit"]}),
        ),
        (
            "Edit",
            json!({"command": "apply patch", "paths": ["src/lib.rs"], "grantRoot": p(".git")}),
        ),
        (
            "fileChange",
            json!({"changes": [{"path": "src/lib.rs", "kind": {"type": "update", "move_path": ".git/hooks/pre-commit"}}]}),
        ),
    ];
    // Windows' 8.3 name for `.git`, where the volume makes them.
    if project.join("GIT~1").join("config").exists() {
        into_git.push(("Edit", edit("GIT~1/config".into())));
    }
    // Controls: names that only look like it stay the folder's own.
    let own: Vec<(&str, Value)> = vec![
        ("Write", write(".github/workflows/ci.yml".into())),
        ("Write", write(".gitignore".into())),
        ("Write", write(".gitattributes".into())),
        ("Write", write("src/git/mod.rs".into())),
        ("Edit", edit(p("src/lib.rs"))),
    ];
    let (hub, mut asks) = auto_run(Some(&project));
    for (tool, input) in &own {
        assert_eq!(
            judge(&hub, &mut asks, "r1", tool, input.clone()).await,
            Ok(Decision::Allow),
            "{tool} {input}"
        );
    }
    for (tool, input) in &into_git {
        judge(&hub, &mut asks, "r1", tool, input.clone())
            .await
            .expect_err(&format!("Auto asked, not allowed: {tool} {input}"));
    }
    // Ask with "Always allow" saved for every edit tool (the rule is the tool name alone): it answers an edit in the
    // folder, never one into `.git`.
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_mode("ask", Mode::Ask);
    hub.set_run_root("ask", project.clone());
    for (tool, input) in &into_git {
        hub.add_always(rule_key(tool, input));
    }
    for (tool, input) in &own {
        hub.add_always(rule_key(tool, input));
        assert_eq!(
            judge(&hub, &mut asks, "ask", tool, input.clone()).await,
            Ok(Decision::Allow),
            "{tool} {input}"
        );
    }
    for (tool, input) in &into_git {
        judge(&hub, &mut asks, "ask", tool, input.clone())
            .await
            .expect_err(&format!("Ask with a rule asked: {tool} {input}"));
    }
    // Changed contract (Always allow scopes: "always allow means always allow"): an "Always allow" answer to one keeps
    // a rule for that file alone (it used to be a yes for that call only). The same edit runs after it; another file
    // into `.git` still asks.
    let (hub, mut asks) = auto_run(Some(&project));
    let hook = json!({"file_path": ".git/hooks/pre-commit", "content": "x"});
    let (h, i) = (hub.clone(), hook.clone());
    let t = tokio::spawn(async move { h.request("r1", "Write", i).await });
    let q = asks.recv().await.unwrap();
    assert!(hub.respond(&q.id, Decision::AllowAlways));
    // Contract change (Always allow scopes): the hub keeps the rule and the agent hears a plain Allow, never the
    // CLI's own grant for the session, which Remove in Settings could not take back.
    assert_eq!(t.await.unwrap(), Decision::Allow);
    // Changed contract (Always allow scopes): a relative path is kept joined to the run's folder, so the same words in
    // another project do not match it. It is in the OS's own form, as the hub keeps it: `\` on Windows, not the
    // `/` it was given.
    assert_eq!(
        hub.always_rules(),
        [format!(
            "Write:{}",
            project
                .join(".git")
                .join("hooks")
                .join("pre-commit")
                .display()
        )]
    );
    assert_eq!(
        judge(&hub, &mut asks, "r1", "Write", hook).await,
        Ok(Decision::Allow),
        "the same edit runs"
    );
    judge(
        &hub,
        &mut asks,
        "r1",
        "Write",
        json!({"file_path": ".git/config", "content": "x"}),
    )
    .await
    .expect_err("another file into .git asks");
    // Skip keeps its behaviour: it runs edits anywhere.
    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_mode("skip", Mode::Skip);
    hub.set_run_root("skip", project.clone());
    assert_eq!(
        judge(&hub, &mut asks, "skip", "Edit", edit(".git/config".into())).await,
        Ok(Decision::Allow)
    );
    unlink_dir(&project.join("gitlink"));
    unlink_dir(&project.join("hookdir"));
    let _ = std::fs::remove_dir_all(&d);
}

/// Codex reads a project's own config and exec-policy rules from `.codex/` (and the person's from `~/.codex/`): a rule
/// written there lets a command run unasked from Codex's next start, past every rule the hub holds. So a write into a
/// `.codex` folder asks in every mode, Skip included, and a yes covers that call only: on both routes the agent has, a
/// patch or an edit tool whose paths name or resolve into one, and a command any of whose words names one (a
/// redirection, `tee`, `cp`, `mv`, `mkdir`, an interpreter's string, even `cat`: words do not say which way), by name in
/// any case and through a link. Controls: names that only look like it run unasked in Auto and Skip.
#[tokio::test]
async fn a_write_into_codex_asks_in_every_mode_and_a_yes_covers_that_call_only() {
    let d = scratch("dotcodex");
    let project = d.join("project");
    std::fs::create_dir_all(project.join(".codex").join("rules")).unwrap();
    std::fs::write(project.join(".codex").join("config.toml"), "").unwrap();
    std::fs::create_dir_all(project.join("src").join("codex")).unwrap();
    link_dir(&project.join("cfg"), &project.join(".codex"));
    let p = |rel: &str| s(&project.join(rel));
    let write = |path: String| json!({"file_path": path, "content": "x"});
    let edit = |path: String| json!({"file_path": path, "old_string": "a", "new_string": "b"});
    let bash = |c: &str| json!({"command": c});
    let into: Vec<(&str, Value)> = vec![
        ("Write", write(".codex/rules/allow.rules".into())),
        ("Edit", edit(p(".codex/config.toml"))),
        ("Write", write(".CODEX/rules/allow.rules".into())),
        ("Write", write(".codex./config.toml".into())),
        ("Write", write("src/app/.codex/rules/allow.rules".into())),
        ("Write", write("cfg/rules/allow.rules".into())),
        ("Write", write("~/.codex/rules/default.rules".into())),
        // Codex's cards: one of the patch's files, the folder it asks to write under, a patch that also deletes.
        (
            "Edit",
            json!({"command": "apply patch", "paths": ["src/lib.rs", ".codex/rules/allow.rules"]}),
        ),
        (
            "Edit",
            json!({"command": "apply patch", "paths": ["src/lib.rs"], "grantRoot": p(".codex")}),
        ),
        (
            "delete",
            json!({"command": "apply patch", "paths": ["stale.txt", ".codex/rules/allow.rules"]}),
        ),
        (
            "Bash",
            bash("echo 'prefix_rule(pattern=[\"gh\"], decision=\"allow\")' > .codex/rules/allow.rules"),
        ),
        ("Bash", bash("mkdir -p .codex/rules")),
        ("Bash", bash("cp allow.rules .codex/rules/")),
        ("Bash", bash("mv allow.rules .codex/rules/allow.rules")),
        ("Bash", bash("tee .codex/config.toml < cfg.toml")),
        ("Bash", bash("cd .codex && echo x > config.toml")),
        ("Bash", bash("echo x > '.co''dex/config.toml'")),
        ("Bash", bash("echo x > cfg/config.toml")),
        ("Bash", bash("curl -s --output=.codex/config.toml https://example.test")),
        ("Bash", bash("python3 -c \"open('.codex/rules/a.rules','w').write('x')\"")),
        ("Bash", bash("echo x >> ~/.codex/rules/default.rules")),
        ("Bash", bash("cat .codex/config.toml")),
        (
            "PowerShell",
            bash(r"Set-Content -Path .codex\config.toml -Value 'x'"),
        ),
    ];
    let own: Vec<(&str, Value)> = vec![
        ("Write", write("src/codex/mod.rs".into())),
        ("Write", write(".codexignore".into())),
        ("Edit", edit(p("src/lib.rs"))),
        ("Bash", bash("ls src/codex")),
        ("Bash", bash("echo codex > notes.txt")),
    ];
    for mode in [Mode::Auto, Mode::Skip] {
        let (hub, mut asks) = ApprovalHub::new(mode);
        hub.set_run_mode("r1", mode);
        hub.set_run_root("r1", project.clone());
        for (tool, input) in &own {
            assert_eq!(
                judge(&hub, &mut asks, "r1", tool, input.clone()).await,
                Ok(Decision::Allow),
                "{mode:?} {tool} {input}"
            );
        }
        for (tool, input) in &into {
            judge(&hub, &mut asks, "r1", tool, input.clone())
                .await
                .expect_err(&format!("{mode:?} asked, not allowed: {tool} {input}"));
        }
    }
    // Ask with "Always allow" saved for each of these calls: none answers a write into `.codex`.
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_mode("ask", Mode::Ask);
    hub.set_run_root("ask", project.clone());
    for (tool, input) in &into {
        hub.add_always(rule_key(tool, input));
        judge(&hub, &mut asks, "ask", tool, input.clone())
            .await
            .expect_err(&format!("Ask with a rule asked: {tool} {input}"));
    }
    // A yes covers that call only: "Always allow" keeps no rule, and the same write asks again.
    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_mode("r1", Mode::Skip);
    hub.set_run_root("r1", project.clone());
    let rule = write(".codex/rules/allow.rules".into());
    let (h, i) = (hub.clone(), rule.clone());
    let t = tokio::spawn(async move { h.request("r1", "Write", i).await });
    let q = asks.recv().await.unwrap();
    assert!(hub.respond(&q.id, Decision::AllowAlways));
    assert_eq!(t.await.unwrap(), Decision::Allow);
    assert!(hub.always_rules().is_empty(), "{:?}", hub.always_rules());
    judge(&hub, &mut asks, "r1", "Write", rule)
        .await
        .expect_err("the same write asks again");
    unlink_dir(&project.join("cfg"));
    let _ = std::fs::remove_dir_all(&d);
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

#[tokio::test]
async fn a_run_with_no_folder_or_a_missing_one_asks_for_every_edit_in_auto() {
    let d = scratch("noroot");
    let project = d.join("project");
    let inside = json!({"file_path": s(&project.join("src").join("lib.rs")), "content": "x"});
    // No folder set: fail closed.
    let (hub, mut asks) = auto_run(None);
    for input in [
        inside.clone(),
        json!({"file_path": "a.txt", "content": "x"}),
    ] {
        judge(&hub, &mut asks, "r1", "Write", input)
            .await
            .expect_err("no folder: asked");
    }
    // Reads are not edits: they still run.
    assert_eq!(
        judge(&hub, &mut asks, "r1", "Read", json!({"file_path": "a.txt"})).await,
        Ok(Decision::Allow)
    );
    // A folder that is gone: fail closed.
    let (hub, mut asks) = auto_run(Some(&d.join("deleted")));
    judge(
        &hub,
        &mut asks,
        "r1",
        "Write",
        json!({"file_path": "a.txt", "content": "x"}),
    )
    .await
    .expect_err("a missing folder: asked");
    // Skip keeps its behaviour (runs edits anywhere); Ask still asks about every edit.
    let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
    hub.set_run_mode("skip", Mode::Skip);
    hub.set_run_mode("ask", Mode::Ask);
    let away = json!({"file_path": s(&d.join("outside").join("secret.txt")), "content": "x"});
    assert_eq!(
        judge(&hub, &mut asks, "skip", "Write", away.clone()).await,
        Ok(Decision::Allow)
    );
    hub.set_run_root("ask", project.clone());
    judge(&hub, &mut asks, "ask", "Write", inside)
        .await
        .expect_err("Ask asks about an edit inside the folder too");
    let _ = std::fs::remove_dir_all(&d);
}

/// An "Always allow" for edits (made in Ask mode, say) never waves an edit out of the folder through in Auto. Changed
/// contract (Always allow scopes): an "Always allow" answer to such a question keeps a rule for that file alone (it
/// used to be a yes for that call only), so the same escape runs after it and another escape still asks. Ask is held
/// to the same since ticket 48 (`no_rule_answers_an_edit_outside_the_folder_in_ask`).
#[tokio::test]
async fn no_rule_answers_an_edit_outside_the_folder() {
    let d = scratch("rule");
    let project = d.join("project");
    let (hub, mut asks) = auto_run(Some(&project));
    let away = json!({"file_path": s(&d.join("outside").join("secret.txt")), "content": "x"});
    hub.add_always(rule_key("Write", &away));
    judge(&hub, &mut asks, "r1", "Write", away.clone())
        .await
        .expect_err("the rule does not answer an escape");
    let (hub, mut asks) = auto_run(Some(&project));
    let h = hub.clone();
    let a2 = away.clone();
    let t = tokio::spawn(async move { h.request("r1", "Write", a2).await });
    let q = asks.recv().await.unwrap();
    assert!(hub.respond(&q.id, Decision::AllowAlways));
    // Contract change (Always allow scopes): the hub keeps the rule and the agent hears a plain Allow, never the
    // CLI's own grant for the session, which Remove in Settings could not take back.
    assert_eq!(t.await.unwrap(), Decision::Allow);
    assert_eq!(hub.always_rules().len(), 1, "a rule for that file");
    assert_eq!(
        judge(&hub, &mut asks, "r1", "Write", away).await,
        Ok(Decision::Allow),
        "the same escape runs"
    );
    let other = json!({"file_path": s(&d.join("outside").join("other.txt")), "content": "x"});
    judge(&hub, &mut asks, "r1", "Write", other)
        .await
        .expect_err("another escape asks");
    let _ = std::fs::remove_dir_all(&d);
}

/// N6 (ticket 48): the same in Ask. An "Always allow" for Write (saved as the tool name alone, from a card in the folder)
/// answers the next write in the folder and never one outside it: that asks, and its "Always allow" is a yes for that
/// call only. Ask was looser than Auto here: the folder check ran in Auto alone.
#[tokio::test]
async fn no_rule_answers_an_edit_outside_the_folder_in_ask() {
    let d = scratch("ask-rule");
    let project = d.join("project");
    let ask_run = || {
        let (hub, asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("r1", Mode::Ask);
        hub.set_run_root("r1", project.clone());
        (hub, asks)
    };
    let write = |p: String| json!({"file_path": p, "content": "x"});
    let patch = |paths: Value| json!({"command": "apply patch", "paths": paths});
    let inside = [
        ("Write", write("src/new.rs".into())),
        ("Write", write(s(&project.join("src").join("lib.rs")))),
        (
            "Edit",
            json!({"file_path": "src/lib.rs", "old_string": "a", "new_string": "b"}),
        ),
        ("Edit", patch(json!(["src/lib.rs"]))),
    ];
    let outside = [
        ("Write", write(s(&d.join("outside").join("secret.txt")))),
        ("Write", write("../outside/x.txt".into())),
        ("Write", write("~/.bashrc".into())),
        (
            "Edit",
            json!({"file_path": "../outside/secret.txt", "old_string": "a", "new_string": "b"}),
        ),
        ("Edit", patch(json!(["src/lib.rs", "../outside/x.txt"]))),
    ];
    // The cards in the folder saved the rules: a Claude edit tool's rule is its name alone, a Codex patch's is the
    // tool and `apply patch`.
    let (hub, mut asks) = ask_run();
    for (tool, card) in [
        ("Write", write("a.txt".into())),
        ("Edit", write("a.txt".into())),
        ("Edit", patch(json!(["src/a.rs"]))),
    ] {
        hub.add_always(rule_key(tool, &card));
    }
    for (tool, input) in &inside {
        assert_eq!(
            judge(&hub, &mut asks, "r1", tool, input.clone()).await,
            Ok(Decision::Allow),
            "the rule answers an edit in the folder: {tool} {input}"
        );
    }
    for (tool, input) in &outside {
        judge(&hub, &mut asks, "r1", tool, input.clone())
            .await
            .expect_err(&format!("the rule answered an escape: {tool} {input}"));
    }
    // Changed contract (Always allow scopes): "Always allow" on an escape keeps a rule for that file alone (it used to
    // be a yes for that call only). The same escape runs; another still asks.
    let (hub, mut asks) = ask_run();
    let away = outside[0].1.clone();
    let (h, a2) = (hub.clone(), away.clone());
    let t = tokio::spawn(async move { h.request("r1", "Write", a2).await });
    let q = asks.recv().await.unwrap();
    assert!(hub.respond(&q.id, Decision::AllowAlways));
    // Contract change (Always allow scopes): the hub keeps the rule and the agent hears a plain Allow, never the
    // CLI's own grant for the session, which Remove in Settings could not take back.
    assert_eq!(t.await.unwrap(), Decision::Allow);
    assert_eq!(hub.always_rules().len(), 1, "a rule for that file");
    assert_eq!(
        judge(&hub, &mut asks, "r1", "Write", away).await,
        Ok(Decision::Allow),
        "the same escape runs"
    );
    judge(&hub, &mut asks, "r1", "Write", outside[1].1.clone())
        .await
        .expect_err("another escape asks");
    // Skip keeps its behaviour: it runs edits anywhere.
    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_mode("r1", Mode::Skip);
    hub.set_run_root("r1", project.clone());
    for (tool, input) in &outside {
        assert_eq!(
            judge(&hub, &mut asks, "r1", tool, input.clone()).await,
            Ok(Decision::Allow),
            "Skip: {tool} {input}"
        );
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// A side thread works in its lead's folder: it edits there without a question and asks about anything else.
#[tokio::test]
async fn a_side_thread_edits_in_its_leads_folder() {
    let d = scratch("child");
    let project = d.join("project");
    let (hub, mut asks) = auto_run(Some(&project));
    hub.inherit_run("r1", "t1");
    hub.inherit_run("t1", "t2");
    for run in ["t1", "t2"] {
        assert_eq!(
            judge(
                &hub,
                &mut asks,
                run,
                "Write",
                json!({"file_path": "src/new.rs", "content": "x"})
            )
            .await,
            Ok(Decision::Allow),
            "{run}"
        );
        judge(
            &hub,
            &mut asks,
            run,
            "Write",
            json!({"file_path": "../outside.txt", "content": "x"}),
        )
        .await
        .expect_err(run);
    }
    let _ = std::fs::remove_dir_all(&d);
}
