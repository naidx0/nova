//! What stands in Nova about a window that is lent: a pane that shows it live, and under the picture one pill that says who
//! has it.

use std::rc::Rc;

use nova_desk::Show;
use nova_model::{Needs, ThingId};
use nova_windows::{Holder, LentId, Program};
use stencil_ui::{Document, NodeId, Sheet, sheet, ui};

use super::{
    Lending, One, Stage, answers_it, choose, end, is_asked, let_mouse, stop, tabs_of, take, take_program, windows_of,
};
use crate::areas::Area;
use crate::news::News;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

pub const SHEET: Sheet = sheet!("windows.css");

#[derive(Clone, Copy)]
enum Does {
    Mouse,
    Halt,
    Take,
    GoOn,
    Stop,
}

impl Does {
    fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::Mouse => ("let-mouse", "Let it press"),
            Self::Halt => ("halt", "Stop"),
            Self::Take => ("take", "Take back"),
            Self::GoOn => ("go-on", "Let it go on"),
            Self::Stop => ("stop-lending", "Stop lending"),
        }
    }

    fn does(self, nova: &mut Nova, id: LentId) {
        match self {
            Self::Mouse => answers_it(nova, id, Needs::Mouse),
            Self::Halt => let_mouse(nova, id, false),
            Self::Take => take(nova, id),
            Self::GoOn => answers_it(nova, id, Needs::Turn),
            Self::Stop => stop(nova, id),
        }
        // The button says something else now, and the next Enter must not press that.
        nova.focus_box();
    }
}

/// Who has it, in one sentence, and the one thing to do about it. What it waits for stands in its question.
fn state(one: &One) -> (&'static str, Does) {
    match one.held {
        _ if one.soon.is_some() => ("Sends or deletes in 3 seconds", Does::Halt),
        _ if one.mouse.is_some() => ("Needs your mouse", Does::Mouse),
        Holder::Agent(_) if one.small => ("Made small, so the picture stands still", Does::Take),
        Holder::Agent(_) => ("Nova uses this window", Does::Take),
        Holder::Person if one.turn.is_some() => ("Your turn here", Does::GoOn),
        Holder::Person => ("You have it", Does::GoOn),
        _ => ("Nova may use this window", Does::Stop),
    }
}

/// A new tab has no pane yet, so what is lent there stands in its box, like a file that goes with the first words.
pub fn chips(doc: &mut Document, at: NodeId, nova: &Nova, thread: ThingId) -> NodeId {
    let all: Vec<&One> = if nova.desk.thing(thread).is_none() { windows_of(nova, thread).collect() } else { vec![] };
    ui!(retain doc, at =>
        <div class="taken lent-taken">
            for (id, name) in all.iter().map(|one| (one.id, &one.name)), key = id.0 {
                <button class="act chip" title={name.clone()} aria-label={format!("The window {name}, take away")} on:click={press(move |n| {
                    end(n, id);
                    n.focus_box();
                })}><i:{Icon::Monitor}/><span class="fades">{name}</span><i:{Icon::X12} class="small"/></button>
            }
        </div>
    )
}

/// A tab of Chrome has no picture here, because Chrome shows it: one line above the box says who has it. So it is with a
/// window that Nova has from over it.
fn tab_state(nova: &Nova, one: &One) -> (&'static str, Option<Does>) {
    match one.held {
        _ if one.soon.is_some() => ("In 3 seconds:", Some(Does::Halt)),
        Holder::Agent(_) => ("Works on", Some(Does::Take)),
        // Its question stands right here, and has the answer.
        Holder::Person if is_asked(nova, one) => ("You have", None),
        Holder::Person => ("You have", Some(Does::GoOn)),
        _ => ("May use", Some(Does::Stop)),
    }
}

/// The lines of the tabs that this thread may use.
pub fn lines(doc: &mut Document, at: NodeId, nova: &Nova, thread: ThingId) -> NodeId {
    let over = windows_of(nova, thread).filter(|_| nova.small);
    ui!(retain doc, at =>
        <div class="tab-lines">
            for (one, (says, does)) in tabs_of(nova, thread).chain(over).map(|one| (one, tab_state(nova, one))), key = one.id.0 {
                <div class="tab-line" role="group" aria-label={format!("{}, {} of {}", one.name, if one.tab().is_some() { "a tab" } else { "a window" }, one.program)}>
                    <i:{if one.tab().is_some() { Icon::Globe } else { Icon::Monitor }}/><span class="fades" title={one.name.clone()}>{says}" "{one.soon.as_ref().unwrap_or(&one.name)}</span>
                    if let (Some(does), id) = (does, one.id) {
                        <button id={format!("{}-{}", does.words().0, id.0)} class="act tab-does" class:main={one.soon.is_some()} class:bare={one.soon.is_none()} on:click={press(move |n| does.does(n, id))}>{does.words().1}</button>
                    }
                </div>
            }
        </div>
    )
}

