//! The ticket board beside a chat (docs/sidebar-clean-plan.md slice 2; owner, Nov 20 2026: "mission control with like
//! the view board is something you can load in a channel ... or pull in a pilot system"). Board in a channel's or a
//! Pilot's Details opens it as a pane: the board's five stations as groups, a ticket a row. Beside a Pilot's DM it
//! lists that Pilot's tickets; beside a channel whose project has a board, that board; beside any other chat, every
//! ticket. It reads its rows again whenever the board is read again. A row opens its ticket.

use gpui::{div, AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_12, sp_8};
use nova_kit::{u, ActiveTheme};

use super::details::{group, row, section, ROW_H};
use super::side::{Pane, Side};
use super::data::ThreadModel;
use super::view::ThreadView;
use crate::pages::factory::data::{columns, Ticket, Worker};
use crate::pages::home::ui::Who;

/// Its width before it is dragged: Details' own.
pub const PANE_W: f32 = super::details::PANE_W;

/// What the pane lists: a Pilot's tickets (by its teammate id on the person's data, else by name), one project's board,
/// or every ticket.
#[derive(Clone, Debug, PartialEq)]
pub enum Scope {
    Pilot { name: SharedString, id: Option<String> },
    Project { id: String, name: SharedString },
    All,
}

/// The pane's scope beside chat `m`: its Pilot beside a DM; beside a channel whose sidebar row names a project with a
/// board of the same name, that board; else every ticket.
pub fn scope_of(m: &ThreadModel, window: &Window, cx: &mut App) -> Scope {
    if m.pilot.is_some() {
        return Scope::Pilot { name: m.name.clone(), id: m.real.as_ref().and_then(|r| r.teammate.clone()) };
    }
    let project = window.root::<crate::Nova>().flatten().and_then(|n| {
        n.read(cx).model.sections.iter().flat_map(|s| &s.channels).find(|c| c.key == m.key).and_then(|c| c.project.clone())
    });
    let boards = crate::pages::factory::state(cx).projects;
    match project.and_then(|p| boards.into_iter().find(|(_, name)| name.as_str() == &*p)) {
        Some((id, name)) => Scope::Project { id, name: name.into() },
        None => Scope::All,
    }
}

/// The tickets of `all` that `scope` lists.
pub fn tickets(scope: &Scope, all: &[Ticket]) -> Vec<Ticket> {
    all.iter()
        .filter(|t| match (scope, &t.worker) {
            (Scope::Pilot { id: Some(id), .. }, Worker::Pilot(Who::Mate(m))) => &*m.id == id.as_str(),
            (Scope::Pilot { name, .. }, Worker::Pilot(w)) => w.name() == *name,
            (Scope::Pilot { .. }, Worker::Model(_)) => false,
            _ => true,
        })
        .cloned()
        .collect()
}

/// The pane's rows, and the board read they came from: when the board is read again (a ticket moved, a run ended)
/// the pane reads its rows again.
#[derive(Clone)]
pub struct Board {
    pub scope: Scope,
    pub tickets: Vec<Ticket>,
    pub epoch: u64,
}

impl Board {
    pub fn read(scope: Scope, cx: &mut App) -> Self {
        let project = match &scope {
            Scope::Project { id, .. } => Some(id.clone()),
            _ => None,
        };
        let all = crate::pages::factory::tickets_in(project.as_deref(), cx);
        Self { tickets: tickets(&scope, &all), scope, epoch: crate::pages::factory::epoch(cx) }
    }
}

