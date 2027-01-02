//! What leaves: commits through the person's own git, and a pull request to a bare repository in a temp folder.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_model::{NoCode, changes::*};
use std::{fs, path::PathBuf};
use world::*;

/// A place to send to that has the first commit.
fn far(w: &World) -> PathBuf {
    let far = w.room.path().join("far.git");
    run(w.room.path(), &["init", "-q", "--bare", "-b", "main", "far.git"]);
    w.git(&["remote", "add", "origin", &far.to_string_lossy()]);
    w.git(&["push", "-q", "origin", "main"]);
    far
}

fn keep_all_and_commit(w: &World, message: &str) {
    let look = w.look(Span::Folder);
    for file in &look.files {
        w.book.keep(w.thing, Span::Folder, &all(file), true).unwrap();
    }
    w.book.commit(w.thing, Span::Folder, message, w.look(Span::Folder).kept).unwrap();
}

fn log(w: &World) -> String {
    fs::read_to_string(w.room.path().join("gh.log")).unwrap_or_default()
}

fn send(w: &World, out: &GoesOut) -> Result<(), nova_model::No> {
    w.book.publish(&out.head, &out.to, &out.title, &out.text)
}

#[test]
fn from_main_a_new_branch_goes_out_and_nothing_moves_here() {
    let w = World::new();
    let far = far(&w);
    w.write("a.txt", "one\n");
    keep_all_and_commit(&w, "Never charge twice!\n\nEach payment has an id.");
    let head = w.git(&["rev-parse", "HEAD"]);
    let out = w.look(Span::Folder).out.unwrap();
    assert_eq!((out.no.as_deref(), out.commits.len(), out.into.as_str()), (None, 1, "main"));
    assert!(out.to.starts_with("never-charge-twice-"), "{}", out.to);
    // Looking sends nothing.
    assert_eq!(run(&far, &["branch", "--format=%(refname:short)"]), "main\n");
    assert_eq!(log(&w), "");
    send(&w, &out).unwrap();
    assert_eq!(run(&far, &["rev-parse", &out.to]), head);
    assert_ne!(run(&far, &["rev-parse", "main"]), head, "main there is as it was");
    assert_eq!((w.git(&["branch", "--show-current"]), w.git(&["rev-parse", "HEAD"])), ("main\n".into(), head));
    let asked = format!(
        "pr|create|--head|{}|--base|main|--title|Never charge twice!|--body-file|-\nEach payment has an id.\n",
        out.to
    );
    assert!(log(&w).contains(&asked), "{}", log(&w));
    assert_eq!(w.look(Span::Folder).out.unwrap().url.as_deref(), Some("https://example.com/shop/pull/7"));
}

/// Nothing in the folder is another, and still a person reads something else. What stays the same keeps its name.
#[test]
fn a_remote_that_was_just_added_shows_at_the_next_look() {
    let w = World::new();
    let far = far(&w);
    w.git(&["remote", "remove", "origin"]);
    w.write("a.txt", "one\n");
    let mut last = w.look(Span::Folder);
    assert_eq!(last.out.as_ref().unwrap().remote, "");
    let far = far.to_string_lossy();
    for (line, remote, branch) in [
        (&["remote", "add", "origin", &far][..], "origin", "main"),
        (&["remote", "add", "fork", &far], "origin", "main"),
        (&["config", "remote.pushDefault", "fork"], "fork", "main"),
        (&["config", "branch.main.pushRemote", "origin"], "origin", "main"),
        (&["switch", "-qc", "other"], "fork", "other"),
        (&["remote", "rename", "fork", "mine"], "mine", "other"),
        (&["remote", "remove", "mine"], "origin", "other"),
    ] {
        w.git(line);
        let look = w.look(Span::Folder);
        let out = look.out.as_ref().unwrap();
        assert_eq!((&*out.remote, look.branch.as_deref()), (remote, Some(branch)), "{line:?}");
        let same = (&look.out, &look.branch) == (&last.out, &last.branch);
        assert_eq!(look.id == last.id, same, "{line:?}");
        assert_eq!(w.look(Span::Folder).id, look.id, "{line:?}, looked at twice");
        last = look;
    }
    // Something in the settings that no look tells of.
    w.git(&["config", "gc.auto", "0"]);
    assert_eq!(w.look(Span::Folder).id, last.id);
}

