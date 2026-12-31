//! What takes a computer: who asks it, and the few lines that a card over a number at the bottom has.

use crate::line::{percent, size, speed};
use crate::{Asked, Desk, Meter, Reach, View, places::Fact, usage::Plan, words};
use nova_model::{
    Act, ActId, Get, Ms, Outcome,
    health::{By, Load, Takes},
};

/// What was heard longer ago is no answer to who looks now.
const OLD: Ms = 10_000;
/// A card names so many that take most.
const MOST: usize = 3;

/// What a computer said takes it. Nothing: it was not asked, or it has not answered yet.
#[derive(Default)]
pub(crate) struct Heard {
    programs: Option<(Ms, Vec<Takes>)>,
    folders: Option<(Ms, Vec<Takes>)>,
    /// The press that clears the disk, until it is done.
    pub(crate) clears: Option<ActId>,
}

impl Heard {
    pub(crate) fn of(&mut self, disk: bool) -> &mut Option<(Ms, Vec<Takes>)> {
        if disk { &mut self.folders } else { &mut self.programs }
    }
}

/// One line of all that runs on a computer, with what belongs to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Taker {
    pub by: By,
    pub name: String,
    pub words: String,
    /// Fraction of processor capacity, or memory in GB, before rounding.
    pub amount: f32,
    pub inside: Vec<Taker>,
}

fn line(name: impl Into<String>, words: impl Into<String>) -> Meter {
    Meter { name: name.into(), words: words.into(), ..Meter::default() }
}

/// Gigabytes, and what is less in megabytes, of which so many make one.
fn small(it: f32, many: f32) -> String {
    if it < 1.0 { format!("{:.0} MB", it * many) } else { size(it) }
}

