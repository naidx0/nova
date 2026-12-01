//! 627 "Set up with a Pilot" as a real conversation (T44) and the one-click "Bring my setup" (T85).
//!
//! On the person's data the screen is a direct thread with a default Pilot, Setup (the Lead's mark), that runs
//! on the default model through the normal turn path: its instructions are the setup brief, so every turn walks setup
//! in order (agents to bring, tools, devices, a first Pilot). Each step ends with the kit's question card, stored in
//! the thread as a `question` event (`chat::real::Builder::event`), so a reopened thread asks the same thing; picking a
//! pill records the choice (`setup.choice.<step>`) and the next turn asks the next step. Picking an agent brings its
//! setup through the core import (`sequence_core::setup_import::apply::run`): progress rows, then a summary card, or
//! the kit's error card with one line and a Retry pill.

use nova_data::sequence_core::{self as core, setup_import::apply, Store};
use nova_data::Api;
use std::path::{Path, PathBuf};

/// The default Pilot's name.
pub const NAME: &str = "Setup";
/// Where the setup thread's id is kept.
const THREAD_KEY: &str = "setup.thread";
/// A question card's tag for a setup step (the card's `other`), and the Retry on a failed bring.
pub const TAG: &str = "setup:";
pub const RETRY: &str = "bring:retry";
pub const SKIP: &str = "Skip";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Agents,
    Tools,
    Devices,
    Pilot,
}

impl Step {
    pub const ALL: [Step; 4] = [Step::Agents, Step::Tools, Step::Devices, Step::Pilot];
    pub fn key(self) -> &'static str {
        match self {
            Step::Agents => "agents",
            Step::Tools => "tools",
            Step::Devices => "devices",
            Step::Pilot => "pilot",
        }
    }
    pub fn parse(s: &str) -> Option<Step> {
        Step::ALL.into_iter().find(|x| x.key() == s)
    }
}

/// The other agents' folders the import reads, by name: (name, folder under home, core source).
const SOURCES: [(&str, &str, Option<core::setup_import::Source>); 3] = [
    ("Claude Code", ".claude", Some(core::setup_import::Source::Claude)),
    ("Codex", ".codex", Some(core::setup_import::Source::Codex)),
    ("Cursor", ".cursor", None),
];

/// The home folder the import reads; a test sets its own ([`Home`]).
pub struct Home(pub PathBuf);
impl gpui::Global for Home {}

/// The folder a bring links to the workspace when it has none (rules and skills are kept per folder): the default one,
/// or the test home's.
pub fn folder(cx: &gpui::App) -> Option<PathBuf> {
    match cx.try_global::<Home>() {
        Some(h) => Some(h.0.join(nova_data::DEFAULT_FOLDER_NAME)),
        None => nova_data::default_folder().map(PathBuf::from),
    }
}

pub fn home(cx: &gpui::App) -> PathBuf {
    cx.try_global::<Home>().map(|h| h.0.clone()).or_else(|| std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)).unwrap_or_default()
}

/// The agents whose setup is on this computer (what Import found), in a fixed order.
pub fn found(home: &Path) -> Vec<&'static str> {
    SOURCES.iter().filter(|s| home.join(s.1).is_dir()).map(|s| s.0).collect()
}

/// The setup brief: the Pilot's instructions (the core keeps them to 600 characters).
pub fn brief(found: &[&str]) -> String {
    let agents = if found.is_empty() { "none".to_string() } else { found.join(", ") };
    let s = format!(
        "You are Setup. Walk the person through setting up Sequence, one step per reply, in this order: 1) which agents \
         to bring a setup from (found here: {agents}); 2) which tools to connect (Settings > Providers); 3) which devices \
         Pilots run on (this PC plus any paired); 4) offer to create a first Pilot. Keep each reply to two short \
         sentences. The app shows the step's choices as a card under your reply; do not list them yourself."
    );
    s.chars().take(600).collect()
}

/// A step's card: its title and two to four pills.
pub fn question(step: Step, found: &[&str], providers: &[String], devices: &[String]) -> (String, Vec<String>) {
    let with_skip = |mut v: Vec<String>, last: &str| {
        v.truncate(3);
        v.push(last.to_string());
        v
    };
    match step {
        Step::Agents => ("Which agents should I bring your setup from?".into(), with_skip(found.iter().map(|s| s.to_string()).collect(), SKIP)),
        Step::Tools => ("Which tools should your Pilots use?".into(), with_skip(providers.to_vec(), SKIP)),
        Step::Devices => {
            let mut v = vec!["This PC".to_string()];
            v.extend(devices.iter().take(2).cloned());
            ("Which computers should Pilots run on?".into(), with_skip(v, "Add one later"))
        }
        Step::Pilot => ("Shall I create your first Pilot?".into(), vec!["Create a Pilot".into(), "Not now".into()]),
    }
}

