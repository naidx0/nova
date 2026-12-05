//! Export team and Import team's calls (docs/TEAM-FILE.md): the file is written through a `.part` and renamed, a file
//! is sized before it is read, and every refusal is the core's sentence with nothing written. An in-memory store and a
//! folder each test owns; every key below is an obviously fake test value.

use seq_shell::Api;
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::sync::Mutex;
use sequence_core::teamfile::{self, say};
use sequence_core::teammates::Draft;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

const FAKE_KEY: &str = "sk-test-0000000000000000";

fn api() -> Api {
    api_on(sequence_core::Store::memory_db().unwrap())
}

fn api_on(store: sequence_core::Store) -> Api {
    let (hub, _) = ApprovalHub::new(Mode::Ask);
    Api {
        store: Arc::new(Mutex::new(store)),
        trace_db_path: None,
        hub,
        socket: PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    }
}

/// A folder the test owns, gone when the test ends.
struct Folder(PathBuf);

impl Folder {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("seq-team-file-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Folder(p)
    }

    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pilot(api: &Api, name: &str) -> String {
    api.pilot_create(&Draft {
        name: name.into(),
        agent: "claude".into(),
        ..Default::default()
    })
    .unwrap()
    .id
}

fn pilots(api: &Api) -> Vec<String> {
    let mut v: Vec<String> = api
        .store
        .lock()
        .unwrap()
        .teammates()
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect();
    v.sort();
    v
}

#[test]
fn export_writes_one_file_named_for_the_team_and_no_part() {
    let api = api();
    pilot(&api, "Scout");
    let dir = Folder::new("export");
    let path = dir.0.join("Studio.nova-team.json");
    api.team_export(&path, &dir.0).unwrap();
    assert_eq!(
        dir.names(),
        ["Studio.nova-team.json"],
        "the file alone, its .part renamed"
    );
    let file = teamfile::read(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        (file.name.as_str(), file.pilots.len()),
        ("Studio", 1),
        "named for the file, with the Pilot"
    );
    // An older file of that name is replaced whole.
    std::fs::write(&path, "old").unwrap();
    api.team_export(&path, &dir.0).unwrap();
    assert!(teamfile::read(&std::fs::read_to_string(&path).unwrap()).is_ok());
    assert_eq!(dir.names(), ["Studio.nova-team.json"]);
}

#[test]
fn a_refused_export_says_the_cores_sentence_and_leaves_no_file_and_no_part() {
    let api = api();
    let id = pilot(&api, "Scout");
    let dir = Folder::new("export-refused");
    let path = dir.0.join("Studio.nova-team.json");
    api.pilot_set(&id, &json!({ "instructions": format!("Use {FAKE_KEY}.") }))
        .unwrap();
    assert_eq!(
        api.team_export(&path, &dir.0),
        Err(say::key("Scout's instructions"))
    );
    assert!(
        dir.names().is_empty(),
        "no file and no .part: {:?}",
        dir.names()
    );
    // The profile's own home folder is caught because the call passes it.
    let home = dir.0.join("home");
    std::fs::create_dir(&home).unwrap();
    api.pilot_set(
        &id,
        &json!({ "instructions": format!("Notes live in {}/notes.", home.display()) }),
    )
    .unwrap();
    assert_eq!(
        api.team_export(&path, &home),
        Err(say::home("Scout's instructions"))
    );
    assert_eq!(dir.names(), ["home"], "still no file and no .part");
    // Control: the same team with a clean instruction exports.
    api.pilot_set(&id, &json!({ "instructions": "Cite every claim." }))
        .unwrap();
    api.team_export(&path, &home).unwrap();
    assert_eq!(dir.names(), ["Studio.nova-team.json", "home"]);
}

#[test]
fn an_export_that_cannot_be_written_leaves_no_part() {
    let api = api();
    pilot(&api, "Scout");
    let dir = Folder::new("export-unwritable");
    let path = dir.0.join("Studio.nova-team.json");
    std::fs::create_dir(&path).unwrap();
    assert_eq!(
        api.team_export(&path, &dir.0),
        Err(seq_shell::chat::TEAM_UNWRITTEN.to_string()),
        "a folder in the way, said for a person"
    );
    assert_eq!(dir.names(), ["Studio.nova-team.json"], "the .part is gone");
}

#[test]
fn a_refused_file_says_the_cores_sentence_and_writes_nothing() {
    let api = api();
    pilot(&api, "Scout");
    let dir = Folder::new("plan-refused");
    let one = |extra: serde_json::Value| {
        let mut p = json!({ "name": "Ana", "agent": "claude" });
        p.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({ "nova_team": 1, "name": "Studio", "pilots": [p] }).to_string()
    };
    let file = |name: &str, bytes: &[u8]| {
        let p = dir.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    };
    let cases = [
        (
            file(
                "key.nova-team.json",
                one(json!({ "instructions": format!("Use {FAKE_KEY}.") })).as_bytes(),
            ),
            say::key("Ana's instructions"),
        ),
        (
            file(
                "command.nova-team.json",
                one(json!({ "command": "rm" })).as_bytes(),
            ),
            say::runnable("command"),
        ),
        (
            file(
                "latin.nova-team.json",
                b"{\"nova_team\":1,\"name\":\"Caf\xe9\",\"pilots\":[]}",
            ),
            say::NOT_A_TEAM.to_string(),
        ),
        (
            dir.0.join("missing.nova-team.json"),
            say::NOT_A_TEAM.to_string(),
        ),
    ];
    // One byte over the limit: the size check before the read answers. Its first byte is not UTF-8, so a read that
    // stopped short of the limit would answer "not a team file" instead.
    let huge = file("huge.nova-team.json", &[0xff]);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&huge)
        .unwrap()
        .set_len(teamfile::MAX_BYTES as u64 + 1)
        .unwrap();
    let before = pilots(&api);
    for (path, sentence) in cases
        .iter()
        .chain([(huge, say::TOO_BIG.to_string())].iter())
    {
        assert_eq!(
            api.team_plan(path, &dir.0).map(|_| ()),
            Err(sentence.clone()),
            "{path:?}"
        );
    }
    assert_eq!(pilots(&api), before, "nothing written");
    // Control: the same Pilot with nothing wrong plans.
    let good = file("good.nova-team.json", one(json!({})).as_bytes());
    assert_eq!(api.team_plan(&good, &dir.0).unwrap().pilots[0].name, "Ana");
}

