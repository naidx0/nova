//! Where a coding thread runs (J7, after T3 Code's environment picker): the place on the line under the chat box opens
//! a menu of this computer and the person's linked ones. A pick is the thread's own pin (`Api::device_run_turn`), kept
//! with the thread and read back when it opens, so every turn goes there; this computer is the default.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, Context, SharedString, WeakEntity, Window};
use nova_data::seq_shell::peers::devices::DeviceList;
use nova_kit::overlays::{self, Lead, MenuEntry, MenuItem, Placement, Rect, Side};

use super::view::ThreadView;

pub const MENU: &str = "run-on";
pub const MENU_W: f32 = 232.0;
pub const LINK: &str = "Link a computer";
pub const OFFLINE: &str = "Offline";
/// A send with files while another computer is chosen: the paths mean nothing there.
pub const FILES_STAY: &str = "Files stay on this computer. Send the words alone, or run it here.";

/// One computer the menu offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// The linked computer's key; empty for this one.
    pub key: String,
    pub name: SharedString,
    pub this: bool,
    pub online: bool,
}

/// This computer first, then the person's linked ones. A computer still waiting for its yes is not a place yet.
pub fn choices(list: &DeviceList) -> Vec<Choice> {
    let mut out = vec![Choice { key: String::new(), name: here().into(), this: true, online: true }];
    out.extend(
        list.devices
            .iter()
            .filter(|d| !d.this && !d.key.is_empty() && d.pair_number.is_none())
            .map(|d| Choice { key: d.key.clone(), name: d.name.clone().into(), this: false, online: d.online }),
    );
    out
}

/// This computer's row, the line's own words for it.
pub fn here() -> &'static str {
    crate::pages::surfaces::origin::Origin::default().place()
}

/// The sample's computers: this one, one that is on and one that is not.
pub fn sample() -> Vec<Choice> {
    vec![
        Choice { key: String::new(), name: here().into(), this: true, online: true },
        Choice { key: "studio".into(), name: "Studio".into(), this: false, online: true },
        Choice { key: "home-pc".into(), name: "Home PC".into(), this: false, online: false },
    ]
}

static STAGED: AtomicBool = AtomicBool::new(false);

/// 201w: the scene opens the menu once the place has been drawn.
pub fn stage(open: bool) {
    STAGED.store(open, Ordering::Relaxed);
}

pub(super) fn take_staged() -> bool {
    STAGED.swap(false, Ordering::Relaxed)
}

pub(super) fn staged() -> bool {
    STAGED.load(Ordering::Relaxed)
}

/// The menu's rows: a check on the chosen computer, "Offline" on one that cannot take a session now (no pick), and
/// the way to link another.
pub fn entries(all: &[Choice], chosen: Option<&str>, view: WeakEntity<ThreadView>) -> Vec<MenuEntry> {
    let mut rows: Vec<MenuEntry> = all
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let on = if c.this { chosen.is_none() } else { chosen == Some(c.key.as_str()) };
            let mut item = MenuItem::new(format!("{i}"), Lead::Icon(if on { "check" } else { "laptop" }), c.name.clone());
            if !c.online {
                return MenuEntry::Item(item.hint(OFFLINE));
            }
            let (view, to) = (view.clone(), (!c.this).then(|| (c.key.clone(), c.name.clone())));
            item = item.on_select(move |_, cx| {
                if let Some(v) = view.upgrade() {
                    v.update(cx, |v, cx| v.set_run_on(to.clone(), cx));
                }
            });
            MenuEntry::Item(item)
        })
        .collect();
    rows.push(MenuEntry::Divider);
    rows.push(MenuEntry::Item(MenuItem::new("link", Lead::Icon("plus"), LINK).on_select(|w, cx| {
        crate::pages::settings::navigate(nova_shell::Route::SettingsPage("devices".into()), w, cx);
    })));
    rows
}

impl ThreadView {
    /// The computers this thread can run a session on: the person's linked ones on their data, the sample's off it.
    pub(super) fn run_choices(&self, cx: &App) -> Vec<Choice> {
        match nova_data::api(cx) {
            Some(api) => {
                let all = api.devices_list().map(|l| choices(&l)).unwrap_or_else(|_| choices(&DeviceList { devices: vec![], waiting: vec![], confirm: vec![], ended: vec![], ended_there: vec![] }));
                // A computer switched off in Settings, Devices takes no asks, so it is not offered.
                let s = api.store.lock().unwrap();
                all.into_iter().filter(|c| c.this || !nova_data::sequence_core::settings::device_off(&s, &c.key)).collect()
            }
            None => sample(),
        }
    }

