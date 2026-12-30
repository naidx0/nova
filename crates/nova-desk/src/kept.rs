//! What is known of each step of a talk.

use crate::{
    chat,
    command::{self, For},
    deeds::{self, Now},
    story::{counted, failed},
    words,
};
use nova_model::{Body, Call, CallState, Item, ItemId, Tool};
use std::borrow::Cow;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

/// How a step went, as far as that says something of another try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Went {
    Well,
    Wrong,
    /// It goes on, was stopped, was not allowed, or nobody knows, as where another command after it hides how it ended.
    Nobody,
}

#[derive(Clone, Debug)]
pub(crate) struct Known {
    /// What a command is for.
    pub what: For,
    /// The place in which it only looked.
    pub looks: Option<String>,
    /// Two with the same say the same, as `chat::says` has it.
    pub says: Option<u64>,
    /// What it is about: only a step with the same one can put it right. Nothing: nobody knows.
    aim: Option<u64>,
    went: Went,
    /// Its line while it is new.
    pub now: Option<Now>,
    /// "2 failed" or "14 passed", of one that is over.
    pub figure: Option<String>,
}

fn hash(it: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    it.hash(&mut hash);
    hash.finish()
}

impl Known {
    pub(crate) fn of(item: &Item) -> Self {
        let read = match &item.body {
            Body::Call(call) if call.tool == Tool::Run => command::read(&call.target),
            _ => command::Read::default(),
        };
        let aim = match &item.body {
            // Without a word about what, two of them can be about two things.
            Body::Call(call) if call.target.trim().is_empty() => None,
            Body::Call(call) if call.tool == Tool::Run => Some(hash(("run", &read.does))),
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
                CallState::Done if read.hides => Went::Nobody,
                // A search that found nothing went well.
                CallState::Done | CallState::Failed => Went::Well,
                CallState::Running | CallState::CutOff | CallState::Refused => Went::Nobody,
            },
            Body::Did(_) if !chat::is_looking(item) => Went::Well,
            _ => Went::Nobody,
        };
        // "46 passed" of "46 passed, 2 failed" would say that all is well.
        let figure = |result: &str| {
            counted(result, words::FAILED).filter(|it| !it.starts_with("0 ")).or_else(|| counted(result, "passed"))
        };
        Self {
            figure: match &item.body {
                Body::Call(call) if call.state == CallState::Done => figure(&call.result),
                _ => None,
            },
            what: read.what,
            looks: deeds::looked(item),
            says: chat::says(item).map(hash),
            aim,
            went,
            now: deeds::now(item, read.what),
        }
    }
}

#[derive(Default)]
pub(crate) struct Kept;

impl Kept {
    pub(crate) fn get(&self, item: &Item) -> Cow<'_, Known> {
        Cow::Owned(Known::of(item))
    }

    /// What failed and was not put right by anything after it.
    pub(crate) fn still_wrong<'a>(&self, items: impl DoubleEndedIterator<Item = &'a Item>) -> HashSet<ItemId> {
        let (mut well, mut wrong) = (HashSet::new(), HashSet::new());
        for item in items.rev().filter(|i| matches!(i.body, Body::Call(_) | Body::Did(_))) {
            let known = self.get(item);
            match known.went {
                Went::Well => well.extend(known.aim),
                Went::Wrong if known.aim.is_some_and(|it| well.contains(&it)) => {}
                Went::Wrong => _ = wrong.insert(item.id),
                Went::Nobody => {}
            }
        }
        wrong
    }
}

/// How it went wrong, in its own words where they are short: "2 failed", "exit 2".
pub(crate) fn came_wrong(item: &Item) -> String {
    let result = if let Body::Call(Call { result, .. }) = &item.body { result.trim() } else { "" };
    let exit = Some(result).filter(|it| it.starts_with("exit ") && !it.contains('\n')).map(str::to_owned);
    counted(result, words::FAILED).or(exit).unwrap_or_else(|| words::FAILED.into())
}
