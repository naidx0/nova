//! Talks by chance, of all kinds of items and with all that can come to a talk: several at once, messages that are typed here,
//! taken, refused or taken back, questions, helpers that end one by one, thoughts that turn into words, older pages, holes, a
//! talk that lets go of its beginning, and presses. No row stands in it twice, and who follows its splices has its rows. In one
//! of ten a phone keeps the picture of each row by its number, and has what stands there now. In one of four somebody reads
//! further up when a hole comes: the place stays, the newest waits, and the hole is filled page by page or left out.
//!
//! `NOVA_ROUNDS` says how many talks of each kind, `NOVA_FROM` the first of them, and `NOVA_PHONE=1` that a phone looks at all.

use super::*;
use crate::row::{Is, Wall};
use nova_model::{Answer, AskId, Choice, Did, Said, Sending, StartId, Waiting, tools::Set};

fn id(n: u64) -> uuid::Uuid {
    uuid::Uuid::from_u128(u128::from(n) + 1)
}
const ME: u64 = 0;
const HERE: u64 = 5_000_000;

struct Luck(u64);
impl Luck {
    fn to(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// Each has the chance that it needs in itself, so that one can be left out and the others stay as they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Op {
    New(u64),
    Goes(u64),
    /// Several at once in one `take`.
    Many(u64),
    Press(u64),
    /// By a name that has no row now: a press that comes late.
    PressAny(u64),
    Type(u64),
    Arrives(u64),
    Refuses(u64),
    Older(u64),
    Hole(u64),
    LetsGo(u64),
    Begin(u64),
    DropRows,
    Stand(u64),
    Hears(u64),
    Waits(u64),
    Grow(u64),
    Touch(u64),
    Late(u64),
    /// Any item is any other: only in a wild talk.
    Swap(u64),
}

fn call(l: &mut Luck, tool: Tool, state: CallState) -> Body {
    let target = format!("{}.ts", l.to(3));
    let changes = (tool == Tool::Write).then_some(Changes { files: 1, added: l.to(3) as u32, removed: 1 });
    let picture =
        (tool == Tool::Read && l.to(4) == 0 || matches!(tool, Tool::Other(_)) && l.to(2) == 0).then(|| "a.png".into());
    let behind = matches!(tool, Tool::Run | Tool::Agent) && l.to(4) == 0;
    let why = if l.to(6) == 0 { "To see it".into() } else { String::new() };
    let helper = (tool == Tool::Agent && l.to(2) == 0).then(|| ThingId(id(900 + l.to(3))));
    let result = if l.to(6) == 0 { "2 failed".into() } else { String::new() };
    let took = (state != CallState::Running).then_some(900);
    Body::Call(Call { tool, target, state, changes, picture, behind, why, helper, result, took, ..Call::default() })
}

fn did(l: &mut Luck, nova: bool) -> Body {
    let mut it = Did {
        what: What::Looked,
        thing: Some(ThingId(id(900 + l.to(4)))),
        name: format!("A{}", l.to(3)),
        no: None,
        picture: None,
        sign_in: Some(false),
        set: None,
        drew: None,
        said: None,
        sorted: None,
        leads: None,
        shown: false,
    };
    let sending = |l: &mut Luck| Sending { id: ItemId(id(70_000 + l.to(9_999))), line: "Do it".into(), waits: true };
    match l.to(if nova { 12 } else { 11 }) {
        0..4 => (it.what, it.said) = (What::Helper, Some(sending(l))),
        4 => it.what = What::Plan,
        5 => (it.what, it.picture) = (What::Looked, Some(["", "b.png"][l.to(2) as usize].into())),
        6 => {
            (it.what, it.set) = (
                What::Routine,
                Some(Set { key: String::new(), was: String::new(), now: "x".into(), asks: false, name: String::new() }),
            )
        }
        7 => it.what = What::Opened,
        8 => it.no = Some("No".into()),
        9 => (it.what, it.said) = (What::Asked, Some(sending(l))),
        10 => (it.what, it.shown) = (What::Showed, l.to(2) == 0),
        _ => it.what = What::Answers,
    }
    Body::Did(it)
}

fn message(by: Who, text: String, sent: Sent) -> Body {
    Body::Said(Said { by, text, files: vec![], pick: None, sent, answers: vec![], left_out: false, chosen: vec![] })
}

fn answer(to: ItemId, l: &mut Luck) -> nova_model::Answered {
    let from = ThingId(id(900 + l.to(2)));
    nova_model::Answered { to, from, last: None, why: Some(Why::Done), line: "It is".into() }
}

fn asks(l: &mut Luck) -> Body {
    let n = l.to(1 << 30);
    let kind = if l.to(2) == 0 {
        AskKind::Permission {
            tool: [Tool::Read, Tool::Write, Tool::Run][l.to(3) as usize].clone(),
            target: format!("{}.ts", l.to(3)),
            always: false,
        }
    } else {
        AskKind::Choice { options: vec![Choice { label: "A".into(), note: String::new() }], many: false, free: true }
    };
    let state =
        [AskState::Open, AskState::Open, AskState::Answered(Answer::Allow), AskState::Over][l.to(4) as usize].clone();
    Body::Ask(Ask {
        id: AskId(id(n)),
        kind,
        text: format!("Which {}?", l.to(3)),
        why: String::new(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: Default::default(),
        state,
    })
}

fn body(l: &mut Luck, nova: bool, only: bool) -> Body {
    // Now and then a talk of helpers and thoughts alone, for that is where it was.
    let which = if only { [2, 2, 5, 12, 18, 18, 19, 19][l.to(8) as usize] } else { l.to(34) };
    of_kind(which, l, nova)
}

/// Of a turn that works for long: one step after the other, commands that fail and go well further down, and seldom a word.
fn works(l: &mut Luck) -> Body {
    if let Some(other) = [0, 0, 0, 5, 18, 20, 24, 26, 27, 30].get(l.to(40) as usize) {
        return of_kind(*other, l, false);
    }
    let mut step = of_kind(9, l, false);
    if let Body::Call(call) = &mut step {
        let commands =
            ["npm test", "npm run build", "cd shop && npm test", "rg till src", "cat a.ts", "npm test | tail"];
        call.target = match call.tool {
            Tool::Run => commands[l.to(6) as usize].into(),
            _ => format!("{}/{}", l.to(4), call.target),
        };
        if let Tool::Other(name) = &mut call.tool {
            *name = ["mcp__gmail__search", "mcp__till__count"][l.to(2) as usize].into();
        }
    }
    step
}

fn of_kind(which: u64, l: &mut Luck, nova: bool) -> Body {
    match which {
        0..5 => Body::Thought {
            text: if l.to(8) == 0 { "**".into() } else { format!("Thought {}", l.to(99)) },
            took: Some(900).filter(|_| l.to(3) > 0),
        },
        5..9 => match l.to(6) {
            0 => Body::Words { text: String::new(), done: false },
            1 => Body::Words { text: "| a | b |\n|---|---|".into(), done: true },
            2 => Body::Words { text: "Now I look at the till.\n\nAnd more".into(), done: true },
            _ => Body::Words { text: format!("Words {}", l.to(99)), done: true },
        },
        9..18 => {
            let tool = [
                Tool::Read,
                Tool::Read,
                Tool::Write,
                Tool::Write,
                Tool::Run,
                Tool::Search,
                Tool::Web,
                Tool::Other("look".into()),
            ][l.to(8) as usize]
                .clone();
            let state =
                [CallState::Done, CallState::Running, CallState::Running, CallState::Failed, CallState::Refused]
                    [l.to(5) as usize]
                    .clone();
            call(l, tool, state)
        }
        18 | 19 => {
            let state =
                [CallState::Done, CallState::Running, CallState::Running, CallState::Failed][l.to(4) as usize].clone();
            call(l, Tool::Agent, state)
        }
        20..24 => did(l, nova),
        24 | 25 => {
            let sent =
                [Sent::Waiting, Sent::Waiting, Sent::Starting, Sent::Taken, Sent::TakenBack][l.to(5) as usize].clone();
            let text = if l.to(4) == 0 {
                format!("You asked: Which {}?\nMy answer: A", l.to(3))
            } else {
                format!("And this {}", l.to(9))
            };
            message(Who::Me, text, sent)
        }
        26 => {
            let by = [ThingId(id(ME)), ThingId(id(901))][l.to(2) as usize];
            let text = if l.to(3) == 0 { nova_model::TAKES_OVER } else { "It is done" };
            let mut it = message(Who::Agent(by), text.into(), Sent::Taken);
            // Several can answer at once, and one of them more than one question.
            if let Body::Said(said) = &mut it
                && by.0 == id(ME)
            {
                let answers = l.to(4);
                said.answers = (0..answers).map(|_| answer(ItemId(id(80_000 + l.to(9_999))), l)).collect();
            }
            it
        }
        27 => asks(l),
        28 => Body::Plan(Plan::default()),
        29 => Body::Note(if l.to(2) == 0 { "A note".into() } else { format!("Claude{}", words::RESTED) }),
        _ => {
            let mut it = Ended {
                why: [Why::Done, Why::Done, Why::Done, Why::Stopped, Why::CutOff, Why::Failed("No".into())]
                    [l.to(6) as usize]
                    .clone(),
                ..Ended::default()
            };
            if l.to(3) == 0 {
                it.made = vec![format!("p{}.html", l.to(2))]
            }
            if l.to(5) == 0 {
                it.wrote = vec![File { path: "w.ts".into(), added: 1, removed: 0 }]
            }
            Body::Ended(it)
        }
    }
}

/// What can come of an item, as an engine says it.
fn goes_on(it: &Item, l: &mut Luck, end: u64, run: u64) -> Item {
    let mut it = it.clone();
    it.rev += 1;
    match &mut it.body {
        Body::Call(call) if call.state == CallState::Running => {
            call.state = [CallState::Done, CallState::Done, CallState::Failed, CallState::CutOff, CallState::Refused]
                [l.to(5) as usize]
                .clone();
            call.took = Some(900);
        }
        Body::Thought { text, took } => match l.to(4) {
            // It turns into words.
            0 if took.is_none() => it.body = Body::Words { text: std::mem::take(text), done: false },
            _ => *took = Some(900),
        },
        Body::Words { text, done } if !*done => {
            (*text, *done) = (if l.to(6) == 0 { String::new() } else { format!("{text} so it is") }, true)
        }
        Body::Said(said) if said.by == Who::Me => {
            said.sent = match (&said.sent, l.to(6)) {
                (Sent::Waiting, 0) => Sent::TakenBack,
                (Sent::Waiting, 1) => Sent::NotSent,
                (Sent::Waiting, 2 | 3) => Sent::Starting,
                (Sent::NotSent, _) => Sent::Waiting,
                (Sent::Starting, 0) => Sent::TakenBack,
                (Sent::Starting, 1) => Sent::Unsure,
                (Sent::TakenBack, _) => Sent::TakenBack,
                _ => Sent::Taken,
            };
            // Read where it stands by now, or it begins a turn.
            if matches!(said.sent, Sent::Starting | Sent::Taken) && it.stands.is_none() && it.run.is_none() {
                if l.to(2) == 0 {
                    it.stands = Some(it.n.max(end.saturating_sub(1 + l.to(3))))
                } else {
                    it.run = Some(nova_model::RunId(id(run)))
                }
            }
        }
        Body::Ask(ask) if ask.state == AskState::Open => {
            ask.state = [AskState::Answered(Answer::Allow), AskState::Answered(Answer::Deny), AskState::Over]
                [l.to(3) as usize]
                .clone()
        }
        Body::Did(did) => match did.picture.as_deref() {
            Some("") => did.picture = Some("c.png".into()),
            _ if l.to(4) == 0 => did.no = Some("No".into()),
            _ => did.name.push('x'),
        },
        Body::Ended(ended) => match l.to(3) {
            0 => ended.wrote.push(File { path: format!("l{}.ts", l.to(2)), added: 1, removed: 1 }),
            1 => ended.made = vec![format!("p{}.html", l.to(2))],
            _ => ended.took += 1,
        },
        _ => {}
    }
    it
}

fn any(l: &mut Luck, pages: bool) -> Op {
    let s = l.to(1 << 31);
    match l.to(60) {
        0..20 => Op::New(s),
        20..30 => Op::Goes(s),
        30..33 => Op::Many(s),
        33..42 => Op::Press(s),
        42 | 43 => Op::PressAny(s),
        44 => Op::Type(s),
        45 => Op::Arrives(s),
        46 => Op::Refuses(s),
        47 | 48 if pages => Op::Older(s),
        49 if pages => Op::Hole(s),
        50 if pages => Op::LetsGo(s),
        51 if pages => Op::Begin(s),
        52 if pages && s % 4 == 0 => Op::DropRows,
        47..52 => Op::Goes(s),
        52 | 53 => Op::Stand(s),
        54 => Op::Hears(s),
        55 => Op::Waits(s),
        56 => Op::Grow(s),
        57 => Op::Touch(s),
        58 => Op::Late(s),
        _ => Op::Swap(s),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Items change as an engine says it.
    Engine,
    /// So they do in Nova's own talk.
    Nova,
    /// Any item can become any other.
    Wild,
    /// As of an engine, in turns with many steps.
    Works,
}

/// All that the engine has, and what the window has of it.
struct World {
    all: Vec<Item>,
    chat: Chat,
    typed: Vec<Typed>,
    run: u64,
    ids: u64,
    nova: bool,
    wild: bool,
    works: bool,
    only: bool,
    held: BTreeMap<u64, Item>,
    /// The newest things that it did stood under a line of those before them.
    lived: bool,
    /// Its rows as splices tell them. Nothing: a new one.
    mirror: Vec<Option<(RowId, u32, u8)>>,
    /// Somebody reads further up when a hole comes.
    above: bool,
    /// What a phone keeps of its rows, each by its number. Nothing: nobody looks.
    phone: Option<HashMap<RowId, (crate::RowNumber, String)>>,
    /// The kinds of rows that it had by then and has still.
    stood: BTreeSet<String>,
}

impl World {
    fn new(kind: Kind, only: bool, phone: bool, above: bool) -> Self {
        let nova = kind == Kind::Nova;
        let mut chat = Chat::new(ThingId(id(ME)), nova);
        chat.since = Some(Since { start: StartId(id(1)), rev: 1, half: None, tail: None });
        Self {
            all: vec![],
            chat,
            typed: vec![],
            run: 1,
            ids: 100,
            nova,
            wild: kind == Kind::Wild,
            works: kind == Kind::Works,
            only,
            held: BTreeMap::new(),
            lived: false,
            mirror: vec![],
            above,
            phone: phone.then(HashMap::new),
            stood: BTreeSet::new(),
        }
    }

    /// What the phone draws of a row that `stays` in `talk.rs` of nova-road. Nothing for one that it makes each time.
    fn drawn(&self, at: usize) -> Option<String> {
        let row = self.chat.row(at, |_| false, Wall { now: 1 << 40, ahead: 0 })?;
        Some(match &row.is {
            Is::Said(m) if *m.by == Who::Me && m.files.is_empty() => {
                // The desk makes its note of these.
                let reads = m.reads.map(|it| (it, self.chat.hears, self.chat.goes == Some(row.id.item)));
                let says = (&m.text, m.asked, &m.to, &m.note, m.again, m.back, m.now, m.to.is_some() && m.open);
                format!("Said {says:?} {reads:?} {}", self.chat.steered(row.id.item))
            }
            Is::Work(l) if row.inside > 0 && !l.pictures.is_empty() => {
                let all: Vec<_> = l.pictures.iter().map(|(path, _, name)| (path, name)).collect();
                format!("Pictures {all:?}")
            }
            Is::Work(l) if !l.live && l.to.is_none() => {
                let out = if l.out.is_empty() { l.result } else { &l.out };
                let (open, bare) = (l.open.then_some((l.whole, out)), l.is_bare() || l.leads.is_some());
                // While it works a step that failed says so quietly.
                let wrong = l.wrong.is_some() && (row.inside == 0 || row.over || row.wrong);
                let says = (l.verb, &l.thing, l.times.max(1), l.changes, l.came(), wrong);
                format!("Work {says:?} {bare} {open:?} {:?}", l.last)
            }
            Is::Rest { about, open, .. } => format!("Rest {about} {open}"),
            Is::Live { lines, .. } => {
                format!(
                    "Live {:?}",
                    lines
                        .iter()
                        .map(|it| (
                            &it.who,
                            it.words(),
                            &it.wrong,
                            &it.came,
                            &it.last,
                            it.more,
                            it.times,
                            it.changes,
                            &it.open
                        ))
                        .collect::<Vec<_>>()
                )
            }
            Is::Chapter { name, wrong, figure, changes, open, .. } => {
                format!("Chapter {:?}", (name, wrong, figure, changes, open))
            }
            Is::Service { name, says, figure, open, .. } => format!("Service {:?}", (name, says, figure, open)),
            Is::Quiet { says, figure, wrong, open, .. } => format!("Quiet {:?}", (says, figure, wrong, open)),
            Is::Saw(all) => format!("Saw {:?}", all.iter().map(|it| (&it.name, it.kept)).collect::<Vec<_>>()),
            it @ (Is::Words { live: false, .. } | Is::Fold { .. } | Is::Files(_)) => format!("{it:?}"),
            it @ (Is::Thinks { .. } | Is::Change { .. }) => format!("{it:?}"),
            _ => return None,
        })
    }

    /// A row that looks another way on the phone than here.
    fn stale(&mut self) -> Option<String> {
        let was = self.phone.take()?;
        let one = |at| {
            let (id, stands) = self.chat.stands(at);
            Some((id, (stands?, self.drawn(at)?)))
        };
        let now: HashMap<_, _> = (0..self.chat.slots.len()).filter_map(one).collect();
        let other = |(id, (stands, is)): (&RowId, &(_, String))| {
            let (_, was) = was.get(id).filter(|it| it.0 == *stands && it.1 != *is)?;
            Some(format!("the phone shows {id:?} as {was}, and it is {is}"))
        };
        let stale = now.iter().find_map(other);
        let kept = now.iter().filter(|(id, (stands, _))| was.get(id).is_some_and(|it| it.0 == *stands));
        let kind = |is: &str| is.split(|c: char| !c.is_alphabetic()).next().unwrap_or_default().to_owned();
        self.stood.extend(kept.map(|(_, (_, is))| kind(is)));
        self.phone = Some(now);
        stale
    }

    fn make(&mut self, l: &mut Luck) -> Item {
        let body = if self.works { works(l) } else { body(l, self.nova, self.only) };
        self.push(body, l, None)
    }

    fn push(&mut self, body: Body, l: &mut Luck, own: Option<ItemId>) -> Item {
        self.ids += 1;
        let n = self.all.len() as u64 + 1;
        let waits = matches!(&body, Body::Said(it) if it.by == Who::Me && it.sent != Sent::Taken);
        let run = Some(nova_model::RunId(id(self.run))).filter(|_| !waits);
        let stands = (waits && l.to(4) == 0).then(|| if l.to(2) == 0 { 0 } else { n.saturating_sub(1) });
        let ends = is_end(&Item {
            id: ItemId(id(1)),
            thing: ThingId(id(ME)),
            n,
            rev: 1,
            at: 0,
            run,
            stands,
            body: body.clone(),
        });
        let it = Item {
            id: own.unwrap_or(ItemId(id(self.ids))),
            thing: ThingId(id(ME)),
            n,
            rev: 1,
            at: n as Ms * 4_000,
            run,
            stands,
            body,
        };
        self.run += u64::from(ends);
        self.all.push(it.clone());
        it
    }

    fn goes(&mut self, l: &mut Luck) -> Option<Item> {
        // What changes is nearly always near the end.
        let from = if l.to(3) > 0 { self.all.len().saturating_sub(10) } else { 0 };
        let at = from + l.to((self.all.len() - from).max(1) as u64) as usize;
        let it = goes_on(self.all.get(at)?, l, self.all.len() as u64, self.run);
        self.all[at] = it.clone();
        Some(it)
    }

    fn plays(&mut self, op: Op) {
        match op {
            Op::New(s) => {
                let it = self.make(&mut Luck(s));
                self.chat.take(vec![it]);
            }
            Op::Goes(s) => {
                if let Some(it) = self.goes(&mut Luck(s)) {
                    self.chat.take(vec![it])
                }
            }
            Op::Many(s) => {
                let l = &mut Luck(s);
                let mut items: Vec<Item> = vec![];
                for _ in 0..2 + l.to(6) {
                    let it = if l.to(2) == 0 { Some(self.make(l)) } else { self.goes(l) };
                    items.extend(it);
                }
                // As it is after all of that, each once, or as it was each time.
                if l.to(2) == 0 {
                    let last: BTreeMap<u64, Item> = items.into_iter().map(|i| (i.n, i)).collect();
                    items = last.into_values().collect();
                }
                self.chat.take(items);
            }
            Op::Press(s) if !self.chat.slots.is_empty() => {
                let id = self.chat.slots[s as usize % self.chat.slots.len()].id;
                self.chat.unfold(id);
            }
            Op::PressAny(s) if !self.chat.items.is_empty() => {
                let l = &mut Luck(s);
                let item = self.chat.items[l.to(self.chat.items.len() as u64) as usize].id;
                let part = [Part::Rest, Part::Live, Part::Fold, Part::Item, Part::Kind, Part::Chapter, Part::Job]
                    [l.to(7) as usize];
                self.chat.unfold(RowId { item, part });
            }
            Op::Type(s) => {
                let l = &mut Luck(s);
                self.ids += 1;
                let body = message(Who::Me, format!("Typed {}", l.to(9)), Sent::Waiting);
                let item = Item {
                    id: ItemId(id(HERE + self.ids)),
                    thing: ThingId(id(ME)),
                    n: 0,
                    rev: 0,
                    at: 0,
                    run: None,
                    stands: (l.to(3) == 0).then_some(0),
                    body,
                };
                let state = [State::Going, State::Away("X".into())][l.to(2) as usize].clone();
                self.typed.push(Typed { item, state });
                self.chat.typed(self.typed.clone());
            }
            // The engine has it: its item comes, and right with that or later its act is done.
            Op::Arrives(s) if !self.typed.is_empty() => {
                let l = &mut Luck(s);
                let it = self.typed[l.to(self.typed.len() as u64) as usize].clone();
                if !self.all.iter().any(|i| i.id == it.item.id) {
                    let sent = [Sent::Waiting, Sent::Starting, Sent::Taken][l.to(3) as usize].clone();
                    let mut body = it.item.body.clone();
                    if let Body::Said(said) = &mut body {
                        said.sent = sent
                    }
                    let more = (l.to(3) == 0).then(|| self.make(l));
                    let new = self.push(body, l, Some(it.item.id));
                    self.chat.take(more.into_iter().chain([new]).collect());
                }
                if l.to(2) == 0 {
                    self.typed.retain(|t| t.item.id != it.item.id);
                }
                self.chat.typed(self.typed.clone());
            }
            Op::Refuses(s) if !self.typed.is_empty() => {
                let l = &mut Luck(s);
                let at = l.to(self.typed.len() as u64) as usize;
                if l.to(3) == 0 {
                    self.typed.remove(at);
                } else {
                    self.typed[at].state = State::Refused("No".into())
                }
                self.chat.typed(self.typed.clone());
            }
            // The next page of the hole, or they go to the end and see the newest.
            Op::Older(s) if self.chat.has_hole() => {
                if s % 5 == 0 {
                    self.chat.reads(false);
                    return;
                }
                let count = 1 + s as u32 % 9;
                let to = self.chat.hole(count).expect("a hole") as usize - 1;
                let from = to.saturating_sub(count as usize);
                let page = self.all[from..to].iter().rev().cloned().collect();
                assert!(self.chat.fill(to as u64 + 1, page), "a page of the hole is of no use");
            }
            Op::Older(s) if self.chat.older() => {
                let from = self.chat.from() as usize - 1;
                let to = from.saturating_sub(1 + s as usize % 9);
                let older: Vec<_> = self.all[to..from].iter().rev().cloned().collect();
                self.chat.take_older(older);
            }
            // News came of which the window hears only the last.
            Op::Hole(s) => {
                let l = &mut Luck(s);
                for _ in 0..1 + l.to(4) {
                    self.make(l);
                }
                let it = self.make(l);
                self.chat.reads(self.above);
                self.chat.take(vec![it]);
            }
            Op::LetsGo(s) => self.chat.lets_go(1 + s as usize % 12, |it| it == ThingId(id(900))),
            Op::Begin(s) => {
                let from = s as usize % (self.all.len() + 1) / 2;
                self.chat.begin(self.all[from..].to_vec());
                self.typed.retain(|t| !self.all.iter().any(|i| i.id == t.item.id));
                self.chat.typed(self.typed.clone());
            }
            Op::DropRows => {
                self.chat.drop_rows();
                self.chat.begin(self.all.clone());
            }
            Op::Stand(s) => {
                let to = if s % 3 == 0 || self.chat.slots.is_empty() {
                    Some(u64::MAX)
                } else {
                    self.chat.stands_from(s as usize % self.chat.slots.len())
                };
                if let Some(to) = to {
                    self.chat.stand(to)
                }
            }
            Op::Hears(s) => {
                let l = &mut Luck(s);
                let can = (l.to(3) > 0).then(|| Can { steer: l.to(2) == 0, ..Can::default() });
                self.chat.holds_up(true, 1 << 40);
                self.chat.hears(Hears { can, after: self.chat.holds.filter(|_| l.to(2) == 0) });
            }
            Op::Waits(s) => {
                let l = &mut Luck(s);
                let mut order = self.chat.listed.clone();
                if !order.is_empty() {
                    let at = l.to(order.len() as u64) as usize;
                    order.rotate_left(at)
                }
                let said: Vec<_> =
                    self.all.iter().filter(|i| is_mine_unread(i) || was_taken_back(i)).map(|i| i.id).collect();
                let held = (l.to(3) == 0 && !said.is_empty()).then(|| {
                    Box::new(nova_model::Held {
                        item: said[l.to(said.len() as u64) as usize],
                        by: id(3),
                        at: 0,
                        draft: Default::default(),
                        done: false,
                        read: false,
                        was: None,
                        kept: None,
                    })
                });
                self.chat.waits(&Waiting { order, held });
            }
            Op::Grow(s) if !self.all.is_empty() => {
                let l = &mut Luck(s);
                let near = self.all.len() - 1 - l.to(self.all.len().min(4) as u64) as usize;
                let it = &mut self.all[near];
                let open = matches!(it.body, Body::Words { done: false, .. } | Body::Thought { took: None, .. });
                if open {
                    let at = length(it) as u64;
                    add(it, at, " more");
                    self.chat.grow(it.id, at, " more");
                }
            }
            Op::Touch(s) if !self.all.is_empty() => {
                let it = self.all[s as usize % self.all.len()].id;
                self.chat.touch(it);
                self.chat.touch_names();
            }
            // A change is kept back and comes after others.
            Op::Late(s) => {
                let l = &mut Luck(s);
                if l.to(2) == 0 || self.held.is_empty() {
                    if let Some(it) = self.goes(l) {
                        self.held.insert(it.n, it);
                    }
                } else {
                    let held = std::mem::take(&mut self.held);
                    // The last is so: never an older one over a newer one.
                    let all = held.into_values().filter(|i| self.all[i.n as usize - 1].rev == i.rev).collect();
                    self.chat.take(all);
                }
            }
            Op::Swap(s) if self.wild && !self.all.is_empty() => {
                let l = &mut Luck(s);
                let at = l.to(self.all.len() as u64) as usize;
                let body = body(l, self.nova, self.only);
                // But an end stays one, and nothing becomes one: that no engine says.
                if is_end(&self.all[at]) || matches!(body, Body::Ended(_)) {
                    return;
                }
                let stands = matches!(body, Body::Said(_)).then(|| at as u64 + l.to(5)).filter(|_| l.to(2) == 0);
                let run =
                    [None, Some(nova_model::RunId(id(self.run.saturating_sub(l.to(3)))))][l.to(4).min(1) as usize];
                let was = &self.all[at];
                self.all[at] = Item { rev: was.rev + 1, stands, run, body, ..was.clone() };
                self.chat.take(vec![self.all[at].clone()]);
            }
            _ => {}
        }
    }

    /// What is wrong with its rows.
    fn wrong(&mut self) -> Option<String> {
        if let Some(it) = self.chat.twice() {
            return Some(format!("twice: {it:?}"));
        }
        // What is one of the newest things has no row of its own beside that.
        let made = self.chat.slots.iter().filter_map(|it| self.chat.made(it.id));
        let live =
            made.filter_map(|it| if let Made::Live { lines, alone } = it { Some((lines, *alone)) } else { None });
        for (now, alone) in live.flat_map(|(lines, alone)| lines.iter().map(move |it| (it, alone))) {
            self.lived |= !alone;
            if self.chat.slots.iter().any(|it| it.id == RowId { item: now.id, part: Part::Item }) {
                return Some(format!("in a line and in a row: {now:?}"));
            }
        }
        // These stand before all else at their place, and none where another row stands.
        let mut places = HashMap::<_, usize>::new();
        self.chat.slots.iter().for_each(|it| *places.entry(it.key()).or_default() += 1);
        for it in self.chat.slots.iter().filter(|it| it.id.part == Part::Item) {
            let talk = self.chat.item(it.id.item).is_some_and(|i| self.chat.is_letter(i));
            if talk && (places[&it.key()] > 1 || it.key().1 >= HEAD) {
                return Some(format!("another row at {:?} of {:?}", it.key(), it.id));
            }
        }
        // So do the rows of what sessions say to each other, one for each of them, and all that is in them. Any of these can be
        // gone to, and is seen whole then.
        for item in &self.chat.items {
            let Some(Is::Passed { all, .. }) = self.chat.talks_at(item, true) else { continue };
            let (mut others, mut said) = (HashSet::new(), HashSet::new());
            if let Some(it) = all.iter().find(|it| !others.insert(it.other)) {
                return Some(format!("twice in {}: {:?}", item.n, it.other));
            }
            let mut one = all.iter().flat_map(|it| &it.all).map(|it| (it.0.id, it.0.answer));
            if let Some(it) = one.find(|it| !said.insert(*it)) {
                return Some(format!("said twice in {}: {it:?}", item.n));
            }
        }
        // What stands there is what the engine has, without a gap, unless a change of it is still to come.
        let from = self.chat.from();
        for (at, it) in self.chat.items.iter().enumerate() {
            if it.n != from + at as u64 {
                return Some(format!("{} stands where {} belongs", it.n, from + at as u64));
            }
            if self.all[it.n as usize - 1].rev != it.rev && !self.held.contains_key(&it.n) {
                return Some(format!("{} is an old one", it.n));
            }
        }
        // Whoever only follows the splices has the same rows.
        for it in self.chat.splices() {
            if it.at + it.gone > self.mirror.len() {
                return Some(format!("{it:?} of {}", self.mirror.len()));
            }
            self.mirror.splice(it.at..it.at + it.gone, (0..it.new).map(|_| None));
        }
        let now: Vec<_> = self.chat.slots.iter().map(|s| Some((s.id, s.version, s.inside))).collect();
        let same = self.mirror.len() == now.len() && self.mirror.iter().zip(&now).all(|(a, b)| a.is_none() || a == b);
        self.mirror = now;
        if !same {
            return Some("a row changed without a splice".into());
        }
        self.stale()
    }
}

fn plays(ops: &[Op], kind: Kind, only: bool, phone: bool, above: bool) -> Option<(usize, String)> {
    plays_in(&mut World::new(kind, only, phone, above), ops)
}

fn plays_in(world: &mut World, ops: &[Op]) -> Option<(usize, String)> {
    for (at, op) in ops.iter().enumerate() {
        world.plays(*op);
        if let Some(wrong) = world.wrong() {
            let items: Vec<_> = world.chat.items.iter().map(|i| format!("{} {:?}", i.n, i.body)).collect();
            return Some((at, format!("{wrong} in {items:#?}")));
        }
    }
    None
}

#[test]
fn no_row_stands_twice_in_any_talk() {
    let get = |name: &str| std::env::var(name).ok().and_then(|it| it.parse().ok());
    let (rounds, from) = (get("NOVA_ROUNDS").unwrap_or(1_500_u64), get("NOVA_FROM").unwrap_or(1_u64));
    let (mut bad, mut talks, mut lived): (Vec<(usize, String)>, u64, u64) = (vec![], 0, 0);
    let mut stood = BTreeSet::new();
    for kind in [Kind::Engine, Kind::Nova, Kind::Wild, Kind::Works] {
        for seed in from..from + rounds {
            talks += 1;
            let l = &mut Luck(seed);
            let (only, pages) = (l.to(4) == 0, l.to(3) == 0);
            let phone = seed % get("NOVA_PHONE").unwrap_or(10) == 0;
            let above = seed % 4 == 0;
            let long = 20 + l.to(60);
            let mut ops: Vec<Op> = (0..long).map(|_| any(l, pages)).collect();
            let mut world = World::new(kind, only, phone, above);
            let is = plays_in(&mut world, &ops);
            lived += u64::from(world.lived);
            stood.append(&mut world.stood);
            let Some((last, _)) = is else { continue };
            ops.truncate(last + 1);
            // The shortest that still does it, of the first few.
            let mut at = if bad.len() < 20 { 0 } else { ops.len() };
            while at < ops.len() {
                let mut less = ops.clone();
                less.remove(at);
                if plays(&less, kind, only, phone, above).is_some() { ops = less } else { at += 1 }
            }
            let is = plays(&ops, kind, only, phone, above).map_or_else(String::new, |it| it.1);
            bad.push((ops.len(), format!("{kind:?}, seed {seed}, {ops:?}: {is}")));
        }
    }
    bad.sort();
    assert!(bad.is_empty(), "{} of {talks} talks, the shortest: {}", bad.len(), bad[0].1);
    // Else it would no more go where it is to look.
    assert!(lived * 5 > talks, "only {lived} of {talks} talks had a line over the newest steps");
    let kinds = ["Change", "Chapter", "Files", "Fold", "Live", "Pictures", "Quiet", "Rest", "Said", "Saw", "Service"];
    let kinds = kinds.into_iter().chain(["Thinks", "Words", "Work"]);
    assert!(stood.iter().eq(kinds), "the phone kept only {stood:?}");
}
