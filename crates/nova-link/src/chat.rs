//! One watched chat: what the window has, and how stored rows and live words are lined up.
//!
//! The engine announces words up to a tenth of a second before it stores them, and its replies and events may cross. So
//! neither a stored copy nor the stream alone is the whole chat. Each copy is placed by counting: `pos` is where the
//! stream stands in the turn's words and `Turn::held` is how many of them the copy has. Words are added only past that.
use crate::turn::{memory, plan, shows, steps, Memory, Snapshot, Turn};
use nova_model::{Agent, Block, Event, Id, Phase, Pick};
use serde_json::Value;
use std::time::{Duration, Instant};

/// Words announced this long before a read are in what it returns.
const STORED: Duration = Duration::from_millis(250);
const SOON: Duration = Duration::from_millis(100);
const LATER: Duration = Duration::from_secs(1);
/// The longest wait between reads that look for the words heard.
const LONGEST: Duration = Duration::from_secs(3);
/// The newest rows of a chat that are read at first, how many times more each `Earlier` brings, and the most the engine
/// gives.
const ROWS: u32 = 2000;
const MORE: u32 = 4;
const MOST: u32 = 100_000;
/// A live event and its row are timed apart by less than this.
const SAME_MS: u64 = 2000;

enum Sync {
    /// No turn is being heard. `known`: a copy read since this chat was last out of touch says so too.
    Idle { known: bool },
    /// Events are kept until a copy shows where they belong. `whole`: they start where the turn does.
    Joining {
        whole: bool,
        log: Vec<(Instant, Value)>,
        /// Copies that did not show where.
        tries: u32,
    },
    /// `log` holds the events since `from`, to put back on top of an older copy.
    Live {
        from: usize,
        pos: usize,
        log: Vec<(Instant, Value)>,
        /// The turn was heard from its start, so `from` cannot be wrong.
        whole: bool,
    },
}

pub struct Chat {
    /// When the window began to watch it: whatever was asked for before that is of an earlier watch.
    opened: Instant,
    /// The newest rows a copy of it is read with.
    rows: u32,
    sync: Sync,
    /// When a turn was last heard to begin or end: a copy asked for before that is old news.
    since: Option<Instant>,
    turn: Turn,
    running: bool,
    /// What the window shows; the current turn starts at `base`.
    shown: Vec<Block>,
    base: usize,
    /// The turns before it in a copy the window has not seen yet.
    fresh: Option<Vec<Block>>,
    told: bool,
    queued: Vec<String>,
    plan: Said<Option<Vec<Phase>>>,
    agents: Said<Vec<Agent>>,
    memory: Said<Option<Memory>>,
    pick: Said<Option<Pick>>,
    usage: Said<Option<Usage>>,
    /// What was used in the turn of that start, before the connection was lost.
    used: Option<(i64, Usage)>,
    on_plan: Option<bool>,
    earlier: Said<bool>,
}

/// What a turn used so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Usage {
    read: u64,
    written: u64,
    /// `None` once any part of it has no known cost.
    usd: Option<f64>,
    /// As in [`Snapshot::on_plan`].
    plan: Option<bool>,
}

/// A value and the one the window was last told. The first is always told, an empty one too: the window may still show
/// what it knew of this session before.
#[derive(Default)]
struct Said<T> {
    now: T,
    told: Option<T>,
}

