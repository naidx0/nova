use super::*;
use crate::workspaces::LinkKind;

/// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
/// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
fn uniq() -> u64 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // Compact so `temp_dir()/seq-setup-apply-…/mine` fits under `workspaces::name_ok`'s 120-byte cap on Windows.
    ((now % 100_000) as u64) * 1_000 + u64::from(n % 1_000)
}

fn temp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "seq-setup-apply-{tag}-{}-{}",
        std::process::id(),
        uniq()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn store(root: &Path) -> Store {
    Store::open(root.join("sequence.db")).unwrap()
}

fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn workspace(s: &Store, name: &str, folders: &[&Path]) -> Workspace {
    let ws = s.create_workspace(name, "owner").unwrap();
    for f in folders {
        s.workspace_link(&ws.id, "owner", LinkKind::Project, &f.to_string_lossy())
            .unwrap();
    }
    s.workspace(&ws.id).unwrap().unwrap()
}

/// Fake secrets, built at run time so no scanner mistakes this file for a leak.
fn fake(prefix: &str, n: usize) -> String {
    format!("{prefix}{}", &"Q7".repeat(n / 2 + 1)[..n])
}

/// A Claude Code folder: instructions, a memory file for `mine`, one for `other`, one whose folder no transcript names,
/// a skill and an agent profile.
fn claude_home(d: &Path, mine: &Path, other: &Path) -> PathBuf {
    let root = d.join("home").join(".claude");
    write(
        &root.join("CLAUDE.md"),
        "Use tabs.\nDB_PASSWORD=hunter2fake",
    );
    for (dir, cwd) in [("C--mine", mine), ("C--other", other)] {
        write(
            &root.join("projects").join(dir).join("s.jsonl"),
            &serde_json::json!({"type": "user", "cwd": cwd.to_string_lossy()}).to_string(),
        );
    }
    write(
        &root.join("projects/C--mine/memory/deploy.md"),
        &format!("Deploys go through staging.\ntoken: {}", fake("ghp_", 36)),
    );
    write(
        &root.join("projects/C--other/memory/x.md"),
        "the other folder's note",
    );
    write(
        &root.join("projects/C--nocwd/memory/y.md"),
        "a folder no transcript names",
    );
    write(
        &root.join("skills/review/SKILL.md"),
        &format!(
            "---\nname: review\nallowed-tools: Bash\n---\nReview with key {}\n",
            fake("AKIA", 16).to_uppercase()
        ),
    );
    write(
        &root.join("skills/review/notes/ref.md"),
        "Read the diff first.",
    );
    write(&root.join("skills/review/run.sh"), "echo hi");
    write(&root.join("skills/review/hook.txt"), "#!/bin/sh\necho hi");
    std::fs::write(root.join("skills/review/tool.dat"), b"\x00\x01binary").unwrap();
    write(&root.join("skills/Bad Name/SKILL.md"), "not a slug");
    write(
        &root.join("agents/helper.md"),
        &format!(
            "---\nname: helper\ntools: Bash, Edit\n---\nUse {}\n",
            fake("xoxb-", 24)
        ),
    );
    root
}

fn notes_of(s: &Store) -> Vec<crate::store::MemoryItem> {
    s.recall_in("", Some(SCOPE), 100).unwrap()
}

