//! What is known of each step of a talk. It is read once, when the step comes or becomes another, so that a turn of a thousand
//! steps does not read all its commands again for every one more.

use crate::{
    chat,
    command::{self, For, Tests, is_whole},
    deeds::{self, Now},
    story::{counted, failed},
    weighs, words,
};
use nova_model::{
    Body, CallState, Item, ItemId, Ms, Proven, Tool,
    proof::{each_file, is_reading},
    tools::What,
};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, DefaultHasher, Hash, Hasher};

/// How a step went, as far as that says something of another try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Went {
    Well,
    Wrong,
    /// It goes on, was stopped, was not allowed, or nobody knows, as where another command after it hides how it ended.
    Nobody,
}

/// Where a command began. The shell of some agents stays where one before it went, and that of others does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Stands {
    /// It says so itself, or it is nothing to it.
    There,
    /// It went there first, from wherever it was: `cd shop && npm test`. Nothing: it stands where the one before it left it.
    From(Option<u64>),
}

/// Whether the next command can begin somewhere else after this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Goes {
    Nowhere,
    To(u64),
    Anywhere,
}

#[derive(Clone, Debug)]
pub(crate) struct Known {
    /// What a command is for.
    pub what: For,
    /// Whether tests run in a command.
    pub tests: Tests,
    /// How a command ended is hidden by what stands after it.
    pub hides: bool,
    /// It is over and went well, and that is sure.
    pub proves: bool,
    /// It says itself that it was in another folder.
    pub elsewhere: bool,
    /// Nothing that tests see can be another one because of it: it looked, it ran tests, or it wrote what only people read.
    pub leaves: bool,
    /// The same when the engine saw no change after it: a check that writes nothing into the sources.
    pub checks: bool,
    /// The place in which it only looked.
    pub looks: Option<String>,
    /// Two with the same say the same, as `chat::says` has it.
    pub says: Option<u64>,
    /// What it is about: only a step with the same one can put it right. Nothing: nobody knows.
    aim: Option<u64>,
    went: Went,
    stands: Stands,
    goes: Goes,
    began: Ms,
    /// Only what began after that can put it right. Nothing: its program did not say how long it took.
    ended: Option<Ms>,
    /// Its line while it is new. Nothing after a rest: `deeds::step` works it out again.
    pub now: Option<Box<Now>>,
    /// "2 failed" or "14 passed", of one that is over.
    pub figure: Option<String>,
}

pub(crate) use nova_model::proof::is_several as is_a_number_of_files;

fn hash(it: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    it.hash(&mut hash);
    hash.finish()
}

impl Known {
    pub(crate) fn of(item: &Item) -> Self {
        #[cfg(test)]
        tests::READ.set(tests::READ.get() + u64::from(matches!(item.body, Body::Call(_) | Body::Did(_))));
        let read = match &item.body {
            Body::Call(call) if call.tool == Tool::Run => command::read(&call.target),
            _ => command::Read::default(),
        };
        let aim = match &item.body {
            // Without a word about what, two of them can be about two things.
            Body::Call(call) if call.target.trim().is_empty() || is_a_number_of_files(call) => None,
            Body::Call(call) if call.tool == Tool::Run => Some(hash(("run", &read.does, &call.at))),
            Body::Call(call) => Some(hash((format!("{:?}", call.tool), &call.target))),
            Body::Did(did) if did.name.trim().is_empty() && did.thing.is_none() => None,
            Body::Did(did) => {
                Some(hash((format!("{:?}", did.what), &did.name, did.thing.filter(|_| did.name.is_empty()))))
            }
            _ => None,
        };
        let went = match &item.body {
            _ if failed(item) => Went::Wrong,
            Body::Call(call) => match call.state {
                // What the words say counts all the same.
                CallState::Done if read.hides && !passed(call.own_result()) => Went::Nobody,
                // A search that found nothing went well. Of what it searched in, that says nothing.
                CallState::Failed if read.hides && read.what != For::Search => Went::Nobody,
                CallState::Done | CallState::Failed => Went::Well,
                CallState::Running | CallState::CutOff | CallState::Refused => Went::Nobody,
            },
            Body::Did(_) if !chat::is_looking(item) => Went::Well,
            _ => Went::Nobody,
        };
        let proves = match &item.body {
            Body::Call(call) if call.state != CallState::Done || failed(item) => false,
            // What stands after it hides how it ended. Then only a count of all of them says it.
            Body::Call(call) if read.hides => call.proven == Proven::Count && !read.blind,
            Body::Call(call) => call.proven != Proven::Nothing,
            _ => false,
        };
        // "46 passed" of "46 passed, 2 failed" would say that all is well.
        let figure = |result: &str| {
            counted(result, words::FAILED).filter(|it| !it.starts_with("0 ")).or_else(|| counted(result, "passed"))
        };
        let to = read.stands.as_deref();
        let (mut stands, mut goes, mut ended) = (Stands::There, Goes::Nowhere, None);
        if let Body::Call(call) = &item.body {
            ended = call.took.map(|it| item.at + it);
            // Whoever says beside each command where it ran begins each in the folder that it says.
            if call.tool == Tool::Run && call.at.is_empty() {
                if !to.is_some_and(is_whole) {
                    stands = Stands::From(to.map(hash));
                }
                goes = match to {
                    _ if call.is_refused() => Goes::Nowhere,
                    _ if read.goes => Goes::Anywhere,
                    Some(to) => Goes::To(hash(to)),
                    None => Goes::Nowhere,
                };
            }
        }
        Self {
            stands,
            goes,
            began: item.at,
            ended,
            figure: match &item.body {
                Body::Call(call) if call.state == CallState::Done => figure(call.own_result()),
                _ => None,
            },
            what: read.what,
            tests: read.tests,
            hides: read.hides,
            proves,
            elsewhere: read.elsewhere,
            leaves: leaves(item, &read),
            checks: read.checks && matches!(&item.body, Body::Call(call) if call.tool == Tool::Run),
            looks: deeds::looked(item),
            says: chat::says(item).map(hash),
            aim,
            went,
            now: deeds::now(item, read.what).map(Box::new),
        }
    }
}

