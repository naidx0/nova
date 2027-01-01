//! A large change, and one whose beginning is another branch. What looks like deletions is none.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_model::{RunId, changes::*};
use world::*;

/// So many that more than 2,000 of them have an edit: there git looks no further when names are of no help. Every file has words
/// of its own.
const MANY: usize = 2_300;
/// So many that more than 500 have an edit: more than Nova leaves to git.
const SOME: usize = 600;

fn text(n: usize) -> String {
    (0..12).map(|line| format!("let value_{n}_{line} = begin({});\n", n * 31 + line)).collect()
}

/// Every folder has a file of the same name, as in Rust, and all of them move: most with a small edit, some as they are.
fn moves(w: &World, many: usize) {
    (0..many).for_each(|n| w.write(&format!("old/part{n}/mod.rs"), text(n)));
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "All"]);
    std::fs::rename(w.root.join("old"), w.root.join("new")).unwrap();
    for n in (0..many).filter(|n| n % 10 > 0) {
        w.write(&format!("new/part{n}/mod.rs"), text(n).replacen("begin(", "edited(", 1));
    }
}

/// All the files of a look: the first answer has only as many as fit.
fn files(w: &World, span: Span) -> Vec<FileChange> {
    let look = w.look(span);
    let mut all = look.files;
    while all.len() < look.count as usize {
        all.extend(w.book.files(&look.id, all.len() as u32).unwrap());
    }
    all
}

#[test]
fn what_moved_stands_once_however_much_moved() {
    let w = World::empty(&[]);
    moves(&w, MANY);
    let all = files(&w, Span::Folder);
    let count = |it| all.iter().filter(|file| file.became == it).count();
    let is = [Became::Moved, Became::Gone, Became::New].map(count);
    assert_eq!(is, [MANY, 0, 0], "moved, gone and new");
    let one = all.iter().find(|it| it.path == "new/part7/mod.rs").unwrap();
    assert_eq!((one.was.as_deref(), one.added, one.removed), (Some("old/part7/mod.rs"), 1, 1));
    let same = all.iter().find(|it| it.path == "new/part10/mod.rs").unwrap();
    assert_eq!((same.was.as_deref(), same.added, same.removed), (Some("old/part10/mod.rs"), 0, 0));
}

/// The bytes of a pair go back to where they were, and what it became is gone; taken back it is the other way round. A commit
/// has both, too.
#[test]
fn a_pair_is_dropped_and_kept_as_the_two_files_that_it_is() {
    let w = World::empty(&[]);
    moves(&w, SOME);
    let (old, new) = ("old/part7/mod.rs", "new/part7/mod.rs");
    let now = w.read(new);
    let one = |w: &World| files(w, Span::Folder).into_iter().find(|it| it.path == new).unwrap();
    assert_eq!(one(&w).became, Became::Moved);
    w.book.put_back(w.thing, Span::Folder, &all(&one(&w))).unwrap();
    assert_eq!((w.read(old), w.root.join(new).exists()), (text(7).into_bytes(), false));
    w.book.undo().unwrap();
    assert_eq!((w.read(new), w.root.join(old).exists()), (now, false));
    w.book.keep(w.thing, Span::Folder, &all(&one(&w)), true).unwrap();
    w.book.commit(w.thing, Span::Folder, "One", w.look(Span::Folder).kept).unwrap();
    assert_eq!(w.git(&["show", "--no-renames", "--name-status", "--format=", "HEAD"]), format!("A\t{new}\nD\t{old}\n"));
}

/// Two came that are as near to the one that is gone, and one came that shares less than half with it: nobody says "moved".
#[test]
fn what_is_not_clear_did_not_move() {
    let w = World::empty(&[]);
    moves(&w, SOME);
    for word in ["left", "right"] {
        w.write(&format!("{word}/mod.rs"), text(7).replacen("begin", word, 1));
    }
    std::fs::remove_file(w.root.join("new/part7/mod.rs")).unwrap();
    let other = |n: usize| {
        text(n).lines().take(5).chain(text(n + 9_000).lines()).map(|it| format!("{it}\n")).collect::<String>()
    };
    w.write("new/part9/mod.rs", other(9));
    let all = files(&w, Span::Folder);
    let is = |path: &str| all.iter().find(|it| it.path == path).map(|it| it.became);
    for (path, became) in [
        ("old/part7/mod.rs", Became::Gone),
        ("left/mod.rs", Became::New),
        ("right/mod.rs", Became::New),
        ("old/part9/mod.rs", Became::Gone),
        ("new/part9/mod.rs", Became::New),
        ("new/part8/mod.rs", Became::Moved),
    ] {
        assert_eq!(is(path), Some(became), "{path}");
    }
}

