//! What stands of a service that is open: who can use it, what it can do, when it was used, and where it works.

use nova_desk::connected::{Row, agent, here};
use nova_desk::words;
use nova_desk::{Desk, known, services};
use nova_model::servers::{May, Works};
use nova_model::{Ms, Server, begins_large};
use stencil_ui::{Document, NodeId, ui};

use super::connected::{self, Line};
use super::row::can;
use super::{Page, links, shop, wall};
use crate::clock;
use crate::nova::Nova;
use crate::press::Press;

/// So many of what it can do stand there before one asks for all of it: what reads, and what changes something.
const READS: usize = 4;
const CHANGES: usize = 3;
/// After a day the hour says nothing more.
const DAY: i64 = 24 * 60 * 60 * 1000;

/// An agent finds something there that it may use. Of the person's own mailbox only when they said so.
fn lets_agents(it: &Server) -> bool {
    it.on && it.works == Works::Yes && (it.tools.is_empty() || it.usable() > 0) && (!it.reach.is_own() || it.agents)
}

/// The agents that are here: those that can use it by name, and beside each that cannot why, with the press that mends it.
pub fn agents(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &Server) -> NodeId {
    let d = &nova.desk;
    let there = |at| agent(d, at).is_some_and(|it| it.version.is_some());
    let rows = page.connected.rows().iter().copied().filter(|row| matches!(row, Row::Agent(at) if there(*at)));
    let (mut use_it, mut not): (Vec<Line>, Vec<Line>) = (vec![], vec![]);
    for row in rows.filter(|_| lets_agents(it)) {
        let line = connected::line(nova, page, row);
        if line.bad { not.push(line) } else { use_it.push(line) }
    }
    ui!(retain doc, at =>
        <div class="use-by">
            if !use_it.is_empty() || !not.is_empty() { <h3>"Agents"</h3> }
            if !use_it.is_empty() {
                <div class="use-all">for it in use_it.iter(), key = it.name.clone() { <span class="use-one"><i class="shop-sign">{|doc: &mut Document, at| shop::mark(doc, at, &it.mark)}</i>{&it.name}</span> }</div>
            }
            for it in not.iter(), key = it.name.clone() {
                <div class="use-not"><i class="shop-sign">{|doc: &mut Document, at| shop::mark(doc, at, &it.mark)}</i><b class="fades">{&it.name}</b><span class="fades">{&it.about}</span>
                    if let Some((words, does)) = &it.act { <button id={connected::beside(it.at)} class="act" aria-label={format!("{words}, {}", it.name)} on:click={Press::clone(does)}>{words}</button> }
                </div>
            }
        </div>
    )
}

/// The name of one of its tools as a person says it, without the name of the service: `linear_createIssue` is "Create issue".
fn spoken(it: &Server, tool: &str) -> String {
    let mut all: Vec<String> = vec![];
    let (mut word, mut small) = (String::new(), false);
    for c in tool.chars() {
        let parts = matches!(c, '_' | '-' | '.' | '/' | ' ');
        if (parts || c.is_uppercase() && small) && !word.is_empty() {
            all.push(std::mem::take(&mut word));
        }
        small = c.is_lowercase() || c.is_ascii_digit();
        if !parts {
            word.extend(c.to_lowercase());
        }
    }
    all.push(word);
    all.retain(|it| !it.is_empty());
    let names = [Some(&*it.name), services::known(it).map(|it| it.name)];
    let is_it = |word: &str| names.iter().flatten().any(|name| name.eq_ignore_ascii_case(word));
    if all.len() > 1 && is_it(&all[0]) {
        all.remove(0);
    }
    if all.is_empty() { tool.into() } else { begins_large(&all.join(" ")) }
}

/// What all of it does to what is there. Each of it stands by itself under this.
fn does(reads: usize, changes: usize) -> &'static str {
    match (reads, changes) {
        (0, 0) => "",
        (_, 0) => "Read-only",
        _ => "Read and change",
    }
}