    /// The place for `view`, this view's own handle, from anywhere it is drawn (its Details pane too).
    pub(super) fn place_for(&self, view: gpui::WeakEntity<Self>) -> crate::pages::surfaces::origin::Place {
        crate::pages::surfaces::origin::Place {
            name: self.run_on.as_ref().map(|r| r.1.clone()),
            slot: self.run_slot.clone(),
            open: std::rc::Rc::new(move |anchor, window, cx| {
                if let Some(v) = view.upgrade() {
                    v.update(cx, |v, cx| v.open_run_on(anchor, window, cx));
                }
            }),
        }
    }

    /// The menu over the place: the line sits at the window's foot, so it opens upward from the place's left edge.
    pub fn open_run_on(&mut self, anchor: Rect, window: &mut Window, cx: &mut Context<Self>) {
        let all = self.run_choices(cx);
        let rows = entries(&all, self.run_on.as_ref().map(|r| r.0.as_str()), cx.entity().downgrade());
        let place = Placement::new(Side::Top, overlays::Align::Start).gap(4.0);
        overlays::open_menu(MENU, anchor, place, MENU_W, rows, None, None, window, cx);
    }

    /// Choose where this thread runs: a linked computer (its key and name), or `None` for this one. A thread that
    /// exists keeps the pick as its pin; a refused one stays where it was and says why.
    pub fn set_run_on(&mut self, to: Option<(String, SharedString)>, cx: &mut Context<Self>) {
        if self.run_on.as_ref().map(|r| &r.0) == to.as_ref().map(|r| &r.0) {
            return;
        }
        if let (Some(id), Some(api)) = (self.real_thread(), Self::api(cx)) {
            if let Err(why) = api.device_run_turn(to.as_ref().map(|r| r.0.clone()).unwrap_or_default(), id) {
                return overlays::toast(overlays::Toast::error(why), cx);
            }
            super::obs::forget(id);
        }
        self.run_on = to;
        // The agent's mode is this computer's: away it is not said, back here it is read again.
        let mode = super::agent_menu::opened_mode(&self.model, self.run_on.is_some(), cx);
        self.composer.update(cx, |c, cx| c.set_agent_mode_of(mode, cx));
        cx.notify();
    }

    /// The scene's menu, opened once the place has a rect.
    pub(super) fn open_staged_run_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !staged() {
            return;
        }
        let Some(anchor) = self.run_slot.rect(cx) else { return };
        if take_staged() {
            let me = cx.entity();
            window.defer(cx, move |window, cx| me.update(cx, |v, cx| v.open_run_on(anchor, window, cx)));
        }
    }

    /// A send while a linked computer is chosen. Before the thread exists its pin is written as it is made
    /// (`create_thread_on`), and after that the pin routes the turn there, so this is a plain send. Files are refused, and the
    /// words go back in the box, because the paths mean nothing there.
    pub(super) fn start_session_on(&mut self, _key: String, _name: SharedString, text: String, files: bool, cx: &mut Context<Self>) {
        if files {
            self.composer.update(cx, |c, cx| c.set_text(&text, cx));
            self.write_draft(cx);
            return overlays::toast(overlays::Toast::error(FILES_STAY), cx);
        }
        self.real_send(text, vec![], cx)
    }

}

/// The computer a stored thread is pinned to, by key and name; `None` runs here.
pub fn pinned(api: &nova_data::Api, id: i64) -> Option<(String, SharedString)> {
    match api.run_route(id) {
        nova_data::seq_shell::peers::devices::RunRoute::Device(t) => {
            let t = *t;
            let d = t.device?;
            let name = if d.name.is_empty() { t.name } else { d.name };
            Some((d.key, name.into()))
        }
        _ => None,
    }
}

#[cfg(test)]
impl ThreadView {
    /// The place on the line under the chat box, as a control.
    pub(super) fn place(&self, cx: &mut Context<Self>) -> crate::pages::surfaces::origin::Place {
        self.place_for(cx.entity().downgrade())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{div, AppContext as _, Entity, IntoElement, ParentElement, Render, Styled, TestAppContext, VisualTestContext};
    use nova_data::seq_shell::peers::devices::DeviceRow;
    use nova_kit::controls::ComposerEvent;

    struct Root(Entity<ThreadView>);
    impl Render for Root {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().relative().child(self.0.clone()).child(overlays::layer(cx))
        }
    }

