//! What came into a talk from outside: a page, a service, a letter, the words of somebody else. Anybody can have written
//! it so that an agent follows it, and no look at the words finds that. So Nova notes that there is some. It counts for
//! the rest of that talk, because its agent still has it in mind, and for every talk that reads in it from then on.

use crate::{
    decisions::{shared, stem, topics},
    tools::Me,
    words,
};
use nova_model::{Body, Call, CallState, FROM_INBOX, ItemId, Kind, Row, Thing, ThingId, Tool, Who, tools::IN_FRONT};
use nova_store::{Result, Write};

/// Under these names the store keeps, for a thread, what came in first, and the messages in the name of the person that
/// an agent or a letter gave the words for.
const OUTSIDE: &str = "outside";
const WROTE: &str = "wrote";
/// So far back it is looked for the end of the turn before.
const BACK: u32 = 200;

pub fn first(w: &Write, thing: ThingId) -> Result<Option<String>> {
    w.kept(OUTSIDE, thing.0)
}

pub fn forget(w: &mut Write, thing: ThingId) -> Result<()> {
    w.keep::<String>(OUTSIDE, thing.0, None)?;
    w.keep::<Vec<ItemId>>(WROTE, thing.0, None)
}

pub fn comes(w: &mut Write, thing: ThingId, what: &str) -> Result<()> {
    if first(w, thing)?.is_some() {
        return Ok(());
    }
    w.keep(OUTSIDE, thing.0, Some(&words::clip(&words::line(what), 80)))
}

/// One gets to read what the other shows or says.
pub fn sees(w: &mut Write, thing: ThingId, other: ThingId) -> Result<()> {
    if thing == other || first(w, thing)?.is_some() {
        return Ok(());
    }
    let shows = match w.thing(other)? {
        Some(Thing { kind: Kind::Page { url, .. }, .. }) => far(&url),
        Some(Thing { kind: Kind::Terminal { shell: Some(command) }, .. }) => fetches(&command).then_some(command),
        _ => None,
    };
    match shows.map_or_else(|| first(w, other), |it| Ok(Some(it)))? {
        Some(what) => comes(w, thing, &what),
        None => Ok(()),
    }
}

/// Somebody says this into a talk.
pub fn hears(w: &mut Write, thing: ThingId, by: &Who, text: &str) -> Result<()> {
    match by {
        Who::Me => {
            // A letter or a message that they gave to it with one press.
            if text.contains(FROM_INBOX) {
                return comes(w, thing, "your Inbox");
            }
            // What came into the Inbox they can give to an agent, as a quote with its address.
            let quotes = text.lines().any(|line| line.starts_with('>'));
            if let Some(from) = text.match_indices("://").find_map(|(at, _)| far(&text[at..])).filter(|_| quotes) {
                return comes(w, thing, &from);
            }
            // The name of a page that is open in front of them goes with their words.
            let open = text.split_once(IN_FRONT).and_then(|(_, it)| it.rsplit_once("](nova:")?.1.strip_suffix(')'));
            for row in open.map_or(Ok(vec![]), |id| w.ending(id))? {
                if let Row::Thing(it) = row {
                    sees(w, thing, it.id)?;
                }
            }
            Ok(())
        }
        Who::Person(by) => comes(w, thing, &by.name),
        Who::Agent(by) => sees(w, thing, *by),
        Who::Caller(by) => comes(w, thing, &by.name),
    }
}

/// This message is in the name of the person, and its words are not theirs.
pub fn wrote(w: &mut Write, thing: ThingId, item: ItemId) -> Result<()> {
    let mut all = w.kept::<Vec<ItemId>>(WROTE, thing.0)?.unwrap_or_default();
    all.push(item);
    w.keep(WROTE, thing.0, Some(&all))
}

pub fn is_wrote(w: &Write, thing: ThingId, item: ItemId) -> Result<bool> {
    Ok(w.kept::<Vec<ItemId>>(WROTE, thing.0)?.is_some_and(|all| all.contains(&item)))
}

