//! The tabs beside a session: the list of those that are open, when not all of them have room, and what can be done with one.

use nova_desk::{Show, View, words};
use nova_model::{Kind, ThingId};
use stencil_kit::MenuItem;
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::called;
use crate::areas::Area;
use crate::float::Under;
use crate::gives;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{item, opens, press};
use crate::start::Icon;
use crate::{pages, rove, top};

/// "12 pages", or "tabs" when they are of several kinds.
fn many(nova: &Nova, all: &[View]) -> String {
    let kind = |view: &View| match (view, view.thing().and_then(|it| nova.desk.thing(it)).map(|it| &it.kind)) {
        (View::Thing(_), Some(kind @ Kind::Page { .. })) if kind.file().is_some() => ("file", "files"),
        (View::Thing(_), Some(Kind::Page { .. })) => ("page", "pages"),
        (View::Thing(_), Some(Kind::Terminal { .. })) => ("terminal", "terminals"),
        _ => ("tab", "tabs"),
    };
    let first = all.first().map_or(("tab", "tabs"), kind);
    let (one, more) = if all.iter().all(|it| kind(it) == first) { first } else { ("tab", "tabs") };
    words::many(all.len(), one, more)
}

/// Closes these. Something that goes on in one of them keeps its tab, and that is said.
fn close(nova: &mut Nova, of: ThingId, keeps: &[View]) {
    let runs = |it: &View| nova.desk.runs_in(*it).is_some() || it.thing().is_some_and(|it| pages::goes_on(nova, it));
    let (keeps, all) = (keeps.to_vec(), nova.desk.tabs_beside(of));
    let (stay, go): (Vec<_>, Vec<_>) = all.into_iter().filter(|it| !keeps.contains(it)).partition(runs);
    let still = match stay.len() {
        0 => String::new(),
        1 => ". One is still running and stays open".into(),
        n => format!(". {n} are still running and stay open"),
    };
    let says = format!("{} closed{still}", many(nova, &go));
    if go.is_empty() {
        nova.tell(if stay.len() == 1 {
            "It's still running, so it stays open."
        } else {
            "They're still running, so they stay open."
        });
    } else if nova.act(|d| d.close_beside(of, &[keeps, stay].concat())) > 0 {
        nova.tell_undo(says, |n| n.act(|d| d.undo_close()));
    }
}

/// What the right button offers on a tab beside a session.
pub fn menu(nova: &mut Nova, view: View, of: ThingId, under: Under) {
    let others = nova.desk.tabs_beside(of).len() > 1;
    let given = gives::held_view(nova, view);
    let all: [Option<MenuItem>; 4] = [
        gives::offers(nova, given, under.clone()),
        Some(item(Icon::X, "Close", move |n| n.act_then_type(|d| d.shut_tool(view)))),
        others.then(|| item(Icon::X, "Close others", move |n| close(n, of, &[view]))),
        others.then(|| item(Icon::X, "Close all", move |n| close(n, of, &[]))),
    ];
    nova.menu(under, "Tab options", all.into_iter().flatten().collect());
}

pub fn open(nova: &mut Nova, of: ThingId, under: Under) {
    nova.sheet(under, "Open tabs", move |_, at, _| Box::new(List { at, of, begun: false }));
}

struct List {
    at: NodeId,
    of: ThingId,
    /// The keyboard is in it.
    begun: bool,
}

impl Area for List {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let about = |show: &Show| matches!(show, Show::Tabs | Show::List | Show::Thing(_));
        if self.begun && !news.any(about) && !news.own::<pages::Web>() {
            return;
        }
        let all = nova.desk.tabs_beside(self.of);
        let front =
            nova.desk.tab().map(|tab| tab.panes().iter().map(|it| it.view).collect::<Vec<_>>()).unwrap_or_default();
        let last = all.len() == 1;
        ui!(retain doc, self.at =>
            <div class="holds-list scrolls soft-end" on:keydown={|doc: &mut Document, ev: &mut Event| _ = rove::along(doc, ev, ev.current, ".holds-go", [&[Key::Up], &[Key::Down]])}>
                for view in all.iter().copied(), key = format!("{view:?}") {
                    <div class="holds-one">
                        <button class="row holds-go" class:on={front.contains(&view)} title={called(nova, view).into_owned()} on:click={opens(move |n| { n.shut(); n.act_then_type(|d| d.choose_tool(view)); })}>
                            {|doc: &mut Document, at| top::sign(doc, at, nova, view, false)}
                            <span class="fades">{called(nova, view).into_owned()}</span>
                        </button>
                        <button class="icon small" title="Close" aria-label={format!("Close {}", called(nova, view))} on:click={press(move |n| {
                            if last { n.shut(); }
                            n.act(|d| d.shut_tool(view));
                        })}><i:{Icon::X}/></button>
                    </div>
                }
            </div>
        );
        if !std::mem::replace(&mut self.begun, true)
            && let Some(first) = doc.query_all_in(self.at, ".holds-go").ok().and_then(|it| it.first().copied())
        {
            doc.focus(first);
        }
    }
}
