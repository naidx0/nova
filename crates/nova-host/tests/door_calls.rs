//! The command line of Nova as another program uses it: `nova ask`, `start`, `list`, `follow`, `say` and `stop`.
#![allow(clippy::unwrap_used)]

use crate::{
    door::{door, lets, stands},
    house::{self, House, LONG_ENOUGH, Seat},
};
use nova_model::{door::DoDoor, *};
use serde_json::Value;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    time::timeout,
};

fn nova(folder: &Path, key: &str, args: &[&str]) -> Command {
    let mut it = Command::new(env!("CARGO_BIN_EXE_nova-host"));
    it.args(args).arg("--data").arg(folder).env("NOVA_KEY", key).kill_on_drop(true);
    it.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    it
}

/// How it ended, and what it said on both.
async fn ends(mut it: Command) -> (i32, String, String) {
    let done = timeout(LONG_ENOUGH, it.output()).await.expect("it never ended").unwrap();
    let text = |all: Vec<u8>| String::from_utf8(all).unwrap().replace("\r\n", "\n");
    (done.status.code().unwrap(), text(done.stdout), text(done.stderr))
}

async fn line(from: &mut (impl AsyncBufReadExt + Unpin)) -> String {
    let mut line = String::new();
    timeout(LONG_ENOUGH, from.read_line(&mut line)).await.expect("it says nothing").unwrap();
    line.trim_end().into()
}

fn json(text: &str) -> Vec<Value> {
    text.lines().map(|it| serde_json::from_str(it).unwrap_or_else(|e| panic!("{it:?} is no JSON: {e}"))).collect()
}

fn work(house: &House) -> String {
    house.work.path().display().to_string()
}

async fn with_key() -> (House, Seat, CallerId, String) {
    let (house, mut owner) = stands().await;
    let (id, key) = lets(house.folder.path(), &mut owner, "Script", Rights::Asks).await;
    (house, owner, id, key)
}

#[tokio::test]
async fn it_asks_for_a_key_and_keeps_it_where_only_this_person_reads_it() {
    let (house, mut owner) = stands().await;
    let (folder, keys) = (house.folder.path(), tempfile::tempdir().unwrap());
    let file = keys.path().join("key");
    let file = file.to_str().unwrap();
    let mut it = nova(folder, "", &["ask", "My script", "--key", file]).spawn().unwrap();
    owner.until("who asks", |s| !door(s).asks.is_empty()).await;
    let asking = door(&owner).asks.remove(0);
    let said = line(&mut BufReader::new(it.stderr.as_mut().unwrap())).await;
    assert!(said.contains("My script") && said.contains(&asking.code), "{said}");
    owner.does(Act::Door(DoDoor::Let { id: asking.id, may: Rights::Asks })).await;
    assert_eq!(timeout(LONG_ENOUGH, it.wait()).await.unwrap().unwrap().code(), Some(0));
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(file).unwrap().permissions()) & 0o777, 0o600);
    let (code, out, _) = ends(nova(folder, "", &["list", "--key", file, "--json"])).await;
    assert_eq!((code, &*out), (0, ""));

    // What is no key is never written over, and the person is not asked for nothing.
    let notes = keys.path().join("notes.txt");
    std::fs::write(&notes, "Mine.").unwrap();
    assert_eq!(ends(nova(folder, "", &["ask", "Other", "--key", notes.to_str().unwrap()])).await.0, 2);
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "Mine.");

    // The person says no.
    let it = tokio::spawn(ends(nova(folder, "", &["ask", "Other", "--json"])));
    owner.until("who asks", |s| !door(s).asks.is_empty()).await;
    owner.does(Act::Door(DoDoor::No { id: door(&owner).asks[0].id })).await;
    let (code, out, _) = it.await.unwrap();
    assert_eq!((code, &json(&out)[1]["kind"]), (4, &"error".into()));
}