fn kv(s: &Store, key: &str) -> Option<String> {
    s.kv(key).ok().flatten()
}

/// The step the person has not answered yet, or `None` when setup is done.
pub fn next_step(s: &Store) -> Option<Step> {
    Step::ALL.into_iter().find(|st| kv(s, &format!("setup.choice.{}", st.key())).is_none())
}

/// The setup thread's id, when there is one.
pub fn thread(s: &Store) -> Option<i64> {
    kv(s, THREAD_KEY).and_then(|v| v.parse().ok())
}

/// The agent programs on this computer, by name (read before the store is locked: the Api locks it too).
fn providers(api: &Api) -> Vec<String> {
    crate::chat::real::agents_here(api).into_iter().map(|a| a.1).collect()
}

fn post_question(s: &Store, id: i64, step: Step, home: &Path, providers: &[String]) -> Result<(), String> {
    let devices: Vec<String> = s.teammates().unwrap_or_default().into_iter().filter_map(|t| t.device.map(|d| d.name)).collect();
    let (title, options) = question(step, &found(home), providers, &devices);
    let body = serde_json::json!({ "type": "question", "title": title, "options": options, "tag": format!("{TAG}{}", step.key()) });
    s.add_message(id, "assistant", "question", &body.to_string()).map(|_| ()).map_err(|e| e.to_string())
}

/// Opens setup: the Setup Pilot (made once, its brief refreshed with what is found now) and its direct thread, which
/// starts with the Pilot's first line and the agents card. Returns the Pilot's id (the thread's key is `dm:<id>`).
pub fn open(api: &Api, home: &Path) -> Result<String, String> {
    let brief = brief(&found(home));
    let mate = match api.teammates_list(None).map_err(|e| e.to_string())?.into_iter().find(|t| t.name == NAME && t.device.is_none()) {
        Some(m) => m,
        None => {
            let draft = core::teammates::Draft { name: NAME.into(), agent: default_agent(api), ..Default::default() };
            api.teammate_save(draft, None, None).map_err(|e| e.to_string())?
        }
    };
    let mut mate = mate;
    mate.pilot.instructions = Some(brief);
    mate.pilot.mark = Some(core::pilots::Mark { family: "lines".into(), lines: 3, angle: -45, seed: 0x5e5e_a2c4, colour: None });
    let id = api.teammate_dm(mate.id.clone(), None).map_err(|e| e.to_string())?["thread_id"].as_i64().ok_or("Setup has no thread.")?;
    let empty = api.thread_messages(id, Some(1), None).map(|m| m.is_empty()).unwrap_or(true);
    let providers = providers(api);
    let s = api.store.lock().map_err(|_| "The store is busy.".to_string())?;
    s.put_teammate(&mate).map_err(|e| e.to_string())?;
    s.set_kv(THREAD_KEY, &id.to_string()).map_err(|e| e.to_string())?;
    if empty {
        s.add_message(id, "assistant", "text", "Hi, I am Setup. I will bring what you already use, then connect your tools and computers.")
            .map_err(|e| e.to_string())?;
        post_question(&s, id, next_step(&s).unwrap_or(Step::Agents), home, &providers)?;
    }
    Ok(mate.id)
}

/// The agent the default model runs on (Settings > General), else Claude Code.
fn default_agent(api: &Api) -> String {
    let s = api.store.lock().ok();
    s.and_then(|s| s.app_settings(None).ok()).and_then(|a| a.values["default_model"]["provider"].as_str().map(str::to_string)).unwrap_or_else(|| "claude".into())
}

/// A pill picked on a setup card: the choice is recorded. `false` for a card that is not setup's.
pub fn answered(s: &Store, tag: &str, answer: &str) -> bool {
    let Some(step) = tag.strip_prefix(TAG).and_then(Step::parse) else { return tag == RETRY };
    let _ = s.set_kv(&format!("setup.choice.{}", step.key()), answer);
    if step == Step::Agents {
        let _ = s.set_kv("setup.bring", answer);
    }
    true
}

