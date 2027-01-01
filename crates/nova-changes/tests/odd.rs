//! Files and folders that are not as one expects.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_model::{NoCode, changes::*};
use std::fs;
use world::*;

const SPAN: Span = Span::Folder;

/// Reads it, drops it, takes that back, keeps it and commits it. Every byte is as it should be after each.
fn whole_way(w: &World, path: &str, before: Option<&[u8]>) {
    let now = w.read(path);
    let file = w.file(SPAN, path);
    w.book.put_back(w.thing, SPAN, &all(&file)).unwrap();
    assert_eq!(fs::read(w.root.join(path)).ok().as_deref(), before, "{path} is as before");
    w.book.undo().unwrap();
    assert_eq!(w.read(path), now, "{path} is there again");
    w.book.keep(w.thing, SPAN, &all(&w.file(SPAN, path)), true).unwrap();
    w.book.commit(w.thing, SPAN, "One", w.look(SPAN).kept).unwrap();
    assert_eq!(w.read(path), now, "a commit does not touch {path}");
    let left = w.git(&["status", "--porcelain", "--", path]);
    assert_eq!(left, "", "{path} is committed");
}

#[test]
fn names_of_every_kind() {
    let long = format!("{}/{}/{}.txt", "a".repeat(60), "b".repeat(60), "c".repeat(60));
    let mut names = vec![
        "with space.txt",
        "it's.txt",
        "för 日本 кофе.txt",
        "-dash.txt",
        ":(top)x.txt",
        "[a]*.txt",
        "deep/er/x.txt",
        &long,
    ];
    if cfg!(windows) {
        names.retain(|n| !n.contains([':', '*']));
    } else {
        names.extend(["\"quoted\".txt", "back\\slash.txt", "tab\there.txt", "two\nlines.txt"]);
    }
    std::thread::scope(|scope| {
        for some in names.chunks(3) {
            scope.spawn(move || {
                let w = World::new();
                for name in some {
                    w.write(name, "one\ntwo\n");
                    whole_way(&w, name, None);
                    w.write(name, "one\n2\n");
                    whole_way(&w, name, Some(b"one\ntwo\n"));
                }
            });
        }
    });
}

/// Most disks of a Mac and of Windows take both spellings for one file: git says that the new one is new, and still opens the old
/// one. Only there these show what they are for. Git is asked in one way about a few new files, and in another about many.
fn few_and_many(check: impl Fn(&World, &dyn Fn(&str, &str), &dyn Fn() -> Vec<FileChange>)) {
    for many in [0, 100] {
        let w = World::new();
        let rename = |from: &str, to: &str| fs::rename(w.root.join(from), w.root.join(to)).unwrap();
        let look = || {
            (0..many).for_each(|n| w.write(&format!("fill/{n}.txt"), format!("{n}\n")));
            let mut files = w.look(SPAN).files;
            files.retain(|it| !it.path.starts_with("fill/"));
            files.sort_by(|a, b| a.path.cmp(&b.path));
            files
        };
        check(&w, &rename, &look);
    }
}

#[test]
fn a_name_in_other_capitals_is_one_file_that_moved() {
    few_and_many(|w, rename, look| {
        let names = [
            ("docs/with space.txt", "Docs/with space.txt"),
            ("node_modules/left.js", "Node_Modules/left.js"),
            ("readme.txt", "README.txt"),
            ("Été/日本.txt", "ÉTé/日本.txt"),
        ];
        names.iter().for_each(|(name, _)| w.write(name, format!("one of {name}\ntwo\nthree\n")));
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "Second"]);
        assert!(look().is_empty());
        for (from, to) in names {
            let top = |path: &'static str| path.split('/').next().unwrap();
            rename(top(from), top(to));
        }
        let moved = || {
            let all = look().into_iter();
            all.map(|it| (it.became, it.was.unwrap_or_default(), it.path)).collect::<Vec<_>>()
        };
        let expected = names.map(|(from, to)| (Became::Moved, from.to_owned(), to.to_owned()));
        assert_eq!(moved(), expected);
        w.write("README.txt", "one of readme.txt\ntwo\nthree\nfour\n");
        assert_eq!(moved(), expected, "and it is still one after an edit");
    });
}

