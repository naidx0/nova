//! The picker only asks the local engine. Its replies supply identities, never paths to read.
use std::collections::HashSet;

use nova_desk::HERE;
use nova_model::{Act, ActId, Do, Get, Got, No, Outcome, SessionRow, Sessions, ThingId, Up};
use stencil_ui::{Document, Event, ItemSelection, Key, NodeId, Tag, ui};

use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn_in, focus, hand, press, taken, typing};
use crate::start::Icon;
use crate::{clock, marks};

pub const NAME: &str = "Bring sessions over";
pub const MINE: u64 = 1 << 46;

#[derive(Default)]
pub struct Picker {
    asked: u64,
    rows: Vec<SessionRow>,
    search: Vec<String>,
    shown: Vec<usize>,
    chosen: HashSet<usize>,
    anchor: Option<usize>,
    query: String,
    only: bool,
    missed: Vec<(String, String)>,
    total: usize,
    issues: Vec<String>,
    loading: bool,
    failed: bool,
    batch: Option<Batch>,
}

#[derive(Default)]
struct Batch {
    rows: Vec<usize>,
    next: usize,
    pending: Option<ActId>,
    first: Option<ThingId>,
    failures: Vec<(String, String)>,
}

fn maker(row: &SessionRow) -> &str {
    match row.agent.as_str() {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "omp" => "OMP",
        "grok" => "Grok Build",
        other => other,
    }
}

fn source(row: &SessionRow) -> &str {
    if row.t3 { "T3 Code" } else { maker(row) }
}

impl Picker {
    fn filter(&mut self, query: &str) {
        self.only = false;
        self.query = query.trim().to_lowercase();
        self.show();
    }

    fn show(&mut self) {
        self.anchor = None;
        self.shown = self
            .search
            .iter()
            .enumerate()
            .filter_map(|(i, text)| {
                (if self.only { self.chosen.contains(&i) } else { text.contains(&self.query) }).then_some(i)
            })
            .collect();
    }

    fn mark(&mut self, at: usize, shift: bool) {
        if at >= self.shown.len() {
            return;
        }
        if let Some(from) = self.anchor.filter(|_| shift) {
            self.chosen.extend(&self.shown[from.min(at)..=from.max(at)]);
        } else {
            let i = self.shown[at];
            if !self.chosen.insert(i) {
                self.chosen.remove(&i);
            }
            self.anchor = Some(at);
            if self.only {
                self.only = !self.chosen.is_empty();
                self.show();
            }
        }
    }
}

pub fn open(n: &mut Nova) {
    if n.see::<Picker>().batch.is_none() {
        look(n);
    }
    n.sheet(Under::Window, NAME, |doc, at, _| {
        doc.add_class(at, "bring-place");
        Box::new(Sheet(at))
    });
}

fn look(n: &mut Nova) {
    let p = n.my::<Picker>();
    let id = p.asked.max(MINE) + 1;
    *p = Picker { asked: id, loading: true, ..Default::default() };
    n.ask_road(HERE, Up::Get { id, get: Get::Sessions });
}

pub fn hear(n: &mut Nova, id: u64, got: Result<Got, No>) {
    if id != n.see::<Picker>().asked || !n.is_open(NAME) {
        return;
    }
    let p = n.my::<Picker>();
    p.loading = false;
    match got {
        Ok(Got::Sessions(Sessions { rows, issues })) => {
            p.issues = issues;
            p.search = rows
                .iter()
                .map(|r| format!("{} {} {} {}", r.name, r.folder, source(r), maker(r)).to_lowercase())
                .collect();
            p.rows = rows;
            p.filter("");
            n.later(|doc, _| {
                focus(doc, "bring-search");
            });
        }
        other => {
            p.failed = true;
            p.issues = vec![other.err().map_or_else(|| "Could not list sessions.".into(), |no| no.words)];
        }
    }
}

fn confirm(n: &mut Nova) {
    let p = n.my::<Picker>();
    if p.chosen.is_empty() || p.batch.is_some() {
        return;
    }
    let mut rows: Vec<_> = p.chosen.iter().copied().collect();
    rows.sort_unstable();
    p.batch = Some(Batch { rows, ..Default::default() });
    next(n);
}

// One receipt at a time keeps the order stable and the host queue short.
fn next(n: &mut Nova) {
    let p = n.my::<Picker>();
    let Some(b) = &mut p.batch else { return };
    if let Some(&i) = b.rows.get(b.next) {
        let row = &p.rows[i];
        let act = Act::Bring { agent: row.agent.clone(), session: row.session.clone() };
        let id = ActId::new();
        b.pending = Some(id);
        n.ask_road(HERE, Up::Do(Do { id, act }));
    }
}

