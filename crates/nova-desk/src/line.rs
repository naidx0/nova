//! The small grey words under the box of a session, those of the line at the bottom, and what a press on one says more. The
//! window hears how busy the computer is; what of it is said, and how, is decided here.

use crate::{
    Desk,
    places::Fact,
    usage::{Limit, Plan},
    words,
};
use nova_model::{Ms, ThingId, health::Load};

/// From so many of a hundred on how full it is stands there as a number, too. Until then its ring says it.
const SAYS_ITSELF: u8 = 70;

/// One of the numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Number {
    pub fact: Fact,
    pub key: String,
    /// Whose plan it is. Its mark stands before the number, or `name` where it has none.
    pub agent: String,
    pub name: String,
    pub words: String,
    /// Of a plan that is nearly used up: which stretch that is and how much of it, in place of `words`.
    pub parts: Vec<(String, String)>,
    /// How much of it is used, of a hundred: what its ring shows.
    pub part: Option<u8>,
    /// The same for who does not see the sign before it.
    pub heard: String,
    /// It will be used up soon.
    pub nearly: bool,
}

/// A name, its number, how full that is, and a line under it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meter {
    pub name: String,
    pub words: String,
    pub part: Option<f32>,
    pub under: Option<String>,
    /// When the numbers under it were said. Once that is a while ago, `words::aged` stands in place of the words.
    pub said: Option<Ms>,
    /// What it is of, when it is one of a plan.
    pub limit: Option<Limit>,
}

impl Meter {
    /// As of its limit, unless its name says more than that.
    pub fn parts(&self) -> (&str, &str) {
        self.limit.as_ref().filter(|it| it.name == self.name).map_or((&self.name, ""), Limit::parts)
    }
}

impl Fact {
    /// What can stand under the box of a session, in its order, and what it is called.
    pub const UNDER: [(Self, &'static str, &'static str); 4] = [
        (Self::Computers, "line-computers", "Computer"),
        (Self::Folder, "line-folder", "Folder"),
        (Self::Branch, "line-branch", "Branch"),
        (Self::Talk, "line-context", "Context"),
    ];
    /// And in the line at the bottom.
    pub const FOOT: [(Self, &'static str, &'static str); 5] = [
        (Self::Plans, "line-plans", "Plans"),
        (Self::Processor, "line-processor", "Processor"),
        (Self::Memory, "line-memory", "Memory"),
        (Self::Disk, "line-disk", "Disk"),
        (Self::Network, "line-network", "Network"),
    ];
}

pub fn percent(part: f32) -> String {
    format!("{:.0}%", part * 100.0)
}

/// Bytes a second. A trickle is no news, and a number that is never still is noise.
pub fn speed(bytes: f32) -> String {
    match bytes / 1e3 {
        k if k < 10.0 => "0 KB/s".into(),
        k if k < 100.0 => format!("{:.0} KB/s", (k / 10.0).round() * 10.0),
        k if k < 1000.0 => format!("{:.0} KB/s", (k / 50.0).round() * 50.0),
        k => format!("{:.1} MB/s", k / 1e3),
    }
}

/// Billions of bytes, as the system itself counts a disk. Tenths only where they matter.
pub fn size(it: f32) -> String {
    match it {
        it if it < 10.0 => format!("{it:.1} GB"),
        it if it < 1000.0 => format!("{it:.0} GB"),
        it => format!("{:.1} TB", it / 1000.0),
    }
}

/// Whether so little of a disk is free that its number warns.
pub fn is_full([room, whole]: [f32; 2]) -> bool {
    room < whole / 10.0
}

/// Everything that is said of it. Only when this changes something is drawn anew.
pub fn load_words(it: &Load) -> [String; 6] {
    let [down, up] = it.net.map(speed);
    [
        percent(it.busy),
        size(it.used),
        speed(it.net[0] + it.net[1]),
        down,
        up,
        it.disk.map_or_else(String::new, |it| size(it[0])),
    ]
}

/// More of one of the numbers.
pub fn load_meters(it: &Load, fact: Fact) -> Vec<Meter> {
    let [busy, used, _, down, up, _] = load_words(it);
    let one = |name: &str, words, part, under| Meter { name: name.into(), words, part, under, ..Meter::default() };
    match fact {
        Fact::Processor => {
            vec![one("Processor", busy, Some(it.busy), Some(format!("{} cores", it.cores)))]
        }
        Fact::Memory => {
            let free = format!("{:.1} GB free of {:.0} GB", (it.all - it.used).max(0.0), it.all);
            vec![one("Memory in use", used, Some(it.used / it.all.max(0.1)), Some(free))]
        }
        Fact::Disk => {
            let part = |[free, all]: [f32; 2]| {
                one(
                    "Free on the disk",
                    format!("{} of {}", size(free), size(all)),
                    Some(1.0 - free / all.max(0.1)),
                    None,
                )
            };
            it.disk.map(part).into_iter().collect()
        }
        // Of a computer all of them.
        Fact::Computers => [Fact::Processor, Fact::Memory, Fact::Disk, Fact::Network]
            .into_iter()
            .flat_map(|fact| load_meters(it, fact))
            .collect(),
        Fact::Network => vec![one("Comes in", down, None, None), one("Goes out", up, None, None)],
        _ => vec![],
    }
}