/// What tools leave behind is nobody's change, also when it lay there under other capitals. What git follows stays followed.
#[test]
fn a_file_that_git_follows_does_not_go_when_its_folder_is_named_as_tools_name_theirs() {
    few_and_many(|w, rename, look| {
        if !w.root.join("A.TXT").exists() {
            return; // This disk takes them for two files, and the one that git follows is gone.
        }
        w.write("Node_Modules/x.js", "one\n");
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "Second"]);
        rename("Node_Modules", "node_modules");
        w.write("other.txt", "new\n");
        let paths = || look().into_iter().map(|it| (it.became, it.path)).collect::<Vec<_>>();
        assert_eq!(paths(), [(Became::New, "other.txt".into())]);
        w.write("node_modules/x.js", "two\n");
        assert_eq!(paths(), [(Became::Changed, "Node_Modules/x.js".into()), (Became::New, "other.txt".into())]);
    });
}

#[test]
fn two_names_that_differ_only_in_capitals_are_two_files_where_the_disk_says_so() {
    few_and_many(|w, _, look| {
        if w.root.join("A.TXT").exists() {
            return; // Here there is no second one.
        }
        w.write("A.txt", "another\n");
        w.write("sub/a.txt", "one\n");
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "Second"]);
        w.write("A.TXT", "a third\n");
        w.write("Sub/a.txt", "one\n");
        let paths = || look().into_iter().map(|it| (it.became, it.path)).collect::<Vec<_>>();
        assert_eq!(paths(), [(Became::New, "A.TXT".into()), (Became::New, "Sub/a.txt".into())]);
    });
}

/// A folder went to a name in other letters, and a link stands where it was: git can still open its files there.
#[cfg(target_os = "linux")]
#[test]
fn a_folder_that_left_a_link_behind_has_moved() {
    few_and_many(|w, rename, look| {
        w.write("sub/a.txt", "one\ntwo\n");
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "Second"]);
        rename("sub", "Sub");
        std::os::unix::fs::symlink("Sub", w.root.join("sub")).unwrap();
        let paths = || look().into_iter().map(|it| (it.became, it.path)).collect::<Vec<_>>();
        assert_eq!(paths(), [(Became::Moved, "Sub/a.txt".into()), (Became::New, "sub".into())]);
    });
}

/// Such a name cannot be shown. It holds nothing else up, however many files there are.
#[cfg(target_os = "linux")]
#[test]
fn a_name_that_is_no_text_holds_nothing_up() {
    use std::os::unix::ffi::OsStrExt;
    few_and_many(|w, rename, look| {
        let odd = |bytes: &[u8]| w.root.join(std::ffi::OsStr::from_bytes(bytes));
        fs::write(odd(b"caf\xe9.txt"), "one\n").unwrap();
        w.write("two\nlines.txt", "one\ntwo\n");
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "Second"]);
        fs::write(odd(b"CAF\xe9.txt"), "one\n").unwrap();
        rename("two\nlines.txt", "Two\nlines.txt");
        let paths = || look().into_iter().map(|it| (it.became, it.path)).collect::<Vec<_>>();
        assert_eq!(paths(), [(Became::Moved, "Two\nlines.txt".to_owned())]);
    });
}

