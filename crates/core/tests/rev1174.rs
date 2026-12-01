//! Review of PR 1174 (issue 1169): hostile cases for `sequence_core::runfolder`, written before reading the builder's
//! tests. Copied to crates/core/tests/rev1174.rs to run. Only temp dirs; `check` is driven by a throwaway HOME.
use sequence_core::runfolder::{check, refused_in};
use std::path::{Path, PathBuf};

struct Lay {
    _root: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
    data: PathBuf,
    store: PathBuf,
    project: PathBuf,
    work: PathBuf,
}

fn lay() -> Lay {
    let t = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(t.path()).unwrap();
    let home = root.join("home");
    let data = home.join(".sequence");
    // The store lives in the platform's app-data folder, the one runfolder::check protects: Windows APPDATA,
    // macOS Library/Application Support, other unix XDG data (the test clears XDG_DATA_HOME, so ~/.local/share).
    let app_data = if cfg!(windows) {
        home.join("AppData/Roaming")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        home.join(".local/share")
    };
    let store = app_data.join("app.sequence.next");
    let project = home.join("code/app");
    let work = data.join("worktrees/app-1a2b/7");
    for d in [&data, &store, &project, &work] {
        std::fs::create_dir_all(d).unwrap();
    }
    Lay {
        _root: t,
        root,
        home,
        data,
        store,
        project,
        work,
    }
}

fn refused(l: &Lay, p: &Path) -> bool {
    refused_in(p, &l.data, &[l.data.clone(), l.store.clone()])
}

/// `..`, a trailing slash and the empty path all resolve to what the kernel would chdir into.
#[test]
fn dotdot_trailing_slash_and_empty() {
    let l = lay();
    assert!(
        refused(&l, &l.project.join("../../.sequence")),
        "existing .. to data"
    );
    assert!(refused(&l, &l.project.join("../..")), "existing .. to home");
    assert!(
        refused(&l, &l.work.join("../../../agent")),
        "worktrees/../ leaves the exemption"
    );
    assert!(
        refused(&l, &l.work.join("../../..")),
        "worktrees/../.. is data"
    );
    let slash = PathBuf::from(format!("{}/", l.data.display()));
    assert!(refused(&l, &slash), "trailing slash");
    assert!(refused(&l, Path::new("")), "empty path");
    assert!(!refused(&l, &l.project), "the project runs");
    assert!(!refused(&l, &l.work), "the worktree runs");
}

/// `..` after a component that does not exist is kept literally: is it accepted, and can anything chdir into it?
#[test]
fn dotdot_after_a_missing_component() {
    let l = lay();
    let sneaky = l.home.join("code/missing/../../.sequence");
    let into_wt = l.data.join("worktrees/missing/../../");
    let r1 = refused(&l, &sneaky);
    let r2 = refused(&l, &into_wt);
    // Whatever the check says, the spawn must not land in data: chdir needs every component to exist.
    let cd = |p: &Path| {
        let mut c = std::process::Command::new("/bin/pwd");
        sequence_core::process::hide_console(&mut c);
        c.current_dir(p).output().is_ok()
    };
    eprintln!(
        "sneaky refused={r1} cd={} | worktrees/missing/../.. refused={r2} cd={}",
        cd(&sneaky),
        cd(&into_wt)
    );
    assert!(
        !cd(&sneaky) && !cd(&into_wt),
        "a missing component cannot be entered"
    );
}

/// Case differences on a case-insensitive volume (the temp volume on a default macOS install).
#[cfg(target_os = "macos")]
#[test]
fn case_differences_are_the_same_folder() {
    let l = lay();
    let upper = l.home.join(".SEQUENCE");
    if !upper.exists() {
        eprintln!("case-sensitive volume: skipped");
        return;
    }
    assert!(refused(&l, &upper), ".SEQUENCE");
    assert!(refused(&l, &upper.join("not-yet")), ".SEQUENCE/not-yet");
    assert!(refused(&l, &l.root.join("HOME")), "HOME (a parent)");
    assert!(
        refused(
            &l,
            &l.home.join("library/application support/APP.SEQUENCE.NEXT")
        ),
        "store in other case"
    );
    // The data folder named with odd case (SEQUENCE_DATA typed so): the real folder is still refused.
    let odd = refused_in(
        &l.data,
        &l.home.join(".Sequence"),
        &[l.home.join(".Sequence")],
    );
    assert!(odd, "data named in another case");
}

