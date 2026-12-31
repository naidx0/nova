//! The models that run on this computer, as one row of Connections: what is there, what is on its way, or one that fits.

use crate::connected::{BAD, Does, GOOD, IDLE, LOOK, Row, Stands, agent, here, of_agent, stands};
use crate::{Desk, Reach, Show, line};
use nova_model::{
    Act, Get, begins_large,
    local::{BROKE_OFF, DoLocal, Goes, Local, LocalIs, LocalModel, Missing, OLLAMA, Step},
};

pub const RUNS_HERE: &str = if cfg!(target_os = "macos") { "Runs on this Mac" } else { "Runs on this computer" };
pub const NONE_FITS: &str = "No model fits this computer";
/// Whoever types the beginning of one of these looks for a model that runs here.
const NAMES: [&str; 4] = ["local", "ollama", "models", "lm studio"];
const MOST: usize = 3;

fn size(bytes: u64) -> String {
    line::size(bytes as f32 / 1e9).replace(".0 ", " ")
}

/// So much room is missing for it, and never less than that.
fn lacks(it: &Local, bytes: u64) -> Option<String> {
    let tenth = 100_000_000;
    let more = bytes.saturating_sub(it.free?).div_ceil(tenth) * tenth;
    (more > 0).then(|| format!("{} more room", size(more)))
}

/// The first sentence of the engine, beside lines that have no full stop. The second line has all of it.
fn plain(words: &str) -> &str {
    let first = words.split_once(". ").map_or(words, |it| it.0);
    first.strip_suffix('.').unwrap_or(first)
}

impl Desk {
    pub(crate) fn heard_local(&mut self, h: usize, it: Local) {
        if self.hosts[h].local.as_ref() != Some(&it) {
            self.hosts[h].local = Some(it);
            self.show(Show::Control);
        }
    }

    /// Nothing: its engine said nothing of them yet.
    pub(crate) fn local(&self) -> Option<&Local> {
        self.hosts[here(self)?].local.as_ref()
    }

    /// From now on its engine tells each change.
    pub(crate) fn asks_local(&mut self) {
        if let Some(h) = here(self).filter(|h| self.hosts[*h].reach == Reach::Here) {
            self.hosts[h].local_asked = true;
            self.ask(h, crate::Asked::Local, Get::Local);
        }
    }

    pub(crate) fn wants_local(&self) -> bool {
        here(self).is_some_and(|h| self.hosts[h].reach == Reach::Here && !self.hosts[h].local_asked)
    }

    pub fn do_local(&mut self, act: DoLocal) {
        if let Some(h) = here(self) {
            self.tell_do(h, Act::Local(act));
        }
    }

    /// Whoever looks for one hears it when there is none and none fits.
    pub fn no_model_here(&self, typed: &str) -> bool {
        let typed = typed.trim().to_lowercase();
        let named = typed.len() > 2 && NAMES.iter().any(|it| it.starts_with(&typed));
        named && self.local().is_some_and(|it| !it.looks && row(self).is_none())
    }
}

/// How the row stands. Nothing: there is none, and none fits.
pub(crate) fn row(d: &Desk) -> Option<Stands> {
    let it = d.local()?;
    if let Some(goes) = &it.goes {
        return Some(of_goes(d, it, goes));
    }
    let of = |is: fn(&LocalIs) -> bool| it.here.iter().filter(move |one| is(&one.is));
    let mut ready = of(|is| *is == LocalIs::Ready);
    if let Some(one) = ready.next() {
        let about = match ready.count() {
            0 if one.slow => format!("{}, slow here", one.label),
            0 => one.label.clone(),
            more => format!("{}, {more} more", one.label),
        };
        return Some(stands(RUNS_HERE, GOOD, about, None));
    }
    if let Some(closed) = it.missing.iter().find(|one| one.there) {
        return Some(opens(closed, IDLE));
    }
    if let Some(one) = of(|is| *is == LocalIs::Untried).next() {
        let does = Does::Local(DoLocal::SetUp(one.id.clone()));
        return Some(stands(RUNS_HERE, IDLE, format!("{} is here already", one.label), Some(("Use it", does))));
    }
    let offer = it.offers.first();
    let no = it.here.iter().find_map(|one| if let LocalIs::No(why) = &one.is { Some((one, why)) } else { None });
    let Some((one, why)) = no else { return offer.map(|one| of_offer(it, one, None)) };
    let about = match why.strip_prefix("It ") {
        Some(rest) => format!("{} {}", one.label, plain(rest)),
        None => format!("{}: {}", one.label, plain(why)),
    };
    Some(match offer {
        Some(offer) => of_offer(it, offer, Some(about)),
        None => stands(RUNS_HERE, IDLE, about, None),
    })
}