#[test]
fn a_branch_that_is_far_behind_shows_only_its_own() {
    let w = World::new();
    (0..60).for_each(|n| w.write(&format!("theirs/{n}.rs"), text(n)));
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Theirs"]);
    w.git(&["checkout", "-q", "-b", "mine"]);
    w.write("mine.rs", "mine\n");
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Mine"]);
    w.git(&["checkout", "-q", "main"]);
    for n in 0..40 {
        w.write(&format!("later/{n}.rs"), text(n));
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "Later"]);
    }
    w.git(&["checkout", "-q", "mine"]);
    let paths: Vec<_> = files(&w, Span::Branch).into_iter().map(|it| it.path).collect();
    assert_eq!(paths, ["mine.rs"]);
}

/// Two branches with other files, and a turn that changes one of them.
fn two_branches() -> World {
    let w = World::new();
    w.git(&["checkout", "-q", "-b", "other"]);
    (0..60).for_each(|n| w.write(&format!("theirs/{n}.rs"), text(n)));
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Theirs"]);
    w
}

#[test]
fn a_branch_changed_after_the_last_turn_is_nothing_that_the_turn_deleted() {
    let w = two_branches();
    w.job(w.thing, &[("mine.rs", "mine\n", "Because.")]);
    w.git(&["checkout", "-q", "main"]);
    let paths: Vec<_> = files(&w, Span::Last).into_iter().map(|it| (it.path, it.became)).collect();
    assert_eq!(paths, [("mine.rs".to_owned(), Became::New)]);
}

#[test]
fn a_branch_changed_within_a_turn_is_nothing_that_the_turn_deleted() {
    let w = two_branches();
    let run = RunId::new();
    w.book.begins(w.thing, run).unwrap();
    w.git(&["checkout", "-q", "main"]);
    w.write("mine.rs", "mine\n");
    w.book.step(run, None, Some(&w.root.join("mine.rs")), "Because.").unwrap();
    w.book.ends(run).unwrap();
    let paths: Vec<_> = files(&w, Span::Last).into_iter().map(|it| (it.path, it.became)).collect();
    assert_eq!(paths, [("mine.rs".to_owned(), Became::New)]);
}

/// The files that a look names, each with what became of it, and the lines that came and went.
fn seen(w: &World, span: Span) -> Vec<(String, Became, u32, u32)> {
    files(w, span).into_iter().map(|it| (it.path, it.became, it.added, it.removed)).collect()
}

fn came(w: &World) -> u32 {
    w.look(Span::Last).came
}

/// A turn that does this in the folder. Git's log has whole seconds, and here a step takes less.
fn turn(w: &World, does: impl FnOnce(&World)) -> RunId {
    let run = RunId::new();
    w.book.begins(w.thing, run).unwrap();
    does(w);
    w.book.ends(run).unwrap();
    run
}

fn commits(w: &World, path: &str, text: &str) {
    w.write(path, text);
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Mine"]);
}

const TEN: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";

/// On `main` and on `other` there is `shared.txt`, each with a line of its own, and only `other` has `theirs`.
fn apart() -> World {
    let w = World::empty(&[]);
    w.write("shared.txt", TEN);
    w.write("own.txt", TEN);
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "First"]);
    w.git(&["checkout", "-q", "-b", "other"]);
    w.write("shared.txt", TEN.replace("2\n", "other\n"));
    (0..5).for_each(|n| w.write(&format!("theirs/{n}.txt"), TEN));
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Theirs"]);
    w.git(&["checkout", "-q", "main"]);
    w
}

#[test]
fn what_a_turn_committed_is_seen_after_it_went_to_another_branch() {
    let w = apart();
    turn(&w, |w| {
        commits(w, "own.txt", &TEN.replace("9\n", "nine\n"));
        w.git(&["checkout", "-q", "other"]);
    });
    assert_eq!(seen(&w, Span::Last), [("own.txt".into(), Became::Changed, 1, 1)]);
    assert_eq!(came(&w), 6);
}

