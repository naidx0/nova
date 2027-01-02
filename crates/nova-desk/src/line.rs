//! The small grey words under the box of a session, those of the line at the bottom, and what a press on one says more. The
//! window hears how busy the computer is; what of it is said, and how, is decided here.

use crate::{
    Desk, HERE,
    places::Fact,
    usage::{Limit, Plan},
    words,
};
use nova_model::{AgentInfo, Ms, ThingId, health::Load};

/// One of the numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Number {
    pub fact: Fact,
    pub key: String,
    /// Whose plan it is. Its mark stands before the number, or `name` where it has none.
    pub agent: String,
    pub name: String,
    pub words: String,
    /// Of a plan: each stretch with how much of it is used, in place of `words`.
    pub parts: Vec<(String, String)>,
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
                    "Free disk space",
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
        Fact::Network => vec![one("Receiving", down, None, None), one("Sending", up, None, None)],
        _ => vec![],
    }
}

fn plain(fact: Fact, key: &str, words: String, heard: String) -> Number {
    Number { fact, key: key.into(), words, heard, ..Number::default() }
}

impl Desk {
    /// Where this session is and how full its context is: what stands under its box, from left to right.
    pub fn numbers_of(&self, thing: ThingId) -> Vec<Number> {
        let mut all: Vec<Number> = vec![];
        let at = match self.thing(thing) {
            Some(it) if it.on.is_some() => self.computer_for(thing),
            _ => self.computer_at(self.road_of(thing).unwrap_or(HERE)),
        };
        if let Some(it) = at.filter(|it| !it.name.is_empty()) {
            all.push(plain(Fact::Computers, "computers", it.name.into(), format!("Runs on {}", it.name)));
        }
        let Some(row) = self.thing(thing) else { return all };
        if let Some(folder) = self.entry(thing).map(|it| it.reads) {
            let whole = row.works.as_deref().or_else(|| self.space(row.workspace)?.0.folder.as_deref());
            let words = match self.in_copy(thing) {
                Some(true) => format!("{folder}, separate copy"),
                Some(false) => format!("{folder}, same folder"),
                None => folder.into(),
            };
            all.push(plain(Fact::Folder, "folder", words, format!("Works in {}", whole.unwrap_or(folder))));
        }
        if let Some(branch) = &row.branch {
            all.push(plain(Fact::Branch, "branch", branch.clone(), format!("On branch {branch}")));
        }
        if let Some(it) = self.memory(thing) {
            let context = plain(Fact::Talk, "context", String::new(), words::context(&it));
            let parts = vec![("Context".into(), percent(it.part()))];
            all.push(Number { nearly: it.part() >= it.mark().unwrap_or(0.85), parts, ..context });
        }
        // Where a fork works can be chosen there, also by who sees nothing else of that line.
        let chooses = self.in_copy(thing).is_some();
        all.retain(|it| self.says(it.fact) || chooses && it.fact == Fact::Folder);
        all
    }

    /// The thing in front whose computer the line at the bottom is about. A web page is drawn by this window, so that is
    /// about this computer, whichever one keeps the page. A file lies where it lies.
    pub fn works_in_front(&self) -> Option<ThingId> {
        self.front().thing().filter(|it| !self.thing(*it).is_some_and(|it| it.kind.is_site()))
    }

    /// Of two plans of one maker the one that the session in front uses, and with none in front that of this computer. Unless it
    /// is certain that nobody is signed in there, that of another computer is not put in the place of what nobody knows.
    pub(crate) fn plans_shown(&self) -> Vec<Plan> {
        let front = self.plans_of();
        let others = |it: &Plan| front.is_some_and(|h| !it.hosts.contains(&h) && self.has_plan_of(h, &it.agent));
        let mut plans = self.plan_limits();
        plans.retain(|it| self.plan_in_use(it) && !others(it));
        plans.sort_by_key(|it| (it.agent.clone(), !front.is_some_and(|h| it.hosts.contains(&h))));
        plans.dedup_by(|a, b| a.agent == b.agent);
        plans
    }

    /// The computer whose plans come first.
    pub(crate) fn plans_of(&self) -> Option<usize> {
        let front = self.works_in_front().and_then(|it| self.rows.get(&it.0)).map(|row| row.h);
        front.or_else(|| crate::connected::here(self))
    }

    /// Whether the person may spend a plan of that maker on this computer, also when nothing is known of it now.
    fn has_plan_of(&self, h: usize, agent: &str) -> bool {
        let it = &self.hosts[h];
        let may = |it: &AgentInfo| it.signed_in != Some(false) && (it.version.is_some() || it.silent());
        !it.agents_known
            || it.plans.iter().any(|it| nova_model::of_account(&it.agent).0 == agent)
            || it.agents.iter().any(|it| it.name == agent && may(it))
    }

    /// The numbers of the line at the bottom, from left to right. `load` is that of the computer the session in front
    /// runs on.
    pub fn numbers(&self, load: Option<&Load>) -> Vec<Number> {
        let mut all: Vec<Number> = vec![];
        let plans = self.plans_shown();
        // Of many each says how full its fullest stretch is. Its card has the others.
        let short = plans.len() > 2;
        for it in plans {
            // One that counts a single model says nothing of the others. It stands on the page. Of a plan that counts nothing
            // but groups of models the fullest is said, and its card has them all.
            let groups = it.limits.iter().all(|it| it.of_model);
            let whole = it.limits.iter().filter(|it| groups || !it.of_model);
            let fullest = whole.clone().map(|it| it.percent).max();
            let says = whole.clone().filter(|it| !(short || groups) || Some(it.percent) == fullest);
            let mut parts: Vec<_> = says.map(|it| (it.short.clone(), format!("{}%", it.percent))).collect();
            parts.truncate(if short || groups { 1 } else { usize::MAX });
            if parts.is_empty() {
                continue;
            }
            let heard: Vec<_> = whole.map(|it| format!("{}% of {} used", it.percent, it.name.to_lowercase())).collect();
            let heard = format!("{}, {}", it.name, heard.join(", "));
            let nearly = it.limits.iter().any(|it| it.nearly);
            let key = format!("plan-{}", it.agent);
            let plain = plain(Fact::Plans, &key, String::new(), heard);
            all.push(Number { agent: it.agent, name: it.name, nearly, parts, ..plain });
        }
        if let Some(load) = load {
            let [busy, used, net, _, _, free] = load_words(load);
            all.push(plain(Fact::Processor, "processor", busy.clone(), format!("Processor {busy}")));
            all.push(plain(Fact::Memory, "memory", used.clone(), format!("{used} of memory in use")));
            if let Some([room, whole]) = load.disk {
                let disk = plain(Fact::Disk, "disk", format!("{free} free"), format!("{free} of disk space free"));
                all.push(Number { nearly: is_full([room, whole]), ..disk });
            }
            all.push(plain(Fact::Network, "network", net.clone(), format!("Network {net}")));
        }
        all.retain(|it| self.says(it.fact));
        let order = self.foot();
        all.sort_by_key(|it| order.iter().position(|one| one.0 == it.fact));
        all
    }
}
