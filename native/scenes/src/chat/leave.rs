//! "Leave this" (`seq_shell::leave`): hand a message off as a walk-away task. `/leave what to do` starts a chat of its
//! own that works in its own copy of the project (a git worktree on a branch of its own) and ends on a result card:
//! Merge, View thread (the coding thread holds the diff) or Discard. `/leave-plan` asks for a plan first; its card's "Build it" is the person's yes.
//! Nothing is merged or pushed by the run.

use gpui::{Context, SharedString};
use nova_data::seq_shell::leave::{GO_WORD, NOT_FINISHED, NO_PLAN};
use nova_data::serde_json::Value;
use nova_data::Api;
use nova_kit::overlays::{self, Toast};
use nova_shell::Route;

use super::data::{Item, Question};
use super::view::ThreadView;

pub const LEAVE: &str = "/leave";
pub const LEAVE_PLAN: &str = "/leave-plan";
pub const PLAN_TAG: &str = "leave-plan:";
pub const RESULT_TAG: &str = "leave-result:";
/// The result card's way to the coding thread the run worked in: a Pilot DM never offers a diff (audit ui-r1 #35, the
/// four surfaces); the thread holds it. The app's word for opening a thread (the channel's reply row says it too).
pub const VIEW_THREAD: &str = "View thread";
pub const DISCARD: &str = "Discard";
/// The toast once the run has its chat.
pub const LEFT: &str = "Left to run on its own copy";

/// The result card's merge pill: the branch it goes into, when the card knows it.
pub fn merge_word(into: &str) -> String {
    if into.is_empty() {
        "Merge".into()
    } else {
        format!("Merge into {into}")
    }
}

/// Whether a question is one of these cards (they draw as actions, never as a form with Send).
pub fn is_card(q: &Question) -> bool {
    tag_of(&q.other).is_some()
}

/// How a result report stored before the pills said it closed: rows already written still end on it.
const OLD_CLOSING: &str = "Nothing is merged or pushed.";

/// A stored report that is a walk-away card: its plain words, or its card (title, what it reports, pills, tag)
/// while there is something to answer. A result with nothing left to merge (unchanged, read only, gone) is its
/// words alone.
pub fn card(v: &Value) -> Option<(String, Option<Question>)> {
    let text = v["text"].as_str().unwrap_or_default().to_string();
    let ask = |title: &str, says: String, options: Vec<(SharedString, bool)>, tag: String| Question { title: title.to_string().into(), options, other: tag.into(), detail: says.into(), picked: None };
    if let Some(t) = v["leave_plan"]["thread_id"].as_i64() {
        // The plan is the agent's reply right above the card, so the card does not say it twice: it carries only
        // what the reply does not (the run stopped early, or left no plan).
        let note = if text == NO_PLAN {
            NO_PLAN
        } else if text.ends_with(NOT_FINISHED) {
            NOT_FINISHED
        } else {
            ""
        };
        return Some((String::new(), Some(ask("Plan", note.to_string(), vec![(GO_WORD.into(), true)], format!("{PLAN_TAG}{t}")))));
    }
    let r = v.get("bot_result")?;
    let t = r["thread_id"].as_i64()?;
    if !matches!(r["state"].as_str(), Some("ready" | "uncommitted")) {
        return Some((text, None));
    }
    let options = vec![(merge_word(r["into"].as_str().unwrap_or_default()).into(), true), (VIEW_THREAD.into(), false), (DISCARD.into(), false)];
    let says: Vec<&str> = text.split("\n\n").filter(|p| !p.starts_with(OLD_CLOSING)).collect();
    Some((String::new(), Some(ask("Result", says.join("\n\n"), options, format!("{RESULT_TAG}{t}")))))
}

/// Which card a question's tag names, and the run's chat.
fn tag_of(tag: &str) -> Option<(bool, i64)> {
    let (plan, id) = match (tag.strip_prefix(PLAN_TAG), tag.strip_prefix(RESULT_TAG)) {
        (Some(id), _) => (true, id),
        (_, Some(id)) => (false, id),
        _ => return None,
    };
    Some((plan, id.parse().ok()?))
}