/// The ids of items are made by chance, and so are these numbers. A step in a long turn asks for thousands of them.
#[derive(Default)]
pub(crate) struct Quick(u64);

impl Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        for it in bytes.chunks(8) {
            let mut eight = [0; 8];
            eight[..it.len()].copy_from_slice(it);
            self.write_u64(u64::from_le_bytes(eight));
        }
    }

    fn write_u64(&mut self, it: u64) {
        // Both halves of the product: ids that differ only at one end would else fall in one place.
        let all = u128::from(self.0.rotate_left(5) ^ it) * 0x9e37_79b9_7f4a_7c15;
        self.0 = all as u64 ^ (all >> 64) as u64;
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

pub(crate) type Quickly = BuildHasherDefault<Quick>;

#[derive(Default)]
pub(crate) struct Kept {
    all: HashMap<ItemId, Known, Quickly>,
    /// The first step of the talk after which its shell can stand in another folder. It stays there in the turns after it as well.
    moved: Option<u64>,
}

impl Kept {
    /// The item is new, or another one than it was. Whether what is `wrong` in its turn stays as it is.
    pub(crate) fn read(&mut self, item: &Item, wrong: &HashSet<ItemId>) -> bool {
        if !matches!(item.body, Body::Call(_) | Body::Did(_)) {
            return self.all.remove(&item.id).is_none();
        }
        let new = Known::of(item);
        let runs = matches!(&item.body, Body::Call(call) if call.state == CallState::Running);
        if new.goes != Goes::Nowhere && !runs {
            self.moved = Some(self.moved.map_or(item.n, |it| it.min(item.n)));
        }
        let leaves = self.leaves(&new, self.all.get(&item.id), wrong);
        self.all.insert(item.id, new);
        leaves
    }

    pub(crate) fn lets_go(&mut self, gone: &HashSet<ItemId>) {
        self.all.retain(|id, _| !gone.contains(id));
        self.all.shrink_to_fit();
    }

    /// Nobody looks at the talk, and the turns of these steps were put away: no row shows the lines that they had.
    pub(crate) fn rests<'a>(&mut self, away: impl Iterator<Item = &'a Item>) {
        for item in away {
            self.all.entry(item.id).and_modify(|it| it.now = None);
        }
        self.all.shrink_to_fit();
    }

    pub(crate) fn weighs(&self) -> usize {
        weighs::room::<(ItemId, Known)>(self.all.capacity()) + self.all.values().map(weighs::shown).sum::<usize>()
    }

    pub(crate) fn get(&self, item: &Item) -> Cow<'_, Known> {
        #[cfg(test)]
        tests::ASKED.set(tests::ASKED.get() + 1);
        self.all.get(&item.id).map_or_else(|| Cow::Owned(Known::of(item)), Cow::Borrowed)
    }

    /// Whether these, which are new or others than they `were`, leave what is `wrong` in their turn as it is. Then nobody has to
    /// go through all of it.
    fn leaves(&self, new: &Known, was: Option<&Known>, wrong: &HashSet<ItemId>) -> bool {
        let same = |id: &ItemId| self.all.get(id).is_none_or(|it| it.aim == new.aim);
        let says_nothing = was.is_none_or(|it| it.went == Went::Nobody && it.goes == new.goes);
        match new.went {
            _ if !says_nothing => false,
            Went::Nobody => true,
            Went::Well => !wrong.iter().any(same),
            Went::Wrong => false,
        }
    }

    /// Whether it began where the shell stood, and that went somewhere before.
    pub(crate) fn can_stand_elsewhere(&self, item: &Item) -> bool {
        self.moved.is_some_and(|it| it < item.n) && self.get(item).stands == Stands::From(None)
    }

    /// Whether it was still at it at this time, or nobody knows that.
    pub(crate) fn still_works(&self, item: &Item, at: Ms) -> bool {
        match &item.body {
            Body::Call(call) if call.state == CallState::Running => true,
            Body::Call(call) => self.get(item).ended.map_or(call.behind, |it| it > at + CLOCKS),
            // Whoever was sent off works on.
            Body::Did(_) => true,
            _ => false,
        }
    }

    /// Whether both do the same thing with the same.
    pub(crate) fn is_same(&self, a: &Item, b: &Item) -> bool {
        let (a, b) = (self.get(a), self.get(b));
        a.aim.is_some() && a.aim == b.aim && a.stands == b.stands
    }

    /// Whether the shell stood in the same place for `a` and for `b`. `between`: `a` and all steps after it until `b`.
    pub(crate) fn is_same_place<'a>(&self, a: &Item, b: &Item, mut between: impl Iterator<Item = &'a Item>) -> bool {
        let stands = self.get(a).stands;
        stands == self.get(b).stands
            && (stands == Stands::There
                || between.all(|i| match self.get(i).goes {
                    Goes::Nowhere => true,
                    Goes::To(to) => stands == Stands::From(Some(to)),
                    Goes::Anywhere => false,
                }))
    }

    /// What failed and was not put right by anything after it.
    pub(crate) fn still_wrong<'a>(&self, items: impl DoubleEndedIterator<Item = &'a Item>) -> HashSet<ItemId> {
        // What went well further down, by where it began, and when the last of them did.
        let mut well: HashMap<Stands, HashMap<u64, Ms>> = HashMap::new();
        let mut wrong = HashSet::new();
        for item in items.rev().filter(|i| matches!(i.body, Body::Call(_) | Body::Did(_))) {
            let known = self.get(item);
            match (known.went, known.aim) {
                (Went::Well, Some(aim)) => {
                    let last = well.entry(known.stands).or_default().entry(aim).or_insert(known.began);
                    *last = known.began.max(*last);
                }
                (Went::Wrong, aim) => {
                    let last = aim.and_then(|it| well.get(&known.stands)?.get(&it));
                    if last.is_none_or(|last| known.ended.is_some_and(|it| *last + CLOCKS < it)) {
                        wrong.insert(item.id);
                    }
                }
                _ => {}
            }
            // For what stands over this one, those under it began somewhere else.
            match known.goes {
                Goes::Nowhere => {}
                Goes::To(to) => well.retain(|it, _| [Stands::There, Stands::From(Some(to))].contains(it)),
                Goes::Anywhere => well.retain(|it, _| *it == Stands::There),
            }
        }
        wrong
    }
}

