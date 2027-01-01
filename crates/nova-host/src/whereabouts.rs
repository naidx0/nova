//! What an agent is told of where it works: on which computer and as whom, what it may do, and what is there for it. Only
//! what the engine knows; the rest is left out. It stands in the start of a session and stays there letter for letter, or
//! the provider reads the whole talk anew. What changed since goes once with the next message.

use crate::{Host, browser, door, health, lock, rooms, routines, servers, tools::plain};
use nova_mcp::{AS_YOU, PROGRAM, refused};
use nova_model::{
    Ms, Pick, Rights, ThingId, of_account,
    servers::Works,
    tools::{BROWSER, SIGNED_IN},
};
use nova_store::{Result, Write, now};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const KEPT: &str = "where";
/// From so many hundredths of the plan on it is said.
const NEARLY: u8 = 85;
/// A device that was not here for so long is one they had once.
const LONG_AGO: Ms = 30 * 24 * 3_600_000;
const DEVICES: usize = 4;
const SERVICES: usize = 6;
/// In place of `BROWSER` where the person lets agents use any.
const ANY: &str = "For the web any browser will do. Nova's is at hand: `open` an address, then `read` and `run`.";

/// What stands beside the store. To be read before the store is held, which is behind the same lock.
#[derive(Default)]
pub struct Around {
    who: String,
    devices: String,
    inbox: String,
    /// So many hundredths of the plan are used, of the stretch in which it is the most.
    used: u8,
}

/// Each empty where nobody knows it or there is none.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Facts {
    who: String,
    devices: String,
    rights: String,
    inbox: String,
    services: String,
    /// Only where the person set something else than Nova's browser.
    web: String,
}

/// What one agent heard in one session.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Heard {
    start: String,
    first: Facts,
    knows: Facts,
    nearly: bool,
}

type All = HashMap<String, Heard>;

fn listed(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// The first of them by name, and how many more there are.
fn some(mut all: Vec<String>, most: usize) -> String {
    if all.len() > most {
        let more = all.len() - most;
        all.truncate(most);
        all.push(format!("{more} more"));
    }
    listed(&all)
}

/// In the place of every question: nothing else stands between a wrong step and what the person has.
const FREE: &str = "You have their sign-ins, nobody checks: delete, send, pay only as asked.";

fn may(rights: Rights) -> &'static str {
    match rights {
        Rights::All => FREE,
        Rights::Auto => "You work by yourself; only what your own program holds for risky is asked.",
        Rights::Asks => "Commands are asked first.",
        Rights::Reads => "You may only read here and change nothing.",
    }
}

impl Host {
    /// `pick`: with the account that it runs with.
    pub fn around(&self, pick: &Pick) -> Around {
        let agent = of_account(&pick.agent).0;
        let model = pick.model.as_deref().map(|id| {
            let models = lock(&self.models);
            let is = models.get(agent).and_then(|all| all.iter().find(|it| it.id == id));
            plain(is.map_or(id, |it| &it.label))
        });
        let mut who = model.map(|it| format!("{it} of ")).unwrap_or_default() + &plain(&self.label_of(&pick.agent));
        let at = now();
        let core = self.core();
        let mut used = 0;
        if let Some(it) = core.plans.iter().find(|it| it.agent == pick.agent) {
            let plan = plain(&it.plan.replace('_', " "));
            let mut letters = plan.chars();
            if let Some(first) = letters.next() {
                who += &format!(" on their plan {}{}", first.to_uppercase(), letters.as_str());
            }
            let model = pick.model.as_deref().unwrap_or_default().to_lowercase();
            let counts = it.spans.iter().filter(|it| it.model.is_empty() || model.contains(&it.model.to_lowercase()));
            used = counts.filter(|it| it.until.is_some_and(|until| until > at)).map(|it| it.percent).max().unwrap_or(0);
        }
        let mut devices: Vec<_> =
            core.devices.iter().filter(|it| !it.name.is_empty() && (it.here || at - it.heard < LONG_AGO)).collect();
        devices.sort_by_key(|it| std::cmp::Reverse(it.heard));
        devices.truncate(DEVICES);
        // By name, or the order would change with each word that comes from one of them.
        devices.sort_by_key(|it| (&it.name, &it.id));
        let devices =
            devices.iter().map(|it| format!("{} ({})", plain(&it.name), if it.here { "connected" } else { "closed" }));
        let devices = devices.collect::<Vec<_>>().join(", ");
        drop(core);
        let inbox = self.inbox.open_to_agents().iter().map(|it| plain(it)).collect::<Vec<_>>();
        Around { who, devices, inbox: some(inbox, SERVICES), used }
    }

