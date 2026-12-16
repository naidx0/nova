use super::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

/// A thread folder of its own with a picture, a page, a secret and one of Sequence's own folders in it, and a folder
/// beside it the thread does not own.
struct Folder {
    _dir: tempfile::TempDir,
    root: PathBuf,
    beside: PathBuf,
    own: PathBuf,
}

fn folder() -> Folder {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("app");
    let beside = dir.path().join("beside");
    let own = root.join(".sequence");
    for d in [&root.join("shots"), &beside, &own] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(root.join("shots").join("home.png"), PNG).unwrap();
    std::fs::write(root.join("index.html"), "<h1>Hello</h1>").unwrap();
    std::fs::write(root.join(".env"), "TOKEN=planted-not-real\n").unwrap();
    std::fs::write(own.join("notes.txt"), "own").unwrap();
    std::fs::write(beside.join("plans.png"), PNG).unwrap();
    Folder {
        _dir: dir,
        root,
        beside,
        own,
    }
}

fn refused(r: Result<Page, ApiError>) -> (&'static str, String) {
    let e = r.unwrap_err();
    (e.code, e.message)
}

#[test]
fn a_picture_is_shown_only_when_its_bytes_are_the_picture_its_name_says() {
    let name = |n: &str| PathBuf::from(n);
    assert_eq!(shown_as(&name("a.png"), PNG).unwrap(), "image/png");
    assert_eq!(
        shown_as(&name("a.JPG"), &[0xFF, 0xD8, 0xFF, 0xE0]).unwrap(),
        "image/jpeg"
    );
    assert_eq!(
        shown_as(&name("a.gif"), b"GIF89a....").unwrap(),
        "image/gif"
    );
    assert_eq!(
        shown_as(&name("a.webp"), b"RIFF\0\0\0\0WEBPVP8 ").unwrap(),
        "image/webp"
    );
    assert_eq!(
        shown_as(&name("a.html"), b"<h1>x</h1>").unwrap(),
        "text/html"
    );
    assert_eq!(shown_as(&name("a.rs"), b"fn a() {}").unwrap(), "text/plain");
    let e = shown_as(&name("a.png"), b"<script>").unwrap_err();
    assert_eq!((e.code, e.message.as_str()), ("refused", NOT_A_PICTURE));
    let e = shown_as(&name("a.html"), b"<h1>\0</h1>").unwrap_err();
    assert_eq!((e.code, e.message.as_str()), ("refused", NOT_SHOWN));
    let e = shown_as(&name("a.bin"), b"\0\x01").unwrap_err();
    assert_eq!(e.message, NOT_SHOWN);
}

#[test]
fn a_thread_file_is_read_in_pages_under_its_folder() {
    let f = folder();
    let shot = thread_file(&f.root, "shots/home.png", 0, &[]).unwrap();
    assert_eq!((shot.mime, shot.bytes.as_slice()), ("image/png", PNG));
    assert_eq!(shot.total, PNG.len() as u64);
    let page = thread_file(&f.root, &shown(&f.root.join("index.html")), 0, &[]).unwrap();
    assert_eq!(
        (page.mime, page.bytes.as_slice()),
        ("text/html", &b"<h1>Hello</h1>"[..])
    );
    // A file longer than a page comes in two, each from its offset.
    let big = [PNG, &vec![7u8; PAGE + 10]].concat();
    std::fs::write(f.root.join("big.png"), &big).unwrap();
    let one = thread_file(&f.root, "big.png", 0, &[]).unwrap();
    assert_eq!(one.bytes.len(), PAGE);
    let two = thread_file(&f.root, "big.png", PAGE as u64, &[]).unwrap();
    assert!([one.bytes, two.bytes].concat() == big);
    assert!(thread_file(&f.root, "big.png", big.len() as u64 + 1, &[]).is_err());
}

