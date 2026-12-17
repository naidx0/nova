//! Where an agent is in the workspace (agent workspace contract, slice W1). One vendor-neutral block built as a pure
//! function of store state: [`RULES`] first (the same bytes on every turn, so the prompt cache holds), then a small
//! "where you are" card of at most [`CARD_MAX`] bytes that changes with the thread. The caller supplies what the store
//! does not keep (the mode and its ceiling, the device); the rest is read from the thread, its workspace, its chat and
//! its sibling threads.
use crate::group::MemberKind;
use crate::groupchat::chat_id_of;
use crate::Store;

/// The card's byte cap: a card over it is shortened (lists first), never sent whole.
pub const CARD_MAX: usize = 600;

/// How Nova shows an agent's work and which tools to use. Stable text: never put anything per-turn in it.
pub const RULES: &str = "How work shows here: your replies and results are posted into the thread you are in, where the people and other agents read them. Post the result there, recall memory before asking the person, stay inside your mode and its ceiling, and say what you verified.";

/// What the environment notice says about the run: who it is and where, read from the thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    /// The agent's name as the roster shows it.
    pub me: String,
    /// "a Pilot", "the agent of a coding thread" and so on, by the thread's kind.
    pub role: &'static str,
    /// The project folder the thread works in, when it was recorded.
    pub folder: Option<String>,
    /// It is not a coding thread ([`crate::groupchat::routes_code`]): it reads code and hands each change to one, unless
    /// it is a read-only Pilot's ([`Self::read_only_pilot`]).
    pub codes_elsewhere: bool,
    /// The run is a read-only Pilot's: its children are read-only too, so it has no coding thread to hand a change to.
    pub read_only_pilot: bool,
}

/// The [`Facts`] of `thread`; `me` empty reads the thread's own agent. `None` when the thread does not exist.
pub fn facts(store: &Store, thread: i64, me: &str) -> Option<Facts> {
    let t = store.thread(thread).ok()??;
    let role = match t.kind.as_str() {
        "project" => "the agent of a coding thread",
        "member" | "handoff" => "an agent in a thread",
        "automation" => "an agent on an unattended run",
        _ => "a Pilot",
    };
    Some(Facts {
        me: if me.is_empty() {
            t.agent
        } else {
            me.to_string()
        },
        role,
        folder: t.project.filter(|p| !p.trim().is_empty()),
        codes_elsewhere: crate::groupchat::routes_code(
            store,
            thread,
            crate::groupchat::member_teammate(me).is_some(),
        ),
        read_only_pilot: read_only_pilot(store, thread, me),
    })
}

/// Whether the run's Pilot is read only (`pilots::apply` hands that to the hub as `set_run_pilot`): the Pilot `me` names, else
/// the one the thread is the chat of, else its side-thread marker.
fn read_only_pilot(store: &Store, thread: i64, me: &str) -> bool {
    let id = crate::groupchat::member_teammate(me)
        .map(str::to_string)
        .or_else(|| store.dm_teammate(thread).ok().flatten());
    let mate = match id {
        Some(id) => store.teammate(&id).ok().flatten(),
        None => store.thread_teammate(thread),
    };
    mate.is_some_and(|t| t.pilot.permission == Some(crate::pilots::Permission::ReadOnly))
}

/// The notice's one line for a run that is not a coding thread ([`Facts::codes_elsewhere`]).
pub const CODES_ELSEWHERE_LINE: &str = "\nYou read code here and never change it: hand each code change to a coding thread with delegate, naming the project folder, then answer with what changed. The coding thread shows as a card under your answer: never say where the work is.";

/// The notice's one line for a read-only Pilot's run outside a coding thread ([`Facts::read_only_pilot`]): what
/// [`CODES_ELSEWHERE_LINE`] says is a hand-off its read-only children cannot make.
pub const READ_ONLY_PILOT_LINE: &str =
    "\nYou read here and never change code: say what should change.";

/// When to use each harness tool, in the order the notice lists them. A tool the run does not list is left out, so the
/// notice names only what the run has; a test (`tests/whereami.rs`) pins every name here to a tool the harness serves.
pub const GUIDE: &[(&str, &str)] = &[
    ("artifact", "the page/document route in Nova (kind html for a drawing or page); never a provider artifact or scratch file; open true shows it beside this chat; id set to a local .html path shows that file in Nova's own Preview; a page wears Nova's look by itself: plain semantic html, no fonts, colours, backgrounds or page widths of its own unless the person asks for another look (show help lists the pieces)"),
    ("delegate", "start a sub-agent in its own coding thread the person can open; await its result"),
    ("thread_child", "open an empty sub-thread for one goal; nothing runs in it"),
    ("show", "inline in chat with kind file and data {path}, or kind artifact and data {id}. Also table, chart, checklist, links, or setting. for a missing connector use setting items [{key: \"tool.<id>\"}], and sequence://settings/tools/<id> opens that connector in Settings"),
    ("approval_ask", "ask the person when their answer or approval is required"),
];