    fn frames(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
    }

    /// Draws until every named element is on screen: a menu's rows can land a few frames after the draw request on a
    /// loaded machine, so wait on the rows themselves, not on a fixed frame count. False when 200 draws go by.
    fn until_drawn(cx: &mut VisualTestContext, ids: &[&'static str]) -> bool {
        for _ in 0..200 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
            if ids.iter().all(|id| cx.debug_bounds(id).is_some()) {
                return true;
            }
        }
        false
    }

    /// On the person's data: the place under a coding thread's chat box opens the menu (this computer, and the way to
    /// link one, when none is linked). Contract change (slice 3, Nov 23 2026): a pick is the thread's pin, no longer a
    /// side session at send, so a computer the back end does not know is refused at the pick: it says why once and
    /// the thread stays here, with no line and no session.
    #[gpui::test]
    fn the_place_opens_the_menu_and_an_unknown_computer_is_refused_at_the_pick(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(nova_data::testing::boot_temp("j7-run-on"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "go").unwrap();
            t
        };
        let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| coding(t, cx))));
        let view = root.read_with(cx, |r, _| r.0.clone());
        frames(cx);
        // Contract change (reversing the Fable decision of Nov 23; one strip): a started thread
        // on this computer has no computer and no project tile under its box; the place's menu still opens from where
        // it is offered.
        assert!(cx.debug_bounds("strip-computer").is_none() && cx.debug_bounds("strip-folder-tile").is_none(), "no Local chip, no project tile");
        let open = view.update(cx, |v, cx| v.place(cx).open.clone());
        cx.update(|w, cx| open(overlays::Rect { x: 100., y: 600., w: 28., h: 28. }, w, cx));
        assert!(until_drawn(cx, &["run-on-0", "run-on-link"]), "this computer, and the way to link one");
        assert!(cx.update(|_, cx| overlays::is_open(MENU, cx)), "the place opens its menu");
        assert!(cx.debug_bounds("run-on-1").is_none(), "no linked computer, no row for one");
        cx.update(overlays::close_all);
        cx.update(|_, cx| overlays::settle(cx));

        let before = api.store.lock().unwrap().messages(t, 0, 1000).unwrap().len();
        view.update(cx, |v, cx| v.set_run_on(Some(("f".repeat(64), "Studio".into())), cx));
        let said = cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        assert_eq!(said.len(), 1, "one line says why: {said:?}");
        assert!(view.read_with(cx, |v, _| v.run_on.is_none()), "the thread stays on this computer");
        assert!(pinned(&api, t).is_none(), "and no pin was written");
        let s = api.store.lock().unwrap();
        assert_eq!(s.messages(t, 0, 1000).unwrap().len(), before, "the thread got no line");
        assert!(s.threads().unwrap().iter().all(|x| x.parent_id != Some(t)), "and no session was made");
    }

    fn coding(t: i64, cx: &mut Context<ThreadView>) -> ThreadView {
        let mut v = ThreadView::new(super::super::data::source(cx).thread(&crate::real::thread_key(t)), cx);
        v.coding = true;
        v.origin = Some(crate::pages::surfaces::origin::Origin { folder: Some(("site".into(), "/tmp/site".into())), ..Default::default() });
        v
    }

    fn pair_studio(api: &nova_data::Api) -> String {
        let key = "ab".repeat(32);
        let t: nova_data::sequence_core::teammates::Teammate =
            serde_json::from_value(serde_json::json!({ "id": "studio", "name": "Studio Pilot", "agent": "claude", "device": { "key": key, "name": "Studio" } })).unwrap();
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        key
    }

    /// Slice 3 (a clear way to tell which machine a thread runs on): picking a linked
    /// computer in a thread pins the thread there, the pin the back end routes every turn on, with no side session; the
    /// thread opens on it again; a send with files is refused while it is pinned; and picking this computer unpins it.
    #[gpui::test]
    fn a_pick_pins_the_thread_and_it_opens_on_that_computer_again(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(nova_data::testing::boot_temp("j7-run-on-pin"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let key = pair_studio(&api);
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "go").unwrap();
            t
        };
        let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| coding(t, cx))));
        let view = root.read_with(cx, |r, _| r.0.clone());
        frames(cx);
        view.update(cx, |v, cx| v.set_run_on(Some((key.clone(), "Studio".into())), cx));
        assert_eq!(pinned(&api, t), Some((key.clone(), "Studio".into())), "the pick is the thread's pin");
        {
            let s = api.store.lock().unwrap();
            assert!(s.messages(t, 0, 1000).unwrap().iter().any(|m| m.body == "Running on Studio"), "the thread says where it runs");
            assert!(s.threads().unwrap().iter().all(|x| x.parent_id != Some(t)), "no side session");
        }
        let again = cx.update(|_, cx| cx.new(|cx| coding(t, cx)));
        assert_eq!(again.read_with(cx, |v, _| v.run_on.clone()), Some((key.clone(), "Studio".into())), "reopened, it is on Studio");

        view.update(cx, |v, cx| v.on_composer(&ComposerEvent::Send { text: "look at this".into(), attachments: vec![nova_kit::controls::composer::Attachment { name: "a.rs".into(), path: Some("/tmp/site/a.rs".into()) }] }, cx));
        let said = cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        assert_eq!(said, vec![FILES_STAY.to_string()], "files stay here");

        view.update(cx, |v, cx| v.set_run_on(None, cx));
        assert!(pinned(&api, t).is_none(), "this computer again: the pin is cleared");
    }

    /// The agent's mode is this computer's: moving the thread to a linked computer takes it off the chip, and back here
    /// it is read again.
    #[gpui::test]
    fn moving_the_thread_takes_this_computers_mode_away_and_back_reads_it(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(nova_data::testing::boot_temp("j7-run-on-mode"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let key = pair_studio(&api);
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "gemini", None).unwrap();
            s.add_message(t, "user", "text", "go").unwrap();
            s.agent_mode_note(t, "gemini", "architect", Some("Architect")).unwrap();
            t
        };
        let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| coding(t, cx))));
        let view = root.read_with(cx, |r, _| r.0.clone());
        frames(cx);
        let mode = |cx: &mut gpui::VisualTestContext| view.read_with(cx, |v, cx| v.composer.read(cx).agent_mode().map(|m| m.to_string()));
        assert_eq!(mode(cx).as_deref(), Some("Architect"), "control: here");
        view.update(cx, |v, cx| v.set_run_on(Some((key.clone(), "Studio".into())), cx));
        assert_eq!(mode(cx), None, "on Studio, this computer's mode is not said");
        view.update(cx, |v, cx| v.set_run_on(None, cx));
        assert_eq!(mode(cx).as_deref(), Some("Architect"), "back here, read again");
    }

    /// A New thread sent while a linked computer is chosen is made pinned there, and a thread is not a channel: its
    /// box says "Message <title>", never "#"; a channel keeps its "#".
    #[gpui::test]
    fn a_new_thread_takes_the_chosen_computer_and_no_hash(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(nova_data::testing::boot_temp("j7-run-on-new"), cx);
            crate::chat::real::add_test_provider(cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let key = pair_studio(&api);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(super::super::data::source(cx).thread("new"), cx));
        let send = |view: &Entity<ThreadView>, words: &str, cx: &mut VisualTestContext| {
            let composer = view.read_with(cx, |v, _| v.composer.clone());
            composer.update(cx, |c, cx| {
                c.set_text(words, cx);
                c.send(cx);
            });
            cx.run_until_parked();
        };
        view.update(cx, |v, cx| {
            v.set_new_kind(super::super::add::NewKind::Chat, cx);
            v.set_run_on(Some((key.clone(), "Studio".into())), cx);
        });
        // A loaded machine: the back end's runtime takes the turn only after the view has settled.
        let held = nova_data::testing::hold_runtime();
        send(&view, "Signup page", cx);
        let id = view.read_with(cx, |v, _| v.real_thread()).expect("a thread");
        assert_eq!(pinned(&api, id).map(|p| p.0), Some(key), "made on Studio, before its turn could start");
        // Its turn goes to Studio (here refused, peer chats being off in this test), never the
        // chat's local run on this computer's folder. The answer comes back from that runtime, which
        // `run_until_parked` does not wait for: wait for the turn to end.
        drop(held);
        until_turn_ends(&view, cx);
        let items = view.read_with(cx, |v, _| format!("{:?}", v.model.items));
        assert!(items.contains("Peer chats are not running on this computer."), "the turn ran here: {items}");
        let said = view.read_with(cx, |v, _| v.model.placeholder.to_string());
        assert!(!said.contains('#'), "a thread is not a channel: {said}");

        let (channel, cx) = cx.add_window_view(|_, cx| ThreadView::new(super::super::data::source(cx).thread("new"), cx));
        channel.update(cx, |v, cx| v.set_new_kind(super::super::add::NewKind::Channel, cx));
        send(&channel, "launch", cx);
        assert!(channel.read_with(cx, |v, _| v.model.placeholder.starts_with("Message #")), "a channel keeps its #");
    }

    /// A turn sent to Studio still said "Pilots can't use Sequence's tools: seqd is missing next to
    /// the app", which is about this computer's app. The line is for a turn that runs here; a turn on a linked computer
    /// never says it. Control: the same missing program, and the line is due on this computer.
    #[gpui::test]
    fn a_turn_on_another_computer_never_says_this_ones_tools_are_missing(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let dir = nova_data::testing::TestDir::new("run-on-seqd");
        let missing = dir.join("gone").join("seqd");
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(nova_data::testing::boot_fakes_seqd("run-on-seqd", missing.clone()), cx);
            crate::chat::real::add_test_provider(cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let line = super::super::real::tools_missing_on(&api).expect("control: this computer's seqd is missing");
        let key = pair_studio(&api);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(super::super::data::source(cx).thread("new"), cx));
        view.update(cx, |v, cx| {
            v.set_new_kind(super::super::add::NewKind::Chat, cx);
            v.set_run_on(Some((key.clone(), "Studio".into())), cx);
        });
        let held = nova_data::testing::hold_runtime();
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("Signup page", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        let id = view.read_with(cx, |v, _| v.real_thread()).expect("a thread");
        assert_eq!(pinned(&api, id).map(|p| p.0), Some(key), "control: the turn goes to Studio");
        drop(held);
        until_turn_ends(&view, cx);
        let said = view.read_with(cx, |v, _| v.model.items.iter().any(|i| matches!(i, crate::chat::data::Item::System(t) if *t == line)));
        assert!(!said, "a turn on Studio said this computer's tools are missing");
    }

    /// Parks until the view's turn has ended (the scheduler's own 15 s park guard fails a run that never answers).
    fn until_turn_ends(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
        while view.read_with(cx, |v, _| v.running()) {
            let next = view.next_notification(std::time::Duration::ZERO, cx);
            cx.foreground_executor().block_test(next);
        }
    }

    fn device(key: &str, name: &str, this: bool, online: bool, waiting: bool) -> DeviceRow {
        DeviceRow { key: key.into(), name: name.into(), this, online, seen_at: None, path: None, memory: None, synced_at: None, folder: None, pair_number: waiting.then(|| "12 34".into()), agents: vec![], remote: false, account: false, form: None }
    }

    #[test]
    fn the_menu_offers_this_computer_and_the_linked_ones_only() {
        let list = DeviceList {
            devices: vec![device("", "Ana's Mac", true, true, false), device("k1", "Studio", false, true, false), device("k2", "Home PC", false, false, false), device("k3", "New laptop", false, true, true)],
            waiting: vec![],
            confirm: vec![],
            ended: vec![],
            ended_there: vec![],
        };
        let got: Vec<(String, String, bool)> = choices(&list).into_iter().map(|c| (c.key, c.name.to_string(), c.online)).collect();
        assert_eq!(
            got,
            [(String::new(), "This computer".to_string(), true), ("k1".into(), "Studio".into(), true), ("k2".into(), "Home PC".into(), false)],
            "this computer first, in the line's own words; a computer waiting for its yes is not offered"
        );
    }

    fn rows(chosen: Option<&str>) -> Vec<(String, Option<String>, bool)> {
        entries(&sample(), chosen, WeakEntity::new_invalid())
            .into_iter()
            .filter_map(|e| match e {
                MenuEntry::Item(it) => Some((format!("{:?} {}", it.lead, it.text), it.hint.map(|h| h.to_string()), it.on_select.is_some())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_chosen_computer_carries_the_check_and_an_offline_one_cannot_be_picked() {
        let here = rows(None);
        assert_eq!(here[0], ("Icon(\"check\") This computer".into(), None, true));
        assert_eq!(here[1], ("Icon(\"laptop\") Studio".into(), None, true));
        assert_eq!(here[2], ("Icon(\"laptop\") Home PC".into(), Some(OFFLINE.into()), false), "offline: said, and no pick");
        assert_eq!(here[3], (format!("Icon(\"plus\") {LINK}"), None, true));
        let away = rows(Some("studio"));
        assert_eq!((away[0].0.as_str(), away[1].0.as_str()), ("Icon(\"laptop\") This computer", "Icon(\"check\") Studio"), "one check, on the chosen one");
    }
}
