//! Most of what a program says while it works are words that go on: one more piece of the stretch that came just now. The first
//! piece goes the whole way, through the driver and the loop of the session. That one says where the next ones belong, and then the
//! reader puts them there itself. Whatever is not plainly one more piece of the same stretch goes the whole way again, and so
//! does what comes after anybody else did something: only a stretch that nothing came between is known to be the same.

use crate::words::Halves;
use nova_model::marks;
use serde::{Deserialize, de::IgnoredAny};
use std::{
    borrow::Cow,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
};
use tokio::time::Instant;

/// A longer line is no piece of words, and is taken apart only once.
const LINE: usize = 16 << 10;

/// Takes words that go on. No: they have to go the whole way.
type Takes = Box<dyn FnMut(&str) -> bool + Send>;

/// Where one more piece of words belongs, by the names that its program uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stretch<'a>([Cow<'a, str>; 4], u64);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Piece<'a> {
    of: Stretch<'a>,
    more: Cow<'a, str>,
}

impl<'a> Piece<'a> {
    fn new(of: [Cow<'a, str>; 4], at: u64, more: Cow<'a, str>) -> Self {
        Self { of: Stretch(of, at), more }
    }
}

impl Stretch<'_> {
    fn kept(self) -> Stretch<'static> {
        Stretch(self.0.map(|it| Cow::Owned(it.into_owned())), self.1)
    }
}

/// What can be known of a line before it is taken apart whole.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Found<'a> {
    Words(Piece<'a>),
    /// A few more letters of what a tool is given, as of a file that it writes.
    Given,
}

/// How the driver of a program finds that in a line of it.
pub(crate) type Reads = for<'a> fn(&'a [u8]) -> Option<Found<'a>>;

#[derive(Default)]
struct State {
    /// So many lines went the whole way, and so many of them when something else happened last.
    went: u64,
    closed: u64,
    /// So many of them had the driver heard when it waited for nothing any more in what a tool is given.
    knows: Option<u64>,
    last: Option<Stretch<'static>>,
    takes: Option<Takes>,
    heard: Option<Instant>,
}

#[derive(Default)]
struct Inner {
    wanted: AtomicBool,
    over: AtomicBool,
    state: Mutex<State>,
}

/// The short way of the words of one session. Whoever has the session has this too, and when it is dropped nothing goes that
/// way any more.
#[derive(Default)]
pub struct Straight(Arc<Inner>);

/// The end of it at the program, and how one finds words in what that says.
#[derive(Clone)]
pub(crate) struct Source(Arc<Inner>, Reads);

impl Straight {
    pub(crate) fn source(&self, reads: Reads) -> Source {
        Source(self.0.clone(), reads)
    }

    /// From now on a stretch of words is told with `Event::Straight`.
    pub fn wants(&self) {
        self.0.wanted.store(true, SeqCst);
    }

    /// What goes on where `Event::Straight(line)` stood is given to `takes` at once. Not when anything came in between.
    pub fn opens(&self, line: u64, takes: impl FnMut(&str) -> bool + Send + 'static) {
        let mut state = self.0.state();
        if state.went == line && state.closed < line {
            state.takes = Some(Box::new(takes));
        }
    }

    /// Something else happens now, so what comes goes the whole way first.
    pub fn closes(&self) {
        self.0.closes();
    }

    /// When the last words went this way.
    pub fn heard(&self) -> Option<Instant> {
        self.0.state().heard
    }

    /// So many lines were taken apart whole and given to the driver.
    pub fn went(&self) -> u64 {
        self.0.state().went
    }
}

impl Drop for Straight {
    fn drop(&mut self) {
        // Without the lock: whoever drops it may hold what `takes` waits for.
        self.0.over.store(true, SeqCst);
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn closes(&self) {
        let mut state = self.state();
        state.closed = state.went;
        state.takes = None;
    }
}

impl Source {
    pub fn closes(&self) {
        self.0.closes();
    }

