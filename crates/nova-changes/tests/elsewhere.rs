//! What a turn did in another branch is shown, and never comes into this one. What nobody else touched can be dropped.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_model::{NoCode, RunId, changes::*};
use world::*;

const TEN: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";

fn nine() -> String {
    TEN.replace("9\n", "nine\n")
}

/// `own.txt` and `draft.txt` are on `main`, and on `other` beside five files of its own.
fn apart() -> World {
    let w = World::empty(&[]);
    w.write("own.txt", TEN);
    w.write("draft.txt", TEN);
    commits(&w, "First");
    w.git(&["checkout", "-q", "-b", "other"]);
    (0..5).for_each(|n| w.write(&format!("theirs/{n}.txt"), TEN));
    commits(&w, "Theirs");
    w.git(&["checkout", "-q", "main"]);
    w
}

fn commits(w: &World, words: &str) {
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", words]);
}

fn turn(w: &World, does: impl FnOnce(&World)) {
    let run = RunId::new();
    w.book.begins(w.thing, run).unwrap();
    does(w);
    w.book.ends(run).unwrap();
}

/// The turn makes a branch, commits there and goes back.
fn in_feature(w: &World) {
    w.git(&["checkout", "-q", "-b", "feature"]);
    w.write("own.txt", nine());
    w.write("fresh.txt", "fresh\n");
    commits(w, "Mine");
    w.git(&["checkout", "-q", "main"]);
}

fn paths(w: &World) -> Vec<(String, Option<String>)> {
    w.look(Span::Last).files.into_iter().map(|it| (it.path, it.away)).collect()
}

fn in_head(w: &World) -> String {
    w.git(&["show", "--name-status", "--format=", "HEAD"])
}

fn drops(w: &World, path: &str) -> nova_changes::Result<()> {
    w.book.put_back(w.thing, Span::Last, &all(&w.file(Span::Last, path)))
}

fn exists(w: &World, path: &str) -> bool {
    w.root.join(path).exists()
}

#[test]
fn commit_leaves_what_is_in_another_branch_where_it_is() {
    let w = apart();
    turn(&w, |w| {
        in_feature(w);
        w.write("note.txt", "note\n");
    });
    let look = w.look(Span::Last);
    assert!(look.commit.all);
    w.book.commit_all(w.thing, Span::Last, "Note", &look.id).unwrap();
    assert_eq!(in_head(&w), "A\tnote.txt\n");
    assert_eq!(w.git(&["status", "--porcelain"]), "", "nothing is taken out again by the next commit");
    // Both are shown still, and there is nothing more to press.
    let feature = || Some("feature".to_owned());
    assert_eq!(paths(&w), [("fresh.txt".into(), feature()), ("note.txt".into(), None), ("own.txt".into(), feature())]);
    let look = w.look(Span::Last);
    assert_eq!((look.count, look.commit.all, look.commit.no.is_some()), (3, false, true));
    let no = w.book.commit_all(w.thing, Span::Last, "Again", &look.id).unwrap_err();
    assert_eq!(no.code, NoCode::Late, "{no:?}");
    assert_eq!(in_head(&w), "A\tnote.txt\n");
}

#[test]
fn what_is_in_another_branch_is_not_kept_and_the_reason_names_it() {
    let w = apart();
    turn(&w, |w| {
        in_feature(w);
        w.write("note.txt", "note\n");
    });
    let keep = |path: &str| w.book.keep(w.thing, Span::Last, &all(&w.file(Span::Last, path)), true);
    for path in ["own.txt", "fresh.txt"] {
        let no = keep(path).unwrap_err();
        assert_eq!(no.code, NoCode::Late, "{path}: {no:?}");
        assert!(no.words.contains("the branch feature"), "{no:?}");
    }
    keep("note.txt").unwrap();
    let look = w.look(Span::Last);
    assert_eq!((look.kept, look.parts), (1, 1), "only what can be committed counts");
    w.book.commit(w.thing, Span::Last, "Note", look.kept).unwrap();
    assert_eq!(in_head(&w), "A\tnote.txt\n");
}