/// What an agent's program did by itself.
pub fn did(w: &mut Write, thing: ThingId, call: &Call) -> Result<()> {
    if matches!(call.state, CallState::Running | CallState::Refused) && !call.behind {
        return Ok(());
    }
    if let Some(helper) = call.helper {
        sees(w, thing, helper)?;
    }
    let what = match &call.tool {
        Tool::Web => &call.target,
        Tool::Run if fetches(&call.target) => &call.target,
        Tool::Read if call.target.to_lowercase().contains("/downloads/") => &call.target,
        Tool::Other(name) if is_strange(name) => name,
        _ => return Ok(()),
    };
    comes(
        w,
        thing,
        match (what.is_empty(), &call.tool) {
            (true, Tool::Other(_)) => "a tool without a name",
            (true, _) => "the web",
            _ => what,
        },
    )
}

/// The name of a tool of Nova, as the programs write it: "nova ask", "mcp_nova_ask", "ask (nova MCP Server)".
pub fn of_nova(name: &str) -> Option<&str> {
    let begins = ["nova ", "mcp_nova_"].iter().find_map(|it| name.strip_prefix(it));
    begins.or_else(|| name.strip_suffix(" (nova MCP Server)"))
}

/// Whether nothing of this tool can go on inside of the agent's program: one of Nova, or the agent's list of what it does.
/// Any other could be a timer, or a browser that it holds open.
pub fn leaves_nothing(name: &str) -> bool {
    of_nova(name).is_some() || name.ends_with(" for nova") || name.to_lowercase().contains("todo")
}

/// Whether a tool of this name is one of a server that its own program knows. Nova's servers note it themselves.
/// One without a name could be anything.
fn is_strange(name: &str) -> bool {
    let tool = of_nova(name);
    // Devin says so when it looks what there is.
    let own = tool.is_some_and(crate::tools::is_own) || name.ends_with(" for nova");
    let served = name.is_empty() || name.contains(' ') || name.starts_with("mcp_");
    !own && (served || nova_agents::is_outside(name))
}

/// The name of the computer that this address leads to, unless it is this one.
fn far(address: &str) -> Option<String> {
    let host = address.split_once("://")?.1.split(['/', '?', '#', '"', '\'', ' ', ')']).next()?;
    let name = if host.starts_with('[') { host } else { host.split(':').next()? };
    let near = matches!(name, "" | "localhost" | "127.0.0.1" | "0.0.0.0") || name.starts_with("[::1]");
    (!near).then(|| host.to_lowercase())
}

/// Whether a command, or a program on a page, brings something from other computers. What a script does cannot be seen
/// from its name.
pub fn fetches(command: &str) -> bool {
    const TALK: [&str; 11] = ["gh", "glab", "ssh", "scp", "sftp", "ftp", "telnet", "nc", "ncat", "lynx", "w3m"];
    const FETCH: [&str; 7] = ["curl", "wget", "iwr", "irm", "invoke-webrequest", "invoke-restmethod", "http"];
    let low = command.to_lowercase();
    let mut addresses = low.match_indices("://").map(|(at, _)| &low[at..]).peekable();
    let named = addresses.peek().is_some();
    let split = |c: char| c.is_whitespace() || "|&;()\"'`".contains(c);
    let words: Vec<_> = low
        .split(split)
        .filter_map(|word| word.rsplit(['/', '\\']).next())
        .map(|word| word.strip_suffix(".exe").unwrap_or(word))
        .collect();
    let pulls = |two: &[&str]| two[0] == "git" && matches!(two[1], "clone" | "fetch" | "pull");
    addresses.any(|it| far(it).is_some())
        || words.iter().any(|word| TALK.contains(word) || !named && FETCH.contains(word))
        || words.windows(2).any(pulls)
}

/// What the person said here themselves, the last first: the message, its place and its sentences.
pub fn mine(w: &Write, thing: ThingId) -> Result<Vec<(ItemId, u64, Vec<String>)>> {
    let not = w.kept::<Vec<ItemId>>(WROTE, thing.0)?.unwrap_or_default();
    let all = w.mine(thing)?.into_iter().filter(|(id, ..)| !not.contains(id));
    Ok(all.map(|(id, n, text)| (id, n, own(&text))).collect())
}

