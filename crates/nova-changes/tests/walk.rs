//! What a person does with changes, on real repositories with the real git.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_model::{NoCode, ThingId, changes::*};
use world::*;

const TWO: &str = "1\nTWO\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n13\n14\n15\n16\n17\n18\n19\nTWENTY\n";

#[test]
fn a_change_is_read_as_parts_with_what_differs_inside_a_line() {
    let w = World::new();
    w.write("a.txt", TWO.replace("3\n4", "3\nfour and more"));
    w.write("new file.txt", "one\nno end");
    let look = w.look(Span::Folder);
    assert_eq!((look.count, look.added, look.removed, look.parts), (2, 5, 3, 3), "{look:#?}");
    assert_eq!(look.branch.as_deref(), Some("main"));
    let file = w.file(Span::Folder, "new file.txt");
    assert_eq!((file.became, file.added), (Became::New, 2));
    assert_eq!(w.lines(Span::Folder, "a.txt")[..5], [" 1", "-2", "+TWO", " 3", "-4"]);
    let at = look.files.iter().position(|f| f.path == "new file.txt").unwrap();
    assert!(w.book.lines(&look.id, at as u32, 0, 9).unwrap()[1].open_end);
}

#[test]
fn a_part_is_dropped_to_the_byte_and_comes_back() {
    let w = World::new();
    let before = w.read("a.txt");
    w.write("a.txt", TWO);
    let file = w.file(Span::Folder, "a.txt");
    w.book.put_back(w.thing, Span::Folder, &part(&file, 0)).unwrap();
    assert_eq!(w.read("a.txt"), TWO.replace("TWO\n", "2\n").as_bytes());
    let look = w.look(Span::Folder);
    assert_eq!((look.parts, look.dropped, look.undo.as_deref()), (1, 1, Some("Drop a part of a.txt")));
    w.book.put_back(w.thing, Span::Folder, &all(&look.files[0])).unwrap();
    assert_eq!(w.read("a.txt"), before);
    assert_eq!(w.look(Span::Folder).count, 0);
    w.book.undo().unwrap();
    w.book.undo().unwrap();
    assert_eq!(w.read("a.txt"), TWO.as_bytes());
    assert_eq!(w.book.undo().unwrap_err().code, NoCode::Late);
}

#[test]
fn what_changed_since_it_was_shown_is_not_touched() {
    let w = World::new();
    w.write("a.txt", TWO);
    let file = w.file(Span::Folder, "a.txt");
    w.write("a.txt", TWO.replace("TWO", "my own words"));
    let no = w.book.put_back(w.thing, Span::Folder, &part(&file, 0)).unwrap_err();
    assert_eq!(no.code, NoCode::Late);
    assert_eq!(w.book.put_back(w.thing, Span::Folder, &all(&file)).unwrap_err().code, NoCode::Late);
    assert_eq!(w.read("a.txt"), TWO.replace("TWO", "my own words").as_bytes());
    // The other part is still what was shown.
    w.book.put_back(w.thing, Span::Folder, &part(&file, 1)).unwrap();
    assert_eq!(w.read("a.txt"), TWO.replace("TWO", "my own words").replace("TWENTY", "20").as_bytes());
    // And after somebody writes again, an undo does not write over it.
    w.write("a.txt", "all new\n");
    assert_eq!(w.book.undo().unwrap_err().code, NoCode::Late);
    assert_eq!(w.read("a.txt"), b"all new\n");

    // An older job still shows its original patch even after the next job changed the same file.
    let first = Span::Job(w.job(w.thing, &[("a.txt", TWO, "")]));
    w.job(w.thing, &[("a.txt", "later\n", "")]);
    let file = w.file(first, "a.txt");
    for what in [part(&file, 0), all(&file)] {
        assert_eq!(w.book.put_back(w.thing, first, &what).unwrap_err().code, NoCode::Late);
        assert_eq!(w.read("a.txt"), b"later\n");
    }
}