#[test]
fn ends_of_lines_stay_as_they_are() {
    for settings in [&[("core.autocrlf", "false")][..], &[("core.autocrlf", "true")], &[("core.autocrlf", "input")]] {
        let w = World::with(settings);
        for (name, was, is) in [
            ("crlf.txt", "1\r\n2\r\n3\r\n", "1\r\ntwo\r\n3\r\n"),
            ("mixed.txt", "1\r\n2\n3\r\n4\n5\n6\n7\n8\n9\r\n", "1\r\n2\n3\r\nfour\n5\n6\n7\n8\nnine\r\n"),
            ("gone.txt", "1\r\n2\n3\r\n", "1\r\n3\r\n"),
            ("open.txt", "1\n2", "1\n2\n3"),
            ("closed.txt", "1\n2\n", "1\n2"),
        ] {
            w.write(name, was);
            w.job(w.thing, &[(name, is, "")]);
            let file = w.file(Span::Last, name);
            for _ in 0..file.parts.len() {
                w.book.put_back(w.thing, Span::Last, &world::part(&w.file(Span::Last, name), 0)).unwrap();
            }
            assert_eq!(String::from_utf8(w.read(name)).unwrap(), was, "{name} with {settings:?}, part by part");
            for _ in 0..file.parts.len() {
                w.book.undo().unwrap();
            }
            assert_eq!(String::from_utf8(w.read(name)).unwrap(), is);
            w.book.put_back(w.thing, Span::Last, &all(&w.file(Span::Last, name))).unwrap();
            assert_eq!(String::from_utf8(w.read(name)).unwrap(), was, "{name} with {settings:?}, whole");
        }
    }
}

#[test]
fn what_is_not_text() {
    let w = World::new();
    let picture = [&b"\x89PNG\r\n\x1a\n"[..], &[0, 1, 2, 3, 255, 254]].concat();
    w.write("empty.txt", "");
    whole_way(&w, "empty.txt", None);
    w.write("logo.png", &picture);
    let look = w.look(SPAN);
    assert_eq!((look.files[0].holds, look.files[0].size), (Holds::Picture, Some((0, 14))));
    whole_way(&w, "logo.png", None);
    w.write("some.bin", [0u8, 159, 146, 150].repeat(100));
    assert_eq!(w.file(SPAN, "some.bin").holds, Holds::Binary);
    whole_way(&w, "some.bin", None);
    // Letters of an old kind are text, and dropped to the byte.
    w.write("old.txt", b"caf\xe9\nzwei\n");
    whole_way(&w, "old.txt", None);
    w.write("old.txt", b"caf\xe9\ndrei\n");
    whole_way(&w, "old.txt", Some(b"caf\xe9\nzwei\n"));
}