/// See `Known::leaves`. All that is not known to leave everything as it is can have changed something.
fn leaves(item: &Item, read: &command::Read) -> bool {
    match &item.body {
        Body::Call(call) if call.state == CallState::Refused => true,
        Body::Call(call) => match &call.tool {
            Tool::Read | Tool::Search | Tool::Web => true,
            Tool::Run => read.what == For::Tests || read.looks,
            Tool::Write => match each_file(call) {
                Some(all) => all.iter().all(|it| is_reading(it.0)),
                None => is_reading(&call.target),
            },
            Tool::Agent | Tool::Other(_) => false,
        },
        Body::Did(did) => matches!(
            did.what,
            What::Looked
                | What::Found
                | What::Lacked
                | What::Read
                | What::Asked
                | What::Showed
                | What::AskedYou
                | What::Remembered
                | What::Forgot
                | What::Routine
                | What::Errand
                | What::Answers
                | What::Plan
                | What::Removed
                | What::Closed
                | What::Settled
                | What::Set
        ),
        _ => true,
    }
}

/// How long one took and when the next began come from two clocks, and that of Windows moves on every 16 ms. So near to the
/// end of one the next began after it.
const CLOCKS: Ms = 100;

/// Some passed, and it speaks of none that failed.
fn passed(result: &str) -> bool {
    counted(result, "passed").is_some_and(|it| !it.starts_with("0 "))
        && counted(result, words::FAILED).is_none_or(|it| it.starts_with("0 "))
}

/// How it went wrong, in its own words where they are short: "2 failed", "exit 2".
pub(crate) fn came_wrong(item: &Item) -> String {
    let result = if let Body::Call(call) = &item.body { call.own_result().trim() } else { "" };
    let exit = Some(result).filter(|it| it.starts_with("exit ") && !it.contains('\n')).map(str::to_owned);
    counted(result, words::FAILED).or(exit).unwrap_or_else(|| words::FAILED.into())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;

    thread_local! {
        /// How many steps were read, and how often one asked for what is known of one.
        pub(crate) static READ: Cell<u64> = const { Cell::new(0) };
        pub(crate) static ASKED: Cell<u64> = const { Cell::new(0) };
    }
}