/// The cards as they stand now, after the items were read: a plan the person has answered (their line follows it)
/// asks nothing more, and a result whose copy is gone (merged or discarded) or that a later result replaced keeps
/// its words and loses its pills.
pub fn settle(api: &Api, items: &mut Vec<Item>) {
    let mut answered = false;
    let mut newer_result = false;
    let mut empty = Vec::new();
    for (ix, item) in items.iter_mut().enumerate().rev() {
        match item {
            Item::Message { who: super::data::Who::Person { .. }, .. } | Item::Bubble { .. } => answered = true,
            Item::PilotLine { text, question, .. } => {
                let Some((plan, thread)) = question.as_ref().and_then(|q| tag_of(&q.other)) else { continue };
                let open = if plan {
                    !answered
                } else {
                    let copy = !newer_result && super::real::ui_read(api, |s| s.thread_worktree(thread).ok().flatten()).is_some_and(|(dir, _)| !dir.is_empty());
                    newer_result = true;
                    copy
                };
                if !open {
                    // What it reported stays as the line's words; a card that only asked leaves nothing behind.
                    *text = question.take().map(|q| q.detail).unwrap_or_default();
                    if text.is_empty() {
                        empty.push(ix);
                    }
                }
            }
            _ => {}
        }
    }
    // Highest first, so each index still names its item.
    for ix in empty {
        items.remove(ix);
    }
}

