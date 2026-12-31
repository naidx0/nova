//! Nova reads its own index without git. It has to find there what git finds.
#![allow(clippy::unwrap_used)]

use nova_changes::find;
use reads::{each, name};
use std::{fs, path::Path, process::Command, sync::Mutex};

#[path = "../src/index.rs"]
mod reads;

type Files = Vec<(String, String)>;

fn git(at: &Path, args: &[&str]) -> Vec<u8> {
    let who = ["-c", "user.name=Kim", "-c", "user.email=kim@example.com", "-c", "init.defaultBranch=main"];
    let mut command = Command::new(find("git").unwrap());
    let it = command.current_dir(at).args(who).args(args).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(it.status.success(), "{args:?}: {}", String::from_utf8_lossy(&it.stderr));
    it.stdout
}

/// Each file with its name, as this reads it and as git says it.
fn both(root: &Path) -> (Option<Files>, Files) {
    let mut mine = vec![];
    let word = |it: &[u8]| String::from_utf8_lossy(it).into_owned();
    let read = each(&root.join(".git/index"), &Mutex::default(), |it| mine.push((word(it.path), it.id())));
    let theirs = word(&git(root, &["ls-files", "--stage", "-z"]));
    let theirs = theirs.split_terminator('\0').filter_map(|it| {
        let (about, path) = it.split_once('\t')?;
        let mut about = about.split(' ').skip(1);
        let id = about.next()?.to_owned();
        // One that is only meant to come is in no tree.
        (about.next() == Some("0") && path != "meant.txt").then(|| (path.to_owned(), id))
    });
    (read.map(|()| mine), theirs.collect())
}

#[test]
fn an_index_is_read_as_git_reads_it_or_not_at_all() {
    for long in [false, true] {
        let room = tempfile::tempdir().unwrap();
        let root = room.path();
        git(root, &["init", "-q", if long { "--object-format=sha256" } else { "--object-format=sha1" }]);
        assert_eq!(both(root), (Some(vec![]), vec![]), "there is none yet");
        for n in 0..300 {
            fs::create_dir_all(root.join(format!("a/{}", n % 7))).unwrap();
            fs::write(root.join(format!("a/{}/{}.txt", n % 7, "long ".repeat(n % 45))), format!("{n}\n")).unwrap();
        }
        fs::write(root.join("f\u{fc}r \u{65e5}\u{672c}.txt"), "").unwrap();
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "First"]);
        // With this one an entry is longer: version 3.
        fs::write(root.join("meant.txt"), "").unwrap();
        git(root, &["add", "-N", "meant.txt"]);
        for version in ["2", "4"] {
            git(root, &["update-index", "--index-version", version]);
            let (mine, theirs) = both(root);
            assert!(theirs.len() > 200);
            assert_eq!(mine.as_ref(), Some(&theirs), "version {version}, long {long}");
        }
        // One of both sides that nobody merged yet is no file of a tree.
        let blob = String::from_utf8(git(root, &["rev-parse", "HEAD:a/1/long .txt"])).unwrap();
        let info = room.path().join("info");
        fs::write(&info, format!("100644 {} 2\ttwo.txt\n", blob.trim())).unwrap();
        let into = Command::new(find("git").unwrap())
            .current_dir(root)
            .args(["update-index", "--index-info"])
            .stdin(fs::File::open(&info).unwrap())
            .status();
        assert!(into.unwrap().success());
        let (mine, theirs) = both(root);
        assert_eq!(mine, Some(theirs));

        let at = root.join(".git/index");
        let whole = fs::read(&at).unwrap();
        for (what, place) in [("a letter", whole.len() / 2), ("its sum", whole.len() - 1), ("its version", 7)] {
            let mut broken = whole.clone();
            broken[place] ^= 1;
            fs::write(&at, broken).unwrap();
            assert!(each(&at, &Mutex::default(), |_| ()).is_none(), "{what} is another");
        }
        fs::write(&at, &whole[..whole.len() / 2]).unwrap();
        assert!(each(&at, &Mutex::default(), |_| ()).is_none(), "half of one");
        fs::write(&at, "").unwrap();
        assert!(each(&at, &Mutex::default(), |_| ()).is_none(), "nothing in it");
        fs::write(&at, whole).unwrap();

        git(root, &["reset", "-q", "--hard"]);
        git(root, &["update-index", "--split-index"]);
        assert!(both(root).0.is_none(), "the rest of it lies in another file");
        git(root, &["update-index", "--no-split-index"]);
        git(root, &["sparse-checkout", "init", "--cone", "--sparse-index"]);
        assert!(each(&at, &Mutex::default(), |_| ()).is_none(), "a folder stands there for its files");
    }
}

#[test]
fn a_file_has_the_name_that_git_gives_it() {
    assert_eq!(name(b"", false), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
    assert_eq!(name(b"a\n", false), "78981922613b2afb6025042ff6bd878ac1994e85");
    assert_eq!(name(b"", true), "473a0f4c3be8a93681a267e3b1e9a7dcda1185436fe141f7749120a303721813");
}