/// The same for what a look says of commits.
#[test]
fn a_name_that_was_just_set_and_a_merge_that_just_began_show_at_the_next_look() {
    let w = World::new();
    w.git(&["config", "user.useConfigOnly", "true"]);
    w.git(&["config", "--unset", "user.name"]);
    w.git(&["config", "--unset", "user.email"]);
    w.write("a.txt", "one\n");
    assert_eq!(w.look(Span::Folder).commit.needs, Needs::Name);
    w.git(&["config", "user.name", "Kim"]);
    w.git(&["config", "user.email", "kim@example.com"]);
    assert_eq!(w.look(Span::Folder).commit.needs, Needs::Nothing);
    w.git(&["branch", "other", w.git(&["commit-tree", "-p", "HEAD", "-m", "Beside", "HEAD^{tree}"]).trim()]);
    w.git(&["merge", "-q", "--no-ff", "--no-commit", "-s", "ours", "other"]);
    let look = w.look(Span::Folder);
    assert!(look.notes.iter().any(|it| it.contains("merge")) && look.commit.no.is_some(), "{look:#?}");
    fs::remove_file(w.root.join(".git/MERGE_HEAD")).unwrap();
    assert_eq!(w.look(Span::Folder).notes, Vec::<String>::new());
}

/// What there is to send is only looked up. Whoever made the folder can name a program that says who signed a commit, or one
/// that brings a piece that is missing, and git starts both by itself.
#[cfg(unix)]
#[test]
fn to_see_what_goes_out_starts_no_program_that_the_folder_names() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let w = World::new();
    far(&w);
    let (ran, program) = (w.room.path().join("ran"), w.room.path().join("named.sh"));
    fs::write(&program, format!("#!/bin/sh\necho >'{}'\nexit 1\n", ran.display())).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let named = &*program.to_string_lossy();
    // Git itself does start it, so this is such a folder.
    let starts = |args: &[&str]| {
        let _ = Command::new("git").current_dir(&w.root).args(args).output().unwrap();
        fs::remove_file(&ran).is_ok()
    };
    let (first, tree) = (w.git(&["rev-parse", "HEAD"]), w.git(&["rev-parse", "HEAD^{tree}"]));
    let who = "Kim <kim@example.com> 1700000000 +0000";
    let signed = format!(
        "tree {}\nparent {}\nauthor {who}\ncommitter {who}\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n iQ\n -----END PGP \
         SIGNATURE-----\n\nTwo\n",
        tree.trim(),
        first.trim()
    );
    let file = w.room.path().join("commit");
    fs::write(&file, signed).unwrap();
    let second = w.git(&["hash-object", "-t", "commit", "-w", &file.to_string_lossy()]);
    w.git(&["update-ref", "refs/heads/main", second.trim()]);
    w.git(&["config", "log.showSignature", "true"]);
    w.git(&["config", "gpg.program", named]);
    assert!(starts(&["log", "--format=%s"]), "the program is one that git starts");
    assert_eq!(w.look(Span::Folder).out.unwrap().commits, ["Two"]);
    assert!(!ran.exists(), "nobody said yes to the one that says who signed it");

    w.git(&["config", "log.showSignature", "false"]);
    let settings = [
        ("core.repositoryformatversion", "1"),
        ("extensions.partialClone", "origin"),
        ("remote.origin.promisor", "true"),
        ("remote.origin.uploadpack", named),
        ("protocol.file.allow", "always"),
    ];
    settings.iter().for_each(|(name, is)| _ = w.git(&["config", name, is]));
    // The files of a commit: a commit itself that is missing is brought by no git since 2.40.
    let (folder, name) = tree.trim().split_at(2);
    fs::remove_file(w.root.join(".git/objects").join(folder).join(name)).unwrap();
    assert!(starts(&["diff", "HEAD"]), "the program is one that git starts");
    let _ = w.book.look(w.thing, Span::Folder, "");
    assert!(!ran.exists(), "nobody said yes to the one that brings what is missing");
}

#[test]
fn nothing_goes_out_that_was_not_seen_or_without_a_sign_in() {
    let w = World::new();
    let far = far(&w);
    w.git(&["checkout", "-q", "-b", "pay"]);
    w.write("a.txt", "one\n");
    keep_all_and_commit(&w, "One");
    let seen = w.look(Span::Folder).out.unwrap();
    assert_eq!(seen.to, "pay");
    w.write("a.txt", "two\n");
    keep_all_and_commit(&w, "Two");
    assert_eq!(send(&w, &seen).unwrap_err().code, NoCode::Late);
    fs::write(w.room.path().join("gh.does"), "out").unwrap();
    let out = w.look(Span::Folder).out.unwrap();
    assert!(send(&w, &out).unwrap_err().words.contains("isn't signed in"));
    assert_eq!(run(&far, &["branch", "--format=%(refname:short)"]), "main\n", "nothing was sent");
    // There is one already: it has the new commits now, and this is its place.
    fs::write(w.room.path().join("gh.does"), "twice").unwrap();
    send(&w, &out).unwrap();
    assert_eq!(run(&far, &["rev-parse", "pay"]), w.git(&["rev-parse", "HEAD"]));
    assert!(w.look(Span::Folder).out.unwrap().url.is_some());
}