/// What of the memory is Nova's own, what its web pages take, and what all that its agents run.
fn parts(all: &[Takes]) -> [(&'static str, f32); 3] {
    let sum = |of: fn(&By) -> bool| all.iter().filter(|it| of(&it.by)).fold(0.0, |all, it| all + it.size);
    let agents = |by: &By| matches!(by, By::Session(_) | By::Job { .. });
    [("Nova", sum(|by| *by == By::Nova)), ("Web pages", sum(|by| *by == By::Pages)), ("Agents", sum(agents))]
}

/// Gigabytes of memory, as the monitor writes them.
pub fn memory(it: f32) -> String {
    small(it, 1024.0)
}

/// A folder with less than half a megabyte has no line.
pub(crate) fn is_said(it: &Takes) -> bool {
    !small(it.size, 1000.0).starts_with("0 ")
}

/// Why builds stand still, while they do.
fn waits(all: &[Takes]) -> Option<Meter> {
    let many = all.iter().find_map(|it| if let By::Waits(many) = it.by { Some(many) } else { None })?;
    Some(line("Wait for memory", if many == 1 { "1 compiler".into() } else { format!("{many} compilers") }))
}

impl Desk {
    /// Which kinds of folders lay there last time: they have their places before the computer has answered.
    fn last_folders(&self, road: &str) -> Option<&Vec<By>> {
        let host = self.hosts.iter().find(|it| it.road.as_deref() == Some(road))?.id?;
        self.taste.folders.get(&host)
    }

    /// Somebody looks. One question at a time, and only to a computer that answers.
    pub fn ask_takes(&mut self, road: &str, disk: bool) {
        let Some(h) = self.hosts.iter().position(|it| it.road.as_deref() == Some(road)) else { return };
        let waits = self.asked.values().any(|(at, asked)| *at == h && matches!(asked, Asked::Takes(it) if *it == disk));
        if waits || self.hosts[h].reach != Reach::Here || self.hosts[h].room() {
            return;
        }
        let now = self.now;
        if let Some(it) = self.hosts[h].takes.of(disk)
            && now - it.0 > OLD
        {
            it.0 = 0;
        }
        self.ask(h, Asked::Takes(disk), Get::Takes { disk });
    }

    /// What it said last, and whether that still counts: else a new answer is on its way.
    fn last_takes(&self, road: &str, disk: bool) -> Option<(&[Takes], bool)> {
        let it = &self.hosts.iter().find(|it| it.road.as_deref() == Some(road))?.takes;
        if disk { &it.folders } else { &it.programs }.as_ref().map(|it| (&it.1[..], it.0 != 0))
    }

    /// Nothing until it has answered.
    fn takes_at(&self, road: &str, disk: bool) -> Option<&[Takes]> {
        self.last_takes(road, disk).filter(|it| it.1).map(|it| it.0)
    }

    fn taker(&self, by: &By) -> Option<String> {
        Some(match by {
            By::Nova => "Nova".into(),
            By::Pages => "Web pages".into(),
            By::Copies => "Copies for helpers".into(),
            By::Previews => "Previews".into(),
            By::Session(thing) | By::Job { thing, .. } => self.look(View::Thing(*thing)).name.into(),
            By::Other(name) if name.is_empty() => "Other programs".into(),
            By::Other(name) => words::capital(name),
            By::Waits(_) | By::Unknown(_) => return None,
        })
    }

    /// The open monitor already ranks processes below the graph. Skip the hover card's separate ranking.
    pub fn activity_meters(&self, road: &str, fact: Fact, load: &Load, minute: Option<[f32; 2]>) -> Vec<Meter> {
        match fact {
            Fact::Processor => vec![line("Processor", format!("{} of {} cores", percent(load.busy), load.cores))],
            Fact::Memory => {
                let whole = line("Memory", format!("{} of {:.0} GB", size(load.used), load.all));
                [whole].into_iter().chain(self.takes_at(road, false).and_then(waits)).collect()
            }
            _ => self.foot_card(road, fact, load, minute),
        }
    }

    /// The lines of a card over one of the numbers, but of a plan. `minute`: bytes that came in and went out in the last one.
    pub fn foot_card(&self, road: &str, fact: Fact, load: &Load, minute: Option<[f32; 2]>) -> Vec<Meter> {
        // Old numbers are not said, but their lines keep their place, so that nothing jumps when the new ones come.
        let last = self.last_takes(road, fact == Fact::Disk);
        let (takes, old) = (last.map(|it| it.0), last.is_some_and(|it| !it.1));
        let mut lines = match fact {
            Fact::Processor => {
                let mut all: Vec<(String, f32)> = vec![];
                for it in takes.unwrap_or_default() {
                    // A session and what runs for it are one here.
                    let Some(name) = self.taker(&it.by).filter(|_| it.by != By::Other(String::new())) else { continue };
                    match all.iter_mut().find(|it| it.0 == name) {
                        Some(one) => one.1 += it.busy,
                        None => all.push((name, it.busy)),
                    }
                }
                all.sort_by(|a, b| b.1.total_cmp(&a.1));
                let mut lines: Vec<Meter> =
                    all.into_iter().take(MOST).map(|(name, busy)| line(name, percent(busy))).collect();
                // Their place is there from the first moment on, so that the card does not grow under the pointer.
                if takes.is_none() {
                    lines.resize_with(MOST, || line("", ""));
                }
                [line("Processor", percent(load.busy))].into_iter().chain(lines).collect()
            }
            Fact::Memory => {
                let parts = parts(takes.unwrap_or_default());
                let rest = (load.used - parts.iter().map(|it| it.1).sum::<f32>()).max(0.0);
                let says = |it| if takes.is_some() { small(it, 1024.0) } else { String::new() };
                let parts = parts.into_iter().chain([("Everything else", rest)]).map(|(name, it)| line(name, says(it)));
                let whole = line("Memory", format!("{} of {:.0} GB", size(load.used), load.all));
                // One from before this says none of it.
                let waits = takes.filter(|_| !old).and_then(waits);
                [whole]
                    .into_iter()
                    .chain(waits)
                    .chain(parts.filter(|_| takes.is_none_or(|it| !it.is_empty())))
                    .collect()
            }
            Fact::Disk => {
                let free = load.disk.map(|[free, all]| line("Free", format!("{} of {}", size(free), size(all))));
                let names = [
                    (By::Nova, "Sessions and files"),
                    (By::Pages, "Web pages"),
                    (By::Copies, "Copies for helpers"),
                    (By::Previews, "Previews"),
                ];
                let stood = self.last_folders(road);
                let one = |(by, name): (By, &str)| match takes {
                    None => stood.is_none_or(|it| it.contains(&by)).then(|| line(name, "")),
                    Some(all) => all.iter().find(|it| it.by == by).map(|it| line(name, small(it.size, 1000.0))),
                };
                free.into_iter().chain(names.into_iter().filter_map(one)).collect()
            }
            Fact::Network => {
                let [down, up] = load.net.map(speed);
                let sum = |it: f32| small(it / 1e9, 1000.0);
                let minute = minute.map(|[down, up]| {
                    [line("Came in, last minute", sum(down)), line("Went out, last minute", sum(up))]
                });
                let whole = line("Network", speed(load.net[0] + load.net[1]));
                [whole, line("Comes in", down), line("Goes out", up)]
                    .into_iter()
                    .chain(minute.into_iter().flatten())
                    .collect()
            }
            _ => vec![],
        };
        // One with nothing says nothing. The first one is the number itself.
        let mut first = true;
        lines.retain(|it| std::mem::take(&mut first) || !(it.words.starts_with("0%") || it.words.starts_with("0 ")));
        if old && matches!(fact, Fact::Processor | Fact::Memory | Fact::Disk) {
            lines.iter_mut().skip(1).for_each(|it| it.words.clear());
        }
        lines
    }

    /// How much of the memory is Nova's own, how much its web pages take and how much its agents. One with nothing says
    /// nothing, as in the card.
    pub fn memory_parts(&self, road: &str) -> Vec<(&'static str, String)> {
        let parts =
            parts(self.takes_at(road, false).unwrap_or_default()).into_iter().map(|(name, it)| (name, memory(it)));
        parts.filter(|it| !it.1.starts_with("0 ")).collect()
    }

    /// What Nova itself takes with its pages and all that its agents run: a part of the processor, and gigabytes. Nothing
    /// when nobody said it just now.
    pub fn ours(&self, road: &str) -> Option<[f32; 2]> {
        let heard = &self.hosts.iter().find(|it| it.road.as_deref() == Some(road))?.takes.programs;
        let (_, all) = heard.as_ref().filter(|it| self.now - it.0 <= OLD && !it.1.is_empty())?;
        let ours = all.iter().filter(|it| !matches!(it.by, By::Other(_) | By::Waits(_) | By::Unknown(_)));
        Some(ours.fold([0.0; 2], |[busy, size], it| [busy + it.busy, size + it.size]))
    }

    /// How much there is to clear. Nothing below a megabyte. Empty where there was something last time and nobody answered yet.
    pub fn clears(&self, road: &str) -> Option<String> {
        if self.last_takes(road, true).is_none() {
            return self.last_folders(road)?.contains(&By::Previews).then(String::new);
        }
        let size = self.takes_at(road, true)?.iter().find(|it| it.by == By::Previews)?.size;
        (size >= 0.001 && self.hosts.iter().any(|it| it.road.as_deref() == Some(road) && it.takes.clears.is_none()))
            .then(|| small(size, 1000.0))
    }

    /// The questions about programs that wait for an answer.
    #[doc(hidden)]
    pub fn asks_for_takes(&self) -> Vec<u64> {
        self.asked.iter().filter(|(_, it)| matches!(it.1, Asked::Takes(false))).map(|it| *it.0).collect()
    }

    /// Takes what is made again when it is needed off the disk of this computer.
    pub fn clear_disk(&mut self, road: &str) {
        if let Some(h) = self.hosts.iter().position(|it| it.road.as_deref() == Some(road)) {
            let id = self.tell_do(h, Act::Clear);
            self.hosts[h].takes.clears = Some(id);
        }
    }

    /// True: that was it, and what is left is asked anew.
    pub(crate) fn cleared(&mut self, h: usize, id: ActId, outcome: &Outcome) -> bool {
        if self.hosts[h].takes.clears.take_if(|it| *it == id).is_none() {
            return false;
        }
        if let Outcome::No(no) = outcome {
            self.say_note(&no.words);
        }
        if let Some(road) = self.hosts[h].road.clone() {
            self.ask_takes(&road, true);
        }
        true
    }

    /// Everything that takes the processor or the memory of this computer: Nova, its web pages, each session with the
    /// commands that run for it, those that take most first, and then the other programs as one line. Nothing until it was said.
    pub fn runs(&self, road: &str, fact: Fact) -> Option<Vec<Taker>> {
        let takes = self.takes_at(road, false)?;
        let of = |it: &Takes| if fact == Fact::Processor { it.busy } else { it.size };
        let says = |it: f32| if fact == Fact::Processor { percent(it) } else { small(it, 1024.0) };
        // What it is, how much, and how much all of it together.
        type Group = (By, String, f32, Vec<(f32, Taker)>);
        let mut all: Vec<Group> = vec![];
        for it in takes {
            let (by, inner) = match &it.by {
                By::Job { thing, job } => {
                    let words =
                        self.jobs_of(*thing).into_iter().find(|one| one.id == *job).map(|one| one.words.clone());
                    (By::Session(*thing), Some(words.unwrap_or_else(|| "A command".into())))
                }
                By::Other(name) => (
                    By::Other(String::new()),
                    Some(if name.is_empty() { "All others".into() } else { words::capital(name) }),
                ),
                by => (by.clone(), None),
            };
            let Some(name) = self.taker(&by) else { continue };
            let at = all.iter().position(|one| one.0 == by).unwrap_or_else(|| {
                all.push((by, name, 0.0, vec![]));
                all.len() - 1
            });
            all[at].2 += of(it);
            all[at].3.extend(inner.map(|name| {
                (of(it), Taker { by: it.by.clone(), name, amount: of(it), words: says(of(it)), inside: vec![] })
            }));
        }
        // What is not Nova's stands under all that is.
        all.sort_by(|a, b| matches!(a.0, By::Other(_)).cmp(&matches!(b.0, By::Other(_))).then(b.2.total_cmp(&a.2)));
        let one = |(by, name, sum, mut inside): Group| {
            // Another computer gives only the sum of them, and that is no list.
            if inside.iter().all(|it| it.1.by == By::Other(String::new())) {
                inside.clear();
            }
            inside.sort_by(|a, b| {
                (a.1.by == By::Other(String::new()))
                    .cmp(&(b.1.by == By::Other(String::new())))
                    .then(b.0.total_cmp(&a.0))
            });
            Taker { by, name, amount: sum, words: says(sum), inside: inside.into_iter().map(|it| it.1).collect() }
        };
        Some(all.into_iter().map(one).collect())
    }

    /// The active plan first, then other accounts of this provider. Only limits and resets belong on hover.
    pub fn plan_card(&self, agent: &str) -> Option<(Plan, Vec<Meter>)> {
        let mut plans = self.plan_limits();
        plans.retain(|it| it.agent == agent);
        let front = self.front().thing().and_then(|it| self.rows.get(&it.0)).map(|row| row.h);
        plans.sort_by_key(|it| (!self.plan_in_use(it), !front.is_some_and(|h| it.hosts.contains(&h))));
        let many = plans.len() > 2;
        let mut plans = plans.into_iter().enumerate().map(|(n, mut plan)| {
            // Whose they are is said once.
            match &plan.account {
                Some(account) if n > 0 => plan.name.clone_from(account),
                Some(account) => plan.name.push_str(&format!(", {account}")),
                None => {}
            }
            if let Some(computer) = &plan.computer {
                plan.name.push_str(&format!(" on {computer}"));
            }
            plan
        });
        let first = plans.next()?;
        let part = |it: &crate::Limit| Meter {
            part: Some(f32::from(it.percent) / 100.0),
            under: Some(it.until.clone()).filter(|it| !it.is_empty()),
            limit: Some(it.clone()),
            ..line(&*it.name, format!("{}%", it.percent))
        };
        let mut lines: Vec<_> = first.limits.iter().map(part).collect();
        for plan in plans {
            // Of many each has one line: how full its fullest stretch is.
            if many && let Some(it) = plan.limits.iter().max_by_key(|it| it.percent) {
                let words = format!("{} {}%", it.short, it.percent);
                lines.push(Meter { name: plan.name, words, under: None, ..part(it) });
                continue;
            }
            lines.push(Meter { said: Some(plan.at), ..line(&*plan.name, &*plan.plan) });
            lines.extend(plan.limits.iter().map(part));
        }
        Some((first, lines))
    }

    /// What the line at the bottom can show, in the order that the person gave it.
    pub fn foot(&self) -> Vec<(Fact, &'static str, &'static str)> {
        let mut all = Fact::FOOT.to_vec();
        let place = |key: &str| self.taste.foot.iter().position(|it| it == key).unwrap_or(usize::MAX);
        all.sort_by_key(|it| place(it.1));
        all
    }

    /// Puts one of them at this place, and the others make room.
    pub fn put_in_foot(&mut self, fact: Fact, to: usize) {
        let mut all = self.foot();
        let Some(at) = all.iter().position(|it| it.0 == fact) else { return };
        let to = to.min(all.len() - 1);
        if at != to {
            let one = all.remove(at);
            all.insert(to, one);
            self.taste.foot = all.into_iter().map(|it| it.1.to_owned()).collect();
            self.stale = true;
        }
    }
}