#[test]
fn a_turn_that_goes_away_and_comes_back_shows_what_it_did_in_both() {
    let w = apart();
    turn(&w, |w| {
        commits(w, "own.txt", &TEN.replace("9\n", "nine\n"));
        w.git(&["checkout", "-q", "other"]);
        commits(w, "theirs/1.txt", &TEN.replace("3\n", "three\n"));
        w.git(&["checkout", "-q", "main"]);
        w.write("new.txt", "new\n");
    });
    let all = seen(&w, Span::Last);
    assert_eq!(
        all.iter().map(|it| (&*it.0, it.2, it.3)).collect::<Vec<_>>(),
        [("new.txt", 1, 0), ("own.txt", 1, 1), ("theirs/1.txt", 1, 1)]
    );
}

#[test]
fn commits_that_a_turn_makes_anew_are_its_work() {
    let nine = TEN.replace("9\n", "nine\n");
    let ways: [(&str, &dyn Fn(&World)); 5] = [
        ("amended", &|w| {
            commits(w, "own.txt", "something else\n");
            w.write("own.txt", &nine);
            w.git(&["commit", "-qa", "--amend", "-m", "Mine"]);
            w.git(&["checkout", "-q", "other"]);
        }),
        ("reset and still there", &|w| {
            commits(w, "own.txt", &nine);
            w.git(&["reset", "-q", "--soft", "HEAD~1"]);
        }),
        ("reset and made again", &|w| {
            commits(w, "own.txt", "something else\n");
            w.git(&["reset", "-q", "--hard", "HEAD~1"]);
            commits(w, "own.txt", &nine);
        }),
        ("rebased", &|w| {
            commits(w, "own.txt", &nine);
            w.git(&["rebase", "-q", "other"]);
        }),
        ("picked", &|w| {
            commits(w, "own.txt", &nine);
            w.git(&["checkout", "-q", "other"]);
            w.git(&["cherry-pick", "main"]);
        }),
    ];
    for (what, does) in ways {
        let w = apart();
        turn(&w, does);
        assert_eq!(seen(&w, Span::Last), [("own.txt".into(), Became::Changed, 1, 1)], "{what}");
    }
}

/// An older commit of the branch is made anew with it, and is not of this turn.
#[test]
fn a_rebase_makes_nothing_of_before_the_turn_its_work() {
    let w = apart();
    commits(&w, "older.txt", "older\n");
    turn(&w, |w| {
        commits(w, "own.txt", &TEN.replace("9\n", "nine\n"));
        w.git(&["rebase", "-q", "other"]);
    });
    assert_eq!(seen(&w, Span::Last), [("own.txt".into(), Became::Changed, 1, 1)]);
}

#[test]
fn what_a_turn_settled_in_a_merge_is_its_work_and_the_rest_is_not() {
    let w = apart();
    turn(&w, |w| {
        commits(w, "shared.txt", &TEN.replace("2\n", "mine\n"));
        let _ = std::process::Command::new("git").args(["merge", "-q", "other"]).current_dir(&w.root).output().unwrap();
        commits(w, "shared.txt", &TEN.replace("2\n", "both\n"));
    });
    assert_eq!(seen(&w, Span::Last), [("shared.txt".into(), Became::Changed, 1, 1)]);
    assert!(w.lines(Span::Last, "shared.txt").contains(&"+both".into()));
    assert_eq!(came(&w), 5);
}

#[test]
fn a_pull_brings_nothing_that_the_turn_did() {
    let w = apart();
    turn(&w, |w| {
        w.git(&["merge", "-q", "--ff-only", "other"]);
        w.write("own.txt", TEN.replace("9\n", "nine\n"));
    });
    assert_eq!(seen(&w, Span::Last), [("own.txt".into(), Became::Changed, 1, 1)]);
}

/// What the person had changed and not committed goes along to the other branch, and is still theirs.
#[test]
fn what_lay_there_before_the_turn_is_not_its_work_on_another_branch() {
    let w = apart();
    w.write("own.txt", TEN.replace("5\n", "the person's\n"));
    w.write("draft.txt", "the person's\n");
    turn(&w, |w| {
        w.git(&["checkout", "-q", "other"]);
        w.write("new.txt", "new\n");
    });
    assert_eq!(seen(&w, Span::Last), [("new.txt".into(), Became::New, 1, 0)]);
}

