//! The icon of the place a thread runs on (owner, Nov 30 16:26 walk r6: "the icon shouldn't be a text block it should
//! be the environment it's running on always so you know the multiple environments you know exactly where it's running
//! set by an icon set for them in your actual environment setup"). Settings > Where and every thread row read a
//! computer's icon here, so a changed icon in Where changes the rows.
//!
//! Max, Dec 1: "not only can you change the icons, but you can also change obviously the name of the machines...
//! customize them however you want." A computer is a name and an icon, and this module is the one answer for both:
//! the sidebar's rows and their tips, Settings > Where (Devices), the thread header and the Run here and @ pickers
//! read [`Computer`] here, and [`edit`] is the one place both are changed.

use std::collections::HashMap;

use gpui::{div, App, AppContext, ElementId, Entity, Focusable, Global, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
pub use nova_data::seq_shell::peers::devices::{mac_form, this_form};
use nova_data::seq_shell::peers::devices::DeviceRow;
use nova_data::sequence_core::location::Location;
use nova_data::Api;
use nova_kit::controls::{dialog, TextField};
use nova_kit::overlays::{self, Overlay, Placement, Rect, Toast};
use nova_kit::theme::ActiveTheme;
use nova_kit::typeface::Role;
use nova_kit::units::u;

/// The icons a computer can wear, in the picker's order with each one's word: the icons.json Devices set the kit draws
/// (a desktop is the monitor; the kit draws no tower).
pub const FORMS: [(&str, &str); 7] = [("laptop", "Laptop"), ("monitor", "Desktop"), ("mac-mini", "Mini"), ("server", "Server"), ("phone", "Phone"), ("tablet", "Tablet"), ("cloud", "Cloud")];

/// A thread in a cloud sandbox.
pub const CLOUD: &str = "cloud";

/// The key this computer's own choice is kept under (a linked computer's is its device key).
pub const THIS: &str = "this";

fn kv_key(computer: &str) -> String {
    format!("computer_icon:{computer}")
}

/// The icon the person picked for `computer` in Settings > Where; `None` is Auto.
pub fn chosen(api: &Api, computer: &str) -> Option<&'static str> {
    let v = api.store.lock().ok()?.kv(&kv_key(computer)).ok().flatten()?;
    FORMS.iter().map(|f| f.0).find(|f| *f == v)
}

/// Keep `icon` for `computer` (`None` goes back to Auto); it survives a restart in the store.
pub fn choose(api: &Api, computer: &str, icon: Option<&str>) {
    let Ok(s) = api.store.lock() else { return };
    let _ = match icon.filter(|i| FORMS.iter().any(|f| f.0 == *i)) {
        Some(i) => s.set_kv(&kv_key(computer), i),
        None => s.delete_kv(&kv_key(computer)),
    };
    drop(s);
    // The sidebar reads it again, so every thread on that computer wears the new icon.
    api.events.emit("settings://changed", nova_data::serde_json::json!({ "key": "computer_icon" }));
}

/// One of [`FORMS`] by its word, else `None` (a word an older or newer computer sent that we do not draw).
pub fn form_word(form: &str) -> Option<&'static str> {
    FORMS.iter().map(|f| f.0).find(|f| *f == form)
}

/// The icon a computer wears when the person picked none (owner, walk r6: "auto-adds icons to certain devices"; Max,
/// Nov 30 23:53: "Make sure the environments and the computers you can connect have different icons"): this computer
/// asks the system, a server linked over SSH is a server, a linked computer is what it `form` told this one when it
/// joined, and only one that told nothing goes by its name.
pub fn auto(name: &str, remote: bool, this: bool, form: Option<&str>) -> &'static str {
    match (this, remote, form.and_then(form_word)) {
        (true, ..) => this_form(),
        (false, false, Some(told)) => told,
        _ => device_form(name, remote),
    }
}

/// The one answer: the person's pick, else Auto. `api` is `None` in the scenes' samples.
pub fn icon(api: Option<&Api>, key: &str, name: &str, remote: bool, this: bool, form: Option<&str>) -> &'static str {
    let key = if this { THIS } else { key };
    api.and_then(|a| chosen(a, key)).unwrap_or_else(|| auto(name, remote, this, form))
}

