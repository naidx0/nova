//! Chat view models and the fixtures copied from the reference screens (SCREENS.md 101 to 114).
//!
//! Screens read threads through [`ChatSource`]; [`Fixtures`] is the only source until the shell API
//! (`refactor/seq-shell`, docs/redesign/SHELL-API.md) and the chat back ends (`feat/chat-backends`:
//! goal_*, queue_*, turn_aside, turn_retry, turn_switch_model) land on main. Switching is one change
//! in [`source`].

use std::rc::Rc;

use gpui::SharedString;
use nova_data::sequence_core::groupchat::STATUS_REACTIONS;
use nova_kit::controls::composer::{Command, Face, Mention};
use nova_kit::icons::Mark;
use nova_kit::MarkState;

#[derive(Clone, Debug, PartialEq)]
pub enum Who {
    Person {
        name: SharedString,
        initials: SharedString,
        fill: u32,
    },
    Pilot(Mark),
}

impl Who {
    pub fn name(&self) -> SharedString {
        match self {
            Who::Person { name, .. } => name.clone(),
            Who::Pilot(m) => m.name().into(),
        }
    }
    /// The signed-in person (the OS account's name, platform::me).
    pub fn me() -> Self {
        let me = nova_kit::platform::me();
        Who::Person {
            name: me.name.into(),
            initials: me.initials.into(),
            fill: crate::people::fill(crate::people::ME),
        }
    }
    pub fn priya() -> Self {
        Who::Person {
            name: "Priya Shah".into(),
            initials: "PS".into(),
            fill: crate::people::fill("Priya Shah"),
        }
    }
    pub fn alex() -> Self {
        Who::Person {
            name: "Alex Kim".into(),
            initials: "AK".into(),
            fill: crate::people::fill("Alex Kim"),
        }
    }
}

/// Inline text: plain runs and mentions ("@Shipper" in the pilot's colour, people in text-1).
#[derive(Clone, Debug, PartialEq)]
pub enum Span {
    Text(SharedString),
    Mention {
        name: SharedString,
        pilot: Option<Mark>,
    },
}

pub fn t(s: &str) -> Span {
    Span::Text(s.to_string().into())
}
pub fn at(name: &str, pilot: Option<Mark>) -> Span {
    Span::Mention {
        name: name.to_string().into(),
        pilot,
    }
}

/// A mention's name in the word after "@": the punctuation that ends a clause after it ("@Shipper," and "@Lead.")
/// stays in the sentence, not in the name.
fn mention_word(w: &str) -> &str {
    // The double quote is spelled as its code point: a bare one in a char literal reads as a string's start to the
    // source scans.
    w.trim_end_matches([',', '.', ';', ':', '!', '?', ')', ']', '}', '\u{22}', '\''])
}

/// Parses "@Name" mentions out of sent text against the known pilots.
pub fn spans(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut buf = String::new();
    for word in text.split_inclusive(char::is_whitespace) {
        let name = word.trim_end().strip_prefix('@').map(mention_word).unwrap_or("");
        if name.is_empty() {
            buf.push_str(word);
            continue;
        }
        let pilot = [Mark::Lead, Mark::Scout, Mark::Shipper, Mark::Reviewer]
            .into_iter()
            .find(|m| m.name() == name);
        if !buf.is_empty() {
            out.push(Span::Text(std::mem::take(&mut buf).into()));
        }
        out.push(Span::Mention {
            name: name.to_string().into(),
            pilot,
        });
        buf.push_str(&word[1 + name.len()..]);
    }
    if !buf.is_empty() {
        out.push(Span::Text(buf.into()));
    }
    out
}