/// The windows that a thread may use, as they are right now.
pub struct Pane {
    thread: ThingId,
    at: NodeId,
    all: NodeId,
    /// Where each picture stands.
    drawn: Vec<(NodeId, Rc<Stage>)>,
}

impl Pane {
    pub fn new(doc: &mut Document, host: NodeId, thread: ThingId, _: &Nova) -> Self {
        let at = ui!(retain doc, host => <div class="lent-pane"></div>);
        Self { thread, at, all: NodeId::default(), drawn: vec![] }
    }
}

impl Area for Pane {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let thread = self.thread;
        if !news.own::<Lending>() && !news.any(|show| matches!(show, Show::Thing(it) if *it == thread)) {
            return;
        }
        let its: Vec<&One> = windows_of(nova, thread).collect();
        let mut whole: Vec<(Program, &String)> = vec![];
        for one in its.iter().filter(|it| it.whole) {
            if let Some(of) = one.of.filter(|of| whole.iter().all(|it| it.0 != *of)) {
                whole.push((of, &one.program));
            }
        }
        let mut places = vec![NodeId::default(); its.len()];
        let rooms = &mut places;
        ui!(retain doc, self.at =>
            <div class="lent-in">
                <div class="lent-programs">
                    for (of, name) in whole, key = of.process {
                        <div class="lent-program">
                            <span class="fades" title={name.clone()}>"Nova may use every window of "{name}" in this session"</span>
                            <button class="act bare" aria-label={format!("Take back {name}")} on:click={press(move |n| {
                                take_program(n, thread, of);
                                n.focus_box();
                            })}>"Take back"</button>
                        </div>
                    }
                </div>
                if its.is_empty() {
                    <div class="lent-none">
                        <p>"No window is lent here."</p>
                        if choose::could() { <button id="lend-one" class="act main large" on:click={press(move |n| choose::choose(n, thread, None))}>{choose::NAME}</button> }
                    </div>
                }
                <div ref={&mut self.all} class="lent-all scrolls">
                    for (n, one) in its.iter().enumerate(), key = one.id.0 {
                        <section class="lent">{|doc: &mut Document, at| lent(doc, at, one, &mut rooms[n])}</section>
                    }
                </div>
            </div>
        );
        self.drawn = places.into_iter().zip(its).filter_map(|(node, one)| Some((node, one.stage()?.clone()))).collect();
    }

    fn fit(&mut self, doc: &mut Document, _: &Nova) {
        if self.drawn.is_empty() {
            return;
        }
        // The pictures lie over everything in the window, so they go while something else does.
        let covers = |doc: &Document| {
            let over = doc.query_all("#about, .carried").is_ok_and(|all| !all.is_empty());
            over || doc.top_layer().is_some()
        };
        let covered = covers(doc);
        for (node, stage) in &self.drawn {
            if covered { stage.place(None) } else { stage.fit(doc, *node, self.all) }
        }
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        self.drawn.iter().for_each(|(_, stage)| stage.place(None));
    }
}

fn lent(doc: &mut Document, at: NodeId, one: &One, room: &mut NodeId) -> NodeId {
    let ((says, does), id) = (state(one), one.id);
    let calls = one.mouse.is_some() || one.turn.is_some();
    ui!(retain doc, at =>
        <div class="lent-with">
            <div ref={room} class="lent-live" role="img" aria-label={format!("{} as it is now", one.name)}>
                <i:{Icon::Monitor}/>
                if one.unseen { <p>"This Mac does not let Nova show this window. It is still lent."</p> }
            </div>
            <div class="glass floats lent-pill" class:lent-calls={calls} role="group" aria-label={one.name.clone()}>
                <span>{says}</span>
                <button id={format!("{}-{}", does.words().0, id.0)} class="act main" on:click={press(move |n| does.does(n, id))}>{does.words().1}</button>
            </div>
        </div>
    )
}