/// Links: a project that is a link to data, home or the store; a worktree that links back to data; a data folder that
/// is itself a link (the parent of its real target is refused, its worktrees still run).
#[cfg(unix)]
#[test]
fn links_in_every_position() {
    use std::os::unix::fs::symlink;
    let l = lay();
    for (name, to) in [
        ("p-data", &l.data),
        ("p-home", &l.home),
        ("p-store", &l.store),
    ] {
        let link = l.home.join("code").join(name);
        symlink(to, &link).unwrap();
        assert!(refused(&l, &link), "{name}");
        // Inside data or the store is refused; a new folder beside .sequence in home is a plain project.
        assert_eq!(
            refused(&l, &link.join("sub-not-yet")),
            name != "p-home",
            "{name}/sub-not-yet"
        );
    }
    let back = l.data.join("worktrees/evil");
    symlink(&l.data, &back).unwrap();
    assert!(refused(&l, &back), "a worktree that is a link to data");
    let inner = l.work.join("up");
    symlink(&l.data, &inner).unwrap();
    assert!(refused(&l, &inner), "a link inside a worktree back to data");
    // The data folder itself a link to another volume.
    let real = l.root.join("vol/seq");
    std::fs::create_dir_all(real.join("worktrees/k/1")).unwrap();
    let linked = l.root.join("home2/.sequence");
    std::fs::create_dir_all(linked.parent().unwrap()).unwrap();
    symlink(&real, &linked).unwrap();
    let prot = [linked.clone()];
    assert!(refused_in(&real, &linked, &prot), "the link's target");
    assert!(
        refused_in(&l.root.join("vol"), &linked, &prot),
        "the target's parent"
    );
    assert!(
        !refused_in(&real.join("worktrees/k/1"), &linked, &prot),
        "its worktrees run"
    );
    assert!(
        !refused_in(&linked.join("worktrees/k/1"), &linked, &prot),
        "its worktrees by the link run"
    );
}

/// No fd is pinned between the check and the spawn: a link swapped after the check sends the child into data.
#[cfg(unix)]
#[test]
fn a_link_swapped_after_the_check_is_entered() {
    use std::os::unix::fs::symlink;
    let l = lay();
    let link = l.home.join("code/swap");
    symlink(&l.project, &link).unwrap();
    assert!(
        !refused(&l, &link),
        "checked while it points at the project"
    );
    std::fs::remove_file(&link).unwrap();
    symlink(&l.data, &link).unwrap();
    let mut c = std::process::Command::new("/bin/pwd");
    sequence_core::process::hide_console(&mut c);
    let out = c.arg("-P").current_dir(&link).output().unwrap();
    let cwd = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    eprintln!("child cwd after swap: {}", cwd.display());
    assert_eq!(
        std::fs::canonicalize(&cwd).unwrap(),
        l.data,
        "the child runs in data (TOCTOU, documented)"
    );
}

/// `check` on this process's environment: HOME, SEQUENCE_DATA (empty counts as unset), SEQUENCE_DEBUG_PROFILE. The one
/// test here that changes the environment.
#[test]
fn check_reads_the_same_folders_the_app_uses() {
    let l = lay();
    std::env::set_var("HOME", &l.home);
    #[cfg(windows)]
    {
        std::env::set_var("USERPROFILE", &l.home);
        std::env::set_var("APPDATA", l.home.join("AppData/Roaming"));
    }
    std::env::remove_var("SEQUENCE_DATA");
    std::env::remove_var("SEQUENCE_DEBUG_PROFILE");
    std::env::remove_var("XDG_DATA_HOME");
    assert!(check(&l.home).is_err(), "home");
    assert!(check(&l.root).is_err(), "home's parent");
    assert!(check(Path::new("/")).is_err(), "/");
    assert!(check(&l.data).is_err(), "data");
    assert!(check(&l.data.join("s")).is_err(), "socket folder");
    assert!(check(&l.store).is_err(), "store");
    assert!(
        check(l.store.parent().unwrap()).is_err(),
        "the app-data folder that holds the store"
    );
    if cfg!(target_os = "macos") {
        assert!(check(&l.home.join("Library")).is_err(), "Library");
    }
    assert!(check(&l.project).is_ok(), "project");
    assert!(check(&l.work).is_ok(), "worktree");
    let sib = l.home.join(".sequence-work");
    std::fs::create_dir_all(&sib).unwrap();
    assert!(check(&sib).is_ok(), ".sequence-work");
    let docs = l.home.join("Documents/Sequence Nova");
    std::fs::create_dir_all(&docs).unwrap();
    assert!(check(&docs).is_ok(), "the app's default folder");
    std::env::set_var("SEQUENCE_DATA", "");
    assert!(check(&l.data).is_err(), "empty SEQUENCE_DATA is unset");
    let other = l.root.join("elsewhere");
    std::fs::create_dir_all(other.join("worktrees/k/2")).unwrap();
    std::env::set_var("SEQUENCE_DATA", &other);
    assert!(check(&other).is_err(), "SEQUENCE_DATA");
    assert!(check(&other.join("x")).is_err(), "inside SEQUENCE_DATA");
    assert!(check(&other.join("worktrees/k/2")).is_ok(), "its worktrees");
    let prof = l.root.join("prof");
    std::fs::create_dir_all(prof.join("app")).unwrap();
    std::env::set_var("SEQUENCE_DEBUG_PROFILE", &prof);
    assert!(check(&prof.join("app")).is_err(), "debug store");
    assert!(check(&prof).is_err(), "debug profile (a parent)");
    std::env::remove_var("SEQUENCE_DEBUG_PROFILE");
    std::env::remove_var("SEQUENCE_DATA");
    std::env::remove_var("HOME");
    #[cfg(windows)]
    std::env::remove_var("USERPROFILE");
    assert!(check(&l.project).is_err(), "no HOME fails closed");
}
