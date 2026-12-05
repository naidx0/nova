use super::*;

/// The command names the CORE-API section's table lists, read from the doc itself.
fn documented() -> Vec<String> {
    let doc = include_str!("../../../../docs/CORE-API.md").replace('\r', "");
    let start = doc
        .find("\n## Your computers as one place")
        .expect("the section exists");
    let rest = &doc[start + 1..];
    let section = &rest[..rest[3..].find("\n## ").map_or(rest.len(), |i| i + 3)];
    section
        .lines()
        .filter_map(|l| l.strip_prefix("| `"))
        .filter_map(|l| l.split('`').next())
        .map(String::from)
        .collect()
}

/// A computer of its own in a temp folder: a home with a project, a secret folder, a `.env` file and Sequence's data
/// folder, and a project outside the home.
struct Pc {
    _dir: tempfile::TempDir,
    home: PathBuf,
    app: PathBuf,
    outside: PathBuf,
    elsewhere: PathBuf,
    roots: Roots,
}

fn pc() -> Pc {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let app = home.join("code").join("app");
    let outside = dir.path().join("work").join("site");
    let elsewhere = dir.path().join("elsewhere");
    for d in [
        &app,
        &outside,
        &elsewhere,
        &home.join(".ssh"),
        &home.join(".sequence"),
    ] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(app.join("README.md"), "# App\nIt ships.\n").unwrap();
    std::fs::write(app.join(".env"), "TOKEN=planted-not-real\n").unwrap();
    std::fs::write(home.join(".ssh").join("id_ed25519"), "planted").unwrap();
    std::fs::write(home.join(".sequence").join("notes.txt"), "own").unwrap();
    std::fs::write(elsewhere.join("plans.md"), "not shared").unwrap();
    let roots = Roots::new(
        Some(&home),
        &[app.clone(), outside.clone()],
        &[home.join(".sequence")],
    );
    Pc {
        _dir: dir,
        home,
        app,
        outside,
        elsewhere,
        roots,
    }
}

fn names(d: &EnvDir) -> Vec<&str> {
    d.entries.iter().map(|e| e.name.as_str()).collect()
}

#[test]
fn every_command_is_documented_and_every_documented_command_answers() {
    let mut doc = documented();
    doc.sort();
    let mut ours: Vec<String> = COMMANDS.iter().map(|c| c.to_string()).collect();
    ours.sort();
    assert_eq!(doc, ours);
    let s = crate::sync::Mutex::new(Store::memory_db().unwrap());
    let p = pc();
    let here = Here {
        name: "Studio",
        roots: &p.roots,
    };
    for c in COMMANDS {
        let r = call(&s, &here, c, &json!({}));
        assert!(
            r.as_ref().err().is_none_or(|e| e.code != "unknown_command"),
            "{c}: {r:?}"
        );
    }
    let e = call(&s, &here, "thread_delete", &json!({})).unwrap_err();
    assert_eq!(e.code, "unknown_command");
}

/// Browsing starts at the home folder and each project outside it; a folder lists folders first, and leaves out what
/// holds secrets and Sequence's own data folder.
#[test]
fn a_folder_lists_what_another_computer_may_see_and_nothing_else() {
    let p = pc();
    let top = dir_list(&p.roots, None).unwrap();
    assert_eq!(top.path, None);
    assert_eq!(
        names(&top),
        ["home", "site"],
        "the home and the project outside it"
    );
    let home = dir_list(&p.roots, Some(&p.home.to_string_lossy())).unwrap();
    assert_eq!(names(&home), ["code"], "no .ssh, no .sequence: {home:?}");
    assert_eq!(home.parent, None, "above the home is not shared");
    let app = dir_list(&p.roots, Some(&p.app.to_string_lossy())).unwrap();
    assert_eq!(names(&app), ["README.md"], "no .env");
    assert!(!app.entries[0].dir);
    assert_eq!(
        app.parent.as_deref().map(Path::new),
        Some(real(&p.home.join("code")).unwrap().as_path()),
        "up one is still shared"
    );
    // The project outside the home is a root of its own.
    let site = dir_list(&p.roots, Some(&p.outside.to_string_lossy())).unwrap();
    assert!(site.entries.is_empty());
}

