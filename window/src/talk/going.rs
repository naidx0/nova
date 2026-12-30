//! What a session has going beside its talk that is nobody who helps: pages and windows, and commands that run on. Over the box
//! each kind is one small sign with its number, and a press on it gives a small menu with a line for each.

use nova_desk::words;
use nova_model::{Ms, NOT_ENDED, ThingId};
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::prints;
use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{Press, press};
use crate::start::Icon;
use crate::{clock, marks, pages, rove};

pub const NAME: &str = "What goes on";

pub struct Line {
    pub key: String,
    pub sign: Icon,
    pub name: String,
    /// What the person has to do there, or how it stands.
    pub says: String,
    /// It needs the person.
    pub calls: bool,
    pub since: Option<Ms>,
    /// When it printed last. Of a server nobody asks that.
    pub heard: Option<Ms>,
    pub end: Option<End>,
    /// The page that is large while one rests on it.
    pub looks: Option<ThingId>,
    pub goes: Press,
}

/// What ends it, or in words what lets it go on.
pub struct End {
    pub sign: Option<Icon>,
    pub says: &'static str,
    pub does: Press,
}

/// All of one session: what counts, and the pages of earlier turns, which are no activity.
pub struct Going {
    pages: Vec<Line>,
    earlier: Vec<Line>,
    runs: Vec<Line>,
}

impl Going {
    pub fn of(doc: &Document, nova: &Nova, thing: ThingId) -> Self {
        let [pages, earlier, shells] = pages::lines(doc, nova, thing);
        let serves = nova.desk.thing(thing).and_then(|it| it.background.as_ref()).is_some_and(|it| it.serves);
        let commands = nova.desk.helping(thing).into_iter().filter_map(|it| {
            let (call, stops) = it.runs?;
            let says = if stops {
                words::STOPPING
            } else if it.line == NOT_ENDED {
                NOT_ENDED
            } else {
                ""
            };
            let end = End {
                sign: Some(Icon::X),
                says: words::STOP_COMMAND,
                does: press(move |n| n.act(|d| d.stop_call(thing, call))),
            };
            Some(Line {
                key: format!("run-{call:?}"),
                sign: Icon::Terminal,
                name: it.does,
                says: says.into(),
                calls: false,
                since: Some(it.since),
                heard: it.heard.filter(|_| !stops && !serves),
                end: (!stops).then_some(end),
                looks: None,
                goes: press(move |n| prints::open(n, thing, Some(call))),
            })
        });
        Self { pages, earlier, runs: commands.chain(shells).collect() }
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty() && self.earlier.is_empty() && self.runs.is_empty()
    }

    /// A kind with nothing has no sign. Where only pages of earlier turns are left theirs has no number: it is the way to close them.
    pub fn signs(&self, doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
        let calls = self.pages.iter().filter(|it| it.calls).count();
        let pages = match (calls, self.pages.len()) {
            (0, 0) => String::new(),
            (0, n) => n.to_string(),
            (1, _) => "1 needs you".into(),
            (n, _) => format!("{n} need you"),
        };
        let of = if self.pages.is_empty() { &self.earlier } else { &self.pages };
        let kinds = [
            (false, Icon::Globe, if self.pages.is_empty() { "Earlier pages" } else { "Pages" }, pages, of),
            (true, Icon::Terminal, "Commands that run on", self.runs.len().to_string(), &self.runs),
        ];
        ui!(retain doc, at =>
            <span class="over-kinds">
                for (runs, icon, called, says, all) in kinds.into_iter().filter(|it| !it.4.is_empty()), key = runs {
                    <button id={button(thing, runs)} class="over-sign digits" class:on={[NAME, prints::NAME].iter().any(|it| nova.is_open_at(it, &Under::Box(thing, button(thing, runs))))} class:calls-you={!runs && calls > 0} class:past={says.is_empty()} aria-haspopup="dialog"
                        title={all.iter().map(|it| &*it.name).collect::<Vec<_>>().join("\n")} aria-label={marks::listed(&[called, &says])} on:click={press(move |n| open(n, thing, runs))}><i:{icon}/>if !says.is_empty() { {|doc: &mut Document, at| crate::count::bare(doc, at, &says)} }</button>
                }
            </span>
        )
    }
}