    fn facts(&self, w: &Write, thing: ThingId, around: &Around) -> Result<Facts> {
        let space = w.thing(thing)?.map(|it| it.workspace);
        let theirs = w.servers()?.into_iter().filter(|it| space.is_some_and(|space| servers::enabled(it, space)));
        let mut services: Vec<_> = theirs.filter(|it| it.works == Works::Yes).map(|it| plain(&it.name)).collect();
        services.sort();
        // What is only for the person is none of another program's.
        let theirs = door::behind(w, thing)?.is_none();
        services.retain(|_| theirs);
        Ok(Facts {
            who: around.who.clone(),
            devices: around.devices.clone(),
            // What nobody sits at may less, and hears that with its order.
            rights: if routines::alone(w, thing)? { "" } else { may(health::rights_of(w, thing)?) }.into(),
            inbox: if theirs { around.inbox.clone() } else { String::new() },
            services: some(services, SERVICES),
            web: if browser::any(w, self.nova)? { ANY } else { "" }.into(),
        })
    }
}

/// What is new begins so, behind the words of the person.
pub const NEWS: &str = "\n\nNova: ";

fn begins(computer: &str, system: &str, who: &[&str], it: &Facts) -> String {
    let system = match system {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    };
    let mut text = format!("You run in Nova on {} ({system}), as {}.", plain(computer), it.who);
    if !it.devices.is_empty() {
        text += &format!(" Also theirs: {}. You work on this one; on another they start a session.", it.devices);
    }
    if !it.rights.is_empty() {
        text += &format!(" {}", it.rights);
    }
    if !refused(who, "open") {
        text += &format!("\n{}", if it.web.is_empty() { BROWSER } else { &it.web });
        // Nobody sits at a run to say yes.
        if it.rights != FREE && !who.contains(&PROGRAM) && !who.contains(&AS_YOU) {
            text += &format!(" {SIGNED_IN}");
        }
    }
    let there = [
        ("inbox", if it.inbox.is_empty() { String::new() } else { format!("their Inbox with {}", it.inbox) }),
        ("draw", "a canvas".into()),
        ("start", "helpers".into()),
        ("borrow", "other programs".into()),
        ("find_tool", if it.services.is_empty() { String::new() } else { format!("connected: {}", it.services) }),
    ];
    let there = there.into_iter().filter(|(tool, what)| !what.is_empty() && !refused(who, tool));
    let there = there.map(|(tool, what)| format!("{what} (`{tool}`)")).collect::<Vec<_>>();
    if !there.is_empty() {
        text += &format!("\nAlso here: {}.", there.join("; "));
    }
    text
}

/// The devices without how each of them stands.
fn named(devices: &str) -> impl Iterator<Item = &str> {
    devices
        .split(", ")
        .filter(|it| !it.is_empty())
        .map(|it| it.trim_end_matches(" (connected)").trim_end_matches(" (closed)"))
}

/// What is otherwise than the agent knows it.
fn since(knew: &Facts, is: &Facts) -> Vec<String> {
    let mut all = vec![];
    let mut says = |was: &str, is: &str, words: String| {
        if was != is && !words.is_empty() {
            all.push(words);
        }
    };
    let or = |is: &str, says: String, none: &str| if is.is_empty() { none.to_owned() } else { says };
    says(&knew.who, &is.who, format!("You run as {}.", is.who));
    // Which of them is there now changes all day. Only one that was not named is news.
    let new = named(&is.devices).any(|it| !named(&knew.devices).any(|had| had == it));
    says(&knew.devices, &is.devices, if new { format!("Also theirs: {}.", is.devices) } else { String::new() });
    says(&knew.rights, &is.rights, is.rights.clone());
    let none = "Their Inbox is no longer open to you.";
    says(&knew.inbox, &is.inbox, or(&is.inbox, format!("Their Inbox holds {} (`inbox`).", is.inbox), none));
    let none = "No service is connected.";
    says(&knew.services, &is.services, or(&is.services, format!("Connected: {} (`find_tool`).", is.services), none));
    says(&knew.web, &is.web, or(&is.web, is.web.clone(), BROWSER));
    all
}

/// Behind the first words that an agent hears. In a room with others nothing of it: that is only the person's, and its agent
/// opens no page there.
pub fn starts(
    host: &Host,
    w: &mut Write,
    (thing, agent, who): (ThingId, &str, &[&str]),
    goes_on: bool,
    around: &Around,
) -> Result<String> {
    if rooms::table(w, thing)?.is_some() {
        return Ok(String::new());
    }
    let mut all = w.kept::<All>(KEPT, thing.0)?.unwrap_or_default();
    if let Some(it) = all.get(agent).filter(|_| goes_on) {
        return Ok(it.start.clone());
    }
    let first = host.facts(w, thing, around)?;
    let start = begins(&host.me.name, &host.me.system, who, &first);
    all.insert(agent.into(), Heard { start: start.clone(), knows: first.clone(), first, nearly: false });
    w.keep(KEPT, thing.0, Some(&all))?;
    Ok(start)
}

/// What goes with a message, once: what is otherwise by now, and that the plan is nearly used up.
pub fn changed(host: &Host, w: &mut Write, thing: ThingId, agent: &str, around: &Around) -> Result<String> {
    let mut all = w.kept::<All>(KEPT, thing.0)?.unwrap_or_default();
    let Some(it) = all.get_mut(agent) else { return Ok(String::new()) };
    let (is, nearly) = (host.facts(w, thing, around)?, around.used >= NEARLY);
    let mut news = since(&it.knows, &is);
    if nearly && !it.nearly {
        news.push(format!("{}% of the plan you run on is used: give small work to a smaller model.", around.used));
    }
    if it.knows == is && it.nearly == nearly {
        return Ok(String::new());
    }
    (it.knows, it.nearly) = (is, nearly);
    w.keep(KEPT, thing.0, Some(&all))?;
    Ok(if news.is_empty() { String::new() } else { format!("{NEWS}{}", news.join(" ")) })
}

