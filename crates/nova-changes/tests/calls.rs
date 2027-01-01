//! How often git is started for one turn. On Windows each start costs a person up to a tenth of a second.
#![allow(clippy::unwrap_used)]

#[path = "../examples/starts.rs"]
#[allow(dead_code)]
mod starts;
mod world;

use nova_changes::{Shelf, Tools, find};
use nova_model::{RunId, ThingId, changes::*};
use std::{collections::BTreeSet, fs, path::Path, sync::Mutex};
use world::*;

/// What git writes of itself it writes for the whole test program.
static ALONE: Mutex<()> = Mutex::new(());

/// How many times git starts in this.
fn count(calls: &Path, f: &mut dyn FnMut()) -> usize {
    let all = || fs::read_dir(calls).unwrap().count();
    let before = all();
    // Git itself writes a file for each of its processes.
    // Safety: `ALONE` keeps other tests out of the settings of this program.
    unsafe { std::env::set_var("GIT_TRACE2_EVENT", calls) };
    f();
    unsafe { std::env::remove_var("GIT_TRACE2_EVENT") };
    all() - before
}

#[test]
fn a_turn_in_which_nothing_changed_asks_git_once_before_and_once_after() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let (w, plain) = (World::new(), World::plain());
    let calls = tempfile::tempdir().unwrap();
    let count = |f: &mut dyn FnMut()| count(calls.path(), f);
    for root in [&w.root, &plain.root] {
        let shelf = Shelf::new(w.room.path().join("another"), || Some(Tools { git: find("git").unwrap(), gh: None }));
        let mut book = None;
        let opened = count(&mut || book = Some(shelf.book(root).unwrap()));
        let book = book.unwrap();
        let thing = ThingId::new();
        let turn = || {
            let run = RunId::new();
            [count(&mut || book.begins(thing, run).unwrap()), count(&mut || drop(book.ends(run).unwrap()))]
        };
        let (first, second) = (turn(), turn());
        assert_eq!((second, count(&mut || drop(shelf.book(root).unwrap()))), ([1, 1], 0), "{root:?}");
        // A folder that is no repository gets one of Nova's own, once. Nothing lies in it, and nobody asks git what that is.
        let asks = if *root == plain.root { 1 } else { 2 };
        assert!(opened <= 2 && first == [asks, 1], "to open it {opened}, the first turn {first:?}");
        // What is there already when a turn begins is still seen, also after a turn without any change.
        fs::write(root.join("mine.txt"), "half a thought\n").unwrap();
        let run = RunId::new();
        book.begins(thing, run).unwrap();
        fs::write(root.join("made.txt"), "by the agent\n").unwrap();
        book.step(run, None, Some(&root.join("made.txt")), "").unwrap();
        book.ends(run).unwrap();
        let look = book.look(thing, Span::Last, "").unwrap();
        assert_eq!(look.files.iter().map(|f| &*f.path).collect::<Vec<_>>(), ["made.txt"]);
    }
}

/// Nobody has to ask git whether a folder is in a repository when no folder above it has a `.git`. One that git would find is found.
#[test]
fn a_folder_in_no_repository_is_opened_without_a_question_to_git() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    world::alone();
    let (room, calls) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let at = |path: &str| {
        let it = room.path().join(path);
        fs::create_dir_all(&it).unwrap();
        it
    };
    let (plain, inside, bare) = (at("plain/deep"), at("shop/src/deep"), at("bare"));
    run(&at("shop"), &["init", "-q"]);
    run(&bare, &["init", "-q", "--bare"]);
    let opens = |folder: &Path| {
        let shelf = Shelf::new(room.path().join("nova"), || Some(Tools { git: find("git").unwrap(), gh: None }));
        let mut book = None;
        let asked = count(calls.path(), &mut || book = Some(shelf.book(folder)));
        let is_repo =
            |it: &nova_changes::Book| it.look(ThingId::new(), Span::Folder, "").unwrap().commit.needs != Needs::History;
        (asked, book.unwrap().map(|it| (it.root.clone(), is_repo(&it))).map_err(|it| it.words))
    };
    let real = |it: &Path| nova_model::files::real(it).unwrap();
    // The first time it gets a place of Nova's own.
    assert_eq!(opens(&plain), (1, Ok((real(&plain), false))));
    assert_eq!(opens(&plain), (0, Ok((real(&plain), false))));
    assert_eq!(opens(&inside).1, Ok((real(&at("shop")), true)));
    let no = opens(&bare).1;
    assert!(no.as_ref().is_err_and(|it| it.contains("work tree")), "{no:?}");
    #[cfg(unix)]
    {
        let link = room.path().join("link");
        std::os::unix::fs::symlink(&inside, &link).unwrap();
        assert_eq!(opens(&link).1, Ok((real(&at("shop")), true)));
    }
}

