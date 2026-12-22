//! A turn as blocks. Stored rows and live events go through this one fold, so both read the same.
use crate::call::{tally, title, Call, State};
use nova_model::{Agent, Block, FileDiff, Id, Phase, Pick, Status, Step};
use serde_json::Value;

/// Words with no declared phase that are longer than this are an answer, whatever comes after them.
const NARRATION: usize = 400;

#[derive(Clone, Debug, PartialEq)]
enum Item {
    You(String),
    Thought(String),
    Text {
        raw: String,
        phase: Option<String>,
        closed: bool,
    },
    Call(Call),
    Note(String),
    /// With the engine whose sign-in is lost, when that is what went wrong.
    Problem(String, Option<Id>),
    End {
        took_ms: u64,
        status: Status,
    },
}

#[derive(Clone, Debug, Default)]
pub struct Turn {
    folder: String,
    items: Vec<Item>,
    /// Bytes of streamed text in `items`: where in the turn's words this copy stands.
    pub held: usize,
    began_ms: i64,
    /// Its prompt was stored by a run, so a later message without one belongs inside it.
    own: bool,
    failed: bool,
    finished_ms: Option<i64>,
    ended_ms: Option<i64>,
}

/// Tokens in the model's memory, and how many it can hold.
pub type Memory = (u64, u64);

/// Whether an event shows in a chat. Everything else (usage, sessions, modes) says nothing there.
pub fn shows(event: &Value) -> bool {
    matches!(
        event["type"].as_str(),
        Some("text" | "thinking" | "step" | "error" | "compaction" | "failover" | "paused")
    )
}

impl Turn {
    /// The turn's own name, as far as a copy and the next one of the same turn agree on it.
    pub fn began_ms(&self) -> i64 {
        self.began_ms
    }

    fn new(folder: &str, at_ms: i64) -> Turn {
        Turn {
            folder: folder.into(),
            began_ms: at_ms,
            ..Turn::default()
        }
    }

    pub fn ended(&self) -> bool {
        self.items.iter().any(|i| matches!(i, Item::End { .. }))
    }

    /// The streamed words so far, as the engine sent them.
    pub fn words(&self) -> String {
        (self.items.iter())
            .filter_map(|i| match i {
                Item::Text { raw, .. } => Some(raw.as_str()),
                _ => None,
            })
            .collect()
    }

    pub fn text(&mut self, delta: &str, phase: Option<&str>) {
        self.held += delta.len();
        let phase = phase.filter(|p| *p != "end").map(str::to_owned);
        if let Some(Item::Text {
            raw,
            phase: had,
            closed,
        }) = self.items.last_mut()
        {
            // A piece with no words names the words before it and ends them.
            if delta.is_empty() {
                *had = had.take().or(phase);
                *closed = true;
                return;
            }
            if !*closed && (had.is_none() || phase.is_none() || *had == phase) {
                raw.push_str(delta);
                *had = had.take().or(phase);
                return;
            }
        }
        if !delta.is_empty() {
            self.items.push(Item::Text {
                raw: delta.into(),
                phase,
                closed: false,
            });
        }
    }

    /// Any event but text. Hearing one twice changes nothing.
    pub fn push(&mut self, event: &Value, at_ms: i64) {
        let words = |k: &str| event[k].as_str().unwrap_or_default().to_owned();
        match event["type"].as_str().unwrap_or_default() {
            "thinking" => self.once(Item::Thought(words("text"))),
            "step" => {
                let next = Call::read(event, &self.folder, at_ms);
                let had = self.items.iter_mut().rev().find_map(|i| match i {
                    Item::Call(c) if c.same(&next) => Some(c),
                    _ => None,
                });
                match had {
                    Some(had) => had.update(next, at_ms),
                    None => self.items.push(Item::Call(next)),
                }
            }
            "error" => {
                self.failed = true;
                let signed_out = event["signed_out"].as_str().map(str::to_owned);
                self.once(Item::Problem(words("message"), signed_out));
            }
            "failover" => self.once(Item::Note(words("note"))),
            "paused" => self.once(Item::Note("Waiting for the plan's limit to reset".into())),
            "compaction" if event["running"] == false => {
                self.once(Item::Note("Shortened what it remembers".into()));
            }
            "done" => self.finished_ms = Some(at_ms),
            "exit" => {
                let status = if event["termination"] == "stopped" {
                    Status::Stopped
                } else if self.failed || event["code"] != 0 {
                    Status::Failed
                } else {
                    Status::Done
                };
                self.end(event["duration_ms"].as_u64(), at_ms, status);
            }
            _ => {}
        }
    }

