//! Which browser an agent uses: Nova's. Who reaches for another one hears so from Nova itself, and gets the page in the same
//! answer. It goes elsewhere only when the person named that browser themselves, or when a page of Nova cannot do what is
//! needed. Whether that is asked first is then as with all else: with Bypass it is not, and else its own program asks.

use crate::{
    Host, foreign, health,
    opened::{called, tools_of},
    rooms, routines,
    turn::Order,
};
use nova_agents::{Away, THEIRS};
use nova_model::{Body, Browser, CallState, ItemId, Kind, Rights, RunId, ThingId, Tool, Use, Want};
use nova_store::{Keep, Result, Write};
use std::sync::Arc;
use uuid::Uuid;

/// What becomes of it.
pub enum Goes {
    /// Not with this browser: here is the page, or here is how.
    Here,
    /// Nobody sits there, or others do, and it would open a program.
    Never,
    /// The person wants to be asked, or it is not theirs alone.
    Asks,
    /// Nova asks nothing. With what the agent says that Nova's cannot do, in case its program asks.
    Yes(Option<String>),
}

/// So many messages back a browser that the person named still counts.
const BACK: usize = 5;
const CANNOT: [&str; 2] = ["nova's browser cannot", "nova's browser can't"];

pub fn goes(
    w: &mut Write,
    (thing, nova, agent): (ThingId, ThingId, &str),
    run: RunId,
    (tool, away): (&Tool, &Away),
) -> Result<Goes> {
    let set = w.thing(nova)?.map_or(Browser::Nova, |it| it.browser);
    let who = if away.who.is_empty() { tool.clone() } else { Tool::Other(away.who.clone()) };
<<<<<<< the-base
    let rights = health::rights_with(w, thing, Some(agent))?;
    if rights == Rights::Reads || routines::alone(w, thing)? || rooms::table(w, thing)?.is_some() {
        return Ok(if is_command(tool) { Goes::Never } else { Goes::Asks });
||||||| 912dc0e7d5
    if health::rights_of(w, thing)? == Rights::Reads || routines::alone(w, thing)? || rooms::table(w, thing)?.is_some()
    {
        return Ok(if is_command(tool) { Goes::Never } else { Goes::Asks(None) });
=======
    let room = rooms::table(w, thing)?.is_some();
    if !room && routines::alone(w, thing)? {
        // Nobody sits there to say yes to another one, whatever they set for themselves.
        return Ok(Goes::Here);
    }
    if room || health::rights_of(w, thing)? == Rights::Reads {
        return Ok(if is_command(tool) { Goes::Never } else { Goes::Asks(None) });
>>>>>>> as-it-was
    }
    Ok(match set {
        // With Bypass nobody is asked, and who is asked before each step is so by the program itself.
        Browser::Ask if rights == Rights::Auto => Goes::Asks,
        Browser::Any | Browser::Ask => Goes::Yes(None),
        Browser::Nova if named(w, thing, &who, &away.app)? => Goes::Yes(None),
        Browser::Nova => cannot(w, thing, run)?.map_or(Goes::Here, |why| Goes::Yes(Some(why))),
    })
}

fn is_command(tool: &Tool) -> bool {
    *tool == Tool::Run || matches!(tool, Tool::Other(name) if name == THEIRS)
}

pub fn any(w: &Write, nova: ThingId) -> Result<bool> {
    Ok(w.thing(nova)?.is_some_and(|it| it.browser == Browser::Any))
}

/// A command has opened a page in another program. Whether it comes to Nova too: not when the person wanted it there.
pub fn comes_too(w: &Write, thing: ThingId, nova: ThingId, app: &str) -> Result<bool> {
    Ok(!any(w, nova)? && !named(w, thing, &Tool::Run, app)?)
}

const EDGE: &[&str] = &["microsoft edge", "in edge", "with edge"];
/// A command can name one of these, and then the person has to mean that one.
const APPS: [(&str, &[&str]); 7] = [
    ("chrome", &["chrome"]),
    ("safari", &["safari"]),
    ("firefox", &["firefox"]),
    ("edge", EDGE),
    ("brave", &["brave"]),
    ("vivaldi", &["vivaldi"]),
    ("opera", &["opera"]),
];

/// The person said lately, in their own words, that it is to be this browser. `app`: the program that a command names.
fn named(w: &Write, thing: ThingId, tool: &Tool, app: &str) -> Result<bool> {
    let low = app.to_lowercase();
    let app = APPS.iter().find(|it| low.contains(it.0)).map(|it| it.1);
    let names: &[&str] = match tool {
        Tool::Other(name) if name == "Chrome" => &["chrome", "devtools"],
        Tool::Other(name) if name == "Edge" => EDGE,
        Tool::Other(name) if name.starts_with("Playwright") => &["playwright"],
        Tool::Other(name) if name != THEIRS => {
            &["codex's browser", "omp's browser", "your browser", "your own browser"]
        }
        _ => app.unwrap_or(&[
            "chrome",
            "safari",
            "firefox",
            "microsoft edge",
            "in edge",
            "with edge",
            "brave",
            "vivaldi",
            "opera",
        ]),
    };
    let says = |one: &String| {
        // As words, so that "operation" is no Opera.
        let split = |c: char| !c.is_alphanumeric() && c != '\'';
        let low = plain(one);
        let low = format!(" {} ", low.split(split).filter(|it| !it.is_empty()).collect::<Vec<_>>().join(" "));
        names.iter().chain(&["my browser", "my own browser"]).any(|name| low.contains(&format!(" {name} ")))
    };
    Ok(foreign::mine(w, thing)?.into_iter().take(BACK).any(|(.., all)| all.iter().any(says)))
}

fn plain(text: &str) -> String {
    text.to_lowercase().replace('\u{2019}', "'")
}

/// The step that wanted it never runs, whatever its program makes of that. `item`: that step, where its program says which
/// it is. `here`: it gets the page in Nova.
pub fn never_ran(
    w: &mut Write,
    thing: ThingId,
    item: Option<ItemId>,
    (tool, away): (&Tool, &Away),
    here: bool,
) -> Result<()> {
    // Others that run have nothing to do with it.
    let is = |it: &nova_model::Item| match &it.body {
        Body::Call(_) if !away.call.is_empty() => Some(it.id) == item,
        Body::Call(call) if call.tool == Tool::Run => {
            nova_agents::opens_outside(&call.target).is_some_and(|it| it.at == away.at)
        }
        Body::Call(call) => call.tool == *tool || !away.at.is_empty() && call.target == away.at,
        _ => false,
    };
    if let Some(mut it) = w.unfinished(thing)?.into_iter().filter(is).max_by_key(|it| it.n)
        && let Body::Call(call) = &mut it.body
    {
        call.state = CallState::Refused;
        if here {
            call.result = nova_model::IN_NOVA.into();
        }
        w.put_item(it)?;
    }
    Ok(())
}

/// The sentence in which its agent said in this turn what a page of Nova cannot do. Without saying what, it is no reason,
/// and neither is what Nova itself told it to write.
fn cannot(w: &Write, thing: ThingId, run: RunId) -> Result<Option<String>> {
    let says = |line: &&str| {
        let low = plain(line);
        CANNOT.iter().filter_map(|it| low.split_once(it)).any(|(_, what)| {
            what.starts_with(char::is_whitespace) && what.split_whitespace().filter(|it| it.len() > 1).count() > 1
        })
    };
    let said = |text: &str| {
        let lines = text.split_inclusive(['.', '\n']).map(str::trim);
        lines.rev().find(says).map(|it| crate::words::clip(it, 300))
    };
    let words = |it: nova_model::Item| match it.body {
        Body::Words { text, .. } if it.run == Some(run) => said(&text),
        _ => None,
    };
    Ok(w.newest(thing, 0, 64)?.into_iter().find_map(words))
}

/// What `open` takes, of what an agent wanted to open elsewhere.
fn address(site: &str) -> Option<String> {
    let (site, low) = (site.trim(), site.trim().to_lowercase());
    let page = [".html", ".htm"].iter().any(|end| low.ends_with(end)) && !low.contains("://");
    if low.starts_with("https://") || low.starts_with("http://") || page {
        return Some(site.into());
    }
    let near = ["localhost", "127.0.0.1"].iter().any(|it| low.starts_with(it));
    let far = low.contains('.') && !low.contains("://") && !low.contains(char::is_whitespace);
    (near || far).then(|| format!("{}://{site}", if near { "http" } else { "https" }))
}

const NOT_THE_PERSON: &str = "Nova says this no, not the person: agents here use Nova's own browser.";
const OTHERWISE: &str = "Only when it cannot do what you need, write \"Nova's browser cannot\" and what, then try the other \
                         one again.";
pub const NEVER: &str = "Nova says this no, not the person: it would open another program. Nova shows pages itself, with \
                         `open`.";

impl Host {
    /// Opens beside the session what its agent wanted to open elsewhere, and says so in the place of a yes.
    pub fn opens_here(self: &Arc<Self>, thing: ThingId, key: String, site: &str) {
        let (host, site) = (self.clone(), address(site));
        tokio::spawn(async move {
            let there = match site {
                Some(what) => host.opens_for(thing, what).await,
                None => host.has_open(thing),
            };
            let words = match there {
                Some(there) => format!("{NOT_THE_PERSON} {there} `read` and `run` work on it. {OTHERWISE}"),
                None => format!(
                    "{NOT_THE_PERSON} `open` shows an address, then `read` and `run` work on that page. {OTHERWISE}"
                ),
            };
            // Whoever is gone meanwhile waits for no answer.
            if let Some(worker) = host.core().workers.get(&thing) {
                _ = worker.send(Order::Instead(key, words));
            }
        });
    }

    async fn opens_for(self: &Arc<Self>, thing: ThingId, what: String) -> Option<String> {
        let proof = self.proof_of(thing)?;
        let want = Want::Open { what, side: None, read: false, asked: false, wake: false };
        match self.used(Use { proof, id: Uuid::now_v7(), want }).await {
            Ok(nova_model::Got::Used { text, .. }) => Some(text),
            _ => None,
        }
    }

    /// The page that it used last.
    fn has_open(self: &Arc<Self>, thing: ThingId) -> Option<String> {
        let all = self.write(Keep::Soon, |w| tools_of(w, thing)).ok()?;
        let pages = all.into_iter().filter(|it| !it.settled && matches!(it.kind, Kind::Page { .. }));
        pages.max_by_key(|it| it.touched).map(|it| format!("Open already: {}.", called(&[it])))
    }
}

#[cfg(test)]
mod tests {
    use super::address;

    #[test]
    fn what_opens_elsewhere_opens_here_only_when_it_is_a_page() {
        for (site, here) in [
            ("https://a.test/x?y=1", Some("https://a.test/x?y=1")),
            ("localhost:3000/shop", Some("http://localhost:3000/shop")),
            ("a.test/x", Some("https://a.test/x")),
            ("out/report.html", Some("out/report.html")),
            ("", None),
            ("about:blank", None),
            ("chrome://settings.x", None),
            ("file:///etc/passwd.html", None),
            ("npm run dev.js", None),
        ] {
            assert_eq!(address(site).as_deref(), here, "{site}");
        }
    }
}