/// A path outside the roots, a secret, Sequence's own folder, a relative path and a `..` walk out are refused, and
/// nothing is read.
#[test]
fn a_path_outside_the_roots_or_holding_secrets_is_refused() {
    let p = pc();
    let s = |p: &Path| p.to_string_lossy().into_owned();
    for (path, code) in [
        (s(&p.elsewhere), "refused"),
        (s(&p.elsewhere.join("plans.md")), "refused"),
        (s(&p.home.join(".ssh")), "refused"),
        (s(&p.home.join(".ssh").join("id_ed25519")), "refused"),
        (s(&p.home.join(".sequence")), "refused"),
        (s(&p.app.join(".env")), "refused"),
        (
            s(&p.app.join("..").join("..").join("..").join("elsewhere")),
            "refused",
        ),
        ("code/app".to_string(), "invalid"),
        (s(&p.home.join("missing")), "not_found"),
    ] {
        let listed = dir_list(&p.roots, Some(&path)).unwrap_err();
        let read = file_read(&p.roots, &path, 0).unwrap_err();
        assert_eq!((listed.code, read.code), (code, code), "{path}");
    }
}

/// A file is read a page at a time from where the asker says, cut on a character boundary.
#[test]
fn a_file_is_read_in_bounded_pages() {
    let p = pc();
    let readme = p.app.join("README.md");
    let f = file_read(&p.roots, &readme.to_string_lossy(), 0).unwrap();
    assert_eq!(
        (f.text.as_str(), f.total, f.binary),
        ("# App\nIt ships.\n", 16, false)
    );
    let big = p.app.join("big.txt");
    std::fs::write(&big, "é".repeat(READ_PAGE)).unwrap();
    let f = file_read(&p.roots, &big.to_string_lossy(), 1).unwrap();
    assert_eq!(f.offset, 2, "starts on the next character");
    assert!(f.text.len() <= READ_PAGE && f.text.chars().all(|c| c == 'é'));
    assert_eq!(f.total, 2 * READ_PAGE as u64);
    std::fs::write(p.app.join("logo.png"), [0x89, b'P', 0, 0]).unwrap();
    let f = file_read(&p.roots, &p.app.join("logo.png").to_string_lossy(), 0).unwrap();
    assert!(f.binary && f.text.is_empty());
    let dir = file_read(&p.roots, &p.app.to_string_lossy(), 0).unwrap_err();
    assert_eq!(dir.code, "invalid", "a folder is not read");
}

/// The threads this computer runs, with their status and portable id; projects with their git remote.
#[test]
fn threads_and_projects_are_listed_with_status_and_remote() {
    let p = pc();
    let m = crate::sync::Mutex::new(Store::memory_db().unwrap());
    let s = || m.lock().unwrap();
    let a = s().create_thread("Fix the build", "claude", None).unwrap();
    let b = s().create_thread("Write the notes", "codex", None).unwrap();
    s().set_status(b, "idle").unwrap();
    // A portable id comes from the device sync or an ask to run elsewhere, never from a listing.
    let uid = s().sync_uid("thread", &b.to_string()).unwrap();
    let here = Here {
        name: "Studio",
        roots: &p.roots,
    };
    let v = call(&m, &here, "threads_list", &json!({})).unwrap();
    let rows = v["threads"].as_array().unwrap();
    let titles: Vec<&str> = rows.iter().map(|t| t["title"].as_str().unwrap()).collect();
    assert!(
        titles.contains(&"Fix the build") && titles.contains(&"Write the notes"),
        "{v}"
    );
    let notes = rows
        .iter()
        .find(|t| t["title"] == "Write the notes")
        .unwrap();
    assert_eq!(notes["status"], "idle");
    assert_eq!(notes["uid"], uid.as_str(), "the portable id it has");
    let fix = rows.iter().find(|t| t["title"] == "Fix the build").unwrap();
    assert!(
        fix["uid"].is_null(),
        "none is made for a thread without one: {fix}"
    );
    let _ = a;
    let one = call(&m, &here, "threads_list", &json!({ "limit": 1 })).unwrap();
    assert_eq!(one["threads"].as_array().unwrap().len(), 1);

    let git = p.app.join(".git");
    std::fs::create_dir_all(&git).unwrap();
    std::fs::write(
        git.join("config"),
        "[remote \"origin\"]\n\turl = git@github.com:acme/app.git\n",
    )
    .unwrap();
    let app = p.app.to_string_lossy().into_owned();
    let site = p.outside.to_string_lossy().into_owned();
    assert!(s().add_project("app", "app", &app).unwrap());
    assert!(s().add_project("site", "site", &site).unwrap());
    let v = call(&m, &here, "projects_list", &json!({})).unwrap();
    assert_eq!(
        v["projects"],
        json!([
            { "name": "app", "path": app, "remote": "github.com/acme/app" },
            { "name": "site", "path": site, "remote": null },
        ])
    );
    let d = call(&m, &here, "env_describe", &json!({})).unwrap();
    assert_eq!(
        (d["name"].as_str(), d["online"].as_bool()),
        (Some("Studio"), Some(true))
    );
    assert_eq!(d["os"], std::env::consts::OS);
}