/// After a Pilot turn in the setup thread: an agent picked and not yet brought is brought (its summary or error
/// card), then the next step's card. Returns whether anything was added.
pub fn after_turn(api: &Api, id: i64, home: &Path, data: &Path, folder: Option<&Path>) -> bool {
    let providers = providers(api);
    let Ok(s) = api.store.lock() else { return false };
    if thread(&s) != Some(id) {
        return false;
    }
    let mut added = false;
    if let Some(name) = kv(&s, "setup.bring").filter(|n| n != SKIP) {
        let _ = s.set_kv("setup.bring", SKIP);
        let body = match bring(&s, data, home, folder, &name, &mut |_| {}) {
            Ok(summary) => serde_json::json!({ "type": "bring", "rows": summary.rows, "line": summary.line }),
            Err(line) => {
                // Retry brings the same agent again on the next turn.
                let _ = s.set_kv("setup.retry", &name);
                serde_json::json!({ "type": "bring_error", "title": "Could not bring your setup", "line": line, "tag": RETRY })
            }
        };
        added |= s.add_message(id, "assistant", "bring", &body.to_string()).is_ok();
        if body["type"] == "bring_error" {
            return added;
        }
    }
    if let Some(step) = next_step(&s) {
        added |= post_question(&s, id, step, home, &providers).is_ok();
    }
    added
}

/// Retry on a failed bring: the same agent is brought again after the next turn.
pub fn retry(s: &Store) {
    if let Some(name) = kv(s, "setup.retry") {
        let _ = s.set_kv("setup.bring", &name);
    }
}

/// What a bring did: one row per section ("Rules", "Brought 3"), and the summary line.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub rows: Vec<(String, String)>,
    pub line: String,
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The progress line for a section ("Reading Claude Code: 2 of 4"), the shape the Import page's rows use.
pub fn progress(name: &str, i: usize, n: usize) -> String {
    format!("Reading {name}: {i} of {n}")
}

/// Bring my setup: the core import of `name`'s folder (memory, rules, skills, agents) into the person's first
/// workspace. `step` hears a progress line per section. A missing folder or a refused import is one plain line.
pub fn bring(s: &Store, data: &Path, home: &Path, folder: Option<&Path>, name: &str, step: &mut dyn FnMut(String)) -> Result<Summary, String> {
    let Some((_, dir, source)) = SOURCES.iter().find(|x| x.0 == name) else { return Err(format!("{name} is not an agent Sequence can read.")) };
    let Some(source) = *source else { return Err(format!("{name}'s setup cannot be brought yet.")) };
    let root = apply::source_root(source, home, None);
    debug_assert!(root.ends_with(dir));
    if !root.is_dir() {
        return Err(format!("There is no {dir} folder in your home folder to read."));
    }
    let ws = workspace(s, folder)?;
    let mut notes = Vec::new();
    let sections = ["memory", "instructions", "skills", "agents"];
    let mut rows = Vec::new();
    let mut said = Vec::new();
    for (i, sec) in sections.iter().enumerate() {
        step(progress(name, i + 1, sections.len()));
        let out = apply::run(s, data, source, &root, &ws, &[sec.to_string()], false).map_err(|e| sentence(&e))?;
        let c = match *sec {
            "memory" => out.memory,
            "instructions" => out.instructions,
            "skills" => out.skills,
            _ => out.agents,
        }
        .unwrap_or_default();
        notes.extend(out.notes);
        let n = c.added + c.updated;
        let (one, many, label) = match *sec {
            "memory" => ("memory note", "memory notes", "Memory"),
            "instructions" => ("rule", "rules", "Rules"),
            "skills" => ("skill", "skills", "Skills"),
            _ => ("agent", "agents", "Agents"),
        };
        rows.push((label.to_string(), format!("{} of {} found", n, c.found)));
        if n > 0 {
            said.push(plural(n, one, many));
        }
    }
    let line = match said.len() {
        0 => notes.first().cloned().unwrap_or_else(|| format!("Nothing new to bring from {name}.")),
        _ => format!("Brought {} from {name}.", said.join(", ")),
    };
    Ok(Summary { rows, line })
}

/// Whether `name`'s folder under `home` holds memory or instruction files the core import reads (Claude Code's
/// `CLAUDE.md` and `projects/*/memory/*.md`, Codex's `AGENTS.md` and `memories/*.md`), looked at by name only.
pub fn has_memory(home: &Path, name: &str) -> bool {
    let Some((_, dir, Some(source))) = SOURCES.iter().find(|x| x.0 == name) else { return false };
    let root = home.join(dir);
    let md_in = |d: &Path| std::fs::read_dir(d).map(|r| r.flatten().any(|e| e.path().extension().is_some_and(|x| x == "md"))).unwrap_or(false);
    match source {
        core::setup_import::Source::Claude => {
            root.join("CLAUDE.md").is_file()
                || std::fs::read_dir(root.join("projects")).map(|r| r.flatten().any(|e| md_in(&e.path().join("memory")))).unwrap_or(false)
        }
        core::setup_import::Source::Codex => root.join("AGENTS.md").is_file() || md_in(&root.join("memories")),
    }
}