#[test]
fn the_default_imports_memory_and_instructions_into_the_workspace_s_own_folders_only() {
    let d = temp("default");
    let (mine, other) = (d.join("mine"), d.join("other"));
    std::fs::create_dir_all(&mine).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let root = claude_home(&d, &mine, &other);
    let s = store(&d);
    let ws = workspace(&s, "Mine", &[&mine]);
    let data = d.join("data");

    // A dry run writes nothing.
    let dry = run(&s, &data, Source::Claude, &root, &ws, &[], true).unwrap();
    assert_eq!(dry.memory.as_ref().unwrap().added, 1);
    assert!(notes_of(&s).is_empty());
    assert!(dry.ledger.is_none() && !data.join("imports").exists());

    let out = run(&s, &data, Source::Claude, &root, &ws, &[], false).unwrap();
    assert_eq!(out.sections, ["memory", "instructions"]);
    assert!(
        out.skills.is_none() && out.agents.is_none(),
        "skills and agents are opt-in"
    );
    assert!(
        !mine.join(".claude").exists(),
        "nothing is written into the folder"
    );
    let m = out.memory.unwrap();
    assert_eq!((m.found, m.added, m.skipped), (3, 1, 2), "{m:?}");
    assert_eq!(out.instructions.unwrap().added, 1);
    let notes = notes_of(&s);
    assert_eq!(notes.len(), 2, "{notes:?}");
    for n in &notes {
        assert!(!n.pinned, "imported notes are not pinned: {n:?}");
        assert_eq!(n.project.as_deref(), Some(&*mine.to_string_lossy()));
        assert_eq!(n.source_agent, AUTHOR);
        assert!(
            !n.body.contains("hunter2fake") && !n.body.contains("ghp_"),
            "{}",
            n.body
        );
    }
    assert!(notes.iter().all(|n| !n.body.contains("other folder")));
    assert!(out.ledger.as_deref().is_some_and(valid_ledger_id));

    // A second run finds the same notes and writes no ledger.
    let again = run(&s, &data, Source::Claude, &root, &ws, &[], false).unwrap();
    assert_eq!(again.memory.unwrap().unchanged, 1);
    assert!(again.ledger.is_none());
    assert_eq!(history(&data).len(), 1);

    // A workspace with no linked folder imports nothing and says why; an unknown section is refused.
    let empty = workspace(&s, "Empty", &[]);
    let none = run(&s, &data, Source::Claude, &root, &empty, &[], false).unwrap();
    assert_eq!(none.memory.unwrap().added, 0);
    assert!(
        none.notes.iter().any(|n| n.contains("no linked folder")),
        "{:?}",
        none.notes
    );
    assert!(run(
        &s,
        &data,
        Source::Claude,
        &root,
        &ws,
        &["history".into()],
        true
    )
    .is_err());
}