#[test]
fn a_hundred_megabytes_are_told_and_not_copied() {
    let w = World::new();
    let file = fs::File::create(w.root.join("film.bin")).unwrap();
    file.set_len(100 << 20).unwrap();
    let start = std::time::Instant::now();
    let look = w.look(SPAN);
    assert_eq!((look.files[0].holds, look.files[0].size), (Holds::Large, Some((0, 100 << 20))));
    assert!(look.files[0].note.is_some());
    let what = all(&look.files[0]);
    assert_eq!(w.book.put_back(w.thing, SPAN, &what).unwrap_err().code, NoCode::Invalid);
    assert_eq!(fs::metadata(w.root.join("film.bin")).unwrap().len(), 100 << 20);
    let own: u64 = sizes(&w.room.path().join("nova"));
    assert!(own < 1 << 20, "Nova keeps {own} bytes");
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

fn sizes(folder: &std::path::Path) -> u64 {
    let entries = fs::read_dir(folder).unwrap().map(Result::unwrap);
    entries.map(|e| if e.path().is_dir() { sizes(&e.path()) } else { e.metadata().unwrap().len() }).sum()
}

#[test]
fn a_repository_without_a_commit() {
    let w = World::empty(&[]);
    assert_eq!(w.look(SPAN).count, 0);
    w.write("a.txt", "one\n");
    assert_eq!(w.look(SPAN).count, 1);
    whole_way(&w, "a.txt", None);
    assert_eq!(w.git(&["rev-list", "--count", "HEAD"]), "1\n");
}

#[test]
fn a_folder_that_is_no_repository() {
    let w = World::plain();
    w.write("a.txt", "one\n");
    w.job(w.thing, &[("a.txt", "one\ntwo\n", "Two is needed."), ("b.txt", "new\n", "")]);
    let look = w.look(Span::Last);
    assert_eq!((look.count, look.added), (2, 2));
    // Said once, where one would commit; it stood above the list as well.
    assert!(look.commit.no.unwrap().contains("no history yet"));
    assert_eq!(look.notes, Vec::<String>::new());
    w.book.put_back(w.thing, Span::Last, &all(&look.files[0])).unwrap();
    assert_eq!(w.read("a.txt"), b"one\n");
    assert!(!w.root.join(".git").exists());
}

#[test]
fn in_the_middle_of_a_merge() {
    let w = World::new();
    w.git(&["checkout", "-q", "-b", "other"]);
    w.write("a.txt", "theirs\n");
    w.git(&["commit", "-qam", "Theirs"]);
    w.git(&["checkout", "-q", "main"]);
    w.write("a.txt", "ours\n");
    w.git(&["commit", "-qam", "Ours"]);
    let _ = std::process::Command::new("git").args(["merge", "-q", "other"]).current_dir(&w.root).output().unwrap();
    let (now, index) = (w.read("a.txt"), w.git(&["ls-files", "-s"]));
    let look = w.look(SPAN);
    assert_eq!(look.count, 1);
    w.book.keep(w.thing, SPAN, &all(&look.files[0]), true).unwrap();
    let no = w.book.commit(w.thing, SPAN, "Mine", 1).unwrap_err();
    assert!(no.words.starts_with("A merge is not finished here."), "{}", no.words);
    assert_eq!((w.read("a.txt"), w.git(&["ls-files", "-s"])), (now, index));
    assert!(w.root.join(".git/MERGE_HEAD").exists());
}

#[test]
fn another_repository_inside_of_this_one() {
    let w = World::with(&[("protocol.file.allow", "always")]);
    let inner = w.root.join("inner");
    fs::create_dir(&inner).unwrap();
    run(&inner, &["init", "-q", "-b", "main"]);
    let commit = |words: &str| {
        run(
            &inner,
            &["-c", "user.name=Kim", "-c", "user.email=kim@example.com", "commit", "-q", "--allow-empty", "-m", words],
        );
    };
    commit("One");
    w.git(&["-c", "advice.addEmbeddedRepo=false", "add", "inner"]);
    w.git(&["commit", "-qm", "With another"]);
    commit("Two");
    let file = w.file(SPAN, "inner");
    assert_eq!(file.holds, Holds::Repository);
    assert_eq!(w.book.put_back(w.thing, SPAN, &all(&file)).unwrap_err().code, NoCode::Invalid);
    w.book.keep(w.thing, SPAN, &all(&file), true).unwrap();
    w.book.commit(w.thing, SPAN, "Follow", 1).unwrap();
    assert_eq!(w.git(&["rev-parse", "HEAD:inner"]), run(&inner, &["rev-parse", "HEAD"]));
}

/// What git said of a folder counts only as long as its repository is the same one.
#[test]
fn a_folder_that_becomes_a_repository_of_its_own_is_seen_as_that() {
    let w = World::new();
    w.write("part/a.txt", "one\n");
    let shelf = shelf(w.room.path(), None);
    let part = w.root.join("part");
    assert_eq!(shelf.book(&part).unwrap().root, w.book.root);
    run(&part, &["init", "-q"]);
    let book = shelf.book(&part).unwrap();
    assert!(book.root.ends_with("part"), "{:?}", book.root);
    fs::remove_dir_all(part.join(".git")).unwrap();
    assert_eq!(shelf.book(&part).unwrap().root, w.book.root);
}

#[test]
fn moved_and_gone() {
    let w = World::new();
    let was = w.read("a.txt");
    fs::create_dir(w.root.join("new")).unwrap();
    fs::rename(w.root.join("a.txt"), w.root.join("new/b.txt")).unwrap();
    let file = w.file(SPAN, "new/b.txt");
    assert_eq!((file.became, file.was.as_deref()), (Became::Moved, Some("a.txt")));
    w.book.put_back(w.thing, SPAN, &all(&file)).unwrap();
    assert_eq!(w.read("a.txt"), was);
    assert!(!w.root.join("new").exists());
    w.book.undo().unwrap();
    assert!(!w.root.join("a.txt").exists() && w.root.join("new/b.txt").exists());
    w.book.keep(w.thing, SPAN, &all(&w.file(SPAN, "new/b.txt")), true).unwrap();
    w.book.commit(w.thing, SPAN, "Move", 1).unwrap();
    assert_eq!(w.git(&["ls-files"]), "new/b.txt\n");
    fs::remove_file(w.root.join("new/b.txt")).unwrap();
    let file = w.file(SPAN, "new/b.txt");
    assert_eq!(file.became, Became::Gone);
    w.book.put_back(w.thing, SPAN, &all(&file)).unwrap();
    assert_eq!(w.read("new/b.txt"), was);
}

#[test]
fn only_selected_lines_of_a_deleted_file_come_back() {
    for (convert, end) in [("false", "\n"), ("true", "\r\n")] {
        let w = World::with(&[("core.autocrlf", convert)]);
        let path = "gone.txt";
        w.write(path, (1..=12).map(|n| n.to_string()).collect::<Vec<_>>().join(end));
        w.git(&["add", path]);
        w.git(&["commit", "-qm", "Twelve lines"]);
        fs::remove_file(w.root.join(path)).unwrap();
        let restore = |from, to| w.book.put_back(w.thing, SPAN, &some(&w.file(SPAN, path), 0, from, to)).unwrap();

        restore(11, 12);
        assert_eq!(w.read(path), b"12");
        w.book.undo().unwrap();
        assert!(!w.root.join(path).exists());

        restore(2, 4);
        let pair = format!("3{end}4{end}");
        assert_eq!(w.read(path), pair.as_bytes());
        restore(11, 12);
        assert_eq!(w.read(path), format!("{pair}12").as_bytes());
        w.book.undo().unwrap();
        assert_eq!(w.read(path), pair.as_bytes());
        w.book.undo().unwrap();
        assert!(!w.root.join(path).exists());
    }
}

#[cfg(unix)]
#[test]
fn links_and_programs() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let w = World::new();
    symlink("a.txt", w.root.join("link")).unwrap();
    let file = w.file(SPAN, "link");
    w.book.put_back(w.thing, SPAN, &all(&file)).unwrap();
    assert!(fs::symlink_metadata(w.root.join("link")).is_err());
    w.book.undo().unwrap();
    assert_eq!(fs::read_link(w.root.join("link")).unwrap().to_str(), Some("a.txt"));
    fs::set_permissions(w.root.join("a.txt"), fs::Permissions::from_mode(0o755)).unwrap();
    let file = w.file(SPAN, "a.txt");
    assert_eq!(file.note.as_deref(), Some("It can be run as a program now."));
    w.book.put_back(w.thing, SPAN, &all(&file)).unwrap();
    assert_eq!(fs::metadata(w.root.join("a.txt")).unwrap().permissions().mode() & 0o777, 0o644);
    // A folder that became a link leads out of here: nothing is written through it.
    w.write("in/x.txt", "one\n");
    w.git(&["add", "in"]);
    w.git(&["commit", "-qm", "In"]);
    w.write("in/x.txt", "two\n");
    let file = w.file(SPAN, "in/x.txt");
    let out = w.room.path().join("out");
    fs::rename(w.root.join("in"), &out).unwrap();
    symlink(&out, w.root.join("in")).unwrap();
    assert!(w.book.put_back(w.thing, SPAN, &all(&file)).is_err());
    assert_eq!(fs::read(out.join("x.txt")).unwrap(), b"two\n");
    // Nor when something is taken back.
    fs::remove_file(w.root.join("in")).unwrap();
    fs::rename(&out, w.root.join("in")).unwrap();
    w.book.put_back(w.thing, SPAN, &all(&w.file(SPAN, "in/x.txt"))).unwrap();
    fs::rename(w.root.join("in"), &out).unwrap();
    symlink(&out, w.root.join("in")).unwrap();
    assert!(w.book.undo().unwrap_err().words.contains("is now a link"));
    assert_eq!(fs::read(out.join("x.txt")).unwrap(), b"one\n");
}

