//! A changed file's Revert in the Changes tab (T3 Code's per-file revert, MIT, T3 Tools Inc.): the row asks once, and
//! only a yes puts that one path back as HEAD holds it, through git (`restore` for a tracked file, `clean` for a new
//! one), never a raw delete. The sample pane has no repository: its row just leaves the list.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use gpui::{App, Entity, Global, SharedString};
use nova_data::sequence_core::process::BoundedOutput;

use super::PaneState;

/// The question a row asks, and the toast after.
pub const ASK: &str = "Revert this file?";
pub const DONE: &str = "File reverted";

thread_local! {
    static STAGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 201ra: the sample's second changed file asks "Revert this file?" (the state is reviewable without a click).
pub fn stage(on: bool) {
    STAGED.with(|c| c.set(on));
}

/// The row a staged scene opens asking, on the sample.
pub fn staged_ask(sample: bool) -> Option<SharedString> {
    (sample && STAGED.with(|c| c.get())).then(|| super::data::changes(&super::DiskWorkspace::fixture()).get(1).map(|c| c.path.clone())).flatten()
}

/// How git runs: the real bounded `git` unless a test installs a fake.
pub type GitFn = Arc<dyn Fn(&Path, &[&str]) -> Result<BoundedOutput, String> + Send + Sync>;

#[derive(Clone)]
pub struct GitRunner(pub GitFn);
impl Global for GitRunner {}

fn runner(cx: &App) -> GitFn {
    cx.try_global::<GitRunner>().map(|g| g.0.clone()).unwrap_or_else(|| Arc::new(super::real::git))
}

/// Puts `path` (relative to `dir`) back as HEAD holds it: a tracked file is restored in the index and on disk; a file
/// git does not track is cleaned. A path that leaves `dir` is refused before git runs.
pub fn revert(git: &GitFn, dir: &Path, path: &str) -> Result<(), String> {
    let p = Path::new(path);
    if path.is_empty() || !p.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(format!("{path} is not a file in this folder"));
    }
    let tracked = git(dir, &["ls-files", "--error-unmatch", "--", path])?.success();
    let out = match tracked {
        true => git(dir, &["restore", "--source=HEAD", "--staged", "--worktree", "--", path])?,
        false => git(dir, &["clean", "-f", "-q", "--", path])?,
    };
    if out.success() {
        return Ok(());
    }
    let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(if e.is_empty() { format!("{path} could not be reverted") } else { e })
}

/// The folder a pane's reverts run in: the thread's own (its worktree, else its project).
fn folder(s: &PaneState) -> Option<PathBuf> {
    s.real.as_ref().and_then(|r| r.folder.clone()).or_else(|| s.revert_folder.clone())
}