#[test]
fn a_thread_file_too_large_or_not_shown_is_refused() {
    let f = folder();
    let huge = std::fs::File::create(f.root.join("huge.png")).unwrap();
    huge.set_len(FILE_MAX + 1).unwrap();
    drop(huge);
    assert_eq!(
        refused(thread_file(&f.root, "huge.png", 0, &[])),
        ("refused", TOO_LARGE.into())
    );
    std::fs::write(f.root.join("fake.png"), "<script>alert(1)</script>").unwrap();
    assert_eq!(
        refused(thread_file(&f.root, "fake.png", 0, &[])),
        ("refused", NOT_A_PICTURE.into())
    );
    std::fs::write(f.root.join("blob.bin"), [0u8, 1, 2]).unwrap();
    assert_eq!(
        refused(thread_file(&f.root, "blob.bin", 0, &[])),
        ("refused", NOT_SHOWN.into())
    );
}

#[test]
fn a_path_out_of_the_threads_folder_is_refused() {
    let f = folder();
    let out = ("refused", NOT_IN_THREAD.to_string());
    assert_eq!(
        refused(thread_file(&f.root, "../beside/plans.png", 0, &[])),
        out
    );
    assert_eq!(
        refused(thread_file(&f.root, "shots/../../beside/plans.png", 0, &[])),
        out
    );
    let elsewhere = shown(&f.beside.join("plans.png"));
    assert_eq!(refused(thread_file(&f.root, &elsewhere, 0, &[])), out);
    // An absolute path that walks up out of the folder is resolved before it is judged.
    let up = shown(&f.root.join("..").join("beside").join("plans.png"));
    assert_eq!(refused(thread_file(&f.root, &up, 0, &[])), out);
    assert_eq!(refused(thread_file(&f.root, ".env", 0, &[])).1, SECRET);
    assert_eq!(
        refused(thread_file(
            &f.root,
            ".sequence/notes.txt",
            0,
            std::slice::from_ref(&f.own)
        ))
        .1,
        SECRET
    );
    // A thread that runs inside one of Sequence's own folders (a worktree it keeps) still has its own files.
    assert!(thread_file(&f.own, "notes.txt", 0, std::slice::from_ref(&f.own)).is_ok());
    assert!(
        thread_file(&f.root, "shots", 0, &[]).is_err(),
        "a folder is no file"
    );
    assert!(thread_file(&f.root.join("gone"), "a.png", 0, &[]).is_err());
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_threads_folder_is_refused() {
    let f = folder();
    std::os::unix::fs::symlink(f.beside.join("plans.png"), f.root.join("plans.png")).unwrap();
    std::os::unix::fs::symlink(&f.beside, f.root.join("linked")).unwrap();
    for path in ["plans.png", "linked/plans.png"] {
        assert_eq!(
            refused(thread_file(&f.root, path, 0, &[])),
            ("refused", NOT_IN_THREAD.into()),
            "{path}"
        );
    }
}

#[test]
fn only_a_thread_this_computer_runs_names_its_folder_and_artifacts() {
    let f = folder();
    let s = Store::memory_db().unwrap();
    let t = (s.create_thread_as("Site", "claude", None, "chat", Some(&shown(&f.root)))).unwrap();
    let uid = s.sync_uid("thread", &t.to_string()).unwrap();
    assert_eq!(real(&thread_folder(&s, &uid).unwrap()), real(&f.root));
    let loose = s.create_thread("Loose", "claude", None).unwrap();
    let loose_uid = s.sync_uid("thread", &loose.to_string()).unwrap();
    assert_eq!(
        thread_folder(&s, &loose_uid).unwrap_err().message,
        NO_FOLDER
    );
    let copy = s.create_thread("Studio's", "claude", None).unwrap();
    let copy_uid = s.sync_uid("thread", &copy.to_string()).unwrap();
    s.conn
        .execute(
            "INSERT INTO sync_thread_owner(id,device) VALUES(?1,'other-device')",
            [copy],
        )
        .unwrap();
    let e = thread_folder(&s, &copy_uid).unwrap_err();
    assert_eq!((e.code, e.message.as_str()), ("refused", NOT_OWNED));
    assert_eq!(
        thread_artifacts(&s, &copy_uid).unwrap_err().message,
        NOT_OWNED
    );
    assert_eq!(thread_folder(&s, "f00d").unwrap_err().message, NO_THREAD);

    s.add_message(t, "user", "text", "Make a page").unwrap();
    let prompt = s.message_uid(s.messages(t, 0, 1).unwrap()[0].id).unwrap();
    // Longer than a page, inside what the store keeps of an artifact.
    let page = "<h1>Hi</h1>".repeat(PAGE / 8);
    assert!(page.len() > PAGE && page.len() < crate::artifacts::MAX_BYTES);
    let a = s
        .add_artifact(
            t,
            "index.html",
            "Index",
            "index.html",
            "html",
            "html",
            &page,
        )
        .unwrap();
    let listed = thread_artifacts(&s, &uid).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], a.id);
    assert_eq!(listed[0]["turn"], json!(prompt));
    assert!(
        listed[0].get("content").is_none(),
        "content comes a page at a time"
    );
    let one = artifact_page(&s, &uid, a.id, 0).unwrap();
    assert_eq!(one.mime, "text/html");
    let two = artifact_page(&s, &uid, a.id, PAGE as u64).unwrap();
    assert!([one.bytes, two.bytes].concat() == page.as_bytes());
    // Another thread's artifact is not this thread's to give.
    let other = s
        .add_artifact(loose, "x.md", "X", "x.md", "markdown", "markdown", "words")
        .unwrap();
    assert!(artifact_page(&s, &uid, other.id, 0).is_err());
    assert!(artifact_page(&s, &copy_uid, a.id, 0).is_err());
}