#[test]
fn a_turn_that_is_over_keeps_what_it_showed_whatever_branch_comes() {
    let w = apart();
    turn(&w, |w| w.write("own.txt", TEN.replace("9\n", "nine\n")));
    let before = seen(&w, Span::Last);
    w.git(&["checkout", "-q", "other"]);
    assert_eq!((seen(&w, Span::Last), came(&w)), (before.clone(), 0));
    commits(&w, "later.txt", "later\n");
    w.git(&["checkout", "-q", "main"]);
    assert_eq!(seen(&w, Span::Last), before);
}

/// Undo writes nothing of the one branch into the other, and over nothing that the turn did not leave so.
#[test]
fn undo_on_another_branch_changes_nothing_when_it_cannot_tell() {
    let w = apart();
    turn(&w, |w| {
        std::fs::remove_file(w.root.join("shared.txt")).unwrap();
        commits(w, "own.txt", &TEN.replace("9\n", "nine\n"));
        w.write("free.txt", "free\n");
    });
    w.git(&["checkout", "-q", "other"]);
    let lies = || ["shared.txt", "own.txt", "theirs/0.txt"].map(|it| w.read(it));
    let before = lies();
    for path in ["shared.txt", "own.txt"] {
        let file = w.file(Span::Last, path);
        let no = w.book.put_back(w.thing, Span::Last, &all(&file)).unwrap_err();
        assert_eq!(no.code, nova_model::NoCode::Late, "{path}: {no:?}");
        assert_eq!(lies(), before, "{path}");
    }
    // What no branch has is still there as the turn left it.
    w.book.put_back(w.thing, Span::Last, &all(&w.file(Span::Last, "free.txt"))).unwrap();
    assert!(!w.root.join("free.txt").exists());
    assert_eq!(lies(), before);
}

/// A file that the turn took away in a commit, and that the other branch never had, does not come there.
#[test]
fn undo_brings_no_file_of_the_old_branch_into_the_new_one() {
    let w = apart();
    w.git(&["checkout", "-q", "other"]);
    turn(&w, |w| {
        w.git(&["rm", "-q", "theirs/2.txt"]);
        w.git(&["commit", "-qm", "Mine"]);
        w.git(&["checkout", "-q", "main"]);
    });
    let file = w.file(Span::Last, "theirs/2.txt");
    assert_eq!(file.became, Became::Gone);
    w.book.put_back(w.thing, Span::Last, &all(&file)).unwrap_err();
    assert!(!w.root.join("theirs").exists());
}

/// In a worktree git's log is one of its own. Without a log all that is different counts, as ever.
#[test]
fn the_log_is_that_of_the_worktree_and_without_one_all_counts() {
    let w = apart();
    let room = tempfile::tempdir().unwrap();
    let tree = room.path().join("tree");
    w.git(&["worktree", "add", "-q", "-b", "third", tree.to_str().unwrap()]);
    let shelf = shelf(room.path(), None);
    let book = shelf.book(&tree).unwrap();
    let run = RunId::new();
    book.begins(w.thing, run).unwrap();
    // The main checkout goes elsewhere, and that is nothing here.
    w.git(&["checkout", "-q", "other"]);
    world::run(&tree, &["checkout", "-q", "--detach", "other"]);
    std::fs::write(tree.join("new.txt"), "new\n").unwrap();
    book.ends(run).unwrap();
    let names = |book: &nova_changes::Book| {
        book.look(w.thing, Span::Last, "").unwrap().files.into_iter().map(|it| it.path).collect::<Vec<_>>()
    };
    assert_eq!(names(&book), ["new.txt"]);

    let w = apart();
    w.git(&["config", "core.logAllRefUpdates", "false"]);
    std::fs::remove_dir_all(w.root.join(".git/logs")).unwrap();
    turn(&w, |w| {
        w.git(&["checkout", "-q", "other"]);
        w.write("new.txt", "new\n");
    });
    assert_eq!(seen(&w, Span::Last).len(), 7);
}

/// Whoever commits may write what git writes itself of a rebase or a branch.
#[test]
fn the_words_of_a_commit_say_nothing_of_where_the_folder_went() {
    let w = apart();
    turn(&w, |w| {
        for (path, words) in [("one.txt", "Begin anew (start): of it"), ("two.txt", "reset: checkout (pick)")] {
            w.write(path, "one\n");
            w.git(&["add", "-A"]);
            w.git(&["commit", "-qm", words]);
        }
        w.git(&["checkout", "-q", "other"]);
    });
    let paths: Vec<_> = seen(&w, Span::Last).into_iter().map(|it| it.0).collect();
    assert_eq!(paths, ["one.txt", "two.txt"]);
}