/// A computer with more projects than one answer carries lists the first `DIR_MAX` of them.
#[test]
fn a_projects_list_is_bounded() {
    let s = Store::memory_db().unwrap();
    for i in 0..=DIR_MAX {
        let path = format!("/srv/code/p{i}");
        assert!(s.add_project(&path, &format!("p{i}"), &path).unwrap());
    }
    assert_eq!(projects_list(&s).unwrap().len(), DIR_MAX);
}

/// The roots of a computer with more project folders than one answer carries: the first `DIR_MAX`, and `more` says so.
#[test]
fn the_roots_listing_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let projects: Vec<PathBuf> = (0..=DIR_MAX)
        .map(|i| {
            let p = dir.path().join(format!("p{i}"));
            std::fs::create_dir_all(&p).unwrap();
            p
        })
        .collect();
    let roots = Roots::new(None, &projects, &[]);
    let listed = dir_list(&roots, None).unwrap();
    assert_eq!(listed.entries.len(), DIR_MAX);
    assert!(listed.more, "the answer says it was cut");
    let few = dir_list(&Roots::new(None, &projects[..2], &[]), None).unwrap();
    assert_eq!((few.entries.len(), few.more), (2, false));
}

/// Every table's rows, in order: what a listing must leave as it found it.
fn every_row(s: &Store) -> Vec<(String, Vec<String>)> {
    let tables: Vec<String> = (s
        .conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name"))
    .unwrap()
    .query_map([], |r| r.get(0))
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap();
    (tables.into_iter())
        .map(|t| {
            let sql = format!("SELECT quote(rowid) FROM \"{t}\" ORDER BY rowid");
            let rows = match s.conn.prepare(&sql) {
                Ok(mut st) => (st.query_map([], |r| r.get::<_, String>(0)))
                    .unwrap()
                    .collect::<rusqlite::Result<_>>()
                    .unwrap(),
                Err(_) => vec![],
            };
            let uids = match t.as_str() {
                "sync_uids" => (s
                    .conn
                    .prepare("SELECT kind||' '||local||' '||uid FROM sync_uids ORDER BY 1"))
                .unwrap()
                .query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap(),
                _ => vec![],
            };
            (t, rows.into_iter().chain(uids).collect())
        })
        .collect()
}

/// Another computer asking for the threads changes nothing here: a thread that has no portable id yet is listed
/// without one, and none is made for it.
#[test]
fn a_listing_leaves_the_store_as_it_found_it() {
    let p = pc();
    let m = crate::sync::Mutex::new(Store::memory_db().unwrap());
    let fresh = m
        .lock()
        .unwrap()
        .create_thread("Never synced", "claude", None)
        .unwrap();
    let before = every_row(&m.lock().unwrap());
    let here = Here {
        name: "Studio",
        roots: &p.roots,
    };
    let v = call(&m, &here, "threads_list", &json!({})).unwrap();
    assert_eq!(
        every_row(&m.lock().unwrap()),
        before,
        "the listing wrote nothing"
    );
    let row = (v["threads"].as_array().unwrap().iter())
        .find(|t| t["title"] == "Never synced")
        .unwrap_or_else(|| panic!("listed: {v}"));
    assert!(row["uid"].is_null(), "no portable id yet: {row}");
    let _ = fresh;
}

/// A folder far larger than a listing is looked at only so far: the scan stops at [`SCAN_MAX`] entries and says there
/// is more, so a huge folder cannot hold the channel. Here every entry is a link out of the roots, so none is shown,
/// and only a bounded scan can tell there may be more.
#[cfg(unix)]
#[test]
fn a_huge_folder_is_scanned_only_so_far() {
    let p = pc();
    let big = p.app.join("big");
    std::fs::create_dir_all(&big).unwrap();
    let away = p.elsewhere.join("plans.md");
    for i in 0..SCAN_MAX + 10 {
        std::os::unix::fs::symlink(&away, big.join(format!("l{i}"))).unwrap();
    }
    let d = dir_list(&p.roots, Some(&big.to_string_lossy())).unwrap();
    assert_eq!(
        (d.entries.len(), d.more),
        (0, true),
        "the scan stopped at the cap and says so"
    );
}

/// The file read is the file that was checked: one that passed the check and was then swapped for a link to a file
/// outside the roots is refused, its text never read.
#[cfg(unix)]
#[test]
fn a_file_swapped_for_a_link_after_the_check_is_refused() {
    let p = pc();
    let readme = p.app.join("README.md");
    let checked = p.roots.allows(&readme.to_string_lossy()).unwrap();
    std::fs::remove_file(&readme).unwrap();
    std::os::unix::fs::symlink(p.elsewhere.join("plans.md"), &readme).unwrap();
    let got = read_allowed(&p.roots, &checked, &readme.to_string_lossy(), 0);
    assert!(
        got.as_ref().is_err_and(|e| e.code == "refused"),
        "the swapped link is refused: {got:?}"
    );
}

/// A folder above the file swapped for a link after the check is not followed out of the roots: what was opened is
/// checked again by its own path, not the name that was checked.
#[cfg(unix)]
#[test]
fn a_folder_above_swapped_for_a_link_after_the_check_is_refused() {
    let p = pc();
    let docs = p.app.join("docs");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("plans.md"), "shared").unwrap();
    let file = docs.join("plans.md");
    let checked = p.roots.allows(&file.to_string_lossy()).unwrap();
    std::fs::remove_dir_all(&docs).unwrap();
    std::os::unix::fs::symlink(&p.elsewhere, &docs).unwrap();
    let got = read_allowed(&p.roots, &checked, &file.to_string_lossy(), 0);
    assert!(
        got.as_ref().is_err_and(|e| e.code == "refused"),
        "the folder swapped for a link is refused: {got:?}"
    );
}