/// A store that was opened before has already run its one move of the flat notes: what a later import brings must
/// still reach the layered notes a turn and the Memory page read.
#[test]
fn an_import_after_the_first_open_reaches_the_turn_and_the_memory_page_and_undo_takes_it_back() {
    let d = temp("layered");
    let (mine, other) = (d.join("mine"), d.join("other"));
    std::fs::create_dir_all(&mine).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let root = claude_home(&d, &mine, &other);
    let s = store(&d);
    let moved: i64 = s
        .conn
        .query_row(
            "SELECT count(*) FROM app_kv WHERE key='mem_notes_import'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(moved, 1, "the first open already moved the flat notes");
    let folder = mine.to_string_lossy().to_string();
    let ws = s.create_workspace("Mine", "me").unwrap();
    s.workspace_link(&ws.id, "me", LinkKind::Project, &folder)
        .unwrap();
    let ws = s.workspace(&ws.id).unwrap().unwrap();
    let data = d.join("data");
    let out = run(&s, &data, Source::Claude, &root, &ws, &[], false).unwrap();
    assert_eq!(out.memory.as_ref().unwrap().added, 1);

    let t = s
        .create_thread_as("deploys", "claude", None, "chat", Some(&folder))
        .unwrap();
    let given = |s: &Store| {
        s.mem_recall_turn("where do deploys go", 24_000, t, Some(&folder))
            .unwrap()
            .block(None)
            .0
    };
    let page = |s: &Store| {
        crate::memapi::call(s, "memory_notes", &serde_json::json!({ "by": "me" }))
            .unwrap()
            .to_string()
    };
    assert!(
        given(&s).contains("Deploys go through staging"),
        "{}",
        given(&s)
    );
    assert!(
        page(&s).contains("Deploys go through staging"),
        "{}",
        page(&s)
    );
    assert!(!page(&s).contains("ghp_") && !page(&s).contains("\"pinned\":true"));

    let undone = undo(&s, &data, &out.ledger.unwrap()).unwrap();
    assert_eq!(undone.notes, 2, "{undone:?}");
    assert!(
        !given(&s).contains("Deploys go through staging"),
        "{}",
        given(&s)
    );
    assert!(
        !page(&s).contains("Deploys go through staging"),
        "{}",
        page(&s)
    );
}

/// H2: the redaction corpus the review named (AWS, GitHub, Slack, JWT, PEM, `KEY=value` lines, database URLs) is taken
/// out by `brain::scrub`, and so out of every imported note.
#[test]
fn the_redaction_corpus_never_reaches_an_imported_note() {
    let pem_body = fake("MIIEow", 60);
    let corpus: Vec<(&str, String, String)> = vec![
        ("aws key id", String::new(), fake("AKIA", 16).to_uppercase()),
        (
            "aws secret",
            "aws_secret_access_key = ".into(),
            fake("wJalr", 40),
        ),
        ("github token", String::new(), fake("ghp_", 36)),
        ("github pat", String::new(), fake("github_pat_", 40)),
        ("slack token", String::new(), fake("xoxb-", 30)),
        (
            "jwt",
            String::new(),
            format!(
                "eyJ{}.{}.{}",
                fake("hb", 20),
                fake("pX", 20),
                fake("sg", 20)
            ),
        ),
        (
            "pem",
            String::new(),
            format!("-----BEGIN RSA PRIVATE KEY-----\n{pem_body}\n-----END RSA PRIVATE KEY-----"),
        ),
        (
            "openai key line",
            "OPENAI_API_KEY=".into(),
            fake("sk-proj-", 40),
        ),
        ("password line", "DB_PASSWORD=".into(), fake("hunter", 12)),
        (
            "secret key line",
            "STRIPE_SECRET_KEY=".into(),
            fake("sk_live_", 24),
        ),
        (
            "private key line",
            "SIGNING_PRIVATE_KEY=".into(),
            fake("pk", 24),
        ),
        (
            "postgres url",
            "DATABASE_URL=postgres://app:".into(),
            format!("{}@db.example.test:5432/app", fake("pw", 14)),
        ),
        (
            "mongo url",
            "mongodb+srv://reader:".into(),
            format!("{}@cluster0.example.test/db", fake("mg", 14)),
        ),
    ];
    // The secret part of each line: for a URL, the password between `:` and `@`.
    let secret = |v: &str| v.split('@').next().unwrap().to_string();
    for (name, lead, value) in &corpus {
        let (clean, n) = crate::brain::scrub(&format!("before {lead}{value} after"));
        assert!(!clean.contains(&secret(value)), "{name}: {clean}");
        assert!(n >= 1, "{name}: counted");
        assert!(
            clean.starts_with("before ") && clean.ends_with(" after"),
            "{name}: {clean}"
        );
    }
    // Control: plain prose is left alone.
    assert_eq!(crate::brain::scrub("keep the key ring by the door").1, 0);

    let d = temp("corpus");
    let mine = d.join("mine");
    std::fs::create_dir_all(&mine).unwrap();
    let root = d.join("home").join(".codex");
    let text: String = corpus
        .iter()
        .map(|(_, lead, value)| format!("{lead}{value}\n\n"))
        .collect();
    write(&root.join("memories/setup.md"), &text);
    write(&root.join("AGENTS.md"), &text);
    let s = store(&d);
    let ws = workspace(&s, "Mine", &[&mine]);
    let out = run(&s, &d.join("data"), Source::Codex, &root, &ws, &[], false).unwrap();
    assert_eq!(out.memory.unwrap().added, 1);
    assert!(out.instructions.unwrap().added >= 1);
    let notes = notes_of(&s);
    assert!(notes.len() >= 2);
    for n in &notes {
        for (name, _, value) in &corpus {
            assert!(!n.body.contains(&secret(value)), "{name} in {}", n.body);
        }
    }
}

/// H1: skills and agent profiles are copied only when asked; text is redacted, scripts, binaries and odd names are left
/// out and named, the tools they ask for are named, and the copies are excluded from git.
#[test]
fn skills_and_agents_are_opt_in_redacted_named_and_excluded_from_git() {
    let d = temp("skills");
    let (mine, other) = (d.join("mine"), d.join("other"));
    std::fs::create_dir_all(mine.join(".git/info")).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let root = claude_home(&d, &mine, &other);
    let s = store(&d);
    let ws = workspace(&s, "Mine", &[&mine]);
    let data = d.join("data");
    let sections = vec!["skills".to_string(), "agents".to_string()];

    let dry = run(&s, &data, Source::Claude, &root, &ws, &sections, true).unwrap();
    assert_eq!(dry.copied, ["skill review", "agent helper.md"]);
    assert!(!mine.join(".claude").exists());

    let out = run(&s, &data, Source::Claude, &root, &ws, &sections, false).unwrap();
    assert!(out.memory.is_none() && out.instructions.is_none());
    assert_eq!(out.skills.as_ref().unwrap().added, 1, "{out:?}");
    assert_eq!(out.agents.as_ref().unwrap().added, 1, "{out:?}");
    let notes = out.notes.join("\n");
    assert!(
        notes.contains("Skill review asks for tools: Bash"),
        "{notes}"
    );
    assert!(
        notes.contains("Agent profile helper.md asks for tools: Bash, Edit"),
        "{notes}"
    );
    for left in [
        "run.sh (a script)",
        "hook.txt (a script)",
        "tool.dat (binary)",
    ] {
        assert!(notes.contains(left), "{left}: {notes}");
    }
    let dest = mine.join(".claude/skills/review");
    let skill = std::fs::read_to_string(dest.join("SKILL.md")).unwrap();
    assert!(
        skill.contains("[redacted]") && !skill.contains("AKIA"),
        "{skill}"
    );
    assert!(dest.join("notes/ref.md").is_file());
    for gone in ["run.sh", "hook.txt", "tool.dat"] {
        assert!(!dest.join(gone).exists(), "{gone}");
    }
    assert!(!mine.join(".claude/skills/bad-name").exists());
    let agent = std::fs::read_to_string(mine.join(".claude/agents/helper.md")).unwrap();
    assert!(!agent.contains("xoxb-"), "{agent}");
    let exclude = std::fs::read_to_string(mine.join(".git/info/exclude")).unwrap();
    assert!(exclude.contains("/.claude/skills/review/"), "{exclude}");
    assert!(exclude.contains("/.claude/agents/helper.md"), "{exclude}");

    // A second run copies nothing over what is there.
    let again = run(&s, &data, Source::Claude, &root, &ws, &sections, false).unwrap();
    assert_eq!(again.skills.unwrap().unchanged, 1);
    assert!(again.ledger.is_none());
}

/// A link to `target` at `link`: a symlink, else (Windows without the right to make one) a junction. `false` when
/// neither could be made.
fn link_dir(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(target, link).is_ok() {
            return true;
        }
        let mut junction = std::process::Command::new("cmd");
        crate::process::hide_console(&mut junction);
        junction
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|o| o.status.success())
    }
}