/// Parses "@Name" mentions out of sent text against `known` (each name with its Pilot's mark; `None` for an agent):
/// a known name matches whole in any case, spaces and all ("@Friendly Beast"), and reads back as written there; any
/// other "@word" is a plain mention, as [`spans`] reads it.
pub fn spans_with(text: &str, known: &[(SharedString, Option<Mark>)]) -> Vec<Span> {
    let mut names: Vec<&(SharedString, Option<Mark>)> =
        known.iter().filter(|(n, _)| !n.is_empty()).collect();
    nova_data::sequence_core::sort::by_key(&mut names, |(n, _)| std::cmp::Reverse(n.len()));
    let (mut out, mut buf, mut i) = (Vec::new(), String::new(), 0);
    while i < text.len() {
        let opens =
            text[i..].starts_with('@') && (i == 0 || text[..i].ends_with(char::is_whitespace));
        if opens {
            let rest = &text[i + 1..];
            let hit = names.iter().find(|(n, _)| {
                rest.get(..n.len())
                    .is_some_and(|w| w.eq_ignore_ascii_case(n))
                    && !rest[n.len()..].starts_with(|c: char| c.is_alphanumeric())
            });
            let (name, mark, len) = match hit {
                Some((n, m)) => (n.to_string(), *m, n.len()),
                None => {
                    let w = mention_word(rest.split(char::is_whitespace).next().unwrap_or(""));
                    (w.to_string(), None, w.len())
                }
            };
            if !name.is_empty() {
                if !buf.is_empty() {
                    out.push(Span::Text(std::mem::take(&mut buf).into()));
                }
                out.push(Span::Mention {
                    name: name.into(),
                    pilot: mark,
                });
                i += 1 + len;
                continue;
            }
        }
        let c = text[i..].chars().next().unwrap_or(' ');
        buf.push(c);
        i += c.len_utf8();
    }
    if !buf.is_empty() {
        out.push(Span::Text(buf.into()));
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkCard {
    pub title: SharedString,
    pub meta: SharedString,
    pub edited: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DocChip {
    pub glyph: &'static str,
    pub name: SharedString,
    pub kind: SharedString,
    pub card: Option<LinkCard>,
    /// The surface a click opens: "canvas" (on this channel) or a pane key such as
    /// "file/docs/launch-plan.md" on the coding thread (surfaces::Open::parse), or a work product's key
    /// (`products::open`: "artifact/<key>", a file the pane cannot show).
    pub open: SharedString,
    /// The doc's section titles, for in-thread search; empty until the docs index gives them.
    pub sections: Vec<SharedString>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Brain {
    pub date: SharedString,
    pub quote: SharedString,
    /// Unfolded to show its note (T51: folded by default, one line under the answer).
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreviewEntry {
    pub glyph: &'static str,
    pub meta: SharedString,
    pub text: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Replies {
    pub count: SharedString,
    pub last: SharedString,
    pub title: SharedString,
    pub entries: Vec<PreviewEntry>,
    /// The store's reply thread it opens; `None` for samples.
    pub thread: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub glyph: &'static str,
    pub text: SharedString,
    pub meta: Option<SharedString>,
    pub running: bool,
    /// The step failed (462): its row draws in the error ink.
    pub failed: bool,
    /// The thread this step opened (a sub-thread, a subagent's): pressing the row opens it.
    pub opens: Option<i64>,
    /// The tool call this row is, when the provider named it: its later updates and its screenshot find it by id.
    pub call: Option<Call>,
}

/// A step's tool call: the provider's id for it, so two calls in the same words stay two rows, what it drove, the
/// screenshot it took and the words its result gave it (a browser click names what it clicked).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Call {
    pub id: SharedString,
    pub drove: Option<Drove>,
    pub shot: Option<Shot>,
    pub said: Option<SharedString>,
    /// How many more calls in the same words this row stands for (a file read again): its row says how many ran.
    pub again: u32,
    /// The call failed because Web search's free credits for the month ran out: the sentence that says until when
    /// ([`limit_words`](nova_data::sequence_core::connectors::limit_words)), which its row draws before the action that
    /// opens Tools.
    pub out_of_credits: Option<SharedString>,
}

/// What a step drove. Steps in a row that drove the same thing fold into one "Used the computer, 3 steps" row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drove {
    Computer,
    Browser,
}

/// A screenshot a step took: small under its row, full size on a press.
#[derive(Clone, Debug, PartialEq)]
pub enum Shot {
    /// A computer-use frame the app saved: `<data>/computer/<run>/<frame>.png`, a small copy beside it.
    Frame { run: SharedString, frame: u64 },
    /// A picture the event carried itself (the browser's screenshot): its encoded bytes.
    Image(std::sync::Arc<[u8]>),
}

/// A turn's failure as one expandable node of the same hierarchy as the Worked row (462): the plain
/// reason on the header line, each retry a child row under it, the raw detail last.
#[derive(Clone, Debug, PartialEq)]
pub struct ErrorInfo {
    /// The plain reason on the header line.
    pub text: SharedString,
    /// The raw detail, the node's last child rows.
    pub detail: SharedString,
    /// The retries under the header, oldest first; a running one is the retry in flight.
    pub attempts: Vec<Step>,
    /// A lost sign-in: the provider whose Settings page the card's Sign in opens, in place of Retry.
    pub sign_in: Option<SharedString>,
}

impl ErrorInfo {
    /// The quiet caption over the shut node: how many retries stand under it, counted from the rows themselves so the
    /// two never disagree (113r said "Retried 3 times" over four rows). No retry, no caption.
    pub fn caption(&self) -> SharedString {
        match self.attempts.len() {
            0 => SharedString::default(),
            1 => "Retried once".into(),
            n => format!("Retried {n} times").into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RateLimit {
    pub title: SharedString,
    pub body: SharedString,
    pub resume: SharedString,
    pub switch_to: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub title: SharedString,
    pub options: Vec<(SharedString, bool)>,
    pub other: SharedString,
    /// What an approval will run, as one grey line under its title (the command, the address or the file), so the OK
    /// is an informed one (audit r1, after Grok Bot's approval card). Empty for a question.
    pub detail: SharedString,
    /// The option answered with: the card draws minimized to it (688).
    pub picked: Option<usize>,
}

/// When the hand-off makes the thread, it shows there with the right icon: the
/// thread a channel's hand-off opened: its title and its project's tile (`None` for a thread with no project).
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub title: SharedString,
    pub tile: Option<nova_kit::project_tile::ProjectTile>,
}

#[allow(clippy::large_enum_variant)] // Item is built and matched in many places; boxing its large variant would touch every one
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Message {
        who: Who,
        time: SharedString,
        body: Vec<Span>,
        chip: Option<DocChip>,
        brain: Option<Brain>,
        replies: Option<Replies>,
        error: Option<ErrorInfo>,
        rate_limit: Option<RateLimit>,
        /// The agent's work for this reply, inside the message as one quiet "Worked 14s" row that opens to its steps
        /// (work shows in the same stream as the reply, never as a block of its own).
        work: Option<Work>,
        /// What the agent made for this reply (a sheet, a diagram, a CSV), as chips anyone can open.
        products: Vec<DocChip>,
        /// The speaker joined the thread with this post: its first line says so (no separate joined
        /// rows between posts; the member cluster shows who is in).
        joined: bool,
        /// The stored message a reaction attaches to (its first row); `None` for samples and posts not stored yet.
        id: Option<i64>,
        /// Emoji people put on it (Slack-like), as small pills under it.
        reactions: Vec<Reaction>,
        /// The message it replies to, quoted above its text (reply in the chat box).
        quote: Option<Quote>,
    },
    Activity {
        mark: Mark,
        verb: SharedString,
        duration: SharedString,
        steps: Vec<Step>,
        closing: Option<(SharedString, Option<DocChip>)>,
        collapsed: bool,
        /// The turn this is the work of: the run that wrote its rows (core `Message::run_id`), or a live run's own key.
        /// Each of the turn's steps lands here, whatever came between them, and each step keeps the agent's id for its
        /// call ([`Step::call`]). `None` for rows no run wrote (Nova's own tool rows, a store from before turns were
        /// kept): those join a neighbouring row by position (`real::fold_work`).
        turn: Option<SharedString>,
    },
    /// `thread`: on the person's data, the stored thread of the two Pilots' exchange (the row's glyph opens it beside).
    Handoff {
        from: Mark,
        to: Mark,
        task: SharedString,
        thread: Option<i64>,
        /// R10o: the thread the hand-off opened, named with its project's tile; `None` when the work stayed here.
        made: Option<Made>,
    },
    /// A coding session this thread started (`agent_spawn`, J3): one Reason session line in the thread, `who`'s mark, the
    /// task as its title, the state's dot and word, the files it changed, and a chevron; a click opens it (`thread`).
    /// `on`: the linked computer it runs on; `None` on this one. `used`: what its runs used so far ("86K tokens,
    /// $0.41"), from the provider's own report; `None` until one reported.
    Session {
        by: Mark,
        who: Mark,
        title: SharedString,
        status: Option<nova_shell::SessionStatus>,
        files: Option<u32>,
        thread: Option<i64>,
        on: Option<SharedString>,
        /// That computer's icon, as `crate::computers` gives it; `None` draws the laptop.
        place: Option<&'static str>,
        used: Option<SharedString>,
        /// When the session started (ms), as its `spawned` record in the lead's thread says; `None` in a sample.
        since: Option<i64>,
    },
    /// A Pilot talking to other Pilots (`agent_spawn` of a Pilot, a `thread` message to one, the report one sends back):
    /// one quiet line. `out`: "Messaged" and the Pilots `by` asked; else "Message from" the Pilot that answered. Each
    /// Pilot's sub-thread (`Some`) opens the pair's talk beside the chat.
    Relay {
        by: Mark,
        out: bool,
        pilots: Vec<(Mark, Option<i64>)>,
    },
    /// The person's own message in a DM (right-aligned bubble).
    /// `id` and `reactions` as on `Message` (reactions on DM bubbles too).
    Bubble {
        text: SharedString,
        attachment: Option<SharedString>,
        screenshot: bool,
        id: Option<i64>,
        reactions: Vec<Reaction>,
        quote: Option<Quote>,
        /// The words with each "@name" read as its mention ([`Item::bubble_with`]), drawn as BRAND's mention and never
        /// as plain @text; empty when they name no one.
        spans: Vec<Span>,
    },
    /// A pilot's reply in a DM: mark 20 and text, with optional citations or a question card.
    PilotLine {
        mark: Mark,
        text: SharedString,
        citations: Vec<(SharedString, SharedString)>,
        question: Option<Question>,
        id: Option<i64>,
        reactions: Vec<Reaction>,
    },
    /// The pilot is working on the reply (105, 109).
    Thinking {
        mark: Mark,
        state: MarkState,
        label: SharedString,
        subs: Vec<SharedString>,
    },
    /// A `/btw` side question answered while the turn continues.
    /// `thread` is the store's side thread it opens; `None` for samples.
    Aside {
        mark: Mark,
        question: SharedString,
        answer: Option<SharedString>,
        thread: Option<i64>,
    },
    /// A line the thread could not be read with ("Could not read this thread: ...").
    Verified { ok: bool, text: SharedString },
    /// Under a finished turn, one quiet line of what the run did (`real::receipt_line`): calls, scopes, approvals.
    Receipt(SharedString),
    /// A day divider in a direct thread ("Today 10:20"), centered.
    Day(SharedString),
    /// "Seen" under the last bubble the person read (`mine`: their own, on the right).
    Seen { mine: bool },
    /// A plain agent called on with no model yet: which model and effort, then Start (the held turn runs).
    ModelPick(ModelPick),
    /// A line from the app, not a person or an agent ("Summarised up to 120 lines"), centered like a day divider.
    System(SharedString),
    /// Where the thread's agent or model changed: one quiet divider row ([`super::switch`]).
    Switch(super::switch::Switch),
    /// /status: a short card of what this thread is (thread, members, model, summary), (label, value) rows.
    Status(Vec<(SharedString, SharedString)>),
    /// A call the agent's CLI refused by its own settings (T54): what, why in one line, and the Settings page slug that
    /// allows it with the entry preselected ("privacy/allow:Write(src/**)"); never the CLI's raw text.
    Denied {
        what: SharedString,
        why: SharedString,
        link: SharedString,
    },
    /// A connector call whose server wants a sign-in (deferred auth): Connect starts that connector row's own sign-in.
    Connect {
        connector: SharedString,
        name: SharedString,
    },
    /// A card a Pilot showed (`show` stats, table, chart, ...), drawn as the Page block of its kind.
    Card {
        kind: SharedString,
        data: std::sync::Arc<nova_data::serde_json::Value>,
    },
    /// A ticket a Pilot opened through `tickets_create` (Nova MCP slice 3): the kit card with its title, body, status
    /// and owner. `id` is the stored card's message id.
    Ticket {
        mark: Mark,
        title: SharedString,
        body: SharedString,
        status: SharedString,
        id: Option<i64>,
    },
}

/// One emoji on a message: how many put it there and whether the person is one of them (their pill is highlighted).
#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    pub emoji: SharedString,
    pub count: usize,
    pub mine: bool,
    /// The marks of the agents holding it (ticket 463): a pill shows which Pilot reacted.
    pub agents: Vec<Mark>,
}

/// The picker's emoji after the person's recent ones (686): the three statuses a Pilot already sets, seen, working
/// and done, so people and Pilots share one vocabulary and the kit draws each as its glyph.
pub const REACTIONS: [&str; 3] = [
    STATUS_REACTIONS[0].1,
    STATUS_REACTIONS[1].1,
    STATUS_REACTIONS[2].1,
];

/// Puts the person's `emoji` on `list` or takes it back (a click on a pill or a picker row); true when it is on now.
pub fn toggle_reaction(list: &mut Vec<Reaction>, emoji: &str) -> bool {
    match list.iter().position(|r| r.emoji.as_ref() == emoji) {
        Some(i) if list[i].mine => {
            list[i].mine = false;
            list[i].count -= 1;
            if list[i].count == 0 {
                list.remove(i);
            }
            false
        }
        Some(i) => {
            list[i].mine = true;
            list[i].count += 1;
            true
        }
        None => {
            list.push(Reaction {
                emoji: emoji.to_string().into(),
                count: 1,
                mine: true,
                agents: vec![],
            });
            true
        }
    }
}

/// A reply's work: how long it took, its steps (one line each), and whether they are folded into the one row.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub duration: SharedString,
    pub steps: Vec<Step>,
    pub collapsed: bool,
    /// The turn it is the work of ([`Item::Activity`]'s `turn`): the turn's later steps find it by this.
    pub turn: Option<SharedString>,
}

/// The small card that asks a plain agent's model: its models, the picked one's efforts.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelPick {
    pub member: SharedString,
    pub name: SharedString,
    pub agent: SharedString,
    /// (label, model id).
    pub models: Vec<(SharedString, SharedString)>,
    pub model: usize,
    /// (label, effort id) of the picked model.
    pub efforts: Vec<(SharedString, SharedString)>,
    pub effort: usize,
}

/// A quoted message: who said it and its first line, and the stored message it is (real data).
#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub name: SharedString,
    pub text: SharedString,
    pub id: Option<i64>,
}

impl Quote {
    /// Every word of item `item` (a post, a bubble or a Pilot's line), mentions as `@name` and attachments left out:
    /// what Send to carries.
    pub fn words(item: &Item) -> Option<String> {
        let text: String = match item {
            Item::Message { body, .. } => body
                .iter()
                .map(|s| match s {
                    Span::Text(t) => t.to_string(),
                    Span::Mention { name, .. } => format!("@{name}"),
                })
                .collect(),
            Item::Bubble { text, .. } | Item::PilotLine { text, .. } => text.to_string(),
            _ => return None,
        };
        let (text, _) = super::refs::attached(&text);
        let text = nova_data::sequence_core::groupchat::plain_refs(&text)
            .trim()
            .to_string();
        (!text.is_empty()).then_some(text)
    }

    /// The quote of item `item` (a post, a bubble or a Pilot's line): its speaker and its first line of words.
    pub fn of(item: &Item) -> Option<Quote> {
        let (name, text, id): (SharedString, String, Option<i64>) = match item {
            Item::Message { who, body, id, .. } => (
                who.name(),
                body.iter()
                    .map(|s| match s {
                        Span::Text(t) => t.to_string(),
                        Span::Mention { name, .. } => format!("@{name}"),
                    })
                    .collect(),
                *id,
            ),
            Item::Bubble { text, id, .. } => ("You".into(), text.to_string(), *id),
            Item::PilotLine { mark, text, id, .. } => (mark.name().into(), text.to_string(), *id),
            _ => return None,
        };
        let (text, _) = super::refs::attached(&text);
        let line = nova_data::sequence_core::groupchat::plain_refs(
            text.lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or_default(),
        );
        Some(Quote {
            name,
            text: line.trim().to_string().into(),
            id,
        })
    }
}

impl Item {
    pub fn message(who: Who, time: &str, body: Vec<Span>) -> Self {
        Item::Message {
            who,
            time: time.to_string().into(),
            body,
            chip: None,
            brain: None,
            replies: None,
            error: None,
            rate_limit: None,
            work: None,
            products: vec![],
            joined: false,
            id: None,
            reactions: vec![],
            quote: None,
        }
    }
    pub fn line(mark: Mark, text: &str) -> Self {
        Item::PilotLine {
            mark,
            text: text.to_string().into(),
            citations: vec![],
            question: None,
            id: None,
            reactions: vec![],
        }
    }
    pub fn bubble(text: &str) -> Self {
        Item::Bubble {
            text: text.to_string().into(),
            attachment: None,
            screenshot: false,
            id: None,
            reactions: vec![],
            quote: None,
            spans: vec![],
        }
    }
    /// The person's bubble, each "@name" in it read against `known` as a channel reads it ([`spans_with`]).
    pub fn bubble_with(text: &str, known: &[(SharedString, Option<Mark>)]) -> Self {
        let mut b = Item::bubble(text);
        if let Item::Bubble { spans: s, .. } = &mut b {
            let read = spans_with(text, known);
            if read.iter().any(|x| matches!(x, Span::Mention { .. })) {
                *s = read;
            }
        }
        b
    }
    fn with_chip(mut self, c: DocChip) -> Self {
        if let Item::Message { chip, .. } = &mut self {
            *chip = Some(c);
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Done,
    Running,
    Waiting,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GoalStep {
    pub title: SharedString,
    pub owner: SharedString,
    pub face: Face,
    pub state: StepState,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    pub title: SharedString,
    pub steps: Vec<GoalStep>,
    pub queue: Vec<SharedString>,
    pub paused: bool,
}

impl Goal {
    /// No goal, only messages that wait: the tray draws the queue with no goal bar over it.
    pub fn bare(&self) -> bool {
        self.title.is_empty() && self.steps.is_empty()
    }

    pub fn done(&self) -> usize {
        self.steps
            .iter()
            .filter(|s| s.state == StepState::Done)
            .count()
    }
    pub fn current(&self) -> Option<&GoalStep> {
        self.steps.iter().find(|s| s.state == StepState::Running)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    NewThread,
    Channel,
    Dm,
    /// A group chat of people and Pilots: a direct thread (bubbles per sender), never a thread's rows (394).
    Group,
}

impl Kind {
    /// Whether the thread draws a direct thread's bubbles (a DM or a group chat), not a channel's posts.
    pub fn direct(&self) -> bool {
        matches!(self, Kind::Dm | Kind::Group)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThreadModel {
    pub key: SharedString,
    pub kind: Kind,
    pub name: SharedString,
    pub placeholder: SharedString,
    pub model_icon: &'static str,
    pub model: SharedString,
    pub items: Vec<Item>,
    pub goal: Option<Goal>,
    /// The DM's pilot and live state ("Working").
    pub pilot: Option<(Mark, MarkState, SharedString)>,
    /// The header's member cluster: a channel's people and pilots (none for DMs and new threads).
    pub members: Option<Members>,
    /// The store's thread behind it (real data); `None` for samples.
    pub real: Option<RealRef>,
}

/// The header's member cluster (COMPONENTS A, 102): people's avatars, pilots' marks, and how many in all.
#[derive(Clone, Debug, PartialEq)]
pub struct Members {
    /// Initials and avatar fill, the signed-in person first.
    pub people: Vec<(SharedString, u32)>,
    pub pilots: Vec<Mark>,
    /// Plain agents (Claude Code, Codex), drawn by their brand logos.
    pub agents: Vec<AgentChip>,
    pub count: usize,
    /// Everyone, by name and face, for the list a click on the cluster opens.
    pub everyone: Vec<(SharedString, nova_kit::overlays::Lead)>,
    /// People's roles by name (T53: Owner, Admin, Member, Guest), shown on their rows in that list.
    pub roles: Vec<(SharedString, SharedString)>,
}

/// A plain agent in a thread: its member id, name and agent program ("codex").
#[derive(Clone, Debug, PartialEq)]
pub struct AgentChip {
    pub id: SharedString,
    pub name: SharedString,
    pub agent: SharedString,
    /// Its chip's model and effort ("Opus 5.5 High"); empty until one is picked.
    pub model: SharedString,
}

impl Members {
    /// The sample channel's: the person, Priya and Alex, Lead and Scout.
    pub fn sample() -> Self {
        Self::team(&[])
    }

    /// The sample channel with `more` people in it too (a whole team: the cluster's "+N" and "N people").
    pub fn team(more: &[&str]) -> Self {
        use nova_kit::overlays::Lead;
        let me = nova_kit::platform::me();
        let mut people: Vec<(SharedString, SharedString, u32)> = vec![
            (me.name.into(), me.initials.into(), crate::people::fill(crate::people::ME)),
            ("Priya Shah".into(), "PS".into(), crate::people::fill("Priya Shah")),
            ("Alex Kim".into(), "AK".into(), crate::people::fill("Alex Kim")),
        ];
        for n in more {
            let initials: String = n
                .split_whitespace()
                .filter_map(|w| w.chars().next())
                .collect();
            people.push(((*n).into(), initials.into(), crate::people::fill_with(n, more)));
        }
        let pilots = vec![Mark::Lead, Mark::Scout];
        let mut everyone: Vec<(SharedString, Lead)> = people
            .iter()
            .map(|(n, i, f)| (n.clone(), Lead::Avatar(i.clone(), *f)))
            .collect();
        everyone.extend(
            pilots
                .iter()
                .map(|m| (SharedString::from(m.name()), Lead::Mark(*m))),
        );
        let roles = people
            .iter()
            .enumerate()
            .map(|(i, (n, _, _))| {
                (
                    n.clone(),
                    SharedString::from(if i == 0 { "Owner" } else { "Member" }),
                )
            })
            .collect();
        Members {
            count: people.len() + pilots.len(),
            people: people.into_iter().map(|(_, i, f)| (i, f)).collect(),
            pilots,
            agents: vec![],
            everyone,
            roles,
        }
    }

    /// The solo group chat's (394): the person and its Pilots — a plain line is for all of them.
    pub fn solo() -> Self {
        Self::with_pilots(vec![Mark::Lead, Mark::Scout])
    }

    /// The person and `pilots` (g01's members, g03's six).
    pub fn with_pilots(pilots: Vec<Mark>) -> Self {
        use nova_kit::overlays::Lead;
        let me = nova_kit::platform::me();
        let mut everyone = vec![(
            SharedString::from(me.name.clone()),
            Lead::Avatar(me.initials.clone().into(), crate::people::fill(crate::people::ME)),
        )];
        everyone.extend(
            pilots
                .iter()
                .map(|m| (SharedString::from(m.name()), Lead::Mark(*m))),
        );
        Members {
            count: 1 + pilots.len(),
            people: vec![(me.initials.into(), crate::people::fill(crate::people::ME))],
            pilots,
            agents: vec![],
            everyone,
            roles: vec![(me.name.into(), "Owner".into())],
        }
    }

    /// The team group chat's (394): the person, Priya and Alex, Lead and Shipper, and Claude Code.
    pub fn crew() -> Self {
        use nova_kit::overlays::Lead;
        let me = nova_kit::platform::me();
        let people: Vec<(SharedString, SharedString, u32)> = vec![
            (me.name.into(), me.initials.into(), crate::people::fill(crate::people::ME)),
            ("Priya Shah".into(), "PS".into(), crate::people::fill("Priya Shah")),
            ("Alex Kim".into(), "AK".into(), crate::people::fill("Alex Kim")),
        ];
        let pilots = vec![Mark::Lead, Mark::Shipper];
        let agent = AgentChip {
            id: "claude".into(),
            name: "Claude Code".into(),
            agent: "claude".into(),
            model: "Opus 5.5 High".into(),
        };
        let mut everyone: Vec<(SharedString, Lead)> = people
            .iter()
            .map(|(n, i, f)| (n.clone(), Lead::Avatar(i.clone(), *f)))
            .collect();
        everyone.extend(
            pilots
                .iter()
                .map(|m| (SharedString::from(m.name()), Lead::Mark(*m))),
        );
        everyone.push((agent.name.clone(), super::agent_lead(&agent)));
        let roles = people
            .iter()
            .enumerate()
            .map(|(i, (n, _, _))| {
                (
                    n.clone(),
                    SharedString::from(if i == 0 { "Owner" } else { "Member" }),
                )
            })
            .collect();
        Members {
            count: people.len() + pilots.len() + 1,
            people: people.into_iter().map(|(_, i, f)| (i, f)).collect(),
            pilots,
            agents: vec![agent],
            everyone,
            roles,
        }
    }
}

/// People in the sample company (the cluster's "+N" and "N people" scenes).
pub const TEAM: [&str; 19] = [
    "Jordan Lee",
    "Sam Ortiz",
    "Mia Chen",
    "Noah Patel",
    "Ava Brooks",
    "Leo Marsh",
    "Zoe Grant",
    "Ian Moss",
    "Ruth Diaz",
    "Omar Haddad",
    "Lena Fox",
    "Theo Park",
    "Ivy Bell",
    "Hugo Lane",
    "Nina Cole",
    "Eli Stone",
    "Maya Ross",
    "Ben Hart",
    "Cora Wade",
];

/// What a turn on the store needs: the thread (none yet for a new thread), who runs it and where.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RealRef {
    pub thread_id: Option<i64>,
    pub agent: String,
    pub model: Option<String>,
    /// The effort the composer's selector picked for `model` (a registry id); the next turns run at it.
    pub effort: Option<String>,
    /// The pilot the turn belongs to (a DM, or the pilot a new thread addresses).
    pub teammate: Option<String>,
    pub project: Option<String>,
    pub goal_id: Option<i64>,
    /// The queued items' ids, in the tray's order.
    pub queue_ids: Vec<i64>,
    /// A group chat with no thread yet: its title. The first message starts the member thread its turns run on.
    pub group: Option<String>,
    /// A past session imported from another agent (836): read-only, so the thread shows no composer.
    pub imported: bool,
    /// What the items drew from the store, so a turn's end reads only the rows after it (1056); `None`: read it all.
    pub drawn: Option<super::real::Drawn>,
    /// S1: a reply thread not stored yet: the thread its first reply starts under (a Slack thread beside a message).
    pub parent: Option<i64>,
    /// The message its first reply thread opened on, so the thread belongs to the Pilot whose message it was.
    pub reply_to: Option<i64>,
}

/// The channel calls "@" offers first (T53): `@all` wakes every Pilot in the channel, `@here` the ones with a turn in
/// it in the last day.
pub fn channel_calls() -> [Mention; 2] {
    [
        Mention {
            name: "all".into(),
            hint: "Every Pilot".into(),
            face: Face::Icon("at"),
            provider: "".into(),
            owner: "".into(),
            detail: "".into(),
            insert: None,
        },
        Mention {
            name: "here".into(),
            hint: "Active today".into(),
            face: Face::Icon("at"),
            provider: "".into(),
            owner: "".into(),
            detail: "".into(),
            insert: None,
        },
    ]
}

/// Where chat data comes from.
pub trait ChatSource {
    fn thread(&self, key: &str) -> ThreadModel;
    fn mentions(&self) -> Vec<Mention>;
    fn commands(&self) -> Vec<Command>;
    // Models come from the kit's one catalogue (nova_kit::catalog), not from each source.
}

pub struct Fixtures;

/// The source the screens use: the store in the app, nothing for `SEQUENCE_EMPTY`, the fixtures in scenes and tests.
pub fn source(cx: &gpui::App) -> Box<dyn ChatSource> {
    match nova_data::source(cx) {
        nova_data::Source::Sample => Box::new(Fixtures),
        nova_data::Source::Empty => Box::new(super::real::Empty),
        nova_data::Source::Real(api) => Box::new(super::real::Real(api)),
    }
}

impl Item {
    /// The sample doc chip (102's "Launch plan"), for tests outside this file.
    #[cfg(test)]
    pub fn doc_plan_sample() -> DocChip {
        doc_plan()
    }
}

fn doc_plan() -> DocChip {
    DocChip {
        glyph: "file",
        name: "Launch plan".into(),
        kind: "Doc".into(),
        card: Some(LinkCard {
            title: "Launch plan".into(),
            meta: "Doc, 4 pages".into(),
            edited: "Priya, edited 1h ago".into(),
        }),
        open: "file/docs/launch-plan.md".into(),
        sections: vec!["Signup fields".into(), "Launch milestones".into(), "After launch".into()],
    }
}

fn sheet_checklist() -> DocChip {
    DocChip {
        glyph: "table",
        name: "Launch checklist".into(),
        kind: "Sheet".into(),
        card: None,
        open: "canvas".into(),
        sections: vec![],
    }
}

fn replies_editor() -> Replies {
    Replies {
        count: "12 replies".into(),
        last: "Last reply 2m ago".into(),
        title: "Signup form".into(),
        entries: vec![
            PreviewEntry {
                glyph: "cursor",
                meta: "Composer 2, 4m".into(),
                text: "The form posts to the waitlist. 3 files changed.".into(),
            },
            PreviewEntry {
                glyph: "anthropic",
                meta: "Sonnet 5.5, 2m".into(),
                text: "Copy reviewed. Two small fixes applied.".into(),
            },
        ],
        thread: None,
    }
}

pub fn priya_1031() -> Item {
    Item::message(
        Who::priya(),
        "10:31",
        vec![t(
            "Launch plan for the new site. Email first, name optional.",
        )],
    )
    .with_chip(doc_plan())
}

pub fn max_1050() -> Item {
    Item::message(
        Who::me(),
        "10:50",
        vec![
            at("Lead", Some(Mark::Lead)),
            t(" turn this into the signup form. Send Composer 2 for the build."),
        ],
    )
}

pub fn researcher_1050(reviews: bool) -> Item {
    let text = if reviews {
        "On it. Composer 2 builds, Sonnet 5.5 reviews."
    } else {
        "On it. Composer 2 builds, Scout watches the staging site."
    };
    Item::Message {
        who: Who::Pilot(Mark::Lead),
        time: "10:50".into(),
        body: vec![t(text)],
        chip: None,
        brain: Some(Brain {
            date: "Sep 12".into(),
            quote: "Keep the first signup step to one field.".into(),
            open: false,
        }),
        replies: Some(replies_editor()),
        error: None,
        rate_limit: None,
        work: None,
        products: vec![],
        joined: false,
        id: None,
        reactions: vec![],
        quote: None,
    }
}

pub fn scout_activity() -> Item {
    Item::Activity {
        mark: Mark::Scout,
        verb: "joined, added by Lead".into(),
        duration: "2m".into(),
        steps: vec![
            Step {
                glyph: "globe",
                text: "Opened staging.example.com".into(),
                meta: None,
                running: false,
                failed: false,
                opens: None,
                call: None,
            },
            Step {
                glyph: "globe",
                text: "Opened staging.example.com/signup".into(),
                meta: None,
                running: false,
                failed: false,
                opens: None,
                call: None,
            },
            Step {
                glyph: "table",
                text: "Built the launch checklist".into(),
                meta: Some("14 rows".into()),
                running: false,
                failed: false,
                opens: None,
                call: None,
            },
            Step {
                glyph: "spinner",
                text: "Watching 4 pages for broken links".into(),
                meta: Some("Daily".into()),
                running: true,
                failed: false,
                opens: None,
                call: None,
            },
        ],
        closing: Some((
            "I will flag broken links here.".into(),
            Some(sheet_checklist()),
        )),
        collapsed: true,
        turn: None,
    }
}

pub fn launch_goal() -> Goal {
    Goal {
        title: "Signup form live on the new site".into(),
        steps: vec![
            GoalStep {
                title: "Draft the fields".into(),
                owner: "Grok 4".into(),
                face: Face::Icon("xai"),
                state: StepState::Done,
            },
            GoalStep {
                title: "Build the form".into(),
                owner: "Composer 2".into(),
                face: Face::Icon("cursor"),
                state: StepState::Running,
            },
            GoalStep {
                title: "Review copy".into(),
                owner: "Alex".into(),
                face: Face::Person {
                    initials: "AK".into(),
                    fill: crate::people::fill("Alex Kim"),
                },
                state: StepState::Waiting,
            },
        ],
        queue: vec![
            "Post the summary to #launch-film when review lands".into(),
            "Ask Alex for final copy".into(),
            "Draft the launch email".into(),
        ],
        paused: false,
    }
}

/// 105g: a Pilot's own goal in its DM: the Pilot runs every step, people review.
pub fn dm_goal() -> Goal {
    Goal {
        title: "Old domain gone from the site".into(),
        steps: vec![
            GoalStep {
                title: "Find the pages that link to it".into(),
                owner: "Lead".into(),
                face: Face::Mark(Mark::Lead),
                state: StepState::Running,
            },
            GoalStep {
                title: "Swap the links".into(),
                owner: "Lead".into(),
                face: Face::Mark(Mark::Lead),
                state: StepState::Waiting,
            },
            GoalStep {
                title: "Check them again".into(),
                owner: "Scout".into(),
                face: Face::Mark(Mark::Scout),
                state: StepState::Waiting,
            },
        ],
        queue: vec!["Post the list to #site-launch".into()],
        paused: false,
    }
}

/// 102: the channel thread.
pub fn items_102() -> Vec<Item> {
    vec![
        priya_1031(),
        max_1050(),
        researcher_1050(false),
        scout_activity(),
    ]
}

/// 102r: reactions (Slack-like). Priya's plan has two, the person's done highlighted; the
/// person's own message holds the Lead's working (686: all three statuses in pills) and is hovered with the
/// picker open.
pub fn items_reactions() -> Vec<Item> {
    let mut items = vec![
        priya_1031(),
        max_1050(),
        Item::message(
            Who::Pilot(Mark::Lead),
            "10:51",
            vec![t(
                "On it. Composer 2 builds the form; I will post the link here.",
            )],
        ),
    ];
    let r = |e: &str, count: usize, mine: bool, agents: Vec<Mark>| Reaction {
        emoji: e.to_string().into(),
        count,
        mine,
        agents,
    };
    if let Item::Message { reactions, .. } = &mut items[0] {
        // 888: one row with an emoji, a Pilot's reactions and each status.
        *reactions = vec![
            r(REACTIONS[2], 3, true, vec![]),
            r(REACTIONS[0], 1, false, vec![Mark::Lead]),
            r(REACTIONS[1], 1, false, vec![Mark::Scout]),
            r("\u{1F44D}", 2, false, vec![]),
        ];
    }
    if let Item::Message { reactions, .. } = &mut items[1] {
        *reactions = vec![r(REACTIONS[1], 1, false, vec![Mark::Lead])];
    }
    if let Item::Message { reactions, .. } = &mut items[2] {
        *reactions = vec![r(REACTIONS[0], 2, false, vec![])];
    }
    items
}

/// 105r: reactions on DM bubbles: the person's bubble has the Pilot's eyes, the Pilot's reply the person's own
/// thumbs up; the reply is hovered with the picker open.
pub fn items_dm_reactions() -> Vec<Item> {
    let r = |e: &str, count: usize, mine: bool, agents: Vec<Mark>| Reaction {
        emoji: e.to_string().into(),
        count,
        mine,
        agents,
    };
    let mut items = items_107();
    if let Item::Bubble { reactions, .. } = &mut items[0] {
        *reactions = vec![r("\u{1F440}", 1, false, vec![Mark::Lead])];
    }
    if let Item::PilotLine { reactions, .. } = &mut items[1] {
        *reactions = vec![r("\u{1F44D}", 1, true, vec![])];
    }
    items
}

/// 102i: the old app's inline links: the person's message carries a tool, a file and a skill as chips in its text.
pub fn items_inline() -> Vec<Item> {
    vec![
        priya_1031(),
        Item::message(Who::me(), "10:50", vec![at("Lead", Some(Mark::Lead)), t(" [[search:Research]] the three signup flows in [[file:launch-plan.pdf]] with [[sparkle:web-research]], then post what you find.")]),
        Item::message(Who::Pilot(Mark::Lead), "10:51", vec![t("On it. Reading the plan first.")]),
    ]
}

/// 103: the goal message after the thread.
pub fn items_103() -> Vec<Item> {
    vec![
        priya_1031(),
        max_1050(),
        researcher_1050(false),
        Item::message(
            Who::Pilot(Mark::Lead),
            "10:58",
            vec![t("Tracking this as a goal. Build is running.")],
        ),
    ]
}

/// 104: the handoff chain.
/// 104r: the reporter rule after a handoff (golden fixture): the person asks one Pilot, it hands the sheet to a peer,
/// the peer answers it (nested, one line), and the Pilot posts the one report to the people.
pub fn items_report() -> Vec<Item> {
    let ask = Item::message(
        Who::me(),
        "10:50",
        vec![
            at("Lead", Some(Mark::Lead)),
            t(" check staging for broken links and get the launch checklist built. You report."),
        ],
    );
    let opening = Item::message(
        Who::Pilot(Mark::Lead),
        "10:50",
        vec![t(
            "On it. Two links are broken on the signup page; Shipper builds the checklist.",
        )],
    );
    let peer = Item::message(
        Who::Pilot(Mark::Shipper),
        "10:52",
        vec![t("Checklist built, 14 rows, for Lead.")],
    )
    .with_chip(sheet_checklist());
    let mut report = Item::message(
        Who::Pilot(Mark::Lead),
        "10:53",
        vec![t("Done: the launch checklist is ready with 14 rows, and the two broken signup links are flagged in it.")],
    );
    if let Item::Message { products, .. } = &mut report {
        products.push(sheet_checklist());
    }
    vec![
        ask,
        opening,
        Item::Handoff {
            from: Mark::Lead,
            to: Mark::Shipper,
            task: "Launch checklist".into(),
            thread: None,
            made: None,
        },
        peer,
        report,
    ]
}

/// 104a: the same turn while the peer works (anything active shimmers): the handoff, then Shipper's
/// line shimmering its running step, its mark moving.
pub fn items_working() -> Vec<Item> {
    let mut items = items_report();
    items.truncate(3);
    let mut peer = Item::message(Who::Pilot(Mark::Shipper), "10:51", vec![]);
    if let Item::Message { work, .. } = &mut peer {
        let step = |text: &str, running: bool| Step {
            glyph: "table",
            text: text.into(),
            meta: None,
            running,
            failed: false,
            opens: None,
            call: None,
        };
        *work = Some(Work {
            duration: "20s".into(),
            steps: vec![
                step("Read the page list", false),
                step("Building the launch checklist", true),
            ],
            collapsed: true,
            turn: None,
        });
    }
    items.push(peer);
    items
}

/// 230r: the person asks Lead, Lead waits on a sub-thread the Reviewer runs, and the Reviewer's report
/// comes back under it: a summary, then details behind Show details, with inline code to read.
pub fn items_230r() -> Vec<Item> {
    let step = |glyph: &'static str, text: &str, running: bool| Step { glyph, text: text.to_string().into(), meta: None, running, failed: false, opens: None, call: None };
    let mut lead = Item::message(Who::Pilot(Mark::Lead), "6:50", vec![t("Asked Reviewer to look at the plan. Its report is below.")]);
    if let Item::Message { work, .. } = &mut lead {
        *work = Some(Work {
            duration: "18s".into(),
            steps: vec![step("wrench", "Delegated to Reviewer: check the peer plan", false), step("wrench", "Waited for a thread", true)],
            collapsed: true,
            turn: None,
        });
    }
    vec![
        Item::message(Who::me(), "6:48", vec![at("Lead", Some(Mark::Lead)), t(" ask Reviewer whether the shared repo idea fits our plan, and report back.")]),
        lead,
        Item::message(
            Who::Pilot(Mark::Reviewer),
            "6:51",
            vec![t("It fits: agents could ask a shared repository questions from a server, kept on Git. See `docs/PEER-CHATS-PLAN.md` for where it would go.\n\nDid: read the peer plan and the workspace code. The app already trades clean Git status and read-only fetches.\n\n- `crates/seq-peer/src/workspace.rs`\n- `crates/seq-shell/src/peers/git.rs`\n\nNext: I can outline a small Git-backed query service.")],
        ),
    ]
}

pub fn items_104() -> Vec<Item> {
    vec![
        Item::message(
            Who::me(),
            "10:50",
            vec![
                at("Lead", Some(Mark::Lead)),
                t(" check the staging site for broken links, then have "),
                at("Shipper", Some(Mark::Shipper)),
                t(" build the launch checklist."),
            ],
        ),
        Item::Activity {
            mark: Mark::Lead,
            verb: "checked the pages".into(),
            duration: "1m".into(),
            steps: vec![
                Step {
                    glyph: "globe",
                    text: "Opened staging.example.com".into(),
                    meta: None,
                    running: false,
                    failed: false,
                    opens: None,
                    call: None,
                },
                Step {
                    glyph: "globe",
                    text: "Opened staging.example.com/signup".into(),
                    meta: None,
                    running: false,
                    failed: false,
                    opens: None,
                    call: None,
                },
            ],
            closing: Some((
                "Two links are broken, both on the signup page.".into(),
                None,
            )),
            collapsed: true,
            turn: None,
        },
        // R10o: Shipper works in the thread the hand-off opened, in the website project, which names it with its tile.
        Item::Handoff {
            from: Mark::Lead,
            to: Mark::Shipper,
            task: "Launch checklist".into(),
            thread: None,
            made: Some(Made { title: "Launch checklist".into(), tile: crate::project::tile_at(Some(crate::fixtures::SAMPLE_SITE_FOLDER), &[]) }),
        },
        Item::Activity {
            mark: Mark::Shipper,
            verb: "building the sheet".into(),
            duration: "40s".into(),
            steps: vec![Step {
                glyph: "table",
                text: "Built sheet".into(),
                meta: Some("14 rows".into()),
                running: false,
                failed: false,
                opens: None,
                call: None,
            }],
            closing: Some(("Done.".into(), Some(sheet_checklist()))),
            collapsed: true,
            turn: None,
        },
        Item::Handoff {
            from: Mark::Shipper,
            to: Mark::Scout,
            task: "Watch for changes".into(),
            thread: None,
            made: None,
        },
        Item::Activity {
            mark: Mark::Scout,
            verb: "watching".into(),
            duration: "now".into(),
            steps: vec![Step {
                glyph: "globe",
                text: "Watching staging.example.com".into(),
                meta: Some("Daily".into()),
                running: true,
                failed: false,
                opens: None,
                call: None,
            }],
            closing: None,
            collapsed: true,
            turn: None,
        },
    ]
}

/// 115: a thread long enough to scroll, its tail still live (the handoff chain's watcher running),
/// so the list can sit up off the end for motion spec 4.6's "New messages" pill.
pub fn items_scroll_tail() -> Vec<Item> {
    let mut items: Vec<Item> = (0..16)
        .map(|i| {
            Item::message(
                if i % 2 == 0 { Who::me() } else { Who::priya() },
                "10:42",
                spans(&format!("Plan note {i}: sign-off on the section above.")),
            )
        })
        .collect();
    items.extend(items_104());
    items
}

/// J4: a thread that started `n` (1 or 3) coding sessions, in three states (working, needs you, PR ready).
/// S1: a reply thread under Priya's launch plan: a Pilot asks, the person answers, the Pilot reports.
pub fn thread_replies() -> Vec<Item> {
    vec![
        Item::message(Who::Pilot(Mark::Lead), "10:33", vec![t("I can draft the launch email tonight. Want the waitlist count in the subject line?")]),
        Item::message(Who::me(), "10:35", vec![t("Yes, and keep the name optional like the form.")]),
        Item::message(Who::Pilot(Mark::Lead), "10:36", vec![t("Done. The draft is in the plan under Launch email.")]),
    ]
}

pub fn items_sessions(n: usize) -> Vec<Item> {
    use nova_shell::SessionStatus as S;
    let mut items = vec![Item::message(
        Who::me(),
        "10:40",
        vec![
            at("Shipper", Some(Mark::Shipper)),
            t(" fix the signup form, rename the plans and add the launch page tests."),
        ],
    )];
    // The Pilot answers, and the sub-threads it started hang on its tree under that answer, so
    // everything it started reads under it in order (loose cards pointed at "the count above").
    items.push(Item::message(Who::Pilot(Mark::Shipper), "10:41", vec![t("On it. I'll report back here as each one finishes.")]));
    let all = [
        (Mark::Lead, "Fix the signup form validation", S::Working, 3),
        (
            Mark::Scout,
            "Rename the plans on the launch page",
            S::NeedsYou,
            1,
        ),
        (
            Mark::Shipper,
            "Add tests for the launch page",
            S::PrReady,
            5,
        ),
    ];
    for (i, (who, title, status, files)) in all.into_iter().take(n).enumerate() {
        // The second runs on a linked computer (J7), so the line and the tray row show how one is named.
        let on = (i == 1).then(|| "Studio".into());
        // The one that is done says what it used.
        let used = (status == S::PrReady).then(|| "86K tokens, $0.41".into());
        items.push(session_used(
            session_on(
                spawned_item(Mark::Shipper, who, title, None, Some(status), Some(files)),
                on,
            ),
            used,
        ));
    }
    items
}

/// 102n: what a Pilot did through Sequence's own MCP server, as the store's rows read back (Nova MCP slices 1 and 2):
/// one quiet work row with a step per call, the sub-thread it opened as a folded row, its post, the subagent it
/// started joining with a Working dot, and the question card it asked the person with.
pub fn items_mcp() -> Vec<Item> {
    vec![
        Item::message(
            Who::me(),
            "10:50",
            vec![at("Shipper", Some(Mark::Shipper)), t(" split the launch checklist: take the signup page into its own thread and keep going here.")],
        ),
        mcp_activity(Mark::Shipper, &["read the thread", "opened a sub-thread", "posted"]),
        Item::Handoff { from: Mark::Shipper, to: Mark::Shipper, task: "opened Sub-thread: Check the signup page".into(), thread: None, made: None },
        Item::message(
            Who::Pilot(Mark::Shipper),
            "10:51",
            vec![t("The signup page is in its own sub-thread now. I'll keep the rest of the checklist here and report back when both are done.")],
        ),
        mcp_activity(Mark::Shipper, &["started a subagent", "asked the person"]),
        spawned_item(Mark::Shipper, Mark::Lead, "Compare the signup page with the plan names", None, Some(nova_shell::SessionStatus::Working), Some(3)),
        tool_card(Mark::Shipper, "question", "Ship the signup page today?", "", &["Ship today".into(), "Hold for review".into()], Some(0), None, "10:52"),
        mcp_activity(Mark::Shipper, &["looked up memory", "opened a ticket"]),
        Item::Ticket { mark: Mark::Shipper, title: "Fix the plan names on the signup page".into(), body: "The Team plan still reads Business. Rename it in the page and the price table.".into(), status: "open".into(), id: None },
    ]
}

/// A card a Pilot posted through `thread_post` or `approval_ask`, as the kit card it names: the question card with
/// its choices (`ask`: an `approval_ask` card, its pick going back to the Pilot; `pick`: what the person chose), the
/// approval card (Approve or Deny unless it names its own), the answer card (a Pilot's answer in the answer shape), or
/// a plain post.
/// The tag on a form field's question: `form:<card id>:<field type>:<field id>`. The card id is the stored card's
/// message id, or the waiting approval's id for a vendor CLI's own question (slice 5a).
pub const FORM_TAG: &str = "form:";

/// A form card as one question a field, so the dock pages them (docs/genui-plan.md, slice 3): a pick's or several
/// picks' own choices, a toggle as Yes or No, a short text with none (the chat box takes it). An answered several-picks
/// or text field, and a pick answered in the person's own words, holds its answer as its one choice. `None` for a field type the dock does not know.
pub fn form_cards(mark: Mark, title: &str, fields: &nova_data::serde_json::Value, ask: &str, answers: Option<&nova_data::serde_json::Value>) -> Option<Vec<Item>> {
    use nova_data::serde_json::Value;
    let rows = fields.as_array().filter(|r| !r.is_empty())?;
    let field = |f: &Value| {
        let (id, kind) = (f["id"].as_str()?, f["type"].as_str()?);
        let mut options: Vec<String> = match kind {
            "pick" | "picks" => f["options"].as_array()?.iter().filter_map(|o| o.as_str().map(String::from)).collect(),
            "toggle" => vec!["Yes".into(), "No".into()],
            "text" => vec![],
            _ => return None,
        };
        let picked = answers.and_then(|a| match (kind, &a[id]) {
            ("toggle", Value::Bool(on)) => Some(usize::from(!on)),
            ("pick", Value::String(s)) => match options.iter().position(|o| o == s) {
                Some(at) => Some(at),
                // The person's own words in place of a choice.
                None => {
                    options = vec![s.clone()];
                    Some(0)
                }
            },
            ("picks", Value::Array(v)) => {
                options = vec![v.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")];
                Some(0)
            }
            ("text", Value::String(s)) => {
                options = vec![s.clone()];
                Some(0)
            }
            _ => None,
        });
        let q = Question {
            title: f["label"].as_str()?.to_string().into(),
            options: options.into_iter().map(|o| (o.into(), false)).collect(),
            other: format!("{FORM_TAG}{ask}:{kind}:{id}").into(),
            detail: "".into(),
            picked,
        };
        Some(Item::PilotLine { mark, text: title.to_string().into(), citations: vec![], question: Some(q), id: None, reactions: vec![] })
    };
    rows.iter().map(field).collect()
}

#[allow(clippy::too_many_arguments)]
pub fn tool_card(
    mark: Mark,
    kind: &str,
    title: &str,
    body: &str,
    options: &[String],
    ask: Option<i64>,
    pick: Option<&str>,
    time: &str,
) -> Item {
    let question = |options: Vec<String>| {
        let picked = pick.and_then(|p| options.iter().position(|o| o == p));
        let at = picked.unwrap_or(0);
        let tag = ask
            .map(|id| format!("{}{id}", nova_data::sequence_core::threadtools::ASK_TAG))
            .unwrap_or_default();
        let q = Question {
            title: title.to_string().into(),
            options: options
                .into_iter()
                .enumerate()
                .map(|(i, o)| (o.into(), i == at))
                .collect(),
            other: tag.into(),
            detail: "".into(),
            picked,
        };
        Item::PilotLine {
            mark,
            text: body.to_string().into(),
            citations: vec![],
            question: Some(q),
            id: None,
            reactions: vec![],
        }
    };
    match kind {
        "question" => question(options.to_vec()),
        "approval" if options.is_empty() => question(
            nova_data::sequence_core::threadtools::APPROVAL_OPTIONS
                .iter()
                .map(|o| o.to_string())
                .collect(),
        ),
        "approval" => question(options.to_vec()),
        _ => {
            let text = if body.trim().is_empty() {
                title.to_string()
            } else {
                format!("{title}\n{body}")
            };
            Item::message(Who::Pilot(mark), time, vec![t(&text)])
        }
    }
}

/// A session `agent_spawn` started (`who`, by `by`): its session line, in the state its sub-thread is in (J3).
pub fn spawned_item(
    by: Mark,
    who: Mark,
    task: &str,
    thread: Option<i64>,
    status: Option<nova_shell::SessionStatus>,
    files: Option<u32>,
) -> Item {
    Item::Session {
        by,
        who,
        title: task.to_string().into(),
        status,
        files,
        thread,
        on: None,
        place: None,
        used: None,
        since: None,
    }
}

/// A session line that started at `at` (ms): Details counts its working time from there.
pub fn session_since(mut item: Item, at: Option<i64>) -> Item {
    if let Item::Session { since, .. } = &mut item {
        *since = at;
    }
    item
}

/// A session line that says what its runs used.
pub fn session_used(mut item: Item, used: Option<SharedString>) -> Item {
    if let Item::Session { used: u, .. } = &mut item {
        *u = used;
    }
    item
}

/// What a side thread's runs used, for its line: the tokens in and out as one number, then the cost when a provider
/// reported one ("86K tokens, $0.41"; a cost under a cent reads "under $0.01"). `None` when nothing was reported.
pub fn used_words(
    input_tokens: i64,
    output_tokens: i64,
    cost_micro_usd: Option<i64>,
) -> Option<String> {
    let tokens = (input_tokens.max(0) + output_tokens.max(0)) as u64;
    let cost = cost_micro_usd.filter(|c| *c > 0).map(|c| {
        if c < 5_000 {
            "under $0.01".to_string()
        } else {
            crate::pages::home::data::usd(c as f64 / 1_000_000.0)
        }
    });
    match (tokens, cost) {
        (0, None) => None,
        (0, Some(c)) => Some(c),
        (n, None) => Some(format!(
            "{} {}",
            crate::pages::home::data::tokens(n),
            if n == 1 { "token" } else { "tokens" }
        )),
        (n, Some(c)) => Some(format!(
            "{} {}, {c}",
            crate::pages::home::data::tokens(n),
            if n == 1 { "token" } else { "tokens" }
        )),
    }
}

/// A session line that runs on the linked computer `on` (`None`: this one).
pub fn session_on(mut item: Item, on: Option<SharedString>) -> Item {
    if let Item::Session { on: at, .. } = &mut item {
        *at = on;
    }
    item
}

/// A session line on a linked computer, by that computer's name and icon (`crate::computers::by_key`).
pub fn session_on_computer(mut item: Item, on: Option<crate::computers::Computer>) -> Item {
    if let Item::Session { on: at, place, .. } = &mut item {
        (*at, *place) = (on.as_ref().map(|c| c.name.clone()), on.map(|c| c.icon));
    }
    item
}

impl Item {
    /// Whether this is a session line whose session still runs or waits on the person (the thread stays live).
    pub fn live_session(&self) -> bool {
        matches!(
            self,
            Item::Session {
                status: Some(
                    nova_shell::SessionStatus::Working | nova_shell::SessionStatus::NeedsYou
                ),
                ..
            }
        )
    }
}

impl Item {
    /// An activity item with one more step (other items are returned as they are).
    pub fn with_step(mut self, step: Step) -> Item {
        if let Item::Activity { steps, .. } = &mut self {
            steps.push(step);
        }
        self
    }
}

/// The quiet work row for a Pilot's thread-tool calls: one step per activity row, glyph by tool.
pub fn mcp_activity(mark: Mark, rows: &[&str]) -> Item {
    Item::Activity {
        mark,
        verb: "used the thread tools".into(),
        duration: "".into(),
        steps: rows.iter().map(|r| mcp_step(r)).collect(),
        closing: None,
        collapsed: false,
        turn: None,
    }
}

/// One thread-tool call as a step ("read the thread", "posted", "opened a sub-thread", "reacted", "posted a card").
pub fn mcp_step(text: &str) -> Step {
    let glyph = match text {
        "read the thread" | "looked up memory" => "search",
        "opened a ticket" => "grid-2x2",
        "opened a sub-thread" => "arrow-right",
        _ => "message",
    };
    let mut c = text.chars();
    let text: String = c
        .next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default();
    Step {
        glyph,
        text: text.into(),
        meta: None,
        running: false,
        failed: false,
        opens: None,
        call: None,
    }
}

pub fn items_113() -> Vec<Item> {
    vec![
        Item::message(
            Who::me(),
            "10:50",
            vec![at("Lead", Some(Mark::Lead)), t(" ship the signup form.")],
        ),
        Item::Message {
            who: Who::Pilot(Mark::Lead),
            time: "11:20".into(),
            body: vec![t("Sending Composer 2 for the build.")],
            chip: None,
            brain: None,
            replies: None,
            error: Some(ErrorInfo {
                text: "Claude did not answer in time.".into(),
                detail: "The build took longer than 60 seconds".into(),
                attempts: ["Retry 1", "Retry 2", "Retry 3"]
                    .iter()
                    .map(|a| Step {
                        glyph: "refresh",
                        text: (*a).into(),
                        meta: None,
                        running: false,
                        failed: true,
                        opens: None,
                        call: None,
                    })
                    .collect(),
                sign_in: None,
            }),
            rate_limit: None,
            work: None,
            products: vec![],
            joined: false,
            id: None,
            reactions: vec![],
            quote: None,
        },
    ]
}

pub fn items_114() -> Vec<Item> {
    vec![
        Item::message(
            Who::me(),
            "10:50",
            vec![
                at("Lead", Some(Mark::Lead)),
                t(" rebuild the form with a newsletter checkbox."),
            ],
        ),
        Item::Message {
            who: Who::Pilot(Mark::Lead),
            time: "11:30".into(),
            body: vec![t("Sending Composer 2.")],
            chip: None,
            brain: None,
            replies: None,
            error: None,
            work: None,
            products: vec![],
            joined: false,
            id: None,
            reactions: vec![],
            quote: None,
            rate_limit: Some(RateLimit {
                title: "Composer 2 hit its rate limit".into(),
                body: format!(
                    "Resets at {}. Auto fallback is on, so the next run uses GPT-6.1 Sol.",
                    nova_kit::platform::clock(11, 45)
                )
                .into(),
                // The words already say the next run uses GPT-6.1 Sol, so no switch is offered.
                resume: "Cancel".into(),
                switch_to: "".into(),
            }),
        },
    ]
}

/// A formatted reply with every element the chat draws (102m, the markdown test; sample data only).
pub const MARKDOWN_SAMPLE: &str = "## Launch checklist\n\nThe **signup form** is *live* on staging, with `email` as the only field.\n\n1. Draft the copy\n2. Build the form\n   - email first\n   - name optional\n\n- Watch the links\n- ~~Pop-ups~~ dropped\n\n> Keep the first signup step to one field.\n\n```bash\nnpm run build && npm run deploy -- --target staging --notify launch-team --wait-for-checks --timeout 600\n```\n\n| Page | Broken links |\n|---|---|\n| Home | 0 |\n| Signup | 2 |\n\n[Staging site](https://staging.example.com) has the form.";

/// A Pilot's long reply as it really answers: a verdict, a bold lead, points
/// with bold heads, a path in code and a next step.
pub const STRUCTURED_REPLY: &str = "The launch page is close. Three things are missing before it can go live, and one is a blocker.\n\n**What is missing**\n\n- **Signup check:** the form posts, but nothing confirms the address. Add the one-line check in `site/src/signup/form.tsx` so a typo does not land in the list.\n- **Header link:** the top menu still points at the old page, which now returns a 404 on staging.\n- **Social card:** there is no preview image, so a shared link shows a blank box.\n\n**What is fine**\n\nThe copy reads well, the page loads in under a second, and the mobile layout holds at every width I tried.\n\nWant me to fix the signup check first? It is the only one that loses people.";

/// 102m: a question and the formatted reply.
pub fn items_markdown() -> Vec<Item> {
    vec![
        Item::message(
            Who::me(),
            "10:50",
            vec![
                at("Lead", Some(Mark::Lead)),
                t(" where does the launch stand?"),
            ],
        ),
        Item::message(Who::Pilot(Mark::Lead), "10:52", vec![t(MARKDOWN_SAMPLE)]),
    ]
}

/// 102fl: a reply naming files in code and a web link.
pub fn items_file_links() -> Vec<Item> {
    vec![
        Item::message(Who::me(), "10:50", vec![at("Lead", Some(Mark::Lead)), t(" what changed for the launch?")]),
        Item::message(
            Who::Pilot(Mark::Lead),
            "10:52",
            vec![t("The plan in `docs/plans/LAUNCH-PLAN.md` moves the signup to one field, and `site/src/signup/form.tsx` drops the name. The settings live in `config/site.json`.\n\nThe [staging site](https://staging.example.com) has the form.")],
        ),
    ]
}

pub fn items_112() -> Vec<Item> {
    vec![priya_1031(), max_1050(), researcher_1050(true)]
}

pub fn thinking_105() -> Item {
    Item::Thinking {
        mark: Mark::Lead,
        state: MarkState::Thinking,
        label: "Reading 6 pages".into(),
        subs: vec![
            "staging.example.com/signup".into(),
            "staging.example.com/about".into(),
            "staging.example.com/team".into(),
            "staging.example.com/guide".into(),
            "staging.example.com/blog".into(),
            "staging.example.com/changelog".into(),
        ],
    }
}

/// The line an approval card shows under its title: what the tool will act on, read from its input (a shell command,
/// an address, a file), else the tool's own name. One line: the card cuts it with an ellipsis.
pub fn approval_detail(tool: &str, input: Option<&nova_data::serde_json::Value>) -> String {
    let field = |k: &str| {
        input
            .and_then(|i| i.get(k))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let what = ["command", "url", "file_path", "path", "query"]
        .into_iter()
        .find_map(field);
    what.map(|w| w.lines().next().unwrap_or_default().to_string())
        .or_else(|| {
            input
                .and_then(|i| i.get("title"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| match tool {
            "" | "other" => String::new(),
            t => t.to_string(),
        })
}

pub fn question_106() -> Question {
    Question {
        title: "Which fields should the signup form ask for?".into(),
        options: vec![
            ("Email only".into(), false),
            ("Email and name".into(), true),
            ("Email, name and company".into(), false),
        ],
        other: "Something else".into(),
        detail: "".into(),
        picked: None,
    }
}

pub fn items_105() -> Vec<Item> {
    vec![
        Item::bubble("Which pages still link to the old domain?"),
        thinking_105(),
    ]
}

/// 106c: a Pilot in a channel asks the person with choices (the picked references): the card in the timeline, with its Send.
pub fn items_question_channel() -> Vec<Item> {
    vec![
        priya_1031(),
        Item::message(
            Who::me(),
            "10:50",
            vec![
                at("Lead", Some(Mark::Lead)),
                t(" turn this into the signup form. Send Composer 2 for the build."),
            ],
        ),
        Item::message(
            Who::Pilot(Mark::Lead),
            "10:50",
            vec![t("On it. One call before Composer 2 starts.")],
        ),
        Item::PilotLine {
            mark: Mark::Lead,
            text: "".into(),
            citations: vec![],
            question: Some(question_106()),
            id: None,
            reactions: vec![],
        },
    ]
}

pub fn items_questions(more: bool) -> Vec<Item> {
    let mut items = items_question_channel();
    if let Some(Item::PilotLine {
        question: Some(q), ..
    }) = items.last_mut()
    {
        q.picked = Some(1);
    }
    if more {
        items.push(tool_card(
            Mark::Lead,
            "question",
            "Where do new signups go?",
            "",
            &["The mailing list".into(), "The CRM".into()],
            None,
            None,
            "10:50",
        ));
        items.push(tool_card(
            Mark::Lead,
            "question",
            "Ship the form behind a flag?",
            "",
            &["Behind a flag".into(), "To everyone".into()],
            None,
            None,
            "10:50",
        ));
    } else {
        items.push(Item::message(Who::me(), "10:50", vec![t("Email and name")]));
    }
    items
}

/// 109f: a form of two fields waits in the dock on its first page.
pub fn items_form() -> Vec<Item> {
    let fields = nova_data::serde_json::json!([
        {"id": "fields", "label": "Which fields should the signup form ask for?", "type": "pick", "options": ["Email only", "Email and name", "Email, name and company"]},
        {"id": "confirm", "label": "Send a confirmation email?", "type": "toggle"},
    ]);
    let mut items = vec![Item::bubble("Draft the signup form.")];
    items.extend(form_cards(Mark::Lead, "Two calls to make before I draft it.", &fields, "1", None).unwrap_or_default());
    items
}

/// 201k: what a coding thread's Pilot asks before it builds: four questions, the first in the Ask tray.
pub fn items_coding_ask() -> Vec<Item> {
    let fields = nova_data::serde_json::json!([
        {"id": "fields", "label": "Which fields should the signup form ask for?", "type": "pick", "options": ["Email only", "Email and name", "Email, name and company", "Email, name, company and role"]},
        {"id": "confirm", "label": "Send a confirmation email?", "type": "toggle"},
        {"id": "store", "label": "Where do new signups go?", "type": "pick", "options": ["The users table", "A waitlist table"]},
        {"id": "button", "label": "What should the button say?", "type": "text"},
    ]);
    form_cards(Mark::Shipper, "", &fields, "1", None).unwrap_or_default()
}

/// 109g and 109h: a form of a several-picks field and a short text, either one first.
fn items_form_two(text_first: bool) -> Vec<Item> {
    let mut fields = vec![
        nova_data::serde_json::json!({"id": "pages", "label": "Which pages get the banner?", "type": "picks", "options": ["Home", "Blog", "Docs"]}),
        nova_data::serde_json::json!({"id": "name", "label": "What should the release be called?", "type": "text"}),
    ];
    if text_first {
        fields.reverse();
    }
    let mut items = vec![Item::bubble("Ship the release notes.")];
    items.extend(form_cards(Mark::Lead, "Two things I need before I ship.", &fields.into(), "1", None).unwrap_or_default());
    items
}

pub fn items_form_picks() -> Vec<Item> {
    items_form_two(false)
}

pub fn items_form_text() -> Vec<Item> {
    items_form_two(true)
}

pub fn items_106() -> Vec<Item> {
    vec![
        Item::bubble("Draft the signup form."),
        Item::PilotLine {
            mark: Mark::Lead,
            text: "".into(),
            citations: vec![],
            question: Some(question_106()),
            id: None,
            reactions: vec![],
        },
    ]
}

/// 109c: a links card with two places in this app and one web link.
pub fn items_shown_links() -> Vec<Item> {
    let data = nova_data::serde_json::json!({ "title": "Where to change it", "items": [
        { "label": "Theme", "href": "sequence://setting/theme" },
        { "label": "Lead's tools", "href": "sequence://settings/tools" },
        { "label": "Brand book", "href": "https://staging.example.com/brand" },
    ] });
    vec![
        Item::bubble("Where do I change the theme and Lead's tools?"),
        Item::PilotLine { mark: Mark::Lead, text: "Both are in Settings.".into(), citations: vec![], question: None, id: None, reactions: vec![] },
        Item::Card { kind: "links".into(), data: std::sync::Arc::new(data) },
    ]
}

/// 109i: a trend card, the price-drop shape (docs/genui-plan.md, Show blocks).
pub fn items_shown_trend() -> Vec<Item> {
    let data = nova_data::serde_json::json!({ "label": "Studio plan, per month", "value": "$84", "previous": "$99", "delta": -15.2,
        "series": [99, 99, 97, 98, 95, 92, 93, 88, 86, 84], "better": "down" });
    vec![
        Item::bubble("Did the studio plan get cheaper?"),
        Item::PilotLine { mark: Mark::Lead, text: "Yes, it dropped this month.".into(), citations: vec![], question: None, id: None, reactions: vec![] },
        Item::Card { kind: "trend".into(), data: std::sync::Arc::new(data) },
    ]
}

/// 109j: a compare card, one measure across a few things (docs/genui-plan.md, Show blocks).
pub fn items_shown_compare() -> Vec<Item> {
    let bar = |l: &str, v: f64, s: &str| nova_data::serde_json::json!({ "label": l, "value": v, "shown": s });
    let data = nova_data::serde_json::json!({ "label": "Build time, minutes", "items": [
        bar("Main", 14.0, "14 min"), bar("Docs", 6.0, "6 min"), bar("Native", 21.0, "21 min"), bar("Relay", 3.0, "3 min")],
        "action": { "label": "Speed up Native", "say": "Speed up the native build." } });
    vec![
        Item::bubble("Which build is slowest?"),
        Item::PilotLine { mark: Mark::Lead, text: "Native, at 21 minutes.".into(), citations: vec![], question: None, id: None, reactions: vec![] },
        Item::Card { kind: "compare".into(), data: std::sync::Arc::new(data) },
    ]
}

/// 109k: a rows card, a short table drawn as a list (docs/genui-plan.md, Show blocks).
pub fn items_shown_rows() -> Vec<Item> {
    let data = nova_data::serde_json::json!({ "cols": ["Folder", "Files", "Lines"], "rows": [
        ["docs", "42", "3,100"], ["site", "18", "2,450"], ["native", "96", "18,200"], ["relay", "7", "640"]] });
    vec![
        Item::bubble("How big is each folder?"),
        Item::PilotLine { mark: Mark::Lead, text: "Four folders, native the largest.".into(), citations: vec![], question: None, id: None, reactions: vec![] },
        Item::Card { kind: "rows".into(), data: std::sync::Arc::new(data) },
    ]
}

/// 109d: the status, denied, connect and setting cards, one under the other.
pub fn items_cards() -> Vec<Item> {
    let setting = nova_data::serde_json::json!({ "title": "Appearance", "items": [{ "key": "text_size" }, { "key": "show_marks" }, { "key": "notify_mentions" }] });
    vec![
        Item::bubble("Tidy the sidebar and post the notes."),
        Item::Card { kind: "setting".into(), data: std::sync::Arc::new(setting) },
        Item::Status(vec![("Model".into(), "Sonnet 5.5".into()), ("Permission".into(), "Ask first".into())]),
        Item::Denied { what: "Post to Slack".into(), why: "Tools are off for Lead.".into(), link: "tools".into() },
        Item::Connect { connector: "slack".into(), name: "Slack".into() },
    ]
}

pub fn items_107() -> Vec<Item> {
    vec![
        Item::bubble("Which pages are missing alt text?"),
        Item::line(
            Mark::Lead,
            "Two: the home hero and the team photo on About.",
        ),
    ]
}

/// 107's DM under its settings panel: the alt-text answer came from a run, so the panel's Now card has steps to list.
pub fn items_107_settings() -> Vec<Item> {
    let mut items = vec![Item::bubble("Which pages are missing alt text?")];
    let mut reply = Item::message(
        Who::Pilot(Mark::Lead),
        "10:52",
        vec![t("Two: the home hero and the team photo on About.")],
    );
    if let Item::Message { work, .. } = &mut reply {
        let step = |glyph: &'static str, text: &str, meta: Option<&str>, running: bool| Step {
            glyph,
            text: text.into(),
            meta: meta.map(Into::into),
            running,
            failed: false,
            opens: None,
            call: None,
        };
        *work = Some(Work {
            duration: "14s".into(),
            steps: vec![
                step("globe", "Opened the site map", None, false),
                step("search", "Searched 12 pages for images", None, false),
                step("file", "Read the About page", None, false),
                step("check", "Checking alt text on the home hero", None, true),
            ],
            collapsed: true,
            turn: None,
        });
    }
    items.push(reply);
    items
}

pub fn items_108() -> Vec<Item> {
    vec![
        Item::bubble("What did we decide on the launch so far?"),
        Item::PilotLine {
            mark: Mark::Lead,
            text: "Three decisions so far.".into(),
            citations: vec![
                (
                    "Keep the first signup step to one field".into(),
                    "#site-launch, Sep 12".into(),
                ),
                (
                    "Launch on a Tuesday morning".into(),
                    "Launch plan doc, Oct 3".into(),
                ),
                ("No pop-ups on the home page".into(), "DM, Aug 30".into()),
            ],
            question: None,
            id: None,
            reactions: vec![],
        },
    ]
}

/// A direct thread with a person: their bubbles on the left, the person's on the right.
pub fn items_priya() -> Vec<Item> {
    vec![
        Item::message(Who::priya(), "10:12", vec![t("Did the signup copy land?")]),
        Item::bubble("Yes, email first and name optional."),
        Item::message(Who::priya(), "10:14", vec![t("Great. I will tell Alex.")]),
    ]
}

/// 105w: the work of a direct turn folded into one quiet line among the bubbles.
/// 102a: the person calls on Codex, which has no model yet: the card asks which model and effort.
pub fn items_model_card() -> Vec<Item> {
    let ask = Item::message(
        Who::me(),
        "10:52",
        vec![
            at("Codex", None),
            t(" build the signup table. Claude Code reviews."),
        ],
    );
    vec![
        priya_1031(),
        ask,
        Item::ModelPick(super::turn::card("codex", "Codex", "codex")),
    ]
}

/// 102b (363): the same call on Claude Code — every provider asked this way gets the card.
pub fn items_claude_card() -> Vec<Item> {
    let ask = Item::message(
        Who::me(),
        "10:52",
        vec![
            at("Claude", None),
            t(" draft the signup table. Codex checks it."),
        ],
    );
    vec![
        priya_1031(),
        ask,
        Item::ModelPick(super::turn::card("claude", "Claude Code", "claude")),
    ]
}

/// Plain agents in the sample channel: Claude Code on its picked model, Codex not yet.
pub fn sample_agents() -> Vec<AgentChip> {
    let chip = |id: &str, name: &str, model: &str| AgentChip {
        id: id.into(),
        name: name.into(),
        agent: id.into(),
        model: model.into(),
    };
    vec![
        chip("claude", "Claude Code", "Opus 5.5 High"),
        chip("codex", "Codex", ""),
    ]
}

/// The 102b channel: Codex on its picked model, Claude Code waits on the card's pick.
pub fn sample_agents_claude_waiting() -> Vec<AgentChip> {
    let chip = |id: &str, name: &str, model: &str| AgentChip {
        id: id.into(),
        name: name.into(),
        agent: id.into(),
        model: model.into(),
    };
    vec![
        chip("claude", "Claude Code", ""),
        chip("codex", "Codex", "GPT-6 Luna High"),
    ]
}

/// 212: Lead drives the browser beside the chat. The person's ask, then Lead's work open while it runs (the page it
/// opened, what it read, the click it is making), as any direct thread draws a running turn.
pub fn items_212() -> Vec<Item> {
    let step = |glyph: &'static str, text: &str, meta: Option<&str>, running: bool| Step {
        glyph,
        text: text.into(),
        meta: meta.map(Into::into),
        running,
        failed: false,
        opens: None,
        call: None,
    };
    vec![
        Item::bubble("Check the staging signup page and note what breaks."),
        Item::Seen { mine: true },
        Item::Activity {
            mark: Mark::Lead,
            verb: "working".into(),
            duration: "8s".into(),
            steps: vec![
                step("globe", "Opened staging.example.com", None, false),
                step("eye", "Read the signup form", None, false),
                // The click is the pointer; the approval card's glyph is its own.
                step("pointer", "Clicking Join", Some("2s"), true),
            ],
            closing: None,
            collapsed: false,
            turn: None,
        },
    ]
}

/// 105w: Grok Bot's DM (the picked references): a day divider, the person's bubble, the finished work folded into one quiet line,
/// a run of two Pilot bubbles with its mark beside the last; then the person's next ask, "Seen" under it, and the
/// Pilot's work open inline while it runs (its mark drawing, the step shimmering).
/// 105l: a walk-away run's chat at its end: the brief, its work, the reply and the result card.
pub fn items_leave() -> Vec<Item> {
    use super::leave::{merge_word, DISCARD, RESULT_TAG, VIEW_THREAD};
    let step = |glyph: &'static str, text: &str, meta: Option<&str>| Step {
        glyph,
        text: text.into(),
        meta: meta.map(Into::into),
        running: false,
        failed: false,
        opens: None,
        call: None,
    };
    vec![
        Item::Day("Today 10:20".into()),
        Item::bubble("Add a newsletter checkbox to the signup form, off by default."),
        Item::Activity {
            mark: Mark::Lead,
            verb: "worked".into(),
            duration: "1m 12s".into(),
            steps: vec![step("file", "Read src/signup/SignupForm.tsx", None), step("code", "Edited src/signup/SignupForm.tsx", Some("+9 -1")), step("code", "Edited src/signup/useSignup.ts", Some("+4")), step("play", "Ran npm test", Some("12 passed"))],
            closing: None,
            collapsed: true,
            turn: None,
        },
        Item::line(Mark::Lead, "The checkbox is in, off by default, and the form's tests pass."),
        Item::PilotLine {
            mark: Mark::Lead,
            text: "".into(),
            citations: vec![],
            question: Some(Question {
                title: "Result".into(),
                options: vec![(merge_word("main").into(), true), (VIEW_THREAD.into(), false), (DISCARD.into(), false)],
                other: format!("{RESULT_TAG}0").into(),
                detail: "Changed 2 files, +13 \u{2212}1, on branch seq/newsletter-checkbox (merges into main).".into(),
                picked: None,
            }),
            id: None,
            reactions: vec![],
        },
    ]
}

/// 105o: 105w's chat with its Worked row opened, and the step that opened a sub-thread among the rest.
pub fn items_105o() -> Vec<Item> {
    let mut items = items_105w();
    for item in &mut items {
        if let Item::Activity { collapsed, steps, verb, .. } = item {
            if verb.as_ref() == "worked" {
                *collapsed = false;
                steps.push(Step { opens: Some(1), ..mcp_step("opened a sub-thread") });
                break;
            }
        }
    }
    items
}

/// 105t: 105o's open run with a tool load as the provider stored it, a long path and a failed command.
pub fn items_105t() -> Vec<Item> {
    let mut items = items_105o();
    for item in &mut items {
        if let Item::Activity { collapsed: false, steps, .. } = item {
            let step = |glyph, text: &str, failed| Step { glyph, text: text.into(), meta: None, running: false, failed, opens: None, call: None };
            steps.insert(0, step("wrench", "Loaded tools select:mcp__seq__delegate,mcp__seq__await,mcp__seq__whereami,mcp__seq__workspace,mcp__seq__memory_read", false));
            steps.push(step("code", "Edited site/pages/about/team/members/leadership/profiles/board/advisors/index.html", false));
            steps.push(step("play", "Ran npm run check-links", true));
            break;
        }
    }
    items
}

pub fn items_105w() -> Vec<Item> {
    vec![
        Item::Day("Today 10:20".into()),
        Item::bubble("Which pages still link to the old domain?"),
        Item::Activity {
            mark: Mark::Lead,
            verb: "worked".into(),
            duration: "1m".into(),
            steps: vec![
                Step {
                    glyph: "globe",
                    text: "Opened staging.example.com/about".into(),
                    meta: None,
                    running: false,
                    failed: false,
                    opens: None,
                    call: None,
                },
                Step {
                    glyph: "globe",
                    text: "Opened staging.example.com/blog".into(),
                    meta: None,
                    running: false,
                    failed: false,
                    opens: None,
                    call: None,
                },
                Step {
                    glyph: "search",
                    text: "Searched for old-domain.com".into(),
                    meta: Some("6 hits".into()),
                    running: false,
                    failed: false,
                    opens: None,
                    call: None,
                },
            ],
            closing: None,
            collapsed: true,
            turn: None,
        },
        Item::line(
            Mark::Lead,
            "Two pages still link to the old domain: About and Blog.",
        ),
        Item::line(Mark::Lead, "I can fix both links on staging now."),
        Item::bubble("Yes, fix both."),
        Item::Seen { mine: true },
        Item::Activity {
            mark: Mark::Lead,
            verb: "working".into(),
            duration: "12s".into(),
            steps: vec![
                Step {
                    glyph: "file",
                    text: "Read about.html".into(),
                    meta: None,
                    running: false,
                    failed: false,
                    opens: None,
                    call: None,
                },
                Step {
                    glyph: "code",
                    text: "Editing about.html".into(),
                    meta: Some("+2 -2".into()),
                    running: true,
                    failed: false,
                    opens: None,
                    call: None,
                },
            ],
            closing: None,
            collapsed: true,
            turn: None,
        },
    ]
}


/// 1127: a Pilot DM whose `delegate` call started the named coding sub-thread on the asked model.
/// 1127: a Pilot in its direct message starts a coding sub-thread the person asked for. One action, one row: the
/// kit's session line carries the sub-thread's title and state, the Pilot's sentence says it back; no step row
/// repeats it (the real step reads "Started a thread" with the child as its target, `event.rs`'s delegate phrase).
pub fn items_dm_delegate() -> Vec<Item> {
    vec![
        Item::Day("Today 10:31".into()),
        Item::bubble("start a coding thread for me under a Sonnet 5.5 subagent, call it tree drawing"),
        // The answer first, the sub-thread on its tree under it, as a channel draws it.
        Item::line(Mark::Lead, "Started tree drawing on Sonnet 5.5. I'll report back when it finishes."),
        spawned_item(
            Mark::Lead,
            crate::real::agent_mark("claude"),
            "tree drawing",
            Some(42),
            Some(nova_shell::SessionStatus::Working),
            None,
        ),
    ]
}

/// 102w: a Pilot's work lands in the channel as chips anyone can open (a sheet, a diagram), read off its turn's events
/// by the same builder the person's data uses.
pub fn items_products() -> Vec<Item> {
    use nova_data::serde_json::json;
    let ask = Item::message(
        Who::me(),
        "10:50",
        vec![
            at("Lead", Some(Mark::Lead)),
            t(" make the page list a sheet and draw the signup flow."),
        ],
    );
    let mut items = vec![priya_1031(), ask];
    let mut b = super::real::Builder::new(false, Mark::Lead);
    let events = [
        json!({"type": "text", "delta": "On it. One sheet of every page and its status, and the flow as a diagram."}),
        json!({"type": "step", "kind": "read", "label": "Read", "target": "docs/launch-plan.md", "status": "done"}),
        json!({"type": "step", "kind": "edit", "label": "Wrote", "target": "out/launch-pages.csv", "status": "done", "added": 24}),
        json!({"type": "artifact", "key": "signup-flow", "title": "Signup flow", "path": "", "kind": "svg"}),
        json!({"type": "text", "delta": "Both are ready. Four pages still need copy."}),
    ];
    // 10:51:00 on: the work takes 42 seconds.
    let base = 1_700_000_000_000;
    for (i, e) in events.iter().enumerate() {
        b.event(&mut items, e, base + i as i64 * 14_000);
    }
    for i in items.iter_mut().skip(2) {
        if let Item::Message { time, .. } = i {
            *time = "10:51".into();
        }
    }
    items
}

pub fn items_109() -> Vec<Item> {
    vec![
        Item::bubble("Look at the header on the signup page."),
        Item::Thinking {
            mark: Mark::Lead,
            state: MarkState::Thinking,
            label: "Listening".into(),
            subs: vec![],
        },
    ]
}

pub fn items_110() -> Vec<Item> {
    vec![
        Item::Bubble {
            text: "Highlight Early access on the signup page.".into(),
            attachment: None,
            screenshot: true,
            id: None,
            reactions: vec![],
            quote: None,
            spans: vec![],
        },
        Item::line(
            Mark::Lead,
            "Got it. Early access gets the outline and the New label.",
        ),
    ]
}

pub fn items_111() -> Vec<Item> {
    vec![
        Item::Bubble {
            text: "".into(),
            attachment: Some("launch-plan.pdf".into()),
            screenshot: false,
            id: None,
            reactions: vec![],
            quote: None,
            spans: vec![],
        },
        Item::line(Mark::Lead, "Read it. Six pages, three milestones."),
    ]
}

/// g01 (394): a chat of the person and its Pilots — every plain line is for them all
/// (`chat_turn_with`): two person lines, each answered by both Pilots.
pub fn items_group_solo() -> Vec<Item> {
    vec![
        Item::message(
            Who::me(),
            "10:31",
            vec![t("Read the launch plan once more before the build starts.")],
        ),
        Item::message(
            Who::Pilot(Mark::Lead),
            "10:32",
            vec![t("On it. Checking the plan against the checklist.")],
        ),
        Item::message(
            Who::Pilot(Mark::Scout),
            "10:32",
            vec![t("Watching staging while it builds.")],
        ),
        Item::message(
            Who::me(),
            "10:34",
            vec![t("Also flag any page still linking to the old domain.")],
        ),
        Item::message(
            Who::Pilot(Mark::Lead),
            "10:35",
            vec![t("Two: About and Blog. Adding them to the checklist.")],
        ),
        Item::message(
            Who::Pilot(Mark::Scout),
            "10:36",
            vec![t("I will watch both for the fix.")],
        ),
    ]
}

/// g03 (686): the person and six Pilots in one chat: the four presets and two coding agents, each in its own look.
pub fn items_group_pilots() -> Vec<Item> {
    let [r, s, a, i, claude, codex] = group_pilots();
    vec![
        Item::message(
            Who::me(),
            "10:31",
            vec![t("Everyone: status on the launch before the build starts.")],
        ),
        Item::message(
            Who::Pilot(r),
            "10:32",
            vec![t("Plan checked against the checklist; two pages left.")],
        ),
        Item::message(
            Who::Pilot(s),
            "10:33",
            vec![t("Staging is green. Watching it while it builds.")],
        ),
        Item::message(
            Who::Pilot(a),
            "10:34",
            vec![t("Checklist has 14 rows, 12 done.")],
        ),
        Item::message(
            Who::Pilot(i),
            "10:35",
            vec![t("Copy for the signup page is in review.")],
        ),
        Item::message(
            Who::Pilot(claude),
            "10:36",
            vec![t("The form is built; tests pass.")],
        ),
        Item::message(
            Who::Pilot(codex),
            "10:37",
            vec![t("Fixing the two broken links now.")],
        ),
    ]
}

/// The g03 Pilots, in the order they speak.
pub fn group_pilots() -> [Mark; 6] {
    [
        Mark::Lead,
        Mark::Scout,
        Mark::Shipper,
        Mark::Reviewer,
        crate::real::agent_mark("claude"),
        crate::real::agent_mark("codex"),
    ]
}

/// g02 (394): several people and the bots — people talk in plain lines unanswered, and an @ call visibly
/// routes to its Pilot (the mention in the caller's line, that Pilot's answer next).
pub fn items_group_team() -> Vec<Item> {
    vec![
        Item::message(
            Who::priya(),
            "10:31",
            vec![t("Plan is locked: email first, name optional.")],
        ),
        Item::message(
            Who::me(),
            "10:33",
            vec![t("Thanks, building the form today.")],
        ),
        Item::message(
            Who::alex(),
            "10:36",
            vec![
                at("Shipper", Some(Mark::Shipper)),
                t(" turn the plan into the launch checklist."),
            ],
        ),
        Item::message(
            Who::Pilot(Mark::Shipper),
            "10:37",
            vec![t("Checklist built, 14 rows, one per page.")],
        ),
        Item::message(
            Who::alex(),
            "10:38",
            vec![
                at("Lead", Some(Mark::Lead)),
                t(" check staging for broken links."),
            ],
        ),
        Item::message(
            Who::Pilot(Mark::Lead),
            "10:40",
            vec![t(
                "Two links broken on the signup page; noted in the checklist.",
            )],
        ),
    ]
}

/// A group chat's model (394): a Direct chat of people and Pilots — the channel's flat rows, each named and
/// timed by its speaker, no thread chrome.
fn group(key: &str, name: &str, items: Vec<Item>, members: Members) -> ThreadModel {
    ThreadModel {
        key: key.to_string().into(),
        kind: Kind::Group,
        name: name.into(),
        placeholder: format!("Message {name}").into(),
        model_icon: "",
        model: "".into(),
        items,
        goal: None,
        pilot: None,
        members: Some(members),
        real: None,
    }
}

// A channel carries no goal: agents work in its threads.
fn channel(key: &str, items: Vec<Item>) -> ThreadModel {
    ThreadModel {
        key: key.to_string().into(),
        kind: Kind::Channel,
        name: key.to_string().into(),
        placeholder: format!("Message #{key}").into(),
        // A channel shows no model: a Pilot's is in its profile, an agent's on its header chip.
        model_icon: "",
        model: "".into(),
        items,
        goal: None,
        pilot: None,
        members: Some(Members::sample()),
        real: None,
    }
}

/// The sample coding thread ("Signup form", started from #site-launch): what the person asked, the agent's reply with
/// its steps, a second ask the agent is working on, and one message waiting in the queue.
fn coding_thread(key: &str) -> ThreadModel {
    let step = |glyph, text: &str, meta: Option<&str>, running| Step {
        glyph,
        text: text.to_string().into(),
        meta: meta.map(|m| m.to_string().into()),
        running,
        failed: false,
        opens: None,
        call: None,
    };
    let reply = |time: &str, text: &str, duration: &str, steps: Vec<Step>| Item::Message {
        who: Who::Pilot(Mark::Shipper),
        time: time.to_string().into(),
        body: if text.is_empty() {
            vec![]
        } else {
            vec![t(text)]
        },
        chip: None,
        brain: None,
        replies: None,
        error: None,
        rate_limit: None,
        // As the store's turns arrive: open or closed as the person's Steps choice says (`appearance::steps_open`).
        work: Some(Work {
            duration: duration.to_string().into(),
            steps,
            collapsed: true,
            turn: None,
        }),
        products: vec![],
        joined: false,
        id: None,
        reactions: vec![],
        quote: None,
    };
    let items = vec![
        Item::message(Who::me(), "10:42", vec![t("Build the signup form from the launch plan. Email only, with the consent line under the button.")]),
        reply(
            "10:44",
            "The form is built and its tests pass. It posts to /api/signup and shows the consent line under the button.",
            "1m 52s",
            vec![
                step("file", "Read docs/launch-plan.md", None, false),
                step("search", "Searched for signup", Some("4 files"), false),
                step("code", "Edited src/signup/SignupForm.tsx", Some("+11 -1"), false),
                step("code", "Edited src/signup/useSignup.ts", Some("+10"), false),
                step("play", "Ran npm test", Some("12 passed"), false),
            ],
        ),
        Item::message(Who::me(), "10:51", vec![t("Add the newsletter checkbox, off by default.")]),
        reply("10:51", "", "14s", vec![step("file", "Read src/signup/SignupForm.tsx", None, false), step("code", "Editing src/signup/SignupForm.tsx", None, true)]),
    ];
    let model = "Opus 5.5";
    ThreadModel {
        key: key.to_string().into(),
        kind: Kind::Channel,
        name: "Signup form".into(),
        placeholder: "Ask for a change".into(),
        model_icon: nova_kit::catalog::model_icon(model).unwrap_or(""),
        model: model.into(),
        items,
        goal: Some(Goal {
            title: "".into(),
            steps: vec![],
            queue: vec!["Then open the pull request".into()],
            paused: false,
        }),
        pilot: None,
        members: None,
        real: None,
    }
}

/// The sample sub-thread a channel session row opens when it has no stored thread (the scenes' fixture): the same
/// shape as the sample coding thread, titled and spoken for by that row, with a waiting approval for a needs-you row.
/// A sample thread's context use, so the ring draws every way: the reference coding thread sits at 62%, the launch
/// page rename past the mark where the ring says its figure, and Lead's own chat at 29% for its Details. A stored
/// thread has none until a run says.
pub fn sample_context(m: &ThreadModel) -> Option<super::strip::ContextUse> {
    let used = match () {
        _ if m.real.is_some() => return None,
        _ if m.key.as_ref() == crate::pages::surfaces::SAMPLE_THREAD => 124_000,
        _ if m.key.starts_with("session:") && m.name.contains("Rename the plans") => 164_000,
        _ if m.key.as_ref() == "dm:Lead" => 58_000,
        _ => return None,
    };
    Some(super::strip::ContextUse { used, window: 200_000 })
}

/// Where a sample sub-thread runs: the reference folder, on a branch named for its task.
pub fn sample_origin(row: &super::sessions::Row) -> crate::pages::surfaces::origin::Origin {
    let branch = match () {
        _ if row.title.contains("Rename the plans") => "feat/plan-names",
        _ if row.title.contains("Add tests") => "test/launch-page",
        _ => "fix/signup-form",
    };
    // The sample's sub-threads run in the site project, so they wear its tile as the sidebar's row does.
    crate::pages::surfaces::origin::Origin { from: None, branch: Some(branch.into()), status: row.status, tile: crate::fixtures::sample_tile("signup-form"), ..crate::pages::surfaces::origin::Origin::sample() }
}

pub fn sample_subthread(row: &super::sessions::Row) -> ThreadModel {
    let key = format!("session-sample:{}", row.key());
    let mut m = coding_thread(&key);
    m.name = row.title.clone();
    m.placeholder = "Ask for a change".into();
    let step = |glyph, text: &str, meta: Option<&str>, running| Step {
        glyph,
        text: text.to_string().into(),
        meta: meta.map(|m| m.to_string().into()),
        running,
        failed: false,
        opens: None,
        call: None,
    };
    let (asked, answered, steps, follow_up, working_steps): (&str, &str, Vec<Step>, &str, Vec<Step>) = if row.title.contains("Rename the plans") {
        (
            "Rename the plans on the launch page.",
            "The launch page now says Personal, Team and Enterprise, and the comparison table matches.",
            vec![
                step("file", "Read src/pages/launch.tsx", None, false),
                step("search", "Searched for plan names", Some("3 files"), false),
                step("code", "Edited src/pages/launch.tsx", Some("+8 -6"), false),
                step("play", "Ran npm test", Some("18 passed"), false),
            ],
            "Keep the old names out of the price table footnote.",
            vec![step("file", "Read src/pages/launch.tsx", None, false), step("code", "Editing src/pages/launch.tsx", None, true)],
        )
    } else if row.title.contains("Add tests") {
        (
            "Add tests for the launch page.",
            "The launch page tests cover the hero, the plan names and the signup form states.",
            vec![
                step("file", "Read src/pages/launch.tsx", None, false),
                step("code", "Edited src/pages/launch.test.tsx", Some("+46"), false),
                step("play", "Ran npm test", Some("24 passed"), false),
            ],
            "Open the pull request when the suite is green.",
            vec![
                step("play", "Ran npm test", Some("24 passed"), false),
                step("git-branch", "Prepared the pull request", Some("3 files"), false),
            ],
        )
    } else {
        (
            "Fix the signup form validation.",
            "The form validates email before submit, keeps the consent line visible and shows one inline error.",
            vec![
                step("file", "Read docs/launch-plan.md", None, false),
                step("search", "Searched for signup", Some("4 files"), false),
                step("code", "Edited src/signup/SignupForm.tsx", Some("+11 -1"), false),
                step("code", "Edited src/signup/useSignup.ts", Some("+10"), false),
                step("play", "Ran npm test", Some("12 passed"), false),
            ],
            "Add the newsletter checkbox, off by default.",
            vec![step("file", "Read src/signup/SignupForm.tsx", None, false), step("code", "Editing src/signup/SignupForm.tsx", None, true)],
        )
    };
    if let Some(Item::Message { body, .. }) = m.items.get_mut(0) {
        *body = vec![t(asked)];
    }
    if let Some(Item::Message { body, work: Some(work), .. }) = m.items.get_mut(1) {
        *body = vec![t(answered)];
        work.steps = steps;
    }
    if let Some(Item::Message { body, .. }) = m.items.get_mut(2) {
        *body = vec![t(follow_up)];
    }
    if let Some(Item::Message { body, work: Some(work), .. }) = m.items.get_mut(3) {
        work.steps = working_steps;
        if row.status == Some(nova_shell::SessionStatus::PrReady) {
            *body = vec![t("The suite is green and the pull request is ready.")];
            for s in &mut work.steps {
                s.running = false;
            }
        }
    }
    for i in &mut m.items {
        if let Item::Message { who: who @ Who::Pilot(_), .. } = i {
            *who = Who::Pilot(row.who);
        }
    }
    if row.status == Some(nova_shell::SessionStatus::NeedsYou) {
        m.items.push(Item::PilotLine {
            mark: row.who,
            text: "The launch copy is ready to replace.".into(),
            citations: vec![],
            question: Some(Question {
                title: "Replace the launch page plans?".into(),
                options: vec![("Allow".into(), false), ("Deny".into(), false)],
                other: "".into(),
                detail: "Edit src/pages/launch.tsx".into(),
                picked: None,
            }),
            id: None,
            reactions: vec![],
        });
        if let Some(g) = m.goal.as_mut() {
            g.queue.clear();
        }
    }
    if row.status == Some(nova_shell::SessionStatus::PrReady) {
        if let Some(g) = m.goal.as_mut() {
            g.queue.clear();
        }
    }
    m
}

pub fn dm(name: &str, items: Vec<Item>) -> ThreadModel {
    let pilot = crate::fixtures::pilot(name);
    ThreadModel {
        key: format!("dm:{name}").into(),
        kind: Kind::Dm,
        name: name.to_string().into(),
        placeholder: format!("Message {name}").into(),
        model_icon: "xai",
        model: "Grok 4".into(),
        items,
        goal: None,
        pilot: pilot.map(|m| {
            // The live state follows the pilot's status (marks::State::from_status: watching is idle).
            let (status, label) = match m {
                Mark::Lead => ("working", "Working"),
                Mark::Scout => ("watching", "Watching 2"),
                _ => ("idle", "Idle"),
            };
            let (state, status) = (MarkState::from_status(status), label);
            (m, state, SharedString::from(status))
        }),
        members: None,
        real: None,
    }
}

impl ChatSource for Fixtures {
    fn thread(&self, key: &str) -> ThreadModel {
        match key {
            // A new thread starts with people: no agent and no model.
            "new" => ThreadModel {
                key: "new".into(),
                kind: Kind::NewThread,
                name: "New thread".into(),
                placeholder: "Message".into(),
                model_icon: "",
                // The sample's last-used model, in the box as on the person's data (T3 Code's sticky model).
                model: "Opus 5.5".into(),
                items: vec![],
                goal: None,
                pilot: None,
                members: None,
                real: None,
            },
            // The running app's #site-launch: 102 and 103 in order, then 113 and 114.
            "site-launch" => {
                let mut items = items_102();
                items.push(Item::message(
                    Who::Pilot(Mark::Lead),
                    "10:58",
                    vec![t("Tracking this as a goal. Build is running.")],
                ));
                items.extend(items_113());
                items.extend(items_114());
                channel(key, items)
            }
            "launch-film" => channel(key, items_104()),
            // 201 and its states: the sample coding thread, in the chat view a person's coding thread is drawn with.
            crate::pages::surfaces::SAMPLE_THREAD => coding_thread(key),
            // The group chats (394): "focus room" is the person and its Pilots, "Launch crew" people and bots.
            "dm:group-solo" => group(key, "focus room", items_group_solo(), Members::solo()),
            "dm:group-pilots" => group(
                key,
                "pilots",
                items_group_pilots(),
                Members::with_pilots(group_pilots().to_vec()),
            ),
            "dm:group-team" => group(key, "Launch crew", items_group_team(), Members::crew()),
            k if k.starts_with("dm:") => {
                let name = &k[3..];
                match name {
                    "Lead" => {
                        let mut items = items_108();
                        items.extend(items_110());
                        items.extend(items_107());
                        items.extend(items_106());
                        dm(name, items)
                    }
                    "Priya Shah" => dm(name, items_priya()),
                    // 526: the first Pilot right after onboarding: the welcome's mark, Claude Code picked, its
                    // default model (the one a Pilot with no model of its own shows), nothing said yet.
                    n if n == crate::fixtures::FIRST_PILOT.0 => {
                        let model = nova_data::Api::list_models()
                            .provider("claude")
                            .and_then(|p| p.models.first())
                            .map_or("Sonnet 5.5".into(), |m| {
                                m.label.clone().unwrap_or(m.name.clone())
                            });
                        let mut m = dm(name, vec![]);
                        m.pilot = Some((
                            crate::fixtures::FIRST_PILOT.1,
                            MarkState::Idle,
                            "Idle".into(),
                        ));
                        m.model_icon = nova_kit::catalog::model_icon(&model).unwrap_or("");
                        m.model = model.into();
                        m
                    }
                    _ => dm(name, vec![]),
                }
            }
            k => channel(k, vec![]),
        }
    }

    fn mentions(&self) -> Vec<Mention> {
        vec![
            Mention {
                name: "Lead".into(),
                hint: "Pilot".into(),
                face: Face::Mark(Mark::Lead),
                provider: "claude".into(),
                owner: "".into(),
                detail: "".into(),
                insert: None,
            },
            Mention {
                name: "Scout".into(),
                hint: "Pilot".into(),
                face: Face::Mark(Mark::Scout),
                provider: "codex".into(),
                owner: "".into(),
                detail: "".into(),
                insert: None,
            },
            Mention {
                name: "Shipper".into(),
                hint: "Pilot".into(),
                face: Face::Mark(Mark::Shipper),
                provider: "claude".into(),
                owner: "".into(),
                detail: "".into(),
                insert: None,
            },
            Mention {
                name: "Reviewer".into(),
                hint: "Pilot".into(),
                face: Face::Mark(Mark::Reviewer),
                provider: "gemini".into(),
                owner: "".into(),
                detail: "".into(),
                insert: None,
            },
            Mention {
                name: "Priya Shah".into(),
                hint: "Away".into(),
                face: Face::Person {
                    initials: "PS".into(),
                    fill: crate::people::fill("Priya Shah"),
                },
                provider: "".into(),
                owner: "".into(),
                detail: "".into(),
                insert: None,
            },
            Mention {
                name: "Alex Kim".into(),
                hint: "Design".into(),
                face: Face::Person {
                    initials: "AK".into(),
                    fill: crate::people::fill("Alex Kim"),
                },
                provider: "".into(),
                owner: "".into(),
                detail: "".into(),
                insert: None,
            },
            super::refs::routine_mention("Weekly launch digest", "Every Friday at 9:00"),
            super::refs::routine_mention("Staging link check", "Every 2 hours"),
            Mention {
                name: "Tracker".into(),
                hint: "Plugin".into(),
                face: Face::Icon("plug"),
                provider: "".into(),
                owner: "".into(),
                detail: "connected".into(),
                insert: Some(super::refs::tool_token("Tracker").into()),
            },
            Mention {
                name: "Issue sync".into(),
                hint: "Plugin".into(),
                face: Face::Icon("plug"),
                provider: "".into(),
                owner: "".into(),
                detail: "needs attention".into(),
                insert: Some(super::refs::tool_token("Issue sync").into()),
            },
        ]
    }

    fn commands(&self) -> Vec<Command> {
        vec![
            Command {
                name: "/btw".into(),
                description: "Ask a side question".into(),
                immediate: false,
                kind: nova_kit::controls::composer::CommandKind::Slash,
                insert: None,
            },
            Command {
                name: "/queue".into(),
                description: "Add to next turn".into(),
                immediate: false,
                kind: nova_kit::controls::composer::CommandKind::Slash,
                insert: None,
            },
            Command {
                name: "/stop".into(),
                description: "Stop the run".into(),
                immediate: true,
                kind: nova_kit::controls::composer::CommandKind::Slash,
                insert: None,
            },
            Command {
                name: "/model".into(),
                description: "Choose an agent's model and effort".into(),
                immediate: false,
                kind: nova_kit::controls::composer::CommandKind::Slash,
                insert: None,
            },
        ]
        .into_iter()
        .chain(super::tools::chat_commands())
        .collect()
    }
}

/// The commands the sample's ACP agent reports (scene 102ac).
pub fn sample_agent_commands() -> Vec<nova_data::sequence_core::AgentCommand> {
    let c = |name: &str, description: &str, hint: Option<&str>| nova_data::sequence_core::AgentCommand { name: name.into(), description: description.into(), hint: hint.map(String::from) };
    vec![c("review", "Review the branch", None), c("search", "Search the web", Some("query to search for")), c("memory", "Show what it remembers", None), c("restore", "Go back to a checkpoint", Some("checkpoint id"))]
}

/// Shared mention catalogue (avoids scanning skills/commands when only `@` mentions are needed).
pub fn shared_mentions(cx: &gpui::App) -> Rc<Vec<Mention>> {
    Rc::new(source(cx).mentions())
}

/// Shared slash-command catalogue (avoids querying threads/automations/connectors when only `/` commands are needed).
pub fn shared_commands(cx: &gpui::App) -> Rc<Vec<Command>> {
    let s = source(cx);
    Rc::new(super::tools::slash_list(
        &super::tools::skills(cx),
        &super::tools::workspace_commands(cx),
        s.commands(),
    ))
}

/// Shared catalogue handles for composers.
pub fn shared(cx: &gpui::App) -> (Rc<Vec<Mention>>, Rc<Vec<Command>>) {
    (shared_mentions(cx), shared_commands(cx))
}

#[cfg(test)]
mod tests {
    /// The click icon differs from the approval icon: no step in any
    /// sample thread draws the approval card's glyph, and the browser's click draws the pointer, which the kit has.
    #[test]
    fn a_browser_click_is_not_the_approval_glyph() {
        use super::super::items::APPROVAL_GLYPH;
        let glyphs = |items: Vec<super::Item>| -> Vec<&'static str> {
            items
                .into_iter()
                .flat_map(|i| match i {
                    super::Item::Activity { steps, .. } => steps.into_iter().map(|s| s.glyph).collect(),
                    _ => vec![],
                })
                .collect()
        };
        let browser = glyphs(super::items_212());
        assert!(browser.contains(&"pointer"), "the click step: {browser:?}");
        assert!(!browser.contains(&APPROVAL_GLYPH), "control: the approval glyph is not a step's: {browser:?}");
        assert!(nova_kit::icons::path("pointer").is_some() && nova_kit::icons::path(APPROVAL_GLYPH).is_some());
        for kind in ["search", "read", "edit", "term", "web", "think", "computer", "tool"] {
            assert_ne!(super::super::real::glyph(kind), APPROVAL_GLYPH, "a real {kind} step");
        }
    }

    /// What a side thread used: tokens as one number, the cost only when a provider reported one, nothing at all when
    /// nothing was reported.
    #[test]
    fn a_side_threads_use_reads_as_tokens_then_cost() {
        assert_eq!(
            super::used_words(84_000, 2_400, Some(410_000)).as_deref(),
            Some("86K tokens, $0.41")
        );
        assert_eq!(
            super::used_words(900, 50, None).as_deref(),
            Some("950 tokens")
        );
        assert_eq!(super::used_words(1, 0, None).as_deref(), Some("1 token"));
        assert_eq!(
            super::used_words(1_200, 300, Some(2_000)).as_deref(),
            Some("2K tokens, under $0.01")
        );
        assert_eq!(
            super::used_words(0, 0, Some(1_250_000)).as_deref(),
            Some("$1.25")
        );
        assert_eq!(super::used_words(0, 0, None), None);
        assert_eq!(
            super::used_words(0, 0, Some(0)),
            None,
            "a cost of nothing is no cost"
        );
    }

    use super::*;

    #[test]
    fn a_known_name_reads_back_as_one_mention_with_its_mark() {
        let known = [
            ("Friendly Beast".into(), Some(Mark::Shipper)),
            ("Wren".into(), Some(Mark::Reviewer)),
            ("Codex".into(), None),
        ];
        assert_eq!(
            spans_with("@friendly beast and @Wren, then @codex", &known),
            vec![
                at("Friendly Beast", Some(Mark::Shipper)),
                t(" and "),
                at("Wren", Some(Mark::Reviewer)),
                t(", then "),
                at("Codex", None),
            ]
        );
        assert_eq!(
            spans_with("mail a@b.c, @wreb", &known),
            vec![t("mail a@b.c, "), at("wreb", None)],
            "an address is text; an unknown name a plain mention"
        );
        assert_eq!(
            spans_with("@Lead pull prices, then @Shipper builds", &[]),
            spans("@Lead pull prices, then @Shipper builds")
                .into_iter()
                .map(|s| match s {
                    Span::Mention { name, .. } => Span::Mention { name, pilot: None },
                    x => x,
                })
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn mentions_in_sent_text_become_spans() {
        let s = spans("@Lead pull prices, then @Shipper builds");
        assert_eq!(
            s[0],
            Span::Mention {
                name: "Lead".into(),
                pilot: Some(Mark::Lead)
            }
        );
        assert_eq!(s[1], t(" pull prices, then "));
        assert_eq!(
            s[2],
            Span::Mention {
                name: "Shipper".into(),
                pilot: Some(Mark::Shipper)
            }
        );
        assert_eq!(s[3], t(" builds"));
        assert_eq!(spans("plain"), vec![t("plain")]);
    }

    #[test]
    fn fixtures_cover_every_thread_the_sidebar_routes_to() {
        let s = Fixtures;
        // Contract change: a channel carries no goal.
        assert!(s.thread("site-launch").goal.is_none());
        assert_eq!(s.thread("dm:Lead").kind, Kind::Dm);
        assert!(s.thread("dm:Scout").items.is_empty());
        assert_eq!(
            s.thread("release-notes").placeholder,
            "Message #release-notes"
        );
        assert_eq!(s.commands()[0].name, "/btw", "/btw is listed first");
        let g = launch_goal();
        assert_eq!(
            (g.done(), g.current().map(|s| s.title.clone())),
            (1, Some("Build the form".into()))
        );
    }

    /// 113r: "Retried 3 times" stood over four rows, Retry 1 to Retry 4. The caption counts the rows
    /// under it, a retry in flight among them.
    #[test]
    fn an_errors_retry_count_is_the_rows_under_it() {
        let mut items = items_113();
        let e = items.iter_mut().find_map(|i| match i { Item::Message { error: Some(e), .. } => Some(e), _ => None }).expect("113 fails");
        let count = |e: &ErrorInfo| e.caption().to_string();
        assert_eq!(count(e), format!("Retried {} times", e.attempts.len()), "control: 113's rows");
        e.attempts.push(Step { glyph: "refresh", text: "Retry 4".into(), meta: None, running: true, failed: false, opens: None, call: None });
        assert_eq!(count(e), "Retried 4 times", "113r: four rows, the fourth in flight");
        e.attempts.truncate(1);
        assert_eq!(count(e), "Retried once");
        e.attempts.clear();
        assert_eq!(count(e), "", "no retry, no caption");
    }

    /// 114: the notice said "Auto fallback is on, so the next run uses GPT-6.1 Sol" and offered "Switch
    /// to GPT-6.1 Sol" beside it. No rate limit in the samples offers the switch its own words already made, and the
    /// error a turn shows says it in plain words. Every thread the sidebar routes to is read.
    #[test]
    fn a_notice_never_offers_what_its_words_already_did() {
        let m = crate::fixtures::sidebar();
        let keys: Vec<String> = m.sections.iter().flat_map(|s| &s.channels).map(|c| c.key.to_string()).chain(m.direct.iter().map(|d| format!("dm:{}", d.key))).collect();
        let items: Vec<Item> = keys.iter().flat_map(|k| Fixtures.thread(k).items).collect();
        let limits: Vec<RateLimit> = items.iter().filter_map(|i| match i { Item::Message { rate_limit: Some(r), .. } => Some(r.clone()), _ => None }).collect();
        let errors: Vec<ErrorInfo> = items.iter().filter_map(|i| match i { Item::Message { error: Some(e), .. } => Some(e.clone()), _ => None }).collect();
        assert!(!limits.is_empty() && !errors.is_empty(), "control: site-launch carries 113 and 114");
        let redundant = |r: &RateLimit| !r.switch_to.is_empty() && r.body.contains(r.switch_to.as_ref());
        let planted = RateLimit { title: "A hit its rate limit".into(), body: "The next run uses B.".into(), resume: "".into(), switch_to: "B".into() };
        assert!(redundant(&planted), "control: the planted notice offers what it said");
        assert!(limits.iter().all(|r| !redundant(r)), "a switch the words already made: {limits:?}");
        assert!(errors.iter().any(|e| e.text.as_ref() == "Claude did not answer in time."), "113 in plain words: {errors:?}");
    }
}
