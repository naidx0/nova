//! MEASURING ONLY. A made-up account in the phone's own desk, and one pass of the loop in `worker.rs`, without a network.
use super::tab;
use nova_desk::{Desk, View};
use nova_model::*;
use serde_json::{Value, json};
use uuid::Uuid;

const T: Ms = 1_790_000_000_000;

fn id(n: u128) -> Uuid {
    Uuid::from_u128((T as u128) << 80 | 7 << 76 | 2 << 62 | n.wrapping_mul(0x9e37_79b9_7f4a_7c15) & ((1 << 62) - 1))
}
pub fn session(at: usize) -> ThingId {
    ThingId(id(1_000_000 + at as u128))
}

/// Nine of ten are settled, three work, as in `nova-desk/examples/many.rs`.
fn thing(at: usize, rev: Rev, step: u64) -> Row {
    let kind = Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: Some("opus".into()), effort: None }) };
    let space = WorkspaceId(id(2_000_000 + at as u128 % 50));
    let it = Thing::new(session(at), space, kind, format!("Make the upload page work on phone {at}"), T - at as i64 * 60_000);
    Row::Thing(Thing {
        rev,
        line: format!("Changed the upload page, step {step}"),
        mark: if at < 3 { Mark::Working { work: Work::Write } } else { Mark::Seen },
        settled: at >= 3 && at % 10 != 0,
        touched: T - at as i64 * 60_000 + step as i64 * 1_000,
        ..it
    })
}

const WORDS: &str = "The upload stops because the page **reloads** while the file is on its way, see `src/pay.ts:41`. ";

fn item(n: u64, rev: Rev, body: Body) -> Item {
    let run = Some(RunId(id(4_000_000 + ((n - 1) / 4) as u128)));
    Item { id: ItemId(id(3_000_000 + n as u128)), thing: session(0), n, rev, at: T, run, stands: None, body }
}

fn turn(n: u64) -> Item {
    let body = match n % 4 {
        1 => Body::Said(Said { by: Who::Me, text: WORDS.repeat(2), files: vec![], pick: None, sent: Sent::Taken, answers: vec![], left_out: false }),
        2 => Body::Call(Call { tool: Tool::Read, target: format!("src/part-{n}.tsx"), result: "12 lines".into(), state: CallState::Done, took: Some(120), ..Call::default() }),
        3 => Body::Words { text: format!("{}\n\n- one\n- two\n\n{}", WORDS.repeat(4), WORDS.repeat(3)), done: true },
        _ => Body::Ended(Ended { why: Why::Done, took: 60_000, ..Ended::default() }),
    };
    item(n, n, body)
}

pub struct Cost {
    pub desk: Desk,
    inbox: tab::Inbox,
    shown: Value,
    page: Vec<u8>,
    ack: u32,
    rev: Rev,
    last: u64,
    pub len: u64,
}