impl ThreadView {
    /// The thread as the store has it now (a card arrived, or its copy was merged or discarded).
    pub(super) fn reload_items(&mut self, cx: &mut Context<Self>) {
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return };
        let (dm, base) = (self.model.kind.direct(), self.base_mark());
        self.set_items(super::real::items_range(&api, id, dm, base, None, self.from, super::real::PAGE).map(|x| x.0).unwrap_or_default());
        cx.notify();
    }

    /// `/leave` and `/leave-plan`: `text` becomes a walk-away task in this thread's project, on this thread's agent.
    /// It runs in a chat of its own, so this thread stays free; the toast opens it. A refusal (no project, no git,
    /// no agent) puts the command back in the chat box and says why.
    pub(super) fn real_leave(&mut self, text: String, plan_first: bool, cx: &mut Context<Self>) {
        let Some(api) = Self::api(cx) else { return };
        let r = self.model.real.as_ref();
        let project = r.and_then(|r| r.project.clone()).or_else(|| self.new_folder.as_ref().map(|(_, path)| path.clone()));
        let agent = r.map(|r| r.agent.clone()).filter(|a| !a.is_empty());
        let draft = format!("{} {text}", if plan_first { LEAVE_PLAN } else { LEAVE });
        let job = nova_data::seq_shell::rt::spawn(async move { api.leave_this(text, project, agent, Some(plan_first)).await });
        cx.spawn(async move |this, cx| {
            let started = job.await.unwrap_or_else(|e| Err(e.to_string()));
            this.update(cx, |v, cx| match started {
                Ok(id) => {
                    super::turn::announce("thread://spawned", id, cx);
                    let open = Toast::done(LEFT).action("Open", None, move |w, cx| crate::pages::surfaces::go(Route::Channel(crate::real::thread_key(id).into()), w, cx));
                    overlays::toast(open, cx);
                }
                Err(why) => {
                    v.composer.update(cx, |c, cx| c.set_text(&draft, cx));
                    v.write_draft(cx);
                    overlays::toast(Toast::error(why), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// A pill on a walk-away card. `None`: the question at `ix` is not one of these cards.
    pub(super) fn leave_pick(&mut self, ix: usize, option: usize, cx: &mut Context<Self>) -> Option<bool> {
        let Some(Item::PilotLine { question: Some(q), .. }) = self.model.items.get(ix) else { return None };
        let (plan, thread) = tag_of(&q.other)?;
        let word = q.options.get(option)?.0.clone();
        let api = Self::api(cx)?;
        if plan {
            // The yes: the build turn starts in the plan's copy; its prompt is the person's line under the card.
            self.after(async move { api.leave_go(thread).await }, None, cx);
        } else if word.as_ref() == VIEW_THREAD {
            let route = Route::Channel(crate::real::thread_key(thread).into());
            cx.defer(move |cx| {
                if let Some(w) = cx.active_window() {
                    let _ = w.update(cx, |_, w, cx| crate::pages::surfaces::go(route, w, cx));
                }
            });
        } else if word.as_ref() == DISCARD {
            // Discard throws the run's work away, so it asks first; the copy may hold uncommitted work, which goes too.
            let me = cx.entity().downgrade();
            cx.defer(move |cx| {
                let Some(w) = cx.active_window() else { return };
                let _ = w.update(cx, |_, w, cx| {
                    overlays::context::confirm("leave-discard", "Discard what this run changed?", Some("Its copy of the project and its branch are removed.".into()), DISCARD, true, move |_, cx| {
                        let Some(v) = me.upgrade() else { return };
                        v.update(cx, |v, cx| {
                            let Some(api) = Self::api(cx) else { return };
                            v.after(async move { api.worktree_discard(thread, Some(true)).await.map(|_| ()) }, Some("Discarded".into()), cx);
                        });
                    }, w, cx);
                });
            });
        } else {
            let said: SharedString = word.to_string().replacen("Merge", "Merged", 1).into();
            self.after(async move { api.worktree_merge(thread).await.map(|_| ()) }, Some(said), cx);
        }
        Some(true)
    }

    /// When a card's call ends: the thread is read again (the card settles to what is true now), `done` is said, a
    /// refusal is said with its reason.
    fn after(&mut self, call: impl std::future::Future<Output = Result<(), String>> + Send + 'static, done: Option<SharedString>, cx: &mut Context<Self>) {
        let job = nova_data::seq_shell::rt::spawn(call);
        cx.spawn(async move |this, cx| {
            let r = job.await.unwrap_or_else(|e| Err(e.to_string()));
            this.update(cx, |v, cx| {
                match (r, done) {
                    (Ok(()), Some(done)) => overlays::toast(Toast::done(done), cx),
                    (Ok(()), None) => {}
                    (Err(why), _) => overlays::toast(Toast::error(why), cx),
                }
                v.reload_items(cx);
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use nova_data::serde_json::json;
    use nova_kit::controls::ComposerEvent;
    use nova_kit::icons::Mark;

    /// Each Pilot line: its plain words, and its card (title, what it says, pills) when it has one.
    fn questions(api: &Api, thread: i64) -> Vec<(String, Option<(String, String, Vec<String>)>)> {
        super::super::real::items_of(api, thread, false, Mark::Shipper)
            .into_iter()
            .filter_map(|i| match i {
                Item::PilotLine { text, question, .. } => Some((text.to_string(), question.map(|q| (q.title.to_string(), q.detail.to_string(), q.options.iter().map(|o| o.0.to_string()).collect())))),
                _ => None,
            })
            .collect()
    }

    fn report(api: &Api, thread: i64, card: Value) {
        api.store.lock().unwrap().add_message(thread, "agent", "report", &card.to_string()).unwrap();
    }

    /// Nov 26 owner screenshot 01.png: a walk-away Result or Plan stays inline under the Pilot's reply. It is not
    /// hijacked into the question dock, where its wrong dock height opened a gap and let the bottom fade veil the reply.
    #[gpui::test]
    fn walk_away_cards_stay_inline_instead_of_docking(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(super::super::data::source(cx).thread("dm:Lead"), cx));
        let q = Question {
            title: "Result".into(),
            options: vec![("Merge into main".into(), true), (VIEW_THREAD.into(), false), (DISCARD.into(), false)],
            other: format!("{RESULT_TAG}1").into(),
            detail: "Changed one file.".into(),
            picked: None,
        };
        view.update(cx, |v, cx| {
            v.set_items(vec![Item::PilotLine { mark: Mark::Lead, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] }]);
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.docked_question()), None, "a walk-away card never joins the question dock");
        for _ in 0..2 {
            cx.update(|w, cx| w.draw(cx).clear(cx));
        }
        assert!(cx.debug_bounds("q-card-0").is_some(), "the card stays visible inline");
        assert!(cx.debug_bounds("question-dock").is_none(), "no dock opens for it");
    }

    /// A card asks only what can still be answered: a plan until the person's next line, a result while its copy is
    /// there and no later result replaced it. Its words stay either way.
    #[gpui::test]
    fn the_cards_ask_only_what_can_still_be_answered(cx: &mut TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("leave-cards"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (p, r) = {
            let s = api.store.lock().unwrap();
            (s.create_thread("Plan it", "claude", None).unwrap(), s.create_thread("Build it", "claude", None).unwrap())
        };
        let plan = |text: &str| json!({"type": "report", "agent": "claude", "title": "Plan", "text": text, "leave_plan": {"thread_id": p}});
        report(&api, p, plan("1. Add the note."));
        let build = vec![GO_WORD.to_string()];
        assert_eq!(questions(&api, p), [(String::new(), Some(("Plan".to_string(), String::new(), build.clone())))], "the plan is the reply above; the card is its question");
        api.store.lock().unwrap().add_message(p, "user", "text", "Rather put it in the README.").unwrap();
        assert_eq!(questions(&api, p), [], "answered: a card that only asked leaves nothing behind");
        report(&api, p, plan(&format!("1. Add\n\n{NOT_FINISHED}")));
        assert_eq!(questions(&api, p), [(String::new(), Some(("Plan".to_string(), NOT_FINISHED.to_string(), build)))], "a plan turn that stopped early says so on its card");

        let said = "Changed 1 file on branch seq/1 (merges into main).";
        let result = |state: &str| json!({"type": "report", "agent": "claude", "title": "Result", "text": format!("{said}\n\n{OLD_CLOSING} Open the diff, merge it into main, or discard it."), "bot_result": {"thread_id": r, "state": state, "into": "main", "branch": "seq/1"}});
        report(&api, r, json!({"type": "report", "agent": "claude", "title": "Result", "text": "It changed nothing, so its copy was removed.", "bot_result": {"thread_id": r, "state": "unchanged", "into": "", "branch": "seq/1"}}));
        assert_eq!(questions(&api, r), [("It changed nothing, so its copy was removed.".to_string(), None)], "nothing to merge, nothing to ask");
        report(&api, r, result("ready"));
        let words = said.to_string();
        assert_eq!(questions(&api, r)[1], (words.clone(), None), "ready when written, but its copy is gone now: its words stay, its pills do not");
        api.store.lock().unwrap().set_thread_worktree(r, Some(("/tmp/leave-cards-copy", "/tmp/leave-cards-repo"))).unwrap();
        let pills = Some(("Result".to_string(), words.clone(), vec!["Merge into main".to_string(), VIEW_THREAD.to_string(), DISCARD.to_string()]));
        assert_eq!(questions(&api, r)[1], (String::new(), pills.clone()), "with its copy there the card offers the three things, and the pills alone say them");
        report(&api, r, result("ready"));
        let now = questions(&api, r);
        assert_eq!((now[1].clone(), now[2].clone()), ((words, None), (String::new(), pills)), "only the newest result asks");
        assert!(!format!("{now:?}").contains(OLD_CLOSING), "a row stored with the old closing sentence never shows it, as a card or settled");
    }

    fn git(dir: &std::path::Path, args: &[&str]) {
        let mut c = std::process::Command::new("git");
        // A run under a git hook carries the hook's repository in the environment; this is the test's own.
        for k in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            c.env_remove(k);
        }
        c.arg("-C").arg(dir).args(["-c", "user.name=Tester", "-c", "user.email=tester@example.invalid", "-c", "commit.gpgsign=false"]);
        assert!(c.args(args).status().expect("git runs").success(), "git {args:?}");
    }

    fn until(cx: &mut VisualTestContext, what: &str, done: impl Fn(&mut VisualTestContext) -> bool) {
        for _ in 0..1500 {
            cx.run_until_parked();
            if done(cx) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("never happened: {what}");
    }

    struct Root(gpui::Entity<ThreadView>);
    impl gpui::Render for Root {
        fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
            use gpui::{ParentElement, Styled};
            gpui::div().size_full().relative().child(self.0.clone()).child(overlays::layer(cx))
        }
    }

    /// A walk-away run taken to its result card with something to merge, on the fake agent: `/leave-plan` in a
    /// thread of a git project, the plan card, a file written into the run's copy (the fake agent edits nothing),
    /// then "Build it". Returns the back end, the project, the run's chat and its open view.
    fn ready_run(tag: &str, cx: &mut TestAppContext) -> (std::sync::Arc<Api>, std::path::PathBuf, i64, gpui::Entity<ThreadView>, gpui::AnyWindowHandle) {
        use gpui::AppContext as _;
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_fakes(tag);
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let repo = std::env::temp_dir().join(format!("{tag}-repo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("README.md"), "# Site\n").unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["add", "README.md"]);
        git(&repo, &["commit", "-q", "-m", "base"]);
        let project = repo.display().to_string();
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread_as("Launch", "claude", None, "chat", Some(&project)).unwrap();
            s.add_message(t, "user", "text", "go").unwrap();
            t
        };
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(super::super::data::source(cx).thread(&crate::real::thread_key(t)), cx));
        vcx.run_until_parked();
        view.update(vcx, |v, cx| v.on_composer(&ComposerEvent::Command { name: LEAVE_PLAN.into(), arg: "Add a note to the README".into() }, cx));
        let run = || api.store.lock().unwrap().threads().unwrap().into_iter().find(|x| x.title == "Add a note to the README").map(|x| x.id);
        until(vcx, "the run has a chat of its own", |_| run().is_some());
        let n = run().unwrap();
        assert_ne!(n, t, "the thread it was sent from stays free");
        let cards = |kind: &str| api.store.lock().unwrap().messages(n, 0, 5000).unwrap().iter().filter(|m| m.kind == "report" && m.body.contains(kind)).count();
        until(vcx, "the plan turn ends on its card", |_| cards("leave_plan") == 1);
        assert!(vcx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts()).iter().any(|t| t.as_ref() == LEFT), "the toast says where it went");

        let (root, vcx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| ThreadView::new(super::super::data::source(cx).thread(&crate::real::thread_key(n)), cx))));
        let run_view = root.read_with(vcx, |r, _| r.0.clone());
        vcx.run_until_parked();
        let (said, plan) = run_view.read_with(vcx, |v, _| {
            let said = v.model.items.iter().find(|i| matches!(i, Item::Message { who: super::super::data::Who::Person { .. }, .. } | Item::Bubble { .. })).map(|i| format!("{i:?}")).unwrap_or_default();
            let plan = v.model.items.iter().position(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.other.starts_with(PLAN_TAG)));
            (said, plan)
        });
        assert!(said.contains("Add a note to the README") && !said.contains("Work in") && !said.contains("own copy"), "the person's line is the brief as written: {said}");
        let plan = plan.expect("the plan card with its pill");
        // The fake agent edits nothing, so the test does the run's work: one new file in its copy.
        let copy = api.store.lock().unwrap().thread_worktree(n).unwrap().expect("the run has its copy").0;
        std::fs::write(std::path::Path::new(&copy).join("NOTE.md"), "a note\n").unwrap();
        assert!(run_view.update(vcx, |v, cx| v.real_approve(plan, 0, cx)), "Build it is taken");
        until(vcx, "the build turn ends on the result card", |_| cards("bot_result") == 1);
        until(vcx, "the open chat drew the result card", |cx| run_view.read_with(cx, |v, _| v.model.items.iter().any(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.other.starts_with(RESULT_TAG)))));
        let mine: Vec<String> = run_view.read_with(vcx, |v, _| {
            v.model.items.iter().filter_map(|i| match i { Item::Message { who: super::super::data::Who::Person { .. }, body, .. } => Some(format!("{body:?}")), _ => None }).collect()
        });
        assert_eq!(mine.len(), 2, "{mine:?}");
        assert!(mine[0].contains("Add a note to the README") && mine[1].contains(GO_WORD) && !mine[1].contains("said yes"), "the brief, then the yes as Build it: {mine:?}");
        assert!(run_view.read_with(vcx, |v, _| !v.model.items.iter().any(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.other.starts_with(PLAN_TAG)))), "the plan asks nothing more");
        assert!(!repo.join("NOTE.md").exists(), "nothing is merged by the run");
        let window = vcx.update(|w, _| w.window_handle());
        (api, repo, n, run_view, window)
    }

    fn result_card(view: &gpui::Entity<ThreadView>, cx: &mut VisualTestContext) -> Option<(usize, Vec<String>)> {
        view.read_with(cx, |v, _| {
            v.model.items.iter().enumerate().find_map(|(ix, i)| match i {
                Item::PilotLine { question: Some(q), .. } if q.other.starts_with(RESULT_TAG) => Some((ix, q.options.iter().map(|o| o.0.to_string()).collect())),
                _ => None,
            })
        })
    }

    /// End to end: `/leave-plan`, the plan card, "Build it", the result card, then "Merge into main" puts the run's
    /// work on the project's branch, says so, and the card has nothing left to ask.
    #[gpui::test]
    fn leave_plan_build_it_and_merge(cx: &mut TestAppContext) {
        let (api, repo, n, view, window) = ready_run("leave-merge", cx);
        let cx = &mut VisualTestContext::from_window(window, cx);
        let (ix, pills) = result_card(&view, cx).expect("the result card");
        // Audit ui-r1 #35/#56 (Nov 24): a Pilot DM offers no diff; Merge is its one filled pill, then the way to the
        // coding thread that holds the diff.
        assert_eq!(pills, ["Merge into main", VIEW_THREAD, DISCARD]);
        assert!(view.update(cx, |v, cx| v.real_approve(ix, 0, cx)), "Merge is taken");
        until(cx, "the run's file is on main", |_| repo.join("NOTE.md").exists());
        until(cx, "the card settled", |cx| result_card(&view, cx).is_none());
        assert!(cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts()).iter().any(|t| t.as_ref() == "Merged into main"), "it says what it did");
        assert!(api.store.lock().unwrap().thread_worktree(n).unwrap().is_none_or(|(dir, _)| dir.is_empty()), "the copy is gone once merged");
        let _ = std::fs::remove_dir_all(&repo);
    }

    /// End to end: on the result card, Discard asks first; its yes removes the run's copy, says so, and nothing
    /// reaches the project.
    /// Contract change (owner, Nov 20 review 6): Discard is an X at the end of the card's foot, a circle the pills'
    /// height, and the two pills before it share the rest of the foot. The test presses the X itself; it called the
    /// answer directly before, so it never saw the card.
    #[gpui::test]
    fn discard_asks_first_and_then_removes_the_copy(cx: &mut TestAppContext) {
        let (api, repo, n, view, window) = ready_run("leave-discard", cx);
        let cx = &mut VisualTestContext::from_window(window, cx);
        cx.update(|w, _| w.activate_window());
        let (ix, _) = result_card(&view, cx).expect("the result card");
        for _ in 0..3 {
            cx.update(|w, cx| w.draw(cx).clear(cx));
            cx.run_until_parked();
        }
        let pill = |cx: &mut VisualTestContext, i: usize| cx.debug_bounds(Box::leak(format!("q-pill-{ix}-{i}").into_boxed_str())).unwrap_or_else(|| panic!("pill {i} of the result card is drawn"));
        let (merge, view_thread, x) = (pill(cx, 0), pill(cx, 1), pill(cx, 2));
        let row = cx.debug_bounds(Box::leak(format!("q-row-{ix}").into_boxed_str())).expect("the card's decision row");
        // Contract change (walk-away follow-up to review 14, Max Nov 24; was 40-high pills and a 40 X circle): the kit's
        // decision row, every pill 32 high and filling the row. Nov 26 owner call: Merge is 60 to each quiet pill's 40;
        // Discard keeps its X before its word.
        let h = nova_kit::controls::card::PILL_H;
        for (name, b) in [("Merge", merge), ("View thread", view_thread), ("Discard", x)] {
            assert_eq!(f32::from(b.size.height), h, "{name}: 32 high: {b:?}");
        }
        let widths = [merge, view_thread, x].map(|b| f32::from(b.size.width));
        let button_sum: f32 = widths.iter().sum();
        assert!((widths[0] / button_sum - 60.0 / 140.0).abs() <= 0.02, "Merge takes 60 of 140 parts: {merge:?} {view_thread:?} {x:?}");
        assert!((f32::from(view_thread.size.width) - f32::from(x.size.width)).abs() <= 1.5, "the quiet pills match: {view_thread:?} {x:?}");
        let used = button_sum + 2. * nova_kit::controls::card::PILL_GAP;
        assert!((f32::from(row.size.width) - used).abs() <= 2., "the pills fill the row, no gap before the last: {used} in {row:?}");
        cx.simulate_click(x.center(), gpui::Modifiers::none());
        until(cx, "Discard asks first", |cx| cx.update(|_, cx| overlays::is_open("leave-discard", cx)));
        assert!(api.store.lock().unwrap().thread_worktree(n).unwrap().is_some_and(|(dir, _)| !dir.is_empty()), "nothing is removed before the yes");
        for _ in 0..3 {
            cx.update(|w, cx| w.draw(cx).clear(cx));
            cx.run_until_parked();
        }
        let ok = cx.debug_bounds("leave-discard-ok").expect("the sheet's Discard").center();
        cx.simulate_click(ok, gpui::Modifiers::none());
        until(cx, "the copy is gone", |_| api.store.lock().unwrap().thread_worktree(n).unwrap().is_none_or(|(dir, _)| dir.is_empty()));
        until(cx, "the card settled", |cx| result_card(&view, cx).is_none());
        assert!(cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts()).iter().any(|t| t.as_ref() == "Discarded"));
        assert!(!repo.join("NOTE.md").exists(), "nothing reached the project");
        let _ = std::fs::remove_dir_all(&repo);
    }
}
