//! The composer's tools from the old app (`app/ui/src/composer-tools.tsx`, `setup.ts` TOOLS, `refs.ts`): the "+" menu's
//! Tools and Skills submenus, and what a picked row puts in the composer.
//!
//! The old app put a token at the cursor (`[[Security]]`, `[[/review]]`) that a mirror layer drew as a chip and the send
//! turned into the words the agent got. The native composer is plain text, so a row inserts those words directly: a
//! tool its request opener (the sentence the old `withTool` sent, which `setupKindOf` recognised), a skill its
//! `/name` (what the agents call a skill).

use gpui::{App, Entity, SharedString, WeakEntity, Window};
use nova_kit::controls::composer::Composer;
use nova_kit::controls::pick_list::PickRow;
use nova_kit::overlays::{Lead, MenuItem};

/// One of the old app's tools (`setup.ts` TOOLS): what it is called, its icon, the hint, and the words it starts a
/// message with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    pub hint: &'static str,
    pub opener: &'static str,
}

/// The tools registry, in the old app's order.
pub const TOOLS: [Tool; 4] = [
    Tool { id: "security", name: "Security", icon: "shield", hint: "Add a gate that checks a push or merge", opener: "Add a gate:" },
    Tool { id: "automation", name: "Routine", icon: "automation", hint: "Run an agent on a schedule or on demand", opener: "Set up a routine:" },
    Tool { id: "research", name: "Research", icon: "search", hint: "Ask several agents one question", opener: "Research:" },
    Tool { id: "testing", name: "Testing", icon: "check-square", hint: "Run the project's checks and show the proof", opener: "Run the checks and show the proof:" },
];

/// Skills the sample screens list (the old app's browser bridge listed two).
pub const SAMPLE_SKILLS: [&str; 14] = [
    "code-review",
    "commit-hygiene",
    "design-review",
    "handoff",
    "migrate-to-builds",
    "perf-check",
    "pr-summary",
    "release-notes",
    "run",
    "security-review",
    "session-protocol",
    "simplify",
    "test-first",
    "web-research",
];

/// The skills the agents read, by the name they call them: the person's skills folder on real data (Sequence's own
/// only once copied there, switched-off ones never); none with nothing connected; samples in scenes and tests.
pub fn skills(cx: &App) -> Vec<SharedString> {
    match nova_data::source(cx) {
        nova_data::Source::Sample => SAMPLE_SKILLS.iter().map(|s| SharedString::from(*s)).collect(),
        nova_data::Source::Empty => Vec::new(),
        nova_data::Source::Real(_) => {
            let Some(home) = cx.try_global::<nova_data::Data>().map(|d| d.paths.home.clone()) else { return Vec::new() };
            skills_in(&home)
        }
    }
}

/// What the skills folder looks like without reading a skill: the folder's own change time and each skill's SKILL.md
/// time and size. A skill added, removed, renamed or edited changes it.
type Stamp = Vec<(String, Option<std::time::SystemTime>, u64)>;

fn stamp(home: &std::path::Path) -> Stamp {
    let folder = home.join(".claude").join("skills");
    let mut out: Stamp = vec![(String::new(), std::fs::metadata(&folder).and_then(|m| m.modified()).ok(), 0)];
    if let Ok(rd) = std::fs::read_dir(&folder) {
        for e in rd.flatten() {
            let m = std::fs::metadata(e.path().join("SKILL.md")).ok();
            out.push((e.file_name().to_string_lossy().into_owned(), m.as_ref().and_then(|m| m.modified().ok()), m.map(|m| m.len()).unwrap_or(0)));
        }
    }
    out.sort();
    out
}

thread_local! {
    /// The last scan per home, with the folder's stamp when it ran ("+" opened on every click used to read every skill).
    static SKILLS: std::cell::RefCell<Vec<(std::path::PathBuf, Stamp, Vec<SharedString>)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// How many times the skills folder was read in full on this thread (a test counts scans per click).
    static SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Full reads of the skills folder so far on this thread.
pub fn skill_scans() -> usize {
    SCANS.with(|s| s.get())
}

/// The enabled skills under `home`, by the name an agent calls each (its `name`, else its folder). Kept per home and
/// read again only when the folder changes.
pub fn skills_in(home: &std::path::Path) -> Vec<SharedString> {
    let now = stamp(home);
    if let Some(hit) = SKILLS.with(|c| c.borrow().iter().find(|(h, s, _)| h == home && *s == now).map(|(_, _, v)| v.clone())) {
        return hit;
    }
    let out = scan_skills(home);
    SKILLS.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|(h, _, _)| h != home);
        c.push((home.to_path_buf(), now, out.clone()));
    });
    out
}