/// Kept while it lay here, and then the folder went to another branch.
#[test]
fn what_was_kept_before_the_folder_went_elsewhere_is_not_committed_there() {
    let w = apart();
    turn(&w, |w| {
        w.git(&["checkout", "-q", "-b", "feature"]);
        w.write("own.txt", nine());
        w.write("fresh.txt", "fresh\n");
    });
    for path in ["own.txt", "fresh.txt"] {
        w.book.keep(w.thing, Span::Last, &all(&w.file(Span::Last, path)), true).unwrap();
    }
    assert_eq!(w.look(Span::Last).kept, 2);
    commits(&w, "Mine");
    w.git(&["checkout", "-q", "main"]);
    let look = w.look(Span::Last);
    assert_eq!((look.kept, look.commit.all, look.commit.no.is_some()), (0, false, true));
    assert!(look.files.iter().all(|it| !it.kept && it.parts.iter().all(|it| it.kept == Kept::No)), "{look:#?}");
    let head = w.git(&["rev-parse", "HEAD"]);
    w.book.commit(w.thing, Span::Last, "No", 0).unwrap_err();
    w.book.commit(w.thing, Span::Last, "No", 2).unwrap_err();
    assert_eq!(w.git(&["rev-parse", "HEAD"]), head);
}

/// The turn is over, and the person wrote on, committed, merged or threw it away. What it left is in this folder no more.
#[test]
fn what_the_folder_has_no_more_is_not_committed_from_an_old_look() {
    let w = apart();
    turn(&w, |w| {
        w.git(&["merge", "-q", "--ff-only", "other"]);
        w.write("own.txt", nine());
        w.write("free.txt", "free\n");
    });
    w.write("own.txt", TEN.replace("3\n", "three\n"));
    assert_eq!(paths(&w), [("free.txt".into(), None), ("own.txt".into(), Some(String::new()))]);
    let look = w.look(Span::Last);
    w.book.commit_all(w.thing, Span::Last, "Free", &look.id).unwrap();
    assert_eq!(in_head(&w), "A\tfree.txt\n");
}

/// What came along from the other branch into this one is here, whatever way it took.
#[test]
fn what_came_along_is_no_longer_called_elsewhere() {
    for way in [&["merge", "-q", "--ff-only", "feature"][..], &["cherry-pick", "feature"]] {
        let w = apart();
        turn(&w, |w| {
            in_feature(w);
            w.write("note.txt", "note\n");
        });
        w.git(way);
        assert!(paths(&w).iter().all(|it| it.1.is_none()), "{way:?}: {:?}", paths(&w));
    }
}

#[test]
fn a_turn_that_only_worked_in_a_branch_of_its_own_shows_it() {
    let w = apart();
    turn(&w, in_feature);
    let feature = Some("feature".to_owned());
    assert_eq!(paths(&w), [("fresh.txt".into(), feature.clone()), ("own.txt".into(), feature)]);
    let look = w.look(Span::Last);
    assert_eq!((look.added, look.removed, look.came, look.commit.all), (2, 1, 0, false));
    // Another Nova that opens the folder knows it too.
    let again = shelf(w.room.path(), None).book(&w.root).unwrap();
    assert_eq!(again.look(w.thing, Span::Last, "").unwrap().count, 2);
}

/// Whoever only looked at another branch did nothing, and the turn before stays the last.
#[test]
fn a_turn_that_only_looked_at_another_branch_is_forgotten() {
    let w = apart();
    turn(&w, |w| w.write("own.txt", nine()));
    w.git(&["stash", "-q"]);
    w.git(&["stash", "pop", "-q"]);
    turn(&w, |w| {
        w.git(&["checkout", "-q", "other"]);
        w.git(&["checkout", "-q", "main"]);
    });
    assert_eq!(paths(&w), [("own.txt".into(), None)]);
}

/// The turn commits, and others' files come: nobody else touched its own.
#[test]
fn drop_takes_back_what_the_turn_committed_after_a_merge() {
    let merge = |w: &World| {
        w.git(&["merge", "-q", "--no-edit", "other"]);
    };
    for within in [true, false] {
        let w = apart();
        turn(&w, |w| {
            w.write("own.txt", nine());
            w.write("fresh.txt", "fresh\n");
            w.git(&["rm", "-q", "draft.txt"]);
            commits(w, "Mine");
            if within {
                merge(w);
            }
        });
        if !within {
            merge(&w);
        }
        for path in ["own.txt", "fresh.txt", "draft.txt"] {
            drops(&w, path).unwrap_or_else(|no| panic!("{path}, within {within}: {no:?}"));
        }
        assert_eq!(w.read("own.txt"), TEN.as_bytes());
        assert_eq!(w.read("draft.txt"), TEN.as_bytes());
        assert!(!exists(&w, "fresh.txt") && exists(&w, "theirs/0.txt"));
    }
}