/// A named pipe in a shared folder is no file: refused at once, never waited on for a writer that never comes.
#[cfg(unix)]
#[test]
fn a_named_pipe_is_refused_at_once() {
    use std::os::unix::ffi::OsStrExt;
    let p = pc();
    let pipe = p.app.join("pipe");
    let name = std::ffi::CString::new(pipe.as_os_str().as_bytes()).unwrap();
    // SAFETY: a valid C string for the call's length; mkfifo only reads it.
    assert_eq!(
        unsafe { libc::mkfifo(name.as_ptr(), 0o600) },
        0,
        "the pipe is made"
    );
    let (tx, rx) = std::sync::mpsc::channel();
    let (roots, path) = (p.roots.clone(), pipe.to_string_lossy().into_owned());
    std::thread::spawn(move || tx.send(file_read(&roots, &path, 0).map(|_| ())));
    let got = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the read answers without waiting for a writer");
    assert!(
        got.as_ref().is_err_and(|e| e.code == "invalid"),
        "a pipe is not a file: {got:?}"
    );
}

/// Whether a file is text is decided by its first 8 KiB, wherever the page starts: a binary file read past 8 KiB is
/// still binary.
#[test]
fn a_binary_file_is_binary_at_any_offset() {
    let p = pc();
    let bin = p.app.join("blob.bin");
    let mut bytes = vec![0u8; 16];
    bytes.extend(std::iter::repeat_n(b'a', 20_000));
    std::fs::write(&bin, &bytes).unwrap();
    let path = bin.to_string_lossy().into_owned();
    for offset in [0, 9_000] {
        let f = file_read(&p.roots, &path, offset).unwrap();
        assert!(
            f.binary && f.text.is_empty(),
            "offset {offset}: binary {} with {} bytes of text",
            f.binary,
            f.text.len()
        );
    }
}