    pub fn is_wanted(&self) -> bool {
        self.0.wanted.load(SeqCst)
    }

    /// The driver has heard this line, and knows all that it wants to know of what its program gives to a tool now.
    pub fn knows(&self, line: u64) {
        self.0.state().knows = Some(line);
    }

    /// These words are where they belong, or the line says nothing to anybody. Else it has to go the whole way.
    pub fn goes(&self, line: &[u8]) -> bool {
        let found = Some(line).filter(|it| it.len() <= LINE).and_then(self.1);
        // What is not to be seen, and half of it, only the driver knows.
        let plain = |more: &str| !more.is_empty() && !more.contains(marks::BEGINS) && !Halves::may_be_in(more);
        let over = self.0.over.load(SeqCst);
        let mut state = self.0.state();
        let piece = match found {
            // Only when the driver has heard all that came before: the line on its way to it may begin another one.
            Some(Found::Given) if state.knows == Some(state.went) && !over => return true,
            Some(Found::Words(piece)) => Some(piece).filter(|it| self.is_wanted() && plain(&it.more)),
            _ => None,
        };
        if let Some(piece) = &piece
            && state.last.as_ref() == Some(&piece.of)
            && !over
            && state.takes.as_mut().is_some_and(|takes| takes(&piece.more))
        {
            state.heard = Some(Instant::now());
            return true;
        }
        state.takes = None;
        state.went += 1;
        state.last = piece.map(|it| it.of.kept());
        false
    }

    /// The last line that had to go the whole way was none.
    pub fn was_none(&self) {
        self.0.state().went -= 1;
    }
}

/// Of a line that has all of this. What else stands in it changes nothing for the driver.
fn line<'a, T: Deserialize<'a>>(line: &'a [u8]) -> Option<T> {
    serde_json::from_slice(line).ok()
}

pub(crate) fn claude(all: &[u8]) -> Option<Found<'_>> {
    #[derive(Deserialize)]
    struct Line<'a> {
        #[serde(borrow, rename = "type")]
        kind: Cow<'a, str>,
        /// A helper says it.
        parent_tool_use_id: Option<IgnoredAny>,
        /// It names what it answers.
        user_message_uuids: Option<IgnoredAny>,
        #[serde(borrow)]
        event: Event<'a>,
    }
    #[derive(Deserialize)]
    struct Event<'a> {
        #[serde(borrow, rename = "type")]
        kind: Cow<'a, str>,
        index: u64,
        #[serde(borrow)]
        delta: Delta<'a>,
    }
    #[derive(Deserialize)]
    struct Delta<'a> {
        #[serde(borrow, rename = "type")]
        kind: Cow<'a, str>,
        #[serde(borrow)]
        text: Option<Cow<'a, str>>,
        #[serde(borrow)]
        thinking: Option<Cow<'a, str>>,
    }
    let Line { kind, parent_tool_use_id: None, user_message_uuids: None, event } = line(all)? else { return None };
    if kind != "stream_event" || event.kind != "content_block_delta" {
        return None;
    }
    let more = match (&*event.delta.kind, event.delta.text, event.delta.thinking) {
        ("text_delta", Some(more), None) | ("thinking_delta", None, Some(more)) => more,
        ("input_json_delta", None, None) => return Some(Found::Given),
        _ => return None,
    };
    Some(Found::Words(Piece::new([event.delta.kind, "".into(), "".into(), "".into()], event.index, more)))
}