#[tokio::test]
async fn a_script_starts_work_and_gets_the_answer() {
    let (house, _owner, _, key) = with_key().await;
    let (folder, work) = (house.folder.path(), work(&house));
    let start = ["new", "--agent", "pretend", "--folder", &work];
    let with = |more: &[&'static str]| [&start[..], more].concat();

    let (code, out, _) = ends(nova(folder, &key, &with(&["--wait", "ran ls => x\nsay There is one file."]))).await;
    assert_eq!((code, &*out), (0, "There is one file.\n"));
    let (code, out, _) = ends(nova(folder, &key, &with(&["--follow", "say One.\nran ls => x\nsay Two."]))).await;
    assert_eq!((code, &*out), (0, "One.\n> run ls\nTwo.\n"));

    let (code, out, err) = ends(nova(folder, &key, &with(&["--follow", "--json", "say One.\nran ls => x"]))).await;
    let all = json(&out);
    let kinds: Vec<_> = all.iter().map(|it| it["kind"].as_str().unwrap()).collect();
    assert_eq!((code, &*err, kinds[0], kinds[kinds.len() - 1]), (0, "", "started", "over"), "{out}");
    assert!(["said", "words", "step", "ended"].iter().all(|it| kinds.contains(it)), "{out}");
    let over = &all[all.len() - 1];
    assert_eq!((&over["state"], &over["answer"], &over["id"]), (&"done".into(), &"One.".into(), &all[0]["session"]));

    // Without waiting it says only the id, and that is enough for all the rest.
    let (code, out, _) = ends(nova(folder, &key, &with(&["say First."]))).await;
    let id = out.trim();
    assert!(code == 0 && id.len() == 36, "{out}");
    let (code, out, _) = ends(nova(folder, &key, &["follow", id])).await;
    assert_eq!((code, &*out), (0, "First.\n"));
    let (code, out, _) = ends(nova(folder, &key, &["say", id, "--wait", "say Second."])).await;
    assert_eq!((code, &*out), (0, "Second.\n"));
    let (code, out, _) = ends(nova(folder, &key, &["list", "--json"])).await;
    let all = json(&out);
    assert_eq!((code, all.len(), &all[0]["id"], &all[0]["project"]), (0, 4, &id.into(), &"Secret project".into()));
    let (_, out, _) = ends(nova(folder, &key, &["list"])).await;
    assert!(out.lines().count() == 4 && out.starts_with(&format!("{id}  done")), "{out}");

    let mut it = nova(folder, &key, &["say", id, "--wait", "-"]);
    let mut it: Child = it.stdin(Stdio::piped()).spawn().unwrap();
    it.stdin.take().unwrap().write_all(b"say From stdin.").await.unwrap();
    let out = timeout(LONG_ENOUGH, it.wait_with_output()).await.unwrap().unwrap().stdout;
    assert_eq!(String::from_utf8(out).unwrap().trim(), "From stdin.");
}

#[tokio::test]
async fn a_file_from_elsewhere_goes_with_the_words() {
    let (house, _owner, _, key) = with_key().await;
    let (elsewhere, work) = (tempfile::tempdir().unwrap(), work(&house));
    let large = "0123456789".repeat(120_000);
    let file = elsewhere.path().join("large.txt");
    std::fs::write(&file, &large).unwrap();
    std::fs::write(house.work.path().join("in it.txt"), "In.").unwrap();
    let (inner, file) = (house.work.path().join("in it.txt").display().to_string(), file.display().to_string());
    let args =
        ["new", "--agent", "pretend", "--folder", &work, "--file", &inner, "--file", &file, "--wait", "say Read."];
    let (code, out, err) = ends(nova(house.folder.path(), &key, &args)).await;
    assert_eq!((code, &*out), (0, "Read.\n"), "{err}");
    let mut found = vec![];
    let mut look = vec![house.folder.path().join("brought")];
    while let Some(at) = look.pop() {
        for it in std::fs::read_dir(at).unwrap() {
            let it = it.unwrap().path();
            if it.is_dir() { look.push(it) } else { found.push(it) }
        }
    }
    assert_eq!(found.len(), 1, "what is in the project stays where it is: {found:?}");
    assert_eq!(std::fs::read_to_string(&found[0]).unwrap(), large);
}

#[tokio::test]
async fn how_it_ends_says_what_happened() {
    let (house, mut owner, id, key) = with_key().await;
    let (folder, work) = (house.folder.path(), work(&house));
    let nowhere = tempfile::tempdir().unwrap();
    let start = |more: &[&'static str]| [&["new", "--agent", "pretend", "--folder", &work][..], more].concat();

    assert_eq!(ends(nova(folder, &key, &start(&["--wait", "fail"]))).await.0, 1);
    for wrong in
        [&["new", "words"][..], &["list", "--all"], &["follow", "last"], &["cancel", &house.thread.0.to_string()]]
    {
        let (code, out, err) = ends(nova(folder, &key, wrong)).await;
        assert!((code, &*out) == (2, "") && !err.is_empty(), "{wrong:?}: {code} {out} {err}");
    }
    assert_eq!(ends(nova(nowhere.path(), &key, &["list"])).await.0, 3);
    for wrong in ["", "nova_wrong"] {
        assert_eq!(ends(nova(folder, wrong, &["list"])).await.0, 4);
    }

    // Stopped by another of its lines.
    let mut it = nova(folder, &key, &start(&["--follow", "--json", "say On it.\nran ls => x\nwait"])).spawn().unwrap();
    let mut out = BufReader::new(it.stdout.take().unwrap());
    let session = json(&line(&mut out).await)[0]["session"].as_str().unwrap().to_owned();
    while json(&line(&mut out).await)[0]["kind"] != "words" {}
    assert_eq!(ends(nova(folder, &key, &["cancel", &session])).await.0, 0);
    assert_eq!(timeout(LONG_ENOUGH, it.wait()).await.unwrap().unwrap().code(), Some(5));

    // So many at once, and then not now.
    for _ in 0..door::AT_WORK {
        assert_eq!(ends(nova(folder, &key, &start(&["wait"]))).await.0, 0);
    }
    assert_eq!(ends(nova(folder, &key, &start(&["wait"]))).await.0, 6);

    // The yes is taken back while it follows.
    let (_, out, _) = ends(nova(folder, &key, &["list", "--json"])).await;
    let works = json(&out)[0]["id"].as_str().unwrap().to_owned();
    let mut it = nova(folder, &key, &["follow", &works, "--json"]).spawn().unwrap();
    let mut out = BufReader::new(it.stdout.take().unwrap());
    line(&mut out).await;
    owner.does(Act::Door(DoDoor::End { id })).await;
    assert_eq!(timeout(LONG_ENOUGH, it.wait()).await.unwrap().unwrap().code(), Some(4));
}

#[tokio::test]
async fn it_goes_on_where_it_was_when_the_engine_comes_again() {
    let (mut house, _owner, _, key) = with_key().await;
    let (folder, work) = (house.folder.path().to_owned(), work(&house));
    let args = ["new", "--agent", "pretend", "--folder", &work, "--follow", "--json", "say One.\nran ls => x\nwait"];
    let mut it = nova(&folder, &key, &args).spawn().unwrap();
    let mut out = BufReader::new(it.stdout.take().unwrap());
    let mut all = vec![];
    while !all.iter().any(|it: &Value| it["kind"] == "words") {
        all.extend(json(&line(&mut out).await));
    }
    house.host.end();
    tokio::time::sleep(Duration::from_millis(300)).await;
    (house.door, house.host) = house::start(&folder);
    while !all.iter().any(|it| it["kind"] == "over") {
        all.extend(json(&line(&mut out).await));
    }
    // Its session goes on by itself, and who waits for it gets the answer.
    let words: Vec<_> = all.iter().filter(|it| it["kind"] == "words").map(|it| it["text"].as_str().unwrap()).collect();
    assert_eq!(words, ["One.", "I went on"], "{all:?}");
    assert_eq!(all.iter().filter(|it| it["kind"] == "started").count(), 1, "{all:?}");
    assert_eq!(timeout(LONG_ENOUGH, it.wait()).await.unwrap().unwrap().code(), Some(0), "it is done");
}

/// An engine without a window: the person has a terminal, and that is enough.
#[tokio::test]
async fn without_a_window_the_person_says_yes_in_a_terminal() {
    let (house, _owner) = House::new().await;
    let folder = house.folder.path();
    let door = |args: &[&'static str]| {
        let mut it = nova(folder, "", &[&["door"], args].concat());
        it.env("NOVA_DOOR_BY_SCRIPT", "1");
        ends(it)
    };
    // Not by what runs without a person at it.
    let (code, out, err) = ends(nova(folder, "", &["door", "open"])).await;
    assert!((code, &*out) == (4, "") && err.contains("terminal"), "{err}");
    let (code, out, _) = door(&[]).await;
    assert!(code == 0 && out.starts_with("Closed"), "{out}");
    assert_eq!(ends(nova(folder, "nova_x", &["list"])).await.0, 3);
    let (code, out, _) = door(&["open"]).await;
    assert!(code == 0 && out.starts_with("Open"), "{out}");

    let keys = tempfile::tempdir().unwrap();
    let file = keys.path().join("key").display().to_string();
    let asks = async || {
        let mut it = loop {
            let mut it = nova(folder, "", &["ask", "My script", "--key", &file, "--json"]).spawn().unwrap();
            let mut out = BufReader::new(it.stdout.take().unwrap());
            // It opens a moment after it was said.
            let said = json(&line(&mut out).await).remove(0);
            if said["kind"] == "asks" {
                break (it, out, said["code"].as_str().unwrap().to_owned());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        assert!(it.0.try_wait().unwrap().is_none());
        it
    };
    let (mut it, _out, code) = asks().await;
    let (_, out, _) = door(&[]).await;
    assert!(out.contains(&format!("My script wants to connect and shows {code}")), "{out}");
    let code: &'static str = code.leak();
    assert_eq!(door(&["yes", "wrong"]).await.0, 2);
    let (done, out, _) = door(&["yes", code]).await;
    assert!(done == 0 && out.contains("My script  may ask"), "{out}");
    assert_eq!(timeout(LONG_ENOUGH, it.wait()).await.unwrap().unwrap().code(), Some(0));
    assert_eq!(ends(nova(folder, "", &["list", "--key", &file])).await.0, 0);

    let (_, out, _) = door(&["may", "my script", "read"]).await;
    assert!(out.contains("My script  may read"), "{out}");
    let (_, out, _) = door(&["end", "My script"]).await;
    assert!(!out.contains("My script"), "{out}");
    assert_eq!(ends(nova(folder, "", &["list", "--key", &file])).await.0, 4);
    let (_it, _out, code) = asks().await;
    assert_eq!(door(&["no", code.leak()]).await.0, 0);
    assert!(door(&["close"]).await.1.starts_with("Closed"));
}

/// All of it once more from outside, with an engine that is a program of its own and dies in the middle.
#[tokio::test]
async fn the_script_in_tools_plays_all_of_it() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/door.py");
    let mut it = Command::new(if cfg!(windows) { "python" } else { "python3" });
    it.arg(script).arg(env!("CARGO_BIN_EXE_nova-host")).kill_on_drop(true);
    let done = timeout(8 * LONG_ENOUGH, it.output()).await.expect("it never ended").expect("Python is needed for this");
    let text = |all: &[u8]| String::from_utf8_lossy(all).into_owned();
    assert!(done.status.success(), "{}{}", text(&done.stdout), text(&done.stderr));
}
