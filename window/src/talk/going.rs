//! What a session has going beside its talk that is nobody who helps: pages and windows, and commands that run on. Over the box
//! each kind is one small sign with its number, and a press on it gives a small menu with a line for each.

use nova_desk::words;
use nova_model::{Job, JobState, Ms, NOT_ENDED, ThingId};
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::prints;
use crate::areas::Area;
use crate::float::Under;
use crate::fresh::runs::AGAIN;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{Press, opens, press, soon};
use crate::start::Icon;
use crate::{clock, marks, pages, rove};

pub const NAME: &str = "Activity";
/// Of a command of which nothing else is known.
pub const RUNS: &str = "Running";

pub struct Line {
    pub key: String,
    pub sign: Icon,
    pub name: String,
    /// What the person has to do there, or how it stands. It is never empty: each has two lines, as those who help have.
    pub says: String,
    /// How much memory it has, when that is much.
    pub holds: Option<String>,
    /// The megabytes of it while nobody uses it: such a one stands first.
    pub alone: Option<u32>,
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
        let mut jobs: Vec<&Job> = nova.desk.jobs_of(thing);
        jobs.retain(|it| it.state != JobState::Stopped || nova.desk.starts_again(it));
        // What stands there by its call or its terminal is one of them, and the others no agent told of.
        let mut takes = |is: &dyn Fn(&Job) -> bool| jobs.iter().position(|it| is(it)).map(|at| jobs.remove(at));
        let mut runs: Vec<Line> = nova
            .desk
            .helping(thing)
            .into_iter()
            .filter_map(|it| {
                let (call, stops) = it.runs?;
                let says = if stops {
                    words::STOPPING
                } else if it.line == NOT_ENDED {
                    words::of_note(NOT_ENDED)
                } else {
                    RUNS
                };
                let end = End {
                    sign: Some(Icon::X),
                    says: words::STOP_COMMAND,
                    does: press(move |n| n.act(|d| d.stop_call(thing, call))),
                };
                let job = takes(&|job| job.call == Some(call));
                // Only what was stopped as a job can be started again.
                if let Some(job) = job.filter(|_| !stops) {
                    return Some(Line {
                        heard: it.heard.filter(|_| !serves && job.state == JobState::Runs),
                        goes: press(move |n| prints::open(n, thing, Some(call))),
                        ..of_job(nova, job, it.does)
                    });
                }
                Some(Line {
                    key: format!("run-{call:?}"),
                    sign: Icon::Terminal,
                    name: it.does,
                    says: says.into(),
                    holds: None,
                    alone: None,
                    calls: false,
                    since: Some(it.since),
                    heard: it.heard.filter(|_| !stops && !serves),
                    end: (!stops).then_some(end),
                    looks: None,
                    goes: press(move |n| prints::open(n, thing, Some(call))),
                })
            })
            .collect();
        for mut line in shells {
            let its = |job: &Job| job.terminal.is_some_and(|it| line.key == pages::key_of(it));
            if let Some(it) = takes(&its) {
                (line.holds, line.alone) = (nova.desk.job_holds(it), nova.desk.left_alone(it));
            }
            runs.push(line);
        }
        runs.extend(jobs.into_iter().map(|it| of_job(nova, it, nova_desk::job_name(it))));
        runs.sort_by_key(|it| std::cmp::Reverse(it.alone));
        Self { pages, earlier, runs }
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
            (true, Icon::Terminal, "Running commands", self.runs.len().to_string(), &self.runs),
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

/// What runs without its turn, whichever agent left it, with how much it holds and its Stop.
fn of_job(nova: &Nova, it: &Job, name: String) -> Line {
    let runs = || it.ports.first().map_or_else(|| RUNS.into(), |it| format!("Running on port {}", it.port));
    let (talk, id, call, on) = (it.thing, it.id, it.call, it.state == JobState::Stopped);
    let does = press(move |n| n.act(|d| d.turn_job(talk, id, on)));
    let end = End { sign: (!on).then_some(Icon::X), says: if on { AGAIN } else { words::STOP_COMMAND }, does };
    Line {
        key: format!("job-{}", id.0),
        sign: if on { Icon::Stopped } else { Icon::Terminal },
        name,
        says: match it.state {
            JobState::Runs => runs(),
            JobState::Stopping => words::STOPPING.into(),
            JobState::Stopped => "Stopped".into(),
        },
        holds: nova.desk.job_holds(it),
        alone: nova.desk.left_alone(it),
        calls: false,
        since: (!on).then_some(it.since),
        heard: None,
        end: (it.state != JobState::Stopping).then_some(end),
        looks: None,
        goes: opens(move |n| n.act(|d| d.go_to(talk, call))),
    }
}

pub fn button(thing: ThingId, runs: bool) -> String {
    format!("{}-{thing}", if runs { "runs-on" } else { "pages-on" })
}

/// The earlier pages stand there, too.
#[derive(Default)]
struct Earlier(bool);

/// The keys of the lines as they stood when the pointer came: nothing moves under a hand.
#[derive(Default)]
struct Still(Vec<String>);

fn still(doc: &mut Document, ev: &Event) {
    let all = doc.query_all_in(ev.current, ".going-go").unwrap_or_default();
    let key = |it: NodeId| doc.attr(it, "id").and_then(|it| it.text()).map(|it| it.into_owned());
    let keys = all.into_iter().filter_map(key).collect();
    soon(doc, move |n| n.my::<Still>().0 = keys);
}

fn open(nova: &mut Nova, thing: ThingId, runs: bool) {
    nova.my::<Earlier>().0 = false;
    nova.my::<Still>().0.clear();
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
        let (mut now, past) = if self.runs { (all.runs, vec![]) } else { (all.pages, all.earlier) };
        let were = &nova.see::<Still>().0;
        if self.runs && !were.is_empty() {
            now.sort_by_key(|it| were.iter().position(|key| *key == it.key).unwrap_or(were.len()));
        }
        let now_any = !now.is_empty();
        let (many, folds) = (past.len(), !now.is_empty() && !past.is_empty());
        let shown = !folds || nova.see::<Earlier>().0;
        // What was pressed stays under the pointer: the menu grows upwards, so they come over it.
        let lines: Vec<_> = now.into_iter().chain(past.into_iter().filter(|_| shown)).collect();
        let name = match (self.runs, now_any) {
            (true, _) => "Running commands",
            (false, true) => "Pages",
            (false, false) => "Earlier pages",
        };
        let count = lines.len().to_string();
        ui!(retain doc, self.at =>
            <div class="going">
                {|doc: &mut Document, at| super::head::named(doc, at, self.thing, name, &count)}
                <div class="going-lines scrolls" on:pointerenter={|doc: &mut Document, ev: &mut Event| still(doc, ev)} on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| n.my::<Still>().0.clear())} on:keydown={|doc: &mut Document, ev: &mut Event| _ = rove::along(doc, ev, ev.current, ".going-go", [&[Key::Up], &[Key::Down]])}>
                    for it in lines.iter(), key = it.key.clone() {
                        <div class="going-line" class:calls-you={it.calls}>
                            {|doc: &mut Document, at| line(doc, at, it)}
                            if let Some(end) = &it.end {
                                if let Some(sign) = end.sign { <button class="icon small going-end" title={end.says} aria-label={format!("{} {}", end.says, it.name)} on:click={Press::clone(&end.does)}><i:{sign}/></button> }
                                else { <button class="act going-end" on:click={Press::clone(&end.does)}>{end.says}</button> }
                            }
                        </div>
                    }
                    if folds {
                        <button class="row going-go going-fold" aria-expanded={shown.to_string()} on:click={press(move |n| n.my::<Earlier>().0 = !shown)}><i:{Icon::Globe}/><span class="going-name fades">{words::many(many, "earlier page", "earlier pages")}</span></button>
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
            <i:{if it.calls { Icon::Asks } else { it.sign }}/>
            <span class="going-words">
                <span class="going-name fades">{&it.name}</span>
                <span class="going-says fades">
                    if let Some(heard) = it.heard { {|doc: &mut Document, at| {
                        let says = it.says.clone();
                        clock::tells(doc, at, heard, move |ms| Some(words::quiet(ms)).filter(|it| !it.is_empty()).unwrap_or_else(|| says.clone()))
                    }} } else { {&it.says} }
                </span>
            </span>
            if let Some(holds) = &it.holds { <span class="going-holds digits">{holds}</span> }
            if let Some(since) = it.since { <span class="helper-time digits">{|doc: &mut Document, at| clock::short(doc, at, since)}</span> }
        </button>
    )
}