pub fn pane(v: &ThreadView, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Option<Pane> {
    let board = v.board.clone()?;
    // Read again after the board was: shown now, kept for the next frame.
    let board = if board.epoch != crate::pages::factory::epoch(cx) {
        let fresh = Board::read(board.scope.clone(), cx);
        let (keep, host) = (fresh.clone(), view.clone());
        cx.defer(move |cx| host.update(cx, |v, _| v.board = Some(keep)));
        fresh
    } else {
        board
    };
    let host = view.clone();
    let sub: SharedString = match &board.scope {
        Scope::Pilot { name, .. } => format!("{name}'s tickets").into(),
        Scope::Project { name, .. } => name.clone(),
        Scope::All => "All projects".into(),
    };
    let head = super::side::head("mission-control", "Board".into(), Some(sub), vec![], "board-close", move |_, cx| host.update(cx, |v, cx| v.close_side(Side::Board, cx)), window, cx);
    Some(Pane { head, body: body(&board.tickets, cx) })
}

fn body(shown: &[Ticket], cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let mut list = div().flex().flex_col().gap(u(sp_8)).px(u(sp_8)).pt(u(sp_8)).pb(u(sp_12));
    // No tickets: the pane shows nothing under its head; "No tickets yet" was filler.
    for (col, rows) in columns(shown) {
        if rows.is_empty() {
            continue;
        }
        let mut g = group(cx);
        for (i, tk) in rows.iter().enumerate() {
            let id = tk.id;
            g = g.child(
                row(format!("board-pane-ticket-{id}"), i == 0, cx)
                    .id(gpui::ElementId::NamedInteger("board-pane-ticket".into(), id as u64))
                    .h(u(ROW_H))
                    .cursor_pointer()
                    .hover(|d| d.bg(t.hover))
                    .on_click(move |_, window, cx| crate::pages::factory::open(id, window, cx))
                    .child(label(tk.title.clone(), Role::SECONDARY, t.text1).flex_1().min_w_0().whitespace_nowrap().text_ellipsis().overflow_hidden())
                    .child(label(tk.worker.words(), Role::CAPTION, t.text3).flex_none()),
            );
        }
        list = list.child(section(col.title(), g.debug_selector(move || format!("board-pane-{}", col.title().to_lowercase())), cx));
    }
    div().id("board-pane").debug_selector(|| "board-pane".into()).size_full().overflow_y_scroll().child(list).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Beside a Pilot's DM the pane lists that Pilot's tickets only, matched by its teammate id on the person's data;
    /// a project's pane and any other chat's list what they are given.
    #[test]
    fn a_pilots_pane_lists_its_own_tickets_and_a_channels_lists_all() {
        let all = crate::pages::factory::FactoryState::default().tickets;
        let named: Vec<String> = all.iter().filter_map(|t| match &t.worker { Worker::Pilot(w) => Some(w.name().to_string()), _ => None }).collect();
        let pilot = named.first().expect("control: a sample ticket a Pilot works").clone();
        let mine = tickets(&Scope::Pilot { name: pilot.clone().into(), id: None }, &all);
        assert!(!mine.is_empty() && mine.len() < all.len(), "a strict part of the board: {} of {}", mine.len(), all.len());
        assert!(mine.iter().all(|t| t.worker.words() == format!("Pilot {pilot}")), "only {pilot}'s");
        assert_eq!(tickets(&Scope::All, &all).len(), all.len(), "a channel's pane lists the whole board");
        assert!(tickets(&Scope::Pilot { name: "Nobody".into(), id: None }, &all).is_empty(), "a Pilot with no tickets lists none");
        // On the person's data a Pilot is matched by its id, not its name: two Pilots may share one.
        let mate = |id: &str| {
            let mut t = all[0].clone();
            t.worker = Worker::Pilot(Who::Mate(crate::pages::home::ui::Mate { id: id.to_string().into(), name: "Ada".into(), spec: nova_kit::marks::MarkSpec::from_seed(1) }));
            t
        };
        let two = [mate("m1"), mate("m2")];
        let by_id = tickets(&Scope::Pilot { name: "Ada".into(), id: Some("m2".into()) }, &two);
        assert_eq!(by_id.len(), 1, "only m2's");
        assert!(matches!(&by_id[0].worker, Worker::Pilot(Who::Mate(m)) if &*m.id == "m2"));
    }

    /// Scene 223 stages Board pressed in the Lead's Details: the board and Details both stand beside the DM, the
    /// board newest on the right, listing the Lead's tickets.
    #[gpui::test]
    fn scene_223_draws_the_leads_board_beside_the_dm(cx: &mut gpui::TestAppContext) {
        use gpui::{px, size};
        cx.update(nova_kit::theme::init);
        crate::chat::stage(crate::chat::Moment::Board223);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(size(px(1500.), px(1400.)));
        vcx.run_until_parked();
        let board = vcx.debug_bounds("board-pane").expect("the board beside the DM");
        let details = vcx.debug_bounds("details-pane").expect("Details beside it");
        assert!(board.left() > details.left(), "the board opened last, so it stands on the right");
        let all = vcx.update(|_, cx| crate::pages::factory::state(cx).tickets);
        let first = tickets(&Scope::Pilot { name: "Lead".into(), id: None }, &all).into_iter().find(|t| t.column().is_some()).expect("a Lead ticket");
        assert!(vcx.debug_bounds(Box::leak(format!("board-pane-ticket-{}", first.id).into_boxed_str())).is_some(), "the Lead's ticket is a row");
    }

    /// Board in a Pilot's Details opens the board beside its DM, listing that Pilot's tickets on the board and no one
    /// else's; a row opens its ticket.
    #[gpui::test]
    fn board_in_a_pilots_details_opens_its_tickets_beside_the_dm(cx: &mut gpui::TestAppContext) {
        use gpui::{px, size, Modifiers};
        cx.update(nova_kit::theme::init);
        crate::chat::stage(crate::chat::Moment::Details107d);
        let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(size(px(1500.), px(1400.)));
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        let view = vcx.update(|_, cx| crate::chat::thread("dm:Lead", cx));
        vcx.update(|_, cx| {
            view.update(cx, |v, cx| {
                if !v.details_open {
                    v.toggle_details(cx)
                }
            })
        });
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("board-pane").is_none(), "control: no board before Board is pressed");
        let open = vcx.debug_bounds("details-board").expect("Board in the Pilot's Details");
        vcx.simulate_click(open.center(), Modifiers::none());
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("board-pane").is_some(), "the board stands beside the DM");
        assert!(vcx.debug_bounds("details-pane").is_some(), "Details stays open beside it");

        let all = vcx.update(|_, cx| crate::pages::factory::state(cx).tickets);
        let mine: Vec<i64> = tickets(&Scope::Pilot { name: "Lead".into(), id: None }, &all).iter().filter(|t| t.column().is_some()).map(|t| t.id).collect();
        assert!(!mine.is_empty() && mine.len() < all.len(), "control: Lead has some of the board's tickets, not all");
        let row = |vcx: &mut gpui::VisualTestContext, id: i64| vcx.debug_bounds(Box::leak(format!("board-pane-ticket-{id}").into_boxed_str()));
        for t in &all {
            assert_eq!(row(vcx, t.id).is_some(), mine.contains(&t.id), "ticket {} ({}) listed only when it is Lead's", t.id, t.worker.words());
        }
        let first = row(vcx, mine[0]).expect("Lead's first ticket");
        vcx.simulate_click(first.center(), Modifiers::none());
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        assert_eq!(nova.read_with(vcx, |n, _| n.route.clone()), nova_shell::Route::Factory, "the row opens the ticket page");
        assert_eq!(vcx.update(|_, cx| crate::pages::factory::state(cx).view), crate::pages::factory::View::Ticket(mine[0]));
    }

    /// Beside a channel whose project has a board the pane lists that board's tickets only; a ticket that leaves the
    /// board leaves the pane on its next frame.
    #[gpui::test]
    fn a_channels_board_is_its_projects_and_follows_the_board(cx: &mut gpui::TestAppContext) {
        use gpui::{px, size, Modifiers};
        cx.update(nova_kit::theme::init);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("site-launch".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(size(px(1500.), px(1400.)));
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        let view = vcx.update(|_, cx| crate::chat::thread("site-launch", cx));
        vcx.update(|_, cx| {
            view.update(cx, |v, cx| {
                if !v.details_open {
                    v.toggle_details(cx)
                }
            })
        });
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        let open = vcx.debug_bounds("details-board").expect("Board in the channel's Details");
        vcx.simulate_click(open.center(), Modifiers::none());
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("board-pane").is_some(), "the board stands beside the channel");
        let scope = vcx.update(|_, cx| view.read(cx).board.as_ref().map(|b| b.scope.clone()));
        assert_eq!(scope, Some(Scope::Project { id: "web".into(), name: "Website launch".into() }), "site-launch works in Website launch");

        let row = |vcx: &mut gpui::VisualTestContext, id: i64| vcx.debug_bounds(Box::leak(format!("board-pane-ticket-{id}").into_boxed_str()));
        let all: Vec<Ticket> = vcx.update(|_, cx| crate::pages::factory::state(cx).tickets).into_iter().filter(|t| t.column().is_some()).collect();
        let web: Vec<i64> = all.iter().filter(|t| crate::pages::factory::sample_project_of(t.id) == "web").map(|t| t.id).collect();
        assert!(web.len() > 1 && web.len() < all.len(), "control: the board holds both projects' tickets");
        for t in &all {
            assert_eq!(row(vcx, t.id).is_some(), web.contains(&t.id), "ticket {} listed only when it is Website launch's", t.id);
        }
        let gone = web[0];
        vcx.update(|w, cx| crate::pages::factory::update(w, cx, |s| s.tickets.retain(|t| t.id != gone)));
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        assert!(row(vcx, gone).is_none(), "a ticket that left the board left the pane");
        assert!(row(vcx, web[1]).is_some(), "the rest stay");
    }
}
