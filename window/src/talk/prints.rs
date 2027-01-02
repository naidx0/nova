//! What the command that runs prints or what the agent thinks, over the line that says so. The talk has it when it is over.
//! One that only runs on behind is opened out of the menu of its sign.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use nova_desk::{Show, words};
use nova_model::{ItemId, Ms, NOT_ENDED, ThingId, Tool, files};
use stencil_ui::{Document, NodeId, ui};

use super::going;
use crate::areas::Area;
use crate::clock;
use crate::files::works_in;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

pub const NAME: &str = "Output so far";

pub fn button(thing: ThingId) -> String {
    format!("runs-{thing}")
}

/// `behind`: this one, which runs on behind.
pub fn open(nova: &mut Nova, thing: ThingId, behind: Option<ItemId>) {
    let pressed = if behind.is_some() { going::button(thing, true) } else { button(thing) };
    nova.sheet(Under::Box(thing, pressed), NAME, move |doc, at, _| {
        super::links::listen(doc, at, thing);
        Box::new(Prints { at, thing, behind, said: vec![], ends: vec![], again: 0.0 })
    });
}

/// The cross at the end of the line of a command that runs. It ends this one and nothing else: the square is that of the
/// whole turn. `types`: whoever pressed it
/// goes on in the box.
pub fn stop(doc: &mut Document, at: NodeId, thing: ThingId, call: ItemId, is: &str, types: bool) -> NodeId {
    ui!(retain doc, at =>
        <button class="icon line-stop" title={words::STOP_COMMAND} aria-label={format!("Stop {}", words::short(&Tool::Run, is))}
            on:click={press(move |n| {
                n.act(|d| d.stop_call(thing, call));
                if types { n.focus_box(); }
            })}><i:x/></button>
    )
}

/// It could not be ended by itself. What is left is to stop all of the turn.
pub fn stays(doc: &mut Document, at: NodeId, thing: ThingId) -> NodeId {
    ui!(retain doc, at =>
        <span class="talk-stays"><span class="talk-why">{words::of_note(NOT_ENDED)}</span><button class="act bare" on:click={press(move |n| n.act_then_type(|d| d.stop(thing)))}>{words::STOP_TURN}</button></span>
    )
}

struct Prints {
    at: NodeId,
    thing: ThingId,
    behind: Option<ItemId>,
    /// Each command and its words. They stay when it is over, because somebody reads them.
    said: Vec<Said>,
    /// The lists, and where the end of each was. Who has scrolled up from there is left alone.
    ends: Vec<(NodeId, f32)>,
    /// When the files are looked at again.
    again: f64,
}

/// Of a file that a command prints into so much is read, and so often.
const TAIL: u64 = 16 << 10;
const LOOKS: f64 = 1.0;

/// The file into which this command says it prints: a plain one of this computer, by its whole path.
pub fn into(nova: &Nova, thing: ThingId, command: &str) -> Option<PathBuf> {
    let name = nova_model::prints_into(command).filter(|_| nova.desk.is_here(thing))?;
    #[cfg(test)]
    crate::files::LOOKED.set(crate::files::LOOKED.get() + 1);
    let path = files::whole(&name).and(files::within(&works_in(nova, thing).unwrap_or_default(), &name))?;
    path.symlink_metadata().is_ok_and(|it| it.is_file()).then_some(path)
}

/// Its last lines, without the signs that only colour them or write over a line.
fn tail(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let from = file.metadata().ok()?.len().saturating_sub(TAIL);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut end = vec![];
    file.take(TAIL).read_to_end(&mut end).ok()?;
    let end = String::from_utf8_lossy(&end);
    let end = if from > 0 { end.split_once('\n').map_or(&*end, |it| it.1) } else { &end };
    let line = |line: &str| {
        let line = line.trim_end_matches('\r');
        let mut parts = line.rsplit('\r').next().unwrap_or("").split("\u{1b}[");
        let first = parts.next().unwrap_or("").to_owned();
        parts.fold(first, |all, part| {
            all + part.trim_start_matches(|c: char| c.is_ascii_digit() || ";?".contains(c)).get(1..).unwrap_or("")
        })
    };
    Some(end.lines().map(line).collect::<Vec<_>>().join("\n").trim_end().to_owned())
}

struct Said {
    /// Nothing for a thought.
    id: Option<ItemId>,
    of: String,
    out: String,
    /// It prints in there and says nothing itself.
    file: Option<PathBuf>,
    runs: bool,
    /// Since when it runs, and what is to be said of its end.
    since: Option<Ms>,
    note: String,
}

impl Said {
    fn command(
        nova: &Nova,
        thing: ThingId,
        id: ItemId,
        of: &str,
        out: &str,
        since: Ms,
        [stops, stays]: [bool; 2],
    ) -> Self {
        let file = into(nova, thing, of).filter(|_| out.trim().is_empty());
        let out = file.as_deref().and_then(tail).unwrap_or_else(|| out.into());
        let note = if stops {
            words::STOPPING
        } else if stays {
            words::of_note(NOT_ENDED)
        } else {
            ""
        };
        Self { id: Some(id), of: of.into(), out, file, runs: !stops, since: Some(since), note: note.into() }
    }
}