    /// Adds `item` unless it is already there since the last words.
    fn once(&mut self, item: Item) {
        let recent = |i: &&Item| !matches!(i, Item::Text { .. });
        if !self
            .items
            .iter()
            .rev()
            .take_while(recent)
            .any(|i| match (i, &item) {
                (Item::Problem(had, _), Item::Problem(new, _)) => had == new,
                _ => *i == item,
            })
        {
            self.items.push(item);
        }
    }

    fn end(&mut self, took_ms: Option<u64>, at_ms: i64, status: Status) {
        if self.ended() {
            return;
        }
        self.ended_ms = Some(at_ms);
        let since = u64::try_from(at_ms - self.began_ms).unwrap_or(0);
        self.items.push(Item::End {
            took_ms: took_ms.filter(|ms| *ms > 0).unwrap_or(since),
            status,
        });
    }

    /// A turn no longer running ends here even when no exit was stored for it.
    fn settle(&mut self) {
        if let Some(at_ms) = self.finished_ms {
            let status = if self.failed {
                Status::Failed
            } else {
                Status::Done
            };
            self.end(None, at_ms, status);
        }
    }

    /// `live`: it still runs, so its last block is open.
    pub fn blocks(&self, live: bool) -> Vec<Block> {
        let last_work = (self.items.iter())
            .rposition(|i| matches!(i, Item::Call(_) | Item::Thought(_)))
            .unwrap_or(0);
        let over_ms = self.ended_ms.or((!live).then_some(self.began_ms));
        let shut = |out: &mut Vec<Block>, work: &mut Option<Work>, open: bool| {
            if let Some(mut work) = work.take() {
                let diffs = std::mem::take(&mut work.diffs);
                out.push(work.block(open, over_ms));
                out.extend(diffs.into_iter().cloned().map(Block::Diff));
            }
        };
        let mut out = Vec::new();
        let mut work: Option<Work> = None;
        for (i, item) in self.items.iter().enumerate() {
            let block = match item {
                Item::Thought(text) => {
                    match &mut work {
                        Some(w) if w.thought && w.calls.is_empty() => {
                            w.text.push_str("\n\n");
                            w.text.push_str(text);
                        }
                        _ => {
                            shut(&mut out, &mut work, false);
                            work = Some(Work::new(text, true));
                        }
                    }
                    continue;
                }
                Item::Call(call) => {
                    let work = work.get_or_insert_with(Work::default);
                    work.calls.push(call);
                    work.diffs.extend(&call.diff);
                    continue;
                }
                Item::Text { raw, phase, closed } => {
                    let text = raw.trim_start();
                    if text.is_empty() {
                        continue;
                    }
                    let narrates = match phase.as_deref() {
                        Some(phase) => phase == "commentary",
                        None => {
                            i < last_work
                                && text.len() <= NARRATION
                                && !text.trim().contains("\n\n")
                        }
                    };
                    if narrates {
                        shut(&mut out, &mut work, false);
                        work = Some(Work::new(text, false));
                        continue;
                    }
                    Block::Say {
                        text: text.into(),
                        done: *closed || !live || i + 1 < self.items.len(),
                    }
                }
                Item::You(text) => Block::You {
                    text: text.clone(),
                    queued: false,
                },
                Item::Note(text) => Block::Work {
                    title: text.clone(),
                    text: String::new(),
                    calls: Vec::new(),
                    done: true,
                },
                Item::Problem(text, signed_out) => Block::Problem {
                    text: text.clone(),
                    signed_out: signed_out.clone(),
                },
                Item::End { took_ms, status } => Block::Ended {
                    took_ms: *took_ms,
                    status: *status,
                },
            };
            shut(&mut out, &mut work, false);
            out.push(block);
        }
        shut(&mut out, &mut work, live);
        out
    }
}

#[derive(Default)]
struct Work<'a> {
    text: String,
    thought: bool,
    calls: Vec<&'a Call>,
    /// The edits' lines, shown under the block that made them.
    diffs: Vec<&'a FileDiff>,
}