#[test]
fn import_writes_the_plan_it_is_handed_and_nothing_when_the_profile_changed() {
    let api = api();
    pilot(&api, "Scout");
    let dir = Folder::new("import");
    let path = dir.0.join("Studio.nova-team.json");
    std::fs::write(&path, json!({ "nova_team": 1, "name": "Studio", "pilots": [{ "name": "Scout", "agent": "claude" }, { "name": "Bo", "agent": "claude" }] }).to_string()).unwrap();
    let plan = api.team_plan(&path, &dir.0).unwrap();
    // The file changes on disk after the plan was made: the plan, not the file, is imported.
    std::fs::write(&path, json!({ "nova_team": 1, "name": "Studio", "pilots": [{ "name": "Zed", "agent": "claude" }] }).to_string()).unwrap();
    api.team_import(&plan, &dir.0, "Jordan Lee").unwrap();
    assert_eq!(
        pilots(&api),
        ["Bo", "Scout", "Scout-2"],
        "the plan's two Pilots, Scout renamed; never Zed"
    );
    // The same plan again: the profile now has Scout-2 and Bo, so the names it showed are not the ones it would get.
    let now = pilots(&api);
    assert_eq!(
        api.team_import(&plan, &dir.0, "Jordan Lee").map(|_| ()),
        Err(say::CHANGED.to_string())
    );
    assert_eq!(pilots(&api), now, "nothing written");
}