/// M1: a `.claude` in the linked folder that is a link (an untrusted clone can commit one) is refused, and so is a
/// linked folder whose `.claude` is the setup being imported.
#[test]
fn a_linked_claude_folder_or_the_source_itself_is_refused_as_a_destination() {
    let d = temp("link");
    let (mine, other, elsewhere) = (d.join("mine"), d.join("other"), d.join("elsewhere"));
    for p in [&mine, &other, &elsewhere] {
        std::fs::create_dir_all(p).unwrap();
    }
    let root = claude_home(&d, &mine, &other);
    let s = store(&d);
    let data = d.join("data");
    let sections = vec!["skills".to_string(), "agents".to_string()];
    assert!(
        link_dir(&elsewhere, &mine.join(".claude")),
        "could not make a link"
    );
    assert!(std::fs::symlink_metadata(mine.join(".claude"))
        .unwrap()
        .file_type()
        .is_symlink());
    let ws = workspace(&s, "Mine", &[&mine]);
    let out = run(&s, &data, Source::Claude, &root, &ws, &sections, false).unwrap();
    assert_eq!(out.skills.unwrap().skipped, 1);
    assert_eq!(out.agents.unwrap().skipped, 1);
    assert!(
        out.notes.iter().any(|n| n.contains("is a link")),
        "{:?}",
        out.notes
    );
    assert_eq!(
        std::fs::read_dir(&elsewhere).unwrap().count(),
        0,
        "nothing written through the link"
    );

    // The home folder linked as a project: its `.claude` is the source.
    let home = workspace(&s, "Home", &[&d.join("home")]);
    let out = run(&s, &data, Source::Claude, &root, &home, &sections, false).unwrap();
    assert_eq!(out.skills.unwrap().skipped, 1);
    assert!(
        out.notes.iter().any(|n| n.contains("setup being imported")),
        "{:?}",
        out.notes
    );
}