impl Work<'_> {
    fn new(text: &str, thought: bool) -> Self {
        Work {
            text: text.into(),
            thought,
            ..Work::default()
        }
    }

    fn block(self, open: bool, over_ms: Option<i64>) -> Block {
        let line = |c: &Call| match c.state {
            State::Running if open => c.doing(),
            _ => c.said(),
        };
        let title = match self.calls.as_slice() {
            _ if !self.text.trim().is_empty() => title(&self.text),
            [.., last] if open || self.calls.len() == 1 => line(last),
            calls => tally(calls),
        };
        Block::Work {
            title,
            calls: (self.calls.iter()).map(|c| c.shown(over_ms)).collect(),
            text: self.text,
            done: !open,
        }
    }
}

/// A chat as the engine has it stored now.
#[derive(Debug, Default)]
pub struct Snapshot {
    /// Every turn before the current one.
    pub past: Vec<Block>,
    pub turn: Turn,
    pub running: bool,
    pub plan: Option<Vec<Phase>>,
    pub agents: Vec<Agent>,
    pub memory: Option<Memory>,
    pub pick: Option<Pick>,
    /// There are rows before these.
    pub earlier: bool,
    /// Its account is the person's own plan, or billed by the token. `None` when the engine cannot say.
    pub on_plan: Option<bool>,
}

impl Snapshot {
    /// The engine's `detail` reply. `folder` is the session's own, left out of the paths shown.
    /// `rows`: how many it was asked for, at most.
    pub fn read(detail: &Value, folder: &str, rows: u32) -> Snapshot {
        let about = &detail["detail"];
        let old = &detail["imported"];
        let mut snap = Snapshot {
            running: !about["turn_started_at_ms"].is_null()
                || matches!(
                    detail["live_status"].as_str(),
                    Some("queued" | "running" | "waiting")
                ),
            agents: about["subagents"]
                .as_array()
                .map(|rows| agents(rows))
                .unwrap_or_default(),
            memory: memory(&about["context_used"], &about["context_max"]),
            pick: pick(&about["seat"], "agent"),
            earlier: match old.is_null() {
                true => detail["messages"].as_array().map_or(0, Vec::len) >= rows as usize,
                false => old["truncated"] == true,
            },
            on_plan: about["account"].as_str().map(|kind| kind == "cli"),
            ..Snapshot::default()
        };
        snap.turn.folder = folder.into();
        for row in detail["messages"].as_array().into_iter().flatten() {
            snap.row(row, !old.is_null());
        }
        if snap.running && snap.turn.ended() {
            snap.next(0);
        }
        if !snap.running {
            snap.turn.settle();
        }
        snap
    }

    /// The turn that runs may have begun before the first of these rows, so they do not say where its words start.
    pub fn is_cut(&self) -> bool {
        self.earlier && self.running && self.past.is_empty()
    }

    fn next(&mut self, at_ms: i64) {
        self.turn.settle();
        self.past.extend(self.turn.blocks(false));
        self.turn = Turn::new(&self.turn.folder, at_ms);
    }

    /// `old`: of a chat brought in from an agent's own files, whose words are kept as they were written.
    fn row(&mut self, row: &Value, old: bool) {
        let at_ms = row["created_at"].as_i64().unwrap_or(0);
        let body = row["body"].as_str().unwrap_or_default();
        if row["role"] == "user" {
            let own = row["run_id"].is_string();
            // A typed "no" to a question is stored in the middle of the turn it answers.
            let inside = self.turn.own && !own && !self.turn.ended();
            if !inside {
                self.next(at_ms);
                self.turn.own = own;
                self.plan.take_if(|plan| finished(plan));
            }
            self.turn.items.push(Item::You(body.into()));
            return;
        }
        let event = serde_json::from_str::<Value>(body)
            .ok()
            .filter(|e| e["type"].is_string() && !(old && row["kind"] == "text"));
        let Some(mut event) = event else {
            // A row written whole, by an import or by the engine itself.
            match row["kind"].as_str() {
                Some("text") if !body.is_empty() => {
                    self.turn.text(body, None);
                    self.turn.text("", None);
                }
                Some("error") => {
                    let signed_out = row["signed_out"].as_str().map(str::to_owned);
                    self.turn.once(Item::Problem(body.into(), signed_out));
                }
                _ => {}
            }
            return;
        };
        if self.turn.ended() && shows(&event) {
            self.next(at_ms);
        }
        match event["type"].as_str() {
            Some("text") => {
                let delta = event["delta"].as_str().unwrap_or_default();
                self.turn.text(delta, event["phase"].as_str());
                if event["reply_end"] == true {
                    self.turn.text("", None);
                }
            }
            Some("plan") => self.plan = Some(plan(&event)),
            _ => {
                if event["type"] == "error" {
                    event["signed_out"] = row["signed_out"].clone();
                }
                self.turn.push(&event, at_ms);
            }
        }
    }
}