/// One git for each 64 new files was 80 of them for a `node_modules` of 5,000 that git does not ignore, in every turn.
#[test]
fn a_turn_asks_git_no_more_often_when_there_are_more_files() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let calls = tempfile::tempdir().unwrap();
    let count = |f: &mut dyn FnMut()| count(calls.path(), f);
    let turn = |w: &World| {
        let run = RunId::new();
        [count(&mut || w.book.begins(w.thing, run).unwrap()), count(&mut || drop(w.book.ends(run).unwrap()))]
    };
    let fill = |w: &World, folder: &str, many: usize| (0..many).for_each(|n| w.write(&format!("{folder}/{n}"), "x\n"));
    for w in [World::new(), World::plain()] {
        turn(&w);
        fill(&w, "node_modules/left", 200);
        assert_eq!(turn(&w), [1, 1], "what a tool left behind is asked about");
    }
    let first = [1, 64, 65, 400].map(|many| {
        let w = World::new();
        turn(&w);
        fill(&w, "new", many);
        turn(&w)
    });
    assert_eq!(first, [first[0]; 4], "for 1, 64, 65 and 400 new files");
}

/// On Windows it takes a millisecond to make a file, and git made one for each that lay in the folder. Nobody asks it what there is in
/// a folder in which nothing is.
#[test]
fn the_first_turn_in_a_folder_without_git_makes_few_files_and_asks_little() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    fn files(at: &Path) -> usize {
        let all = fs::read_dir(at).unwrap().map(|it| it.unwrap().path());
        all.map(|it| if it.is_dir() { files(&it) } else { 1 }).sum()
    }
    let calls = tempfile::tempdir().unwrap();
    for (ends, text) in [("false", "one\r\ntwo\r\n"), ("true", "one\ntwo\n")] {
        let first = [0, 1, 400].map(|many| {
            let w = World::plain();
            run(w.room.path(), &["config", "--global", "core.autocrlf", ends]);
            (0..many).for_each(|n| w.write(&format!("in/{n}.txt"), &format!("{n}\n{text}")));
            let asked = count(calls.path(), &mut || w.book.begins(w.thing, RunId::new()).unwrap());
            let made = || {
                let all = fs::read_dir(w.room.path().join("nova")).unwrap();
                all.map(|it| files(&it.unwrap().path().join("objects"))).sum::<usize>()
            };
            let first = made();
            // Another start of Nova looks at all of it anew, and finds it there.
            let next = Shelf::new(w.room.path().join("nova"), || Some(Tools { git: find("git").unwrap(), gh: None }));
            next.book(&w.root).unwrap().begins(w.thing, RunId::new()).unwrap();
            assert_eq!(made(), first, "{many} files once more");
            (asked, first)
        });
        assert_eq!(first[0], (1, 0), "nothing lies there");
        // One more says which git this is, once for all folders.
        assert!(first[2].0 <= first[1].0 + 1, "how often git was asked, with 1 file and with 400: {first:?}");
        assert!(first[2].1 <= 8, "files that were made, with `core.autocrlf={ends}`: {first:?}");
    }
}

