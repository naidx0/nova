//! A person's repository in a temp folder, with settings of its own: nothing of this computer's git is read.
#![allow(dead_code, clippy::unwrap_used)]

use nova_changes::{Book, Own, Shelf, Tools, find};
use nova_model::{RunId, ThingId, changes::*};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};
use tempfile::TempDir;

pub struct World {
    pub room: TempDir,
    pub root: PathBuf,
    pub thing: ThingId,
    pub book: Arc<Book>,
}

/// Tests say what git is to do. This computer's own settings must not.
pub fn alone() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let nothing = std::env::temp_dir().join(format!("nova-no-settings-{}", std::process::id()));
        fs::write(&nothing, "").unwrap();
        // Safety: before any other thread of this test program looks at them.
        unsafe {
            std::env::set_var("GIT_CONFIG_GLOBAL", &nothing);
            std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
            #[cfg(unix)]
            std::env::set_var("PATH", with_lfs(&nothing.with_extension("bin")));
            std::env::set_var("NOVA_GIT_VERSION", nothing.with_extension("version"));
        }
    });
}

/// A pretend `git-lfs`, before a real one. Its pointer is a sum, and it starts what the settings name, as that one does.
#[cfg(unix)]
fn with_lfs(folder: &Path) -> std::ffi::OsString {
    let (path, text) = (
        folder.join("git-lfs"),
        "#!/bin/sh\nmore=$(git config lfs.extension.x.clean) && sh -c \"$more\" </dev/null\n\
         case $1 in clean) echo \"version pretend $(cksum)\";; *) cat;; esac\n",
    );
    fs::create_dir_all(folder).unwrap();
    fs::write(&path, text).unwrap();
    fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let old = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths([folder.into()].into_iter().chain(std::env::split_paths(&old))).unwrap()
}

impl World {
    pub fn new() -> Self {
        Self::with(&[])
    }

    /// With these settings and one commit.
    pub fn with(settings: &[(&str, &str)]) -> Self {
        let it = Self::empty(settings);
        it.write("a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n13\n14\n15\n16\n17\n18\n19\n20\n");
        it.git(&["add", "-A"]);
        it.git(&["commit", "-qm", "First"]);
        it
    }

    /// No commit yet.
    pub fn empty(settings: &[(&str, &str)]) -> Self {
        alone();
        let room = tempfile::tempdir().unwrap();
        let root = room.path().join("work with space");
        fs::create_dir(&root).unwrap();
        run(&root, &["init", "-q", "-b", "main"]);
        for (name, value) in [("user.name", "Kim"), ("user.email", "kim@example.com")].iter().chain(settings) {
            run(&root, &["config", name, value]);
        }
        Self::open(room, root)
    }

    /// A folder that is no repository.
    pub fn plain() -> Self {
        alone();
        let room = tempfile::tempdir().unwrap();
        let root = room.path().join("plain");
        fs::create_dir(&root).unwrap();
        Self::open(room, root)
    }

    fn open(room: TempDir, root: PathBuf) -> Self {
        let gh = Some(env!("CARGO_BIN_EXE_pretend-gh").into());
        let book = shelf(room.path(), gh).book(&root).unwrap();
        Self { root, book, thing: ThingId::new(), room }
    }

    pub fn git(&self, args: &[&str]) -> String {
        run(&self.root, args)
    }

    pub fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
        let place = self.root.join(path);
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        fs::write(place, bytes).unwrap();
    }

    pub fn read(&self, path: &str) -> Vec<u8> {
        fs::read(self.root.join(path)).unwrap()
    }

    pub fn look(&self, span: Span) -> Look {
        self.book.look(self.thing, span, "").unwrap()
    }

    pub fn file(&self, span: Span, path: &str) -> FileChange {
        let look = self.look(span);
        look.files.iter().find(|f| f.path == path).unwrap_or_else(|| panic!("{path} is not in {look:#?}")).clone()
    }

    /// Lines as `+new`, `-old`, ` same`.
    pub fn lines(&self, span: Span, path: &str) -> Vec<String> {
        let look = self.look(span);
        let at = look.files.iter().position(|f| f.path == path).unwrap();
        let lines = self.book.lines(&look.id, at as u32, 0, 2_000).unwrap();
        let sign = |is| match is {
            Is::Same => ' ',
            Is::Added => '+',
            Is::Removed => '-',
        };
        lines.iter().map(|l| format!("{}{}", sign(l.is), l.text)).collect()
    }

    /// A turn of the agent, that says what it does.
    pub fn job(&self, thing: ThingId, edits: &[(&str, &str, &str)]) -> RunId {
        let run = RunId::new();
        self.book.begins(thing, run).unwrap();
        for (path, text, why) in edits {
            self.write(path, text);
            self.book.step(run, None, Some(&self.root.join(path)), why).unwrap();
        }
        self.book.ends(run).unwrap();
        run
    }
}

pub fn shelf(room: &Path, gh: Option<PathBuf>) -> Shelf {
    let gh = gh.map(|it| Arc::new(Own(it)) as _);
    Shelf::new(room.join("nova"), move || Some(Tools { git: find("git").unwrap(), gh: gh.clone() }))
}

pub fn run(folder: &Path, args: &[&str]) -> String {
    let said = Command::new(find("git").unwrap()).args(args).current_dir(folder).output().unwrap();
    assert!(said.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&said.stderr));
    String::from_utf8_lossy(&said.stdout).into_owned()
}

pub fn all(file: &FileChange) -> What {
    What { path: file.path.clone(), ids: vec![file.id.clone()], lines: None }
}

pub fn part(file: &FileChange, at: usize) -> What {
    What { path: file.path.clone(), ids: vec![file.parts[at].id.clone()], lines: None }
}

pub fn some(file: &FileChange, at: usize, from: u32, to: u32) -> What {
    What { lines: Some((from, to)), ..part(file, at) }
}

/// All that Nova keeps of files below this folder was written a month ago.
pub fn ages(own: &Path) {
    for it in fs::read_dir(own).unwrap().map(|it| it.unwrap().path()) {
        if it.is_dir() {
            ages(&it);
        } else if it.components().any(|it| it.as_os_str() == "objects") {
            let mut may = fs::metadata(&it).unwrap().permissions();
            #[expect(clippy::permissions_set_readonly_false, reason = "a file of this test")]
            may.set_readonly(false);
            fs::set_permissions(&it, may).unwrap();
            let month = std::time::Duration::from_secs(30 * 24 * 3_600);
            let file = fs::File::options().write(true).open(&it).unwrap();
            file.set_modified(std::time::SystemTime::now() - month).unwrap();
        }
    }
}
