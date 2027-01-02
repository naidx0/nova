//! The small pictures: what a thing is, and what state it is in. No colour calls: what waits for the person has a sign
//! that nothing else has, in the place of the picture. There are no dots.

use nova_desk::{Sign, View, words};
use nova_model::{Kind, ThingId, brain::LETTERS, computer};
use stencil_ui::{Document, NodeId, ui};

use crate::files;
use crate::nova::Nova;
use crate::signs;
use crate::start::Icon;

/// Whether a name is read from the right, as in Arabic and Hebrew: its first letter says it.
pub fn from_right(name: &str) -> bool {
    let first = name.chars().find(|it| it.is_alphabetic());
    first.is_some_and(|it| matches!(it, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'))
}

/// How a sign looks, here and nowhere else: its colour, which is a class in left.css, and its picture. Solid: it is the
/// person's turn. Open: it is not. None: there is nothing to do.
pub fn looks(sign: Sign) -> (&'static str, Option<Picture>) {
    match sign {
        Sign::NeedsYou => ("asks", Some(Picture::Is(Icon::Asks))),
        Sign::New => ("ready", Some(Picture::Is(Icon::Done))),
        Sign::Stopped => ("wrong", Some(Picture::Is(Icon::Wrong))),
        Sign::Works(_) => ("busy", Some(Picture::Works)),
        Sign::Waits => ("read holds", Some(Picture::Is(Icon::Waits))),
        Sign::Limit => ("read holds", Some(Picture::Is(Icon::Limit))),
        Sign::None | Sign::Seen => ("read", None),
    }
}

/// How a session stands, for its row and for its tab. One that helps it may ask in its name.
pub fn stands(nova: &Nova, id: ThingId, sign: Sign) -> Sign {
    if nova.desk.waits(id) { Sign::NeedsYou } else { sign }
}

/// The word for that, where there is no room for one beside it: for whom it waits, until when it stands at its limit.
pub fn word(nova: &Nova, thing: Option<ThingId>, sign: Sign) -> String {
    let entry = thing.and_then(|it| nova.desk.entry(it)).filter(|_| matches!(sign, Sign::Waits | Sign::Limit));
    let own = entry.map(|it| it.stands(sign).to_owned()).filter(|it| !it.is_empty());
    own.unwrap_or_else(|| words::sign(sign).into())
}

pub enum Picture {
    Is(Icon),
    Works,
}

pub fn picture(doc: &mut Document, at: NodeId, it: Picture) -> NodeId {
    match it {
        Picture::Is(icon) => ui!(retain doc, at => <i:{icon}/>),
        Picture::Works => signs::one_of_many(doc, at, false),
    }
}

/// Its state, and while there is nothing to say about that, what it is.
pub fn draw(doc: &mut Document, at: NodeId, sign: Sign, is: Icon) -> NodeId {
    ui!(retain doc, at =>
        <span class="mark">
            match sign {
                Sign::Works(_) => <span class="at-work">{|doc: &mut Document, at| signs::one_of_many(doc, at, false)}</span>,
                Sign::NeedsYou => <i class="needs"><i:asks/></i>,
                Sign::New => <span class="done"><i:done/></span>,
                Sign::Stopped => <span class="cut"><i:wrong/></span>,
                Sign::Waits | Sign::Limit => <span class="held">{|doc: &mut Document, at| looks(sign).1.map_or(at, |it| picture(doc, at, it))}</span>,
                Sign::None | Sign::Seen => <i class="rests"><i:{is}/></i>,
            }
        </span>
    )
}

/// The same as small as in the list, where what works has only that sign.
pub fn small(doc: &mut Document, at: NodeId, sign: Sign, is: Icon) -> NodeId {
    if matches!(sign, Sign::Works(_)) { signs::one_of_many(doc, at, false) } else { draw(doc, at, sign, is) }
}

/// What it is, or that something in it needs the person.
pub fn what(doc: &mut Document, at: NodeId, is: Icon, calls: bool) -> NodeId {
    draw(doc, at, if calls { Sign::NeedsYou } else { Sign::None }, is)
}

/// A picture for what this one is. A session has the icon of whoever makes its agent, and Nova's own talk that of a talk.
pub fn of(nova: &Nova, thing: Option<ThingId>) -> Icon {
    let Some(it) = thing.and_then(|it| nova.desk.thing(it)) else { return Icon::MessageSquare };
    match it.kind {
        Kind::Thread { .. } if nova.desk.nova() != Some(it.id) => agent(nova.desk.provider(it.id)),
        _ => kind(&it.kind),
    }
}

/// A picture for what is seen of it.
pub fn view(nova: &Nova, view: View) -> Icon {
    match view {
        View::New(_) => Icon::ChatNew,
        View::Usage => Icon::Usage,
        View::Connections => Icon::Plug,
        View::Changes(_) => Icon::Diff,
        View::Plan(_) => Icon::Plan,
        View::Helpers(_) => Icon::Users,
        View::Inbox(_) => Icon::Inbox,
        View::Windows(_) => Icon::Monitor,
        View::Allow(_) => Icon::Globe,
        view => of(nova, view.thing()),
    }
}

/// A picture for its kind.
pub fn kind(kind: &Kind) -> Icon {
    match kind {
        Kind::Page { .. } => files::icon(kind).unwrap_or(Icon::Globe),
        Kind::Terminal { .. } => Icon::Terminal,
        Kind::Room => Icon::Users,
        Kind::Thread { .. } | Kind::Unknown(_) => Icon::MessageSquare,
    }
}

/// The sign of a computer looks like that computer.
pub fn computer(it: computer::Kind) -> Icon {
    match it {
        computer::Kind::Macbook => Icon::Macbook,
        computer::Kind::Desktop => Icon::Desktop,
        computer::Kind::Imac => Icon::Imac,
        computer::Kind::Studio => Icon::Studio,
        computer::Kind::Mini => Icon::Mini,
        computer::Kind::Tower => Icon::Tower,
        computer::Kind::Server => Icon::Server,
    }
}

/// The mark of who makes an agent. The mark says which one it is, so nobody else gets one. Where it stands for one that helps it
/// has the colour of its maker (`colour`), and else the ink of the words beside it.
pub fn maker(agent: &str) -> Option<Icon> {
    Some(match agent {
        "claude" => Icon::Claude,
        "codex" => Icon::Codex,
        "omp" => Icon::Omp,
        "devin" => Icon::Devin,
        "antigravity" => Icon::Antigravity,
        "gemini" => Icon::Gemini,
        "grok" => Icon::Grok,
        "copilot" => Icon::ServiceGithub,
        "cursor" => Icon::Cursor,
        "opencode" => Icon::Opencode,
        _ => return None,
    })
}

/// The mark of what OMP can use, by its own word for it. Stencil makes OMP.
pub fn service(id: &str) -> Icon {
    match id {
        "openai-codex" => Icon::Codex,
        "anthropic" => Icon::Claude,
        "xai-oauth" => Icon::Grok,
        "github-copilot" => Icon::ServiceGithub,
        "openrouter" => Icon::ServiceOpenrouter,
        _ => Icon::Omp,
    }
}

/// The same for a place that is never empty: a program that somebody added themselves has the sign of a talk.
pub fn agent(agent: &str) -> Icon {
    let own = if agent == LETTERS { Icon::Inbox } else { Icon::MessageSquare };
    maker(agent).unwrap_or(own)
}

/// Whether who helps has the colour of its maker, at work and when it is done. With `false` all of them have one ink.
const IN_THEIR_COLOURS: bool = true;

/// The colour of one that helps, in every place.
pub fn colour(agent: &str) -> &'static str {
    match maker(agent) {
        Some(_) if !IN_THEIR_COLOURS => "color: var(--words)",
        _ => ink(agent),
    }
}

/// The same drawing with a line round its shape, for what lies over another one: in the colour of the ground it parts them.
pub fn edge(it: Icon) -> Option<Icon> {
    Some(match it {
        Icon::Claude => Icon::ClaudeEdge,
        Icon::Codex => Icon::CodexEdge,
        Icon::Gemini => Icon::GeminiEdge,
        Icon::Antigravity => Icon::AntigravityEdge,
        Icon::Grok => Icon::GrokEdge,
        Icon::Cursor => Icon::CursorEdge,
        Icon::Opencode => Icon::OpencodeEdge,
        Icon::Omp => Icon::OmpEdge,
        Icon::Devin => Icon::DevinEdge,
        Icon::ServiceGithub => Icon::ServiceGithubEdge,
        Icon::MessageSquare => Icon::MessageSquareEdge,
        Icon::SmallAsks => Icon::SmallAsksEdge,
        Icon::SmallDone => Icon::SmallDoneEdge,
        Icon::SmallWrong => Icon::SmallWrongEdge,
        Icon::SmallWaits => Icon::SmallWaitsEdge,
        Icon::SmallLimit => Icon::SmallLimitEdge,
        Icon::SmallStopped => Icon::SmallStoppedEdge,
        Icon::Away => Icon::AwayEdge,
        _ => return None,
    })
}

/// The ink of whoever makes it, for its line in a chart and for one that helps.
pub fn ink(agent: &str) -> &'static str {
    match agent {
        "claude" => "color: var(--claude)",
        "codex" => "color: var(--codex)",
        "antigravity" | "gemini" => "color: var(--gemini)",
        "grok" => "color: var(--grok)",
        _ if maker(agent).is_some() => "color: var(--words)",
        _ => "color: var(--words3)",
    }
}

/// A name and its state, as it is read aloud.
pub fn heard(nova: &Nova, thing: Option<ThingId>, name: &str, sign: Sign) -> String {
    listed(&[name, &word(nova, thing, sign)])
}

/// All that is said of something, as one sentence.
pub fn listed(said: &[&str]) -> String {
    said.iter().filter(|it| !it.is_empty()).copied().collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Use real logos for things like omp as well." Whoever Nova can start or bring here has its own.
    #[test]
    fn every_agent_that_nova_knows_has_the_mark_of_its_maker() {
        let starts = nova_agents::agents(vec![]);
        let brings = nova_desk::known::KNOWN.iter().map(|it| it.agent);
        let all: std::collections::BTreeSet<_> = starts.iter().map(|it| it.name()).chain(brings).collect();
        assert!(all.len() >= 8, "{all:?}");
        let without: Vec<_> = all.iter().filter(|it| maker(it).is_none()).collect();
        assert!(without.is_empty(), "no mark: {without:?}");
        let marks: std::collections::HashSet<_> = all.iter().map(|it| format!("{:?}", agent(it))).collect();
        assert_eq!(marks.len(), all.len(), "each its own");
        assert_eq!((maker("mine"), agent("mine")), (None, Icon::MessageSquare));
    }
}