fn finished(plan: &[Phase]) -> bool {
    let mut steps = plan.iter().flat_map(|p| &p.steps);
    steps.all(|(_, step)| *step == Step::Done)
}

/// The engine keeps one flat list, so it is one phase with no name.
pub fn plan(event: &Value) -> Vec<Phase> {
    let steps = event["items"].as_array().into_iter().flatten().map(|i| {
        let step = match i["status"].as_str() {
            Some("done") => Step::Done,
            Some("active") => Step::Now,
            _ => Step::Todo,
        };
        (i["text"].as_str().unwrap_or_default().to_owned(), step)
    });
    vec![Phase {
        name: String::new(),
        steps: steps.collect(),
    }]
}

/// Steps done and steps in all.
pub fn steps(plan: &[Phase]) -> Option<(u32, u32)> {
    let steps = || plan.iter().flat_map(|p| &p.steps);
    let done = steps().filter(|(_, s)| *s == Step::Done).count();
    let all = steps().count();
    (all > 0).then_some((done as u32, all as u32))
}

pub fn memory(used: &Value, limit: &Value) -> Option<Memory> {
    let limit = limit.as_u64().filter(|n| *n > 0)?;
    Some((used.as_u64()?, limit))
}

pub fn pick(seat: &Value, provider: &str) -> Option<Pick> {
    let text = |k: &str| seat[k].as_str().filter(|s| !s.is_empty());
    Some(Pick {
        provider: text(provider)?.into(),
        model: text("model")?.into(),
        effort: text("effort").map(str::to_owned),
    })
}