#[test]
fn only_what_was_kept_is_committed_and_nothing_else_moves() {
    let w = World::new();
    w.write("a.txt", TWO);
    w.write("mine.txt", "not finished\n");
    w.write("staged.txt", "I chose this myself\n");
    w.git(&["add", "staged.txt"]);
    let file = w.file(Span::Folder, "a.txt");
    assert!(w.look(Span::Folder).commit.no.is_some());
    w.book.keep(w.thing, Span::Folder, &part(&file, 1), true).unwrap();
    assert_eq!(w.book.commit(w.thing, Span::Folder, "Twenty", 2).unwrap_err().code, NoCode::Late);
    w.book.commit(w.thing, Span::Folder, "Twenty\n\nIn words.", 1).unwrap();
    assert_eq!(w.git(&["log", "-1", "--format=%an %B"]).trim(), "Kim Twenty\n\nIn words.");
    let committed = TWO.replace("TWO", "2");
    assert_eq!(w.git(&["show", "HEAD:a.txt"]), committed);
    assert_eq!(w.git(&["show", "--stat", "--format=", "HEAD"]).lines().count(), 2, "one file");
    assert_eq!(w.git(&["status", "--porcelain"]), " M a.txt\nA  staged.txt\n?? mine.txt\n");
    assert_eq!(w.read("a.txt"), TWO.as_bytes());
}

/// Nobody has to decide on each part: who has read it all commits what they saw, and what was undone is not in it.
#[test]
fn all_that_is_shown_is_committed_without_keeping_it_first() {
    let w = World::new();
    let run = nova_model::RunId::new();
    w.write("mine.txt", "half a thought\n");
    w.book.begins(w.thing, run).unwrap();
    w.write("a.txt", TWO);
    w.write("new.txt", "one\n");
    w.book.ends(run).unwrap();
    let look = w.look(Span::Last);
    assert!(look.commit.all, "{look:#?}");
    // Somebody writes after it was shown.
    w.write("new.txt", "one\ntwo\n");
    let late = w.book.commit_all(w.thing, Span::Last, "Twenty", &look.id).unwrap_err();
    assert_eq!(late.code, NoCode::Late);
    assert_eq!(w.look(Span::Last).kept, 0, "what did not become a commit is as open as before");
    w.book.put_back(w.thing, Span::Last, &part(&w.file(Span::Last, "a.txt"), 0)).unwrap();
    w.book.commit_all(w.thing, Span::Last, "Twenty", &w.look(Span::Last).id).unwrap();
    assert_eq!(w.git(&["show", "HEAD:new.txt"]), "one\ntwo\n");
    assert_eq!(w.git(&["show", "HEAD:a.txt"]).as_bytes(), w.read("a.txt"));
    assert_eq!(w.git(&["status", "--porcelain"]), "?? mine.txt\n");
    assert!(!w.look(Span::Last).commit.all, "nothing is left of it");
    // A folder without git has nothing to commit to.
    let plain = World::plain();
    plain.write("a.txt", "one\n");
    assert!(!plain.look(Span::Folder).commit.all);
}

/// Several agents work in one folder. What another one writes meanwhile is not in this change, so it holds up nobody.
#[test]
fn what_another_thread_writes_meanwhile_does_not_hold_up_a_commit_of_all() {
    let w = World::new();
    let (mine, theirs) = (nova_model::RunId::new(), nova_model::RunId::new());
    w.book.begins(w.thing, mine).unwrap();
    w.book.begins(ThingId::new(), theirs).unwrap();
    w.write("a.txt", TWO);
    w.book.step(mine, None, Some(&w.root.join("a.txt")), "").unwrap();
    let look = w.look(Span::Last);
    w.write("b.txt", "by the other\n");
    w.book.step(theirs, None, Some(&w.root.join("b.txt")), "").unwrap();
    assert_ne!(w.look(Span::Last).id, look.id);
    w.book.commit_all(w.thing, Span::Last, "Twenty", &look.id).unwrap();
    assert_eq!(w.git(&["show", "--name-only", "--format="]), "a.txt\n");
    assert_eq!(w.git(&["status", "--porcelain"]), "?? b.txt\n");
}

