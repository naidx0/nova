//! Settings > Checks: the commands a project runs when a branch is pushed or merged and, when asked, at the end of an
//! agent's turn. The back end calls them gates. The page lists a project's checks (`Api::gates_list`), each with when
//! it runs, its last result, Run (`gate_run_now`) and its switch; a row opens the sheet that edits it (`gate_put`,
//! `gate_delete`). Under them: the two git hooks that run the checks on a push and a merge (`gate_hook_status`,
//! `gate_hook_install` after a confirm that names the files, `gate_hook_remove`) and the last runs (`gate_runs`), each
//! opening its output. Under the checks, the ones the project already has and the page has not (its test, lint and
//! build scripts, read from its own files by `gate_suggest` and never run), each added with one press. Scenes draw a
//! sample; a person's data is read off the window's thread, once, and again after a write.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{div, prelude::FluentBuilder, AnyElement, App, AppContext, Div, ElementId, Entity, Focusable, Global, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window};
use nova_data::sequence_core::control::{Gate, GateRun};
use nova_data::sequence_core::gate_suggest::{self, Suggestion};
use nova_data::sequence_core::gatehook::HookStatus;
use nova_data::serde_json::json;
use nova_data::Api;
use nova_kit::controls::card as kcard;
use nova_kit::controls::{dialog, Button, ButtonKind, Segmented, TextField, Toggle};
use nova_kit::overlays::{self, Overlay, Toast};
use nova_kit::typeface::{label, styled, Role};
use nova_kit::units::{sp_2, sp_6, sp_7};
use nova_kit::{u, ActiveTheme};

use super::ui::{choice_of, column, gap, glyph, lead, row, open_section, SECTION_GAP};

/// How many runs the page lists.
const RUNS: usize = 8;
/// The lines of a run's output the page shows, from its end (where a failure says why).
const OUTPUT_LINES: usize = 14;
/// The empty page's height, as Routines'.
const EMPTY_H: f32 = 300.0;
const SHEET: &str = "check-sheet";
/// A new check's branch and its time limit in seconds (the back end's default).
const BRANCH: &str = "main";
const TIMEOUT: u32 = 120;
/// The sheet's two events, in the order its control lists them: what the person reads, what the store keeps.
pub const EVENTS: [(&str, &str); 2] = [("On push", "push"), ("On merge", "merge")];
/// The line under the title: what a check is, in the words a person would use (review 6: "clear and easy to set up").
pub const ABOUT: &str = "A check is a command, such as your tests, that runs when a branch is pushed or merged.";

/// What the page shows for one project.
#[derive(Clone, Default)]
struct Loaded {
    /// Every project: its folder and its name.
    projects: Vec<(String, String)>,
    /// The folder the rest belongs to; none when the person has no project yet.
    project: Option<String>,
    gates: Vec<Gate>,
    runs: Vec<GateRun>,
    hooks: Option<HookStatus>,
    /// Whether this build ships the helper the hooks call (`Api::gate_hook_helper`): without it there is no Install.
    helper: bool,
    /// The checks the project's own files name that it does not have yet.
    suggested: Vec<Suggestion>,
}

#[derive(Default)]
struct State {
    /// The project the person picked; the first one until then.
    project: Option<String>,
    data: Option<Loaded>,
    /// A write happened: read again (the last read stays on screen meanwhile).
    stale: bool,
    loading: bool,
    /// The check a Run is in flight for.
    running: Option<String>,
    /// The run whose output is open.
    open_run: Option<i64>,
    /// The scenes' `checks/add` opened its sheet (once; the page is drawn inside the overlay layer, which cannot be
    /// asked what is open while it draws).
    staged: bool,
    /// R10m: the command typed in the Checks card's last row, which Add saves as a check in one step.
    quick: Option<Entity<TextField>>,
}

impl Global for State {}

fn state(cx: &mut App) -> &mut State {
    if !cx.has_global::<State>() {
        cx.set_global(State::default());
    }
    cx.global_mut::<State>()
}

fn failed(message: impl Into<String>, cx: &mut App) {
    crate::pages::home::backend::fail(message, cx);
}

/// When a check runs, as its row says it: "Push to main", "Every merge", and "and after each turn" when it also runs
/// at the end of an agent's turn.
pub fn when(g: &Gate) -> String {
    let base = match (g.event.as_str(), g.branch.as_str()) {
        ("merge", "*") => "Every merge".to_string(),
        ("merge", b) => format!("Merge into {b}"),
        (_, "*") => "Every push".to_string(),
        (_, b) => format!("Push to {b}"),
    };
    if g.run_on_settle { format!("{base} and after each turn") } else { base }
}

/// How a run ended, in one word or two.
pub fn outcome(run: &GateRun) -> &'static str {
    match run.outcome.as_str() {
        "pass" => "Passed",
        "fail" => "Failed",
        "timeout" => "Ran out of time",
        _ => "Could not start",
    }
}

/// The hooks row's line and the one thing to do about it: `Some(true)` installs, `Some(false)` removes. `helper` is
/// whether this build ships the helper the hooks call; without it Install would only be refused, so it is not offered.
pub fn hook_words(h: &HookStatus, helper: bool) -> (String, Option<bool>) {
    let foreign = match h.foreign.as_slice() {
        [] => String::new(),
        names => format!(" {} is another tool's and is left alone.", names.join(" and ")),
    };
    match (h.is_repo, h.installed) {
        (false, _) => ("This folder is not a git repository, so checks run only from Run.".into(), None),
        (true, true) => (format!("Installed.{foreign}"), Some(false)),
        (true, false) if !helper => ("Not in this build: checks run from Run and after a turn.".into(), None),
        (true, false) => (format!("Not installed: checks run only from Run.{foreign}"), Some(true)),
    }
}

/// The suggestions a project does not have yet: one whose command or name a check already uses is left out, so a
/// project whose Tests run `npm test --coverage` is not offered a second Tests.
pub fn unused(all: Vec<Suggestion>, gates: &[Gate]) -> Vec<Suggestion> {
    all.into_iter().filter(|s| !gates.iter().any(|g| g.command.trim() == s.command || g.name.trim().eq_ignore_ascii_case(&s.name))).collect()
}

fn minutes_since(at: i64, now: i64) -> u32 {
    ((now - at).max(0) / 60_000).min(u32::MAX as i64) as u32
}