pub fn did(n: &Nova, id: ActId) -> bool {
    n.see::<Picker>().batch.as_ref().is_some_and(|b| b.pending == Some(id))
}

pub fn done(n: &mut Nova, outcome: Outcome) {
    let p = n.my::<Picker>();
    let Some(b) = &mut p.batch else { return };
    let row = &p.rows[b.rows[b.next]];
    match outcome {
        Outcome::Ok => {
            b.first.get_or_insert(row.id);
        }
        Outcome::No(no) => b.failures.push((row.name.clone(), no.words)),
    }
    b.next += 1;
    b.pending = None;
    next(n);
}

// A receipt can arrive before the project and session rows.
pub fn turn(n: &mut Nova) {
    let p = n.see::<Picker>();
    let Some(b) = &p.batch else {
        if (!p.rows.is_empty() || !p.issues.is_empty() || !p.missed.is_empty()) && !n.is_open(NAME) {
            let asked = p.asked;
            *n.quiet::<Picker>() = Picker { asked, ..Default::default() };
        }
        return;
    };
    if b.pending.is_some() || b.first.is_some_and(|id| n.desk.thing(id).is_none()) {
        return;
    }
    let first = b.first;
    let total = b.rows.len();
    let Some(Batch { failures, .. }) = n.my::<Picker>().batch.take() else { return };
    if !failures.is_empty() && n.is_open(NAME) {
        let p = n.my::<Picker>();
        p.failed = true;
        p.issues.clear();
        p.total = total;
        p.missed = failures;
        p.rows.clear();
        p.search.clear();
        p.shown.clear();
        p.chosen.clear();
    } else if n.is_open(NAME) {
        n.shut();
    } else if let Some(error) = failures.first() {
        n.tell(format!("{}: {}", error.0, error.1));
    }
    if let Some(id) = first {
        super::go(n, id);
    }
}

struct Sheet(NodeId);

fn keys(doc: &mut Document, ev: &mut Event) {
    if ev.mods.primary && ev.key == Some(Key::Char('a')) {
        taken(ev);
        hand(doc, |n| {
            let p = n.my::<Picker>();
            p.chosen.extend(&p.shown);
        });
    }
}

fn bind(doc: &mut Document, list: NodeId, p: &Picker) {
    doc.bind_item_rows(list,|doc,pos,_,old|{
        let at=old.unwrap_or_else(||doc.create(Tag::Div));
        let i=p.shown[pos];
        let row=&p.rows[i];
        let checked=p.chosen.contains(&i);
        let sign=if row.t3 {Icon::MessageSquare} else {marks::agent(&row.agent)};
        let where_at=match &row.reason {
            Some(reason) if reason.starts_with("Its folder is gone.") => "Folder is gone, only to read",
            Some(_) => "Only to read",
            None => nova_model::files::names(&row.folder).next().unwrap_or(&row.folder),
        };
        ui!(retain doc,at =>
            <button class="row bring-row" class:marked={checked} role="checkbox" aria-checked={checked.to_string()} title={row.folder.clone()}
                on:click={move |doc:&mut Document, ev:&mut Event| {
                    let shift=ev.mods.shift;
                    hand(doc, move |n| n.my::<Picker>().mark(pos,shift));
                }}>
                <span class="yes-box">if checked {<i:{Icon::Check}/> }</span>
                <span class="room-who">
                    <span class="bring-line">
                        <span class="room-called fades">{&row.name}</span>
                        if row.end>0 {<span class="room-more">{|doc:&mut Document,at|clock::brief(doc,at,row.end)}</span>}
                    </span>
                    <span class="bring-line room-more">
                        <span class="bring-source"><i:{sign}/>{source(row)}</span>
                        <span class="fades">{where_at}</span>
                    </span>
                </span>
            </button>
        );
        at
    });
}