#[test]
fn a_team_file_named_in_capitals_is_named_for_the_team() {
    let api = api();
    pilot(&api, "Scout");
    let dir = Folder::new("export-capitals");
    let path = dir.0.join("Studio.NOVA-TEAM.JSON");
    api.team_export(&path, &dir.0).unwrap();
    assert_eq!(
        teamfile::read(&std::fs::read_to_string(&path).unwrap())
            .unwrap()
            .name,
        "Studio"
    );
}

/// A folder, and a named pipe no one writes to (opening one for reading waits for a writer): not a team file, at once.
#[test]
fn a_path_that_is_not_a_regular_file_is_not_a_team_file() {
    let dir = Folder::new("not-a-file");
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut paths = vec![dir.0.clone()];
    #[cfg(unix)]
    paths.push(fifo(&dir, "pipe.nova-team.json"));
    for path in paths {
        let home = dir.0.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(api().team_plan(&path, &home).map(|_| ()));
        });
        let got = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("it returns at once");
        assert_eq!(got, Err(say::NOT_A_TEAM.to_string()));
    }
}

/// A device that reads without end (`/dev/zero`): not a regular file, so "not a team file" before a byte is read.
/// Without the regular-file check it would be read up to the limit and answer "too big". (A named pipe cannot show this:
/// opened without waiting, a pipe whose writer is still open answers its read with "would block" on its own.)
#[cfg(unix)]
#[test]
fn a_device_is_not_a_team_file_before_it_is_read() {
    let dir = Folder::new("device");
    let (tx, rx) = std::sync::mpsc::channel();
    let home = dir.0.clone();
    std::thread::spawn(move || {
        let _ = tx.send(
            api()
                .team_plan(std::path::Path::new("/dev/zero"), &home)
                .map(|_| ()),
        );
    });
    let got = rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("it returns at once");
    assert_eq!(got, Err(say::NOT_A_TEAM.to_string()));
}

#[cfg(unix)]
fn fifo(dir: &Folder, name: &str) -> PathBuf {
    let p = dir.0.join(name);
    let c = std::ffi::CString::new(p.to_str().unwrap()).unwrap();
    // SAFETY: a valid C string naming a path inside the test's own folder.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    p
}

/// A profile Nova cannot write (opened read-only) or read (its channels' table gone): the app's own sentence, never the
/// database's words, and nothing written.
#[test]
fn a_profile_that_cannot_be_read_or_written_says_one_sentence() {
    let dir = Folder::new("store-broken");
    let db = dir.0.join("store.db");
    let rw = api_on(sequence_core::Store::open(&db).unwrap());
    pilot(&rw, "Scout");
    let path = dir.0.join("Studio.nova-team.json");
    std::fs::write(&path, json!({ "nova_team": 1, "name": "Studio", "pilots": [{ "name": "Bo", "agent": "claude" }] }).to_string()).unwrap();
    let ro = api_on(sequence_core::Store::open_read_only(&db).unwrap());
    let plan = ro.team_plan(&path, &dir.0).unwrap();
    assert_eq!(
        ro.team_import(&plan, &dir.0, "Jordan Lee").map(|_| ()),
        Err(seq_shell::chat::TEAM_UNREACHABLE.to_string()),
        "a read-only profile"
    );
    assert_eq!(pilots(&rw), ["Scout"], "nothing written");
    // Control: the same plan imports through the writer.
    rw.team_import(&plan, &dir.0, "Jordan Lee").unwrap();
    assert_eq!(pilots(&rw), ["Bo", "Scout"]);
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch("DROP TABLE threads")
        .unwrap();
    let out = dir.0.join("Out.nova-team.json");
    assert_eq!(
        rw.team_export(&out, &dir.0),
        Err(seq_shell::chat::TEAM_UNREACHABLE.to_string()),
        "an unreadable profile"
    );
    assert!(!out.exists(), "no file");
    assert_eq!(
        rw.team_plan(&path, &dir.0).map(|_| ()),
        Err(seq_shell::chat::TEAM_UNREACHABLE.to_string())
    );
}