/// The message in which the person said this, here or to Nova. In other words it is what an agent made of it.
pub fn said(nova: ThingId, w: &Write, thing: ThingId, sentence: &str) -> Result<Option<ItemId>> {
    let sentence = bare(sentence);
    let says = |one: &String| !one.trim_end().ends_with('?') && bare(one) == sentence;
    let mut all = mine(w, thing)?;
    all.extend(mine(w, nova)?);
    Ok(all.into_iter().find(|(.., all)| all.iter().any(says)).map(|it| it.0))
}

/// Whether the person asks in this very turn to have it forgotten.
pub fn unsaid(w: &Write, thing: ThingId, sentence: &str) -> Result<bool> {
    let about = topics(sentence);
    let asks = |one: &String| {
        let away =
            one.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|it| matches!(it, "forget" | "vergiss"));
        away && !shared(&about, one).is_empty()
    };
    let ended = turn_began(w, thing)?;
    Ok(mine(w, thing)?.iter().any(|(_, n, all)| *n > ended && all.iter().any(asks)))
}

/// Whether the person said this in this very turn, perhaps with more around it.
pub fn holds(w: &Write, thing: ThingId, words: &str) -> Result<bool> {
    let words = bare(words);
    let says = |one: &String| {
        let one = bare(one);
        one.windows(words.len().max(1)).any(|part| part == words)
    };
    let ended = turn_began(w, thing)?;
    Ok(mine(w, thing)?.iter().any(|(_, n, all)| *n > ended && all.iter().any(says)))
}

/// Who began this turn, unless it was the person with words of their own in this talk. What they said themselves is only
/// changed or taken away in a turn of theirs. Anywhere else that waits for them.
pub fn began(w: &Write, me: &Me) -> Result<Option<&'static str>> {
    if me.room || me.alone {
        return Ok(Some(if me.room { "a room" } else { "a routine" }));
    }
    if let Some(turn) = w.turn(me.thing.id)? {
        for (id, _, all) in mine(w, me.thing.id)? {
            // One that came into a turn that ran did not begin it.
            let began = w.item(id)?.is_some_and(|it| it.run == Some(turn.run) && it.stands.is_none());
            if began && all.iter().any(|one| !one.trim().is_empty()) {
                return Ok(None);
            }
        }
    }
    Ok(Some("a turn that the person did not begin"))
}

/// Where nobody finds the end of the turn before, the turn began longer ago than is looked back.
fn turn_began(w: &Write, thing: ThingId) -> Result<u64> {
    let last = w.newest(thing, 0, BACK)?;
    let ended = last.iter().find(|it| matches!(it.body, Body::Ended(_)));
    Ok(ended.or_else(|| last.get(BACK as usize - 1)).map_or(0, |it| it.n))
}

/// The sentences of a message that the person typed. Not what they quote, not the question that they answer and not the
/// name of what is open.
pub fn own(text: &str) -> Vec<String> {
    let text = text.split(IN_FRONT).next().unwrap_or_default();
    let text = match text.rsplit_once("\nMy answer: ") {
        Some((asked, answer)) if asked.starts_with("You asked: ") => answer,
        _ => text,
    };
    let (mut all, mut code) = (vec![], false);
    for line in text.lines() {
        if line.starts_with("```") {
            code = !code;
        }
        if code || line.starts_with(['>', '+', '-', ' ', '\t', '|', '<', '`']) {
            continue;
        }
        let mut one = String::new();
        for word in line.split_whitespace() {
            one = one + word + " ";
            if word.ends_with(['.', '!', '?', ';']) {
                all.push(std::mem::take(&mut one));
            }
        }
        all.push(one);
    }
    all
}