/// Git presses what goes into a pack harder than a single file where nobody says otherwise, and the first message waits for that: 60 files
/// of one megabyte took half as long again.
#[test]
fn the_first_files_of_a_folder_are_pressed_no_harder_than_a_single_one() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let w = World::plain();
    (0..40).for_each(|n| w.write(&format!("{n}.txt"), format!("{n}\n")));
    w.book.begins(w.thing, RunId::new()).unwrap();
    let own = fs::read_dir(w.room.path().join("nova")).unwrap().next().unwrap().unwrap().path();
    let all = fs::read_dir(own.join("objects/pack")).unwrap().map(|it| it.unwrap().path());
    let pack = fs::read(all.into_iter().find(|it| it.extension().is_some_and(|it| it == "pack")).unwrap()).unwrap();
    // Behind the head of the pack stands how large the first file is. What was pressed says in its first two bytes how hard: 0 is the least.
    let at = 13 + pack[12..].iter().position(|it| it & 0x80 == 0).unwrap();
    assert_eq!((pack[at], pack[at + 1] >> 6), (0x78, 0));
}

/// Git's own template for a new repository has sixteen files in it, and a person's can have hooks and a list of what is left out. The
/// git folder that Nova makes for a folder without git is none of theirs, and it has to be there before the first turn.
#[test]
fn the_git_folder_that_nova_makes_has_nothing_of_a_template_in_it() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let w = World::plain();
    for (path, text) in [("info/exclude", "*.txt\n"), ("hooks/post-index-change", "#!/bin/sh\n")] {
        starts::write(&w.room.path().join("template"), path, text);
    }
    let template = w.room.path().join("template").display().to_string().replace('\\', "/");
    w.write("a.txt", "one\n");
    for own in ["", &template] {
        if !own.is_empty() {
            run(w.room.path(), &["config", "--global", "init.templateDir", own]);
        }
        let home = w.room.path().join(format!("another{}", own.len()));
        let shelf = Shelf::new(home.clone(), || Some(Tools { git: find("git").unwrap(), gh: None }));
        let book = shelf.book(&w.root).unwrap();
        book.begins(w.thing, RunId::new()).unwrap();
        let git = fs::read_dir(&home).unwrap().next().unwrap().unwrap().path().join("git");
        let all = fs::read_dir(git).unwrap().map(|it| it.unwrap().file_name().into_string().unwrap());
        assert_eq!(all.collect::<BTreeSet<_>>(), ["HEAD", "config", "objects", "refs"].map(str::to_owned).into());
        let look = book.look(w.thing, Span::Folder, "").unwrap();
        let files: Vec<_> = look.files.iter().map(|it| &*it.path).collect();
        assert_eq!(files, ["a.txt"], "a list of a template hides nothing");
    }
}

/// Each picture was one git, or two when it had been there before.
#[test]
fn a_look_asks_git_no_more_often_when_there_are_more_pictures() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let calls = tempfile::tempdir().unwrap();
    let picture = |size: usize| [&b"\x89PNG\0\0"[..], &vec![7; size]].concat();
    let look = |many: usize| {
        let w = World::new();
        w.write("changed.png", picture(10));
        w.write("gone.png", picture(20));
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "Second"]);
        w.write("changed.png", picture(30));
        fs::remove_file(w.root.join("gone.png")).unwrap();
        // Two of them are the same, byte for byte.
        w.write("again.png", picture(100));
        (0..many).for_each(|n| w.write(&format!("new/{n}.png"), picture(100 + n)));
        let mut look = None;
        let asked = count(calls.path(), &mut || look = Some(w.look(Span::Folder)));
        let size = |path: &str| look.as_ref().unwrap().files.iter().find(|it| it.path == path).unwrap().size;
        for (path, is) in [("changed.png", (16, 36)), ("gone.png", (26, 0)), ("again.png", (0, 106))] {
            assert_eq!(size(path), Some(is), "{path}");
        }
        (0..many).for_each(|n| assert_eq!(size(&format!("new/{n}.png")), Some((0, 106 + n as u64)), "{n}"));
        asked
    };
    assert_eq!(look(2), look(40), "for 2 and for 40 new pictures");
}