#[test]
fn what_was_sent_is_not_offered_again_and_a_later_commit_goes_to_the_same_place() {
    let w = World::new();
    let far = far(&w);
    w.git(&["checkout", "-q", "-b", "pay"]);
    let commit = |name: &str| {
        w.write("a.txt", format!("{name}\n"));
        keep_all_and_commit(&w, name);
        w.look(Span::Folder).out.unwrap()
    };
    let first = commit("One");
    // The person sent it by hand. There is no pull request yet, so one can still be opened.
    w.git(&["push", "-q", "origin", "pay"]);
    let out = w.look(Span::Folder).out.unwrap();
    assert_eq!((out.no, out.url, out.commits.len()), (None, None, 0));
    send(&w, &first).unwrap();
    let out = w.look(Span::Folder).out.unwrap();
    assert_eq!((out.url.is_some(), out.commits), (true, vec![]));
    let out = commit("Two");
    assert_eq!((out.url.is_some(), out.commits.clone()), (true, vec!["Two".to_owned()]));
    fs::write(w.room.path().join("gh.does"), "twice").unwrap();
    send(&w, &out).unwrap();
    assert_eq!(run(&far, &["rev-parse", "pay"]), w.git(&["rev-parse", "HEAD"]));
    assert_eq!(w.look(Span::Folder).out.unwrap().commits.len(), 0);
}

/// A push alone: the branch goes to its own name there, whether or not anybody opens a pull request.
#[test]
fn a_push_sends_the_branch_and_opens_nothing() {
    let w = World::new();
    let far = far(&w);
    w.git(&["checkout", "-q", "-b", "pay"]);
    let push = |w: &World| w.look(Span::Folder).out.unwrap().push;
    assert_eq!(push(&w), Some(vec![]), "there is a place, and nothing to send yet");
    w.write("a.txt", "one\n");
    keep_all_and_commit(&w, "One");
    w.write("a.txt", "two\n");
    keep_all_and_commit(&w, "Two");
    let seen = w.look(Span::Folder).out.unwrap();
    assert_eq!(seen.push, Some(vec!["Two".into(), "One".into()]));
    // Only what was seen.
    w.write("a.txt", "three\n");
    keep_all_and_commit(&w, "Three");
    assert_eq!(w.book.push(&seen.head).unwrap_err().code, NoCode::Late);
    assert_eq!(run(&far, &["branch", "--format=%(refname:short)"]), "main\n", "nothing was sent");
    w.book.push(&w.look(Span::Folder).out.unwrap().head).unwrap();
    assert_eq!(run(&far, &["rev-parse", "pay"]), w.git(&["rev-parse", "HEAD"]));
    assert_eq!(log(&w), "", "gh was not asked for anything");
    assert_eq!(push(&w), Some(vec![]));
    // The next pull here knows where it is from.
    assert_eq!(w.git(&["rev-parse", "--abbrev-ref", "pay@{upstream}"]), "origin/pay\n");
    // A pull request can still be opened.
    let out = w.look(Span::Folder).out.unwrap();
    assert_eq!((out.no, out.url), (None, None));
    // What came in from the others is on their branch, and not yet on this one there.
    let other = w.room.path().join("other");
    run(w.room.path(), &["clone", "-q", &far.to_string_lossy(), "other"]);
    let sam = ["-c", "user.name=Sam", "-c", "user.email=sam@example.com"];
    run(&other, &["merge", "-q", "--ff-only", "origin/pay"]);
    run(&other, &[&sam[..], &["commit", "-q", "--allow-empty", "-m", "By somebody else"]].concat());
    run(&other, &["push", "-q", "origin", "main"]);
    w.git(&["pull", "-q", "--ff-only", "origin", "main"]);
    assert_eq!(push(&w), Some(vec!["By somebody else".into()]));
    // Without another place there is nothing to push to, and it says so.
    w.git(&["remote", "remove", "origin"]);
    assert_eq!(push(&w), None);
    assert!(w.book.push(&seen.head).unwrap_err().words.contains("no remote. Add one first"));
}

