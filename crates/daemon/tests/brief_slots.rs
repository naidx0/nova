//! Ticket 1054, review of PR 1065 (round 2): `seqd brief` on the smallest machine. The lead holds its CLI while its three
//! helpers run, and each helper holds its own while its two helpers run, so a brief that took every slot at the deepest
//! level parked four waiting parents on the four slots and never ended. Each CLI now takes its slot at its real depth,
//! which leaves the levels below their reserve: the whole tree runs to one report.
use sequence_core::process::hide_console;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn exe(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
        .to_string_lossy()
        .into_owned()
}

struct Dir(PathBuf);
impl Dir {
    /// The project folder, beside the run's throwaway home: a project that holds the home (and so its
    /// `.sequence`) is refused (1169).
    fn new(tag: &str) -> Dir {
        let root = std::env::temp_dir().join(format!("seqd-slots-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::create_dir_all(root.join("project")).unwrap();
        Dir(root.join("project"))
    }
    fn home(&self) -> PathBuf {
        self.0.with_file_name("home")
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

#[test]
fn a_brief_whose_three_helpers_each_start_two_more_finishes_at_the_minimum_cap() {
    let d = Dir::new("tree");
    let brief = d.0.join("tree.md");
    // fake-claude: "TREE 3 2" starts three Claude helpers at once, each told "TREE 2 0" (two helpers of its own).
    std::fs::write(&brief, "TREE 3 2\n").unwrap();
    let report = d.0.join("out.md");
    let (out, err) = (d.0.join("stdout.log"), d.0.join("stderr.log"));
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    hide_console(&mut cmd);
    let mut child = cmd
        .env("SEQUENCE_DB", d.0.join("seq.db"))
        .env("HOME", d.home())
        .env("USERPROFILE", d.home())
        .env("SEQUENCE_AGENT_CAP", "4")
        .arg("brief")
        .arg(&brief)
        .args(["--project", d.0.to_str().unwrap()])
        .args(["--agent", "claude", "--program", &exe("fake-claude")])
        .args(["--report", report.to_str().unwrap()])
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&out).unwrap())
        .stderr(std::fs::File::create(&err).unwrap())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(90);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "the brief did not finish in 90 s at cap 4 (parents holding every slot): {}",
                std::fs::read_to_string(&err).unwrap_or_default()
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(
        status.success(),
        "{}",
        std::fs::read_to_string(&err).unwrap_or_default()
    );
    let md = std::fs::read_to_string(&report).unwrap();
    assert!(md.contains("Outcome: finished"), "{md}");
    assert!(md.contains("Sub-agents: 9 done"), "{md}");
}