/// Another computer reads a thread's finished messages after the one it holds, in bounded pages: from the start (no
/// `after`) it gets the newest page; after a message, the ones that follow, with `more` while others follow; a reply
/// still streaming is not finished and is left out until it is; a long body is cut and says so. A copy of another
/// computer's thread is that computer's to answer, and a thread not here is not found.
#[test]
fn a_threads_finished_messages_come_in_pages_after_a_uid() {
    let p = pc();
    let m = crate::sync::Mutex::new(Store::memory_db().unwrap());
    let s = || m.lock().unwrap();
    let t = s().create_thread("Fix the build", "claude", None).unwrap();
    let uid = s().sync_uid("thread", &t.to_string()).unwrap();
    s().add_message(t, "user", "text", "Why does it fail?")
        .unwrap();
    s().add_message(t, "agent", "text", "The lockfile.")
        .unwrap();
    s().add_message(t, "user", "text", "Fix it.").unwrap();
    // A run's reply streams as pieces, as a live turn writes it.
    s().add_run_text_events_as("run-1", t, "claude", &["On ".into(), "it.".into()])
        .unwrap();
    let here = Here {
        name: "Studio",
        roots: &p.roots,
    };
    let page = |after: Option<&str>| {
        call(
            &m,
            &here,
            "thread_messages",
            &json!({ "thread": uid, "after": after }),
        )
        .map(|v| serde_json::from_value::<EnvMessages>(v).unwrap())
    };
    let all = page(None).unwrap();
    let words: Vec<&str> = all.messages.iter().map(|m| m.body.as_str()).collect();
    assert_eq!(
        words,
        ["Why does it fail?", "The lockfile.", "Fix it."],
        "the streaming reply is not finished"
    );
    assert!(!all.more);
    let first = all.messages[0].uid.clone();
    let rest = page(Some(&first)).unwrap();
    assert_eq!(
        rest.messages
            .iter()
            .map(|m| m.body.as_str())
            .collect::<Vec<_>>(),
        ["The lockfile.", "Fix it."]
    );
    assert_eq!(
        rest.messages[0].uid, all.messages[1].uid,
        "each carries the uid the sync carries it under"
    );
    // The reply ends (a row that is not its text follows it): it is one finished message now.
    s().add_message(t, "user", "text", "Thanks.").unwrap();
    let last = all.messages[2].uid.clone();
    let after = page(Some(&last)).unwrap();
    // A reply's body is the text event it was stored as, as the sync carries it.
    let said = |m: &EnvMessage| match serde_json::from_str::<Value>(&m.body) {
        Ok(v) if v["type"] == "text" => v["delta"].as_str().unwrap_or_default().to_string(),
        _ => m.body.clone(),
    };
    assert_eq!(
        after.messages.iter().map(said).collect::<Vec<_>>(),
        ["On it.", "Thanks."]
    );
    // Pages: one page of the first MESSAGES_PAGE after a message, with more after it.
    for n in 0..MESSAGES_PAGE + 5 {
        s().add_message(t, "user", "text", &format!("Note {n}."))
            .unwrap();
    }
    let long = page(Some(&first)).unwrap();
    assert_eq!(long.messages.len(), MESSAGES_PAGE);
    assert!(long.more, "others follow");
    // A body past MESSAGE_MAX is cut; a page holds at most MESSAGES_BYTES of bodies, and always its first message.
    let big = "x".repeat(MESSAGE_MAX + 10);
    let newest = page(None).unwrap().messages.last().unwrap().uid.clone();
    for _ in 0..5 {
        s().add_message(t, "agent", "text", &big).unwrap();
    }
    let cut = page(Some(&newest)).unwrap();
    assert!(cut.messages[0].cut && cut.messages[0].body.len() == MESSAGE_MAX);
    assert_eq!(cut.messages.len(), MESSAGES_BYTES / MESSAGE_MAX);
    assert!(cut.more, "the rest follow in the next page");

    let copy = s().create_thread("Studio's", "claude", None).unwrap();
    let copy_uid = s().sync_uid("thread", &copy.to_string()).unwrap();
    s().conn
        .execute(
            "INSERT INTO sync_thread_owner(id,device) VALUES(?1,'other-device')",
            [copy],
        )
        .unwrap();
    let e = call(&m, &here, "thread_messages", &json!({ "thread": copy_uid })).unwrap_err();
    assert_eq!((e.code, e.message.as_str()), ("refused", NOT_OWNED));
    let e = call(&m, &here, "thread_messages", &json!({ "thread": "f00d" })).unwrap_err();
    assert_eq!((e.code, e.message.as_str()), ("not_found", NO_THREAD));
}