/// An empty repository somewhere gets its first branch by a push, before anybody knows what others start from.
#[test]
fn the_first_push_of_all_goes_to_an_empty_place() {
    let w = World::new();
    run(w.room.path(), &["init", "-q", "--bare", "far.git"]);
    let far = w.room.path().join("far.git");
    w.git(&["remote", "add", "origin", &far.to_string_lossy()]);
    let out = w.look(Span::Folder).out.unwrap();
    assert_eq!((out.into.as_str(), out.push.map(|it| it.len())), ("", Some(1)));
    w.book.push(&out.head).unwrap();
    assert_eq!(run(&far, &["rev-parse", "main"]), w.git(&["rev-parse", "HEAD"]));
}

#[test]
fn a_new_branch_takes_everything_along_and_never_takes_the_place_of_one() {
    let w = World::new();
    w.write("a.txt", "one\n");
    w.book.keep(w.thing, Span::Folder, &all(&w.file(Span::Folder, "a.txt")), true).unwrap();
    w.book.branch("pay-once").unwrap();
    let look = w.look(Span::Folder);
    assert_eq!((look.branch.as_deref(), look.kept), (Some("pay-once"), 1));
    assert_eq!(fs::read_to_string(w.root.join("a.txt")).unwrap(), "one\n");
    assert!(w.book.branch("main").unwrap_err().words.contains("A branch named main already exists"));
    for wrong in ["", " ", "a b", "-f", "a..b", "--detach"] {
        assert_eq!(w.book.branch(wrong).unwrap_err().code, NoCode::Invalid, "{wrong}");
    }
    assert_eq!(w.git(&["branch", "--show-current"]), "pay-once\n");
}

#[test]
fn another_branch_is_chosen_and_nothing_is_lost_that_would_stand_in_its_way() {
    let w = World::new();
    w.write("a.txt", "one\n");
    w.git(&["add", "a.txt"]);
    w.git(&["commit", "-qm", "one"]);
    w.git(&["switch", "-qc", "pay"]);
    w.write("a.txt", "two\n");
    w.git(&["commit", "-qam", "two"]);
    let mut names = w.book.names().unwrap();
    names.sort();
    assert_eq!(names, ["main", "pay"]);
    w.write("new.txt", "not committed\n");
    w.book.switch("main").unwrap();
    assert_eq!(
        (w.git(&["branch", "--show-current"]).trim(), fs::read_to_string(w.root.join("new.txt")).unwrap().trim()),
        ("main", "not committed")
    );
    w.write("a.txt", "mine\n");
    let no = w.book.switch("pay").unwrap_err();
    assert!(no.words.contains("a.txt"), "{no:?}");
    assert_eq!(
        (w.git(&["branch", "--show-current"]).trim(), &*fs::read_to_string(w.root.join("a.txt")).unwrap()),
        ("main", "mine\n")
    );
    for wrong in ["", "gone", "--detach", "-f"] {
        assert_eq!(w.book.switch(wrong).unwrap_err().code, NoCode::Missing, "{wrong}");
    }
}

#[test]
fn commits_of_others_there_are_never_pushed_over() {
    let w = World::new();
    let far = far(&w);
    w.git(&["checkout", "-q", "-b", "pay"]);
    let other = w.room.path().join("other");
    run(w.room.path(), &["clone", "-q", &far.to_string_lossy(), "other"]);
    for (name, value) in [("user.name", "Sam"), ("user.email", "sam@example.com")] {
        run(&other, &["config", name, value]);
    }
    run(&other, &["checkout", "-q", "-b", "pay"]);
    run(&other, &["commit", "-q", "--allow-empty", "-m", "By somebody else"]);
    run(&other, &["push", "-q", "origin", "pay"]);
    let theirs = run(&far, &["rev-parse", "pay"]);
    w.write("a.txt", "one\n");
    keep_all_and_commit(&w, "One");
    let out = w.look(Span::Folder).out.unwrap();
    for no in [w.book.push(&out.head).unwrap_err(), send(&w, &out).unwrap_err()] {
        assert!(no.words.contains("has commits on pay that you don't have"), "{}", no.words);
    }
    assert_eq!(run(&far, &["rev-parse", "pay"]), theirs);
}

#[cfg(unix)]
#[test]
fn the_persons_hooks_count_and_a_no_of_theirs_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let w = World::new();
    let hook = w.root.join(".git/hooks/pre-commit");
    fs::write(&hook, "#!/bin/sh\necho 'The tests are red.' >&2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    w.write("a.txt", "one\n");
    w.book.keep(w.thing, Span::Folder, &all(&w.file(Span::Folder, "a.txt")), true).unwrap();
    let (head, index) = (w.git(&["rev-parse", "HEAD"]), w.git(&["ls-files", "-s"]));
    let no = w.book.commit(w.thing, Span::Folder, "One", 1).unwrap_err();
    assert!(no.words.contains("The tests are red."), "{}", no.words);
    assert_eq!((w.git(&["rev-parse", "HEAD"]), w.git(&["ls-files", "-s"])), (head, index));
    assert_eq!(w.look(Span::Folder).kept, 1, "what was kept waits");
    fs::write(&hook, "#!/bin/sh\ngit diff --cached --name-only > ../hook.saw\n").unwrap();
    w.write("mine.txt", "not kept\n");
    w.book.commit(w.thing, Span::Folder, "One", 1).unwrap();
    assert_eq!(fs::read_to_string(w.room.path().join("hook.saw")).unwrap(), "a.txt\n", "it sees what is committed");
}