/// Somebody reads what the last turn changed and says a word about it: the turn that begins with that has changed nothing yet.
#[test]
fn a_turn_that_has_only_begun_is_not_the_last_that_changed_something() {
    let w = World::new();
    let first = w.job(w.thing, &[("one.txt", "one\n", "")]);
    let next = nova_model::RunId::new();
    w.book.begins(w.thing, next).unwrap();
    let look = w.look(Span::Last);
    assert_eq!((look.span, look.last, look.count), (Span::Job(first), true, 1));
    w.write("two.txt", "two\n");
    let look = w.look(Span::Last);
    assert_eq!((look.span, look.last, look.count), (Span::Job(next), true, 1));
    assert!(!w.look(Span::Job(first)).last);
}

#[test]
fn a_large_new_file_goes_straight_into_a_private_pack_and_comes_back_whole() {
    let w = World::new();
    let mut bytes = vec![0; (9 << 20) + 1];
    bytes[9 << 20] = 27;
    w.write("large.bin", &bytes);
    assert_eq!(w.file(SPAN, "large.bin").holds, Holds::Binary);
    let packed = fs::read_dir(w.room.path().join("nova")).unwrap().flatten().any(|project| {
        fs::read_dir(project.path().join("objects/pack"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|file| file.path().extension().is_some_and(|ext| ext == "pack"))
    });
    assert!(packed, "the snapshot wrote a loose object");
    whole_way(&w, "large.bin", None);
}

/// A new folder on a new computer: git has no history there and knows nobody. Both come from here, for this folder alone.
#[test]
fn a_new_folder_gets_a_history_and_a_name_and_then_a_commit() {
    let w = World::plain();
    // Else git takes the name of whoever runs this, where the computer has a full one.
    let settings = std::path::PathBuf::from(std::env::var_os("GIT_CONFIG_GLOBAL").unwrap());
    fs::write(&settings, "[user]\n\tuseConfigOnly = true\n").unwrap();
    w.job(w.thing, &[("index.html", "<h1>Flowers</h1>\n", "The page.")]);
    let needs = |book: &nova_changes::Book| book.look(w.thing, Span::Last, "").unwrap().commit.needs;
    assert_eq!(needs(&w.book), Needs::History);
    w.book.ready("").unwrap();
    let book = shelf(w.room.path(), None).book(&w.root).unwrap();
    assert_eq!(needs(&book), Needs::Name);
    for wrong in ["Ada", "ada@example.com", "Ada Lovelace"] {
        assert_eq!(book.ready(wrong).unwrap_err().code, NoCode::Invalid, "{wrong}");
    }
    book.ready(" Ada Lovelace <ada@example.com> ").unwrap();
    let look = book.look(w.thing, Span::Last, "").unwrap();
    assert_eq!((look.commit.needs, look.commit.all), (Needs::Nothing, true));
    book.commit_all(w.thing, Span::Last, "The page", &look.id).unwrap();
    assert_eq!(w.git(&["log", "--format=%an %ae %s"]), "Ada Lovelace ada@example.com The page\n");
    assert!(!fs::read_to_string(&settings).unwrap().contains("Ada"), "the settings of the person stay as they are");
}

/// Whoever made the folder can name a program there, which git would start whenever it looks. Nova never does that.
#[test]
fn looking_at_a_folder_starts_no_program_that_its_settings_name() {
    let w = World::new();
    let ran = w.room.path().join("ran");
    let path = ran.to_string_lossy().replace('\\', "/");
    w.git(&["config", "core.fsmonitor", &format!("echo >'{path}';:")]);
    w.write("a.txt", "one\n");
    // Git itself does start it, so this is such a folder.
    w.git(&["status"]);
    assert!(ran.exists(), "the program is one that git starts");
    fs::remove_file(&ran).unwrap();
    let book = shelf(&w.room.path().join("other"), None).book(&w.root).unwrap();
    book.look(w.thing, SPAN, "").unwrap();
    w.job(w.thing, &[("b.txt", "two\n", "A file.")]);
    assert!(!ran.exists(), "nobody said yes to it");
    assert_eq!(w.look(Span::Last).files.iter().map(|it| &*it.path).collect::<Vec<_>>(), ["b.txt"]);
}