fn scan_skills(home: &std::path::Path) -> Vec<SharedString> {
    SCANS.with(|s| s.set(s.get() + 1));
    let mut out: Vec<SharedString> = Vec::new();
    for s in nova_data::sequence_core::skills::list_skills(None, Some(home)).into_iter().filter(|s| s.enabled) {
        let name = SharedString::from(if s.name.trim().is_empty() { s.dir } else { s.name });
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// What a skill row puts in the composer: its inline token.
pub fn skill_text(name: &str) -> String {
    super::refs::skill_token(name)
}

/// `text` goes in at the composer's cursor as its own word (a space before it when it follows a word, one after it),
/// and the composer takes focus.
pub fn insert(composer: &Entity<Composer>, text: &str, window: &mut Window, cx: &mut App) {
    composer.update(cx, |c, cx| {
        let (before, at) = {
            let a = c.area.read(cx);
            (a.text().to_string(), a.cursor())
        };
        let glue = before[..at.min(before.len())].chars().last().is_some_and(|ch| !ch.is_whitespace());
        let with = format!("{}{text} ", if glue { " " } else { "" });
        c.area.update(cx, |a, cx| a.insert(&with, cx));
        c.focus(window, cx);
        cx.notify();
    });
}

/// One row of a "+" menu list: its id, icon, name, the quiet line after it, the section it sits under, and the words it
/// puts in the composer.
type ListRow = (String, &'static str, SharedString, SharedString, Option<&'static str>, String);

/// A "+" menu row that opens a list beside the menu (the old app's `sub`): the kit's one pick list, one row per
/// [`ListRow`], each putting its text in the composer. A long list scrolls inside its panel.
fn list_item(id: &str, icon: &'static str, label: &str, rows: Vec<ListRow>, tiled: bool, composer: WeakEntity<Composer>, _cx: &mut App) -> MenuItem {
    let texts: Vec<String> = rows.iter().map(|r| r.5.clone()).collect();
    let rows = rows
        .into_iter()
        .map(|(rid, ricon, name, desc, group, _)| {
            let r = PickRow::new(rid, name).lead(ricon).desc(desc);
            let r = if tiled { r.tiled() } else { r };
            match group {
                Some(g) => r.group(g),
                None => r,
            }
        })
        .collect();
    MenuItem::new(id.to_string(), Lead::Icon(icon), label.to_string()).pick_list(format!("composer-{id}"), rows, LIST_W, move |i, window, cx| {
        if let (Some(c), Some(text)) = (composer.upgrade(), texts.get(i)) {
            insert(&c, text, window, cx);
        }
    })
}

/// The "+" menu lists' width (CSS px).
const LIST_W: f32 = 280.0;

/// The Tools and Skills rows of the "+" menu (the old app's `plusItems`: each only where it has something to list).
pub fn menu_items(composer: WeakEntity<Composer>, skills: &[SharedString], cx: &mut App) -> Vec<MenuItem> {
    let mut out = Vec::new();
    // Each goes in as the old app's inline token, drawn in the sent message as a chip (owner, Nov 5 2026).
    let tools = TOOLS.iter().map(|t| (format!("tool-{}", t.id), t.icon, SharedString::from(t.name), SharedString::from(t.hint), None, super::refs::tool_token(t.name))).collect();
    out.push(list_item("tools", nova_kit::icons::TOOLS_ICON, "Tools", tools, true, composer.clone(), cx));
    if !skills.is_empty() {
        let rows = skills.iter().map(|s| (format!("skill-{s}"), "sparkle", s.clone(), SharedString::default(), None, skill_text(s))).collect();
        out.push(list_item("skills", "sparkle", "Skills", rows, true, composer, cx));
    }
    out
}

/// The "+" menu's Commands row (ticket 1043): the composer's slash commands but its skills, each row putting its name
/// in the composer. The workspace's own commands and the built-in ones are two sections of the one list.
pub fn commands_item(composer: WeakEntity<Composer>, commands: &[nova_kit::controls::composer::Command], cx: &mut App) -> MenuItem {
    use nova_kit::controls::composer::CommandKind;
    let rows = commands
        .iter()
        .filter(|c| c.kind != CommandKind::Skill)
        .map(|c| {
            let group = if c.kind == CommandKind::Command { "Commands" } else { "Built in" };
            (format!("cmd-{}", c.name.trim_start_matches('/')), "code", c.name.clone(), c.description.clone(), Some(group), command_text(c))
        })
        .collect();
    list_item("commands", "code", "Commands", rows, false, composer, cx)
}

/// What a Commands row puts in the composer: a workspace command its chip (R10l); a built-in (`/clear`, `/status`) its
/// plain words, which the app itself acts on when sent.
pub fn command_text(c: &nova_kit::controls::composer::Command) -> String {
    use nova_kit::controls::composer::CommandKind;
    match c.kind {
        CommandKind::Command => super::refs::command_token(&c.name),
        _ => c.name.to_string(),
    }
}

/// The workspace's commands the sample screens list.
pub const SAMPLE_COMMANDS: [(&str, &str); 2] = [("review-pr", "Review the open pull request"), ("ship", "Run the checks, then push")];

/// The workspace's own commands, as (name, summary): the markdown files of the person's `.claude/commands` folder on
/// real data; none with nothing connected; samples in scenes and tests.
pub fn workspace_commands(cx: &App) -> Vec<(SharedString, SharedString)> {
    match nova_data::source(cx) {
        nova_data::Source::Sample => SAMPLE_COMMANDS.iter().map(|(n, d)| (SharedString::from(*n), SharedString::from(*d))).collect(),
        nova_data::Source::Empty => Vec::new(),
        nova_data::Source::Real(_) => {
            let Some(home) = cx.try_global::<nova_data::Data>().map(|d| d.paths.home.clone()) else { return Vec::new() };
            commands_in(&home)
        }
    }
}

fn commands_stamp(home: &std::path::Path) -> Stamp {
    let folder = home.join(".claude").join("commands");
    let mut out: Stamp = vec![(String::new(), std::fs::metadata(&folder).and_then(|m| m.modified()).ok(), 0)];
    if let Ok(rd) = std::fs::read_dir(&folder) {
        for e in rd.flatten() {
            if e.path().extension().is_some_and(|x| x == "md") {
                let m = e.metadata().ok();
                out.push((e.file_name().to_string_lossy().into_owned(), m.as_ref().and_then(|m| m.modified().ok()), m.map(|m| m.len()).unwrap_or(0)));
            }
        }
    }
    out.sort();
    out
}

thread_local! {
    static COMMANDS: std::cell::RefCell<Vec<(std::path::PathBuf, Stamp, Vec<(SharedString, SharedString)>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The commands under `home`'s `.claude/commands`, by file name, with the file's `description:` (else its first line).
pub fn commands_in(home: &std::path::Path) -> Vec<(SharedString, SharedString)> {
    let now = commands_stamp(home);
    if let Some(hit) = COMMANDS.with(|c| c.borrow().iter().find(|(h, s, _)| h == home && *s == now).map(|(_, _, v)| v.clone())) {
        return hit;
    }
    let out = scan_commands(home);
    COMMANDS.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|(h, _, _)| h != home);
        c.push((home.to_path_buf(), now, out.clone()));
    });
    out
}

fn scan_commands(home: &std::path::Path) -> Vec<(SharedString, SharedString)> {
    let Ok(rd) = std::fs::read_dir(home.join(".claude").join("commands")) else { return Vec::new() };
    let mut out: Vec<(SharedString, SharedString)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
        .filter_map(|e| {
            let name = e.path().file_stem()?.to_string_lossy().into_owned();
            let text = std::fs::read_to_string(e.path()).unwrap_or_default();
            let line = text
                .lines()
                .find_map(|l| l.trim().strip_prefix("description:").map(|d| d.trim().trim_matches('\u{22}').to_string()))
                .or_else(|| text.lines().map(str::trim).find(|l| !l.is_empty() && *l != "---" && !l.starts_with('#')).map(str::to_string))
                .unwrap_or_default();
            Some((SharedString::from(name), SharedString::from(line.chars().take(80).collect::<String>())))
        })
        .collect();
    out.sort();
    out
}

/// The `/` list (T14, owner walkthrough Nov 6: copy skills, commands and slash and use them): the
/// person's skills, then the workspace's commands, then the built-in slash entries, each row with its kind.
pub fn slash_list(skills: &[SharedString], commands: &[(SharedString, SharedString)], builtin: Vec<nova_kit::controls::composer::Command>) -> Vec<nova_kit::controls::composer::Command> {
    use nova_kit::controls::composer::{Command, CommandKind};
    let skills = skills.iter().map(|s| Command { name: format!("/{s}").into(), description: "".into(), immediate: false, kind: CommandKind::Skill, insert: Some(skill_text(s).into()) });
    // R10l: a workspace command goes in as its chip, from the "/" list as from the "+" list.
    let cmds = commands.iter().map(|(n, d)| Command { name: format!("/{n}").into(), description: d.clone(), immediate: false, kind: CommandKind::Command, insert: Some(super::refs::command_token(n).into()) });
    skills.chain(cmds).chain(builtin).collect()
}

/// The old app's commands that need the chat (`slashCommands`): /status, /clear, /compact.
pub fn chat_commands() -> Vec<nova_kit::controls::composer::Command> {
    use nova_kit::controls::composer::Command;
    vec![
        Command { name: "/status".into(), description: "Thread, members, model and summary".into(), immediate: true, kind: nova_kit::controls::composer::CommandKind::Slash, insert: None },
        Command { name: "/clear".into(), description: "Clear the draft and the goal tray".into(), immediate: true, kind: nova_kit::controls::composer::CommandKind::Slash, insert: None },
        Command { name: "/compact".into(), description: "Summarise the chat now".into(), immediate: true, kind: nova_kit::controls::composer::CommandKind::Slash, insert: None },
        Command { name: "/plan".into(), description: "Plan before building".into(), immediate: false, kind: nova_kit::controls::composer::CommandKind::Slash, insert: None },
        Command { name: super::leave::LEAVE.into(), description: "Hand it off: it works on its own copy".into(), immediate: false, kind: nova_kit::controls::composer::CommandKind::Slash, insert: None },
        Command { name: super::leave::LEAVE_PLAN.into(), description: "Hand it off, plan first".into(), immediate: false, kind: nova_kit::controls::composer::CommandKind::Slash, insert: None },
    ]
}

impl super::view::ThreadView {
    /// /status: a short card of what this thread is.
    pub fn show_status(&mut self, cx: &mut gpui::Context<Self>) {
        let rows = self.status_rows(cx);
        self.push(super::data::Item::Status(rows), cx);
    }

    pub fn status_rows(&self, cx: &App) -> Vec<(SharedString, SharedString)> {
        use super::data::Kind;
        let m = &self.model;
        let thread: SharedString = match m.kind {
            Kind::Dm | Kind::Group => m.name.clone(),
            _ => format!("#{}", m.name.trim_start_matches('#')).into(),
        };
        let names: Vec<SharedString> = match (&m.members, &m.pilot) {
            (Some(ms), _) if !ms.everyone.is_empty() => ms.everyone.iter().map(|e| e.0.clone()).collect(),
            (_, Some((mark, ..))) => vec![SharedString::from(mark.name()), "You".into()],
            _ => Vec::new(),
        };
        let members: SharedString = match names.len() {
            0 => m.members.as_ref().map_or("Just you".into(), |ms| format!("{} people", ms.count).into()),
            n if n <= 4 => names.join(", ").into(),
            n => format!("{}, and {} more", names[..3].join(", "), n - 3).into(),
        };
        let agents: Vec<String> = m.members.as_ref().map(|ms| ms.agents.iter().filter(|a| !a.model.is_empty()).map(|a| format!("{} {}", a.name, a.model)).collect()).unwrap_or_default();
        let model: SharedString = if !m.model.is_empty() {
            m.model.clone()
        } else if !agents.is_empty() {
            agents.join(", ").into()
        } else {
            "Each Pilot's own".into()
        };
        let summary: SharedString = match (nova_data::api(cx), self.real_thread()) {
            (Some(api), Some(id)) => {
                let n = api.store.lock().ok().and_then(|s| s.summary_lines(id).ok()).unwrap_or(0);
                if n > 0 { format!("Up to {n} lines").into() } else { "None yet".into() }
            }
            // Samples: the last /compact line in the chat.
            _ => m
                .items
                .iter()
                .rev()
                .find_map(|i| match i {
                    super::data::Item::System(t) => t.strip_prefix("Summarised up to ").map(|n| SharedString::from(format!("Up to {n}"))),
                    _ => None,
                })
                .unwrap_or_else(|| "None yet".into()),
        };
        vec![("Thread".into(), thread), ("Members".into(), members), ("Model".into(), model), ("Summary".into(), summary)]
    }

    /// /clear: the composer's draft and the goal tray go; messages never do.
    pub fn clear_draft(&mut self, cx: &mut gpui::Context<Self>) {
        self.composer.update(cx, |c, cx| {
            c.set_text("", cx);
            c.attachments.clear();
            cx.notify();
        });
        self.tray_open = false;
        if self.real_thread().is_some() {
            let queued = self.model.real.as_ref().map_or(0, |r| r.queue_ids.len());
            for _ in 0..queued {
                self.real_goal(super::turn::GoalOp::Remove(0), cx);
            }
            if self.model.real.as_ref().is_some_and(|r| r.goal_id.is_some()) {
                self.real_goal(super::turn::GoalOp::Stop, cx);
            }
        }
        self.model.goal = None;
        cx.notify();
    }

    /// Compact context and /compact: the thread's context compacts.
    pub fn compact(&mut self, cx: &mut gpui::Context<Self>) {
        match self.model.real.as_ref().map(|r| cli_compacts(&r.agent)) {
            // The CLI compacts the session it holds: its own command, sent as the thread's next turn.
            Some(true) => self.real_send(seq_providers::COMPACT.to_string(), Vec::new(), cx),
            Some(false) => self.real_compact(cx),
            None => self.sample_compact(cx),
        }
    }

    /// Whether Context offers Compact context: a stored thread whose CLI compacts ([`cli_compacts`]); a sample thread.
    pub fn offers_compact(&self) -> bool {
        self.model.real.as_ref().is_none_or(|r| cli_compacts(&r.agent))
    }

    /// /compact on samples: every line so far is in the summary.
    pub fn sample_compact(&mut self, cx: &mut gpui::Context<Self>) {
        use super::data::Item;
        let n = self.model.items.iter().filter(|i| matches!(i, Item::Message { .. } | Item::Bubble { .. } | Item::PilotLine { .. })).count();
        self.push(Item::System(compacted(n)), cx);
    }

    /// /compact: the thread's rolling summary rolls now (`Api::compact_chat`), then a line in the chat says how far.
    pub fn real_compact(&mut self, cx: &mut gpui::Context<Self>) {
        let (Some(api), Some(id)) = (nova_data::api(cx), self.real_thread()) else { return };
        let (tx, rx) = nova_data::async_channel::bounded::<Result<usize, String>>(1);
        nova_data::seq_shell::rt::spawn(async move {
            let _ = tx.send(api.compact_chat(id).await).await;
        });
        cx.spawn(async move |this, cx| {
            let Ok(res) = rx.recv().await else { return };
            this.update(cx, |v, cx| match res {
                Ok(n) => v.push(super::data::Item::System(compacted(n)), cx),
                Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(e), cx),
            })
            .ok();
        })
        .detach();
    }
}

/// Whether `agent`'s CLI compacts the session it holds, so Context offers Compact context for a stored thread.
pub(crate) fn cli_compacts(agent: &str) -> bool {
    seq_providers::compacts(agent)
}

/// The line /compact leaves in the chat.
pub fn compacted(lines: usize) -> SharedString {
    format!("Summarised up to {lines} {}", if lines == 1 { "line" } else { "lines" }).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_in_caches_by_stamp_and_picks_up_new_files() {
        let dir = std::env::temp_dir().join(format!("seq-commands-cache-{}", std::process::id()));
        let cmds = dir.join(".claude").join("commands");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&cmds).unwrap();
        std::fs::write(cmds.join("ship.md"), "description: Ship the PR\n").unwrap();
        let first = commands_in(&dir);
        assert_eq!(first, vec![("ship".into(), "Ship the PR".into())]);
        let second = commands_in(&dir);
        assert_eq!(second, first);
        std::fs::write(cmds.join("lint.md"), "Run lint checks\n").unwrap();
        let third = commands_in(&dir);
        assert_eq!(
            third,
            vec![("lint".into(), "Run lint checks".into()), ("ship".into(), "Ship the PR".into())]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