/// The sample the scenes draw: a website project with three checks, its hooks in and four runs.
fn sample(now: i64) -> Loaded {
    let gate = |id: &str, name: &str, event: &str, branch: &str, command: &str, enabled: bool, settle: bool| Gate {
        id: id.into(),
        name: name.into(),
        event: event.into(),
        branch: branch.into(),
        command: command.into(),
        timeout_secs: TIMEOUT,
        blocking: true,
        enabled,
        run_on_settle: settle,
    };
    let run = |id: i64, gate: (&str, &str), event: &str, sha: &str, command: &str, result: (&str, Option<i32>), ms: i64, output: &str, ago_min: i64| GateRun {
        id,
        gate_id: gate.0.into(),
        gate_name: gate.1.into(),
        event: event.into(),
        branch: BRANCH.into(),
        sha: sha.into(),
        command: command.into(),
        exit_code: result.1,
        outcome: result.0.into(),
        blocked: result.0 != "pass" && event == "push",
        duration_ms: ms,
        output: output.into(),
        source: "hook".into(),
        at: now - ago_min * 60_000,
    };
    Loaded {
        projects: vec![("~/Code/website".into(), "website".into()), ("~/Code/mobile-app".into(), "mobile-app".into())],
        project: Some("~/Code/website".into()),
        gates: vec![
            gate("tests", "Tests", "push", BRANCH, "npm test", true, true),
            gate("lint", "Lint", "push", "*", "npm run lint", true, false),
            gate("build", "Build", "merge", BRANCH, "npm run build", false, false),
        ],
        runs: vec![
            run(4, ("tests", "Tests"), "push", "3f9c2ab", "npm test", ("pass", Some(0)), 12_400, "Test Files  14 passed (14)\n     Tests  112 passed (112)", 2),
            run(3, ("lint", "Lint"), "push", "3f9c2ab", "npm run lint", ("pass", Some(0)), 3_100, "", 2),
            run(2, ("tests", "Tests"), "push", "a41d07e", "npm test", ("fail", Some(1)), 9_800, "FAIL  src/signup/SignupForm.test.tsx\n  shows the consent line under the button\n    expected 'Join' to be 'Join the launch'\n\nTest Files  1 failed | 13 passed (14)", 64),
            run(1, ("build", "Build"), "merge", "77b6cf2", "npm run build", ("pass", Some(0)), 48_000, "", 1500),
        ],
        hooks: Some(HookStatus { is_repo: true, installed: true, bounded: true, foreign: vec![], hooks_dir: ".git/hooks".into(), files: vec![".git/hooks/pre-push".into(), ".git/hooks/post-merge".into()] }),
        helper: true,
        suggested: vec![Suggestion { name: "Types".into(), command: "npm run typecheck".into() }],
    }
}