/// Its commit is another one after that, and the branch is the same, also when the person was elsewhere meanwhile.
#[test]
fn drop_takes_back_what_was_committed_when_a_pull_made_it_anew() {
    for elsewhere in [false, true] {
        let w = apart();
        turn(&w, |w| {
            for text in [TEN.replace("3\n", "three\n"), nine()] {
                w.write("own.txt", text);
                commits(w, "Mine");
            }
        });
        if elsewhere {
            w.git(&["checkout", "-q", "other"]);
            w.git(&["checkout", "-q", "main"]);
        }
        w.git(&["rebase", "-q", "other"]);
        drops(&w, "own.txt").unwrap_or_else(|no| panic!("elsewhere {elsewhere}: {no:?}"));
        assert_eq!(w.read("own.txt"), TEN.as_bytes());
    }
}

/// What the person had open lies in no commit. The turn wrote over it, and gets it back.
#[test]
fn drop_brings_back_what_the_person_had_open_after_a_merge() {
    for within in [true, false] {
        let w = apart();
        let theirs = TEN.replace("5\n", "the person's\n");
        w.write("own.txt", &theirs);
        turn(&w, |w| {
            if within {
                w.git(&["merge", "-q", "--ff-only", "other"]);
            }
            w.write("own.txt", theirs.replace("9\n", "nine\n"));
        });
        if !within {
            w.git(&["merge", "-q", "--ff-only", "other"]);
        }
        drops(&w, "own.txt").unwrap_or_else(|no| panic!("within {within}: {no:?}"));
        assert_eq!(w.read("own.txt"), theirs.as_bytes());
    }
}

/// `other` has the very same text by itself. What stood there on `main` is nothing that belongs to it.
#[test]
fn drop_brings_nothing_of_one_branch_into_another_that_has_the_same_text() {
    let w = apart();
    w.git(&["checkout", "-q", "other"]);
    w.write("own.txt", nine());
    w.git(&["rm", "-q", "draft.txt"]);
    commits(&w, "The same");
    w.git(&["checkout", "-q", "main"]);
    turn(&w, |w| {
        w.write("own.txt", nine());
        w.git(&["rm", "-q", "draft.txt"]);
        commits(w, "Mine");
        w.git(&["checkout", "-q", "other"]);
    });
    for path in ["own.txt", "draft.txt"] {
        drops(&w, path).unwrap_err();
    }
    assert_eq!((w.read("own.txt"), exists(&w, "draft.txt")), (nine().into_bytes(), false));
}

#[test]
fn drop_says_in_which_branch_it_is() {
    let w = apart();
    turn(&w, in_feature);
    let no = drops(&w, "own.txt").unwrap_err();
    assert_eq!(no.code, NoCode::Late);
    assert!(no.words.contains("the branch feature"), "{no:?}");
    assert_eq!((w.read("own.txt"), exists(&w, "fresh.txt")), (TEN.as_bytes().to_vec(), false));
}

/// The turn moved the file, and somebody committed other lines at its old place: nobody has them at the new one.
#[test]
fn what_moved_takes_along_no_line_that_the_folder_does_not_have() {
    let w = apart();
    turn(&w, |w| {
        w.git(&["mv", "own.txt", "moved.txt"]);
        w.write("moved.txt", nine());
    });
    w.git(&["reset", "-q"]);
    w.write("own.txt", TEN.replace("2\n", "theirs\n"));
    w.git(&["commit", "-qm", "Theirs", "own.txt"]);
    std::fs::remove_file(w.root.join("own.txt")).unwrap();
    let (look, before) = (w.look(Span::Last), w.git(&["rev-parse", "HEAD"]));
    assert_eq!(look.files.iter().map(|it| it.became).collect::<Vec<_>>(), [Became::Moved]);
    let no = w.book.commit_all(w.thing, Span::Last, "All", &look.id).unwrap_err();
    assert_eq!(no.code, NoCode::Invalid);
    assert!(no.words.contains("own.txt has lines in the last commit that moved.txt does not have"), "{no:?}");
    assert_eq!(w.git(&["rev-parse", "HEAD"]), before);
    // There both can be seen, and one press takes the folder as it is.
    let look = w.look(Span::Folder);
    w.book.commit_all(w.thing, Span::Folder, "All", &look.id).unwrap();
    assert_eq!(w.git(&["show", "HEAD:moved.txt"]), nine());
    assert!(w.git(&["status", "--porcelain"]).is_empty());
}