/// The agents here know only their start for sure: what came with a message may be gone with what was summed up.
pub fn forgot(w: &mut Write, thing: ThingId) -> Result<()> {
    let Some(mut all) = w.kept::<All>(KEPT, thing.0)? else { return Ok(()) };
    all.values_mut().for_each(|it| (it.knows, it.nearly) = (it.first.clone(), false));
    w.keep(KEPT, thing.0, Some(&all))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All of a start, as it is put together. The drivers read the same file, so that what reaches each program is this.
    const WHOLE: &str = include_str!("../tests/start.md");

    fn full() -> Facts {
        Facts {
            who: "Opus 5.6 of Claude Code on their plan Max".into(),
            devices: "Desktop (connected), iPhone (closed)".into(),
            rights: may(Rights::All).into(),
            inbox: "mail and meetings".into(),
            services: "linear and stripe".into(),
            web: String::new(),
        }
    }

    fn whole(it: &Facts, who: &[&str]) -> String {
        format!(
            "{} You are session 9f3ab2.\n\n{}",
            include_str!("thread.md").trim_end(),
            begins("MacBook", "macos", who, it)
        )
    }

    #[test]
    fn a_whole_start_says_where_it_is_in_few_letters() {
        let is = whole(&full(), &[]);
        assert_eq!(is, WHOLE.trim_end());
        assert!(is.len() < 1_600, "{} letters", is.len());
        let nova = include_str!("nova.md").trim_end().len() + 2 + begins("MacBook", "macos", &[], &full()).len();
        assert!(nova <= 2_000, "Nova's own: {nova} letters");
        for rights in [Rights::Asks, Rights::All] {
            let is = begins("MacBook", "macos", &[], &Facts { rights: may(rights).into(), ..full() });
            assert!(is.len() <= 600, "{rights:?}: {}", is.len());
        }
    }

    #[test]
    fn what_nobody_knows_and_what_it_may_not_do_is_left_out() {
        let bare = begins("Shed", "linux", &[], &Facts { who: "Codex".into(), ..Facts::default() });
        assert!(bare.starts_with("You run in Nova on Shed (Linux), as Codex.\nFor the web"), "{bare}");
        for not in ["Inbox", "connected", "devices", "plan", "()"] {
            assert!(!bare.contains(not), "{not}: {bare}");
        }
        let reads = begins("Shed", "linux", &[nova_mcp::READS], &full());
        assert!(!reads.contains("`draw`") && reads.contains("`inbox`"), "{reads}");
    }

    #[test]
    fn only_who_asks_nobody_is_warned_and_has_the_sign_ins_from_the_start() {
        for rights in [Rights::All, Rights::Auto, Rights::Asks, Rights::Reads] {
            let is = begins("Shed", "linux", &[], &Facts { rights: may(rights).into(), ..full() });
            let free = rights == Rights::All;
            assert_eq!(is.contains(FREE), free, "{is}");
            assert_eq!(is.contains("their sign-ins once they say yes"), !free, "{is}");
        }
        let run = begins("Shed", "linux", &[AS_YOU], &full());
        assert!(run.contains("For the web use Nova's browser") && !run.contains("once they say yes"), "{run}");
    }

    #[test]
    fn only_what_changed_is_said() {
        let knew = full();
        assert!(since(&knew, &full()).is_empty());
        let is = Facts { who: "Haiku 5.5 of Claude Code".into(), services: String::new(), ..full() };
        assert_eq!(since(&knew, &is), ["You run as Haiku 5.5 of Claude Code.", "No service is connected."]);
        let any = Facts { web: ANY.into(), ..full() };
        assert_eq!((since(&knew, &any), since(&any, &knew)), (vec![ANY.to_owned()], vec![BROWSER.to_owned()]));
        let start = begins("Shed", "linux", &[], &any);
        assert!(start.contains(ANY) && !start.contains(BROWSER), "{start}");
        let is = Facts { devices: String::new(), ..full() };
        assert!(since(&knew, &is).is_empty(), "one that is only forgotten is no news");
        // A phone sleeps and wakes all day.
        let is = Facts { devices: "Desktop (closed), iPhone (connected)".into(), ..full() };
        assert!(since(&knew, &is).is_empty(), "{:?}", since(&knew, &is));
        let is = Facts { devices: "Desktop (closed)".into(), ..full() };
        assert!(since(&knew, &is).is_empty(), "nor is one that was not there for long");
        let devices = "Desktop (connected), iPad (connected), iPhone (closed)";
        let is = Facts { devices: devices.into(), ..full() };
        assert_eq!(since(&knew, &is), [format!("Also theirs: {devices}.")]);
    }
}