impl Cost {
    /// `talk`: items of the open session. `answer`: bytes that its streaming answer has already.
    pub fn new(sessions: usize, talk: u64, answer: usize) -> Self {
        let mut desk = Desk::open([], T, [7; 16]);
        let host = Host { id: HostId(id(1)), name: "PC".into(), system: "macos".into(), laptop: false, made: None, version: "1".into() };
        desk.called("Phone");
        desk.link("web");
        desk.hear("web", Down::Welcome { protocol: PROTOCOL, host, start: StartId(id(2)), nova: ThingId(id(3)) });
        desk.take();
        let spaces = (0..50).map(|at| {
            let (name, folder) = (format!("Project {at}"), Some(format!("/work/project-{at}")));
            Row::Workspace(Workspace { id: WorkspaceId(id(2_000_000 + at)), rev: 1, name, folder, closed: false, made: T, skills_off: vec![] })
        });
        let nova = Thing::new(ThingId(id(3)), WorkspaceId(id(2_000_000)), Kind::Thread { pick: None }, "Nova".into(), T);
        let rows = spaces.chain([Row::Thing(Thing { rev: 1, ..nova })]).chain((0..sessions).map(|at| thing(at, 1, 0))).collect();
        desk.hear("web", Down::Rows { rev: 1, rows, anew: true });
        desk.take();
        // No hole, or the desk shows only what is after it.
        let last = talk / 4 * 4 + 1;
        let mut it = Self { desk, inbox: Default::default(), shown: Value::Null, page: vec![], ack: 0, rev: last, last, len: 0 };
        // The fence: the list is whole.
        for n in 1..40 {
            it.desk.hear("web", Down::Got { id: n, got: Err(no()) });
        }
        it.desk.go(View::Thing(session(0)));
        it.desk.focus(true);
        it.desk.take();
        let mut items: Vec<_> = (1..=talk / 4 * 4).map(turn).collect();
        let text = paragraphs(answer);
        it.len = text.len() as u64;
        items.push(item(last, last, Body::Words { text, done: false }));
        it.desk.hear("web", Down::Items { thing: session(0), rev: last, items, older: Some(false), anew: true });
        it
    }
    /// Some more words of the answer.
    pub fn grow(&mut self, text: &str) {
        self.desk.time(T + self.len as i64);
        self.desk.hear("web", Down::Grow { thing: session(0), item: ItemId(id(3_000_000 + self.last as u128)), at: self.len, text: text.into() });
        self.len += text.len() as u64;
    }
    /// One session is told anew, as at each step of an agent that works.
    pub fn step(&mut self) {
        self.rev += 1;
        self.desk.time(T + self.rev as i64 * 250);
        self.desk.hear("web", Down::Rows { rev: self.rev, rows: vec![thing(1 + self.rev as usize % 2, self.rev, self.rev)], anew: false });
    }
    pub fn bye(&mut self) {
        self.desk.hear("web", Down::Bye { words: nova_link::AWAY.into() });
    }
    /// The line is back: the computer greets, says the one session that changed, and answers that this was all.
    pub fn back(&mut self, step: usize) {
        match step {
            0 => self.bye(),
            1 => {
                let host = Host { id: HostId(id(1)), name: "PC".into(), system: "macos".into(), laptop: false, made: None, version: "1".into() };
                self.desk.hear("web", Down::Welcome { protocol: PROTOCOL, host, start: StartId(id(2)), nova: ThingId(id(3)) });
            }
            2 => self.step(),
            _ => (1..400).for_each(|n| self.desk.hear("web", Down::Got { id: n, got: Err(no()) })),
        }
    }
    pub fn takes(&mut self) -> usize {
        tab::takes(&mut self.desk).iter().map(|it| if let nova_desk::Out::Keep { bytes: Some(it), .. } = it { it.len() } else { 0 }).sum()
    }
    /// The names of what the desk says is another one now.
    pub fn told(&mut self) -> Vec<String> {
        tab::takes(&mut self.desk).iter().map(|it| match it {
            nova_desk::Out::Show(it) => format!("{it:?}").split(['(', '{']).next().unwrap_or("").trim().to_owned(),
            nova_desk::Out::Keep { name, .. } => format!("Keep {name:.5}"),
            nova_desk::Out::Say { .. } => "Say".into(),
        }).collect()
    }
    /// One more letter in the box, by the way that the page's words take.
    pub fn letter(&mut self) {
        self.rev += 1;
        self.desk.time(T + self.rev as i64 * 250);
        let was = self.desk.paper(session(0)).text.to_owned();
        let message = json!({"action":"edit", "thread":session(0), "text":format!("{was}a"), "was":was}).to_string();
        let mut draft = tab::Draft::default();
        draft.shown(&self.desk);
        assert!(tab::act(&mut self.desk, &message) || draft.finish(&mut self.desk, &message));
    }
    /// Types this many letters, one each 250 ms, sends after each `sends` of them, and answers what is asked for names of files.
    /// Gives how often they were asked for. `sign`: whether one `@` is in each message.
    pub fn types(&mut self, letters: usize, sends: usize, sign: bool, paths: &[String]) -> usize {
        let (mut asked, mut text) = (0, String::new());
        for n in 0..letters {
            self.rev += 1;
            self.desk.time(T + self.rev as i64 * 250);
            if n % sends == 0 {
                text.clear();
            }
            text.push(if sign && n % sends == sends / 2 { '@' } else if n % 6 == 5 { ' ' } else { 'a' });
            self.desk.typed(session(0), &text);
            for out in self.desk.take() {
                if let nova_desk::Out::Say { up: Up::Get { id, get: Get::Names { .. } }, .. } = out {
                    asked += 1;
                    self.desk.hear("web", Down::Got { id, got: Ok(Got::Names(files::Files::of("/work/project-0".into(), paths.to_vec()))) });
                }
            }
        }
        asked
    }
    /// What the computer sends for it, and what the phone does when it comes.
    pub fn names(paths: Vec<String>) -> String {
        serde_json::to_string(&Down::Got { id: 1, got: Ok(Got::Names(files::Files::bare("/work/project-0".into(), paths))) }).expect("words")
    }
    pub fn reads(words: &str) -> bool {
        serde_json::from_str::<Down>(words).is_ok()
    }
    pub fn part(&mut self, which: usize) -> usize {
        tab::part(&self.desk, which).as_array().map_or(0, Vec::len)
    }
    pub fn quick(&mut self, which: usize) -> String {
        let at = session(1 + self.rev as usize % 2);
        let view = match which {
            0 => tab::quick_grow(&self.desk, &mut self.shown),
            1 => tab::quick_tail(&self.desk, &mut self.shown),
            _ => tab::quick_step(&self.desk, &mut self.shown, at),
        };
        json!({"ack":self.ack, "awake":1, "view":view}).to_string()
    }
    pub fn view(&mut self) -> Value {
        let (mut view, _) = tab::with_saved(&self.desk, &mut self.page);
        view["leaving"] = json!(false);
        self.inbox.turn(&self.desk);
        view["inbox"] = json!(self.inbox.view(&self.desk));
        view
    }
    pub fn news(&mut self, view: Value) -> String {
        json!({"ack":self.ack, "awake":1, "view":tab::news(&mut self.shown, view), "goes":false, "note":null, "copy":null, "small":[]}).to_string()
    }
    pub fn turn(&mut self) -> String {
        self.takes();
        let view = self.view();
        self.news(view)
    }
    pub fn go(&mut self, at: usize) {
        self.desk.go(View::Thing(session(at)));
    }
    pub fn acked(&mut self, serial: u32) {
        self.ack = serial;
    }
}
fn no() -> No {
    No { code: NoCode::Missing, words: "none".into() }
}

/// An answer as agents write them: paragraphs of about 400 letters, each fifth a list.
pub fn paragraphs(bytes: usize) -> String {
    let mut out = String::new();
    let mut n = 0;
    while out.len() < bytes {
        n += 1;
        if n % 5 == 0 { out += &"- one of the files, `src/pay.ts`, and why\n".repeat(6) } else { out += &WORDS.repeat(4) }
        out += "\n\n";
    }
    out.truncate(bytes);
    out
}