/// M2: undo validates the id, takes back only what is still as written (an edited note or file stays), and a tampered
/// ledger cannot reach the source, another folder, or the person's own notes. History lists only well-formed ledgers.
#[test]
fn undo_takes_back_only_unchanged_imports_and_refuses_a_bad_or_tampered_ledger() {
    let d = temp("undo");
    let (mine, other) = (d.join("mine"), d.join("other"));
    std::fs::create_dir_all(&mine).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let root = claude_home(&d, &mine, &other);
    let s = store(&d);
    let ws = workspace(&s, "Mine", &[&mine]);
    let data = d.join("data");
    let all: Vec<String> = SECTIONS.iter().map(|x| x.to_string()).collect();
    let out = run(&s, &data, Source::Claude, &root, &ws, &all, false).unwrap();
    let id = out.ledger.unwrap();
    let ledger = history(&data).remove(0);
    assert_eq!(ledger.id, id);
    assert_eq!(ledger.notes.len(), 2);
    assert!(ledger.files.len() >= 3, "{ledger:?}");

    // The person edits one note and one copied file after the import.
    s.conn
        .execute(
            "UPDATE memory SET body=body||' (edited)' WHERE id=?1",
            [ledger.notes[0].id],
        )
        .unwrap();
    let skill_md = mine.join(".claude/skills/review/SKILL.md");
    let mut edited = std::fs::read_to_string(&skill_md).unwrap();
    edited.push_str("\nmy own line\n");
    std::fs::write(&skill_md, &edited).unwrap();

    for bad in [
        "../x",
        "setup-1",
        "setup-1-XYZ12345",
        "",
        "setup-1-deadbeef/../x",
    ] {
        assert!(undo(&s, &data, bad).is_err(), "{bad:?}");
    }
    let u = undo(&s, &data, &id).unwrap();
    assert_eq!((u.notes, u.kept), (1, 2), "{u:?}");
    assert_eq!(notes_of(&s).len(), 1, "the edited note stays");
    assert_eq!(std::fs::read_to_string(&skill_md).unwrap(), edited);
    assert!(!mine.join(".claude/skills/review/notes/ref.md").exists());
    assert!(
        !mine.join(".claude/skills/review/notes").exists(),
        "an emptied folder goes"
    );
    assert!(!mine.join(".claude/agents/helper.md").exists());
    assert!(undo(&s, &data, &id).is_err(), "already taken back");

    // A tampered ledger: a source file with its real hash, a file in an unlinked folder, and the person's own note.
    s.remember_note(&NewNote {
        scope: SCOPE,
        key: "mine",
        body: "the person's own note",
        source_agent: "person",
        kind: None,
        tags: MemoryTags::default(),
    })
    .unwrap();
    let own = notes_of(&s)
        .into_iter()
        .find(|n| n.source_agent == "person")
        .unwrap();
    let src = root.join("skills/review/notes/ref.md");
    let outside = other.join(".claude/skills/x/a.md");
    write(&outside, "elsewhere");
    let mark = |p: &Path| FileMark {
        path: p.to_string_lossy().into_owned(),
        sha256: sha(&std::fs::read(p).unwrap()),
    };
    let evil = Ledger {
        id: "setup-1-deadbeef".into(),
        at: 1,
        source: "claude".into(),
        workspace: ws.id.clone(),
        sections: vec!["skills".into()],
        notes: vec![NoteMark {
            id: own.id,
            sha256: sha(own.body.as_bytes()),
        }],
        files: vec![mark(&src), mark(&outside)],
        dirs: vec![root.join("skills/review").to_string_lossy().into_owned()],
        undone: false,
    };
    save_ledger(&data, &evil).unwrap();
    let u = undo(&s, &data, "setup-1-deadbeef").unwrap();
    assert_eq!((u.notes, u.files, u.kept), (0, 0, 3), "{u:?}");
    assert!(src.is_file() && outside.is_file());
    assert!(notes_of(&s).iter().any(|n| n.id == own.id));

    // History lists only a ledger whose file name and id agree and are well formed.
    let dir = data.join("imports");
    std::fs::write(dir.join("evil.json"), r#"{"id":"evil"}"#).unwrap();
    let mut renamed = evil.clone();
    renamed.id = "setup-3-deadbeef".into();
    std::fs::write(
        dir.join("setup-2-deadbeef.json"),
        crate::json_to_vec(&renamed).unwrap(),
    )
    .unwrap();
    let ids: Vec<String> = history(&data).into_iter().map(|l| l.id).collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert!(ids
        .iter()
        .all(|i| valid_ledger_id(i) && i != "setup-3-deadbeef"));
}

#[test]
fn ledger_ids_are_well_formed_and_unique_and_workspaces_have_no_default() {
    let a = new_ledger_id();
    let b = new_ledger_id();
    assert!(
        valid_ledger_id(&a) && valid_ledger_id(&b) && a != b,
        "{a} {b}"
    );
    let d = temp("find");
    let s = store(&d);
    let one = workspace(&s, "Alpha", &[]);
    assert_eq!(find_workspace(&s, "alpha").unwrap().id, one.id);
    assert_eq!(find_workspace(&s, &one.id).unwrap().id, one.id);
    assert!(find_workspace(&s, "").is_err());
    assert!(find_workspace(&s, "Sequence Nova").is_err());
}

/// #901: a Claude folder in a temp home (never the real one) whose `.credentials.json`, if it were ever read, names the
/// workspace's folder as a transcript would and leaves a sentinel in a note.
#[cfg(unix)]
struct Cred {
    d: PathBuf,
    root: PathBuf,
    cwd: String,
    s: Store,
    ws: Workspace,
}

#[cfg(unix)]
fn cred_home(tag: &str) -> Cred {
    let d = temp(tag);
    let (root, mine) = (d.join("home/.claude"), d.join("mine"));
    std::fs::create_dir_all(&mine).unwrap();
    let cwd = serde_json::json!({"cwd": mine.to_string_lossy()}).to_string();
    let leak = serde_json::json!({"cwd": mine.to_string_lossy(), "t": "CRED-SENTINEL"});
    write(&root.join(".credentials.json"), &leak.to_string());
    let s = store(&d);
    let ws = workspace(&s, "w", &[&mine]);
    Cred {
        d,
        root,
        cwd,
        s,
        ws,
    }
}

#[cfg(unix)]
impl Cred {
    fn at(&self, rel: &str) -> PathBuf {
        self.root.join("projects/C--mine").join(rel)
    }

    /// `rel` as a hard link or a symlink to the credential file, or a real file holding `real`.
    #[cfg(unix)]
    fn place(&self, rel: &str, how: &str, real: &str) {
        let (at, cred) = (self.at(rel), self.root.join(".credentials.json"));
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        match how {
            "hard" => std::fs::hard_link(cred, at).unwrap(),
            "sym" => std::os::unix::fs::symlink(cred, at).unwrap(),
            _ => std::fs::write(at, real).unwrap(),
        }
    }

    /// The memory notes linked to the workspace's folder, and whether any stored note holds the sentinel.
    fn import(&self) -> (u64, bool) {
        let out = run(
            &self.s,
            &self.d,
            Source::Claude,
            &self.root,
            &self.ws,
            &["memory".into()],
            false,
        );
        let c = out.ok().and_then(|o| o.memory).unwrap_or_default();
        let leak = notes_of(&self.s)
            .iter()
            .any(|n| n.body.contains("CRED-SENTINEL"));
        (c.added + c.updated + c.unchanged, leak)
    }
}

/// #901 (`read_regular`, the import stores what it reads): a note that is a hard link or a symlink to the credential
/// file is never read; a real note still imports.
#[cfg(unix)]
#[test]
fn a_note_linked_to_a_credential_file_is_never_stored_and_a_real_one_is() {
    for (how, want) in [("hard", 0), ("sym", 0), ("real", 1)] {
        let c = cred_home(how);
        c.place("s.jsonl", "real", &c.cwd);
        c.place("memory/n.md", how, "Use tabs.");
        assert_eq!(c.import(), (want, false), "{how}");
    }
}

/// #901 (`project_of`): a transcript that is a hard link or a symlink to the credential file never names a note's
/// folder; a real transcript does.
#[cfg(unix)]
#[test]
fn a_transcript_linked_to_a_credential_file_never_links_a_note_and_a_real_one_does() {
    for (how, want) in [("hard", 0), ("sym", 0), ("real", 1)] {
        let c = cred_home(how);
        c.place("s.jsonl", how, &c.cwd);
        c.place("memory/n.md", "real", "Use tabs.");
        assert_eq!(c.import(), (want, false), "{how}");
    }
}

/// #901: the note, then the transcript (whose real text names no folder), swapped between a real file, a symlink and a
/// hard link to the credential file while the import runs. The credential file is never read.
#[cfg(unix)]
#[test]
fn a_note_or_transcript_swapped_for_a_credential_link_is_never_read() {
    use crate::history_import::racing;
    let c = cred_home("swap-note");
    let cred = c.root.join(".credentials.json");
    c.place("s.jsonl", "real", &c.cwd);
    c.place("memory/n.md", "real", "Use tabs.");
    assert_eq!(
        racing(&c.at("memory/n.md"), &cred, "Use tabs.", || c.import().1),
        0
    );
    let c = cred_home("swap-jsonl");
    let cred = c.root.join(".credentials.json");
    c.place("s.jsonl", "real", "{}");
    c.place("memory/n.md", "real", "Use tabs.");
    assert_eq!(
        racing(&c.at("s.jsonl"), &cred, "{}", || c.import().0 > 0),
        0
    );
}