/// So much of all, of a hundred.
fn of_hundred(part: f32) -> Option<u8> {
    Some((part * 100.0).round().clamp(0.0, 100.0) as u8)
}

fn plain(fact: Fact, key: &str, words: String, heard: String) -> Number {
    Number { fact, key: key.into(), words, heard, ..Number::default() }
}

impl Desk {
    /// Where this session is and how full its context is: what stands under its box, from left to right.
    pub fn numbers_of(&self, thing: ThingId) -> Vec<Number> {
        let mut all: Vec<Number> = vec![];
        if let Some(it) = self.machine_of(thing) {
            all.push(plain(Fact::Computers, "computers", it.beside, format!("Runs on {}", it.name)));
        }
        let Some(row) = self.thing(thing) else { return all };
        if let Some(folder) = self.entry(thing).map(|it| it.project).filter(|it| *it != words::NO_PROJECT) {
            let whole = row.works.as_deref().or_else(|| self.space(row.workspace)?.0.folder.as_deref());
            all.push(plain(Fact::Folder, "folder", folder.into(), format!("Works in {}", whole.unwrap_or(folder))));
        }
        if let Some(branch) = &row.branch {
            all.push(plain(Fact::Branch, "branch", branch.clone(), format!("On the branch {branch}")));
        }
        if let Some(it) = self.memory(thing) {
            let part = of_hundred(it.part());
            let words = part.filter(|it| *it >= SAYS_ITSELF).map_or(String::new(), |it| format!("{it}%"));
            let context = plain(Fact::Talk, "context", words, words::context_is(&it));
            all.push(Number { nearly: it.part() >= it.mark().unwrap_or(0.85), part, ..context });
        }
        all.retain(|it| self.says(it.fact));
        all
    }

    /// Of two plans of one maker the one that the session in front uses.
    pub(crate) fn plans_shown(&self) -> Vec<Plan> {
        let front = self.front().thing().and_then(|it| self.rows.get(&it.0)).map(|row| row.h);
        let mut plans = self.plan_limits();
        plans.retain(|it| self.plan_in_use(it));
        plans.sort_by_key(|it| (it.agent.clone(), !front.is_some_and(|h| it.hosts.contains(&h))));
        plans.dedup_by(|a, b| a.agent == b.agent);
        plans
    }

    /// The numbers of the line at the bottom, from left to right. `load` is that of the computer the session in front
    /// runs on.
    pub fn numbers(&self, load: Option<&Load>) -> Vec<Number> {
        let mut all: Vec<Number> = vec![];
        for it in self.plans_shown() {
            // Its ring is that of its fullest stretch, and its card has them all. One that counts a single model says
            // nothing of the others, unless the plan counts nothing but groups of models.
            let groups = it.limits.iter().all(|it| it.of_model);
            let whole = it.limits.iter().filter(|it| groups || !it.of_model);
            // Of two that are as full the first one.
            let Some(fullest) = whole.clone().rev().max_by_key(|it| it.percent) else { continue };
            // What is said, and how bright it is, go with the ring. A single model that is nearly used up stands on the card.
            let says = Some(fullest).filter(|it| it.nearly);
            let parts = says.map(|it| (it.short.clone(), format!("{}%", it.percent))).into_iter().collect();
            let part = Some(fullest.percent.min(100));
            let heard: Vec<_> = whole.map(|it| format!("{}% of {} used", it.percent, it.name.to_lowercase())).collect();
            let heard = format!("{}, {}", it.name, heard.join(", "));
            let nearly = fullest.nearly;
            let key = format!("plan-{}", it.agent);
            let plain = plain(Fact::Plans, &key, String::new(), heard);
            all.push(Number { agent: it.agent, name: it.name, nearly, parts, part, ..plain });
        }
        if let Some(load) = load {
            let [busy, used, net, _, _, free] = load_words(load);
            // These two go up and down all day. Their number is on the card, so nothing beside them ever moves.
            let processor = plain(Fact::Processor, "processor", String::new(), format!("Processor {busy}"));
            all.push(Number { part: of_hundred(load.busy), ..processor });
            let memory = plain(Fact::Memory, "memory", String::new(), format!("{used} of memory in use"));
            all.push(Number { part: of_hundred(load.used / load.all.max(0.1)), ..memory });
            if let Some([room, whole]) = load.disk {
                let nearly = is_full([room, whole]);
                let words = if nearly { format!("{free} free") } else { String::new() };
                let disk = plain(Fact::Disk, "disk", words, format!("{free} free on the disk"));
                all.push(Number { nearly, part: of_hundred(1.0 - room / whole.max(0.1)), ..disk });
            }
            all.push(plain(Fact::Network, "network", net.clone(), format!("Network {net}")));
        }
        all.retain(|it| self.says(it.fact));
        let order = self.foot();
        all.sort_by_key(|it| order.iter().position(|one| one.0 == it.fact));
        all
    }
}