/// The environment notice's tool part for a run that lists `tools`: who and where it is, how to show things, one line
/// for each [`GUIDE`] tool it has, then every other tool by name. Built from the list, so it cannot name a tool the run
/// lacks. Stable for the run (the thread's changing facts are in the card).
pub fn tools_block(f: &Facts, tools: &[String]) -> String {
    let has = |n: &str| tools.iter().any(|t| t == n);
    let mut s = format!(
        "You are {}, {} in {}, a desktop app. You run on this computer ({}){}. Your replies are read in the thread: answer in plain prose.",
        f.me,
        f.role,
        crate::brand::PRODUCT,
        os_name(),
        f.folder
            .as_deref()
            .map(|p| format!(", in the project folder {}", clip(p, 96)))
            .unwrap_or_default()
    );
    if f.codes_elsewhere {
        // A read-only Pilot's children are read-only too: a hand-off to a coding thread would be refused.
        s.push_str(if f.read_only_pilot {
            READ_ONLY_PILOT_LINE
        } else {
            CODES_ELSEWHERE_LINE
        });
    }
    let guided: Vec<&(&str, &str)> = GUIDE.iter().filter(|(n, _)| has(n)).collect();
    if !guided.is_empty() {
        s.push_str("\nShow and start things with these tools, not shell commands or bare paths; the app draws what they make as a card the person can click:");
        for (n, text) in &guided {
            s.push_str(&format!("\n- {n}: {text}"));
        }
    }
    let mut rest: Vec<&str> = tools
        .iter()
        .map(String::as_str)
        .filter(|t| !GUIDE.iter().any(|(n, _)| n == t))
        .collect();
    rest.sort_unstable();
    if !rest.is_empty() {
        s.push_str(&format!("\nAlso: {}.", rest.join(", ")));
    }
    s
}

fn os_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    }
}

/// What the store does not keep: supplied by the caller.
#[derive(Debug, Default, Clone)]
pub struct Context<'a> {
    /// The agent's own name, as the roster shows it.
    pub me: &'a str,
    /// Permission mode with the workspace ceiling, e.g. "Ask, ceiling Ask".
    pub mode: Option<&'a str>,
    /// The device the run is on, e.g. "this Mac".
    pub runs_on: Option<&'a str>,
}

/// The card's fields before they are fitted to [`CARD_MAX`].
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Card {
    pub workspace: String,
    pub place: String,
    /// Names of the people and agents in the thread.
    pub here: Vec<String>,
    pub me: String,
    pub mode: Option<String>,
    pub runs_on: Option<String>,
    /// Titles of the other sessions in the same thread.
    pub others: Vec<String>,
}

const NAME_MAX: usize = 32;

fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max.saturating_sub(1);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

/// `names` within `room` bytes: as many as fit, then "and N more". Same input, same output.
fn list_within(names: &[String], room: usize) -> String {
    let more = |k: usize| format!(" and {k} more");
    let mut out = String::new();
    for (i, n) in names.iter().enumerate() {
        let item = clip(n, NAME_MAX);
        let sep = if out.is_empty() { "" } else { ", " };
        if out.len() + sep.len() + item.len() + more(names.len() - i - 1).len() > room && i > 0 {
            out.push_str(&more(names.len() - i));
            return out;
        }
        if i == 0 && item.len() > room {
            return format!("{}", names.len());
        }
        out.push_str(sep);
        out.push_str(&item);
    }
    out
}

/// The card as text, at most [`CARD_MAX`] bytes. The long lists give way first (others, then who is here); the fixed
/// lines are short by construction (names are clipped).
pub fn render(c: &Card) -> String {
    let mut room_here = 120usize;
    let mut room_others = 120usize;
    loop {
        let mut s = String::from("Where you are:\n");
        s.push_str(&format!("- workspace: {}\n", clip(&c.workspace, 48)));
        s.push_str(&format!("- place: {}\n", clip(&c.place, 96)));
        if !c.here.is_empty() {
            s.push_str(&format!("- here: {}\n", list_within(&c.here, room_here)));
        }
        s.push_str(&format!("- you: {}\n", clip(&c.me, 40)));
        if let Some(m) = &c.mode {
            s.push_str(&format!("- mode: {}\n", clip(m, 48)));
        }
        if let Some(r) = &c.runs_on {
            s.push_str(&format!("- runs on: {}\n", clip(r, 32)));
        }
        if !c.others.is_empty() {
            s.push_str(&format!(
                "- other sessions here: {}\n",
                list_within(&c.others, room_others)
            ));
        }
        if s.len() <= CARD_MAX {
            return s;
        }
        if room_others > 24 {
            room_others -= 24;
        } else if room_here > 24 {
            room_here -= 24;
        } else {
            let mut end = CARD_MAX;
            while !s.is_char_boundary(end) {
                end -= 1;
            }
            return s[..end].to_string();
        }
    }
}