/// `instead`: why the one that is here does not go. Its size stands on the press, for so much comes over the line.
fn of_offer(it: &Local, one: &LocalModel, instead: Option<String>) -> Stands {
    if let Some(room) = lacks(it, one.size) {
        return match instead {
            Some(about) => stands(RUNS_HERE, IDLE, about, None),
            None => stands(RUNS_HERE, IDLE, format!("{} needs {room}", one.label), Some(LOOK)),
        };
    }
    let press = match instead {
        Some(_) => format!("Get {}, {}", one.label, size(one.size)),
        None => format!("Get it, {}", size(one.size)),
    };
    let about = instead.unwrap_or_else(|| {
        let what = one.words.chars().next().map(|c| c.to_lowercase().chain(one.words.chars().skip(1)).collect());
        [Some(one.label.clone()), what].into_iter().flatten().collect::<Vec<String>>().join(", ")
    });
    let does = Does::Local(DoLocal::Get { id: one.id.clone(), size: one.size });
    Stands { press, ..stands(RUNS_HERE, IDLE, about, Some(("Get it", does))) }
}

/// It is on this computer and only has to run.
fn opens(it: &Missing, is: (bool, bool)) -> Stands {
    stands(RUNS_HERE, is, format!("{} is closed", it.name), Some(("Open it", Does::Ollama)))
}

fn of_goes(d: &Desk, it: &Local, goes: &Goes) -> Stands {
    let name = &goes.label;
    if !goes.no.is_empty() {
        let offer = it.offers.iter().find(|one| one.id == goes.id);
        let there = it.here.iter().any(|one| one.id == goes.id);
        let again = match offer {
            Some(one) => Some(DoLocal::Get { id: one.id.clone(), size: one.size }),
            None => there.then(|| DoLocal::SetUp(goes.id.clone())),
        };
        let loads = goes.step == Step::Download;
        let about = match lacks(it, goes.of.saturating_sub(goes.done)).filter(|_| loads) {
            Some(room) => format!("{name} needs {room}"),
            None if goes.no == BROKE_OFF => format!("Broke off at {}", size(goes.done)),
            None => begins_large(plain(&goes.no)),
        };
        let press = if loads && goes.done > 0 { "Go on" } else { "Try again" };
        return stands(RUNS_HERE, BAD, about, again.map(|it| (press, Does::Local(it))));
    }
    if goes.step == Step::Programs
        && let Some(lacks) = it.missing.first()
    {
        if lacks.there {
            return opens(lacks, BAD);
        }
        let about = format!("{name} needs {} first", lacks.name);
        // An agent comes as each of them does.
        let at = (0..).map_while(|at| agent(d, at)).position(|it| it.name == lacks.agent);
        let does = match at.filter(|_| !lacks.agent.is_empty()) {
            Some(at) => of_agent(d, at, Row::Agent(at)).does.map(|(words, _)| (words, Does::Of(at))),
            None => Some(("Get Ollama", Does::Page("https://ollama.com/download"))),
        };
        return stands(RUNS_HERE, BAD, about, does);
    }
    let (about, part) = match goes.step {
        Step::Download if goes.of > 0 => {
            let (done, of) = (goes.done as f32 / 1e9, size(goes.of));
            (format!("{name}, {done:.1} of {of}"), Some(goes.done as f32 / goes.of as f32))
        }
        Step::Try => (format!("Trying {name}"), None),
        _ => (format!("{name}, getting ready"), None),
    };
    let does = Some(("Stop", Does::Local(DoLocal::Stop)));
    Stands { part, ..stands(RUNS_HERE, IDLE, about, does) }
}

/// It is on its way and needs nobody.
pub fn goes_on(d: &Desk) -> bool {
    row(d).is_some_and(|it| matches!(it.does, Some((_, Does::Local(DoLocal::Stop)))))
}

/// The second line of the row: where they come from and what they take. And what else one can do.
pub fn more(d: &Desk) -> (Vec<String>, Vec<(String, DoLocal)>) {
    let Some(it) = d.local() else { return (vec![], vec![]) };
    let ready: Vec<_> = it.here.iter().filter(|one| one.is == LocalIs::Ready).take(MOST).collect();
    let shown = if ready.is_empty() { it.offers.first().into_iter().collect() } else { ready.clone() };
    let says = |one: &LocalModel| {
        let takes = if one.takes > 0 { format!(" Takes {} of memory.", size(one.takes)) } else { String::new() };
        format!("{} runs with {}.{takes}", one.label, one.by)
    };
    let mut ways = vec![];
    for one in ready.iter().filter(|one| one.holds > 0) {
        ways.push((format!("Free the memory of {}", one.label), DoLocal::LetGo(one.id.clone())));
    }
    for one in ready.iter().filter(|one| one.id.starts_with(OLLAMA)) {
        ways.push((format!("Delete {}", one.label), DoLocal::Delete(one.id.clone())));
    }
    if it.goes.is_some() && !goes_on(d) {
        ways.push(("Leave it".into(), DoLocal::Stop));
    }
    let why = it.goes.iter().map(|it| &it.no).filter(|no| no.contains(". ") && *no != BROKE_OFF).cloned();
    (why.chain(shown.into_iter().map(says)).collect(), ways)
}

/// What comes back when it is deleted.
pub fn frees(d: &Desk, id: &str) -> Option<(String, String)> {
    let one = d.local()?.here.iter().find(|one| one.id == id)?;
    Some((one.label.clone(), size(one.size)))
}