impl<T: Clone + PartialEq> Said<T> {
    fn news(&mut self) -> Option<T> {
        (self.told.as_ref() != Some(&self.now)).then(|| {
            self.told = Some(self.now.clone());
            self.now.clone()
        })
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

impl Chat {
    pub fn new() -> Chat {
        Chat {
            opened: Instant::now(),
            rows: ROWS,
            sync: Sync::Idle { known: false },
            since: None,
            turn: Turn::default(),
            running: false,
            shown: Vec::new(),
            base: 0,
            fresh: None,
            told: false,
            queued: Vec::new(),
            plan: Said::default(),
            agents: Said::default(),
            memory: Said::default(),
            pick: Said::default(),
            usage: Said::default(),
            used: None,
            on_plan: None,
            earlier: Said::default(),
        }
    }

    /// The connection was lost: what the window shows stays, and the next copy says what is missing.
    pub fn lost_touch(&mut self) {
        self.sync = Sync::Idle { known: false };
        // It may be another turn by the time it is heard again.
        if let Some(used) = self.usage.now.take() {
            self.used = Some((self.turn.began_ms(), used));
        }
    }

    /// Whether what was asked for at `asked` is of an earlier watch.
    pub fn outlives(&self, asked: Instant) -> bool {
        asked < self.opened
    }

    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// Its next copy reaches further back. `false` when it cannot.
    pub fn earlier(&mut self) -> bool {
        let had = std::mem::replace(&mut self.rows, (self.rows * MORE).min(MOST));
        self.rows > had
    }

    pub fn queue(&mut self, queued: Vec<String>) {
        self.queued = queued;
    }

    pub fn name_agents(&mut self, latest: &dyn Fn(&str) -> Option<String>) {
        for agent in &mut self.agents.now {
            agent.now = latest(&agent.id).unwrap_or_default();
        }
    }

    pub fn has_agent(&self, id: &str) -> bool {
        self.agents.now.iter().any(|a| a.id == id)
    }

    /// What its next message runs on.
    pub fn pick(&self) -> Option<Pick> {
        self.pick.now.clone()
    }

    pub fn steps(&self) -> Option<(u32, u32)> {
        steps(self.plan.now.as_deref()?)
    }

    /// The window has been sent this chat.
    pub fn is_told(&self) -> bool {
        self.told
    }

    /// Whether rows written now belong to a turn whose events are already arriving.
    pub fn is_streaming(&self) -> bool {
        !matches!(self.sync, Sync::Idle { .. })
    }

    /// A live event. Returns how soon a stored copy is needed. `whole`: the engine replays this turn from its start.
    pub fn hear(&mut self, event: &Value, whole: bool, now: Instant) -> Option<Duration> {
        match event["type"].as_str() {
            Some("plan") => {
                self.plan.now = Some(plan(event));
                if let Sync::Live { log, .. } = &mut self.sync {
                    log.push((now, event.clone()));
                }
            }
            Some("context") => {
                // One without a limit is of the same model as before.
                let used = event["context_tokens"].as_u64().unwrap_or(0);
                let same = self.memory.now.map(|(_, limit)| (used, limit));
                self.memory.now =
                    memory(&event["context_tokens"], &event["context_window"]).or(same);
            }
            Some("usage") => self.used(event),
            _ => {}
        }
        let ends = event["type"] == "exit";
        let done = event["type"] == "done";
        if !ends && !done && !shows(event) && event["type"] != "session" {
            return None;
        }
        // The turn before this one ended without saying so.
        if matches!(self.sync, Sync::Live { .. }) && self.turn.ended() && !ends && !done {
            self.sync = Sync::Idle { known: true };
        }
        match &mut self.sync {
            Sync::Idle { .. } if ends || done => Some(Duration::ZERO),
            Sync::Idle { known } => {
                if *known {
                    // A new turn, not the rest of one.
                    (self.usage.now, self.used) = (None, None);
                }
                let whole = whole || *known;
                self.since = Some(now);
                self.sync = Sync::Joining {
                    whole,
                    log: vec![(now, event.clone())],
                    tries: 0,
                };
                Some(Duration::ZERO)
            }
            Sync::Joining { log, whole, .. } => {
                log.push((now, event.clone()));
                if ends || done {
                    Some(Duration::ZERO)
                } else {
                    (!*whole).then_some(SOON)
                }
            }
            Sync::Live { pos, log, .. } => {
                log.push((now, event.clone()));
                apply(&mut self.turn, pos, event);
                if ends {
                    self.running = false;
                    self.since = Some(now);
                    self.sync = Sync::Idle { known: true };
                }
                (ends || done).then_some(Duration::ZERO)
            }
        }
    }

    /// A stored copy asked for at `asked`. Returns how soon another one is needed.
    pub fn take(&mut self, snap: Snapshot, asked: Instant) -> Option<Duration> {
        // It may lack the prompt, or the end. A later copy is on its way.
        if self.since.is_some_and(|since| asked < since) {
            return None;
        }
        let mut again = None;
        let next = match &mut self.sync {
            _ if !snap.running => Sync::Idle { known: true },
            Sync::Idle { known: true } => Sync::Idle { known: true },
            Sync::Idle { known: false } => joining(),
            Sync::Joining { whole, log, tries } => {
                let from = match whole {
                    true => Some(0),
                    false => placed(&snap.turn.words(), log, asked),
                };
                let log = std::mem::take(log);
                match from {
                    Some(from) => {
                        // Words said twice may have been found in the wrong place: a later copy tells.
                        again = (!*whole).then_some(LATER);
                        Sync::Live {
                            from,
                            pos: from,
                            log,
                            whole: *whole,
                        }
                    }
                    None => {
                        // Without words there is nothing to look for, and the next event asks again.
                        let words = log.iter().any(|(_, e)| e["type"] == "text");
                        again = words.then(|| (SOON * 2u32.pow((*tries).min(5))).min(LONGEST));
                        Sync::Joining {
                            whole: false,
                            log,
                            tries: *tries + 1,
                        }
                    }
                }
            }
            Sync::Live {
                from, log, whole, ..
            } => {
                let found = match whole {
                    true => None,
                    false => placed(&snap.turn.words(), log, asked),
                };
                let from = found.unwrap_or(*from);
                Sync::Live {
                    from,
                    pos: from,
                    log: std::mem::take(log),
                    whole: *whole,
                }
            }
        };
        self.sync = next;
        self.running = snap.running;
        let snap_began = snap.turn.began_ms();
        self.turn = snap.turn;
        self.fresh = Some(snap.past);
        self.plan.now = snap.plan;
        self.memory.now = snap.memory;
        self.pick.now = snap.pick;
        self.earlier.now = snap.earlier;
        if let Some((turn, had)) = self.used.take() {
            if turn == snap_began {
                let new = self.usage.now.take();
                self.usage.now = Some(new.map_or(had, |new| had.and(new)));
            }
        }
        self.on_plan = snap.on_plan;
        if let Some(usage) = &mut self.usage.now {
            usage.plan = snap.on_plan;
        }
        let named = std::mem::replace(&mut self.agents.now, snap.agents);
        self.name_agents(&|id| Some(named.iter().find(|a| a.id == id)?.now.clone()));
        if let Sync::Live { pos, log, .. } = &mut self.sync {
            for (_, event) in log {
                if event["type"] == "plan" {
                    self.plan.now = Some(plan(event));
                }
                apply(&mut self.turn, pos, event);
            }
        }
        again
    }

    /// Everything the window does not know yet.
    pub fn news(&mut self, session: &Id) -> Vec<Event> {
        if !self.told && self.fresh.is_none() {
            return Vec::new();
        }
        let session = || session.clone();
        let mut out = Vec::new();
        out.extend(self.draw(session()));
        out.extend(self.plan.news().map(|p| Event::Plan {
            session: session(),
            phases: p.unwrap_or_default(),
        }));
        out.extend(self.agents.news().map(|list| Event::Agents {
            session: session(),
            list,
        }));
        out.extend(self.earlier.news().map(|more| Event::Earlier {
            session: session(),
            more,
        }));
        out.extend(self.memory.news().map(|known| {
            let (used, limit) = known.unwrap_or_default();
            Event::Memory {
                session: session(),
                used,
                limit,
                parts: Vec::new(),
            }
        }));
        out.extend(
            self.usage
                .news()
                .map(Option::unwrap_or_default)
                .map(|u| Event::Usage {
                    session: session(),
                    read: u.read,
                    written: u.written,
                    // A bill or not is said with the amount, so an amount waits until that is known.
                    usd: u.usd.filter(|_| u.plan.is_some()),
                    plan: u.plan == Some(true),
                }),
        );
        out.extend(self.pick.news().flatten().map(|pick| Event::Pick {
            session: session(),
            pick,
        }));
        out
    }

    /// Each `usage` event adds to its turn's.
    fn used(&mut self, event: &Value) {
        let n = |k: &str| event[k].as_u64().unwrap_or(0);
        let usd = event["cost_micro_usd"].as_u64().map(|c| c as f64 / 1e6);
        let read = n("input_tokens") + n("cache_read_tokens") + n("cache_creation_tokens");
        let written = n("output_tokens");
        let new = Usage {
            read,
            written,
            usd,
            plan: self.on_plan,
        };
        self.usage.now = Some(self.usage.now.map_or(new, |had| had.and(new)));
    }

    fn draw(&mut self, session: Id) -> Option<Event> {
        let mut new = self.turn.blocks(self.running);
        new.extend(self.queued.iter().map(|text| Block::You {
            text: text.clone(),
            queued: true,
        }));
        let first = !std::mem::replace(&mut self.told, true);
        let from = match self.fresh.take() {
            Some(past) => {
                self.base = past.len();
                new.splice(0..0, past);
                0
            }
            None => self.base,
        };
        change(session, &mut self.shown, from, new, first)
    }
}

impl Usage {
    fn and(self, more: Usage) -> Usage {
        Usage {
            read: self.read + more.read,
            written: self.written + more.written,
            usd: self.usd.zip(more.usd).map(|(a, b)| a + b),
            plan: more.plan,
        }
    }
}

fn joining() -> Sync {
    Sync::Joining {
        whole: false,
        tries: 0,
        log: Vec::new(),
    }
}

/// Adds what `event` says beyond what `turn` holds.
fn apply(turn: &mut Turn, pos: &mut usize, event: &Value) {
    if event["type"] != "text" {
        // Its place is before words the copy already has, so the copy has it too, at its latest state or a newer one.
        if *pos >= turn.held || event["type"] == "step" {
            turn.push(event, now_ms());
        }
        return;
    }
    let delta = event["delta"].as_str().unwrap_or_default();
    let end = *pos + delta.len();
    if end > turn.held || (delta.is_empty() && end == turn.held) {
        let known = turn.held.saturating_sub(*pos);
        turn.text(delta.get(known..).unwrap_or(delta), event["phase"].as_str());
    }
    *pos = end;
}

/// Where in the turn's stored words the log starts, once the words in it that must be stored are found exactly once.
fn placed(stored: &str, log: &[(Instant, Value)], asked: Instant) -> Option<usize> {
    let heard: String = (log.iter())
        .take_while(|(at, _)| *at + STORED <= asked)
        .filter_map(|(_, e)| e["delta"].as_str())
        .collect();
    if heard.is_empty() {
        return None;
    }
    let first = stored.find(&heard)?;
    (stored.rfind(&heard) == Some(first)).then_some(first)
}

/// What turns `shown` into `new` from `base` on, in as few words as it takes.
fn change(
    session: Id,
    shown: &mut Vec<Block>,
    base: usize,
    mut new: Vec<Block>,
    first: bool,
) -> Option<Event> {
    let old = &shown[base..];
    for (old, new) in old.iter().zip(&mut new) {
        keep_times(old, new);
    }
    let same = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    if same == old.len() && same == new.len() && !first {
        return None;
    }
    let at = base + same;
    if same < old.len() && old.len() == new.len() && old[same + 1..] == new[same + 1..] {
        if let Some(more) = grown(&old[same], &new[same]).map(str::to_owned) {
            shown.truncate(base);
            shown.extend(new);
            return Some(Event::Text { session, at, more });
        }
    }
    let blocks = new[same..].to_vec();
    shown.truncate(at);
    shown.extend_from_slice(&blocks);
    Some(Event::Chat {
        session,
        at,
        blocks,
    })
}

/// A call heard live is stored a moment later. That is no news, so its times stay as they were first said.
fn keep_times(old: &Block, new: &mut Block) {
    let (Block::Work { calls: old, .. }, Block::Work { calls: new, .. }) = (old, new) else {
        return;
    };
    for (old, new) in old.iter().zip(new) {
        let same = (old.kind, &old.target) == (new.kind, &new.target);
        if same && old.at_ms.abs_diff(new.at_ms) < SAME_MS {
            new.at_ms = old.at_ms;
            // A stored row may not say how long it took. The end was heard, so that is known.
            match (old.took_ms, new.took_ms) {
                (Some(old), None) if !new.running => new.took_ms = Some(old),
                (Some(old), Some(took)) if old.abs_diff(took) < SAME_MS => new.took_ms = Some(old),
                _ => {}
            }
        }
    }
}

/// The words `new` has after `old`, when nothing else about the block changed.
fn grown<'a>(old: &Block, new: &'a Block) -> Option<&'a str> {
    match (old, new) {
        (Block::Say { text: a, done: x }, Block::Say { text: b, done: y }) if x == y => {
            b.strip_prefix(a.as_str())
        }
        (
            Block::Work {
                title: t,
                text: a,
                calls: c,
                done: x,
            },
            Block::Work {
                title: u,
                text: b,
                calls: d,
                done: y,
            },
        ) if (t, c, x) == (u, d, y) => b.strip_prefix(a.as_str()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An engine with one turn: every event it announces, and what a read of the first `stored` of them returns.
    struct Engine {
        events: Vec<Value>,
        prompt: bool,
    }

    impl Engine {
        fn new(events: Vec<Value>) -> Engine {
            Engine {
                events,
                prompt: true,
            }
        }
        fn copy(&self, stored: usize, running: bool) -> Snapshot {
            let row = |e: &Value| json!({"role":"agent","kind":e["type"],"body":e.to_string(),"created_at":1,"run_id":"r"});
            let you = json!({"role":"user","kind":"text","body":"Go","created_at":1,"run_id":"r"});
            let rows = (self.prompt.then_some(you).into_iter())
                .chain(self.events[..stored].iter().map(row))
                .collect::<Vec<_>>();
            let began = running.then_some(1);
            Snapshot::read(
                &json!({"detail":{"turn_started_at_ms":began},"messages":rows}),
                "",
                ROWS,
            )
        }
    }

    /// The fixture's rows are of 1970 and its live events of now.
    fn untimed(blocks: &[Block]) -> Vec<Block> {
        let mut blocks = blocks.to_vec();
        for block in &mut blocks {
            if let Block::Work { calls, .. } = block {
                for call in calls {
                    call.at_ms = 0;
                    call.took_ms = call.took_ms.map(|_| 0);
                }
            }
        }
        blocks
    }

    /// The window's own copy, kept only from the events it is sent.
    #[derive(Default)]
    struct Window {
        blocks: Vec<Block>,
        sent: usize,
    }

    impl Window {
        fn see(&mut self, chat: &mut Chat) {
            for event in chat.news(&"1".into()) {
                self.sent += 1;
                match event {
                    Event::Chat { at, blocks, .. } => {
                        assert!(at <= self.blocks.len(), "a gap in the chat");
                        self.blocks.truncate(at);
                        self.blocks.extend(blocks);
                    }
                    Event::Text { at, more, .. } => match &mut self.blocks[at] {
                        Block::Say { text, .. } | Block::Work { text, .. } => text.push_str(&more),
                        other => panic!("words for {other:?}"),
                    },
                    _ => {}
                }
            }
        }
        fn words(&self) -> String {
            (self.blocks.iter())
                .filter_map(|b| match b {
                    Block::Say { text, .. } | Block::Work { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect()
        }
    }

    fn text(delta: &str) -> Value {
        json!({"type":"text","delta":delta})
    }
    fn turn() -> Vec<Value> {
        let step = |status: &str| json!({"type":"step","kind":"term","label":"Ran","target":"ls","status":status,"id":"a"});
        vec![
            text("the "),
            text("the "),
            text("cat "),
            step("running"),
            step("done"),
            text("the "),
            text("the "),
            text("dog "),
            text("the "),
            text("end"),
        ]
    }
    /// However a copy lags the stream, and wherever the window comes in, it never shows a wrong word, and once the
    /// chat has found its place every word is there the moment it is said.
    #[test]
    fn no_copy_loses_or_repeats_a_word() {
        let few = ["the ", "cat ", "the ", "dog ", "the ", "cat ", "ran"].map(text);
        for engine in [Engine::new(turn()), Engine::new(few.to_vec())] {
            let all = engine.events.len();
            let want = engine.copy(all, true).turn.blocks(true);
            for join in 0..all {
                for lag in 0..3 {
                    let placed = follow(&engine, join, lag, &want);
                    assert!(placed || all - join < 6, "never placed from {join}");
                }
            }
        }
    }

    /// Watches from event `join` on, with the newest `lag` events never stored yet. Says whether it found its place.
    fn follow(engine: &Engine, join: usize, lag: usize, want: &[Block]) -> bool {
        let said = |n: usize| -> String {
            (engine.events[..n].iter())
                .filter_map(|e| e["delta"].as_str())
                .collect()
        };
        let (mut chat, mut window) = (Chat::new(), Window::default());
        let mut now = Instant::now();
        let mut placed = false;
        let all = engine.events.len();
        chat.take(engine.copy(join, true), now);
        window.see(&mut chat);
        for i in join..all {
            now += STORED * 4 / 5;
            let again = chat.hear(&engine.events[i], false, now);
            window.see(&mut chat);
            if again.is_some() || i % 3 == 0 {
                let stored = (i + 1).saturating_sub(lag).max(join);
                chat.take(engine.copy(stored, true), now);
                window.see(&mut chat);
            }
            let (seen, so_far) = (window.words(), said(i + 1));
            let at = format!("joined at {join}, lag {lag}, event {i}");
            assert!(so_far.starts_with(&seen), "{at}: {seen:?}");
            if matches!(chat.sync, Sync::Live { .. }) {
                placed = true;
                assert_eq!(seen, so_far, "{at}");
            }
        }
        chat.take(engine.copy(all, true), now + LATER);
        window.see(&mut chat);
        assert_eq!(window.blocks[1..], want[1..], "joined at {join}, lag {lag}");
        placed
    }

    #[test]
    fn a_turn_heard_from_its_start_streams_word_by_word() {
        let engine = Engine::new(turn());
        let (mut chat, mut window) = (Chat::new(), Window::default());
        let now = Instant::now();
        chat.take(Engine::new(Vec::new()).copy(0, false), now);
        window.see(&mut chat);
        let first = now + LATER;
        assert_eq!(
            chat.hear(&engine.events[0], false, first),
            Some(Duration::ZERO)
        );
        // A copy asked for before the turn says nothing about it.
        assert_eq!(chat.take(engine.copy(0, true), now), None);
        chat.take(engine.copy(0, true), first + LATER);
        window.see(&mut chat);
        for (i, event) in engine.events.iter().enumerate().skip(1) {
            assert_eq!(chat.hear(event, false, first + LATER), None);
            window.see(&mut chat);
            let so_far = engine.copy(i + 1, true).turn.blocks(true);
            assert_eq!(untimed(&window.blocks), untimed(&so_far), "after event {i}");
        }
    }

    #[test]
    fn growing_words_are_sent_as_words_even_above_a_queued_message() {
        let mut chat = Chat::new();
        let engine = Engine::new(vec![text("One "), text("two")]);
        let now = Instant::now();
        chat.take(Engine::new(Vec::new()).copy(0, false), now);
        chat.queue(vec!["Then this".into()]);
        chat.news(&"1".into());
        chat.hear(&engine.events[0], false, now);
        chat.take(engine.copy(1, true), now);
        chat.news(&"1".into());
        chat.hear(&engine.events[1], false, now);
        let more = Event::Text {
            session: "1".into(),
            at: 1,
            more: "two".into(),
        };
        assert_eq!(chat.news(&"1".into()), [more]);
        assert!(chat.news(&"1".into()).is_empty(), "nothing is said twice");
    }

    #[test]
    fn coming_back_sends_only_what_was_missed() {
        let engine = Engine::new(turn());
        let (mut chat, mut window) = (Chat::new(), Window::default());
        let now = Instant::now();
        chat.take(engine.copy(3, true), now);
        window.see(&mut chat);
        chat.lost_touch();
        window.see(&mut chat);
        assert_eq!(window.words(), "the the cat ");
        let sent = window.sent;
        chat.take(engine.copy(3, true), now + LATER);
        window.see(&mut chat);
        assert_eq!(window.sent, sent, "nothing new, nothing sent");
        chat.take(engine.copy(10, false), now + LATER);
        window.see(&mut chat);
        assert_eq!(window.words(), "the the cat the the dog the end");
    }

    /// The review's case: the second "go " is heard, and stored so late that only the first is in the next copy.
    #[test]
    fn a_word_said_twice_and_stored_late_is_put_right_by_the_next_copy() {
        let engine = Engine::new(["go ", "go ", "now"].map(text).to_vec());
        let (mut chat, mut window) = (Chat::new(), Window::default());
        let now = Instant::now();
        chat.take(engine.copy(1, true), now);
        chat.hear(&engine.events[1], false, now);
        let late = now + STORED * 2;
        let again = chat.take(engine.copy(1, true), late);
        assert_eq!(again, Some(LATER), "it looks once more");
        chat.hear(&engine.events[2], false, late);
        chat.take(engine.copy(3, true), late + LATER);
        window.see(&mut chat);
        assert_eq!(window.words(), "go go now");
    }

    #[test]
    fn a_quiet_turn_joined_halfway_is_not_read_over_and_over() {
        let engine = Engine::new(turn());
        let now = Instant::now();
        let mut chat = Chat::new();
        chat.take(engine.copy(3, true), now);
        chat.hear(&engine.events[3], false, now);
        assert_eq!(chat.take(engine.copy(4, true), now + LATER), None);

        // Words that cannot be placed are looked for less and less often.
        let mut chat = Chat::new();
        chat.take(engine.copy(1, true), now);
        chat.hear(&text("the "), false, now);
        let twice = || engine.copy(2, true);
        let waits: Vec<_> = (0..8).map(|_| chat.take(twice(), now + LATER)).collect();
        assert!(waits.is_sorted() && waits[0] == Some(SOON), "{waits:?}");
        assert_eq!(waits[7], Some(LONGEST));
    }

    #[test]
    fn a_new_watch_says_what_is_empty_too() {
        let mut chat = Chat::new();
        chat.take(Engine::new(Vec::new()).copy(0, false), Instant::now());
        let news = chat.news(&"1".into());
        let said = |f: fn(&Event) -> bool| news.iter().filter(|e| f(e)).count();
        assert_eq!(
            said(|e| matches!(e, Event::Plan { phases, .. } if phases.is_empty())),
            1
        );
        assert_eq!(
            said(|e| matches!(e, Event::Agents { list, .. } if list.is_empty())),
            1
        );
        assert_eq!(said(|e| matches!(e, Event::Memory { limit: 0, .. })), 1);
        assert_eq!(said(|e| matches!(e, Event::Usage { read: 0, .. })), 1);
        assert_eq!(said(|e| matches!(e, Event::Earlier { more: false, .. })), 1);
        assert!(chat.news(&"1".into()).is_empty(), "once");
    }

    #[test]
    fn what_was_used_before_a_lost_connection_counts_only_for_its_own_turn() {
        let used = json!({"type":"usage","input_tokens":10,"output_tokens":1});
        let now = Instant::now();
        for (same, want) in [(true, 20), (false, 10)] {
            let engine = Engine::new(turn());
            let mut chat = Chat::new();
            chat.take(engine.copy(2, true), now);
            chat.hear(&used, false, now);
            chat.lost_touch();
            chat.hear(&used, false, now);
            let mut copy = engine.copy(5, true);
            if !same {
                let row = |kind: &str, body: &str, at: i64| json!({"role":kind,"kind":"text","body":body,"created_at":at,"run_id":"q"});
                let rows = [row("user", "Go", 1), row("user", "Next", 9)];
                let detail = json!({"detail":{"turn_started_at_ms":9},"messages":rows});
                copy = Snapshot::read(&detail, "", ROWS);
            }
            chat.take(copy, now + LATER);
            assert_eq!(chat.usage.now.unwrap().read, want, "same turn: {same}");
        }
    }

    #[test]
    fn a_turns_usage_adds_up_and_an_unknown_cost_stays_unknown() {
        let mut chat = Chat::new();
        let now = Instant::now();
        let copy = |on_plan| Snapshot {
            on_plan,
            ..Engine::new(Vec::new()).copy(0, false)
        };
        chat.take(copy(Some(true)), now);
        chat.news(&"1".into());
        let used = |input: u64, cost: Option<u64>| {
            json!({"type":"usage","input_tokens":input,
            "cache_read_tokens":100,"output_tokens":5,"cost_micro_usd":cost})
        };
        let news = |chat: &mut Chat| {
            chat.news(&"1".into()).into_iter().find_map(|e| match e {
                Event::Usage {
                    read,
                    written,
                    usd,
                    plan,
                    ..
                } => Some((read, written, usd, plan)),
                _ => None,
            })
        };
        let said = |chat: &mut Chat, event: &Value| {
            chat.hear(event, false, now);
            news(chat)
        };
        said(&mut chat, &text("a"));
        let first = said(&mut chat, &used(10, Some(500_000)));
        assert_eq!(first, Some((110, 5, Some(0.5), true)));
        let second = said(&mut chat, &used(10, None));
        assert_eq!(second, Some((220, 10, None, true)));

        let mut chat = Chat::new();
        chat.take(copy(None), now);
        said(&mut chat, &text("a"));
        let unsure = said(&mut chat, &used(10, Some(500_000)));
        assert_eq!(unsure, Some((110, 5, None, false)), "a bill or not");
        chat.take(copy(Some(false)), now + LATER);
        assert_eq!(news(&mut chat), Some((110, 5, Some(0.5), false)));
    }

    #[test]
    fn a_call_stored_a_moment_after_it_was_heard_is_no_news() {
        let ran = |at: i64, took: u64| Block::Work {
            title: String::new(),
            text: String::new(),
            calls: vec![nova_model::Call {
                target: "ls".into(),
                at_ms: at,
                took_ms: Some(took),
                running: false,
                ..Default::default()
            }],
            done: true,
        };
        let mut shown = vec![ran(10_000, 50)];
        let again = |shown: &mut Vec<Block>, new| change("1".into(), shown, 0, vec![new], false);
        assert_eq!(again(&mut shown, ran(10_004, 47)), None);
        assert_eq!(shown, [ran(10_000, 50)]);
        assert!(again(&mut shown, ran(20_000, 50)).is_some(), "another time");
    }

    #[test]
    fn an_empty_chat_is_told_once() {
        let mut chat = Chat::new();
        assert!(chat.news(&"1".into()).is_empty(), "not read yet");
        let mut none = Engine::new(Vec::new());
        none.prompt = false;
        chat.take(none.copy(0, false), Instant::now());
        assert!(
            matches!(&chat.news(&"1".into())[..], [Event::Chat { at: 0, blocks, .. }] if blocks.is_empty())
        );
        assert!(chat.news(&"1".into()).is_empty());
    }
}
