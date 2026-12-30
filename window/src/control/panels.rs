//! What Nova knows, at a look: a panel for each thing it is about, with its sign, what is used most of it, how much there is,
//! and how much sessions were given of it day by day. One of them opens over the page.

use nova_desk::Desk;
use nova_desk::panels::{DAYS, Panel};
use nova_desk::whence::{Known, WAITS_WHY};
use nova_model::MemoryId;
use stencil_ui::{Document, NodeId, ui};

use super::{Page, change, memory};
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

/// More than that no panel has room for.
const ROOM: usize = 4;
/// So many projects are told apart by their colour.
const COLOURS: usize = 6;

fn kind(of: &Known, nth: usize) -> String {
    match of {
        Known::Waits => "of-waits".into(),
        Known::New => "of-new".into(),
        Known::You => "of-you".into(),
        Known::Project(_) => format!("of-{}", nth % COLOURS),
    }
}

fn sign(doc: &mut Document, at: NodeId, of: &Known) -> NodeId {
    let icon = match of {
        Known::Waits => Some(Icon::Asks),
        Known::New => Some(Icon::Spark),
        Known::You => Some(Icon::Person),
        Known::Project(_) => None,
    };
    let first: String =
        of.name().chars().find(|it| it.is_alphanumeric()).into_iter().flat_map(char::to_uppercase).collect();
    ui!(retain doc, at => <span class="panel-sign" aria-hidden="true">if let Some(icon) = icon { <i:{icon}/> } else { <b>{&first}</b> }</span>)
}

fn many(many: usize) -> String {
    format!("{many} {}", if many == 1 { "sentence" } else { "sentences" })
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let all = nova.desk.panels();
    ui!(retain doc, at =>
        <div class="knows-panels">
            for (n, it) in all.iter().enumerate(), key = it.of.name().to_owned() { <div class={format!("panel-place {}", kind(&it.of, it.nth))}>{|doc: &mut Document, at| one(doc, at, nova, n, it)}</div> }
        </div>
    )
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, n: usize, it: &Panel) -> NodeId {
    let of = it.of.clone();
    let most = it.days.iter().copied().max().unwrap_or_default();
    ui!(retain doc, at =>
        <button id={format!("panel-{n}")} class="knows-panel" aria-label={format!("{}, {}", it.of.name(), many(it.rows.len()))}
            on:click={press(move |n| opens(n, of.clone()))}>
            <span class="panel-top">{|doc: &mut Document, at| sign(doc, at, &it.of)}<span class="panel-name fades">{it.of.name()}</span><span class="panel-many digits">{it.rows.len().to_string()}</span></span>
            <span class="panel-says">
                for id in it.rows.iter().take(ROOM), key = id.to_string() { <span>{nova.desk.sentence_of(*id).map_or(String::new(), |it| it.text.clone())}if matches!(it.of, Known::New | Known::Waits) { <em>{whence(&nova.desk, *id)}</em> }</span> }
            </span>
            if most > 0 { <span class="panel-days" aria-hidden="true" title={format!("Given to sessions {} times in four weeks", it.days.iter().sum::<u64>())}>for day in 0..DAYS, key = day { <i style={format!("height: {:.0}%", 8.0 + 92.0 * (it.days[day] as f64 / most as f64).sqrt())} class:none={it.days[day] == 0}></i> }</span> }
        </button>
    )
}

pub fn opens(nova: &mut Nova, of: Known) {
    change(nova, |page, _| {
        page.shuts();
        page.panel = Some(of.clone());
    });
}

fn closes(nova: &mut Nova) {
    change(nova, |page, _| {
        page.shuts();
        page.panel = None;
    });
}

/// Where a new one comes from, without who had it last.
fn whence(d: &Desk, id: MemoryId) -> String {
    let Some(it) = d.sentence_of(id) else { return String::new() };
    let project = it.folder.as_deref().map(|folder| d.project_name(folder));
    let line: Vec<_> = d.whence(&it, project).iter().map(|it| it.says(d.now(), super::wall())).collect();
    line.into_iter().take_while(|it| it != ".").collect()
}

pub fn opened(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, of: &Known) -> NodeId {
    let all = nova.desk.panels();
    let nth = all.iter().find(|it| it.of == *of).map_or(0, |it| it.nth);
    let rows = all.iter().find(|it| it.of == *of).map_or(0, |it| it.rows.len());
    ui!(retain doc, at =>
        <section class={format!("panel-open {}", kind(of, nth))} aria-label={of.name().to_owned()}>
            <button id="panel-back" class="act bare" aria-label={format!("Back from {}", of.name())} on:click={press(closes)}><i:arrow-left/>"All"</button>
            <div class="knows-page"><div class="panel-top">{|doc: &mut Document, at| sign(doc, at, of)}<h3 class="knows-head fades">{of.name()}</h3><span class="panel-many digits">{rows.to_string()}</span></div>
                if *of == Known::Waits { <p class="knows-why">{WAITS_WHY}</p> }
                {|doc: &mut Document, at| memory::rows(doc, at, nova, page)}</div>
        </section>
    )
}