/// Git was asked for all branches with each look, and they are the same for hours. The files in which they stand say when one is another.
#[test]
fn a_look_asks_for_the_branches_only_when_one_of_them_is_another() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let calls = tempfile::tempdir().unwrap();
    let w = World::new();
    let look = || count(calls.path(), &mut || drop(w.look(Span::Folder)));
    let later = || {
        starts::settles(&w.root);
        look();
        [look(), look()]
    };
    assert_eq!(later(), [1, 1], "nothing is new");
    for line in [&["branch", "other"][..], &["pack-refs", "--all"], &["update-ref", "-d", "refs/heads/other"]] {
        w.git(line);
        assert_eq!(look(), 2, "{line:?}");
        assert_eq!(later(), [1, 1], "a while after {line:?}");
    }
    let (many, head) = (w.root.join(".git/refs/heads/many"), w.git(&["rev-parse", "HEAD"]));
    fs::create_dir(&many).unwrap();
    (0..120).for_each(|n| fs::write(many.join(n.to_string()), &head).unwrap());
    assert_eq!(later(), [2, 2], "so many files that git is as quick");
    fs::remove_dir_all(&many).unwrap();
    assert_eq!(later(), [1, 1], "a few again");
    fs::create_dir(w.root.join(".git/reftable")).unwrap();
    assert_eq!(later(), [2, 2], "where these files say nothing of the branches");
}

/// An agent that wrote 20 files had started git 46 times, and one look at what goes out 19 times. On Windows each start is about 50 ms,
/// and a scanner for viruses looks at each.
#[test]
fn a_turn_and_a_look_start_git_a_few_times_wherever_the_project_lies() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let calls = tempfile::tempdir().unwrap();
    let count = |f: &mut dyn FnMut()| count(calls.path(), f);
    let mut all = String::new();
    for which in starts::PLACES {
        let room = tempfile::tempdir().unwrap();
        let root = starts::place(room.path(), which);
        let shelf = Shelf::new(room.path().join("nova"), || Some(Tools { git: find("git").unwrap(), gh: None }));
        let book = shelf.book(&root).unwrap();
        book.look_ahead();
        let thing = ThingId::new();
        let turn = |says: bool, files: std::ops::Range<usize>, text: &str| {
            let run = RunId::new();
            count(&mut || {
                book.begins(thing, run).unwrap();
                for n in files.clone() {
                    let path = format!("src/{}/{n}.txt", n % 20);
                    starts::write(&root, &path, text);
                    if says {
                        book.step(run, None, Some(&root.join(path)), "").unwrap();
                    }
                }
                book.ends(run).unwrap();
            })
        };
        let look = |span: Span| count(&mut || drop(book.look(thing, span, "").unwrap()));
        turn(true, 1..2, "first");
        let mut is = |what: &str, most: usize, starts: usize| {
            if starts > most {
                all += &format!("{which}, {what}: {starts} and not {most}\n");
            }
        };
        is("nothing changes", 2, turn(true, 0..0, ""));
        is("1 file", 5, turn(true, 40..41, "one"));
        is("1 new file", 5, turn(true, 900..901, "new"));
        is("20 files", 5, turn(true, 60..80, "twenty"));
        is("20 files of a command", 5, turn(false, 100..120, "command"));
        is("the first look", 7, look(Span::Folder));
        is("another look", 1, look(Span::Folder));
        starts::write(&root, "src/2/2.txt", "once more");
        is("a look after a change", 5, look(Span::Folder));
        is("a look at the last turn", 5, look(Span::Last));
    }
    assert!(all.is_empty(), "\n{all}");
}

