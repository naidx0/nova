//! A turn as blocks. Stored rows and live events go through this one fold, so both read the same.
use crate::call::{count, tally, title, Call, State};
use nova_model::{Agent, Block, Phase, Pick, Status, Step};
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
    Problem(String),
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
}

/// Whether an event shows in a chat. Everything else (usage, sessions, modes) says nothing there.
pub fn shows(event: &Value) -> bool {
    matches!(
        event["type"].as_str(),
        Some("text" | "thinking" | "step" | "error" | "compaction" | "failover" | "paused")
    )
}

impl Turn {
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
                let next = Call::read(event, &self.folder);
                let had = self.items.iter_mut().rev().find_map(|i| match i {
                    Item::Call(c) if c.same(&next) => Some(c),
                    _ => None,
                });
                match had {
                    Some(had) if next.state == State::Running && had.state != State::Running => {}
                    Some(had) => {
                        let diff = had.diff.take().filter(|_| next.state != State::Failed);
                        *had = next;
                        had.diff = had.diff.take().or(diff);
                    }
                    None => self.items.push(Item::Call(next)),
                }
            }
            "error" => {
                self.failed = true;
                self.once(Item::Problem(words("message")));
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
            .any(|i| *i == item)
        {
            self.items.push(item);
        }
    }

    fn end(&mut self, took_ms: Option<u64>, at_ms: i64, status: Status) {
        if self.ended() {
            return;
        }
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
                            out.extend(work.take().map(|w| w.block(false)));
                            work = Some(Work::new(text, true));
                        }
                    }
                    continue;
                }
                Item::Call(call) => {
                    let Some(diff) = &call.diff else {
                        work.get_or_insert_with(Work::default).calls.push(call);
                        continue;
                    };
                    Block::Diff(diff.clone())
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
                        out.extend(work.take().map(|w| w.block(false)));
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
                Item::Problem(text) => Block::Problem { text: text.clone() },
                Item::End { took_ms, status } => Block::Ended {
                    took_ms: *took_ms,
                    status: *status,
                },
            };
            out.extend(work.take().map(|w| w.block(false)));
            out.push(block);
        }
        out.extend(work.map(|w| w.block(live)));
        out
    }
}

#[derive(Default)]
struct Work<'a> {
    text: String,
    thought: bool,
    calls: Vec<&'a Call>,
}

impl Work<'_> {
    fn new(text: &str, thought: bool) -> Self {
        Work {
            text: text.into(),
            thought,
            calls: Vec::new(),
        }
    }

    fn block(self, open: bool) -> Block {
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
            calls: self.calls.iter().map(|c| line(c)).collect(),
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
    pub memory: Option<f32>,
    pub pick: Option<Pick>,
}

impl Snapshot {
    /// The engine's `detail` reply. `folder` is the session's own, left out of the paths shown.
    pub fn read(detail: &Value, folder: &str) -> Snapshot {
        let about = &detail["detail"];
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
            ..Snapshot::default()
        };
        snap.turn.folder = folder.into();
        for row in detail["messages"].as_array().into_iter().flatten() {
            snap.row(row);
        }
        if snap.running && snap.turn.ended() {
            snap.next(0);
        }
        if !snap.running {
            snap.turn.settle();
        }
        snap
    }

    fn next(&mut self, at_ms: i64) {
        self.turn.settle();
        self.past.extend(self.turn.blocks(false));
        self.turn = Turn::new(&self.turn.folder, at_ms);
    }

    fn row(&mut self, row: &Value) {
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
            .filter(|e| e["type"].is_string());
        let Some(event) = event else {
            // A row written whole, by an import or by the engine itself.
            match row["kind"].as_str() {
                Some("text") if !body.is_empty() => {
                    self.turn.text(body, None);
                    self.turn.text("", None);
                }
                Some("error") => self.turn.once(Item::Problem(body.into())),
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
            _ => self.turn.push(&event, at_ms),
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

pub fn memory(used: &Value, most: &Value) -> Option<f32> {
    let most = count(most);
    (most > 0).then(|| (count(used) as f32 / most as f32).min(1.0))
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
        )
    }
    fn work(title: &str, text: &str, calls: &[&str], done: bool) -> Block {
        Block::Work {
            title: title.into(),
            text: text.into(),
            calls: calls.iter().map(|c| c.to_string()).collect(),
            done,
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
                    &["Ran ls", "Read x.rs"],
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
        assert!(matches!(&ok.blocks(true)[..], [Block::Diff(d)] if d.lines.len() == 2));
        let rows = vec![
            row("agent", edit("running"), 1),
            row("agent", edit("failed"), 2),
        ];
        let bad = read(rows, true).turn;
        assert_eq!(
            bad.blocks(false),
            [work(
                "Edited a.rs, failed",
                "",
                &["Edited a.rs, failed"],
                true
            )]
        );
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