pub fn button(thing: ThingId, runs: bool) -> String {
    format!("{}-{thing}", if runs { "runs-on" } else { "pages-on" })
}

/// The earlier pages stand there, too.
#[derive(Default)]
struct Earlier(bool);

fn open(nova: &mut Nova, thing: ThingId, runs: bool) {
    nova.my::<Earlier>().0 = false;
    nova.sheet(Under::Box(thing, button(thing, runs)), NAME, move |_, at, _| {
        Box::new(List { at, thing, runs, begun: false })
    });
}

struct List {
    at: NodeId,
    thing: ThingId,
    runs: bool,
    /// The keyboard is in it.
    begun: bool,
}

impl Area for List {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, _: &News) {
        let all = Going::of(doc, nova, self.thing);
        let (now, past) = if self.runs { (all.runs, vec![]) } else { (all.pages, all.earlier) };
        let now_any = !now.is_empty();
        let (many, folds) = (past.len(), !now.is_empty() && !past.is_empty());
        let shown = !folds || nova.see::<Earlier>().0;
        // What was pressed stays under the pointer: the menu grows upwards, so they come over it.
        let lines: Vec<_> = now.into_iter().chain(past.into_iter().filter(|_| shown)).collect();
        let name = match (self.runs, now_any) {
            (true, _) => "Commands that run on",
            (false, true) => "Pages",
            (false, false) => "Earlier pages",
        };
        let count = lines.len().to_string();
        ui!(retain doc, self.at =>
            <div class="going">
                {|doc: &mut Document, at| super::head::named(doc, at, self.thing, name, &count)}
                <div class="going-lines scrolls" on:keydown={|doc: &mut Document, ev: &mut Event| _ = rove::along(doc, ev, ev.current, ".going-go", [&[Key::Up], &[Key::Down]])}>
                    for it in lines.iter(), key = it.key.clone() {
                        <div class="going-line" class:calls-you={it.calls}>
                            {|doc: &mut Document, at| line(doc, at, it)}
                            if let Some(end) = &it.end {
                                if let Some(sign) = end.sign { <button class="icon small going-end" title={end.says} aria-label={format!("{} {}", end.says, it.name)} on:click={Press::clone(&end.does)}><i:{sign}/></button> }
                                else { <button class="act bare going-end" on:click={Press::clone(&end.does)}>{end.says}</button> }
                            }
                        </div>
                    }
                    if folds {
                        <button class="row going-go" aria-expanded={shown.to_string()} on:click={press(move |n| n.my::<Earlier>().0 = !shown)}><i:{Icon::Globe}/><span class="fades">{words::many(many, "earlier page", "earlier pages")}</span></button>
                    }
                </div>
                if let Some(it) = pages::large(nova) { {|doc: &mut Document, at| pages::shows(doc, at, it)} }
            </div>
        );
        if !std::mem::replace(&mut self.begun, true)
            && let Some(first) = doc.query_all_in(self.at, ".going-go").ok().and_then(|it| it.first().copied())
        {
            doc.focus(first);
        }
    }
}

fn line(doc: &mut Document, at: NodeId, it: &Line) -> NodeId {
    let (looks, goes) = (it.looks, it.goes.clone());
    let goes = goes.after(|n| n.shut());
    ui!(retain doc, at =>
        <button id={it.key.clone()} class="row going-go" title={it.name.clone()} aria-label={marks::listed(&[&it.name, if it.calls { "Needs you" } else { "" }, &it.says])} on:click={Press::clone(&goes)}
            on:pointerenter={move |doc: &mut Document, ev: &mut Event| pages::rests(doc, ev, looks)}
            on:pointerleave={|doc: &mut Document, ev: &mut Event| pages::rests(doc, ev, None)}>
            <i:{it.sign}/><span class="going-name fades">{&it.name}</span>
            if !it.says.is_empty() { <span class="going-says fades">{&it.says}</span> }
            else if let Some(heard) = it.heard { <span class="going-says">{|doc: &mut Document, at| clock::quiet(doc, at, heard, false)}</span> }
            if let Some(since) = it.since { <span class="helper-time digits">{|doc: &mut Document, at| clock::short(doc, at, since)}</span> }
        </button>
    )
}