/// The yes: reverts `path`, then reads the changes again.
pub fn confirm(st: &Entity<PaneState>, path: SharedString, cx: &mut App) {
    use nova_kit::overlays::{toast, Toast, ToastKind};
    let dir = st.update(cx, |s, cx| {
        s.revert_ask = None;
        cx.notify();
        folder(s)
    });
    let Some(dir) = dir else {
        // The sample: the row leaves the list, as the person's does after the read.
        st.update(cx, |s, cx| {
            s.reverted.insert(path.clone());
            cx.notify();
        });
        toast(Toast::new(ToastKind::Done, DONE), cx);
        return;
    };
    let git = runner(cx);
    let st = st.clone();
    let job = cx.background_executor().spawn(async move { revert(&git, &dir, &path) });
    cx.spawn(async move |cx| {
        let done = job.await;
        cx.update(|cx| {
            match done {
                Ok(()) => toast(Toast::new(ToastKind::Done, DONE), cx),
                Err(e) => toast(Toast::error(e), cx),
            }
            st.update(cx, |s, cx| super::real::refresh(s, cx));
            cx.refresh_windows();
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn ok(code: i32) -> BoundedOutput {
        BoundedOutput { code: Some(code), stdout: Vec::new(), stderr: Vec::new(), timed_out: false, truncated: false }
    }

    /// A fake git: answers `ls-files` with whether the path is tracked, records every call.
    fn fake(tracked: bool) -> (GitFn, Arc<Mutex<Vec<String>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let log = calls.clone();
        let git: GitFn = Arc::new(move |_, args| {
            log.lock().unwrap().push(args.join(" "));
            Ok(ok(if args[0] == "ls-files" && !tracked { 1 } else { 0 }))
        });
        (git, calls)
    }

    /// A tracked file is restored from HEAD, a new one is cleaned, and a path out of the folder never reaches git.
    #[test]
    fn revert_restores_a_tracked_file_cleans_a_new_one_and_refuses_a_path_out() {
        let (git, calls) = fake(true);
        revert(&git, Path::new("/w"), "src/a.rs").unwrap();
        assert_eq!(calls.lock().unwrap().last().unwrap(), "restore --source=HEAD --staged --worktree -- src/a.rs");
        let (git, calls) = fake(false);
        revert(&git, Path::new("/w"), "new.txt").unwrap();
        assert_eq!(calls.lock().unwrap().last().unwrap(), "clean -f -q -- new.txt");
        let (git, calls) = fake(true);
        for bad in ["../x", "/etc/passwd", "", "a/../../b"] {
            assert!(revert(&git, Path::new("/w"), bad).is_err(), "{bad:?} is refused");
        }
        assert!(calls.lock().unwrap().is_empty(), "nothing out of the folder reaches git");
    }

    /// Draws the sample Changes page and keeps its pane state.
    struct Host(Option<Entity<PaneState>>);

    impl gpui::Render for Host {
        fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            use gpui::{ParentElement, Styled};
            let route = super::super::scene_route("changes");
            let page = super::super::page(&route, window, cx).expect("a pane page");
            self.0 = Some(super::super::state(&route, window, cx));
            gpui::div().size_full().child(page.body)
        }
    }

    /// SURFACES (Nov 23, T3 Code's Changes): a changed file offers Revert and Open; Revert only asks, Cancel leaves
    /// it, and only the yes restores that one path.
    #[gpui::test]
    fn revert_asks_first_and_only_then_restores_that_path(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (git, calls) = fake(true);
        cx.update(|cx| cx.set_global(GitRunner(git)));
        let (host, vcx) = cx.add_window_view(|_, _| Host(None));
        vcx.run_until_parked();
        let st = host.read_with(vcx, |h, _| h.0.clone().expect("the pane"));
        st.update(vcx, |s, _| s.revert_folder = Some(PathBuf::from("/w")));
        let click = |sel: &'static str, vcx: &mut gpui::VisualTestContext| {
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
            vcx.simulate_click(b.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
        };
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(vcx.debug_bounds("change-open-1").is_some(), "a changed file offers Open");
        click("change-revert-1", vcx);
        assert!(vcx.debug_bounds("change-ask-1").is_some() && vcx.debug_bounds("change-revert-1").is_none(), "the row asks");
        assert!(calls.lock().unwrap().is_empty(), "asking runs no git");
        click("change-no-1", vcx);
        assert!(vcx.debug_bounds("change-ask-1").is_none() && calls.lock().unwrap().is_empty(), "Cancel reverts nothing");
        click("change-revert-1", vcx);
        click("change-yes-1", vcx);
        let path = super::super::data::changes(&super::super::DiskWorkspace::fixture())[1].path.clone();
        assert_eq!(calls.lock().unwrap().last().cloned(), Some(format!("restore --source=HEAD --staged --worktree -- {path}")), "the yes restores that path");
        assert!(vcx.debug_bounds("change-ask-1").is_none(), "nothing still asks");
    }

    /// Open shows that file in the Files tab, and the sample's yes takes its row out of the list.
    #[gpui::test]
    fn open_shows_the_file_and_the_samples_revert_drops_its_row(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (host, vcx) = cx.add_window_view(|_, _| Host(None));
        vcx.run_until_parked();
        let st = host.read_with(vcx, |h, _| h.0.clone().expect("the pane"));
        let all = super::super::data::changes(&super::super::DiskWorkspace::fixture());
        let gone = all[1].path.clone();
        vcx.update(|_, cx| confirm(&st, gone.clone(), cx));
        vcx.run_until_parked();
        let left = vcx.update(|_, cx| super::super::changes_of(&st, &super::super::DiskWorkspace::fixture(), cx)).unwrap().unwrap();
        assert_eq!(left.len(), all.len() - 1);
        assert!(!left.iter().any(|c| c.path == gone), "the reverted file left the list");
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let b = vcx.debug_bounds("change-open-0").expect("Open is drawn");
        vcx.simulate_click(b.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        st.read_with(vcx, |s, _| {
            assert_eq!(s.tab, super::super::Tab::Files);
            assert_eq!(s.file, left[0].path);
        });
    }

    /// 201ra: the staged scene opens with the second changed file asking, and only the sample stages it.
    #[gpui::test]
    fn the_staged_scene_opens_on_the_asking_row(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        stage(true);
        assert!(staged_ask(false).is_none(), "never on the person's data");
        let route = super::super::scene_route("changes/ask");
        let (_, vcx) = cx.add_window_view(move |_, _| Asking(route.clone()));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let shown = vcx.debug_bounds("change-ask-1").is_some();
        stage(false);
        assert!(shown, "the second row asks");
    }

    struct Asking(nova_shell::Route);

    impl gpui::Render for Asking {
        fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            use gpui::{ParentElement, Styled};
            let page = super::super::page(&self.0, window, cx).expect("a pane page");
            gpui::div().size_full().child(page.body)
        }
    }
}