/// Import everything's memory (owner, walk Nov 29 16:22: "Where is memory?"): `name`'s memory notes and its rules
/// (`CLAUDE.md`, `AGENTS.md`) into the person's first workspace, as [`bring`] does. Answers how many notes came in.
pub fn bring_memory(s: &Store, data: &Path, home: &Path, folder: Option<&Path>, name: &str) -> Result<u64, String> {
    let Some((_, _, Some(source))) = SOURCES.iter().find(|x| x.0 == name) else { return Ok(0) };
    let root = apply::source_root(*source, home, None);
    let ws = workspace(s, folder)?;
    let out = apply::run(s, data, *source, &root, &ws, &["memory".into(), "instructions".into()], false).map_err(|e| sentence(&e))?;
    let n = |c: Option<apply::Counts>| c.map_or(0, |c| c.added + c.updated);
    Ok(n(out.memory) + n(out.instructions))
}

/// The person's first workspace (made when there is none), with `folder` linked when it has no folder of its own: rules
/// and memory are kept per folder.
fn workspace(s: &Store, folder: Option<&Path>) -> Result<core::workspaces::Workspace, String> {
    let mut ws = match s.workspaces(None).map_err(|e| e.to_string())?.into_iter().next() {
        Some(w) => w,
        None => s.create_workspace("Main", "me").map_err(|e| e.to_string())?,
    };
    if let (true, Some(f)) = (apply::exclusive_projects(s, &ws).unwrap_or_default().is_empty(), folder) {
        let _ = std::fs::create_dir_all(f);
        ws = s.workspace_link(&ws.id, "me", core::workspaces::LinkKind::Project, &f.to_string_lossy()).map_err(|e| e.to_string())?;
    }
    Ok(ws)
}