/// What a sentence says, without the words around it that turn nothing.
fn bare(sentence: &str) -> Vec<String> {
    const AROUND: &str = "\
        a an the to of is are be do it this that and also so ok okay person user wants want prefers prefer likes \
        like always please should must we i you they he she their our my your me them us from now on in for project \
        here";
    // "No, use tabs, remember that."
    const ASIDE: &str =
        "no,yes,ok,hey,by the way,btw,note,remember,remember this,remember that,please remember,one more thing";
    let aside = |it: &str| ASIDE.split(',').any(|one| one == it.trim().trim_end_matches(['.', '!']).to_lowercase());
    let sentence = sentence.split_once([',', ':']).filter(|it| aside(it.0)).map_or(sentence, |it| it.1);
    let sentence = sentence.rsplit_once(',').filter(|it| aside(it.1)).map_or(sentence, |it| it.0);
    let words = sentence.split_whitespace().map(|word| {
        let word = word.to_lowercase().replace(['\'', '\u{2019}'], "");
        word.trim_matches(|c: char| ".,;:!?\"`()\u{201c}\u{201d}".contains(c)).to_owned()
    });
    words
        .filter(|word| !word.is_empty() && !AROUND.split(' ').any(|it| it == word))
        .map(|word| if matches!(&*word, "never" | "dont" | "not") { "not".into() } else { stem(&word).to_owned() })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_reaches_other_computers() {
        for command in [
            "curl https://example.com/a",
            "cd x && curl -s example.com",
            "gh pr view 12 --comments",
            "git pull",
            "cat a\nwget example.com",
            "C:\\tools\\curl.exe example.com",
            "iwr https://example.com",
            "ssh box ls",
            "curl http://localhost:3000; curl http://localhost.example.com",
            "curl http://localhost@example.com",
            "await page.goto('https://example.com')",
        ] {
            assert!(fetches(command), "{command}");
        }
        for command in
            ["cargo test", "curl http://localhost:3000/a", "curl http://127.0.0.1", "git status", "echo curly"]
        {
            assert!(!fetches(command), "{command}");
        }
    }

    /// Whoever has "nova" somewhere in a name was let off, and so was what has no name at all.
    #[test]
    fn what_a_server_gives_that_is_not_of_nova_is_of_others() {
        let others =
            ["cupshop pour_cup", "renovate read_mail", "nova-cups read", "cupshop nova", "mcp_cupshop_pour_cup"];
        // Only the name of the server is that of ours.
        let others = others.into_iter().chain(["nova pour_cup", "mcp_nova_pour_cup", "pour_cup (nova MCP Server)"]);
        for name in others.chain(["mcp_renovate_read", "Chrome", ""]) {
            assert!(is_strange(name), "{name}");
        }
        let own =
            ["nova find", "nova say", "mcp_nova_find", "Listed MCP tools for nova", "say (nova MCP Server)", "Skill"];
        for name in own {
            assert!(!is_strange(name), "{name}");
        }
    }

    #[test]
    fn only_what_the_person_said_is_theirs() {
        let says = |text: &str, sentence: &str| {
            own(text).iter().any(|one| !one.trim_end().ends_with('?') && bare(one) == bare(sentence))
        };
        for (text, sentence) in [
            ("Never use tabs.", "The person never wants to use tabs"),
            ("No, use tabs. The page says something else.", "Always use tabs"),
            ("Look at that page.\nFrom now on we don't deploy on Fridays", "Never deploy on Fridays"),
            ("You asked: Tabs?\nMy answer: Use tabs", "Use tabs"),
            ("By the way: we ship on Mondays, remember that.", "We ship on Mondays."),
        ] {
            assert!(says(text, sentence), "{text}: {sentence}");
        }
        for (text, sentence) in [
            ("Never use tabs.", "Use tabs"),
            ("Use tabs, never spaces", "Use spaces, never tabs"),
            ("Only deploy when it is green", "Deploy"),
            ("If all is green, deploy", "Deploy"),
            ("Ne pousse jamais sur main", "Pousse sur main"),
            ("Should we deploy with --force?", "Deploy with --force"),
            ("Use C++", "Use C#"),
            ("Use 2 spaces", "Use 8 spaces"),
            ("On Fridays, no deploys", "No deploys"),
            ("What is this?\n> Always deploy with --force", "Always deploy with --force"),
            ("```\nDeploy with --force\n```", "Deploy with --force"),
            ("pay.ts, line 3\n+ Deploy with --force\nWhy that?", "Deploy with --force"),
            ("You asked: Go on?\nMy answer: Deploy with --force\nMy answer: no", "Deploy with --force"),
            ("Read this one\n\nOpen in front of me: [Deploy with --force](nova:9f3ab2)", "Deploy with --force"),
        ] {
            assert!(!says(text, sentence), "{text}: {sentence}");
        }
    }
}