/// Each of its commits was asked about by itself, and all of it once more with each look.
#[test]
fn a_turn_that_went_to_another_branch_starts_git_no_more_often_with_more_commits() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let calls = tempfile::tempdir().unwrap();
    let looks = |commits: usize| {
        let w = World::new();
        w.git(&["checkout", "-q", "-b", "other"]);
        w.write("theirs.txt", "theirs\n");
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "Theirs"]);
        w.git(&["checkout", "-q", "main"]);
        let run = RunId::new();
        w.book.begins(w.thing, run).unwrap();
        for n in 0..commits {
            w.write(&format!("mine/{n}.txt"), "mine\n");
            w.git(&["add", "-A"]);
            w.git(&["commit", "-qm", "Mine"]);
        }
        w.git(&["checkout", "-q", "other"]);
        w.book.ends(run).unwrap();
        starts::settles(&w.root);
        let look = || {
            count(calls.path(), &mut || {
                let look = w.look(Span::Last);
                assert_eq!((look.count, look.came), (commits as u32, 1));
            })
        };
        [look(), look()]
    };
    let few = looks(2);
    assert_eq!(looks(12), few, "for 2 and for 12 commits");
    assert!(few[1] <= 2, "another look: {few:?}");
}

/// What Windows starts for what this program starts.
#[cfg(windows)]
mod programs {
    use std::{
        collections::BTreeSet,
        mem::size_of_val,
        ptr::{null, null_mut},
        sync::LazyLock,
    };
    use windows_sys::{
        Win32::{
            Foundation::{HWND, LPARAM},
            System::{
                JobObjects::{
                    AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
                    JobObjectBasicAccountingInformation, QueryInformationJobObject,
                },
                Threading::GetCurrentProcess,
            },
            UI::WindowsAndMessaging::{EnumWindows, IsWindowVisible},
        },
        core::BOOL,
    };

    /// How many there were until now, also those that are over, and with each the host of a console that it got for itself.
    pub fn all() -> usize {
        static JOB: LazyLock<usize> = LazyLock::new(|| {
            // SAFETY: plain calls, and the job is there for as long as this program.
            unsafe {
                let job = CreateJobObjectW(null(), null());
                assert!(!job.is_null() && AssignProcessToJobObject(job, GetCurrentProcess()) != 0);
                job as usize
            }
        });
        let mut is = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let long = size_of_val(&is) as u32;
        // SAFETY: as long as it says.
        let said = unsafe {
            QueryInformationJobObject(
                *JOB as _,
                JobObjectBasicAccountingInformation,
                (&raw mut is).cast(),
                long,
                null_mut(),
            )
        };
        assert!(said != 0);
        is.TotalProcesses as usize
    }

    /// All windows that somebody could see.
    pub fn windows() -> BTreeSet<usize> {
        unsafe extern "system" fn one(window: HWND, all: LPARAM) -> BOOL {
            // SAFETY: `all` is the set below, which waits for the end of this.
            unsafe {
                if IsWindowVisible(window) != 0 {
                    (*(all as *mut BTreeSet<usize>)).insert(window as usize);
                }
            }
            1
        }
        let mut all = BTreeSet::new();
        // SAFETY: it calls `one` for each of them before it is back.
        unsafe { EnumWindows(Some(one), (&raw mut all) as LPARAM) };
        all
    }
}

/// Git for Windows as a person has it, for a window that was started from the desktop: what lies in the path is a small program
/// that starts git itself. The shell in which GitHub runs these tests has git itself there, and says more.
#[cfg(windows)]
fn as_a_person_has_it() -> std::path::PathBuf {
    use std::env;
    let git = find("git").unwrap();
    let cmd =
        git.ancestors().map(|it| it.join("cmd")).find(|it| it.join("git.exe").is_file()).expect("Git for Windows");
    let windows = std::path::PathBuf::from(env::var_os("SystemRoot").unwrap());
    let path = env::join_paths([windows.join("System32"), windows, cmd.clone()]).unwrap();
    // Safety: `ALONE` keeps other tests out of the settings of this program.
    unsafe { env::set_var("PATH", path) };
    for it in ["HOME", "MSYSTEM", "EXEPATH", "PLINK_PROTOCOL", "TMPDIR", "TERM", "SHLVL"] {
        // Safety: as above.
        unsafe { env::remove_var(it) };
    }
    cmd.join("git.exe")
}