/// This computer's icon.
pub fn this_icon(api: Option<&Api>) -> &'static str {
    icon(api, THIS, nova_kit::platform::this_device(), false, true, None)
}

/// A computer as every surface names and draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Computer {
    /// [`THIS`], a linked computer's device key, or empty for the cloud (which is not edited).
    pub key: String,
    /// The person's label for it, else the name it gives itself (seq-shell's `device_list`).
    pub name: SharedString,
    /// The icon it wears: the person's pick, else [`auto`].
    pub icon: &'static str,
    /// What Auto gives it, the editor's first choice.
    pub auto: &'static str,
}

impl Computer {
    /// A row of the devices list as every surface shows it.
    pub fn of(api: Option<&Api>, d: &DeviceRow) -> Self {
        let auto = auto(&d.name, d.remote, d.this, d.form.as_deref());
        let icon = icon(api, &d.key, &d.name, d.remote, d.this, d.form.as_deref());
        Self { key: if d.this { THIS.into() } else { d.key.clone() }, name: d.name.clone().into(), icon, auto }
    }

    /// The cloud a sandboxed thread runs in.
    fn cloud() -> Self {
        Self { key: String::new(), name: "Cloud".into(), icon: CLOUD, auto: CLOUD }
    }

    /// This computer, or a linked one: what [`edit`] changes.
    pub fn editable(&self) -> bool {
        !self.key.is_empty()
    }
}

/// Every computer this one lists, this one first (a computer still comparing its pairing number is not one yet).
pub fn list(api: &Api) -> Vec<Computer> {
    api.devices_list().map(|l| l.devices.iter().filter(|d| d.pair_number.is_none()).map(|d| Computer::of(Some(api), d)).collect()).unwrap_or_default()
}

/// The computer whose device key is `key` (a Pilot row's), as Where shows it; one not listed keeps `name`, the name
/// the Pilot row was made with.
pub fn by_key(api: &Api, key: &str, name: &str) -> Computer {
    let row = api.devices_list().ok().and_then(|l| l.devices.into_iter().find(|d| d.key == key));
    row.map(|d| Computer::of(Some(api), &d)).unwrap_or_else(|| {
        let auto = device_form(name, false);
        Computer { key: key.to_string(), name: name.to_string().into(), icon: icon(Some(api), key, name, false, false, None), auto }
    })
}

/// This computer by its name and icon. `api` is `None` in the scenes' samples.
pub fn this(api: Option<&Api>) -> Computer {
    let row = api.and_then(|a| a.devices_list().ok()).and_then(|l| l.devices.into_iter().find(|d| d.this));
    row.map(|d| Computer::of(api, &d)).unwrap_or_else(|| Computer { key: THIS.into(), name: nova_kit::platform::this_device().into(), icon: this_icon(api), auto: this_form() })
}

