//! A guest of a live coding thread inspects the host's workspace read only: files, changes, terminal and preview,
//! through the session and never through the device circle, Connect or the guest's own disk.
use crate::room_tests::{call, identity, isolated, join_session, start, state, stop, wait};
use seq_shell::peers::{net::MemNetwork, session_bench, KeyId};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

fn git(dir: &Path, args: &[&str]) {
    let mut c = Command::new("git");
    sequence_core::process::hide_console(&mut c);
    let out = c.arg("-C").arg(dir).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A repository with its main checkout and two worktrees, each with a change of its own. The thread runs in `mine`.
fn checkouts(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let (main, mine, other) = (root.join("main"), root.join("mine"), root.join("other"));
    std::fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q"]);
    git(&main, &["config", "user.email", "sample@example.invalid"]);
    git(&main, &["config", "user.name", "Sample"]);
    write(main.join("README.md"), "sample\n");
    write(main.join("src/lib.rs"), "fn a() {}\n");
    git(&main, &["add", "."]);
    git(&main, &["commit", "-qm", "first"]);
    for (dir, branch) in [(&mine, "mine"), (&other, "other")] {
        git(
            &main,
            &["worktree", "add", "-q", "-b", branch, dir.to_str().unwrap()],
        );
    }
    write(main.join("main-only.txt"), "main\n");
    write(other.join("other-only.txt"), "other\n");
    write(mine.join("src/lib.rs"), "fn a() {}\nfn b() {}\n");
    write(mine.join("feature.txt"), "one\ntwo\n");
    write(mine.join(".env"), "TOKEN=planted-not-real\n");
    (main, mine, other)
}

fn chat_of(app: &crate::boot::Booted) -> String {
    state(app)["rooms"][0]["chat_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn names(v: &Value) -> Vec<String> {
    let rows = v.as_array().unwrap();
    rows.iter()
        .map(|r| r.get("name").unwrap_or(r).as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn coding_guest_inspects_the_shared_worktree_and_never_its_own_disk() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("host"), &net, Arc::default(), "Aster");
    let b = start(&root.path().join("guest"), &net, Arc::default(), "Birch");
    let (main, mine, _) = checkouts(&root.path().join("repo"));
    let tid = {
        let s = a.api.store.lock().unwrap();
        let tid = s
            .create_thread_as(
                "Review",
                "codex",
                None,
                "chat",
                Some(main.to_str().unwrap()),
            )
            .unwrap();
        s.set_thread_worktree(tid, Some((mine.to_str().unwrap(), main.to_str().unwrap())))
            .unwrap();
        tid
    };
    let guest = join_session(&a, &b, &tid.to_string());
    let ask = |method: &str, args: Value| {
        let mut args = args;
        args["thread"] = guest.clone();
        call(&b, method, args)
    };

    // The guest sees the thread's own worktree: not the main checkout, not another worktree, no secret.
    let files = names(&ask("session.files.list", json!({})).unwrap());
    for name in ["README.md", "src/lib.rs", "feature.txt"] {
        assert!(files.contains(&name.to_owned()), "{name} in {files:?}");
    }
    for name in ["main-only.txt", "other-only.txt", ".env"] {
        assert!(!files.contains(&name.to_owned()), "{name} listed");
    }
    let changed = names(&ask("session.changes", json!({})).unwrap());
    assert_eq!(changed, ["src/lib.rs", "feature.txt"]);
    let file = ask("session.files.read", json!({"name":"src/lib.rs"})).unwrap();
    assert_eq!(file["after"], "fn a() {}\nfn b() {}\n");
    assert_eq!(file["before"], "fn a() {}\n");
    assert_eq!(file["read_only"], true);

    // Out of the folder, absolute, or a secret: refused, and nothing of the host's paths comes back.
    let absolute = main.join("README.md").to_string_lossy().into_owned();
    for name in ["../main/main-only.txt", ".env", ".git/config", &absolute] {
        let why = ask("session.files.read", json!({"name":name})).unwrap_err();
        assert!(!why.contains(main.to_str().unwrap()), "{why}");
    }

    // Nothing writes: no save, no shell input, and the host refuses any other method from a guest.
    assert!(ask(
        "session.files.write",
        json!({"name":"README.md","text":"x"})
    )
    .is_err());
    assert!(ask("session.terminal.write", json!({"data":"echo hi\n"})).is_err());
    let peers = a.api.live.get().unwrap().peers.get().unwrap();
    let chat = chat_of(&a);
    let refused = session_bench::serve(
        &a.api,
        peers,
        &chat,
        identity(&b),
        "session.terminal.write",
        &json!({}),
    );
    assert!(refused.is_err());

    // A key that is not in the session learns nothing, and neither side joined the other's device circle.
    let stranger = KeyId([7; 32]);
    let closed = session_bench::serve(
        &a.api,
        peers,
        &chat,
        stranger,
        "session.files.list",
        &json!({}),
    );
    assert_eq!(closed.unwrap_err(), "This shared thread is unavailable.");
    isolated(&a);
    isolated(&b);

    // The guest's copy never reads its own disk in the host's place.
    for method in ["files", "changes", "read"] {
        let why = call(&b, method, json!({"thread":guest,"name":"README.md"})).unwrap_err();
        assert_eq!(why, crate::files::SHARED_GUEST, "{method}");
    }

    // With the host gone the guest is told so, and still reads nothing of its own.
    net.cut(identity(&a), identity(&b));
    assert_eq!(
        ask("session.files.list", json!({})).unwrap_err(),
        session_bench::HOST_OFFLINE
    );
    assert_eq!(
        call(&b, "files", json!({"thread":guest})).unwrap_err(),
        crate::files::SHARED_GUEST
    );
    stop(b);
    stop(a);
}

#[test]
fn coding_guest_views_close_when_the_host_removes_them_switches_off_or_unshares() {
    let root = tempfile::tempdir().unwrap();
    let net = MemNetwork::new();
    let a = start(&root.path().join("host"), &net, Arc::default(), "Aster");
    let b = start(&root.path().join("guest"), &net, Arc::default(), "Birch");
    let c = start(&root.path().join("other"), &net, Arc::default(), "Cedar");
    let folder = root.path().join("site");
    write(folder.join("index.html"), "<h1>Sample</h1>");
    let tid = (a.api.store.lock().unwrap())
        .create_thread_as(
            "Site",
            "codex",
            None,
            "chat",
            Some(folder.to_str().unwrap()),
        )
        .unwrap();
    let thread = tid.to_string();
    let first = join_session(&a, &b, &thread);
    let second = join_session(&a, &c, &thread);

    // The host's terminal in this thread, as its pseudoterminal streams it.
    session_bench::terminal_opened(tid, "host-pty");
    let (tx, _rx) = tokio::sync::mpsc::channel(8);
    crate::terminal::stream(
        std::io::Cursor::new(b"npm test\nok\n".to_vec()),
        "host-pty",
        tx,
    );
    let ask = |app: &crate::boot::Booted, guest: &Value, method: &str, args: Value| {
        let mut args = args;
        args["thread"] = guest.clone();
        call(app, method, args)
    };
    // Nothing beyond files and changes reaches a guest until the host turns it on.
    let unshared = ask(&b, &first, "session.terminal.open", json!({})).unwrap_err();
    assert_eq!(unshared, "The host is not sharing its terminal.");
    let set = |what: Value| {
        let mut args = what;
        args["thread"] = json!(thread);
        call(&a, "session.workspace.set", args).unwrap()
    };
    assert_eq!(
        set(json!({"terminal":true})),
        json!({"preview":false,"terminal":true})
    );
    let watch = |app, guest| ask(app, guest, "session.terminal.open", json!({})).unwrap();
    let (b_view, c_view) = (watch(&b, &first), watch(&c, &second));
    assert_eq!(b_view["data"], "npm test\nok\n");
    session_bench::terminal_output("host-pty", "second\n");
    let read = |app, guest, view: &Value| {
        ask(
            app,
            guest,
            "session.terminal.read",
            json!({"handle":view["handle"],"cursor":view["cursor"]}),
        )
    };
    assert_eq!(read(&b, &first, &b_view).unwrap()["data"], "second\n");
    assert!(read(&b, &first, &json!({"handle":"guessed","cursor":0})).is_err());

    // The preview opens only once the host shares it with this session, and only while it shows this thread: the
    // host's Browser tab on another thread, or any other address, never reaches a guest.
    crate::preview::serve(&a.api);
    let other = (a.api.store.lock().unwrap())
        .create_thread_as(
            "Private",
            "codex",
            None,
            "chat",
            Some(folder.to_str().unwrap()),
        )
        .unwrap();
    let page = |gen: u64, shows: i64| {
        let state = json!({"gen":gen,"url":"http://localhost:5173/","viewport":"desktop","thread":shows.to_string()});
        call(&a, "preview.state", state).unwrap();
    };
    page(1, other);
    let preview = |url: Option<&str>| ask(&b, &first, "session.preview.open", json!({"url":url}));
    assert_eq!(
        preview(None).unwrap_err(),
        "The host is not sharing a preview."
    );
    set(json!({"preview":true}));
    for url in [
        None,
        Some("http://localhost:5173/"),
        Some("http://localhost:9999/"),
    ] {
        assert!(preview(url).is_err(), "{url:?}");
    }
    page(2, tid);
    set(json!({"preview":false}));
    assert_eq!(
        preview(None).unwrap_err(),
        "The host is not sharing a preview."
    );

    // The host removes one guest: their view closes at once and nothing more reaches them.
    let peers = a.api.live.get().unwrap().peers.get().unwrap();
    let chat = chat_of(&a);
    let member = identity(&b);
    call(
        &a,
        "session.member.remove",
        json!({"thread":thread,"member":member.to_hex()}),
    )
    .unwrap();
    let args = json!({"handle":b_view["handle"],"cursor":b_view["cursor"]});
    assert!(
        session_bench::serve(&a.api, peers, &chat, member, "session.terminal.read", &args).is_err()
    );
    assert!(read(&b, &first, &b_view).is_err());
    assert!(ask(&b, &first, "session.files.list", json!({})).is_err());
    assert_eq!(read(&c, &second, &c_view).unwrap()["data"], "second\n");

    // Switching the terminal off closes every guest's view of it at once.
    set(json!({"terminal":false}));
    let args = json!({"handle":c_view["handle"],"cursor":c_view["cursor"]});
    let off = session_bench::serve(
        &a.api,
        peers,
        &chat,
        identity(&c),
        "session.terminal.read",
        &args,
    );
    assert!(off.is_err());
    assert!(read(&c, &second, &c_view).is_err());

    // Unsharing closes everything else.
    assert!(ask(&c, &second, "session.files.list", json!({})).is_ok());
    call(&a, "session.unshare", json!({"thread":thread})).unwrap();
    let closed = session_bench::serve(
        &a.api,
        peers,
        &chat,
        identity(&c),
        "session.files.list",
        &json!({}),
    );
    assert!(closed.is_err());
    wait(|| ask(&c, &second, "session.files.list", json!({})).is_err());
    stop(c);
    stop(b);
    stop(a);
}