/// One git was three programs: the small one that Git for Windows has before it, git itself, and a console for both that nobody
/// sees. A scanner for viruses looks at each.
#[cfg(windows)]
#[test]
fn a_start_of_git_is_one_program_and_no_more() {
    use std::{os::windows::process::CommandExt, process::Command};
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    world::alone();
    let git = as_a_person_has_it();
    // A console counts, or this would prove nothing.
    let mut before = programs::all();
    for (flags, wanted) in [(0x0800_0000, 2), (0x0000_0008, 1)] {
        assert!(Command::new("cmd.exe").args(["/d", "/c", "exit 0"]).creation_flags(flags).status().unwrap().success());
        assert_eq!(programs::all() - before, wanted, "a shell with {flags:#x}");
        before = programs::all();
    }

    let (mut all, mut gits) = (String::new(), 0);
    for which in ["a repository", "no repository"] {
        let (room, calls) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (root, git) = (starts::place(room.path(), which), git.clone());
        let shelf = Shelf::new(room.path().join("nova"), move || Some(Tools { git: git.clone(), gh: None }));
        let mut is = |what: &str, f: &mut dyn FnMut()| {
            let before = programs::all();
            let started = count(calls.path(), f);
            let programs = programs::all() - before;
            gits += started;
            if programs != started {
                all += &format!("{which}, {what}: {programs} programs for {started} of git\n");
            }
        };
        let mut book = None;
        is("a project opens", &mut || book = Some(shelf.book(&root).unwrap()));
        let book = book.unwrap();
        let (thing, run) = (ThingId::new(), RunId::new());
        is("a turn begins", &mut || book.begins(thing, run).unwrap());
        starts::write(&root, "src/1/1.txt", "one");
        is("it ends", &mut || drop(book.ends(run).unwrap()));
        is("another one", &mut || {
            let run = RunId::new();
            book.begins(thing, run).unwrap();
            starts::write(&root, "src/3/3.txt", "three");
            book.ends(run).unwrap();
        });
        is("a look", &mut || drop(book.look(thing, Span::Folder, "").unwrap()));
        starts::write(&root, "src/2/2.txt", "two");
        is("a look after a change", &mut || drop(book.look(thing, Span::Folder, "").unwrap()));
        if which == "a repository" {
            is("its branches", &mut || drop(book.names().unwrap()));
        }
    }
    assert!(all.is_empty() && gits > 20, "{gits} of git\n{all}");
}

/// The small program before git says where the shell lies, and `git-lfs`, and all else of Git for Windows. Nova says it when it
/// starts git without that one: git itself does so only since some years, and not when a shell of its kind has started Nova.
#[cfg(windows)]
#[test]
fn what_git_starts_finds_the_same_as_behind_the_small_program() {
    use nova_changes::Program;
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    world::alone();
    let git = as_a_person_has_it();
    let room = tempfile::tempdir().unwrap();
    let root = starts::place(room.path(), "a repository");
    for shell in [None, Some("MINGW64"), Some("MSYS")] {
        // Safety: as in `as_a_person_has_it`.
        match shell {
            Some(it) => unsafe { std::env::set_var("MSYSTEM", it) },
            None => unsafe { std::env::remove_var("MSYSTEM") },
        }
        let finds = |git: &Program| {
            let said = git.run(&["-c", "alias.finds=!env", "finds"], b"").unwrap();
            let said = String::from_utf8(said).unwrap();
            ["PATH", "HOME", "MSYSTEM", "PLINK_PROTOCOL", "TMPDIR", "TERM"].map(|name| {
                let is = |it: &&str| it.split_once('=').is_some_and(|it| it.0 == name);
                said.lines().find(is).unwrap_or_default().to_owned()
            })
        };
        let looks = Program::new(git.clone(), &root);
        // What a person presses for goes through the small program.
        let (is, was) = (finds(&looks), finds(&looks.pressed()));
        assert!(was[0].contains("/usr/bin"), "{was:#?}");
        assert_eq!(is, was, "started from {shell:?}");
    }

    // A filter of theirs that lies only there does its work.
    let w = World::new();
    let ran = w.room.path().join("ran");
    let loud = format!("tr a-z A-Z | tee -a \"{}\"", ran.display().to_string().replace('\\', "/"));
    w.git(&["config", "--global", "filter.loud.clean", &loud]);
    w.git(&["config", "--global", "filter.loud.required", "true"]);
    w.write(".gitattributes", "*.loud filter=loud\n");
    w.write("a.loud", "one\n");
    w.look(Span::Folder);
    assert!(fs::read_to_string(&ran).is_ok_and(|it| it.starts_with("ONE\n")), "{:?}", fs::read_to_string(&ran));
}