pub(crate) fn codex(all: &[u8]) -> Option<Found<'_>> {
    #[derive(Deserialize)]
    struct Line<'a> {
        #[serde(borrow)]
        method: Cow<'a, str>,
        id: Option<IgnoredAny>,
        #[serde(borrow)]
        params: Params<'a>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Params<'a> {
        #[serde(borrow)]
        thread_id: Cow<'a, str>,
        #[serde(borrow, default)]
        turn_id: Cow<'a, str>,
        #[serde(borrow)]
        item_id: Cow<'a, str>,
        #[serde(borrow)]
        delta: Cow<'a, str>,
    }
    let Line { method, id: None, params: it } = line(all)? else { return None };
    let is = ["item/agentMessage/delta", "item/reasoning/summaryTextDelta"].contains(&&*method);
    is.then(|| Found::Words(Piece::new([method, it.thread_id, it.turn_id, it.item_id], 0, it.delta)))
}

pub(crate) fn acp(all: &[u8]) -> Option<Found<'_>> {
    #[derive(Deserialize)]
    struct Line<'a> {
        #[serde(borrow)]
        method: Cow<'a, str>,
        id: Option<IgnoredAny>,
        #[serde(borrow)]
        params: Params<'a>,
    }
    #[derive(Deserialize)]
    struct Params<'a> {
        #[serde(borrow, rename = "sessionId")]
        session: Cow<'a, str>,
        #[serde(borrow, rename = "_meta")]
        meta: Option<Meta<'a>>,
        #[serde(borrow)]
        update: Update<'a>,
    }
    #[derive(Deserialize)]
    struct Meta<'a> {
        #[serde(borrow, rename = "promptId")]
        prompt: Option<Cow<'a, str>>,
    }
    #[derive(Deserialize)]
    struct Update<'a> {
        #[serde(borrow, rename = "sessionUpdate")]
        kind: Cow<'a, str>,
        /// Which helper says it.
        #[serde(rename = "_meta")]
        meta: Option<IgnoredAny>,
        /// Another message begins a stretch of its own.
        #[serde(borrow, rename = "messageId")]
        message: Option<Cow<'a, str>>,
        #[serde(borrow)]
        content: Content<'a>,
    }
    #[derive(Deserialize)]
    struct Content<'a> {
        #[serde(borrow)]
        text: Cow<'a, str>,
    }
    let Line { method, id: None, params } = line(all)? else { return None };
    let Update { kind, meta: None, message, content } = params.update else { return None };
    let is = method == "session/update" && ["agent_message_chunk", "agent_thought_chunk"].contains(&&*kind);
    let prompt = params.meta.and_then(|it| it.prompt).unwrap_or_default();
    is.then(|| Found::Words(Piece::new([kind, params.session, prompt, message.unwrap_or_default()], 0, content.text)))
}