#[test]
fn what_moved_keeps_the_lines_that_the_turn_committed_before() {
    let w = apart();
    let both = nine().replace("2\n", "two\n");
    turn(&w, |w| {
        w.write("own.txt", TEN.replace("2\n", "two\n"));
        commits(w, "Mine");
        std::fs::rename(w.root.join("own.txt"), w.root.join("moved.txt")).unwrap();
        w.write("moved.txt", &both);
    });
    let look = w.look(Span::Last);
    w.book.commit_all(w.thing, Span::Last, "All", &look.id).unwrap();
    assert_eq!((w.git(&["show", "HEAD:moved.txt"]), exists(&w, "own.txt")), (both, false));
    assert!(w.git(&["status", "--porcelain"]).is_empty());
}

/// Whatever a turn and the person did with branches: one press brings no file and no line that the folder does not have, and
/// takes none away that it has.
#[test]
fn one_press_commits_only_what_the_folder_has_wherever_it_went() {
    for seed in 0..40 {
        let w = apart();
        let mut dice: u64 = seed * 7_919 + 13;
        let mut roll = |sides: u64| {
            dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (dice >> 33) % sides
        };
        let mut told = vec![];
        let mut step = |w: &World| {
            let path = ["own.txt", "draft.txt", "new.txt", "theirs/1.txt"][roll(4) as usize];
            let branch = ["main", "other", "feature"][roll(3) as usize];
            let does = roll(7);
            told.push((does, path, branch));
            // What git refuses is no step.
            let git = |args: &[&str]| {
                std::process::Command::new("git").args(args).current_dir(&w.root).output().unwrap();
            };
            match does {
                0 | 1 => w.write(path, TEN.replace(&format!("{}\n", roll(9) + 1), &format!("{branch}\n"))),
                2 => _ = std::fs::remove_file(w.root.join(path)),
                3 => {
                    git(&["add", "-A"]);
                    git(&["commit", "-qm", "Mine"]);
                }
                4 | 5 => {
                    git(&["branch", "feature"]);
                    git(&["checkout", "-q", branch]);
                }
                _ => {
                    git(&["merge", "-q", "--no-edit", branch]);
                    git(&["merge", "--abort"]);
                }
            }
        };
        turn(&w, |w| (0..6).for_each(|_| step(w)));
        (0..seed % 4).for_each(|_| step(&w));
        let look = w.look(Span::Last);
        let before = w.git(&["rev-parse", "HEAD"]);
        let done = w.book.commit_all(w.thing, Span::Last, "All", &look.id);
        assert_eq!(done.is_ok(), before != w.git(&["rev-parse", "HEAD"]), "{seed}: {done:?}");
        if done.is_ok() {
            let took = w.git(&["show", "--no-renames", "--name-only", "--format=", "HEAD"]);
            for path in took.lines() {
                let lies = std::fs::read_to_string(w.root.join(path)).ok();
                let there = w.git(&["ls-tree", "--name-only", "HEAD", "--", path]);
                let says = || format!("{seed}: {path}\n{look:#?}\n{told:?}");
                assert_eq!(!there.is_empty(), lies.is_some(), "{}", says());
                let came = w.git(&["show", "--no-renames", "--format=", "HEAD", "--", path]);
                let mut came = came.lines().filter(|it| !it.starts_with("+++")).filter_map(|it| it.strip_prefix('+'));
                assert!(came.all(|it| lies.iter().any(|all| all.lines().any(|line| line == it))), "{}", says());
            }
        }
    }
}