#[test]
fn a_guest_names_only_plain_relative_paths() {
    let f = folder();
    let absolute = shown(&f.root.join("index.html"));
    for bad in [
        "",
        "../beside/plans.png",
        "shots/../../beside",
        "./index.html",
        &absolute,
    ] {
        assert_eq!(guest_path(bad).unwrap_err().message, NOT_IN_THREAD, "{bad}");
    }
    assert!(guest_path("shots/home.png").is_ok());
}

#[test]
fn a_guest_reads_a_file_by_its_relative_name_and_never_learns_the_hosts_path() {
    let f = folder();
    let page = guest_file(&f.root, "index.html", 0, &[], FILE_MAX).unwrap();
    assert_eq!(page.path, "index.html");
    assert_eq!(page.bytes, b"<h1>Hello</h1>");
    let gone = guest_file(&f.root, "gone.txt", 0, &[], FILE_MAX).unwrap_err();
    assert_eq!((gone.code, gone.message.as_str()), ("not_found", NOT_THERE));
    let small = guest_file(&f.root, "index.html", 0, &[], 4).unwrap_err();
    assert_eq!(small.message, TOO_LARGE);
    let absolute = shown(&f.root.join("index.html"));
    assert_eq!(
        guest_file(&f.root, &absolute, 0, &[], FILE_MAX)
            .unwrap_err()
            .message,
        NOT_IN_THREAD
    );
    assert_eq!(
        guest_file(&f.root, "../beside/plans.png", 0, &[], FILE_MAX)
            .unwrap_err()
            .message,
        NOT_IN_THREAD
    );
}

#[test]
fn a_guest_never_sees_secrets_keys_git_or_sequences_own_folders() {
    let f = folder();
    std::fs::create_dir_all(f.root.join(".git")).unwrap();
    std::fs::write(f.root.join(".git").join("config"), "[remote]").unwrap();
    std::fs::write(f.root.join("deploy.pem"), "-----BEGIN-----").unwrap();
    std::fs::write(f.root.join("id_ed25519"), "-----BEGIN-----").unwrap();
    let own = std::slice::from_ref(&f.own);
    for name in [
        ".env",
        ".git/config",
        "deploy.pem",
        "id_ed25519",
        ".sequence/notes.txt",
    ] {
        assert!(!guest_may_see(&f.root, name, own), "{name}");
        let e = guest_file(&f.root, name, 0, own, FILE_MAX).unwrap_err();
        assert_eq!((e.code, e.message.as_str()), ("refused", SECRET), "{name}");
    }
    for name in ["index.html", "shots/home.png", ".env.example", "id_card.md"] {
        assert!(guest_may_see(&f.root, name, own), "{name}");
    }
    // A thread that runs inside one of Sequence's own folders still shows its own files.
    assert!(guest_may_see(&f.own, "notes.txt", own));
}