/// Where a thread runs, as the pieces the store keeps: the linked computer it is pinned to (its key and name, and
/// `about` it: linked over SSH, and the form it told), else a cloud sandbox, else this computer.
pub fn place(api: Option<&Api>, linked: Option<(&str, &str)>, about: impl Fn(&str) -> (bool, Option<&'static str>), cloud: bool) -> &'static str {
    match linked {
        Some((key, name)) => {
            let (remote, form) = about(key);
            icon(api, key, name, remote, false, form)
        }
        None if cloud => CLOUD,
        None => this_icon(api),
    }
}

/// Every thread's computer, read once for the sidebar: this computer, and each thread that runs elsewhere.
pub struct Places {
    this: Computer,
    elsewhere: HashMap<i64, Computer>,
}

impl Places {
    /// `ids` are the threads to ask the store's location of; the threads pinned to a linked computer come from
    /// `thread_computers`, read only here.
    pub fn read(api: &Api, ids: impl IntoIterator<Item = i64>) -> Self {
        let computers = api.thread_computers().unwrap_or_default();
        let rows = api.devices_list().map(|l| l.devices).unwrap_or_default();
        let mut elsewhere = HashMap::new();
        if let Ok(s) = api.store.lock() {
            for id in ids {
                if s.session_location(id).ok().flatten() == Some(Location::Cloud) {
                    elsewhere.insert(id, Computer::cloud());
                }
            }
        }
        for (id, c) in computers {
            let shown = match rows.iter().find(|d| d.key == c.key) {
                Some(d) => Computer::of(Some(api), d),
                // A Pilot pinned to a computer no longer listed: its name as the Pilot row keeps it.
                None => {
                    let icon = place(Some(api), Some((&c.key, &c.name)), |_| (false, None), false);
                    Computer { key: c.key.clone(), name: c.name.clone().into(), icon, auto: device_form(&c.name, false) }
                }
            };
            elsewhere.insert(id, shown);
        }
        let this = rows.iter().find(|d| d.this).map(|d| Computer::of(Some(api), d)).unwrap_or_else(|| this(Some(api)));
        Self { this, elsewhere }
    }

    /// A thread's computer: where it runs if not here, else this computer.
    pub fn computer(&self, id: i64) -> &Computer {
        self.elsewhere.get(&id).unwrap_or(&self.this)
    }

    /// A thread's place icon.
    pub fn of(&self, id: i64) -> &'static str {
        self.computer(id).icon
    }

    /// The name of the linked computer a thread runs on; `None` on this computer or in the cloud.
    pub fn elsewhere(&self, id: i64) -> Option<SharedString> {
        self.elsewhere.get(&id).filter(|c| c.editable() && !c.name.is_empty()).map(|c| c.name.clone())
    }
}

/// One thread's place, for a header or a search row.
pub fn of_thread(api: &Api, id: i64) -> &'static str {
    computer_of_thread(api, id).icon
}

/// One thread's computer, for a header or a right-click on its row.
pub fn computer_of_thread(api: &Api, id: i64) -> Computer {
    Places::read(api, [id]).computer(id).clone()
}

/// The linked computer one thread runs on, by name; `None` here or in the cloud.
pub fn elsewhere_of_thread(api: &Api, id: i64) -> Option<SharedString> {
    Places::read(api, [id]).elsewhere(id)
}

/// The editor's overlay id.
pub const EDIT: &str = "computer-edit";
/// The editor's width: Auto's word, the icon choices and the gaps between them, inside the pop-up shell's inset.
const EDIT_W: f32 = AUTO_W + FORMS.len() as f32 * (CHOICE + nova_kit::units::sp_2) + 2. * dialog::PAD;
/// Auto's tile: its word, so it never reads as the icon it gives.
const AUTO_W: f32 = 48.;
/// The editor hangs under the computer's icon from its leading edge, over the row and not the nav beside it.
const PLACE: Placement = Placement::new(nova_kit::overlays::place::Side::Bottom, nova_kit::overlays::place::Align::Start).gap(4.0);
/// An icon choice's square.
const CHOICE: f32 = 32.;

/// The computer the editor is open on, its name field and the name it opened with.
struct Editing {
    computer: Computer,
    field: Entity<TextField>,
}
impl Global for Editing {}

/// The one place a computer's name and icon are changed (Max, Dec 1: "customize them however you want"), opened from
/// its icon in Settings > Where, a right-click on its row there, and a right-click on a thread row's place glyph: its
/// name as a field (Enter keeps it, Escape leaves it), then Auto and [`FORMS`], the worn one lit. A pick is kept at
/// once. Handles: `computer-name`, `computer-icon-auto`, `computer-icon-<icon>`.
pub fn edit(c: &Computer, anchor: Rect, window: &mut Window, cx: &mut App) {
    if !c.editable() {
        return;
    }
    let field = cx.new(|cx| TextField::new("Name", Role::BODY, cx).with_text(c.name.clone()));
    let key = c.key.clone();
    field.update(cx, |f, _| {
        f.on_submit(move |text, w, cx| {
            if rename(&key, text, cx) {
                overlays::close(w, cx);
            }
        });
        f.on_cancel(|w, cx| overlays::close(w, cx));
    });
    cx.set_global(Editing { computer: c.clone(), field: field.clone() });
    overlays::open(Overlay::popover(EDIT, anchor, PLACE, |w, cx| editor(w, cx)), window, cx);
    window.focus(&field.focus_handle(cx), cx);
}