impl Area for Sheet {
    fn draw(&mut self, doc: &mut Document, n: &Nova, news: &News) {
        if !news.own::<Picker>() {
            return;
        }
        let p = n.see::<Picker>();
        let count = p.chosen.len();
        let label = match count {
            0 => "Bring sessions".to_owned(),
            1 => "Bring 1 session".to_owned(),
            _ => format!("Bring {count} sessions"),
        };
        let mut list = None;
        let after = !p.missed.is_empty();
        let brought = p.total - p.missed.len();
        doc.toggle_class(self.0, "bring-after", after);
        ui!(retain doc,self.0 =>
            <div class="bring-sheet room-in" on:keydown={|doc:&mut Document,ev:&mut Event|keys(doc,ev)}>
                <h2 class="room-head">{NAME}</h2>
                if after {
                    <p class="room-words bring-result">{format!("{brought} of {} {} here.",p.total,if brought==1 {"is"} else {"are"})}</p>
                    <div class="bring-issues scrolls">
                        for (i,(name,reason)) in p.missed.iter().enumerate(), key = i {
                            <div class="room-who bring-missed"><span class="room-called fades">{name}</span><span class="room-more">{reason}</span></div>
                        }
                    </div>
                    <div class="room-ends bring-actions">
                        <button class="act bare" on:click={press(Nova::shut)}>"Close"</button>
                        <button class="act main" on:click={press(look)}>"Try again"</button>
                    </div>
                } else if let Some(batch)=&p.batch {
                    <p class="room-words bring-wait" role="status">{format!("Bringing {} of {}…",(batch.next+1).min(batch.rows.len()),batch.rows.len())}</p>
                } else if p.loading {
                    <p class="room-words bring-wait" role="status">"Looking for sessions…"</p>
                    <div class="room-ends"><button class="act bare" on:click={press(Nova::shut)}>"Cancel"</button></div>
                } else {
                    <div class="bring-find">
                    if !p.rows.is_empty() {
                        <input id="bring-search" class="types room-field" type="text" autocomplete="off" placeholder="Find a session" aria-label="Find a session"
                            on:input={|doc:&mut Document,ev:&mut Event|typing(doc,ev,|n,text|n.my::<Picker>().filter(&text))}/>
                        if count>0 {
                            <button id="bring-chosen" class="act bare" class:main={p.only} aria-pressed={p.only.to_string()} on:click={press(|n|{
                                let p=n.my::<Picker>();
                                p.only=!p.only;
                                p.show();
                            })}>{format!("{count} chosen")}</button>
                        }
                    }
                    </div>
                    if !p.rows.is_empty() {
                        if p.shown.is_empty() {
                            <p class="room-words grows" role="status">"No matching sessions."</p>
                        } else {
                            {|doc:&mut Document,at|{
                                let node=ui!(retain doc,at =><div class="bring-list scrolls soft-end" role="group" aria-label="Sessions"></div>);
                                list=Some(node);
                                node
                            }}
                        }
                    } else if !p.failed {
                        <p class="room-words" role="status">"No sessions found on this computer."</p>
                    }
                    if !p.issues.is_empty() {
                        <div class="bring-issues scrolls">
                            for (i,issue) in p.issues.iter().enumerate(), key = i {
                                <p class="room-words">{if issue.starts_with("Antigravity and Devin have no supported") {"Not from Antigravity and Devin yet."} else {issue.as_str()}}</p>
                            }
                        </div>
                    }
                    <div class="room-ends bring-actions">
                        if p.rows.is_empty() {
                            <button class="act bare" on:click={press(Nova::shut)}>"Close"</button>
                            <button class="act main" on:click={press(look)}>{if p.failed {"Try again"}else{"Look again"}}</button>
                        } else {
                            <span class="room-more">"Your originals stay as they are."</span>
                            <button class="act bare" on:click={press(Nova::shut)}>"Cancel"</button>
                            <button id="bring-confirm" class="act main" disabled={count==0} on:click={press(confirm)}>{label}</button>
                        }
                    </div>
                }
            </div>
        );
        if let Some(list) = list {
            doc.set_uniform_items_css(list, ItemSelection::Widget, p.shown.len(), 52.);
            doc.set_item_overscan(list, 2);
            bind(doc, list, p);
        }
    }

    fn fit(&mut self, doc: &mut Document, n: &Nova) {
        if let Some(list) = drawn_in(doc, self.0, ".bring-list").filter(|list| doc.items_pending(*list)) {
            bind(doc, list, n.see::<Picker>());
        }
    }
}

#[test]
fn bring_sessions_while_looking() {
    let mut s = crate::tests::Screen::new();
    s.press("#bring-empty");
    s.until("empty list", |s| s.says(".bring-sheet").contains("No sessions found"));
    s.window.nova.my::<Picker>().loading = true;
    s.run(300.);
    assert!(s.says(".bring-sheet").contains("Looking for sessions"));
    s.shots("bring-looking", &[(860., 660.)], 320.);
}