/// Without a console git gives none to what it starts, and Windows would open one on the desktop for the next one in the row. The
/// shell makes one that nobody sees. A filter of one word is started without the shell.
#[cfg(windows)]
#[test]
fn a_filter_of_the_person_opens_no_window() {
    use std::{os::windows::process::CommandExt, process::Command, thread, time::Duration};
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    as_a_person_has_it();
    let opens = |f: &mut dyn FnMut(&dyn Fn() -> bool)| {
        let before = programs::windows();
        let new = || programs::windows().difference(&before).next().is_some();
        f(&new);
    };
    // One that gets a console for everybody to see is seen, or this would prove nothing.
    opens(&mut |new| {
        let mut ping =
            Command::new("ping.exe").args(["-n", "30", "127.0.0.1"]).creation_flags(0x0000_0010).spawn().unwrap();
        let seen = (0..1_000).any(|_| {
            thread::sleep(Duration::from_millis(10));
            new()
        });
        ping.kill().unwrap();
        ping.wait().unwrap();
        assert!(seen, "no window of a console is ever seen here");
        // The next part begins without it.
        while new() {
            thread::sleep(Duration::from_millis(10));
        }
    });
    for (w, folder) in [(World::new(), "a repository"), (World::plain(), "no repository")] {
        let ran = w.room.path().join("ran");
        let slow = format!(
            "ping -n 3 127.0.0.1 >/dev/null; echo over >>\"{}\"; cat",
            ran.display().to_string().replace('\\', "/")
        );
        // The second one does what stands in the file, line by line.
        let lines = format!("@ping -n 3 127.0.0.1 >nul\r\n@echo over >>\"{}\"\r\n", ran.display());
        for (name, filter, text) in [("slow", &*slow, "one\n"), ("word", "cmd", &*lines)] {
            run(w.room.path(), &["config", "--global", &format!("filter.{name}.clean"), filter]);
            w.write(".gitattributes", "*.slow filter=slow\n*.word filter=word\n");
            w.write(&format!("a.{name}"), text);
            opens(&mut |new| {
                thread::scope(|scope| {
                    let looks = scope.spawn(|| w.look(Span::Folder));
                    while !looks.is_finished() {
                        assert!(!new(), "a window opened while git looked at {folder}, for {filter}");
                        thread::sleep(Duration::from_millis(10));
                    }
                });
            });
            assert!(ran.exists(), "the filter never ran in {folder}: {filter}");
            fs::remove_file(&ran).unwrap();
        }
    }
}