/// The most frequent of all: an agent makes a branch for its work.
#[test]
fn a_branch_that_begins_here_brings_nothing() {
    let w = apart();
    turn(&w, |w| {
        w.git(&["checkout", "-q", "-b", "mine"]);
        commits(w, "own.txt", &TEN.replace("9\n", "nine\n"));
    });
    assert_eq!((seen(&w, Span::Last), came(&w)), (vec![("own.txt".into(), Became::Changed, 1, 1)], 0));
}

/// The turn is over, the person pulls and commits.
#[test]
fn a_pull_after_the_turn_is_no_reason_to_refuse_a_commit() {
    let w = apart();
    turn(&w, |w| {
        w.write("own.txt", TEN.replace("9\n", "nine\n"));
        w.write("note.txt", "note\n");
    });
    w.git(&["merge", "-q", "--ff-only", "other"]);
    let look = w.look(Span::Last);
    let got = w.book.commit_all(w.thing, Span::Last, "One", &look.id);
    assert_eq!(got.err().map(|e| e.words), None);
}

/// The turn pulled, or went to another branch. The person commits one file, then the other.
#[test]
fn after_a_turn_that_went_elsewhere_there_can_be_two_commits() {
    for step in [["merge", "-q", "--ff-only", "other"].as_slice(), &["checkout", "-q", "other"]] {
        let w = apart();
        turn(&w, |w| {
            w.git(step);
            w.write("own.txt", TEN.replace("9\n", "nine\n"));
            w.write("note.txt", "note\n");
        });
        for path in ["own.txt", "note.txt"] {
            w.book.keep(w.thing, Span::Last, &all(&w.file(Span::Last, path)), true).unwrap();
            let kept = w.look(Span::Last).kept;
            let got = w.book.commit(w.thing, Span::Last, "One", kept);
            assert_eq!(got.err().map(|e| e.words), None, "{path}");
        }
    }
}

/// The turn pulled, and the person goes on in a file of it.
#[test]
fn a_file_that_the_person_goes_on_with_is_still_here() {
    let w = apart();
    turn(&w, |w| {
        w.git(&["merge", "-q", "--ff-only", "other"]);
        w.write("own.txt", TEN.replace("9\n", "nine\n"));
    });
    w.write("own.txt", TEN.replace("9\n", "nine\n").replace("1\n", "one\n"));
    assert_eq!(w.file(Span::Last, "own.txt").away, None);
}

/// The same with a file that the turn made, and right beside its lines. Commit takes it along, and it is known as committed.
#[test]
fn going_on_beside_the_lines_of_a_turn_that_pulled_leaves_them_here() {
    let w = apart();
    let (own, note) = (TEN.replace("9\n", "nine\n"), "a\nb\n");
    turn(&w, |w| {
        w.git(&["merge", "-q", "--ff-only", "other"]);
        w.write("own.txt", &own);
        w.write("note.txt", note);
    });
    w.write("own.txt", own.replace("nine\n", "nine\nand a half\n"));
    w.write("note.txt", "a\nb\nc\n");
    let look = w.look(Span::Last);
    let away: Vec<_> = look.files.iter().map(|it| (&*it.path, it.away.as_deref())).collect();
    assert_eq!(away, [("note.txt", None), ("own.txt", None)]);
    w.book.commit_all(w.thing, Span::Last, "One", &look.id).unwrap();
    assert_eq!(w.git(&["show", "HEAD:own.txt"]), own);
    assert_eq!(w.git(&["show", "HEAD:note.txt"]), note);
    assert!(w.look(Span::Last).files.iter().all(|it| it.committed), "both are in the last commit");
}

/// What the turn did was put aside, and the person begins these files anew: that is not its work.
#[test]
fn a_file_begun_anew_on_another_branch_is_not_what_the_turn_left() {
    let w = apart();
    turn(&w, |w| {
        w.git(&["merge", "-q", "--ff-only", "other"]);
        w.write("own.txt", TEN.replace("9\n", "nine\n"));
        w.write("note.txt", "a\nb\n");
    });
    w.git(&["stash", "-q", "-u"]);
    w.write("own.txt", TEN.replace("1\n", "one\n"));
    w.write("note.txt", "a\n");
    for path in ["own.txt", "note.txt"] {
        assert_eq!(w.file(Span::Last, path).away.as_deref(), Some(""), "{path}");
    }
}