fn agents(rows: &[Value]) -> Vec<Agent> {
    let read = |a: &Value| Agent {
        id: a["id"].as_str().unwrap_or_default().into(),
        name: a["title"].as_str().unwrap_or_default().into(),
        status: if a["running"] == true {
            Status::Working
        } else if a["failed"] == true {
            Status::Failed
        } else if a["stopped"] == true {
            Status::Stopped
        } else if a["done"] == true {
            Status::Done
        } else {
            Status::Idle
        },
        now: String::new(),
        started_at_ms: a["started_at_ms"].as_i64(),
    };
    rows.iter().map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::Kind;
    use serde_json::json;

    fn row(role: &str, body: Value, at: i64) -> Value {
        let body = body
            .as_str()
            .map_or_else(|| body.to_string(), str::to_owned);
        json!({"role":role,"kind":"text","body":body,"created_at":at,"run_id":"r1"})
    }
    fn said(delta: &str, phase: Option<&str>) -> Value {
        json!({"type":"text","delta":delta,"phase":phase})
    }
    fn step(id: &str, label: &str, target: &str, status: &str) -> Value {
        let kind = if label == "Read" { "read" } else { "term" };
        json!({"type":"step","kind":kind,"label":label,"target":target,"status":status,"id":id})
    }
    fn read(rows: Vec<Value>, running: bool) -> Snapshot {
        let began = running.then_some(1);
        Snapshot::read(
            &json!({"detail":{"turn_started_at_ms":began},"messages":rows}),
            "",
            2000,
        )
    }
    fn work(title: &str, text: &str, calls: &[(&str, i64, u64)], done: bool) -> Block {
        Block::Work {
            title: title.into(),
            text: text.into(),
            calls: calls
                .iter()
                .map(|(target, at, took)| call(target, *at, *took))
                .collect(),
            done,
        }
    }
    fn call(target: &str, at_ms: i64, took_ms: u64) -> nova_model::Call {
        nova_model::Call {
            kind: if target.contains('.') {
                Kind::Read
            } else {
                Kind::Run
            },
            target: target.into(),
            result: String::new(),
            at_ms,
            took_ms: Some(took_ms),
            running: false,
            failed: false,
        }
    }
    fn you(text: &str) -> Block {
        Block::You {
            text: text.into(),
            queued: false,
        }
    }
    fn say(text: &str, done: bool) -> Block {
        Block::Say {
            text: text.into(),
            done,
        }
    }

    #[test]
    fn a_stored_turn_reads_as_work_then_an_answer() {
        let snap = read(
            vec![
                row("user", json!("Fix it"), 1000),
                row(
                    "agent",
                    json!({"type":"thinking","text":"The parser. It drops a line."}),
                    1001,
                ),
                row("agent", said("Let me look.", Some("commentary")), 1002),
                row("agent", step("a", "Ran", "ls", "running"), 1003),
                row("agent", step("b", "Read", "x.rs", "running"), 1004),
                row("agent", step("a", "Ran", "ls", "done"), 1005),
                row("agent", step("b", "Read", "x.rs", "done"), 1006),
                row("agent", said("\n\nFixed ", None), 1007),
                row("agent", said("it.", None), 1008),
                row("agent", json!({"type":"done","summary":""}), 1009),
                row(
                    "agent",
                    json!({"type":"exit","code":0,"duration_ms":48_000}),
                    1010,
                ),
            ],
            false,
        );
        assert!(snap.past.is_empty());
        assert_eq!(
            snap.turn.blocks(false),
            [
                you("Fix it"),
                work("The parser", "The parser. It drops a line.", &[], true),
                work(
                    "Let me look",
                    "Let me look.",
                    &[("ls", 1003, 2), ("x.rs", 1004, 2)],
                    true
                ),
                say("Fixed it.", true),
                Block::Ended {
                    took_ms: 48_000,
                    status: Status::Done
                },
            ]
        );
    }

    #[test]
    fn an_edit_is_a_diff_and_a_failed_one_is_a_call() {
        let edit = |status: &str| {
            json!({"type":"step","kind":"edit","label":"Edited","target":"a.rs","status":status,
                   "id":"e","added":1,"removed":1,"patch":"-x\n+y\n"})
        };
        let ok = read(vec![row("agent", edit("done"), 1)], true).turn;
        let blocks = ok.blocks(true);
        let [Block::Work { title, calls, .. }, Block::Diff(diff)] = &blocks[..] else {
            panic!("{blocks:?}");
        };
        assert_eq!(title, "Edited a.rs");
        assert_eq!(
            (calls[0].kind, calls[0].result.as_str()),
            (Kind::Edit, "+1 -1")
        );
        assert_eq!(diff.lines.len(), 2);
        let rows = vec![
            row("agent", edit("running"), 1),
            row("agent", edit("failed"), 2),
        ];
        let bad = read(rows, true).turn;
        let blocks = bad.blocks(false);
        assert!(matches!(&blocks[..], [Block::Work { title, calls, .. }]
            if title == "Edited a.rs, failed" && calls[0].failed && calls[0].took_ms == Some(1)));
    }

    #[test]
    fn words_brought_in_that_look_like_an_event_stay_words() {
        let typed = r#"{"type":"step","target":"sample"}"#;
        let rows = [row("user", json!("Go"), 1), row("agent", json!(typed), 2)];
        let detail = |imported: Value| json!({"detail":{},"imported":imported,"messages":rows});
        let old = Snapshot::read(&detail(json!({"provider":"claude"})), "", 2000);
        assert_eq!(old.turn.blocks(false)[1], say(typed, true));
        let own = Snapshot::read(&detail(Value::Null), "", 2000);
        assert!(matches!(own.turn.blocks(false)[1], Block::Work { .. }));
    }

    #[test]
    fn a_chat_says_when_more_of_it_lies_before() {
        let rows = |n: i64| -> Vec<Value> { (0..n).map(|i| row("user", json!("Go"), i)).collect() };
        let look = |rows: Vec<Value>, began: Option<i64>, imported: Value| {
            let detail = json!({"turn_started_at_ms":began});
            let all = json!({"detail":detail,"imported":imported,"messages":rows});
            Snapshot::read(&all, "", 3)
        };
        assert!(!look(rows(2), None, Value::Null).earlier);
        assert!(look(rows(3), None, Value::Null).earlier);
        let whole = json!({"provider":"claude"});
        assert!(!look(rows(3), None, whole).earlier);
        let part = json!({"provider":"claude","truncated":true});
        assert!(look(rows(3), None, part).earlier);

        // The start of the turn that runs has to be here, or its words cannot be counted.
        let steps = |n: usize| vec![row("agent", step("a", "Ran", "ls", "done"), 1); n];
        assert!(look(steps(3), Some(1), Value::Null).is_cut());
        let after = [rows(1), steps(2)].concat();
        assert!(!look(after, None, Value::Null).is_cut());
    }

    #[test]
    fn what_came_of_a_call_is_stored_with_it_in_every_turn() {
        let turn = |at: i64| {
            let mut test = step("a", "Ran", "npm test", "done");
            test["result"] = json!("48 passed");
            let mut read = step("b", "Read", "a.rs", "done");
            read["result"] = json!("96 lines");
            [
                row("user", json!("Go"), at),
                row("agent", test, at + 1),
                row("agent", read, at + 2),
                row("agent", json!({"type":"exit","code":0}), at + 3),
            ]
        };
        let snap = read([turn(1), turn(10)].concat(), false);
        let results = |blocks: &[Block]| -> Vec<String> {
            let calls = blocks.iter().filter_map(|b| match b {
                Block::Work { calls, .. } => Some(calls.iter().map(|c| c.result.clone())),
                _ => None,
            });
            calls.flatten().collect()
        };
        assert_eq!(results(&snap.past), ["48 passed", "96 lines"]);
        assert_eq!(results(&snap.turn.blocks(false)), ["48 passed", "96 lines"]);
    }

    #[test]
    fn undeclared_words_before_more_work_fold_and_a_long_answer_does_not() {
        let long = "A finding.\n\n- one\n- two";
        for (words, folds) in [("Now the tests.", true), (long, false)] {
            let rows = vec![
                row("agent", said(words, None), 1),
                row("agent", step("a", "Ran", "ls", "done"), 2),
            ];
            let blocks = read(rows, true).turn.blocks(true);
            assert_eq!(matches!(blocks[0], Block::Work { .. }), folds, "{words}");
        }
    }

    #[test]
    fn a_stopped_a_failed_and_an_older_turn_say_how_they_ended() {
        let end = |exit: Value| {
            let rows = vec![
                row("user", json!("Go"), 1000),
                row("agent", json!({"type":"done"}), 3000),
                row("agent", exit, 3000),
            ];
            read(rows, false).turn.blocks(false).pop()
        };
        let ended = |took_ms, status| Some(Block::Ended { took_ms, status });
        assert_eq!(
            end(json!({"type":"exit","code":null,"duration_ms":5,"termination":"stopped"})),
            ended(5, Status::Stopped)
        );
        assert_eq!(
            end(json!({"type":"exit","code":1,"duration_ms":0})),
            ended(2000, Status::Failed)
        );
        assert_eq!(end(json!({"type":"who"})), ended(2000, Status::Done));
    }

    #[test]
    fn a_typed_no_stays_inside_its_turn() {
        let mut no = row("user", json!("Not that"), 3);
        no["run_id"] = Value::Null;
        let rows = vec![
            row("user", json!("Go"), 1),
            row("agent", said("One.", None), 2),
            no,
            row("agent", said("Two.", None), 4),
        ];
        let snap = read(rows, true);
        assert!(snap.past.is_empty());
        assert_eq!(snap.turn.words(), "One.Two.");
        assert_eq!(snap.turn.blocks(true).len(), 4);
    }

    #[test]
    fn a_finished_plan_goes_with_the_next_prompt() {
        let plan = |status: &str| json!({"type":"plan","items":[{"text":"Read","status":"done"},{"text":"Fix","status":status}]});
        let after = |status: &str| {
            let rows = vec![row("agent", plan(status), 1), row("user", json!("Next"), 2)];
            read(rows, true).plan
        };
        assert_eq!(after("done"), None);
        let open = after("active").unwrap();
        assert_eq!(open[0].steps[1], ("Fix".into(), Step::Now));
    }
}