/// Git may refuse, say because of a hook. Then nobody kept anything either.
#[test]
fn a_commit_of_all_that_git_refuses_leaves_everything_open() {
    let w = World::new();
    w.write("a.txt", TWO);
    w.write(".git/hooks/pre-commit", "#!/bin/sh\necho 'Not on a Friday' >&2\nexit 1\n");
    #[cfg(unix)]
    std::fs::set_permissions(w.root.join(".git/hooks/pre-commit"), std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .unwrap();
    let look = w.look(Span::Folder);
    let no = w.book.commit_all(w.thing, Span::Folder, "Twenty", &look.id).unwrap_err();
    assert!(no.words.contains("Not on a Friday"), "{no:?}");
    let now = w.look(Span::Folder);
    assert_eq!((now.kept, now.commit.all, now.undo), (0, true, None));
    // Also once something else is written and all of it is looked at anew.
    w.write("b.txt", "more\n");
    assert_eq!(w.look(Span::Folder).kept, 0);
}

#[test]
fn a_job_is_told_apart_from_what_the_person_had_and_from_another_job() {
    let w = World::new();
    let other = ThingId::new();
    w.write("a.txt", TWO.replace("TWENTY", "20"));
    w.write("mine.txt", "half a thought\n");
    let run = nova_model::RunId::new();
    let theirs = nova_model::RunId::new();
    w.book.begins(w.thing, run).unwrap();
    w.book.begins(other, theirs).unwrap();
    w.write("a.txt", TWO);
    w.book.step(run, None, Some(&w.root.join("a.txt")), "Twenty reads better as a word.").unwrap();
    w.write("b.txt", "by the other\n");
    w.book.step(theirs, None, Some(&w.root.join("b.txt")), "").unwrap();
    w.write("c.txt", "by a command\n");
    w.book.ends(run).unwrap();
    let look = w.look(Span::Last);
    let files: Vec<_> = look.files.iter().map(|f| (f.path.as_str(), f.parts[0].by, f.added)).collect();
    assert_eq!(files, [("a.txt", By::Agent, 1), ("c.txt", By::Unclear, 1)], "{look:#?}");
    assert_eq!(w.look(Span::Job(run)).id, look.id, "by its name or as the last, it is the same and worked out once");
    assert_eq!(look.files[0].whys[0].words, "Twenty reads better as a word.");
    assert_eq!(look.files[0].parts[0].why, Some(0));
    assert!(look.notes.iter().any(|n| n.starts_with("1 file that another session")), "{:?}", look.notes);
    // The person goes on.
    w.write("a.txt", TWO.replace("10\n", "ten\n"));
    let by: Vec<By> = w.file(Span::Last, "a.txt").parts.iter().map(|p| p.by).collect();
    assert_eq!(by, [By::Later, By::Agent]);
    // Dropping all of the file gives the person what they had, not what was committed.
    w.write("a.txt", TWO);
    w.book.put_back(w.thing, Span::Last, &all(&w.file(Span::Last, "a.txt"))).unwrap();
    assert_eq!(w.read("a.txt"), TWO.replace("TWENTY", "20").as_bytes());
}

#[test]
fn two_agents_in_one_file_are_told_apart() {
    let w = World::new();
    let other = ThingId::new();
    let (mine, theirs) = (nova_model::RunId::new(), nova_model::RunId::new());
    w.book.begins(other, theirs).unwrap();
    w.book.begins(w.thing, mine).unwrap();
    let step = |run, text: &str| {
        w.write("a.txt", text);
        w.book.step(run, None, Some(&w.root.join("a.txt")), "").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    step(theirs, &TWO.replace("TWENTY", "20"));
    step(mine, TWO);
    step(theirs, &TWO.replace("10\n", "TEN\n"));
    w.book.ends(mine).unwrap();
    let file = w.file(Span::Last, "a.txt");
    let by: Vec<By> = file.parts.iter().map(|p| p.by).collect();
    assert_eq!(by, [By::Other, By::Other, By::Agent], "{file:#?}");
}

#[test]
fn single_lines_are_kept_and_dropped() {
    let w = World::new();
    w.write("a.txt", TWO.replace("TWO\n", "TWO\nand\nmore\n"));
    let file = w.file(Span::Folder, "a.txt");
    assert_eq!(w.lines(Span::Folder, "a.txt")[..6], [" 1", "-2", "+TWO", "+and", "+more", " 3"]);
    w.book.keep(w.thing, Span::Folder, &some(&file, 0, 1, 3), true).unwrap();
    assert_eq!(w.file(Span::Folder, "a.txt").parts[0].kept, Kept::Some);
    w.book.put_back(w.thing, Span::Folder, &some(&file, 0, 3, 4)).unwrap();
    assert_eq!(w.read("a.txt"), TWO.replace("TWO\n", "TWO\nmore\n").as_bytes());
    assert_eq!(w.file(Span::Folder, "a.txt").parts[0].kept, Kept::Some, "what was kept stays kept");
    w.book.commit(w.thing, Span::Folder, "Two", 1).unwrap();
    assert_eq!(w.git(&["show", "HEAD:a.txt"]), TWO.replace("TWENTY", "20"));
}

#[test]
fn a_job_with_its_correction_is_read_as_one() {
    let w = World::new();
    let (first, second, theirs) = (nova_model::RunId::new(), nova_model::RunId::new(), nova_model::RunId::new());
    let step = |run, file: &str, text: &str, why: &str| {
        w.write(file, text);
        w.book.step(run, None, Some(&w.root.join(file)), why).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    w.book.begins(w.thing, first).unwrap();
    step(first, "a.txt", TWO, "Numbers in words.");
    w.book.ends(first).unwrap();
    let file = w.file(Span::Job(first), "a.txt");
    w.book.keep(w.thing, Span::Job(first), &part(&file, 0), true).unwrap();
    // One part goes back. The other thread works in between.
    w.book.begins(ThingId::new(), theirs).unwrap();
    step(theirs, "b.txt", "by the other\n", "");
    w.book.ends(theirs).unwrap();
    w.book.begins(w.thing, second).unwrap();
    step(second, "a.txt", &TWO.replace("TWENTY", "Twenty"), "Not so loud.");
    let parts = |span| w.file(span, "a.txt").parts.iter().map(|p| (p.new, p.kept)).collect::<Vec<_>>();
    assert_eq!(parts(Span::Last).len(), 1, "the last job is only the correction");
    let since = Span::Since(first);
    assert_eq!(parts(since), [(1, Kept::All), (17, Kept::No)], "all of it, and what was decided stays decided");
    let look = w.look(since);
    assert_eq!((look.span, look.count), (since, 1), "without what the other session did: {look:#?}");
    assert!(look.files[0].whys.iter().any(|w| w.words == "Not so loud."), "{:?}", look.files[0].whys);
    w.book.ends(second).unwrap();
    assert_eq!(parts(since).len(), 2);
    let lines = w.lines(since, "a.txt");
    assert!(lines.contains(&"-20".into()) && lines.contains(&"+Twenty".into()), "from before the first: {lines:?}");
    // It can be decided on like any other.
    w.book.put_back(w.thing, since, &part(&w.file(since, "a.txt"), 1)).unwrap();
    assert_eq!(w.read("a.txt"), TWO.replace("TWENTY", "20").as_bytes());
    assert_eq!(w.look(Span::Since(first)).dropped, 1);
}

#[test]
fn what_a_command_wrote_is_told_when_the_job_ends() {
    let w = World::new();
    let said = |run| w.book.ends(run).unwrap().into_iter().map(|f| (f.path, f.added, f.removed)).collect::<Vec<_>>();
    let run = nova_model::RunId::new();
    w.book.begins(w.thing, run).unwrap();
    w.write("a.txt", TWO);
    w.write("named.txt", "one\n");
    w.book.step(run, None, Some(&w.root.join("named.txt")), "").unwrap();
    w.write("made by it.txt", "one\ntwo\n");
    assert_eq!(said(run), [("a.txt".into(), 2, 2), ("made by it.txt".into(), 2, 0)], "without what a step named");
    let run = nova_model::RunId::new();
    w.book.begins(w.thing, run).unwrap();
    assert_eq!(said(run), [], "nothing was written");
    // Two at work in one folder: nobody knows whose command it was.
    let (mine, theirs) = (nova_model::RunId::new(), nova_model::RunId::new());
    w.book.begins(w.thing, mine).unwrap();
    w.book.begins(ThingId::new(), theirs).unwrap();
    w.write("whose.txt", "?\n");
    assert_eq!((said(theirs), said(mine)), (vec![], vec![]));
    // One that was cut off is at work no more once Nova was started again.
    w.book.begins(w.thing, nova_model::RunId::new()).unwrap();
    let (book, run) = (shelf(w.room.path(), None).book(&w.root).unwrap(), nova_model::RunId::new());
    book.begins(w.thing, run).unwrap();
    w.write("after.txt", "one\n");
    assert_eq!(book.ends(run).unwrap().len(), 1);
}

/// Real times: what a clock says that somebody set is not when a file came there.
fn moment() -> i64 {
    std::thread::sleep(std::time::Duration::from_millis(30));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    std::thread::sleep(std::time::Duration::from_millis(30));
    now
}

/// "Tests count when they ran after the last change": the folder knows when that was, also of a file that a command wrote.
#[test]
fn a_job_knows_when_its_code_was_last_another_one() {
    let w = World::new();
    let run = nova_model::RunId::new();
    let between = |at: Option<i64>, from: i64, to: i64| at.is_some_and(|at| from <= at && at <= to);
    w.book.begins(w.thing, run).unwrap();
    let begun = moment();
    w.write("named.rs", "one\n");
    w.book.step(run, None, Some(&w.root.join("named.rs")), "").unwrap();
    let named = moment();
    w.write("made.rs", "one\n");
    let made = moment();
    w.write("notes.md", "one\n");
    let wrote = w.book.ends(run).unwrap();
    assert!(between(w.book.changed_at(run, &wrote), named, made), "notes are no code");
    assert!(between(w.book.changed_at(run, &[]), begun, named));
    let run = nova_model::RunId::new();
    w.book.begins(w.thing, run).unwrap();
    assert_eq!(w.book.changed_at(run, &w.book.ends(run).unwrap()), None, "nothing was changed");
    // Where no code was changed at all, what was changed counts.
    let run = nova_model::RunId::new();
    w.book.begins(w.thing, run).unwrap();
    let before = moment();
    w.write("notes.md", "two\n");
    let wrote = w.book.ends(run).unwrap();
    assert!(between(w.book.changed_at(run, &wrote), before, moment()));
}

/// What is gone has no time any more, and what was given another name keeps its old one.
#[test]
fn a_file_that_is_gone_or_has_another_name_is_a_change_too() {
    let does: [(&str, fn(&std::path::Path)); 4] = [
        ("rm", |root| std::fs::remove_file(root.join("src/old/till.ts")).unwrap()),
        ("rm -r", |root| std::fs::remove_dir_all(root.join("src/old")).unwrap()),
        ("mv", |root| std::fs::rename(root.join("src/old/till.ts"), root.join("src/till.ts")).unwrap()),
        ("rm of what it wrote", |root| std::fs::remove_file(root.join("src/new.ts")).unwrap()),
    ];
    for (name, does) in does {
        let w = World::new();
        w.write("src/old/till.ts", "one\n");
        w.write("src/old/week.md", "one\n");
        let run = nova_model::RunId::new();
        w.book.begins(w.thing, run).unwrap();
        w.write("src/new.ts", "one\n");
        w.book.step(run, None, Some(&w.root.join("src/new.ts")), "").unwrap();
        let tests = moment();
        does(&w.root);
        let wrote = w.book.ends(run).unwrap();
        let at = w.book.changed_at(run, &wrote);
        assert!(at.is_some_and(|at| at >= tests), "{name}: {at:?} is not after {tests}");
    }
}

/// Running a test leaves files behind that nobody wrote. In a folder without a `.gitignore` git would name all of them.
#[test]
fn what_tools_keep_for_themselves_is_nobodys_change() {
    for w in [World::new(), World::plain()] {
        let run = nova_model::RunId::new();
        w.book.begins(w.thing, run).unwrap();
        w.write("pay.py", "one\n");
        w.write("__pycache__/pay.cpython-313.pyc", b"\0\x01");
        w.write("web/node_modules/left/index.js", "one\n");
        w.write("made/CACHEDIR.TAG", "Signature: 8a477f597d28d172789f06886806bc55\n");
        w.write("made/debug/pay.txt", "one\n");
        w.write(".DS_Store", "one\n");
        // These only have such a name.
        w.write("target/list.txt", "one\n");
        w.write("docs/node_modules.md", "one\n");
        let said: Vec<_> = w.book.ends(run).unwrap().into_iter().map(|f| f.path).collect();
        assert_eq!(said, ["pay.py", "target/list.txt", "docs/node_modules.md"]);
        for span in [Span::Last, Span::Folder].into_iter().filter(|s| *s == Span::Last || w.root.join(".git").exists())
        {
            let mut all: Vec<_> = w.look(span).files.into_iter().map(|f| f.path).collect();
            all.sort();
            assert_eq!(all, ["docs/node_modules.md", "pay.py", "target/list.txt"]);
        }
    }
    // Who committed them wants to see them.
    let w = World::new();
    w.write("node_modules/left/index.js", "one\n");
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "All of it"]);
    w.write("node_modules/left/index.js", "two\n");
    assert_eq!(w.look(Span::Folder).files[0].path, "node_modules/left/index.js");
}

#[test]
fn a_part_is_named_by_what_its_first_change_stands_in() {
    let w = World::new();
    let code = "fn one() {\n    a();\n}\n\nfn two() {\n    b();\n}\n\nfn three() {\n    c();\n    d();\n    e();\n    f();\n    g();\n}\n";
    w.write("x.rs", code);
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Code"]);
    let named = |text: String| {
        w.write("x.rs", text);
        w.file(Span::Folder, "x.rs").parts.iter().map(|p| p.inside.clone()).collect::<Vec<_>>()
    };
    assert_eq!(named(code.replace("b();", "bb();")), ["fn two() {"], "and not the one before");
    assert_eq!(named(code.replace("g();", "gg();")), ["fn three() {"], "also when it begins above what is shown");
    assert_eq!(named(code.replace("fn two", "fn second")), ["fn second() {"], "a new name is the name");
}

#[test]
fn a_job_that_goes_on_and_one_that_was_cut_off_are_told_apart() {
    let w = World::new();
    let run = nova_model::RunId::new();
    w.book.begins(w.thing, run).unwrap();
    w.write("a.txt", TWO);
    w.book.step(run, None, Some(&w.root.join("a.txt")), "").unwrap();
    assert_eq!(w.look(Span::Last).notes, ["The agent still works. This is how it is so far."]);
    let again = shelf(w.room.path(), None).book(&w.root).unwrap();
    assert_eq!(
        again.look(w.thing, Span::Last, "").unwrap().notes,
        ["The agent was cut off here. This is how it was left."]
    );
    // Another one goes on after it. The first stays cut off, both together go on.
    again.begins(w.thing, nova_model::RunId::new()).unwrap();
    let says = |span| again.look(w.thing, span, "").unwrap().notes[0].clone();
    assert_eq!(says(Span::Job(run)), "The agent was cut off here. This is how it was left.");
    assert_eq!(says(Span::Since(run)), "The agent still works. This is how it is so far.");
}

/// A plan is read as its first job to its last. What another session or the person did in the same folder meanwhile is not
/// counted for it, and not taken for the commit. Where nobody can tell whose it is, it is only said how many that are.
#[test]
fn of_a_plan_only_what_is_surely_its_own_counts_and_is_kept() {
    let w = World::new();
    let [first, second, theirs, later] = [(); 4].map(|()| nova_model::RunId::new());
    let step = |run, file: &str, text: &str| {
        w.write(file, text);
        w.book.step(run, None, Some(&w.root.join(file)), "").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    w.book.begins(w.thing, first).unwrap();
    step(first, "a.txt", TWO);
    w.book.begins(ThingId::new(), theirs).unwrap();
    step(theirs, "theirs.txt", "by the other\n");
    step(theirs, "both.txt", "by the other\n");
    w.book.ends(first).unwrap();
    // The person writes by hand, between two steps and while one goes on, and in a file of the plan too.
    w.write("by hand.txt", "one\n");
    w.book.begins(w.thing, second).unwrap();
    step(second, "plan.txt", "one\ntwo\n");
    // Neither has a line: an empty file, and one that is no text.
    step(second, "empty.txt", "");
    step(second, "raw.bin", "\0one");
    step(second, "raw.bin", "\0two");
    step(second, "by both.bin", "\0one");
    w.write("by both.bin", "\0by hand");
    step(second, "both.txt", "by the other\nby the plan\n");
    step(second, "mixed.txt", "by the plan\n");
    w.write("mixed.txt", "by the plan\nby hand\n");
    w.write("by hand too.txt", "one\n");
    w.book.ends(theirs).unwrap();
    w.book.ends(second).unwrap();
    // What the session did after the plan is not of the plan either.
    w.book.begins(w.thing, later).unwrap();
    step(later, "later.txt", "one\n");
    w.book.ends(later).unwrap();

    let plan = Span::Plan(first, second);
    let own = w.book.own(w.thing, plan).unwrap();
    let files: Vec<_> = own.files.iter().map(|it| (&*it.path, it.added, it.removed)).collect();
    assert_eq!(files, [("a.txt", 2, 2), ("plan.txt", 2, 0), ("empty.txt", 0, 0), ("raw.bin", 0, 0)]);
    assert_eq!(own.unsure, 5, "both.txt, mixed.txt, by both.bin and the two by hand");

    w.book.keep_own(w.thing, plan).unwrap();
    let look = w.look(plan);
    let kept: Vec<_> = look.files.iter().filter(|it| it.kept || it.parts.iter().any(|p| p.kept == Kept::All)).collect();
    let all = ["a.txt", "plan.txt", "empty.txt", "raw.bin"];
    assert_eq!(kept.iter().map(|it| &*it.path).collect::<Vec<_>>(), all, "{look:#?}");
    assert!(look.files.iter().all(|it| it.path != "theirs.txt" && it.path != "later.txt"));
    // One press takes it back.
    w.book.undo().unwrap();
    assert_eq!(w.look(plan).kept, 0);
    w.book.keep_own(w.thing, plan).unwrap();
    w.book.commit(w.thing, plan, "The plan", w.look(plan).kept).unwrap();
    assert_eq!(
        w.git(&["show", "--name-only", "--format="]).split_whitespace().collect::<Vec<_>>(),
        ["a.txt", "empty.txt", "plan.txt", "raw.bin"]
    );
}

/// Another branch is chosen between two steps, and what is committed there is no work of this plan.
#[test]
fn what_another_branch_brings_between_two_steps_is_not_surely_of_the_plan() {
    let w = World::new();
    w.git(&["switch", "-qc", "other"]);
    w.write("a.txt", TWO.replace('2', "of the other branch"));
    w.write("other.txt", "of the other branch\n");
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Other"]);
    w.git(&["switch", "-q", "main"]);
    let [first, second] = [(); 2].map(|()| nova_model::RunId::new());
    w.book.begins(w.thing, first).unwrap();
    w.write("one.txt", "one\n");
    w.book.step(first, None, Some(&w.root.join("one.txt")), "").unwrap();
    w.book.ends(first).unwrap();
    w.git(&["switch", "-q", "other"]);
    w.book.begins(w.thing, second).unwrap();
    let text = String::from_utf8(w.read("a.txt")).unwrap();
    w.write("a.txt", text + "by the plan\n");
    w.book.step(second, None, Some(&w.root.join("a.txt")), "").unwrap();
    w.book.ends(second).unwrap();
    let plan = Span::Plan(first, second);
    let own = w.book.own(w.thing, plan).unwrap();
    // Of the file that the branch brought only the line of the agent counts.
    let files: Vec<_> = own.files.iter().map(|it| (&*it.path, it.added, it.removed)).collect();
    assert_eq!(files, [("one.txt", 1, 0), ("a.txt", 1, 0)], "{own:?}");
    w.book.keep_own(w.thing, plan).unwrap();
    w.book.commit(w.thing, plan, "The plan", w.look(plan).kept).unwrap();
    let went = w.git(&["show", "--numstat", "--format="]);
    assert_eq!(went.split_whitespace().collect::<Vec<_>>(), ["1", "0", "a.txt", "1", "0", "one.txt"]);
}

/// The agent changes a file in the first step of a plan, the person writes a line into it while nobody works, and the agent changes
/// the file again in the next step. Nova saw how the file lay when that one began, so it knows that the line is not the agent's.
#[test]
fn a_line_that_a_person_wrote_between_two_steps_is_not_picked_for_the_plan() {
    let w = World::new();
    let text = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";
    w.write("pay.txt", text);
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Second"]);
    let [first, second] = [(); 2].map(|()| nova_model::RunId::new());
    let turn = |run, from: &str, to: &str| {
        w.book.begins(w.thing, run).unwrap();
        let text = String::from_utf8(w.read("pay.txt")).unwrap();
        w.write("pay.txt", text.replacen(from, to, 1));
        w.book.step(run, None, Some(&w.root.join("pay.txt")), "").unwrap();
        w.book.ends(run).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    turn(first, "one\n", "one by the agent\n");
    let text = String::from_utf8(w.read("pay.txt")).unwrap();
    w.write("pay.txt", text + "a secret by hand\n");
    turn(second, "two\n", "two by the agent\n");
    let plan = Span::Plan(first, second);
    w.book.keep_own(w.thing, plan).unwrap();
    let kept = w.look(plan).kept;
    if kept > 0 {
        w.book.commit(w.thing, plan, "The plan", kept).unwrap();
    }
    assert!(!w.git(&["show", "HEAD:pay.txt"]).contains("by hand"), "it was committed with the plan");
    let own = w.book.own(w.thing, plan).unwrap();
    assert_eq!((own.files.len(), own.unsure), (0, 1), "{own:?}");
}

/// The person writes into a file while the agent is at work, and then the agent changes another line of it. No step says that, and
/// its own first look at the file was before that. So nobody can tell the line from the agent's, and the file is not surely its own.
#[test]
fn a_line_that_a_person_wrote_before_a_step_in_the_same_file_is_not_surely_the_agents() {
    let w = World::new();
    w.write("first.txt", "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n");
    w.write("again.txt", "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n");
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Second"]);
    let run = nova_model::RunId::new();
    let step = |file: &str| {
        w.book.step(run, None, Some(&w.root.join(file)), "").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    let edit = |file: &str, from: &str, to: &str| {
        let text = String::from_utf8(w.read(file)).unwrap();
        assert!(text.contains(from));
        w.write(file, text.replacen(from, to, 1));
    };
    w.book.begins(w.thing, run).unwrap();
    edit("first.txt", "ten\n", "ten\nby hand\n");
    edit("first.txt", "one\n", "one by the agent\n");
    step("first.txt");
    edit("again.txt", "one\n", "one by the agent\n");
    step("again.txt");
    edit("again.txt", "ten\n", "ten\nby hand\n");
    edit("again.txt", "two\n", "two by the agent\n");
    step("again.txt");
    w.book.ends(run).unwrap();
    let own = w.book.own(w.thing, Span::Plan(run, run)).unwrap();
    let files: Vec<_> = own.files.iter().map(|it| (&*it.path, it.added, it.removed)).collect();
    assert_eq!((files, own.unsure), (vec![], 2));
}