/// A core message as a sentence: a capital first letter and a full stop.
fn sentence(e: &str) -> String {
    let mut c = e.trim().chars();
    let s: String = c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
    if s.ends_with('.') {
        s
    } else {
        format!("{s}.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("nova-setup-{tag}-{}-{}", std::process::id(), nova_data::now_ms()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn write(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    #[test]
    fn found_lists_the_agents_whose_folders_are_here_and_the_card_has_two_to_four_pills() {
        let home = temp("found");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::create_dir_all(home.join(".cursor")).unwrap();
        assert_eq!(found(&home), ["Claude Code", "Cursor"]);
        for st in Step::ALL {
            let (title, pills) = question(st, &["Claude Code", "Codex", "Cursor"], &vec!["Anthropic".to_string(); 5], &vec!["Mac mini".to_string(); 3]);
            assert!(title.ends_with('?'), "{title}");
            assert!((2..=4).contains(&pills.len()), "{st:?}: {pills:?}");
        }
        assert!(brief(&found(&home)).contains("Claude Code, Cursor") && brief(&[]).len() <= 600);
    }

    #[test]
    fn a_fake_source_folder_is_brought_and_the_summary_counts_it_and_a_missing_one_is_one_line() {
        let d = temp("bring");
        let s = Store::open(d.join("sequence.db")).unwrap();
        let home = d.join("home");
        write(&home.join(".claude/CLAUDE.md"), "Use tabs.");
        write(&home.join(".claude/skills/review/SKILL.md"), "---\nname: review\n---\nRead the diff first.\n");
        let mut lines = vec![];
        let sum = bring(&s, &d, &home, Some(&d.join("project")), "Claude Code", &mut |l| lines.push(l)).expect("brought");
        assert_eq!(lines, ["Reading Claude Code: 1 of 4", "Reading Claude Code: 2 of 4", "Reading Claude Code: 3 of 4", "Reading Claude Code: 4 of 4"]);
        assert_eq!(sum.rows[1], ("Rules".to_string(), "1 of 1 found".to_string()), "{sum:?}");
        assert!(sum.line.starts_with("Brought 1 rule") && sum.line.ends_with("from Claude Code."), "{}", sum.line);
        let err = bring(&s, &d, &home, None, "Codex", &mut |_| {}).unwrap_err();
        assert_eq!(err, "There is no .codex folder in your home folder to read.");
        assert!(!err.contains(&*home.to_string_lossy()), "no raw path in the line");
    }

    /// T44 (owner: "a premade screen ... make it a legitimate screen people can talk to"), throwaway store, fake CLI:
    /// opening setup makes the Setup Pilot's thread, its first turn shows the agents card with the found sources as
    /// pills; picking one records the choice, runs a real turn, brings that agent's setup (the summary card) and asks the
    /// next step.
    #[gpui::test]
    fn setup_is_a_real_thread_whose_cards_record_the_choice_and_ask_the_next(cx: &mut gpui::TestAppContext) {
        use crate::chat::data::{self as cdata, Item};
        use crate::chat::view::ThreadView;
        let home = temp("thread");
        write(&home.join(".claude/CLAUDE.md"), "Use tabs.");
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("setup-thread"), cx);
            cx.set_global(Home(home.clone()));
        });
        cx.executor().allow_parking();
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = open(&api, &home).expect("setup opens");
        assert_eq!(open(&api, &home).unwrap(), mate, "one Setup Pilot, found again");
        let key = format!("dm:{mate}");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(cdata::source(cx).thread(&key), cx));
        let card = |v: &ThreadView| {
            v.model.items.iter().enumerate().rev().find_map(|(i, it)| match it {
                Item::PilotLine { question: Some(q), .. } => Some((i, q.other.to_string(), q.options.iter().map(|o| o.0.to_string()).collect::<Vec<_>>())),
                _ => None,
            })
        };
        let (ix, tag, pills) = view.read_with(cx, |v, _| card(v)).expect("the agents card");
        assert_eq!((tag.as_str(), pills.as_slice()), ("setup:agents", ["Claude Code", "Codex", "Skip"].map(String::from).as_slice()));
        view.update(cx, |v, cx| {
            v.answer(ix, 0, cx);
            v.send_answer(ix, cx);
        });
        for _ in 0..600 {
            cx.run_until_parked();
            if view.read_with(cx, |v, _| v.turn.is_idle() && card(v).is_some_and(|c| c.1 == "setup:tools")) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let s = api.store.lock().unwrap();
        assert_eq!(s.kv("setup.choice.agents").unwrap().as_deref(), Some("Claude Code"), "the choice is recorded");
        drop(s);
        view.read_with(cx, |v, _| {
            let items = &v.model.items;
            assert!(items.iter().any(|i| matches!(i, Item::Bubble { .. } | Item::Message { .. })), "the pick is the person's message: {items:?}");
            let summary = items.iter().find_map(|i| match i {
                Item::Status(rows) => rows.last().map(|r| r.1.to_string()),
                _ => None,
            });
            assert_eq!(summary.as_deref(), Some("Brought 1 rule from Claude Code."), "{items:?}");
            assert_eq!(card(v).map(|c| c.1), Some("setup:tools".to_string()), "the next step is asked: {items:?}");
            let agents = items.iter().find_map(|i| match i {
                Item::PilotLine { question: Some(q), .. } if q.other.as_ref() == "setup:agents" => Some(q.picked),
                _ => None,
            });
            assert_eq!(agents, Some(Some(0)), "after the turn's reload the answered card stays answered: {items:?}");
        });
    }

    /// T86 (owner image-6: "the error is super ugly"): a page error is the kit's card (title, one line, Retry), and a
    /// chip whose file is gone says so in one line, the path only in the hover detail.
    #[gpui::test]
    fn a_page_error_is_the_kits_card_and_a_missing_file_is_one_plain_line(cx: &mut gpui::TestAppContext) {
        struct Probe;
        impl gpui::Render for Probe {
            fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                nova_kit::controls::card::error("setup-error", "Could not start setup", "The store is busy.", "Retry", |_, _, _| {}, cx)
            }
        }
        cx.update(nova_kit::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| Probe);
        cx.run_until_parked();
        for sel in ["setup-error-card", "setup-error-line", "setup-error-action"] {
            assert!(cx.debug_bounds(sel).is_some(), "{sel} drawn");
        }
        let path = std::env::temp_dir().join("claude-artifacts").join("logo-palette.html");
        let t = crate::chat::items::missing_file(&path);
        assert_eq!(t.text.as_ref(), "Could not open logo-palette.html: it is not there any more.");
        assert!(!t.text.contains(['/', std::path::MAIN_SEPARATOR]), "no raw path in the line");
        assert_eq!(t.detail.as_deref(), Some(&*path.display().to_string()));
    }
}