/// What it can do, in words, first what only reads. What agents may not do there is said beside it.
pub fn tools(
    doc: &mut Document,
    at: NodeId,
    page: &Page,
    it: &Server,
    may: impl Fn(&mut Document, NodeId) -> NodeId,
) -> NodeId {
    let (id, open) = (it.id, page.tools == Some(it.id));
    let (reads, changes): (Vec<_>, Vec<_>) = it.tools.iter().partition(|tool| tool.reads);
    let says = does(reads.len(), changes.len());
    let first = |all: usize, n: usize| if open { all } else { n };
    let some: Vec<_> = reads
        .iter()
        .take(first(reads.len(), READS))
        .chain(changes.iter().take(first(changes.len(), CHANGES)))
        .collect();
    let hidden = it.tools.len() - some.len();
    let folds = open && (reads.len() > READS || changes.len() > CHANGES);
    let closed = it.may() != May::Agents;
    let words = if folds { "Show less".to_owned() } else { format!("Show {hidden} more") };
    ui!(retain doc, at =>
        <div class="tool-list">
            <div class="skill-line"><h3>"Tools"</h3><span class="skill-says tool-many">{says}</span></div>
            <div>{|doc: &mut Document, at| may(doc, at)}</div>
            for tool in some.iter(), key = tool.name.clone() {
                <div class="skill-line tool-one" title={&tool.name}><span class="fades">{spoken(it, &tool.name)}</span>if closed && !tool.reads { <span class="skill-says">"Off"</span> }</div>
            }
            if hidden > 0 || folds { <div class="tool-more">{|doc: &mut Document, at| can(doc, at, "tools", &words, move |n| links(n, |page, _| page.tools = (!open).then_some(id)))}</div> }
        </div>
    )
}

/// Since when it is here, and when an agent used it last. Nothing from an engine that does not count.
pub fn used(doc: &mut Document, at: NodeId, d: &Desk, it: &Server) -> NodeId {
    let day = |at| words::month_first(at, d.now(), wall());
    let added = format!("Added {}. ", day(it.made));
    let Some(since) = d.server_counts(it.id) else {
        return ui!(retain doc, at => <p class="connected-when use-since">{added.trim_end()}</p>);
    };
    let Some(uses) = d.server_uses(it.id) else {
        let not = never(it.made, since, d.now()).unwrap_or_default();
        let says = format!("{added}{not}");
        return ui!(retain doc, at => <p class="connected-when use-since">{says.trim_end()}</p>);
    };
    let label = |h: usize| Some(d.agents_at(h)?.iter().find(|one| one.name == uses.agent)?.label.clone());
    let label = here(d).and_then(label).or_else(|| Some(known::label(&uses.agent)?.to_owned()));
    let by = label.map(|it| format!(" by {it}")).unwrap_or_default();
    let last = uses.last;
    let old = (d.now() - last > DAY).then(|| words::used_ago(last, d.now(), wall()));
    ui!(retain doc, at =>
        <p class="connected-when use-since">
            if let Some(old) = &old { <span>{format!("{added}Last used {old}{by}")}</span> }
            else { <span>{|doc: &mut Document, at| clock::tells(doc, at, last, move |ms| format!("{added}Last used {}{by}", words::passed(ms)))}</span> }
        </p>
    )
}

/// What is said when nobody used it since `since`, from when on somebody counts.
fn never(made: Ms, since: Ms, now: Ms) -> Option<String> {
    let day = |at| words::month_first(at, now, wall());
    match made < since {
        false => Some("Not used yet".into()),
        true if day(since) == day(now) => None,
        true => Some(format!("Not used since {}", day(since))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nobody can say that it was never used when it is older than the counting. On the first day of that it says nothing.
    #[test]
    fn one_that_was_not_used_says_so_in_three_words() {
        crate::control::AHEAD.set(Some(0));
        let now = 20_445 * DAY + 1;
        assert_eq!(never(now - DAY, now - 9 * DAY, now).as_deref(), Some("Not used yet"));
        assert_eq!(never(now - 30 * DAY, now - 20 * DAY, now).as_deref(), Some("Not used since December 3"));
        assert_eq!(never(now - 30 * DAY, now, now), None);
    }

    #[test]
    fn its_tools_are_said_as_a_person_says_them() {
        let it: Server = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::nil(), "rev": 1, "name": "linear", "reach": {"address": "https://mcp.linear.app/mcp"},
            "on": true, "works": "yes", "made": 0
        }))
        .unwrap();
        for (tool, says) in [
            ("linear_create_issue", "Create issue"),
            ("getTeamMembers", "Get team members"),
            ("list-comments", "List comments"),
            ("linear", "Linear"),
            ("read PDF", "Read pdf"),
            ("__", "__"),
        ] {
            assert_eq!(spoken(&it, tool), says);
        }
        assert_eq!(
            [does(61, 27), does(1, 1), does(0, 3), does(2, 0), does(0, 0)],
            ["Read and change", "Read and change", "Read and change", "Read-only", ""]
        );
    }
}