impl Prints {
    fn hears(&mut self, nova: &Nova) {
        // One that is over says how it ended, for as long as somebody reads here.
        for it in &mut self.said {
            let note = it.id.and_then(|id| nova.desk.ended_command(self.thing, id)).unwrap_or_default();
            if it.runs
                && let Some(out) = it.file.as_deref().and_then(tail)
            {
                it.out = out;
            }
            (it.runs, it.since, it.note) = (false, None, note);
        }
        let mut all: Vec<_> = if let Some(id) = self.behind {
            let it = nova.desk.helping(self.thing).into_iter().find(|it| it.runs.is_some_and(|it| it.0 == id));
            it.into_iter()
                .map(|it| {
                    let (of, out) = nova.desk.command(self.thing, id).unwrap_or((&it.does, ""));
                    Said::command(
                        nova,
                        self.thing,
                        id,
                        of,
                        out,
                        it.since,
                        [it.runs.is_some_and(|it| it.1), it.line == NOT_ENDED],
                    )
                })
                .collect()
        } else {
            nova.desk
                .commands(self.thing)
                .iter()
                .map(|it| Said::command(nova, self.thing, it.id, it.is, it.out, it.since, [it.stops, it.stays]))
                .collect()
        };
        if all.is_empty()
            && self.behind.is_none()
            && let Some((of, out)) = nova.desk.prints(self.thing)
        {
            all.push(Said {
                id: None,
                of: of.into(),
                out: out.into(),
                file: None,
                runs: false,
                since: None,
                note: String::new(),
            });
        }
        for it in all {
            match self.said.iter().position(|old| old.id == it.id) {
                Some(at) => self.said[at] = it,
                // What one reads stays. Only what stood there from the beginning, or goes on beside it, has a place.
                None if self.said.is_empty() || it.id.is_some() && self.said.iter().any(|it| it.runs) => {
                    self.said.push(it)
                }
                None => {}
            }
        }
    }
}

impl Area for Prints {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.any(
            |show| matches!(show, Show::Chat(it) | Show::Thing(it) | Show::Thinks(it) | Show::Says(it) | Show::Rows { thing: it, .. } if *it == self.thing),
        ) {
            return;
        }
        self.hears(nova);
        self.shows(doc, nova);
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        if !self.said.iter().any(|it| it.runs && it.file.is_some()) {
            return None;
        }
        if nova.clock >= self.again {
            self.again = nova.clock + LOOKS;
            let mut new = false;
            for it in self.said.iter_mut().filter(|it| it.runs) {
                if let Some(out) = it.file.as_deref().and_then(tail).filter(|out| *out != it.out) {
                    (it.out, new) = (out, true);
                }
            }
            if new {
                self.shows(doc, nova);
            }
        }
        Some(self.again)
    }

    fn fit(&mut self, doc: &mut Document, _: &Nova) {
        for (list, was) in &mut self.ends {
            let end = doc.max_scroll(*list).y;
            if end != *was {
                if *was - doc.node(*list).scroll.y < 1.0 {
                    doc.set_scroll(*list, 0.0, end);
                }
                *was = end;
            }
        }
    }
}

impl Prints {
    fn head(&self, doc: &mut Document, at: NodeId, it: &Said) -> NodeId {
        let thing = self.thing;
        ui!(retain doc, at =>
            <div class="prints-head">
                <span class="prints-of fades" title={it.of.clone()}>{if it.id.is_some() { words::short(&Tool::Run, &it.of) } else { it.of.clone() }}</span>
                if !it.note.is_empty() { <span class="prints-note">{&it.note}</span> }
                if let Some(since) = it.since { <span class="prints-note">{|doc: &mut Document, at| clock::short(doc, at, since)}</span> }
                if let Some(call) = it.id.filter(|_| it.runs) { {|doc: &mut Document, at| stop(doc, at, thing, call, &it.of, false)} }
            </div>
        )
    }

    fn shows(&mut self, doc: &mut Document, nova: &Nova) {
        let (thing, thinks) = (self.thing, self.said.iter().all(|it| it.id.is_none()));
        ui!(retain doc, self.at =>
            <div class="prints" class:thinks={thinks}>
                for (i, it) in self.said.iter().enumerate(), key = i {
                    <div class="prints-one">
                        if i == 0 && thinks { {|doc: &mut Document, at| super::head::named(doc, at, thing, "Thinking", "")} }
                        if i == 0 && !thinks { {|doc: &mut Document, at| super::head::draw(doc, at, thing, NAME, Some(&it.of), &|doc: &mut Document, at: NodeId| self.head(doc, at, it))} }
                        else { {|doc: &mut Document, at| self.head(doc, at, it)} }
                        if thinks {
                            <div class="prints-out thought scrolls" tabindex="0" aria-label={NAME}>{|doc: &mut Document, at| super::thinks::says(doc, at, nova, thing, &it.out, None)}</div>
                        } else if !it.out.is_empty() { <pre class="prints-out scrolls" tabindex="0" aria-label={NAME}>{&it.out}</pre> }
                    </div>
                }
            </div>
        );
        let lists = doc.query_all_in(self.at, ".prints-out").unwrap_or_default();
        self.ends = lists
            .into_iter()
            .map(|list| self.ends.iter().find(|it| it.0 == list).copied().unwrap_or((list, 0.0)))
            .collect();
    }
}