pub(crate) fn omp(all: &[u8]) -> Option<Found<'_>> {
    #[derive(Deserialize)]
    struct Line<'a> {
        #[serde(borrow, rename = "type")]
        kind: Cow<'a, str>,
        #[serde(borrow, rename = "messageId")]
        message: Cow<'a, str>,
        #[serde(borrow, rename = "assistantMessageEvent")]
        event: Event<'a>,
    }
    #[derive(Deserialize)]
    struct Event<'a> {
        #[serde(borrow, rename = "type")]
        kind: Cow<'a, str>,
        #[serde(rename = "contentIndex")]
        index: u64,
        #[serde(borrow)]
        delta: Cow<'a, str>,
    }
    let Line { kind, message, event } = line(all)?;
    match &*event.kind {
        _ if kind != "message_update" => None,
        "text_delta" | "thinking_delta" => {
            Some(Found::Words(Piece::new([event.kind, message, "".into(), "".into()], event.index, event.delta)))
        }
        "toolcall_delta" => Some(Found::Given),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::sync::atomic::AtomicUsize;

    fn words(it: Found<'_>) -> Option<Piece<'_>> {
        if let Found::Words(piece) = it { Some(piece) } else { None }
    }

    /// What real programs said once: every piece of words in it is found, with all its letters, and nothing else is taken for
    /// one.
    #[test]
    fn a_piece_of_words_is_found_in_what_each_program_says() {
        type Finds = fn(&Value) -> Option<&str>;
        let claude: Finds = |it| {
            let delta = &it["event"]["delta"];
            let is = it["event"]["type"] == "content_block_delta" && it["parent_tool_use_id"].is_null();
            [&delta["text"], &delta["thinking"]].into_iter().find_map(Value::as_str).filter(|_| is)
        };
        let codex: Finds = |it| {
            let is =
                ["item/agentMessage/delta", "item/reasoning/summaryTextDelta"].iter().any(|is| it["method"] == *is);
            it["params"]["delta"].as_str().filter(|_| is)
        };
        let acp: Finds = |it| {
            let update = &it["params"]["update"];
            let is = ["agent_message_chunk", "agent_thought_chunk"].iter().any(|is| update["sessionUpdate"] == *is);
            update["content"]["text"].as_str().filter(|_| is && update["_meta"].is_null())
        };
        let omp: Finds = |it| {
            let event = &it["assistantMessageEvent"];
            let is = ["text_delta", "thinking_delta"].iter().any(|is| event["type"] == *is);
            event["delta"].as_str().filter(|_| is)
        };
        let all: [(&str, Reads, Finds); 11] = [
            (include_str!("../tests/seen/claude.jsonl"), super::claude, claude),
            (include_str!("../tests/seen/claude-helpers.jsonl"), super::claude, claude),
            (include_str!("../tests/seen/codex.jsonl"), super::codex, codex),
            (include_str!("../tests/seen/codex-again.jsonl"), super::codex, codex),
            (include_str!("../tests/seen/codex-helpers.jsonl"), super::codex, codex),
            (include_str!("../tests/seen/grok.jsonl"), super::acp, acp),
            (include_str!("../tests/seen/grok-behind.jsonl"), super::acp, acp),
            (include_str!("../tests/seen/devin-helper.jsonl"), super::acp, acp),
            (include_str!("../tests/seen/opencode.jsonl"), super::acp, acp),
            (include_str!("../tests/seen/copilot.jsonl"), super::acp, acp),
            (include_str!("../tests/seen/omp.jsonl"), super::omp, omp),
        ];
        let mut found = std::collections::HashMap::<usize, usize>::new();
        for (at, (said, reads, finds)) in all.iter().enumerate() {
            for line in said.lines() {
                let Ok(whole) = serde_json::from_str::<Value>(line) else { continue };
                let piece = reads(line.as_bytes()).and_then(words).map(|it| it.more.into_owned());
                assert_eq!(piece.as_deref(), finds(&whole), "{at}: {line}");
                *found.entry(at).or_default() += usize::from(piece.is_some());
            }
        }
        for at in [0, 2, 5, 8, 10] {
            assert!(found[&at] > 0, "{at} has no words, so this test says nothing of it");
        }
    }

    #[test]
    fn what_says_more_than_words_goes_the_whole_way() {
        let of = |reads: Reads, line: Value| reads(line.to_string().as_bytes()).and_then(words).is_some();
        let delta = json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "a"}});
        assert!(of(claude, json!({"type": "stream_event", "event": delta, "parent_tool_use_id": null, "uuid": "1"})));
        assert!(!of(claude, json!({"type": "stream_event", "event": delta, "parent_tool_use_id": "helper"})));
        assert!(!of(claude, json!({"type": "stream_event", "event": delta, "user_message_uuids": ["1"]})));
        assert!(!of(claude, json!({"type": "assistant", "event": delta})));

        let params = json!({"threadId": "t", "turnId": "u", "itemId": "i", "delta": "a"});
        assert!(of(codex, json!({"method": "item/agentMessage/delta", "params": params})));
        assert!(!of(codex, json!({"method": "item/commandExecution/outputDelta", "params": params})));
        assert!(!of(codex, json!({"method": "item/agentMessage/delta", "id": 3, "params": params})));

        let chunk = |update: Value| json!({"method": "session/update", "params": {"sessionId": "s", "update": update}});
        let words = json!({"type": "text", "text": "a"});
        assert!(of(acp, chunk(json!({"sessionUpdate": "agent_message_chunk", "content": words}))));
        assert!(!of(acp, chunk(json!({"sessionUpdate": "user_message_chunk", "content": words}))));
        assert!(!of(acp, chunk(json!({"sessionUpdate": "agent_message_chunk", "content": words, "_meta": {"a": 1}}))));
        assert!(!of(acp, chunk(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "image"}}))));
    }

    #[test]
    fn the_words_of_another_message_begin_anew() {
        let of = |id: Option<&str>| {
            let mut update = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "a"}});
            if let Some(id) = id {
                update["messageId"] = id.into();
            }
            let line = json!({"method": "session/update", "params": {"sessionId": "s", "update": update}}).to_string();
            acp(line.as_bytes()).and_then(words).unwrap().of.kept()
        };
        assert!(of(Some("one")) == of(Some("one")));
        assert!(of(Some("one")) != of(Some("two")));
        assert!(of(None) == of(None));
    }

    fn says(index: u64, text: &str) -> Vec<u8> {
        let event =
            json!({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": text}});
        json!({"type": "stream_event", "event": event}).to_string().into_bytes()
    }

    /// The first piece says where the next ones belong. Whatever came in between, on either side, ends that.
    #[test]
    fn only_the_same_words_right_behind_go_the_short_way() {
        let straight = Straight::default();
        let source = straight.source(claude);
        let took = Arc::new(Mutex::new(String::new()));
        let line = |straight: &Straight| straight.0.state().went;
        let opens = |line: u64| {
            let took = took.clone();
            straight.opens(line, move |more| {
                took.lock().unwrap().push_str(more);
                true
            });
        };
        assert!(!source.goes(&says(0, "a")), "nobody wants it");
        straight.wants();
        assert!(!source.goes(&says(0, "b")), "nobody said where it belongs");
        opens(2);
        assert!(source.goes(&says(0, "c")) && source.goes(&says(0, "d")));
        // Another stretch, and then the first once more.
        assert!(!source.goes(&says(1, "e")) && !source.goes(&says(0, "f")));
        // It answers a line that is no longer the last.
        opens(3);
        assert!(!source.goes(&says(0, "g")));
        opens(5);
        assert!(source.goes(&says(0, "h")));
        // Only the driver knows what is not to be seen, and what is one half of a letter.
        for odd in ["", "x\u{e200}", "x\u{f3a00}"] {
            opens(line(&straight));
            assert!(!source.goes(&says(0, odd)), "{odd:?}");
            assert!(!source.goes(&says(0, "?")), "after {odd:?} the way is shut");
        }
        // The session did something else, and only a line after that opens it again.
        opens(line(&straight));
        assert!(source.goes(&says(0, "i")));
        straight.closes();
        opens(line(&straight));
        assert!(!source.goes(&says(0, "j")));
        opens(line(&straight));
        assert!(source.goes(&says(0, "k")));
        assert!(straight.heard().is_some());
        assert_eq!(*took.lock().unwrap(), "cdhik");
        drop(straight);
        assert!(!source.goes(&says(0, "l")), "nobody has the session any more");
    }

    #[test]
    fn who_refuses_a_piece_gets_it_the_whole_way_and_no_other() {
        let straight = Straight::default();
        let source = straight.source(claude);
        straight.wants();
        let asked = Arc::new(AtomicUsize::new(0));
        assert!(!source.goes(&says(0, "a")));
        let asks = asked.clone();
        straight.opens(1, move |_| asks.fetch_add(1, SeqCst) == 0);
        assert!(source.goes(&says(0, "b")));
        assert!(!source.goes(&says(0, "c")) && !source.goes(&says(0, "d")));
        assert_eq!(asked.load(SeqCst), 2);
        // A line that was none does not count.
        assert!(!source.goes(b"no line"));
        source.was_none();
        assert_eq!(straight.0.state().went, 3);
    }
}