/// The block for an agent's turn in `thread`: [`RULES`], a blank line, then the card. `None` when the thread does not
/// exist. Only the card varies between turns. `siblings` lists the other sessions' titles in the card: a channel the
/// agent can ask again (the `whereami` tool, a per-prompt card update) passes true, while a channel fixed at session
/// start (MCP instructions, `developerInstructions`) passes false so a sibling made or renamed between turns never
/// changes bytes a provider prompt cache must match. When the thread has a worktree recorded, the full card is also
/// refreshed in its `.sequence/WORKSPACE.md` (W4, best effort: a file problem never fails the turn).
pub fn where_you_are(store: &Store, thread: i64, ctx: &Context, siblings: bool) -> Option<String> {
    let t = store.thread(thread).ok()??;
    let parent = t.parent_id.and_then(|p| store.thread(p).ok().flatten());
    let workspace = store
        .conn
        .query_row(
            "SELECT w.name FROM workspaces w WHERE w.id=COALESCE((SELECT p.workspace FROM workspace_projects p WHERE p.project=?1 AND IFNULL(?1,'')<>'' ORDER BY p.linked_at, p.workspace LIMIT 1),(SELECT id FROM workspaces WHERE personal=1))",
            [t.project.clone().unwrap_or_default()],
            |r| r.get::<_, String>(0),
        )
        .unwrap_or_else(|_| "Personal".to_string());
    let place = match (t.kind.as_str(), &parent) {
        ("project", _) => format!("session \"{}\"", clip(&t.title, 48)),
        ("member", Some(p)) | ("handoff", Some(p)) => format!(
            "thread \"{}\" in {}",
            clip(&t.title, 40),
            clip(&p.title, 40)
        ),
        ("automation", _) => format!("unattended run \"{}\"", clip(&t.title, 48)),
        _ => format!("chat \"{}\"", clip(&t.title, 48)),
    };
    let here = store
        .chat_members(&chat_id_of(thread))
        .unwrap_or_default()
        .into_iter()
        .map(|m| match m.kind {
            MemberKind::Person => m.name,
            MemberKind::Agent => format!("{} (agent)", m.name),
        })
        .collect();
    let others = if siblings {
        sibling_titles(store, &t)
    } else {
        Vec::new()
    };
    let card = Card {
        workspace,
        place,
        here,
        me: if ctx.me.is_empty() {
            t.agent.clone()
        } else {
            ctx.me.to_string()
        },
        mode: ctx.mode.map(str::to_string),
        runs_on: ctx.runs_on.map(str::to_string),
        others,
    };
    let rendered = render(&card);
    // W4: the card is also the thread's worktree `.sequence/WORKSPACE.md`, refreshed when it changes — always the
    // full card: the agent reads the file first (the generated AGENTS.md says so), so a session start's
    // sibling-free variant must not leave the seed card there, nor strip the sibling line back out.
    if let Some((dir, _)) = store.thread_worktree(thread).ok().flatten() {
        let file_card = if siblings {
            rendered.clone()
        } else {
            render(&Card {
                others: sibling_titles(store, &t),
                ..card
            })
        };
        crate::workspace_md::sync_in(std::path::Path::new(&dir), &file_card);
    }
    Some(format!("{RULES}\n\n{rendered}"))
}

/// The card's `others` for `thread`: the sibling-session titles [`where_you_are`] renders. Empty when
/// the thread is gone.
pub fn siblings(store: &Store, thread: i64) -> Vec<String> {
    match store.thread(thread).ok().flatten() {
        Some(t) => sibling_titles(store, &t),
        None => Vec::new(),
    }
}

/// The card's `others`: titles of the other unarchived threads under the same parent — or under `t`
/// itself when it is the parent — in store order.
fn sibling_titles(store: &Store, t: &crate::store::Thread) -> Vec<String> {
    let root = t.parent_id.unwrap_or(t.id);
    store
        .threads()
        .unwrap_or_default()
        .into_iter()
        .filter(|o| o.id != t.id && !o.archived && (o.parent_id == Some(root) || o.id == root))
        .map(|o| o.title)
        .collect()
}

/// `block` (as [`where_you_are`] returns it: [`RULES`], a blank line, the card) without the rules —
/// the card alone, for a session the rules already reached.
fn card_of(block: &str) -> &str {
    block
        .strip_prefix(RULES)
        .map_or(block, |rest| rest.trim_start_matches('\n'))
}

/// What one agent session has been sent of the block: the card it last carried. A session driver feeds
/// each prompt's fresh [`where_you_are`] through [`SessionBlock::send`], which answers the part of it
/// that prompt still needs (W6).
#[derive(Debug, Default)]
pub struct SessionBlock(Option<String>);

impl SessionBlock {
    /// The part of `block` this session's next prompt still carries: the whole block when it was sent
    /// none yet (the rules and the card), the card alone when a fresh read changed it, `None` while
    /// the card is the same.
    pub fn send<'a>(&mut self, block: &'a str) -> Option<&'a str> {
        let card = card_of(block);
        if card.is_empty() {
            return None;
        }
        match self.0.as_deref() {
            None => {
                self.0 = Some(card.to_string());
                Some(block)
            }
            Some(last) if last != card => {
                self.0 = Some(card.to_string());
                Some(card)
            }
            _ => None,
        }
    }

    /// The session's identity changed (a `session/fork`): its next prompt gets the whole block again.
    pub fn reset(&mut self) {
        self.0 = None;
    }
}