/// A right-click on a thread row's place glyph (`nova_shell::on_computer`): that thread's computer's editor, at the
/// pointer.
pub fn edit_thread_computer(row: SharedString, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
    let (Some(api), Some(id)) = (nova_data::api(cx), crate::real::thread_id(&row)) else { return };
    let anchor = overlays::context::anchor_at(at, cx);
    edit(&computer_of_thread(&api, id), anchor, window, cx);
}

/// Keeps `name` for the computer `key` (this computer's is sent to the linked ones; a linked one's is this person's
/// label for it). False, with a toast, when it is not taken.
pub fn rename(key: &str, name: &str, cx: &mut App) -> bool {
    let Some(api) = nova_data::api(cx) else { return true };
    let key = if key == THIS { String::new() } else { key.to_string() };
    match api.devices_rename(key, name.to_string()) {
        Ok(()) => true,
        Err(e) => {
            overlays::toast(Toast::error("Could not rename the computer").detail(e), cx);
            false
        }
    }
}

fn editor(_: &mut Window, cx: &mut App) -> gpui::AnyElement {
    let Some((c, field)) = cx.try_global::<Editing>().map(|e| (e.computer.clone(), e.field.clone())) else { return div().into_any_element() };
    let t = cx.theme().clone();
    let api = nova_data::api(cx);
    let worn = api.as_deref().and_then(|a| chosen(a, &c.key));
    // The pop-up shell's typed field: the kit input box at the shell's field height.
    let well = dialog::field(&field, cx);
    let mut icons = div().flex().gap(u(nova_kit::units::sp_2));
    // Auto names what it gives in its tip ("Auto: Laptop"); every icon names its word.
    let auto_word = FORMS.iter().find(|f| f.0 == c.auto).map_or("Auto".to_string(), |f| format!("Auto: {}", f.1));
    for (pick, glyph, word) in std::iter::once((None, c.auto, auto_word)).chain(FORMS.iter().map(|(i, w)| (Some(*i), *i, w.to_string()))) {
        let lit = worn == pick;
        let (api, key) = (api.clone(), c.key.clone());
        let handle = format!("computer-icon-{}", pick.unwrap_or("auto"));
        let id = handle.clone();
        let hover = t.hover;
        let ink = if lit { t.text1 } else { t.text2 };
        let face = match pick {
            None => nova_kit::typeface::label("Auto", Role::CAPTION, ink).into_any_element(),
            Some(_) => nova_kit::icons::icon(glyph, 16., ink).into_any_element(),
        };
        let b = div()
            .id(ElementId::Name(id.into()))
            .debug_selector(move || handle)
            .h(u(CHOICE))
            .w(u(if pick.is_none() { AUTO_W } else { CHOICE }))
            .flex()
            .items_center()
            .justify_center()
            // A small tile's corner, so the picked one never reads as a ring.
            .rounded(u(nova_kit::units::radius::ROW))
            .cursor_pointer()
            .tooltip(overlays::Tooltip::text(word))
            .on_click(move |_, w, cx| {
                if let Some(api) = &api {
                    choose(api, &key, pick);
                }
                w.refresh();
                cx.refresh_windows();
            })
            .child(face);
        // A picked choice shows itself with the selected fill and the ink hairline, never a ring or a tick.
        icons = icons.child(if lit { b.bg(t.selected).border(nova_kit::units::hair(0.5)).border_color(t.text1) } else { b.hover(move |s| s.bg(hover)) });
    }
    div()
        .w(u(EDIT_W))
        .p(u(dialog::PAD))
        .flex()
        .flex_col()
        .gap(u(dialog::ROW_GAP))
        .child(div().debug_selector(|| "computer-name".into()).child(well))
        .child(icons)
        .into_any_element()
}