/// Reads the chosen project's checks, hooks and runs off the window's thread. One read at a time.
fn load(api: &Arc<Api>, cx: &mut App) {
    let st = state(cx);
    if st.loading {
        return;
    }
    (st.loading, st.stale) = (true, false);
    let (api, want) = (api.clone(), st.project.clone());
    let job = nova_data::seq_shell::rt::spawn(async move {
        let projects = api.projects_list().unwrap_or_default();
        let project = want.filter(|p| projects.iter().any(|r| &r.path == p)).or_else(|| projects.first().map(|p| p.path.clone()));
        let mut out = Loaded { projects: projects.into_iter().map(|p| (p.path, p.name)).collect(), project: project.clone(), helper: Api::gate_hook_helper(), ..Loaded::default() };
        if let Some(dir) = project {
            out.gates = api.gates_list(Some(dir.clone())).unwrap_or_default();
            out.runs = api.gate_runs(Some(RUNS), Some(dir.clone())).await.unwrap_or_default();
            out.suggested = unused(gate_suggest::suggest(std::path::Path::new(&dir)), &out.gates);
            out.hooks = Api::gate_hook_status(Some(dir)).await.ok();
        }
        out
    });
    cx.spawn(async move |cx| {
        let read = job.await;
        cx.update(|cx| {
            let st = state(cx);
            st.loading = false;
            if let Ok(data) = read {
                st.data = Some(data);
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// After a write: read again, and draw.
fn reload(cx: &mut App) {
    state(cx).stale = true;
    cx.refresh_windows();
}

/// One call on the chosen project, off the window's thread; `then` gets its result on the window's thread.
fn call<T: Send + 'static>(
    cx: &mut App,
    job: impl std::future::Future<Output = Result<T, String>> + Send + 'static,
    then: impl FnOnce(Result<T, String>, &mut App) + 'static,
) {
    let job = nova_data::seq_shell::rt::spawn(job);
    cx.spawn(async move |cx| {
        let r = job.await.unwrap_or_else(|e| Err(e.to_string()));
        cx.update(|cx| {
            then(r, cx);
            reload(cx);
        });
    })
    .detach();
}

/// Run now: the check's command in the project's folder, then a line saying how it went.
fn run_now(api: &Arc<Api>, gate: &Gate, project: String, cx: &mut App) {
    if state(cx).running.is_some() {
        return;
    }
    state(cx).running = Some(gate.id.clone());
    cx.refresh_windows();
    let (api, id, name) = (api.clone(), gate.id.clone(), gate.name.clone());
    call(cx, async move { api.gate_run_now(id, None, Some(project)).await }, move |r, cx| {
        state(cx).running = None;
        match r {
            Ok(run) => {
                let took = nova_kit::platform::duration((run.duration_ms / 1000).max(0) as u32);
                state(cx).open_run = (run.outcome != "pass").then_some(run.id);
                overlays::toast(if run.outcome == "pass" { Toast::done(format!("{name} passed in {took}")) } else { Toast::warn(format!("{name}: {}", outcome(&run).to_lowercase())) }, cx);
            }
            Err(e) => failed(e, cx),
        }
    });
}

/// The switch: the same check, on or off.
fn set_enabled(api: &Arc<Api>, gate: &Gate, on: bool, project: String, cx: &mut App) {
    let mut next = gate.clone();
    next.enabled = on;
    let (api, value) = (api.clone(), nova_data::serde_json::to_value(&next).unwrap_or_default());
    call(cx, async move { api.gate_put(value, Some(project)).await }, |r, cx| {
        if let Err(e) = r {
            failed(e, cx);
        }
    });
}

/// A new check as the sheet's defaults would save it: on each push to the main branch, stopping a failing push.
fn new_check(s: &Suggestion) -> nova_data::serde_json::Value {
    json!({
        "name": s.name, "command": s.command, "event": "push", "branch": BRANCH, "timeout_secs": TIMEOUT,
        "blocking": true, "enabled": true, "run_on_settle": false,
    })
}

/// R10m (review 10, Nov 20 2026: "git hooks should be way easier to add ... huge pills"): a check's name from the
/// command typed in the quick row: its last word that is not the runner ("npm run lint" is Lint, "cargo test" is Test,
/// "pytest" is Pytest); the command itself when every word is a runner.
pub fn check_name(command: &str) -> String {
    const RUNNERS: [&str; 12] = ["npm", "pnpm", "yarn", "bun", "npx", "run", "cargo", "make", "python", "python3", "-m", "uv"];
    let word = command.split_whitespace().filter(|w| !RUNNERS.contains(w) && !w.starts_with('-')).last();
    match word {
        Some(w) => {
            let w = w.rsplit(['/', ':']).next().unwrap_or(w);
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_else(|| command.trim().to_string())
        }
        None => command.trim().to_string(),
    }
}

/// The quick row's Add: the typed command saved as a check that runs on each push to main (Settings' sheet edits the
/// rest), then the field empties.
fn add_quick(api: Option<&Arc<Api>>, cx: &mut App) {
    let Some(field) = state(cx).quick.clone() else { return };
    // The project on screen now (Enter's handler outlives a change of project in the picker).
    let Some(project) = state(cx).data.as_ref().and_then(|d| d.project.clone()) else { return };
    let command = field.read(cx).text().trim().to_string();
    if command.is_empty() {
        return;
    }
    field.update(cx, |f, cx| f.set_text("", cx));
    if let Some(api) = api {
        add_suggested(api, vec![Suggestion { name: check_name(&command), command }], project, cx);
        state(cx).stale = true;
    }
}

/// Add, on a suggestion (or Add all): each one saved as a check, in order, then one line saying so.
fn add_suggested(api: &Arc<Api>, picked: Vec<Suggestion>, project: String, cx: &mut App) {
    let api = api.clone();
    let said = match picked.as_slice() {
        [one] => format!("{} added: it runs on each push to {BRANCH}", one.name),
        many => format!("{} checks added: they run on each push to {BRANCH}", many.len()),
    };
    call(
        cx,
        async move {
            for s in &picked {
                api.gate_put(new_check(s), Some(project.clone())).await?;
            }
            Ok::<(), String>(())
        },
        move |r, cx| match r {
            Ok(()) => overlays::toast(Toast::done(said), cx),
            Err(e) => failed(e, cx),
        },
    );
}

fn boxed(field: &Entity<TextField>, cx: &App) -> Div {
    dialog::field(field, cx)
}

fn field(placeholder: &'static str, text: String, cx: &mut App) -> Entity<TextField> {
    cx.new(|cx| TextField::new(placeholder, Role::BODY, cx).with_text(text))
}

/// A switch in the sheet with its words beside it.
fn sheet_switch(id: &'static str, words: &'static str, on: &Rc<Cell<bool>>, cx: &App) -> Div {
    let (flag, t) = (on.clone(), cx.theme());
    let toggle = Toggle::new(id, on.get()).on_change(move |v, w, _| {
        flag.set(v);
        w.refresh();
    });
    div().debug_selector(move || id.into()).flex().items_center().justify_between().gap(u(sp_6)).child(label(words, Role::BODY, t.text1)).child(toggle)
}

/// Add a check, or edit `gate`: its name, its command, when it runs and on which branch, whether a failing push
/// stops, whether it also runs after an agent's turn, and how long it may take. Edit also removes it. Without an
/// `api` (the scenes' sample) the sheet draws and saves nothing.
fn sheet(api: Option<Arc<Api>>, project: String, gate: Option<Gate>, window: &mut Window, cx: &mut App) {
    let g = gate.clone().unwrap_or_else(|| Gate { id: String::new(), name: String::new(), event: "push".into(), branch: BRANCH.into(), command: String::new(), timeout_secs: TIMEOUT, blocking: true, enabled: true, run_on_settle: false });
    let (name, command, branch) = (field("Tests", g.name.clone(), cx), field("npm test", g.command.clone(), cx), field(BRANCH, g.branch.clone(), cx));
    let limit = field("120", g.timeout_secs.to_string(), cx);
    let event = Rc::new(Cell::new(EVENTS.iter().position(|e| e.1 == g.event).unwrap_or(0)));
    let (blocking, settle) = (Rc::new(Cell::new(g.blocking)), Rc::new(Cell::new(g.run_on_settle)));
    let save: Rc<dyn Fn(&mut Window, &mut App)> = {
        let (api, project, name, command, branch, limit, event, blocking, settle, g) = (api.clone(), project.clone(), name.clone(), command.clone(), branch.clone(), limit.clone(), event.clone(), blocking.clone(), settle.clone(), g.clone());
        Rc::new(move |w, cx| {
            let text = |f: &Entity<TextField>, cx: &App| f.read(cx).text().trim().to_string();
            let (n, c, b) = (text(&name, cx), text(&command, cx), text(&branch, cx));
            if n.is_empty() || c.is_empty() {
                return overlays::toast(Toast::error("Give the check a name and a command."), cx);
            }
            let Ok(secs) = text(&limit, cx).parse::<u32>() else {
                return overlays::toast(Toast::error("The time limit is a number of seconds."), cx);
            };
            let mut value = json!({
                "name": n, "command": c, "branch": if b.is_empty() { "*".to_string() } else { b }, "event": EVENTS[event.get()].1,
                "timeout_secs": secs.max(1), "blocking": blocking.get(), "enabled": g.enabled, "run_on_settle": settle.get(),
            });
            if !g.id.is_empty() {
                value["id"] = json!(g.id);
            }
            let Some(api) = api.clone() else { return overlays::close(w, cx) };
            let (project, handle) = (project.clone(), w.window_handle());
            call(cx, async move { api.gate_put(value, Some(project)).await }, move |r, cx| match r {
                Ok(_) => _ = handle.update(cx, |_, w, cx| overlays::close(w, cx)),
                Err(e) => failed(e, cx),
            });
        })
    };
    for f in [&name, &command, &branch, &limit] {
        let save = save.clone();
        f.update(cx, |f, _| f.on_submit(move |_, w, cx| save(w, cx)));
    }
    let (first, editing) = (name.clone(), gate.is_some());
    let remove = gate.zip(api).map(|(g, api)| (api, project.clone(), g.id));
    let content = Overlay::sheet(SHEET, 90., dialog::WIDTH, move |_, cx| {
        let t = cx.theme().clone();
        let word = |w: &'static str| label(w, Role::SECONDARY, t.text2);
        let ev = event.clone();
        let pick = Segmented::view("check-event", EVENTS.iter().map(|e| e.0), event.get()).on_change(move |i, w, _| {
            ev.set(i);
            w.refresh();
        });
        let body = dialog::body()
            .child(word("Name"))
            .child(div().debug_selector(|| "check-name".into()).child(boxed(&name, cx)))
            .child(word("Command"))
            .child(div().debug_selector(|| "check-command".into()).child(boxed(&command, cx)))
            .child(word("When"))
            .child(div().debug_selector(|| "check-event".into()).child(pick))
            .child(word("Branch, or * for every branch"))
            .child(div().debug_selector(|| "check-branch".into()).child(boxed(&branch, cx)))
            .child(word("Time limit in seconds"))
            .child(div().debug_selector(|| "check-limit".into()).child(boxed(&limit, cx)))
            // A merge has already happened when its check runs: only a push can be stopped.
            .when(event.get() == 0, |d| d.child(gap(sp_2, sheet_switch("check-blocking", "Stop the push when it fails", &blocking, cx))))
            .child(gap(sp_2, sheet_switch("check-settle", "Also run after each agent turn", &settle, cx)));
        let save = save.clone();
        let cancel = kcard::quiet("check-cancel", "Cancel").on_click(|_, w, cx| overlays::close(w, cx));
        let delete = remove.clone().map(|(api, project, id)| {
            Button::setting("check-delete", "Delete", ButtonKind::Destructive).large().on_click(move |_, w, cx| {
                let (api, project, id, handle) = (api.clone(), project.clone(), id.clone(), w.window_handle());
                call(cx, async move { api.gate_delete(id, Some(project)).await }, move |r, cx| match r {
                    Ok(_) => _ = handle.update(cx, |_, w, cx| overlays::close(w, cx)),
                    Err(e) => failed(e, cx),
                });
            })
        });
        let save = kcard::primary("check-save", if editing { "Save" } else { "Add" }).on_click(move |_, w, cx| save(w, cx));
        let quiet = [("check-cancel", cancel)].into_iter().chain(delete.map(|d| ("check-delete", d))).map(|(sel, b)| (sel.to_string(), b));
        let foot = dialog::foot("check-foot", quiet, Some(("check-save".to_string(), save)));
        dialog::shell("check", if editing { "Edit check" } else { "Add a check" }, None, body, foot, cx).debug_selector(|| "check-card".into()).into_any_element()
    });
    overlays::open(content, window, cx);
    window.focus(&first.focus_handle(cx), cx);
}

/// Install asks first and names the files it writes; Remove takes them out.
fn hooks_button(api: Option<&Arc<Api>>, project: &str, h: &HookStatus, install: bool) -> AnyElement {
    let b = Button::setting("checks-hooks", if install { "Install" } else { "Remove" }, ButtonKind::Secondary);
    let Some(api) = api else { return div().debug_selector(|| "checks-hooks".into()).child(b).into_any_element() };
    let (api, project, files) = (api.clone(), project.to_string(), h.files.join(" and "));
    let b = b.on_click(move |_, w, cx| {
        let (api, project) = (api.clone(), project.clone());
        if !install {
            return call(cx, async move { Api::gate_hook_remove(Some(project)).await }, |r, cx| match r {
                Ok(_) => overlays::toast(Toast::done("Git hooks removed"), cx),
                Err(e) => failed(e, cx),
            });
        }
        let line: SharedString = format!("Writes {files} in this project. Other hooks are left alone.").into();
        let yes = move |_: &mut Window, cx: &mut App| {
            let (api, project) = (api.clone(), project.clone());
            call(cx, async move { api.gate_hook_install(true, Some(project)).await }, |r, cx| match r {
                Ok(_) => overlays::toast(Toast::done("Checks now run on push and merge"), cx),
                Err(e) => failed(e, cx),
            });
        };
        overlays::context::confirm("checks-hooks-confirm", "Install git hooks?", Some(line), "Install", false, yes, w, cx);
    });
    div().debug_selector(|| "checks-hooks".into()).child(b).into_any_element()
}

/// A run's output under its row: its last lines in the code face, or that it printed nothing.
fn output_block(run: &GateRun, last: bool, cx: &App) -> Div {
    let t = cx.theme();
    let lines: Vec<&str> = run.output.lines().collect();
    let shown = lines[lines.len().saturating_sub(OUTPUT_LINES)..].join("\n");
    let text = if shown.trim().is_empty() { "It printed nothing.".to_string() } else { shown };
    let code = styled(Role { mono: true, ..Role::SECONDARY }, t.text2).w_full().min_w_0().whitespace_normal().line_height(gpui::relative(1.5)).child(text);
    let block = div().debug_selector(|| "check-run-output".into()).w_full().px(u(sp_7)).py(u(sp_6)).bg(t.fill).child(code);
    if last { block } else { block.border_b(nova_kit::units::hair(0.5)).border_color(t.hairline) }
}

/// R10m: the Checks card's last row: a plus, the command field and Add (Enter adds too), then More options for the
/// sheet. One row, quiet text buttons, no pill.
fn quick_row(api: Option<&Arc<Api>>, more: Button, cx: &mut App) -> Div {
    let field = match state(cx).quick.clone() {
        Some(f) => f,
        None => {
            let f = field("A command, such as npm test", String::new(), cx);
            let api2 = api.cloned();
            // Enter runs inside the field's own update: the add (which empties the field) runs after it.
            f.update(cx, |f, _| {
                f.on_submit(move |_, _, cx| {
                    let api3 = api2.clone();
                    cx.defer(move |cx| add_quick(api3.as_ref(), cx));
                })
            });
            state(cx).quick = Some(f.clone());
            f
        }
    };
    let t = cx.theme().clone();
    let api2 = api.cloned();
    let add = Button::setting("check-quick-add", "Add", ButtonKind::Text).icon("plus").on_click(move |_, _, cx| add_quick(api2.as_ref(), cx));
    div()
        .debug_selector(|| "check-quick".into())
        .h(u(super::ui::ADD_ROW_H))
        .px(u(super::ui::ROW_PAD))
        .flex()
        .items_center()
        .gap(u(sp_6))
        .child(nova_kit::icons::icon("plus", 14., t.text3))
        .child(div().flex_1().min_w_0().debug_selector(|| "check-quick-field".into()).child(field))
        .child(div().debug_selector(|| "check-quick-add".into()).child(add))
        .child(div().debug_selector(|| "check-more".into()).child(more))
}

/// The page's head: Security's title and its tabs, Before a Pilot merges picked (Checks folded into Security).
fn head_column(head: Option<AnyElement>, cx: &App) -> Div {
    column("Security", head, cx).child(lead(super::system::security_tabs(true)))
}

pub fn page(arg: &str, window: &mut Window, cx: &mut App) -> Div {
    let api = nova_data::api(cx);
    let now = nova_data::now_ms();
    let data = match &api {
        Some(api) => {
            if state(cx).data.is_none() || state(cx).stale {
                load(api, cx);
            }
            state(cx).data.clone()
        }
        None => Some(sample(now)),
    };
    let Some(data) = data else { return head_column(None, cx) };
    let Some(project) = data.project.clone() else {
        let empty = nova_kit::controls::empty_state(glyph("check-square", "check"), "Checks run in a project. Start a thread in a folder first.", None::<Button>, cx);
        return head_column(None, cx).child(gap(super::ui::CARD_GAP, div().h(u(EMPTY_H)).debug_selector(|| "checks-empty".into()).child(empty)));
    };
    // The scenes' `checks/output` opens the failed run; a person opens one with a press.
    let (running, open_run) = (state(cx).running.clone(), state(cx).open_run.or((api.is_none() && arg == "output").then_some(2)));
    let t = cx.theme().clone();

    // R10m: no Add pill in the header; the Checks card's last row adds a check in one step, and its More options opens
    // the sheet with every part of a check.
    let more = Button::setting("check-more", "More options", ButtonKind::Text);
    let more = {
        let (api, project) = (api.clone(), project.clone());
        more.on_click(move |_, w, cx| sheet(api.clone(), project.clone(), None, w, cx))
    };
    // The scenes' `checks/add`: the sheet opens once the page is drawn.
    if api.is_none() && arg == "add" && !std::mem::replace(&mut state(cx).staged, true) {
        let project = project.clone();
        window.defer(cx, move |w, cx| sheet(None, project, None, w, cx));
    }
    let name_of = |path: &str| data.projects.iter().find(|p| p.0 == path).map(|p| p.1.clone()).unwrap_or_else(|| path.to_string());
    let picker = (data.projects.len() > 1).then(|| {
        let (names, paths): (Vec<SharedString>, Vec<(String, String)>) = (data.projects.iter().map(|p| p.1.clone().into()).collect(), data.projects.clone());
        let pick = choice_of("checks-project", name_of(&project), names).on_pick(move |name, _, cx| {
            if let Some(p) = paths.iter().find(|p| p.1 == name.as_ref()) {
                (state(cx).project, state(cx).open_run) = (Some(p.0.clone()), None);
                reload(cx);
            }
        });
        div().debug_selector(|| "checks-project".into()).child(pick)
    });
    let head = picker.map(|p| div().flex().items_center().gap(u(sp_6)).child(p).into_any_element());
    let mut col = head_column(head, cx);

    // The checks.
    col = col.child(gap(super::ui::CARD_GAP, label(ABOUT, Role::BODY, t.text2).w_full().min_w_0().whitespace_normal().debug_selector(|| "checks-about".into())));
    let mut checks = open_section("Checks", None, cx);
    // No checks: the section's quick add row alone (walk r6: no empty-state filler); the handle marks it.
    if data.gates.is_empty() {
        checks = checks.debug_selector(|| "checks-none".into());
    }
    let count = data.gates.len();
    for (i, g) in data.gates.iter().enumerate() {
        let last_run = data.runs.iter().find(|r| r.gate_id == g.id);
        let mut r = row(ElementId::Name(format!("check-{}", g.id).into()), g.name.clone()).flush().sub(format!("{}, {}", when(g), g.command));
        if let Some(run) = last_run {
            let ink = if run.outcome == "pass" { t.text3 } else { t.bad_text };
            let said = format!("{} {}", outcome(run), nova_kit::platform::ago(minutes_since(run.at, now)).to_lowercase());
            let sel = format!("check-last-{i}");
            r = r.right(div().debug_selector(move || sel).child(label(said, Role::CAPTION, ink).whitespace_nowrap()));
        }
        let run_sel = format!("check-run-{i}");
        let run = match running.as_deref() == Some(g.id.as_str()) {
            true => label("Running\u{2026}", Role::CAPTION, t.text3).whitespace_nowrap().into_any_element(),
            false => {
                let b = Button::setting(ElementId::Name(run_sel.clone().into()), "Run", ButtonKind::Text).icon("play");
                match &api {
                    Some(api) => {
                        let (api, gate, project) = (api.clone(), g.clone(), project.clone());
                        b.on_click(move |_, _, cx| run_now(&api, &gate, project.clone(), cx)).into_any_element()
                    }
                    None => b.into_any_element(),
                }
            }
        };
        r = r.right(div().debug_selector(move || run_sel).child(run));
        let sw = Toggle::new(ElementId::Name(format!("check-sw-{}", g.id).into()), g.enabled);
        let sw = match &api {
            Some(api) => {
                let (api, gate, project) = (api.clone(), g.clone(), project.clone());
                sw.on_change(move |on, _, cx| set_enabled(&api, &gate, on, project.clone(), cx))
            }
            None => sw,
        };
        let sw_sel = format!("check-sw-{i}");
        // The quick add row is the card's last; no check row is.
        let _ = count;
        r = r.right(div().debug_selector(move || sw_sel).child(sw)).last(false);
        if let Some(api) = &api {
            let (api, gate, project) = (api.clone(), g.clone(), project.clone());
            r = r.on_click(move |_, w, cx| sheet(Some(api.clone()), project.clone(), Some(gate.clone()), w, cx));
        }
        let sel = format!("check-row-{i}");
        checks = checks.child(div().debug_selector(move || sel).child(r));
    }
    checks = checks.child(quick_row(api.as_ref(), more, cx));
    col = col.child(gap(SECTION_GAP, checks));

    // What the project's own files name and the page has not: each added with one press, or all at once.
    if !data.suggested.is_empty() {
        let n = data.suggested.len();
        let all = (n > 1).then(|| {
            let b = Button::setting("check-suggest-all", "Add all", ButtonKind::Text).icon("plus");
            let b = match &api {
                Some(api) => {
                    let (api, picked, project) = (api.clone(), data.suggested.clone(), project.clone());
                    b.on_click(move |_, _, cx| add_suggested(&api, picked.clone(), project.clone(), cx))
                }
                None => b,
            };
            div().debug_selector(|| "check-suggest-all".into()).child(b).into_any_element()
        });
        let mut found = open_section(format!("Suggested from {}", name_of(&project)), all, cx).debug_selector(|| "checks-suggested".into());
        for (i, s) in data.suggested.iter().enumerate() {
            let add_sel = format!("check-suggest-add-{i}");
            let b = Button::setting(ElementId::Name(add_sel.clone().into()), "Add", ButtonKind::Text).icon("plus");
            let b = match &api {
                Some(api) => {
                    let (api, picked, project) = (api.clone(), s.clone(), project.clone());
                    b.on_click(move |_, _, cx| add_suggested(&api, vec![picked.clone()], project.clone(), cx)).into_any_element()
                }
                None => b.into_any_element(),
            };
            let command = label(s.command.clone(), Role { mono: true, ..Role::SECONDARY }, t.text2).whitespace_nowrap();
            let r = row(ElementId::Name(format!("check-suggest-{i}").into()), s.name.clone()).flush()
                .detail_el_at(super::ui::DETAIL_X, command)
                .right(div().debug_selector(move || add_sel).child(b))
                .last(i + 1 == n);
            let sel = format!("check-suggest-{i}");
            found = found.child(div().debug_selector(move || sel).child(r));
        }
        col = col.child(gap(SECTION_GAP, found));
    }

    // The git hooks that run them.
    if let Some(h) = &data.hooks {
        let (line, act) = hook_words(h, data.helper);
        let mut r = row("checks-hooks-row", "Run on push and merge").flush().sub(line).last(true);
        if let Some(install) = act {
            r = r.right(hooks_button(api.as_ref(), &project, h, install));
        }
        col = col.child(gap(super::ui::CARD_GAP, open_section("Git hooks", None, cx).child(div().debug_selector(|| "checks-hooks-row".into()).child(r))));
    }

    // The last runs; a press opens one's output.
    if !data.runs.is_empty() {
        let mut runs = open_section("Recent runs", None, cx);
        let n = data.runs.len();
        for (i, run) in data.runs.iter().enumerate() {
            let (open, last) = (open_run == Some(run.id), i + 1 == n);
            let sha: String = run.sha.chars().take(7).collect();
            let what = match run.event.as_str() {
                "merge" => format!("Merge into {}", run.branch),
                _ => format!("Push to {}", run.branch),
            };
            let from = if run.source == "manual" { ", run from here" } else { "" };
            let sub = if sha.is_empty() { format!("{what}{from}") } else { format!("{what}, {sha}{from}") };
            let ink = if run.outcome == "pass" { t.text2 } else { t.bad_text };
            let took = nova_kit::platform::duration((run.duration_ms / 1000).max(0) as u32);
            let said = label(format!("{}, {took}", outcome(run)), Role::CAPTION, ink).whitespace_nowrap();
            let age = label(nova_kit::platform::ago(minutes_since(run.at, now)), Role::CAPTION, t.text3).whitespace_nowrap();
            let id = run.id;
            let r = row(ElementId::Name(format!("check-run-row-{id}").into()), run.gate_name.clone()).flush().detail_at(super::ui::DETAIL_X, sub).right(said).right(age).tinted(open).last(last && !open).on_click(move |_, w, cx| {
                let st = state(cx);
                st.open_run = if st.open_run == Some(id) { None } else { Some(id) };
                w.refresh();
            });
            let sel = format!("check-run-row-{i}");
            runs = runs.child(div().debug_selector(move || sel).child(r));
            if open {
                runs = runs.child(output_block(run, last, cx));
            }
        }
        col = col.child(gap(super::ui::CARD_GAP, runs));
    }
    col
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use nova_shell::{Chrome, Route};

    fn gate(event: &str, branch: &str, settle: bool) -> Gate {
        Gate { id: "g".into(), name: "Tests".into(), event: event.into(), branch: branch.into(), command: "npm test".into(), timeout_secs: 120, blocking: true, enabled: true, run_on_settle: settle }
    }

    fn click(cx: &mut VisualTestContext, sel: &'static str) {
        cx.run_until_parked();
        let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
        cx.simulate_click(b.center(), Modifiers::none());
        cx.run_until_parked();
    }

    /// Draws until `done`; a read and a write run off the window's thread. At most 10 s.
    fn until(cx: &mut VisualTestContext, what: &str, done: impl Fn(&mut VisualTestContext) -> bool) {
        for _ in 0..500 {
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            if done(cx) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("never happened: {what}");
    }

    #[test]
    fn a_checks_line_says_when_it_runs() {
        assert_eq!(when(&gate("push", "main", false)), "Push to main");
        assert_eq!(when(&gate("push", "*", false)), "Every push");
        assert_eq!(when(&gate("merge", "release/*", false)), "Merge into release/*");
        assert_eq!(when(&gate("merge", "*", true)), "Every merge and after each turn");
    }

    #[test]
    fn a_suggestion_the_project_already_has_is_not_offered() {
        let s = |n: &str, c: &str| Suggestion { name: n.into(), command: c.into() };
        let all = vec![s("Tests", "npm test"), s("Lint", "npm run lint"), s("Build", "npm run build")];
        let mut has = gate("push", "main", false);
        assert_eq!(unused(all.clone(), std::slice::from_ref(&has)), [all[1].clone(), all[2].clone()], "the same check");
        (has.name, has.command) = ("Style".into(), "npm run lint".into());
        assert_eq!(unused(all.clone(), std::slice::from_ref(&has)), [all[0].clone(), all[2].clone()], "its command under another name");
        (has.name, has.command) = ("tests".into(), "npm test -- --coverage".into());
        assert_eq!(unused(all.clone(), std::slice::from_ref(&has)), [all[1].clone(), all[2].clone()], "a Tests by another command is still Tests");
        assert_eq!(unused(all.clone(), &[]), all);
        assert!(ABOUT.starts_with("A check is a command") && !ABOUT.contains('\u{b7}'), "{ABOUT}");
    }

    #[test]
    fn the_hooks_row_says_where_they_stand_and_offers_the_one_thing_to_do() {
        let h = |is_repo, installed, foreign: &[&str]| HookStatus { is_repo, installed, bounded: true, foreign: foreign.iter().map(|s| s.to_string()).collect(), hooks_dir: String::new(), files: vec![] };
        assert_eq!(hook_words(&h(false, false, &[]), true).1, None, "nothing to install outside a repository");
        assert_eq!(hook_words(&h(true, true, &[]), true), ("Installed.".to_string(), Some(false)));
        let (line, act) = hook_words(&h(true, false, &["pre-push"]), true);
        assert_eq!(act, Some(true));
        assert!(line.starts_with("Not installed") && line.contains("pre-push is another tool's"), "{line}");
        // A build without the helper the hooks call: Install would only be refused, so the row does not offer it.
        let (line, act) = hook_words(&h(true, false, &[]), false);
        assert_eq!((act, line.as_str()), (None, "Not in this build: checks run from Run and after a turn."));
        assert_eq!(hook_words(&h(true, true, &[]), false).1, Some(false), "hooks that are in can still be removed");
    }

    /// The sample page (scene 628): the three checks as rows with Run and a switch each, the hooks
    /// row, the runs, and a failed run's output opening under its own row.
    #[gpui::test]
    fn the_sample_lists_checks_hooks_and_runs_and_a_run_opens_its_output(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("checks".into()), Chrome::Mac));
        cx.run_until_parked();
        let rows: Vec<_> = ["check-row-0", "check-row-1", "check-row-2"].into_iter().map(|s| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s}"))).collect();
        assert!(rows.windows(2).all(|w| w[1].top() >= w[0].bottom()), "one row per check: {rows:?}");
        for (i, row) in rows.iter().enumerate() {
            let (run, sw) = (cx.debug_bounds(format!("check-run-{i}").leak()).expect("Run"), cx.debug_bounds(format!("check-sw-{i}").leak()).expect("its switch"));
            assert!(run.right() <= sw.left() && sw.right() <= row.right() && run.top() >= row.top() && run.bottom() <= row.bottom(), "Run then the switch, in the row: {run:?} {sw:?} {row:?}");
        }
        // Contract change (R10m, review 10): no Add pill in the header; the card's last row adds a check, under the rows.
        assert!(cx.debug_bounds("check-last-0").is_some() && cx.debug_bounds("check-add").is_none() && cx.debug_bounds("checks-project").is_some());
        let quick = cx.debug_bounds("check-quick").expect("the quick add row");
        // Contract change (owner, walk Nov 29 17:13: "more room per row"): the add row is a one-line row, now 52.
        assert!(quick.top() >= rows[2].bottom() - gpui::px(1.) && quick.size.height == gpui::px(super::super::ui::ONE_LINE_H), "the card's last row: {quick:?}");
        let hooks = cx.debug_bounds("checks-hooks-row").expect("the hooks row");
        assert!(hooks.top() >= rows[2].bottom(), "under the checks");
        let about = cx.debug_bounds("checks-about").expect("the page says what a check is");
        assert!(about.bottom() <= rows[0].top(), "the line sits above the checks: {about:?} {:?}", rows[0]);
        assert!(about.right() <= rows[0].right() + gpui::px(1.), "the line stays in the column: {about:?} {:?}", rows[0]);
        let offered = cx.debug_bounds("check-suggest-0").expect("the sample project's typecheck script is offered");
        assert!(offered.top() >= rows[2].bottom() && hooks.top() >= offered.bottom(), "under the checks, above the hooks: {offered:?}");
        let add = cx.debug_bounds("check-suggest-add-0").expect("its Add");
        assert!(add.right() <= offered.right() && add.top() >= offered.top() && add.bottom() <= offered.bottom(), "Add in its row: {add:?} {offered:?}");
        assert!(cx.debug_bounds("check-suggest-1").is_none() && cx.debug_bounds("check-suggest-all").is_none(), "one suggestion: no Add all");
        // A suggestion's command and a run's push sit in one column down the page, as Settings' other lists.
        let (command, pushed) = (cx.debug_bounds("check-suggest-0-detail").expect("the command's column"), cx.debug_bounds("check-run-row-4-detail").expect("a run's detail"));
        assert!((command.left() - pushed.left()).abs() < gpui::px(0.5), "one column: {command:?} {pushed:?}");
        // Contract change (owner, walk Nov 29 17:13: "more room per row"): a one-line row is ONE_LINE_H, now 52.
        assert_eq!(cx.debug_bounds("check-run-row-4").expect("the run's row").size.height, gpui::px(super::super::ui::ONE_LINE_H), "a run is one line");
        assert!(cx.debug_bounds("check-run-output").is_none(), "no output until a run is pressed");
        click(cx, "check-run-row-2");
        let (out, row) = (cx.debug_bounds("check-run-output").expect("the output opens"), cx.debug_bounds("check-run-row-2").unwrap());
        assert!(out.top() >= row.bottom() - gpui::px(1.) && out.top() <= row.bottom() + gpui::px(1.), "right under its row: {out:?} {row:?}");
        click(cx, "check-run-row-2");
        assert!(cx.debug_bounds("check-run-output").is_none(), "a second press closes it");
        // Contract change (Settings condensation, slice 2): Checks is Security's second tab, not a rail row of its own.
        assert!(!crate::pages::settings::GROUPS.iter().flat_map(|(_, rows)| rows.iter()).any(|r| r.0 == "checks"), "Checks left the rail");
        assert!(cx.debug_bounds("security-tabs").is_some(), "the page wears Security's tabs");
        // More options opens the sheet with every part of a check; On merge has no push to stop, so that switch goes.
        cx.update(|_, cx| overlays::settle(cx));
        click(cx, "check-more");
        assert!(cx.update(|_, cx| overlays::is_open(SHEET, cx)), "More options opens the sheet");
        for part in ["check-name", "check-command", "check-event", "check-branch", "check-limit", "check-blocking", "check-settle", "check-save", "check-cancel"] {
            assert!(cx.debug_bounds(part).is_some(), "{part} is in the sheet");
        }
        assert!(cx.debug_bounds("check-delete").is_none(), "a new check has nothing to delete");
        click(cx, "check-event-seg1");
        assert!(cx.debug_bounds("check-blocking").is_none() && cx.debug_bounds("check-settle").is_some(), "On merge: nothing to stop");
        click(cx, "check-cancel");
        assert!(!cx.update(|_, cx| overlays::is_open(SHEET, cx)), "Cancel closes it");
    }

    #[test]
    fn a_quick_checks_name_is_its_commands_last_word() {
        assert_eq!(check_name("npm run lint"), "Lint");
        assert_eq!(check_name("cargo test"), "Test");
        assert_eq!(check_name("pytest -q"), "Pytest");
        assert_eq!(check_name("python -m mypy src/app"), "App");
        assert_eq!(check_name("npm"), "npm", "every word a runner: the command itself");
    }

    /// R10m: on a person's data, a check is added in one step: the command typed in the card's last row and Add.
    #[gpui::test]
    fn a_check_is_added_in_one_row(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("settings-checks-quick");
        let dir = booted.paths.data.join("quick-project");
        std::fs::create_dir_all(&dir).unwrap();
        cx.update(|cx| nova_data::install(booted, cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let path = dir.display().to_string();
        nova_data::seq_shell::rt::block_on(api.project_add("quick-project".into(), "site".into(), path.clone())).unwrap();
        cx.update(|cx| *state(cx) = State::default());
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("checks".into()), Chrome::Mac));
        until(cx, "the page reads the project", |cx| cx.debug_bounds("checks-none").is_some());
        click(cx, "check-quick-field");
        cx.simulate_input("npm run lint");
        click(cx, "check-quick-add");
        until(cx, "the check is saved and listed", |cx| cx.debug_bounds("check-row-0").is_some());
        let saved = api.gates_list(Some(path.clone())).unwrap();
        assert_eq!((saved.len(), saved[0].name.as_str(), saved[0].command.as_str(), saved[0].event.as_str()), (1, "Lint", "npm run lint", "push"));
        assert!(!cx.update(|_, cx| overlays::is_open(SHEET, cx)), "no sheet: one step");
        let field = cx.update(|_, cx| state(cx).quick.clone().unwrap());
        assert_eq!(cx.update(|_, cx| field.read(cx).text().to_string()), "", "the field empties for the next");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// On a person's data, end to end against the back end: a project with no checks says so; Add saves a check
    /// (`gate_put`) and its row appears; Run runs its command in the project's folder (`gate_run_now`), the row says
    /// how it went and the run is listed (`gate_runs`); the switch turns it off; the sheet's Delete removes it
    /// (`gate_delete`).
    #[gpui::test]
    fn a_check_is_added_run_switched_off_and_deleted_from_the_page(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("settings-checks");
        let dir = booted.paths.data.join("checks-project");
        std::fs::create_dir_all(&dir).unwrap();
        cx.update(|cx| nova_data::install(booted, cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let path = dir.display().to_string();
        nova_data::seq_shell::rt::block_on(api.project_add("checks-project".into(), "site".into(), path.clone())).unwrap();
        cx.update(|cx| *state(cx) = State::default());
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("checks".into()), Chrome::Mac));
        until(cx, "the page reads the project", |cx| cx.debug_bounds("checks-none").is_some());
        assert!(cx.debug_bounds("checks-project").is_none(), "one project: no picker");

        cx.update(|_, cx| overlays::settle(cx));
        click(cx, "check-more");
        assert!(cx.update(|_, cx| overlays::is_open(SHEET, cx)), "More options opens the sheet");
        cx.simulate_input("Echo");
        click(cx, "check-command");
        cx.simulate_input("echo checked");
        click(cx, "check-save");
        until(cx, "the check is saved and listed", |cx| cx.debug_bounds("check-row-0").is_some());
        assert!(!cx.update(|_, cx| overlays::is_open(SHEET, cx)), "the sheet closed");
        let saved = api.gates_list(Some(path.clone())).unwrap();
        assert_eq!((saved.len(), saved[0].name.as_str(), saved[0].command.as_str(), saved[0].event.as_str(), saved[0].branch.as_str()), (1, "Echo", "echo checked", "push", "main"));

        click(cx, "check-run-0");
        until(cx, "the run is listed", |cx| cx.debug_bounds("check-run-row-0").is_some() && cx.debug_bounds("check-last-0").is_some());
        let runs = nova_data::seq_shell::rt::block_on(api.gate_runs(Some(5), Some(path.clone()))).unwrap();
        assert_eq!((runs.len(), runs[0].outcome.as_str(), runs[0].source.as_str()), (1, "pass", "manual"));
        assert!(runs[0].output.contains("checked"), "the command ran in the project: {:?}", runs[0].output);

        click(cx, "check-sw-0");
        until(cx, "the switch is saved", |_| api.gates_list(Some(path.clone())).unwrap().first().is_some_and(|g| !g.enabled));

        cx.update(|_, cx| overlays::settle(cx));
        // The row, left of its controls: the sheet that edits it.
        let row = cx.debug_bounds("check-row-0").unwrap();
        cx.simulate_click(gpui::point(row.left() + gpui::px(40.), row.center().y), Modifiers::none());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| overlays::is_open(SHEET, cx)), "the row opens its sheet");
        click(cx, "check-delete");
        until(cx, "the check is gone", |cx| cx.debug_bounds("checks-none").is_some());
        assert!(api.gates_list(Some(path)).unwrap().is_empty(), "removed from the store");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// On a person's data, against the back end: a project whose `package.json` has test, lint and build scripts is
    /// offered all three under "Suggested from" its name; Add saves one as a check with the sheet's defaults and it
    /// moves up into the checks; Add all saves the rest. Nothing is run.
    #[gpui::test]
    fn a_projects_own_scripts_are_offered_and_added_with_one_press(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("settings-checks-suggest");
        let dir = booted.paths.data.join("suggest-project");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("package.json"), r#"{"scripts":{"test":"vitest run","lint":"eslint .","build":"vite build","dev":"vite"}}"#).unwrap();
        cx.update(|cx| nova_data::install(booted, cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let path = dir.display().to_string();
        nova_data::seq_shell::rt::block_on(api.project_add("suggest-project".into(), "shop".into(), path.clone())).unwrap();
        cx.update(|cx| *state(cx) = State::default());
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("checks".into()), Chrome::Mac));
        until(cx, "the suggestions are read", |cx| cx.debug_bounds("check-suggest-2").is_some());
        assert!(cx.debug_bounds("check-suggest-3").is_none(), "dev is not a check");
        assert!(cx.debug_bounds("checks-none").is_some() && cx.debug_bounds("check-suggest-all").is_some());
        assert!(cx.debug_bounds("section-head-Suggested from shop").is_some(), "the section names the project");

        click(cx, "check-suggest-add-0");
        until(cx, "Tests is saved and listed", |cx| cx.debug_bounds("check-row-0").is_some() && cx.debug_bounds("check-suggest-2").is_none());
        let saved = api.gates_list(Some(path.clone())).unwrap();
        let g = &saved[0];
        assert_eq!(
            (saved.len(), g.name.as_str(), g.command.as_str(), g.event.as_str(), g.branch.as_str(), g.timeout_secs, g.blocking, g.enabled, g.run_on_settle),
            (1, "Tests", "npm test", "push", BRANCH, TIMEOUT, true, true, false),
            "the sheet's defaults"
        );

        click(cx, "check-suggest-all");
        until(cx, "the rest are saved", |cx| cx.debug_bounds("check-row-2").is_some() && cx.debug_bounds("checks-suggested").is_none());
        let mut have: Vec<(String, String)> = api.gates_list(Some(path.clone())).unwrap().into_iter().map(|g| (g.name, g.command)).collect();
        have.sort();
        let want = [("Build", "npm run build"), ("Lint", "npm run lint"), ("Tests", "npm test")].map(|(a, b)| (a.to_string(), b.to_string()));
        assert_eq!(have, want);
        assert!(nova_data::seq_shell::rt::block_on(api.gate_runs(Some(5), Some(path))).unwrap().is_empty(), "adding runs nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The git hooks row, against the back end in a throwaway repository. This test build has no `seqd` helper beside
    /// it, so the back end would refuse an install: the row reads that (`Api::gate_hook_helper`) and offers no Install,
    /// and nothing is written into the repository's hooks.
    #[gpui::test]
    fn a_build_without_the_hook_helper_offers_no_install(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("settings-checks-hooks");
        let dir = booted.paths.data.join("checks-repo");
        std::fs::create_dir_all(&dir).unwrap();
        let made = std::process::Command::new("git").arg("init").arg("-q").current_dir(&dir).status().expect("git runs");
        assert!(made.success(), "the specimen is a repository");
        cx.update(|cx| nova_data::install(booted, cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let path = dir.display().to_string();
        nova_data::seq_shell::rt::block_on(api.project_add("checks-repo".into(), "repo".into(), path.clone())).unwrap();
        cx.update(|cx| *state(cx) = State::default());
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("checks".into()), Chrome::Mac));
        until(cx, "the hooks row is drawn", |cx| cx.debug_bounds("checks-hooks-row").is_some());
        let status = nova_data::seq_shell::rt::block_on(Api::gate_hook_status(Some(path))).unwrap();
        assert!(status.is_repo && !status.installed, "a repository with no hooks of ours: {status:?}");
        assert!(!Api::gate_hook_helper(), "the test build ships no helper");
        assert!(cx.debug_bounds("checks-hooks").is_none(), "so the row offers no Install");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Settings condensation, slice 2: Security's tabs move between access (privacy) and the checks a Pilot's work passes
    /// before it merges, and both light Security on the rail.
    #[gpui::test]
    fn security_tabs_move_between_access_and_the_checks(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("privacy".into()), Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("security-tabs").is_some(), "Security draws its tabs");
        assert!(cx.debug_bounds("checks-about").is_none(), "Access first");
        click(cx, "security-tabs-seg1");
        assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::SettingsPage("checks".into()), "the second tab opens the checks");
        assert!(cx.debug_bounds("checks-about").is_some(), "the checks draw under the tabs");
        assert!(cx.debug_bounds("settings-nav-privacy-label").is_some() && cx.debug_bounds("settings-nav-checks-label").is_none(), "one Security row on the rail");
        click(cx, "security-tabs-seg0");
        assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::SettingsPage("privacy".into()));
    }
}