/// The repository asks for signatures and the program for them fails: then there is no commit, not one without.
#[test]
fn a_repository_that_signs_gets_no_commit_without_a_signature() {
    let w = World::with(&[("gpg.program", "no-such-program"), ("commit.gpgsign", "false")]);
    w.git(&["config", "commit.gpgsign", "true"]);
    w.write("a.txt", "one\n");
    w.book.keep(w.thing, Span::Folder, &all(&w.file(Span::Folder, "a.txt")), true).unwrap();
    let head = w.git(&["rev-parse", "HEAD"]);
    assert_eq!(w.book.commit(w.thing, Span::Folder, "One", 1).unwrap_err().code, NoCode::Failed);
    assert_eq!(w.git(&["rev-parse", "HEAD"]), head);
}

#[test]
fn a_branch_is_read_from_where_it_left() {
    let w = World::new();
    w.git(&["checkout", "-q", "-b", "pay"]);
    w.write("b.txt", "committed here\n");
    keep_all_and_commit(&w, "B");
    w.git(&["checkout", "-q", "main"]);
    w.write("c.txt", "on main since\n");
    keep_all_and_commit(&w, "C");
    w.git(&["checkout", "-q", "pay"]);
    w.write("d.txt", "not committed\n");
    let look = w.look(Span::Branch);
    let files: Vec<_> = look.files.iter().map(|f| (f.path.as_str(), f.committed)).collect();
    assert_eq!(files, [("b.txt", true), ("d.txt", false)]);
}

#[test]
fn more_of_a_part_can_be_kept_after_some_of_it_was_committed() {
    let w = World::new();
    w.job(w.thing, &[("new.txt", "one\ntwo\nthree\n", "Because.")]);
    let file = w.file(Span::Last, "new.txt");
    w.book.keep(w.thing, Span::Last, &some(&file, 0, 0, 1), true).unwrap();
    w.book.commit(w.thing, Span::Last, "One", 1).unwrap();
    assert_eq!(w.git(&["show", "HEAD:new.txt"]), "one\n");
    assert_eq!(w.look(Span::Last).kept, 0, "nothing waits");
    w.book.keep(w.thing, Span::Last, &some(&file, 0, 1, 2), true).unwrap();
    w.book.commit(w.thing, Span::Last, "Two", 1).unwrap();
    assert_eq!(w.git(&["show", "HEAD:new.txt"]), "one\ntwo\n");
    w.book.keep(w.thing, Span::Last, &all(&file), true).unwrap();
    assert_eq!(w.look(Span::Last).kept, 1);
    w.book.commit(w.thing, Span::Last, "All", 1).unwrap();
    assert_eq!(w.git(&["show", "HEAD:new.txt"]), "one\ntwo\nthree\n");
    let look = w.look(Span::Last);
    assert_eq!((look.kept, look.committed, look.files[0].parts[0].kept), (0, 1, Kept::Committed));
    assert_eq!(w.git(&["status", "--porcelain"]), "");
}

#[test]
fn what_the_person_put_in_their_index_stays_there_when_another_part_of_the_file_is_committed() {
    let w = World::new();
    let all = String::from_utf8(w.read("a.txt")).unwrap();
    let chosen = all.replace("\n2\n", "\nMINE\n");
    w.write("a.txt", &chosen);
    w.git(&["add", "a.txt"]);
    let now = chosen.replace("\n19\n", "\nnineteen\n");
    w.write("a.txt", &now);
    w.book.keep(w.thing, Span::Folder, &part(&w.file(Span::Folder, "a.txt"), 1), true).unwrap();
    w.book.commit(w.thing, Span::Folder, "Nineteen", 1).unwrap();
    assert_eq!(w.git(&["show", "HEAD:a.txt"]), all.replace("\n19\n", "\nnineteen\n"));
    assert_eq!(w.git(&["show", ":a.txt"]), now, "what they chose, and what was committed");
    assert_eq!(w.git(&["status", "--porcelain"]), "M  a.txt\n");
}