#[cfg(unix)]
#[test]
fn a_guest_cannot_follow_a_link_out_of_the_threads_folder() {
    let f = folder();
    std::os::unix::fs::symlink(f.beside.join("plans.png"), f.root.join("plans.png")).unwrap();
    std::os::unix::fs::symlink(&f.beside, f.root.join("linked")).unwrap();
    for path in ["plans.png", "linked/plans.png"] {
        let e = guest_file(&f.root, path, 0, &[], FILE_MAX).unwrap_err();
        assert_eq!(e.message, NOT_IN_THREAD, "{path}");
    }
}

#[test]
fn a_guest_cannot_reach_git_or_a_key_through_a_windows_alias() {
    let f = folder();
    std::fs::create_dir_all(f.root.join(".git")).unwrap();
    std::fs::write(f.root.join(".git").join("config"), "[remote]").unwrap();
    std::fs::write(f.root.join("deploy.pem"), "-----BEGIN-----").unwrap();
    for alias in [
        "deploy.pem.",
        "deploy.pem ",
        "deploy.pem::$DATA",
        ".git./config",
        ".git /config",
        "shots/home.png:hidden",
    ] {
        assert_eq!(
            guest_path(alias).unwrap_err().message,
            NOT_IN_THREAD,
            "{alias}"
        );
        assert!(
            guest_file(&f.root, alias, 0, &[], FILE_MAX).is_err(),
            "{alias}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_guest_cannot_reach_git_or_a_key_through_a_link_inside_the_folder() {
    let f = folder();
    std::fs::create_dir_all(f.root.join(".git")).unwrap();
    std::fs::write(f.root.join(".git").join("config"), "[remote]").unwrap();
    std::fs::write(f.root.join("deploy.pem"), "-----BEGIN-----").unwrap();
    std::os::unix::fs::symlink(f.root.join(".git").join("config"), f.root.join("notes.txt"))
        .unwrap();
    std::os::unix::fs::symlink(f.root.join("deploy.pem"), f.root.join("readme.md")).unwrap();
    std::os::unix::fs::symlink(f.root.join(".git"), f.root.join("meta")).unwrap();
    for path in ["notes.txt", "readme.md", "meta/config"] {
        let e = guest_file(&f.root, path, 0, &[], FILE_MAX).unwrap_err();
        assert_eq!((e.code, e.message.as_str()), ("refused", SECRET), "{path}");
    }
}

#[cfg(windows)]
#[test]
fn a_guest_cannot_reach_git_through_a_short_name() {
    let f = folder();
    std::fs::create_dir_all(f.root.join(".git")).unwrap();
    std::fs::write(f.root.join(".git").join("config"), "[remote]").unwrap();
    // A volume without 8.3 names has no `GIT~1`: then there is nothing to reach and the read fails anyway.
    let e = guest_file(&f.root, "GIT~1/config", 0, &[], FILE_MAX).unwrap_err();
    assert_ne!(e.code, "ok");
    if f.root.join("GIT~1").join("config").exists() {
        assert_eq!(e.message, SECRET);
    }
}

/// A folder of pasted pictures (one with a space in its path, as the app's own folder has), a folder beside it, and a
/// store with thread "Pasted" whose prompt pasted `shot` and thread "Other" that pasted nothing.
struct Pastes {
    _dir: tempfile::TempDir,
    dir: PathBuf,
    beside: PathBuf,
    store: Store,
    pasted: i64,
    other: i64,
}

const SHOT: &str = "1734300000000-0123456789abcdef01234567.png";

fn at(dir: &Path, name: &str) -> String {
    shown(&dir.join(name))
}

/// `body`'s prompt in thread "Pasted", with `shot` at `dir/SHOT` as the app saves one.
fn pastes(body: impl Fn(&str) -> String) -> Pastes {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Application Support").join("attachments");
    let beside = tmp.path().join("beside");
    for d in [&dir, &beside] {
        std::fs::create_dir_all(d).unwrap();
    }
    let dir = real(&dir).unwrap();
    std::fs::write(dir.join(SHOT), PNG).unwrap();
    let store = Store::memory_db().unwrap();
    let pasted = store.create_thread("Pasted", "claude", None).unwrap();
    let other = store.create_thread("Other", "claude", None).unwrap();
    store
        .add_message(pasted, "user", "text", &body(&at(&dir, SHOT)))
        .unwrap();
    store
        .add_message(other, "user", "text", "Nothing pasted here")
        .unwrap();
    Pastes {
        _dir: tmp,
        dir,
        beside,
        store,
        pasted,
        other,
    }
}

/// The app's own way of writing a pasted path into a prompt: as it is, or quoted when it has a space.
fn pasted_as(path: &str) -> String {
    let token = if path.contains(' ') {
        serde_json::to_string(path).unwrap()
    } else {
        path.to_string()
    };
    format!("What is wrong here?\n@{token}")
}

#[test]
fn a_picture_pasted_into_a_thread_is_read_from_the_attachments_folder() {
    let p = pastes(pasted_as);
    let path = at(&p.dir, SHOT);
    let page = pasted(&p.store, p.pasted, Some(&p.dir), &path, 0).unwrap();
    assert_eq!(
        (page.mime, page.total, page.bytes.as_slice()),
        ("image/png", PNG.len() as u64, PNG)
    );
    // The portable id answers another computer the same way.
    let uid = p.store.sync_uid("thread", &p.pasted.to_string()).unwrap();
    let page = pasted_page(&p.store, &uid, Some(&p.dir), &path, 0).unwrap();
    assert_eq!(page.bytes, PNG);
    // A bare path (no space) is pasted without quotes.
    let tmp = tempfile::tempdir().unwrap();
    let bare = real(tmp.path()).unwrap();
    std::fs::write(bare.join(SHOT), PNG).unwrap();
    let t = p.store.create_thread("Bare", "claude", None).unwrap();
    let path = at(&bare, SHOT);
    assert!(!path.contains(' '));
    p.store
        .add_message(t, "user", "text", &pasted_as(&path))
        .unwrap();
    assert!(pasted(&p.store, t, Some(&bare), &path, 0).is_ok());
}

#[test]
fn a_windows_path_with_a_space_is_found_though_its_prompt_escapes_the_backslashes() {
    // The composer JSON-quotes a path with a space, so the prompt holds `C:\\Users\\...`: the stored text never
    // contains the path as given, only its escaped form.
    let path = format!(r"C:\Users\John Smith\AppData\Roaming\Sequence\attachments\{SHOT}");
    let body = pasted_as(&path);
    assert!(body.contains(r"C:\\Users\\John Smith") && !body.contains(&path));
    let store = Store::memory_db().unwrap();
    let t = store.create_thread("Pasted", "claude", None).unwrap();
    let other = store.create_thread("Other", "claude", None).unwrap();
    store.add_message(t, "user", "text", &body).unwrap();
    assert!(pasted_by(&store, t, SHOT, &path).unwrap());
    // Same name, another folder or another thread: not this paste.
    let elsewhere = format!(r"C:\Users\John Smith\Desktop\{SHOT}");
    assert!(!pasted_by(&store, t, SHOT, &elsewhere).unwrap());
    assert!(!pasted_by(&store, other, SHOT, &path).unwrap());
}

#[test]
fn a_picture_another_thread_pasted_or_no_prompt_pasted_is_refused() {
    let p = pastes(pasted_as);
    let path = at(&p.dir, SHOT);
    let no = ("refused", NOT_PASTED.to_string());
    assert_eq!(
        refused(pasted(&p.store, p.other, Some(&p.dir), &path, 0)),
        no
    );
    // Named without its @, or as the start of a longer path, it was not pasted.
    for body in [
        format!("see {path}"),
        format!("@{path}.png"),
        format!("x@{path}"),
    ] {
        let p = pastes(|_| body.clone());
        assert_eq!(
            refused(pasted(&p.store, p.pasted, Some(&p.dir), &path, 0)),
            no,
            "{body}"
        );
    }
    // A reply that names it does not paste it.
    let p = pastes(|_| "hi".into());
    (p.store)
        .add_message(p.pasted, "agent", "text", &pasted_as(&path))
        .unwrap();
    assert_eq!(
        refused(pasted(&p.store, p.pasted, Some(&p.dir), &path, 0)),
        no
    );
    // With no attachments folder known nothing is read.
    let p = pastes(pasted_as);
    assert_eq!(refused(pasted(&p.store, p.pasted, None, &path, 0)), no);
}

#[test]
fn a_pasted_path_out_of_the_attachments_folder_is_refused() {
    let p = pastes(|_| String::new());
    let name = "1734300000001-0123456789abcdef01234567.png";
    std::fs::write(p.beside.join(name), PNG).unwrap();
    std::fs::write(p.dir.join("notes.png"), PNG).unwrap();
    std::fs::create_dir_all(p.dir.join("sub")).unwrap();
    std::fs::write(p.dir.join("sub").join(name), PNG).unwrap();
    let paths = [
        at(&p.beside, name),
        format!("{}/../beside/{name}", shown(&p.dir)),
        at(&p.dir, "notes.png"),
        at(&p.dir.join("sub"), name),
        name.to_string(),
    ];
    for path in paths {
        // Pasted by the thread's own prompt, and still refused.
        (p.store)
            .add_message(p.pasted, "user", "text", &pasted_as(&path))
            .unwrap();
        assert_eq!(
            refused(pasted(&p.store, p.pasted, Some(&p.dir), &path, 0)),
            ("refused", NOT_PASTED.into()),
            "{path}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_pasted_link_out_of_the_attachments_folder_is_refused() {
    let p = pastes(|_| String::new());
    let name = "1734300000002-0123456789abcdef01234567.png";
    std::fs::write(p.beside.join("plans.png"), PNG).unwrap();
    std::os::unix::fs::symlink(p.beside.join("plans.png"), p.dir.join(name)).unwrap();
    let path = at(&p.dir, name);
    (p.store)
        .add_message(p.pasted, "user", "text", &pasted_as(&path))
        .unwrap();
    let (code, _) = refused(pasted(&p.store, p.pasted, Some(&p.dir), &path, 0));
    assert_eq!(code, "refused");
    // Nor is a folder of pictures that is itself a link to somewhere else.
    let linked = p.beside.join("linked");
    std::os::unix::fs::symlink(&p.dir, &linked).unwrap();
    let path = at(&linked, SHOT);
    (p.store)
        .add_message(p.pasted, "user", "text", &pasted_as(&path))
        .unwrap();
    assert_eq!(
        refused(pasted(&p.store, p.pasted, Some(&p.dir), &path, 0)),
        ("refused", NOT_PASTED.into())
    );
}

#[test]
fn a_pasted_file_that_is_no_picture_or_too_large_is_refused() {
    let p = pastes(|_| String::new());
    let fake = "1734300000003-0123456789abcdef01234567.png";
    let huge = "1734300000004-0123456789abcdef01234567.gif";
    std::fs::write(p.dir.join(fake), "<script>alert(1)</script>").unwrap();
    let f = std::fs::File::create(p.dir.join(huge)).unwrap();
    f.set_len(FILE_MAX + 1).unwrap();
    for name in [fake, huge] {
        (p.store)
            .add_message(p.pasted, "user", "text", &pasted_as(&at(&p.dir, name)))
            .unwrap();
    }
    let read = |name| {
        refused(pasted(
            &p.store,
            p.pasted,
            Some(&p.dir),
            &at(&p.dir, name),
            0,
        ))
    };
    assert_eq!(read(fake), ("refused", NOT_A_PICTURE.into()));
    assert_eq!(read(huge), ("refused", TOO_LARGE.into()));
}

#[test]
fn only_a_thread_this_computer_runs_answers_for_its_pasted_pictures() {
    let p = pastes(pasted_as);
    let uid = p.store.sync_uid("thread", &p.pasted.to_string()).unwrap();
    (p.store.conn)
        .execute(
            "INSERT INTO sync_thread_owner(id,device) VALUES(?1,'other-device')",
            [p.pasted],
        )
        .unwrap();
    let e = pasted_page(&p.store, &uid, Some(&p.dir), &at(&p.dir, SHOT), 0).unwrap_err();
    assert_eq!((e.code, e.message.as_str()), ("refused", NOT_OWNED));
}
