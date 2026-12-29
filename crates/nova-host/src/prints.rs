//! What a running command prints, for a window on a slow line: nothing by itself, and its last lines to who looks at them.

use crate::Host;
use nova_model::{Body, CallState, Got, Item, ItemId, ThingId, Tool};
use nova_store::Result;
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::{
    sync::Notify,
    time::{sleep, timeout},
};
use uuid::Uuid;

/// As many as one sees at once in the hand, and never more than that of one long line.
const LINES: usize = 12;
const LETTERS: usize = 1_200;
/// Between two answers.
const PAUSE: Duration = Duration::from_millis(400);
/// So often it is looked whether the window is still there.
const THERE: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct Prints {
    /// Those that run, as a quiet window has them.
    known: HashMap<ItemId, Item>,
    more: Arc<Notify>,
}

fn prints(item: &Item) -> Option<&str> {
    match &item.body {
        Body::Call(it) if it.tool == Tool::Run && it.state == CallState::Running => Some(&it.out),
        _ => None,
    }
}

/// What it has printed until now is left out.
pub fn hush(item: &mut Item) {
    if prints(item).is_some()
        && let Body::Call(it) = &mut item.body
    {
        it.out.clear();
        it.said = None;
    }
}

impl Prints {
    /// These as a quiet window gets them, without those of which only the words of a command are new. None: they are the same
    /// for all.
    pub fn quiet(&mut self, items: &[Item]) -> Option<Vec<Item>> {
        let mut same = true;
        let mut all = vec![];
        for item in items {
            if prints(item).is_none() {
                same &= self.known.remove(&item.id).is_none();
                all.push(item.clone());
                continue;
            }
            same = false;
            let mut item = item.clone();
            hush(&mut item);
            if self.known.insert(item.id, item.clone()).is_none_or(|was| was.body != item.body) {
                all.push(item);
            }
        }
        if !same {
            self.more.notify_waiters();
        }
        (!same).then_some(all)
    }
}

fn end(out: &str) -> &str {
    let out = out.trim_end();
    let from = out.rmatch_indices('\n').nth(LINES - 1).map_or(0, |(at, _)| at + 1);
    &out[out.ceil_char_boundary(from.max(out.len().saturating_sub(LETTERS)))..]
}

/// Never 0, which says that there is nothing yet.
fn mark(text: &str) -> u32 {
    Uuid::new_v5(&Uuid::nil(), text.as_bytes()).as_fields().0.max(1)
}

impl Host {
    /// None: the window is gone.
    pub async fn prints(&self, window: u64, (thing, item): (ThingId, ItemId), had: u32) -> Option<Result<Got>> {
        if had != 0 {
            sleep(PAUSE).await;
        }
        let more = self.core().prints.more.clone();
        loop {
            let news = more.notified();
            {
                let mut core = self.core();
                let open = core.windows.get(&window)?.open.contains(&thing);
                let now = match core.store.write(nova_store::Keep::Soon, |w| w.item(item)) {
                    Ok((it, _)) => it.filter(|it| open && it.thing == thing),
                    Err(why) => return Some(Err(why)),
                };
                let Some(out) = now.as_ref().and_then(prints) else {
                    return Some(Ok(Got::Prints { text: String::new(), had: 0, over: true }));
                };
                let text = end(out);
                if mark(text) != had {
                    return Some(Ok(Got::Prints { text: text.into(), had: mark(text), over: false }));
                }
            }
            let _ = timeout(THERE, news).await;
        }
    }
}

#[test]
fn the_end_is_what_one_sees_of_it() {
    let all: Vec<_> = (1..=60).map(|n| format!("line {n}")).collect();
    assert_eq!(end(&(all.join("\n") + "\n\n")), all[48..].join("\n"));
    assert_eq!(end("one"), "one");
    let long = "\u{e4}".repeat(5_000);
    assert!(end(&long).len() <= LETTERS && end(&long).starts_with('\u{e4}'));
}