/// The icon a computer that told nothing about itself wears, from the icons.json Devices set (owner, walk r6:
/// "auto-adds icons to certain devices": a Mac laptop or desktop, a Windows PC, a phone, a server): the name the
/// system gave it decides (MacBook, LAPTOP-, iPhone); one linked over SSH is a server; any other is a desktop.
pub fn device_form(name: &str, remote: bool) -> &'static str {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if remote || has(&["server", "vps"]) {
        "server"
    } else if has(&["phone", "android", "pixel"]) {
        "phone"
    } else if has(&["ipad", "tablet"]) {
        "tablet"
    } else if has(&["macbook", "laptop", "notebook", "thinkpad"]) {
        "laptop"
    } else {
        "monitor"
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use nova_data::serde_json::json;
    use nova_shell::{Chrome, Route};

    /// A linked PC: a Pilot row with a device key, no network (as Devices' own tests link one).
    fn link_pc(api: &Api) {
        let t: nova_data::sequence_core::teammates::Teammate =
            nova_data::serde_json::from_value(json!({ "id": "pc", "name": "PC", "agent": "codex", "device": { "key": "k-pc", "name": "DESKTOP-PC00001" } })).unwrap();
        api.store.lock().unwrap().put_teammate(&t).unwrap();
    }

    fn glyph(api: &Api, id: i64) -> &'static str {
        let key = crate::real::thread_key(id);
        let sb = crate::real::sidebar(api);
        let row = sb.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == key).unwrap_or_else(|| panic!("{key} lists"));
        row.glyph()
    }

    /// Owner, Nov 30 16:26 walk r6 ("the icon shouldn't be a text block it should be the environment it's running on
    /// always"): a chat on this computer wears this computer's icon, one pinned to the linked PC that PC's; a pick in
    /// Where changes the rows; no thread row wears the chat bubble.
    #[test]
    fn a_thread_wears_the_icon_of_where_it_runs() {
        let booted = nova_data::testing::boot_temp("computers-place");
        let api = booted.api.clone();
        link_pc(&api);
        let here = api.create_thread("Plan the week".into(), "claude".into(), None, None, None).unwrap();
        let there = api.create_thread("Build on the PC".into(), "codex".into(), None, None, None).unwrap();
        api.store.lock().unwrap().set_kv(&format!("run_on:{there}"), "k-pc").unwrap();
        assert_eq!(crate::real::room_kind(&api.store.lock().unwrap().thread(here).unwrap().unwrap()), nova_shell::Kind::Chat, "a chat");
        assert_eq!(glyph(&api, here), this_icon(Some(&api)), "this computer's icon");
        assert_eq!(glyph(&api, there), "monitor", "the linked PC's");

        choose(&api, THIS, Some("tablet"));
        choose(&api, "k-pc", Some("server"));
        assert_eq!((glyph(&api, here), glyph(&api, there)), ("tablet", "server"), "a pick in Where changes the rows");
        choose(&api, THIS, None);
        choose(&api, "k-pc", None);
        assert_eq!((glyph(&api, here), glyph(&api, there)), (this_icon(Some(&api)), "monitor"), "Auto again");
        assert_eq!(chosen(&api, THIS), None);

        let sb = crate::real::sidebar(&api);
        let rows: Vec<_> = sb.sections.iter().flat_map(|s| &s.channels).filter(|c| c.kind != nova_shell::Kind::Channel).collect();
        assert!(rows.len() >= 2);
        assert!(rows.iter().all(|c| c.glyph() != "chat"), "no thread row wears the chat bubble");
    }

    /// The pick is kept in the store: a second boot on the same data reads it back.
    #[test]
    fn a_pick_survives_a_restart() {
        let mut first = nova_data::testing::boot_temp("computers-restart");
        choose(&first.api, "k-pc", Some("phone"));
        let (dir, paths) = (first.test_dir.take(), first.paths.clone());
        drop(first);
        let again = reboot(paths);
        assert_eq!(chosen(&again.api, "k-pc"), Some("phone"));
        drop(again);
        drop(dir);
    }

    /// The pieces: a cloud sandbox wears `cloud`, a server linked over SSH `server`, a linked computer its form, here
    /// this computer's. Only the Devices set is kept; anything else is Auto.
    #[test]
    fn each_place_has_its_icon() {
        let told = |form: Option<&'static str>| move |_: &str| (false, form);
        assert_eq!(place(None, None, told(None), true), CLOUD);
        assert_eq!(place(None, Some(("k", "box")), |_| (true, None), false), "server");
        assert_eq!(place(None, Some(("k", "DESKTOP-PC00001")), told(None), false), "monitor");
        assert_eq!(place(None, Some(("k", "Max's MacBook Air")), told(None), false), "laptop");
        assert_eq!(place(None, None, told(None), false), this_icon(None));
        let booted = nova_data::testing::boot_temp("computers-forms");
        choose(&booted.api, THIS, Some("chat"));
        assert_eq!(chosen(&booted.api, THIS), None, "a glyph outside the Devices set is not kept");
    }

    /// Max, Nov 30 23:53: "Make sure the environments and the computers you can connect have different icons...
    /// that's very important." A linked computer wears what it told this one it is when it joined, not what its name
    /// suggests: his Windows desktop is a desktop under a laptop-like name, his Mac a laptop under a plain one, from
    /// either side; a server is a server, the cloud the cloud. Only a computer that told nothing goes by its name.
    #[test]
    fn a_linked_computer_wears_what_it_reports_not_its_name() {
        let told = |form: Option<&'static str>| move |_: &str| (false, form);
        assert_eq!(place(None, Some(("k-pc", "LAPTOP-9X2KQ")), told(Some("monitor")), false), "monitor", "a reporting Windows desktop is a desktop");
        assert_eq!(place(None, Some(("k-pc", "DESKTOP-PC00001")), told(Some("monitor")), false), "monitor", "the PC, from the Mac");
        assert_eq!(place(None, Some(("k-mac", "maxs-mac")), told(Some("laptop")), false), "laptop", "the Mac, from the PC");
        assert_eq!(place(None, Some(("k-box", "build")), told(Some("server")), false), "server", "a server");
        assert_eq!(place(None, Some(("k-box", "build")), |_| (true, None), false), "server", "linked over SSH");
        assert_eq!(place(None, None, told(None), true), CLOUD, "the cloud");
        assert_eq!(place(None, Some(("k-mac", "Max's MacBook Air")), told(None), false), "laptop", "control: one that told nothing goes by its name");
        assert_eq!(auto("anything", false, true, Some("server")), this_form(), "this computer asks its own system");
        assert_eq!(form_word("toaster"), None, "a word outside the Devices set is not drawn");
    }

    /// Max, Nov 30 23:53 ("different icons"): two linked computers of different forms never share an icon on Auto,
    /// whatever their names. Control: told nothing, two plain names share the desktop.
    #[test]
    fn two_linked_computers_of_different_forms_never_share_an_icon() {
        for (a, _) in FORMS {
            for (b, _) in FORMS {
                if a != b {
                    assert_ne!(auto("Studio", false, false, Some(a)), auto("Studio", false, false, Some(b)), "{a} and {b}");
                }
            }
        }
        assert_eq!(auto("Studio", false, false, None), auto("studio-2", false, false, None), "control: told nothing, both by name");
    }

    /// The person's pick in Settings > Where wins over what a computer reports; Auto again goes back to the report.
    #[test]
    fn the_persons_pick_wins_over_what_a_computer_reports() {
        let booted = nova_data::testing::boot_temp("computers-pick-wins");
        let api = booted.api.clone();
        let pc = |api: &Api| icon(Some(api), "k-pc", "LAPTOP-9X2KQ", false, false, Some("monitor"));
        assert_eq!(pc(&api), "monitor", "Auto: what it reports");
        choose(&api, "k-pc", Some("laptop"));
        assert_eq!(pc(&api), "laptop", "the pick wins");
        choose(&api, "k-pc", None);
        assert_eq!(pc(&api), "monitor", "Auto again");
    }

    /// The app opened again on the first boot's folders, once its instance lock is free: a child another test forks in
    /// the same process can hold the lock's descriptor for a moment after the first boot closed.
    fn reboot(paths: nova_data::Paths) -> nova_data::Booted {
        let start = std::time::Instant::now();
        while nova_data::seq_shell::instance::claim(&paths.store, None).ok().flatten().is_none() && start.elapsed() < std::time::Duration::from_secs(10) {
            std::thread::yield_now();
        }
        nova_data::testing::boot_again(paths)
    }

    fn drawn(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.update(|w, cx| w.draw(cx).clear(cx));
            cx.run_until_parked();
        }
    }

    fn click(cx: &mut VisualTestContext, sel: &str) {
        drawn(cx);
        let b = cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is drawn"));
        cx.simulate_click(b.center(), Modifiers::none());
        cx.run_until_parked();
    }

    fn right_click(cx: &mut VisualTestContext, sel: &str) {
        drawn(cx);
        let b = cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is drawn"));
        cx.simulate_mouse_down(b.center(), gpui::MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(b.center(), gpui::MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    }

    fn row(api: &Api, id: i64) -> nova_shell::Channel {
        let key = crate::real::thread_key(id);
        let sb = crate::real::sidebar(api);
        sb.sections.into_iter().flat_map(|s| s.channels).find(|c| c.key.as_ref() == key).unwrap_or_else(|| panic!("{key} lists"))
    }

    /// Max, Dec 1: "you can also change obviously the name of the machines". This computer is renamed from the first
    /// minute, before any link or peer chat: Where, a thread row's tip and [`this`] read the new name, and it survives a
    /// restart (kept where the peer node reads it when it starts).
    #[test]
    fn this_computer_is_renamed_before_any_peer_chat_and_keeps_it() {
        let mut first = nova_data::testing::boot_temp("computers-rename-early");
        let api = first.api.clone();
        assert!(api.live.get().unwrap().peers.get().is_none(), "no peer chats run");
        let here = api.create_thread("Plan the week".into(), "claude".into(), None, None, None).unwrap();
        assert_ne!(this(Some(&api)).name.as_ref(), "Studio Mac", "control");
        api.devices_rename(String::new(), "Studio Mac".into()).unwrap();
        assert_eq!(this(Some(&api)).name.as_ref(), "Studio Mac", "Where reads it");
        assert_eq!(row(&api, here).computer.as_deref(), Some("Studio Mac"), "the row's tip");
        assert!(api.devices_rename(String::new(), "two\nlines".into()).is_err(), "one line only");
        assert!(api.devices_rename("ab".repeat(32), "Ghost".into()).is_err(), "no linked computer to label yet");
        let (dir, paths) = (first.test_dir.take(), first.paths.clone());
        drop(api);
        drop(first);
        let again = reboot(paths);
        assert_eq!(this(Some(&again.api)).name.as_ref(), "Studio Mac", "kept across a restart");
        drop(again);
        drop(dir);
    }

    /// One place per computer (Max, Dec 1: "customize them however you want"): a press on a computer's icon in
    /// Settings > Where opens its name and icon together, in place: Auto and the widened set (mini and cloud too); a pick
    /// is what its threads wear; Enter on the name keeps it, before any peer chat runs. A right-click on the row opens the
    /// same editor.
    #[gpui::test]
    fn where_edits_a_computers_name_and_icon_in_one_place(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("computers-editor");
        let api = booted.api.clone();
        let here = api.create_thread("Plan the week".into(), "claude".into(), None, None, None).unwrap();
        cx.update(|cx| nova_data::install(booted, cx));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("devices".into()), Chrome::Mac));
        click(cx, "device-icon-0");
        drawn(cx);
        assert!(cx.debug_bounds("computer-name").is_some(), "the name, with the icons");
        assert!(cx.debug_bounds("computer-icon-auto").is_some(), "Auto first");
        // Orchestrator review: Auto drew the icon it gives, two alike side by side; it is its word, wider than a tile.
        let (auto_b, laptop_b) = (cx.debug_bounds("computer-icon-auto").unwrap(), cx.debug_bounds("computer-icon-laptop").unwrap());
        assert!(auto_b.size.width > laptop_b.size.width, "Auto is a word, not a second laptop");
        // And it covered the row it edits: it hangs under the row.
        let (row_b, name_b) = (cx.debug_bounds("device-0").unwrap(), cx.debug_bounds("computer-name").unwrap());
        assert!(name_b.origin.y >= row_b.origin.y + row_b.size.height, "under the row: {row_b:?} {name_b:?}");
        for (icon, _) in FORMS {
            assert!(cx.debug_bounds(Box::leak(format!("computer-icon-{icon}").into_boxed_str())).is_some(), "{icon} offered");
        }
        assert!(FORMS.iter().any(|f| f.0 == "mac-mini") && FORMS.iter().any(|f| f.0 == "cloud"), "mini and cloud");
        click(cx, "computer-icon-mac-mini");
        assert_eq!(chosen(&api, THIS), Some("mac-mini"), "kept for this computer");
        assert_eq!(glyph(&api, here), "mac-mini", "its threads wear it");
        cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
        cx.simulate_input("Studio Mac");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(this(Some(&api)).name.as_ref(), "Studio Mac", "Enter keeps the name");
        assert!(!cx.update(|_, cx| overlays::shows(EDIT, cx)), "and closes the editor");
        right_click(cx, "device-0");
        assert!(cx.update(|_, cx| overlays::shows(EDIT, cx)), "a right-click on the row opens the same editor");
    }

    /// A right-click on a thread row's computer, in the sidebar, opens that computer's name and icon; its tip names it.
    #[gpui::test]
    fn a_right_click_on_a_threads_computer_edits_it(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("computers-sidebar");
        let api = booted.api.clone();
        let here = api.create_thread("Plan the week".into(), "claude".into(), None, None, None).unwrap();
        api.devices_rename(String::new(), "Studio Mac".into()).unwrap();
        cx.update(|cx| nova_data::install(booted, cx));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::NewThread, Chrome::Mac));
        let key = crate::real::thread_key(here);
        drawn(cx);
        assert!(cx.debug_bounds(Box::leak(format!("sb-computer-{key}:Studio Mac").into_boxed_str())).is_some(), "its tip names the computer");
        right_click(cx, &format!("sb-meta-place-{key}"));
        assert!(cx.update(|_, cx| overlays::shows(EDIT, cx)), "the computer's editor opens");
        click(cx, "computer-icon-server");
        assert_eq!(glyph(&api, here), "server", "the row wears the pick");
    }

    /// Orchestrator review of lane WH's shots: a coding thread with no branch of its own lists its newest answer, so
    /// its row is marked unbranched and its line wears no branch glyph; one with a branch keeps it.
    #[test]
    fn a_coding_thread_without_a_branch_is_marked_unbranched() {
        let booted = nova_data::testing::boot_temp("computers-unbranched");
        let api = booted.api.clone();
        let dir = booted.paths.data.join("repo");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.display().to_string();
        let id = api.create_thread("Build the signup form".into(), "claude".into(), None, Some(p.clone()), None).unwrap();
        let r = row(&api, id);
        assert!(r.kind.is_code(), "a coding thread: {:?}", r.kind);
        assert!(r.unbranched, "no branch of its own");
        let chat = api.create_thread("Plan the week".into(), "claude".into(), None, None, None).unwrap();
        assert!(!row(&api, chat).unbranched, "control: a chat is never marked");
    }

    /// Every scene source outside this module, found by walking the source tree.
    fn scene_sources() -> Vec<(String, String)> {
        fn walk(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("computers.rs") {
                    out.push((p.display().to_string(), std::fs::read_to_string(&p).unwrap()));
                }
            }
        }
        let mut out = vec![];
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut out);
        out
    }

    /// Reads of a computer's name or icon that go around [`Computer`]: the pinned thread's raw record, a Pilot row's
    /// device name, or an icon worked out on the spot.
    fn raw_reads(src: &str) -> Vec<&'static str> {
        const RAW: [&str; 3] = ["thread_computers(", ".device).map(|d| d.name)", "computers::icon("];
        RAW.into_iter().filter(|r| src.contains(r)).collect()
    }

    /// Max, Dec 1 ("customize them however you want"): every surface that shows a computer (the sidebar's rows and
    /// tips, Where, the header, the session line, the pickers) reads its name and icon here. A planted surface reading
    /// the raw name is caught.
    #[test]
    fn every_surface_reads_a_computer_through_this_module() {
        let planted = "let on = api.thread_computers().ok().and_then(|m| m.get(&id).map(|c| c.name.clone()));";
        assert_eq!(raw_reads(planted), ["thread_computers("], "control: a planted raw read is caught");
        assert_eq!(raw_reads("let on = t.device).map(|d| d.name);"), [".device).map(|d| d.name)"], "control");
        let sources = scene_sources();
        assert!(sources.len() > 100, "the walk finds the scenes");
        let bad: Vec<_> = sources.iter().filter(|(_, s)| !raw_reads(s).is_empty()).map(|(p, s)| (p.clone(), raw_reads(s))).collect();
        assert!(bad.is_empty(), "read a computer through crate::computers: {bad:?}");
    }
}