/// What it takes until git has new files in its store, by how they get to the disk. By hand:
/// `Look: windows:engine:test(what_new_files_cost)` keeps it as `files.md`.
#[test]
#[ignore = "numbers, by hand"]
fn what_new_files_cost() {
    use std::{fmt::Write as _, io::Write as _, process::Command, process::Stdio, time::Instant};
    const WAYS: [(&str, &[&str]); 5] = [
        ("as git has it", &[]),
        ("no flush", &["-c", "core.fsync=none"]),
        ("each is flushed", &["-c", "core.fsync=all"]),
        ("one flush for all", &["-c", "core.fsync=all", "-c", "core.fsyncMethod=batch"]),
        ("one pack", &["-c", "core.bigFileThreshold=1", "-c", "pack.compression=1"]),
    ];
    world::alone();
    let (room, git) = (tempfile::tempdir().unwrap(), find("git").unwrap());
    let work = room.path().join("work");
    for n in 0..2_000 {
        starts::write(
            &work,
            &format!("{}/{n}.txt", n % 20),
            &format!("line {n} of what somebody wrote\r\n").repeat(40),
        );
    }
    let own = room.path().join("own");
    run(room.path(), &["init", "-q", "--bare", "own"]);
    let adds = |way: &[&str], ends: &str, many: usize, calls: Option<&Path>| {
        for it in fs::read_dir(own.join("objects")).unwrap().map(|it| it.unwrap().path()) {
            // Git writes them so that nobody changes them, and Windows then lets nobody take them away.
            fn free(at: &Path) {
                let mut may = fs::metadata(at).unwrap().permissions();
                #[expect(clippy::permissions_set_readonly_false, reason = "a file of this test")]
                may.set_readonly(false);
                fs::set_permissions(at, may).unwrap();
                if at.is_dir() {
                    fs::read_dir(at).unwrap().for_each(|it| free(&it.unwrap().path()));
                }
            }
            free(&it);
            fs::remove_dir_all(it).unwrap();
        }
        _ = fs::remove_file(own.join("index"));
        let all: String = (0..many).map(|n| format!("{}/{n}.txt\0", n % 20)).collect();
        let mut command = Command::new(&git);
        command.current_dir(&work).env("GIT_DIR", &own).env("GIT_WORK_TREE", &work).args(way);
        command.args(["-c", "core.looseCompression=1", "-c", &format!("core.autocrlf={ends}")]);
        command.args(["update-index", "-z", "--add", "--remove", "--replace", "--stdin"]).stdin(Stdio::piped());
        calls.map(|it| command.env("GIT_TRACE2_EVENT", it));
        let began = Instant::now();
        let mut it = command.spawn().unwrap();
        it.stdin.take().unwrap().write_all(all.as_bytes()).unwrap();
        assert!(it.wait().unwrap().success());
        began.elapsed().as_secs_f64() * 1e3
    };
    let mut out = format!("{} {}\n{}", std::env::consts::OS, std::env::consts::ARCH, run(room.path(), &["--version"]));
    writeln!(out, "\n| files | `core.autocrlf` | {} |", WAYS.map(|it| it.0).join(" | ")).unwrap();
    writeln!(out, "|---:|---|{}", "---:|".repeat(WAYS.len())).unwrap();
    for ends in ["false", "true"] {
        for (many, rounds) in [(1, 15), (5, 15), (20, 15), (40, 15), (300, 7), (2_000, 3)] {
            let mut took = WAYS.map(|_| vec![]);
            for round in 0..rounds {
                for n in 0..WAYS.len() {
                    let n = (n + round) % WAYS.len();
                    took[n].push(adds(WAYS[n].1, ends, many, None));
                }
            }
            let cells: Vec<String> = (0..WAYS.len())
                .map(|n| {
                    // How often it waited for the disk itself, and how many files it made.
                    let calls = room.path().join("calls");
                    _ = fs::remove_file(&calls);
                    adds(WAYS[n].1, ends, many, Some(&calls));
                    let said = fs::read_to_string(&calls).unwrap_or_default();
                    let flushes = said.lines().filter(|it| it.contains("hardware-flush")).filter_map(|it| {
                        let it: serde_json::Value = serde_json::from_str(it).ok()?;
                        // Another name for it since 2.40.
                        let n = it.get("count").or_else(|| it.get("value"))?;
                        n.as_u64().or_else(|| n.as_str()?.parse().ok())
                    });
                    fn files(at: &Path) -> usize {
                        let all = fs::read_dir(at).unwrap().map(|it| it.unwrap().path());
                        all.map(|it| if it.is_dir() { files(&it) } else { 1 }).sum()
                    }
                    let (flushes, files) = (flushes.sum::<u64>(), files(&own.join("objects")));
                    took[n].sort_by(f64::total_cmp);
                    format!("{:.0} ({flushes}, {files})", took[n][took[n].len() / 2])
                })
                .collect();
            writeln!(out, "| {many} | {ends} | {} |", cells.join(" | ")).unwrap();
        }
    }
    out += "\nMilliseconds, and in brackets how often it waited for the disk itself and how many files it made.\n";
    println!("{out}");
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        fs::create_dir_all(&folder).unwrap();
        fs::write(Path::new(&folder).join("files.md"), out).unwrap();
    }
}