/// An imported thread's lines never travel: each has a uid of its own here, but no other computer reads them, even when
/// something here gave the thread a portable id.
#[test]
fn an_imported_threads_lines_are_never_answered() {
    let p = pc();
    let m = crate::sync::Mutex::new(Store::memory_db().unwrap());
    let session = crate::history_import::Session {
        key: "claude:past".into(),
        title: "Past session".into(),
        at: 1,
        lines: vec![crate::history_import::Line {
            role: "user",
            at: 1,
            text: "an old question".into(),
        }],
        long_lines: 0,
    };
    assert!(m
        .lock()
        .unwrap()
        .import_session("claude", &session)
        .unwrap());
    let t = (m.lock().unwrap().threads().unwrap().into_iter())
        .find(|t| t.title == "Past session")
        .unwrap()
        .id;
    let uid = m
        .lock()
        .unwrap()
        .sync_uid("thread", &t.to_string())
        .unwrap();
    let here = Here {
        name: "Studio",
        roots: &p.roots,
    };
    let e = call(&m, &here, "thread_messages", &json!({ "thread": uid })).unwrap_err();
    assert_eq!((e.code, e.message.as_str()), ("not_found", NO_THREAD));
}

/// A computer's shell names the threads it owns that its other computers know (a portable id), each with its status,
/// and the questions its runs wait on by the thread's portable id; a thread with no portable id, a copy of another
/// computer's thread and a question in such a thread are left out.
#[test]
fn the_shell_names_this_computers_threads_with_their_status_and_its_questions() {
    let s = Store::memory_db().unwrap();
    let a = s.create_thread("Fix the build", "claude", None).unwrap();
    s.set_status(a, "running").unwrap();
    let a_uid = s.sync_uid("thread", &a.to_string()).unwrap();
    let quiet = s.create_thread("Never synced", "claude", None).unwrap();
    let copy = s.create_thread("Studio's", "claude", None).unwrap();
    s.sync_uid("thread", &copy.to_string()).unwrap();
    s.conn
        .execute(
            "INSERT INTO sync_thread_owner(id,device) VALUES(?1,'other-device')",
            [copy],
        )
        .unwrap();
    let ask = |id: &str| ShellApproval {
        id: id.into(),
        thread: String::new(),
        label: "Run cargo test".into(),
        tool: "Bash".into(),
    };
    let sh = shell(&s, &[(a, ask("q1")), (quiet, ask("q2"))]).unwrap();
    assert_eq!(
        sh.threads
            .iter()
            .map(|t| (t.uid.as_str(), t.title.as_str(), t.status.as_str()))
            .collect::<Vec<_>>(),
        [(a_uid.as_str(), "Fix the build", "running")]
    );
    assert_eq!(
        sh.approvals,
        vec![ShellApproval {
            thread: a_uid.clone(),
            ..ask("q1")
        }]
    );
}

/// However many threads and questions there are and however long their text, a whole shell fits one item of a watch
/// ([`SHELL_BYTES`]): titles, statuses, labels, tools and question ids are cut, and the questions are the first
/// [`APPROVALS_MAX`]. Each character here takes six bytes as JSON, the most one can. Control: a short title goes whole.
#[test]
fn a_whole_shell_always_fits_one_item() {
    let s = Store::memory_db().unwrap();
    let long = "\u{1}".repeat(10_000);
    for _ in 0..THREADS_MAX {
        let t = s.create_thread(&long, "claude", None).unwrap();
        s.sync_uid("thread", &t.to_string()).unwrap();
    }
    let short = s.create_thread("Fix the build", "claude", None).unwrap();
    s.sync_uid("thread", &short.to_string()).unwrap();
    let asked: Vec<(i64, ShellApproval)> = (0..4 * APPROVALS_MAX)
        .map(|_| {
            let a = ShellApproval {
                id: long.clone(),
                thread: String::new(),
                label: long.clone(),
                tool: long.clone(),
            };
            (short, a)
        })
        .collect();
    let sh = shell(&s, &asked).unwrap();
    let bytes = serde_json::to_vec(&sh).unwrap().len();
    assert!(bytes <= SHELL_BYTES, "a whole shell is {bytes} bytes");
    assert_eq!(
        (sh.threads.len(), sh.approvals.len()),
        (THREADS_MAX, APPROVALS_MAX)
    );
    let _ = (sh.threads.iter())
        .find(|t| t.title == "Fix the build")
        .expect("control: a short title goes whole");
}
