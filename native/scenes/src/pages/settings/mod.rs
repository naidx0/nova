//! Settings (601-627): the settings nav (240 wide; under 960 px a list of its own, each page under a back row to it),
//! the page header's "Set up with a pilot", and one module per page or group. Pages are routed by slug
//! (`Route::SettingsPage`); `Route::Settings` is the nav list, or beside the nav the page used last. Shared pieces live in `ui`, data and the Main inheritance in `data`, page state in
//! `state`, and pilot marks in `marks`.

pub mod acp_auth;
pub mod agent_page;
mod account;
pub mod appearance;
pub mod code_font;
pub mod pilots;
pub mod clis;
pub mod data;
pub mod describe;
pub mod describe_body;
pub mod draw;
pub mod developer;
pub(crate) mod general;
pub(crate) mod join;
pub(crate) mod limits;
pub use general::rows_per_section;
pub use general::at_launch as updates_at_launch;
pub mod live;
pub mod marks;
pub mod memory;
pub mod memory_note;
pub mod picture;
pub(crate) mod providers;
pub use people::{sample_ask, sample_github, sample_inbox, sample_preview};
pub(crate) use account::github_now;
pub use where_::{sample_confirm, sample_joined, sample_remove, sample_sandbox_add, sample_sandbox_setup};
#[cfg(any(test, feature = "catalog"))]
pub use account::stage_acct;
pub use providers::{checked_picks as provider_checks, reads as provider_reads};
pub(crate) mod skills;
pub mod real;
pub mod registry_card;
pub mod routines;
mod checks;
pub mod setup;
mod metrics;
pub mod master_detail;
pub mod mcp_add;
pub(crate) mod people;
pub(crate) mod plugins;
pub(crate) mod team;
pub(crate) mod sheet;
pub mod state;
pub mod threads;
pub mod github;
pub mod github_import;
pub mod gmail_import;
pub mod steps;
pub mod team_file;
pub(crate) mod system;
pub mod browser;
pub(crate) mod tools;
pub(crate) mod ui;
mod where_;
mod overview;
mod where_add;
mod where_mailbox;
mod where_map;
pub(crate) mod workspaces;
mod you;

use gpui::{div, prelude::FluentBuilder, App, ClickEvent, Div, ElementId, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{Button, ListRow};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_16, sp_4};
use nova_kit::{u, ActiveTheme};
use nova_shell::{HeaderTitle, Route};

use super::Page;
pub use ui::{glyph, PAGE_INSET};
pub use account::{import_all, import_new, import_report, import_words, importable, IMPORT_LINE_H, SAMPLE_IMPORT};
pub use system::SYNC_NOTE;
pub(crate) use where_::{tell_account_start, tell_joined};

/// New Pilot, as the card over the current screen (Home, Settings: the route stays).
pub use describe_body::stage as stage_describe;
pub use draw::stage as stage_draw;
pub use pilots::{stage_bodies, stage_gallery, stage_swatch};

pub fn open_new_pilot(window: &mut Window, cx: &mut App) {
    pilots::open_new_pilot(window, cx)
}

/// Settings, Sandboxes as a card over the current screen (Home's Manage): the same page body, in the modal card.
pub fn open_sandboxes(window: &mut Window, cx: &mut App) {
    super::modal::open("Sandboxes", 800., true, |window, cx| where_::sandboxes("", window, cx).into_any_element(), window, cx);
}

/// Every settings page, by the screen it draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sub {
    /// Where Settings opens (Reason 06): a welcome over the person's row and the theme.
    Overview,
    General,
    Appearance,
    Threads,
    GitHub,
    Account,
    Workspaces,
    Pilots,
    PilotDetail,
    PilotMark,
    PilotNew,
    Providers,
    Agents,
    Models,
    Rules,
    Skills,
    Tools,
    ToolCustomise,
    Plugins,
    Browser,
    Sandboxes,
    Devices,
    People,
    Team,
    Notifications,
    Voice,
    Shortcuts,
    Usage,
    Routines,
    Checks,
    Privacy,
    Advanced,
    Import,
    Setup,
    AgentNew,
}

/// A slug to its page and argument: "workspaces/main", "pilots/researcher/mark", "tools/github".
pub fn parse(slug: &str) -> (Sub, &str) {
    let mut parts = slug.splitn(3, '/');
    let (a, b, c) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let sub = match (a, b.is_empty(), c) {
        ("overview", ..) => Sub::Overview,
        ("appearance", ..) => Sub::Appearance,
        ("threads", ..) => Sub::Threads,
        ("github" | "source-control", ..) => Sub::GitHub,
        ("account", ..) => Sub::Account,
        ("workspaces", ..) => Sub::Workspaces,
        ("pilots", true, _) => Sub::Pilots,
        ("pilots", false, _) if b == "new" => return (Sub::PilotNew, c),
        ("pilots", false, "mark") => Sub::PilotMark,
        ("pilots", false, _) => Sub::PilotDetail,
        ("providers", ..) => Sub::Providers,
        ("agents", _, _) => match b {
            // 610f's fixed listing is a Models table; the old Modes route opens Coding apps (Modes left the tabs).
            "models" | "listed" => Sub::Models,
            "rules" => Sub::Rules,
            "new" => Sub::AgentNew,
            _ => Sub::Agents,
        },
        ("skills", ..) => Sub::Skills,
        // Browser is Tools' sub-page (its rail row took a lot of Settings' space); its old slug opens it too.
        ("browser", ..) => Sub::Browser,
        ("tools", true, _) => Sub::Tools,
        ("tools", false, _) if b == "browser" => Sub::Browser,
        ("tools", false, _) => Sub::ToolCustomise,
        ("plugins", ..) => Sub::Plugins,
        ("sandboxes", ..) => Sub::Sandboxes,
        ("devices", ..) => Sub::Devices,
        ("people", ..) => Sub::People,
        ("team", ..) => Sub::Team,
        ("notifications", ..) => Sub::Notifications,
        ("voice", ..) => Sub::Voice,
        ("shortcuts", ..) => Sub::Shortcuts,
        ("usage", ..) => Sub::Usage,
        ("routines", ..) => Sub::Routines,
        ("checks", ..) => Sub::Checks,
        ("privacy", ..) => Sub::Privacy,
        ("advanced", ..) => Sub::Advanced,
        // The long Developer page repeated Providers' tabs: its route opens Providers.
        ("developer", ..) => Sub::Providers,
        ("import", ..) => Sub::Import,
        ("setup", ..) => Sub::Setup,
        _ => Sub::General,
    };
    // A denial card's entry may hold slashes ("privacy/allow:Write(src/**)"): the whole rest is the argument.
    if matches!(sub, Sub::Privacy | Sub::Sandboxes | Sub::Devices | Sub::Providers) {
        return (sub, slug.split_once('/').map_or("", |(_, rest)| rest));
    }
    (sub, b)
}

/// The nav row a page lights (sub-pages light their parent). The setup chat (627) is no nav page, so it lights none
/// (776).
pub fn nav_slug(sub: Sub) -> &'static str {
    match sub {
        Sub::Overview => "overview",
        Sub::General => "general",
        Sub::Appearance => "appearance",
        Sub::Threads => "threads",
        Sub::GitHub => "github",
        Sub::Setup => "",
        Sub::Account => "account",
        Sub::Workspaces => "workspaces",
        Sub::Pilots | Sub::PilotDetail | Sub::PilotMark | Sub::PilotNew => "pilots",
        Sub::Providers => "providers",
        // Models, Coding apps and Rules are tabs of Providers (Settings condensation, slice 4).
        Sub::Agents | Sub::Models | Sub::Rules | Sub::AgentNew => "providers",
        Sub::Skills => "skills",
        Sub::Tools | Sub::ToolCustomise => "tools",
        // Plugins is Tools' second tab now (Settings condensation, slice 3).
        Sub::Plugins => "tools",
        // Browser is Tools' sub-page, reached from its Built in row.
        Sub::Browser => "tools",
        // The old Sandboxes route opens Devices (T74), so Devices lights.
        Sub::Sandboxes | Sub::Devices => "devices",
        Sub::People => "people",
        Sub::Team => "team",
        Sub::Notifications => "notifications",
        Sub::Voice => "voice",
        Sub::Shortcuts => "shortcuts",
        Sub::Usage => "usage",
        Sub::Routines => "routines",
        // Checks is Security's second tab now (Settings condensation, slice 2).
        Sub::Checks => "privacy",
        Sub::Privacy => "privacy",
        Sub::Advanced => "general",
        Sub::Import => "import",
    }
}

#[allow(clippy::type_complexity)] // one-off signature, an alias would not be reused
/// The settings nav: groups of (slug, icon, stand-in icon, label).
pub const GROUPS: &[(&str, &[(&str, &str, &str, &str)])] = &[
    // Good Company BRAND.md 18: what is yours, then what is the workspace's. People, Team and Skills are pages of
    // their own (`nova_shell::sidebar::PAGES`), and Memory is a view of Home; Settings keeps settings.
    // Settings opens on Overview (Reason 06), the first row of a first group drawn with no label, as
    // Reason's top group.
    (
        "You",
        &[
            ("overview", "home", "home", "Overview"),
            ("general", "sliders", "sliders", "General"),
            ("appearance", "sun", "sun", "Appearance"),
            ("threads", "message-square", "message-square", "Chats"),
            ("notifications", "bell", "bell", "Notifications"),
            ("shortcuts", "keyboard", "credit-card", "Shortcuts"),
            ("voice", "audio-lines", "mic", "Voice"),
            ("account", "user", "user", "Profile"),
            ("github", "git-pull-request", "git-pull-request", "Source control"),
            // Import lights its own row, not General's.
            ("import", "download", "download", "Import"),
        ],
    ),
    // Easier to go through: the fourteen workspace pages in three short groups, by what they are
    // for: who does the work, who is in the workspace, and where it runs.
    (
        "Pilots",
        &[
            // The Pilots page wears Nova's outline, the brand's default Pilot, in the row's ink. The icon family's Pilot
            // glyph is the robot the Agents row wears, so the two rows would read as one.
            ("pilots", "pilot-nova", "pilots", "Pilots"),
            ("providers", "key", "key", "Providers"),
            ("tools", nova_kit::icons::TOOLS_ICON, "wrench", "Tools"),
            ("routines", "clock", "clock", "Routines"),
        ],
    ),
    (
        "Workspace",
        &[
            ("privacy", "shield", "shield-check", "Security"),
            ("usage", "bar-chart", "layout", "Usage"),
            ("workspaces", "folder", "folder", "Workspaces"),
            ("devices", "laptop", "laptop", "Devices"),
        ],
    ),
];


/// Settings pages off the rail, opened from a row on another page. None now: Import has its own row.
pub const OFF_RAIL: &[&str] = &[];

/// The settings column's scroll, so a page can open at its top (a denial card's Allow row).
pub struct Scroll(pub gpui::ScrollHandle);
impl gpui::Global for Scroll {}

// The settings column's bottom pad.
const COLUMN_BOTTOM: f32 = 48.;
pub fn scroll(cx: &mut App) -> gpui::ScrollHandle {
    cx.try_global::<Scroll>().map(|s| s.0.clone()).unwrap_or_else(|| {
        let h = gpui::ScrollHandle::new();
        cx.set_global(Scroll(h.clone()));
        h
    })
}

/// The settings nav's scroll: one for the nav beside a page and the nav list, so going back to the list finds it where
/// it was left (and a shot can stage it scrolled).
struct NavScroll(gpui::ScrollHandle);
impl gpui::Global for NavScroll {}
pub fn nav_scroll(cx: &mut App) -> gpui::ScrollHandle {
    cx.try_global::<NavScroll>().map(|s| s.0.clone()).unwrap_or_else(|| {
        let h = gpui::ScrollHandle::new();
        cx.set_global(NavScroll(h.clone()));
        h
    })
}

/// Opens `route` in the app (the window's root view).
pub fn navigate(route: Route, window: &mut Window, cx: &mut App) {
    state::ensure(cx);
    if cx.global::<state::Ui>().menu.is_some() {
        state::update(window, cx, |s| s.menu = None);
    }
    if let Some(Some(nova)) = window.root::<crate::Nova>() {
        nova.update(cx, |v, cx| v.go_to(route, window, cx));
    }
}

/// A9b: `route` names Settings (`Route::Settings`, or a `Route::SettingsPage` that is not a
/// Customize page): open the sheet on it, or swap the open sheet's page — the route underneath
/// stays. Anything else returns false and the caller moves the route. See [`sheet`].
pub fn open_for(route: &Route, current: &Route, window: &mut Window, cx: &mut App) -> bool {
    sheet::open_for(route, current, window, cx)
}

/// Whether the Settings sheet is up.
pub fn sheet_shown(cx: &App) -> bool {
    sheet::shown(cx).is_some()
}

/// Opens the Settings sheet on `slug`, for scene staging.
pub fn open_sheet(slug: &str, window: &mut Window, cx: &mut App) {
    sheet::open(slug, window, cx)
}

/// A click handler that opens the settings page `slug`.
pub fn go(slug: impl Into<SharedString>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let slug = slug.into();
    move |_, w, cx| navigate(Route::SettingsPage(slug.clone()), w, cx)
}

/// Settings nav rows: a 16 icon at 11 (the sidebar's size); the label follows the kit's one icon gap, as in the sidebar.
pub const NAV_ICON_X: f32 = 11.0;
pub const NAV_ICON: f32 = 16.0;
/// The nav rail's width, its hairline included (the Settings nav rail was small; sections bigger).
/// 264, a larger left column, wide enough that the growth shows.
pub const NAV_W: f32 = 264.0;
/// Its rows: 30 tall (bigger touch rows than the 26 of 601), 30 apart, inset 10.
/// 34 tall, labels 15, so the bigger rows show.
pub const NAV_ROW: f32 = 34.0;
/// The rail's labels.
pub const NAV_LABEL: Role = Role::SETTINGS_NAV;
/// The rail's group labels ("Pilots", "Workspace"): Reason's ("API", "Subscription", measured on its live Settings at
/// 14 / 420), in the third text (they were 13 / 500).
pub const NAV_GROUP: Role = Role::ROW;
/// The first nav row's centre under the nav's top, with the first group's label gone (Reason 06).
pub const FIRST_ROW_C: f32 = 24.0;
/// Below this window width Settings hides its nav (#613, SPEC UI-2): Settings opens on the nav list, and a page shows
/// only its column under a back row to that list. The nav keeps its labels (UI-3: never icon-only) while the column
/// beside it is at least the one the minimum window leaves every page beside the sidebar (720 - 268 = 452).
pub const NAV_SHOWS_FROM: f32 = nova_kit::units::WINDOW_MIN_W + NAV_W;

fn nav_fits() -> bool {
    nova_kit::overlays::root_size().0 >= NAV_SHOWS_FROM
}

/// Whether the settings rail shows beside the page this frame.
pub(crate) fn rail_shows() -> bool {
    nav_fits()
}

/// A Settings route: the nav list or one of its pages.
pub fn is_settings(route: &Route) -> bool {
    matches!(route, Route::Settings | Route::SettingsPage(_))
}

/// The route Settings was opened from: its X and Escape return there (#1036).
struct CameFrom(Route);
impl gpui::Global for CameFrom {}

/// A route change from `from` (not Settings) to `to`: a move into Settings notes where it came from.
pub(crate) fn note_entry(from: &Route, to: &Route, cx: &mut App) {
    if is_settings(to) && !is_settings(from) {
        cx.set_global(CameFrom(from.clone()));
    }
}

/// Closes Settings: back to the page it was opened from (Home when none is known).
pub fn close(window: &mut Window, cx: &mut App) {
    let to = cx.try_global::<CameFrom>().map(|c| c.0.clone()).unwrap_or(Route::Home);
    navigate(to, window, cx);
}

/// Escape on Settings closes it, unless it is a page shown alone (Escape goes back to the list there, [`back_key`]) or
/// a popover is open.
pub fn close_key(route: &Route, ev: &KeyDownEvent, cx: &mut App) -> bool {
    let k = &ev.keystroke;
    k.key == "escape" && !k.modifiers.modified() && is_settings(route) && (nav_fits() || *route == Route::Settings) && nova_kit::overlays::open_id(cx).is_none()
}

thread_local! {
    /// The content pane's entrance (its veil's fade), set by the page column on a move between two
    /// Settings pages so the rail stays still (#1036).
    static PANE_IN: std::cell::Cell<Option<nova_kit::motion::Transition>> = const { std::cell::Cell::new(None) };
    /// Whether the page building is a full-pane page ([`full_page`]), drawn with no rail beside it.
    static FULL_PANE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the page building now is a full-pane page ([`full_page`]): its column draws no title of its own.
pub(crate) fn full_pane() -> bool {
    FULL_PANE.with(|c| c.get())
}

thread_local! {
    /// The title row's action a full-pane page's column handed over, for the app header's right slot.
    static HEADER_ACTION: std::cell::RefCell<Option<gpui::AnyElement>> = const { std::cell::RefCell::new(None) };
}

/// Hands a full-pane page's title-row action to its header (see [`full_page`]).
pub(crate) fn header_action(el: gpui::AnyElement) {
    HEADER_ACTION.with(|c| *c.borrow_mut() = Some(el));
}

/// Runs `f` (the page's build) with the content pane entering at `pane`.
pub(crate) fn with_pane_in<R>(pane: Option<nova_kit::motion::Transition>, f: impl FnOnce() -> R) -> R {
    let was = PANE_IN.with(|c| c.replace(pane));
    let r = f();
    PANE_IN.with(|c| c.set(was));
    r
}

thread_local! {
    /// The widest the page being drawn lets its column grow ([`cap_of`]).
    static COLUMN_CAP: std::cell::Cell<f32> = const { std::cell::Cell::new(ui::COLUMN_MAX) };
    /// The wait for the rail's first layout, so its fold fades know its size: a few frames, not forever.
    static RAIL_WAIT: nova_kit::motion::LayoutWait = const { nova_kit::motion::LayoutWait::new() };
}

/// BRAND 18: a page of plain rows holds the 736 column; the table and master-detail pages keep 880 for their columns.
pub(crate) fn cap_of(sub: Sub) -> f32 {
    match sub {
        Sub::Overview | Sub::General | Sub::Appearance | Sub::Threads | Sub::Account | Sub::Notifications | Sub::Voice | Sub::Shortcuts | Sub::Privacy | Sub::Advanced | Sub::Tools | Sub::Plugins | Sub::Browser | Sub::Devices | Sub::Sandboxes | Sub::Checks => ui::ROWS_MAX,
        _ => ui::COLUMN_MAX,
    }
}

/// A reflowing page's content width this frame: the body beside the sidebar, less the nav when it shows, inset
/// [`ui::PAGE_INSET`] each side, at most [`ui::COLUMN_MAX`].
pub(crate) fn column_w() -> f32 {
    let nav = if nav_fits() && !FULL_PANE.with(|c| c.get()) { NAV_W } else { 0. };
    // A9b: inside the sheet the body column is the card's width, not the window's.
    let avail = sheet::avail().unwrap_or_else(|| nova_kit::overlays::root_size().0 - nova_kit::units::sidebar_w() - 1.);
    (avail - nav - 2. * ui::page_inset()).min(COLUMN_CAP.with(|c| c.get()))
}

/// A card's width on `sub`'s page this frame: the column, which a page that does not reflow keeps at the reference's 760.
fn card_w(sub: Sub) -> f32 {
    // In the Settings card every page fits the card's column: a desktop-sized card cannot hold the reference's 760.
    if reflows(sub) || sheet::avail().is_some() {
        column_w()
    } else {
        column_w().max(ui::COLUMN)
    }
}

/// Whether a card on `sub`'s page is as wide as the reference's 760, which the fixed columns of its rows and tables are
/// laid out for.
fn reference_columns(sub: Sub) -> bool {
    card_w(sub) >= ui::COLUMN
}

/// The pages laid out for any column width; the rest keep the reference's 760 column and scroll sideways in a
/// narrower window until they reflow too (#804). Account is one card with no fixed columns (#772). Usage's stat cards
/// wrap and its chart and table take shares of the row (at the narrowest window its table ran off the edge).
pub fn reflows(sub: Sub) -> bool {
    matches!(sub, Sub::General | Sub::Account | Sub::Workspaces | Sub::Providers | Sub::Agents | Sub::Models | Sub::Rules | Sub::Tools | Sub::ToolCustomise | Sub::Devices | Sub::Checks | Sub::People | Sub::Team | Sub::Usage)
}

/// Settings beside its nav shows a page, so the route names it (#613): narrowing the window then keeps that page under
/// its back row, and `Route::Settings` is the nav list wherever it shows.
pub fn shown_page(route: &Route, cx: &App) -> Option<Route> {
    (*route == Route::Settings && nav_fits()).then(|| Route::SettingsPage(entry(cx)))
}

/// Escape, or Cmd+[ (Ctrl+[ off the Mac), on a page shown alone goes back to the nav list as its back link does (SPEC
/// UI-2); beside the nav, or with a popover open, the key is not for it.
pub fn back_key(route: &Route, ev: &KeyDownEvent, cx: &mut App) -> bool {
    let k = &ev.keystroke;
    let escape = k.key == "escape" && !k.modifiers.modified();
    let bracket = k.key == "[" && k.modifiers.secondary(cx) && !k.modifiers.alt && !k.modifiers.shift;
    (escape || bracket) && matches!(route, Route::SettingsPage(_)) && !nav_fits() && nova_kit::overlays::open_id(cx).is_none()
}

/// The nav rows' keyboard focus, one handle a row, kept so a row Tab reaches below the fold scrolls into view and going
/// back to the nav list gives the row of the page it opened its focus back (#613); `revealed` is the row last scrolled
/// to, so a wheel scroll is not undone while the row keeps focus, and `back_to` the page shown alone.
#[derive(Default)]
struct NavFocus {
    rows: std::collections::HashMap<&'static str, gpui::FocusHandle>,
    revealed: Option<&'static str>,
    back_to: Option<SharedString>,
}
impl gpui::Global for NavFocus {}

/// The nav row `slug`'s focus handle (a tab stop).
pub fn nav_row_focus(slug: &'static str, cx: &mut App) -> gpui::FocusHandle {
    if let Some(h) = cx.try_global::<NavFocus>().and_then(|f| f.rows.get(slug)) {
        return h.clone();
    }
    let h = cx.focus_handle().tab_stop(true);
    cx.default_global::<NavFocus>().rows.insert(slug, h.clone());
    h
}

/// Scrolls the nav the least that shows the row `top..bottom` (content y) whole, once each time a row takes focus.
fn reveal(scroll: &gpui::ScrollHandle, slug: Option<&'static str>, top: f32, bottom: f32, cx: &mut App) {
    let focus = cx.default_global::<NavFocus>();
    if focus.revealed == slug || slug.is_none() {
        focus.revealed = slug;
        return;
    }
    let view = f32::from(scroll.bounds().size.height);
    if view <= 0. {
        return;
    }
    focus.revealed = slug;
    let (top, bottom) = (f32::from(u(top)), f32::from(u(bottom)));
    let at = -f32::from(scroll.offset().y);
    let to = if top < at { top } else if bottom > at + view { bottom - view } else { return };
    scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(-to)));
}

/// The settings nav (`current` is the row marked; none in the nav list). It scrolls when the window is shorter than its
/// rows (#801).
fn settings_nav(current: &str, window: &mut Window, cx: &mut App) -> Div {
    let scroll = nav_scroll(cx);
    let mut focused = (None, 0., 0.);
    let t = cx.theme().clone();
    // Group label centre 32 below the body top, first row centre 26 below a label, rows 30 apart, the next label 32
    // below the last row centre; every edge on a whole pixel (switching tabs jittered blurry: the
    // 601 rows sat on half pixels, which a 1x window draws soft).
    let mut nav = div().relative().w_full();
    let mut rows: Vec<gpui::AnyElement> = Vec::new();
    let mut sel_top: Option<f32> = None;
    // Reason 06: the first group has no label; its first row sits FIRST_ROW_C under the top.
    let mut c = FIRST_ROW_C - 26.0;
    let group_role = NAV_GROUP;
    for (gi, (group, items)) in GROUPS.iter().enumerate() {
        if gi > 0 {
            c += 32.0;
            nav = nav.child(
                div()
                    .absolute()
                    .left(u(21.))
                    .top(u(c - 11.))
                    // An even box for the 14 label's 18 line (BRAND 5), so the label lands on a whole pixel.
                    .h(u(22.))
                    .flex()
                    .items_center()
                    .child(label(*group, group_role, t.text3).debug_selector(move || format!("settings-group-{gi}"))),
            );
        }
        c += 26.0;
        for (i, (slug, name, stand_in, text)) in items.iter().enumerate() {
            if i > 0 {
                c += NAV_ROW;
            }
            let selected = *slug == current;
            let fg = if selected { t.text1 } else { t.text2 };
            if selected {
                sel_top = Some(c - NAV_ROW / 2.0);
            }
            let focus = nav_row_focus(slug, cx);
            if focus.is_focused(window) {
                focused = (Some(*slug), c - NAV_ROW / 2.0, c + NAV_ROW / 2.0);
            }
            // Inset 10 left and right of the 239 inside the hairline, so the rows also span the nav list's full width.
            rows.push(
                div().absolute().left(u(10.)).right(u(10.)).top(u(c - NAV_ROW / 2.0)).h(u(NAV_ROW)).when(selected, |d| d.debug_selector(|| "settings-nav-selected".into())).child(
                    ListRow::new(ElementId::Name(format!("settings-nav-{slug}").into()), *text)
                        .leading(icon(glyph(name, stand_in), NAV_ICON, fg).into_any_element())
                        .leading_x(NAV_ICON_X)
                        .label_x(nova_kit::units::nav::label_x(NAV_ICON_X, NAV_ICON))
                        .height(NAV_ROW)
                        // The selected row keeps the kit's marked weight at the rail's size.
                        .role(if selected { Role { weight: ListRow::MARKED_ROLE.weight, ..NAV_LABEL } } else { NAV_LABEL })
                        .selected(selected)
                        // The fill is the glide drawn under the rows; the row itself stays clear.
                        .selected_fill(gpui::transparent_black())
                        .marked(t.primary)
                        .track_focus(&focus)
                        .on_click(go(*slug)),
                )
                .into_any_element(),
            );
        }
    }
    // The selected fill glides (fluid and animated, as T3 Code's sliding selection) from the
    // row it left to the row picked, like every Segmented's, instead of jumping.
    if let Some(want) = sel_top {
        let pos = window.use_keyed_state(ElementId::Name("settings-nav-glide".into()), cx, move |_, _| nova_kit::motion::Tween::new(want));
        if pos.read(cx).target() != want {
            let d = nova_kit::motion::dur(nova_kit::motion::ease::SELECT.dur, cx.reduce_motion());
            pos.update(cx, |tw, _| tw.to(want, d, nova_kit::motion::ease::SELECT.curve));
        }
        let fill = |y: f32| div().debug_selector(|| "settings-nav-glide".into()).absolute().left(u(10.)).right(u(10.)).top(u(y)).h(u(NAV_ROW)).rounded(u(nova_kit::units::radius::ROW));
        // While it glides with motion blur on, the fill is drawn as its sweep over the shutter (as the sidebar's glide).
        let drawn = move |tw: nova_kit::motion::Tween, ink: gpui::Hsla, cx: &gpui::App| -> gpui::AnyElement {
            use nova_kit::motion::{blur, now};
            if tw.active() && blur::on(cx) {
                blur::swept(true, tw.value_at(now() - blur::SHUTTER), tw.value(), NAV_ROW, ink, nova_kit::units::radius::ROW)
                    .debug_selector(|| "settings-nav-glide".into())
                    .left(u(10.))
                    .right(u(10.))
                    .into_any_element()
            } else {
                fill(tw.value()).bg(ink).into_any_element()
            }
        };
        if pos.read(cx).active() && nova_kit::motion::staging() {
            // Settings FPS (Nov 24): while it glides the fill is a loop on the page's stage, over the rows in the
            // see-through tint (as the sidebar's glide), so its frames leave the page as built. Where it lands the page
            // is built once more, to draw the fill under the rows again.
            let (owner, over, landed) = (window.current_view(), crate::nova::see_through(t.selected, t.bg), std::rc::Rc::new(std::cell::Cell::new(false)));
            nav = nav.child(nova_kit::motion::stand_in(div().absolute().top_0().left_0().size_full(), move |_, window, cx| {
                let tw = *pos.read(cx);
                if tw.active() {
                    window.request_animation_frame();
                } else if !landed.replace(true) {
                    window.on_next_frame(move |_, cx| cx.notify(owner));
                }
                drawn(tw, over, cx)
            }));
        } else {
            if pos.read(cx).active() {
                window.request_animation_frame();
            }
            nav = nav.child(drawn(*pos.read(cx), t.selected, cx));
        }
    }
    nav = nav.children(rows);
    reveal(&scroll, focused.0, focused.1, focused.2, cx);
    // The last row was cut by the sheet's edge with no cue, so the rail scrolls under the kit's fold
    // fade, at its foot while rows are below and at its top once scrolled. Its size is known after its first layout.
    let (at, max) = (-f32::from(scroll.offset().y), f32::from(scroll.max_offset().y));
    // A rail never laid out (hidden, 0 high) stops asking after a few frames; the draw that lays it out after that
    // asks for one more, so its fades read its size.
    let spent = if scroll.bounds().size.height <= gpui::px(0.) {
        !RAIL_WAIT.with(|w| w.retry(window))
    } else {
        RAIL_WAIT.with(|w| w.reset());
        false
    };
    let (laid, owner) = (scroll.clone(), window.current_view());
    let clear = gpui::Hsla { a: 0.0, ..t.bg };
    let top = div().w_full().h(u(nova_kit::overlays::FADE_H)).bg(gpui::linear_gradient(180., gpui::linear_color_stop(t.bg, 0.), gpui::linear_color_stop(clear, 1.)));
    // As far below the last row's centre as the first label's centre sits below the top; the rows are placed absolutely,
    // so the scrolled content takes its height from here.
    div()
        .relative()
        .flex_none()
        .w(u(NAV_W))
        .h_full()
        .border_r(u(1.))
        .border_color(t.hairline)
        .debug_selector(|| "settings-nav".into())
        .child(div().id("settings-nav").size_full().track_scroll(&scroll).overflow_y_scroll().child(nav.h(u(c + 32.))))
        .when(spent, |d| {
            d.child(gpui::canvas(
                move |_, window, _| {
                    if laid.bounds().size.height > gpui::px(0.) {
                        window.on_next_frame(move |_, cx| cx.notify(owner));
                    }
                },
                |_, _, _, _| {},
            )
            .absolute())
        })
        .when(at > 0.5, |d| d.child(top.debug_selector(|| "settings-nav-fade-top".into()).absolute().top_0().left_0()))
        // The foot fades only while a row is cut there, not over the air under the last one.
        .when(at < max - (32. - NAV_ROW / 2.) - 0.5, |d| d.child(nova_kit::overlays::fold_fade(t.bg).debug_selector(|| "settings-nav-fade-bottom".into()).absolute().left_0().bottom_0()))
}

/// The settings page the person used last (by its nav slug).
struct Last(SharedString);
impl gpui::Global for Last {}

/// Where an entry into Settings (the sidebar's gear, Ctrl+, the palette, the switcher) opens: the page
/// used last, else the first page (Overview; was General).
pub fn entry(cx: &App) -> SharedString {
    cx.try_global::<Last>()
        .map(|l| l.0.clone())
        .or_else(|| crate::pages::foundations::settings::get("nav.last_settings").map(SharedString::from))
        .filter(|s| GROUPS.iter().any(|(_, items)| items.iter().any(|i| i.0 == s.as_ref())))
        .unwrap_or_else(|| "overview".into())
}

/// The page for `slug` ("" or "general" is 601).
pub fn page(slug: &str, window: &mut Window, cx: &mut App) -> Page {
    // A page that left Settings draws as its own page wherever it is asked for by its old slug.
    if nova_shell::sidebar::is_page(slug) {
        return full_page(slug, window, cx);
    }
    let (sub, arg) = parse(slug);
    tab_link(sub, slug, cx);
    let shown = nav_slug(sub);
    if !shown.is_empty() && !nova_kit::overlays::drawing_ghost() && cx.try_global::<Last>().is_none_or(|l| l.0.as_ref() != shown) {
        cx.set_global(Last(shown.into()));
        crate::pages::foundations::settings::set("nav.last_settings", shown);
    }
    let content = content(sub, arg, window, cx);
    let reflowing = reflows(sub);
    let fits = nav_fits();
    cx.default_global::<NavFocus>().back_to = (!fits && !shown.is_empty()).then(|| shown.into());
    // #1036: a move between two pages beside the rail veils only the pane (`crate::nova::veil`); the rail stays still.
    let pane = match PANE_IN.with(|c| c.get()) {
        Some(tr) => div().flex_1().min_w(gpui::px(0.)).h_full().relative().flex().child(column(content, reflowing, cx)).child(crate::nova::veil(tr)).into_any_element(),
        None => column(content, reflowing, cx).into_any_element(),
    };
    let body = div().size_full().flex().flex_row().when(fits, |d| d.child(settings_nav(shown, window, cx))).child(pane);
    let title = if fits {
        HeaderTitle::Plain("Settings".into())
    } else if sub == Sub::Setup {
        HeaderTitle::BreadcrumbBack("Settings".into(), "Set up with a Pilot".into(), Route::Settings)
    } else if shown.is_empty() {
        HeaderTitle::Plain("Settings".into())
    } else {
        let name = GROUPS.iter().flat_map(|(_, rows)| rows.iter()).find(|r| r.0 == shown).expect("every page but the setup chat lights a nav row").3;
        HeaderTitle::BreadcrumbBack("Settings".into(), name.into(), Route::Settings)
    };
    Page { title, right: Some(header_right()), body: body.into_any_element() }
}

/// A page off the sidebar's bottom-left menu (People, Team, Skills; `slug` may carry a sub-path such as
/// "people/asks"): the body its Settings page drew, in the main column like Home, under its own title, with no
/// Settings rail, header or X.
pub fn full_page(slug: &str, window: &mut Window, cx: &mut App) -> Page {
    let (sub, arg) = parse(slug);
    let head = slug.split('/').next().unwrap_or("");
    let title = nova_shell::sidebar::PAGES.iter().find(|p| p.0 == head).map(|p| p.2).unwrap_or("People");
    let was = FULL_PANE.with(|c| c.replace(true));
    HEADER_ACTION.with(|c| c.borrow_mut().take());
    let content = content(sub, arg, window, cx);
    let body = column(content, reflows(sub), cx);
    FULL_PANE.with(|c| c.set(was));
    let right = HEADER_ACTION.with(|c| c.borrow_mut().take());
    Page { title: HeaderTitle::Plain(title.into()), right, body: div().size_full().child(body).into_any_element() }
}

/// The scrolled column a Settings page's content sits in, beside the rail or on its own.
fn column(content: Div, reflowing: bool, cx: &mut App) -> gpui::Stateful<Div> {
    div()
        .id("settings-scroll")
        .track_scroll(&scroll(cx))
        .flex_1()
        .min_w(gpui::px(0.))
        .h_full()
        .overflow_scroll()
        .debug_selector(|| "settings-scroll".into())
        .child(
            div()
                .debug_selector(|| "settings-column".into())
                .w_full()
                .when(!reflowing, |d| d.min_w(u(ui::COLUMN + 2. * ui::PAGE_INSET)))
                .flex()
                .justify_center()
                .px(u(ui::page_inset()))
                .pt(u(sp_16))
                .pb(u(COLUMN_BOTTOM))
                .child(div().w_full().max_w(u(COLUMN_CAP.with(|c| c.get()))).child(content)),
        )
}

/// A Pilot page's link opens the part it names ("pilots/scout/runs"), whether the page is drawn here or in the sheet.
pub(crate) fn tab_link(sub: Sub, slug: &str, cx: &mut App) {
    if sub == Sub::PilotDetail {
        pilots::tab_from_route(slug, cx);
    }
}

/// The content of `sub`'s page (`arg` its sub-path).
fn content(sub: Sub, arg: &str, window: &mut Window, cx: &mut App) -> Div {
    COLUMN_CAP.with(|c| c.set(cap_of(sub)));
    match sub {
        Sub::Overview => overview::page(window, cx),
        Sub::General => general::page(arg, window, cx),
        Sub::Appearance => appearance::page(window, cx),
        Sub::Threads => threads::page(window, cx),
        Sub::GitHub => github::page_at(arg, window, cx),
        Sub::Account => account::account(arg, window, cx),
        Sub::Import => account::import(arg, window, cx),
        Sub::Workspaces => workspaces::page(arg, window, cx),
        Sub::Pilots => pilots::list(window, cx),
        Sub::PilotDetail => pilots::detail(arg, window, cx),
        Sub::PilotMark => pilots::mark_editor(arg, window, cx),
        Sub::PilotNew => pilots::create(window, cx),
        Sub::Setup => pilots::setup(window, cx),
        Sub::Providers => providers::page(arg, window, cx),
        // 608v's fixed listing (an Install pill naming a fake installer) is a catalog scene: release never routes to it.
        #[cfg(any(test, feature = "catalog"))]
        Sub::Agents if arg == "versions" || arg == "updating" => developer::versions_page(arg == "updating", window, cx),
        // 610f's fixed listing (three fake models of a signed-out claude) is a catalog scene too (1134).
        #[cfg(any(test, feature = "catalog"))]
        Sub::Models if arg == "listed" => developer::listed_models_page(window, cx),
        Sub::Agents | Sub::Models | Sub::Rules => developer::agents_page(sub, window, cx),
        Sub::AgentNew => developer::add_agent_page(window, cx),
        Sub::Skills => skills::page(window, cx),
        Sub::Tools => tools::page(window, cx),
        Sub::ToolCustomise => tools::customise(arg, window, cx),
        Sub::Plugins => tools::plugins_page(window, cx),
        Sub::Browser => browser::page(window, cx),
        Sub::Sandboxes => where_::sandboxes(arg, window, cx),
        Sub::Devices => where_::devices(arg, window, cx),
        // Sections stand 40 apart here too (the page's own 18 predates the spacing direction).
        Sub::People => people::page(arg, window, cx).gap(u(ui::SECTION_GAP)),
        Sub::Team => team::page(arg, window, cx),
        Sub::Notifications => you::notifications(window, cx),
        Sub::Voice => you::voice(window, cx),
        Sub::Shortcuts => you::shortcuts(arg == "recording", window, cx),
        Sub::Usage => system::usage(window, cx),
        Sub::Routines => routines::page(window, cx),
        Sub::Checks => checks::page(arg, window, cx),
        Sub::Privacy => system::privacy(cx),
        // The System group folded into General: Advanced's cards are General's now.
        Sub::Advanced => general::page("", window, cx),
    }
}

fn setup_button() -> gpui::AnyElement {
    Button::setting(ElementId::Name("setup-pilot".into()), "Set up with a Pilot", nova_kit::controls::ButtonKind::Secondary).icon("arrow-up-right").on_click(go("setup")).into_any_element()
}

/// The header's right slot on every Settings screen: the setup action, then the X that returns to
/// the page Settings was opened from (601m: it sat on the nav rail before).
fn header_right() -> gpui::AnyElement {
    div()
        .flex()
        .items_center()
        .gap(u(sp_4))
        .child(setup_button())
        .child(div().debug_selector(|| "settings-close".into()).child(Button::icon_only("settings-close", "x").on_click(|_, window, cx| close(window, cx))))
        .into_any_element()
}

/// Settings itself (the sidebar's gear, Cmd+,): the page used last beside the nav, or, in a window too narrow for the
/// nav, the nav list alone (SPEC UI-2); each row opens its page under a back row to this list. Nothing is open in the
/// list, so it marks no row.
pub fn home(window: &mut Window, cx: &mut App) -> Page {
    if nav_fits() {
        return page(&entry(cx), window, cx);
    }
    // Back from a page shown alone: its row has the keyboard again.
    let back = cx.default_global::<NavFocus>().back_to.take();
    if let Some(row) = back.and_then(|slug| GROUPS.iter().flat_map(|(_, rows)| rows.iter()).find(|r| r.0 == slug.as_ref()).map(|r| r.0)) {
        cx.global_mut::<NavFocus>().revealed = None;
        let h = nav_row_focus(row, cx);
        window.focus(&h, cx);
    }
    let list = settings_nav("", window, cx).w_full().border_r(u(0.));
    Page { title: HeaderTitle::Plain("Settings".into()), right: Some(header_right()), body: list.into_any_element() }
}

#[cfg(test)]
mod tests {
    /// T12 (the tools icon is the same within settings): Settings > Tools and the
    /// "+" menu's Tools row draw the one crossed tools icon, from one constant.
    #[test]
    fn every_tools_entry_uses_the_one_tools_icon() {
        let nav = super::GROUPS.iter().flat_map(|(_, rows)| rows.iter()).find(|r| r.0 == "tools").expect("the Tools nav row").1;
        assert_eq!(nav, nova_kit::icons::TOOLS_ICON);
        assert_eq!(nova_kit::icons::TOOLS_ICON, "tools");
        let menu = include_str!("../../chat/tools.rs");
        assert!(menu.contains("list_item(\"tools\", nova_kit::icons::TOOLS_ICON"), "the + menu's Tools row takes the same constant");
    }

    use super::*;

    #[test]
    fn every_nav_slug_opens_its_own_page_and_sub_pages_light_their_parent() {
        for (_, items) in GROUPS {
            for (slug, ..) in *items {
                let (sub, _) = parse(slug);
                assert_eq!(nav_slug(sub), *slug, "{slug}");
            }
        }
        assert_eq!(parse("workspaces/main"), (Sub::Workspaces, "main"));
        assert_eq!(parse("pilots/scout"), (Sub::PilotDetail, "scout"));
        assert_eq!(parse("pilots/researcher/mark"), (Sub::PilotMark, "researcher"));
        assert_eq!(parse("pilots/new/look"), (Sub::PilotNew, "look"));
        assert_eq!(parse("agents/models"), (Sub::Models, "models"));
        assert_eq!(parse("tools/github"), (Sub::ToolCustomise, "github"));
        // Contract change (the Developer page repeated Providers and lit the wrong rail row; the
        // coordinator's call: drop the long page): its route is Providers itself, as the Modes route is Coding apps.
        assert_eq!(parse("developer").0, Sub::Providers);
        assert_eq!(parse("agents/modes").0, Sub::Agents);
        // 776 contract change: was "general". The setup chat (627) is not the General page, and lighting General gave
        // two answers to "where am I"; it now lights no row.
        assert_eq!(nav_slug(parse("setup").0), "");
        assert_eq!(parse("").0, Sub::General);
    }

    /// Owner 22:51Z: the Mac icon on Devices read smaller than Windows and the phone. Measured from the SVGs: the Apple
    /// glyph's points span 13.35 in y of its 16 box; the phone is the brand's glyph (contract change, Nov 19: icons.json
    /// names Hugeicons SmartPhone01), 1.667 to 18.333 on its 20 grid plus the 1.25 stroke. Drawn scaled, the Apple's ink
    /// is the phone's height.
    #[test]
    fn the_mac_icon_is_drawn_as_tall_as_the_phone() {
        let icons = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
        let apple = std::fs::read_to_string(icons.join("brand-apple.svg")).unwrap();
        let d: String = apple.split("d=\"").skip(1).map(|p| p.split('"').next().unwrap().to_string()).collect::<Vec<_>>().join(" ");
        let nums: Vec<f32> = d.replace(|c: char| c.is_ascii_alphabetic(), " ").split_whitespace().filter_map(|n| n.parse().ok()).collect();
        let ys: Vec<f32> = nums.iter().skip(1).step_by(2).copied().collect();
        let apple_h = ys.iter().cloned().fold(f32::MIN, f32::max) - ys.iter().cloned().fold(f32::MAX, f32::min);
        let phone = std::fs::read_to_string(icons.join("phone.svg")).unwrap();
        assert!(phone.contains("viewBox=\"0 0 20 20\"") && phone.contains("stroke-width=\"1.25\""), "the phone is on the 20 grid at the family stroke");
        assert!(phone.contains("M11.25 1.667") && phone.contains("18.333"), "the phone's top and bottom, as measured");
        let phone_h = (18.333 - 1.667 + 1.25) / 20.0 * 16.0;
        assert!((apple_h * ui::APPLE_SCALE - phone_h).abs() < 0.2, "apple {apple_h} x {} vs phone {phone_h}", ui::APPLE_SCALE);
    }

    /// Owner 22:51Z: Add agent did nothing. It opens the add flow, and the agents it adds are kept a line each.
    #[test]
    fn add_agent_has_its_own_page_and_keeps_what_it_added() {
        assert_eq!(parse("agents/new").0, Sub::AgentNew);
        assert_eq!(nav_slug(Sub::AgentNew), "providers");
        assert!(!GROUPS.iter().flat_map(|(_, rows)| rows.iter()).any(|r| r.0 == "agents"), "Agents left the rail for Models' tabs");
        // Contract change (Nov 23): Modes left the tabs; its controls saved where nothing in the core reads them.
        // Contract change (a model list sat under the highlighted Providers tab, and "Agents"
        // named the Pilots and the coding CLIs both; the coordinator's call: a "Models" tab, and "Coding apps").
        // Contract change (the owner on that tab: "I feel like it shouldn't be called Models"): it sets which models
        // the model menu shows, so "Model menu". The first tab said the page's own title again; it lists each
        // provider's sign-ins, so "Accounts".
        assert_eq!(developer::MODELS_TABS.map(|t| t.0), ["Accounts", "Model menu", "Coding apps", "Rules"]);
        let list = vec![("OpenAI".into(), "GPT-6 Luna".into(), "High".into()), ("Anthropic".into(), "Opus 5.5".into(), "Medium".into())];
        assert_eq!(state::agents_from(&state::agents_to(&list)), list);
    }

    /// Owner 22:51Z: the providers screen was unclear after connect. Each row says who it is connected as, read from
    /// the CLI's own status words, never a key.
    #[test]
    fn a_provider_says_who_it_is_connected_as_from_its_status() {
        use clis::account_of;
        assert_eq!(account_of("codex", "Logged in using ChatGPT\n").as_deref(), Some("ChatGPT"));
        assert_eq!(account_of("codex", "\nLogged in using an API key - sk-proj-***ABCD\n").as_deref(), Some("API key"));
        assert_eq!(account_of("codex", "Not logged in"), None);
        assert_eq!(account_of("claude", r#"{"loggedIn": true, "authMethod": "claude.ai", "email": "ana@example.com"}"#).as_deref(), Some("ana@example.com"));
        assert_eq!(account_of("claude", r#"{"loggedIn": true, "subscriptionType": "max", "rateLimitTier": "default_claude_max_20x"}"#).as_deref(), Some("Max 20x"));
        // Contract change (the Developer page repeated Providers; the coordinator's call: drop the long
        // page): its provider rows and their "Connected as" line went with it; Providers says who each one is signed in
        // as (`providers::summary`, tested there).
    }

    /// Tools and Memory read bunched. The Settings nav and the sidebar nav draw their labels one
    /// icon gap (the kit's `units::nav`) after their icons, measured on a drawn window.
    /// Windows kept an empty row for the macOS traffic lights. On Windows the
    /// workspace switcher sits on the search's row, left of the glyph; on macOS it keeps its own row under the lights.
    #[gpui::test]
    fn on_windows_the_workspace_switcher_sits_on_the_search_row(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        for chrome in [nova_shell::Chrome::Win, nova_shell::Chrome::Mac] {
            let (_nova, cx) = cx.add_window_view(move |_, _| crate::Nova::new(Route::SettingsPage("general".into()), chrome));
            cx.run_until_parked();
            // Contract change (Search is a nav row under New): the head row's glyph is the sidebar button.
            let (ws, search, nav) = (cx.debug_bounds("sb-workspace").unwrap(), cx.debug_bounds("sb-toggle").unwrap(), cx.debug_bounds("nav-0-label").unwrap());
            let same_row = (ws.center().y - search.center().y).abs() < gpui::px(1.);
            assert_eq!(same_row, chrome == nova_shell::Chrome::Win, "{chrome:?}: switcher {ws:?}, search {search:?}");
            // Contract change (merge of lane M2): on macOS the head's glyph is the frame's one sidebar button at 84, beside
            // the window buttons, on another row from the switcher; only Windows puts the switcher left of it.
            assert!((chrome == nova_shell::Chrome::Mac || ws.right() <= search.left()) && nav.top() > ws.bottom(), "{chrome:?}: left of the search, the nav under it");
        }
    }

    /// 1037 (a link to Pointcast and to microphone setup is enough): Voice draws a Pointcast
    /// row whose note is visible text (no hover), with a button that opens Pointcast and one for microphone access.
    #[gpui::test]
    fn voice_links_to_pointcast_and_microphone_setup(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("voice".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        for sel in ["v-pointcast", "v-pointcast-open", "v-mic-access"] {
            assert!(cx.debug_bounds(sel).is_some(), "{sel} drawn without a hover");
        }
        assert!(you::POINTCAST_NOTE.len() <= 48, "the note fits on one line beside the two buttons");
    }

    /// PR 1193 review: both Pointcast targets are macOS only (Windows would show a ShellExecute error), so the row is
    /// not drawn under a Windows chrome.
    #[gpui::test]
    fn voice_has_no_pointcast_row_off_the_mac(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("voice".into()), nova_shell::Chrome::Win));
        cx.run_until_parked();
        assert!(cx.debug_bounds("v-mode").is_some(), "the Voice page is drawn");
        for sel in ["v-pointcast", "v-pointcast-open", "v-mic-access"] {
            assert!(cx.debug_bounds(sel).is_none(), "{sel} not drawn off the Mac");
        }
    }

    /// The Settings nav rail was small (sections bigger) and switching tabs looks blurry. The rail is
    /// wider with bigger group labels and 30 px rows, and every label sits on a whole pixel (601 put them on halves).
    #[gpui::test]
    fn the_settings_nav_is_wide_with_big_rows_on_whole_pixels(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let b = |cx: &mut gpui::VisualTestContext, sel: &str| {
            let sel: &'static str = Box::leak(sel.to_string().into_boxed_str());
            cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"))
        };
        let mut tops = Vec::new();
        for (_, items) in GROUPS.iter() {
            for (slug, ..) in items.iter() {
                let r = b(cx, &format!("settings-nav-{slug}-label"));
                assert_eq!((f32::from(r.top()).fract(), f32::from(r.left()).fract()), (0.0, 0.0), "{slug}: on a whole pixel");
                tops.push(f32::from(r.top()));
            }
        }
        assert_eq!(tops[2] - tops[1], NAV_ROW, "rows 30 apart");
        const { assert!(NAV_ROW >= 30.0 && NAV_W >= 240.0, "bigger rows, a wider rail") };
        // Contract change (Reason 06): Settings opens on Overview, the first row, its group drawn with no label as Reason's top group; the next group's label is measured.
        assert!(cx.debug_bounds("settings-group-0").is_none(), "the first group has no label");
        let group = b(cx, "settings-group-1");
        assert!(f32::from(group.size.height) > nova_kit::typeface::Role::LABEL.size.ceil(), "group labels bigger than 11.5: {group:?}");
        assert_eq!(f32::from(group.top()).fract(), 0.0);
        // Contract change (follow Reason's sizes as well as its colours): the rail's group label is Reason's ("API",
        // "Subscription": 14 / 420 on its live Settings), as wide as that type sets it; it was 13 / 500.
        const REASON_GROUP_SIZE: f32 = 14.0;
        let reason = nova_kit::typeface::Role { size: REASON_GROUP_SIZE, weight: nova_kit::typeface::UI_WEIGHT, mono: false };
        let name = GROUPS[1].0;
        let want = cx.update(|w, _| nova_kit::typeface::text_width(name, reason, w));
        assert!((f32::from(group.size.width) - want).abs() < 1.0, "{name}: {} wide, Reason's group label sets it {want}", f32::from(group.size.width));
    }

    #[gpui::test]
    fn the_settings_nav_and_the_sidebar_share_one_icon_gap(cx: &mut gpui::TestAppContext) {
        use nova_kit::units::nav;
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let left = |cx: &mut gpui::VisualTestContext, sel: &'static str| f32::from(cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn")).left());
        // The sidebar's rows start ROW_X in (Reason R2: 8); the Settings nav's 10 into the nav after the sidebar and its hairline.
        // Contract change (Search is a row under New): Home is nav 2.
        let home = left(cx, "nav-2-label") - nova_shell::sidebar::ROW_X;
        assert_eq!(home, nav::label_x(nova_shell::sidebar::NAV_ICON_X, nova_shell::sidebar::NAV_ICON));
        // Contract change (people manage memory from Home, beside its docs and usage): Memory left the Settings nav for Home's switch.
        for sel in ["settings-nav-tools-label", "settings-nav-pilots-label", "settings-nav-providers-label", "settings-nav-general-label"] {
            let x = left(cx, sel) - (nova_kit::units::sidebar_w() + 1.0) - 10.0;
            assert_eq!(x - (NAV_ICON_X + NAV_ICON), nav::ICON_GAP, "{sel}: label {x} after its icon");
        }
        assert_eq!(home - (nova_shell::sidebar::NAV_ICON_X + nova_shell::sidebar::NAV_ICON), nav::ICON_GAP, "the sidebar keeps the same gap");
        // Contract change (no bar under Pin; the header speaks for
        // itself): no line under the nav either (it was one soft fade there), and no
        // divider over any section or Direct. The nav's last row is nav 2 (New, Search, Home).
        assert!(cx.debug_bounds("nav-2-label").is_some() && cx.debug_bounds("section-title-0").is_some(), "the nav and the first section draw");
        assert!(cx.debug_bounds("nav-fade").is_none(), "no line between the nav and the first section");
        for gone in ["section-fade-0", "section-fade-1", "section-fade-2"] {
            assert!(cx.debug_bounds(gone).is_none(), "{gone}: no divider over a section or Direct");
        }
    }

    /// Settings is full size, not a small side frame. The page column fills the body
    /// between its insets on the reference window and grows with a wider one.
    #[gpui::test]
    fn settings_pages_fill_the_content_area(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext as _;
        cx.update(nova_kit::theme::init);
        // Contract change (Good Company BRAND 18): a page of plain rows stops at 736; a table page still fills to 880.
        // Tools became a page of rows (736) on Nov 19; Workspaces is still a table page.
        for (slug, w) in [("workspaces", 1404.0), ("workspaces", 1920.0)] {
            let size = gpui::size(gpui::px(w), gpui::px(864.0));
            let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), size))), ..Default::default() };
            let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| crate::Nova::new(Route::SettingsPage(slug.into()), nova_shell::Chrome::Mac))).unwrap());
            let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
            vcx.run_until_parked();
            let body = vcx.debug_bounds("settings-scroll").expect("settings body drawn");
            let col = vcx.debug_bounds("settings-column").expect("settings column drawn");
            let (bw, cw) = (f32::from(body.size.width), f32::from(col.size.width));
            let want = (bw - 2.0 * ui::PAGE_INSET).min(ui::COLUMN_MAX);
            assert!((cw - want).abs() <= 1.0, "{slug} at {w}: column {cw} fills the body {bw} less its insets, up to the 880 column ({want})");
            assert!(cw > ui::COLUMN, "{slug} at {w}: wider than the old 760 frame ({cw})");
        }
    }

    /// Tools setup says who the tools are for and what can access them: every connected tool card has a
    /// Who can use it row (the Pilots from 614b's switches). #771: a service the Connectors list draws has no card, and
    /// an unconnected card has no row.
    /// Contract change (minimal friction: the audience line under the title repeated what each card's row says): no
    /// audience line under the title; each card's Who can use it row says it.
    #[gpui::test]
    fn tools_say_who_they_are_for_and_who_can_use_each(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-column").is_some(), "control: the page drew");
        assert!(cx.debug_bounds("tools-audience").is_none(), "no audience line under the title");
        // A service with a row of its own (a connector, or one that comes through an agent) has no tile.
        let row = |brand: &str| nova_data::seq_shell::connectors::CATALOG.iter().any(|k| k.id == brand) || nova_data::seq_shell::through_agents::SERVICES.iter().any(|s| s.0 == brand);
        let cards = data::tools_for(1).into_iter().filter(|&i| !row(data::TOOLS[i].brand));
        let cards: Vec<usize> = cards.collect();
        // Contract change (services connect through the person's agents): Calendar is a row now, so of the
        // tools with an account only X is still a tile (was two).
        assert!(!cards.is_empty(), "control: a tile to read");
        for i in cards {
            let sel: &'static str = Box::leak(format!("tool-who-{i}").into_boxed_str());
            assert!(cx.debug_bounds(sel).is_some(), "{sel}: tool {i} says who can use it");
        }
    }

    /// Switching themes shows a skeleton preview of each: three cards (Light, Dark, System), each
    /// its word whole under it; a click on Dark turns the app dark and rings that card. Contract change (Nov 23, after
    /// Reason's Overview): the three are tiles of one size that share the column's width.
    #[gpui::test]
    fn theme_cards_preview_each_theme_and_a_click_switches(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("appearance".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        for (i, word) in ["Light", "Dark", "System"].iter().enumerate() {
            let card = cx.debug_bounds(Box::leak(format!("theme-card-{i}").into_boxed_str())).unwrap_or_else(|| panic!("theme-card-{i} drawn"));
            let first = cx.debug_bounds("theme-card-0").unwrap();
            // Pixel snapping can give one tile half a pixel more.
            assert!((f32::from(card.size.width) - f32::from(first.size.width)).abs() <= 1. && f32::from(card.size.height) == general::THEME_TILE_H, "{word}: one tile size: {card:?} {first:?}");
            let w = cx.debug_bounds(Box::leak(format!("theme-word-{i}").into_boxed_str())).unwrap_or_else(|| panic!("{word} under its card"));
            assert!(w.top() >= card.bottom(), "{word} sits under its card");
            let text = cx.update(|window, _| {
                let run = window.text_style().to_run(word.len());
                f32::from(window.text_system().shape_line((*word).into(), u(Role::SECONDARY.size), &[run], None).width)
            });
            assert!(f32::from(w.size.width) + 0.5 >= text, "{word} is whole");
        }
        let dark = cx.debug_bounds("theme-card-1").unwrap();
        cx.simulate_click(dark.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| nova_kit::ActiveTheme::theme(cx).mode), nova_kit::theme::Mode::Dark, "the Dark card turns the app dark");
    }

    /// 601g, rewritten Nov 23 (the "Mode" label is gone; the tiles are the choice): at the minimum window the three
    /// tiles still sit side by side inside the column, one width each, and each word is whole under its tile.
    #[gpui::test]
    fn the_theme_tiles_fit_the_minimum_window(cx: &mut gpui::TestAppContext) {
        let mut vcx = drawn_at("appearance", nova_kit::units::WINDOW_MIN_W, cx);
        let (row, col) = (vcx.debug_bounds("theme-row").expect("the tiles"), vcx.debug_bounds("settings-column").unwrap());
        assert!(row.left() >= col.left() - gpui::px(0.5) && row.right() <= col.right() + gpui::px(0.5), "the tiles stay in the column: {row:?} {col:?}");
        let tiles: Vec<_> = (0..3).map(|i| vcx.debug_bounds(Box::leak(format!("theme-card-{i}").into_boxed_str())).unwrap()).collect();
        for t in &tiles {
            assert!((f32::from(t.size.width) - f32::from(tiles[0].size.width)).abs() <= 1. && f32::from(t.size.width) > 100., "one width, not squeezed: {tiles:?}");
            assert!((t.top() - tiles[0].top()).abs() < gpui::px(0.5), "side by side: {tiles:?}");
        }
        for (i, word) in ["Light", "Dark", "System"].iter().enumerate() {
            let w = vcx.debug_bounds(Box::leak(format!("theme-word-{i}").into_boxed_str())).unwrap();
            let need = vcx.update(|win, _| ui::text_w(word, Role::SECONDARY, win));
            assert!(f32::from(w.size.width) + 0.5 >= need, "{word} is whole");
        }
    }

    /// After Reason's Appearance overview: the theme tiles span the column the rows do, the code font is
    /// part of Look rather than a section of its own, and no row shows a fixed value with nothing to choose.
    #[gpui::test]
    fn appearance_is_the_tiles_then_one_look_group(cx: &mut gpui::TestAppContext) {
        let mut vcx = drawn("appearance", cx);
        let (tiles, row) = (vcx.debug_bounds("theme-row").expect("the tiles"), vcx.debug_bounds("accent-row").expect("Signal"));
        assert!((tiles.left() - row.left()).abs() < gpui::px(1.) && (tiles.right() - row.right()).abs() < gpui::px(1.), "the tiles span the rows' width: {tiles:?} {row:?}");
        assert!(tiles.bottom() < row.top(), "the tiles come first");
        let (font, sidebar) = (vcx.debug_bounds("code-font-family-row").expect("Code font"), vcx.debug_bounds("section-head-Sidebar").unwrap());
        assert!(font.bottom() <= sidebar.top() && font.top() > row.top(), "the code font sits in Look, before Sidebar");
        assert!(vcx.debug_bounds("section-head-Code font").is_none(), "no Code font section of its own");
        assert!(vcx.debug_bounds("keep-unread").is_none(), "no row that offers nothing to choose");
    }

    /// 604/601 dark: a near-black fill (the workspace tile, the black accent swatch) vanishes on the dark ground
    /// without a hairline ring; each one paints it. (Members' avatars left Settings with its page, for Team.)
    #[gpui::test]
    fn dark_swatches_and_avatars_have_a_hairline_ring(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            cx.set_global(nova_kit::Theme::dark());
        });
        let dark = nova_kit::Theme::dark();
        fn ringed(vcx: &mut gpui::VisualTestContext, fill: u32, size: f32, want_border: gpui::Hsla, what: &str) {
            // `drawn` re-inits the theme light; paint this window dark again.
            vcx.update(|w, cx| {
                cx.set_global(nova_kit::Theme::dark());
                w.refresh();
            });
            vcx.run_until_parked();
            let scale = vcx.update(|w, _| w.scale_factor());
            let quads = vcx.update(|w, _| w.painted_quads());
            // GPUI paints a bordered div as two quads: the fill (no border widths) and the ring (transparent fill, the
            // border colour and widths), so each is its own check.
            let want = gpui::Background::from(gpui::rgb(fill));
            let same_size = |q: &gpui::Quad| (q.bounds.size.width.0 - size * scale).abs() <= 1.0 && (q.bounds.size.height.0 - size * scale).abs() <= 1.0;
            let tile = quads.iter().any(|q| same_size(q) && q.background == want);
            let ring = quads.iter().any(|q| same_size(q) && q.border_color == want_border && q.border_widths.left.0 > 0.);
            assert!(tile && ring, "{what}: the {size} px fill {fill:#08x} paints its ring {want_border:?} (tile {tile}, ring {ring})");
        }
        let mut vcx = drawn("workspaces", cx);
        ringed(&mut vcx, 0x2a2a2e, 28.0, dark.avatar_ring, "the Harbor tile");
        let mut vcx = drawn("appearance", cx);
        // The swatch's ring is text3 at 60% (audit r9: the ink dot must not vanish on the dark card), not border_control.
        // Good Company: the ink signal is the mode's own ink, so on dark the swatch is 0xf5f5f5, and still ringed.
        ringed(&mut vcx, 0xf5f5f5, 20.0, dark.text3.opacity(0.6), "the ink signal swatch");
    }

    // The capital-C rule for visible strings reads every file of the crate now (531): `copy_rules.rs`.

    /// "Ship switches with their behaviour or not at all": every switch and choice a Models tab draws saves to a key
    /// the core keeps (`real::home`) or acts on, never only to this device's UI store, where nothing reads it. Derived
    /// from MODELS_TABS, so a new tab is checked without a list.
    #[gpui::test]
    fn every_models_tab_control_reaches_the_core(cx: &mut gpui::TestAppContext) {
        let mut dead = Vec::new();
        for (name, slug) in developer::MODELS_TABS {
            ui::DRAWN_KEYS.with(|k| k.borrow_mut().clear());
            let _ = drawn(slug, cx);
            for key in ui::DRAWN_KEYS.with(|k| k.borrow().clone()) {
                if real::home(&key).is_none() && !matches!(key.as_str(), "start_at_login" | "keep_awake") {
                    dead.push(format!("{name}: {key}"));
                }
            }
        }
        dead.sort();
        dead.dedup();
        assert!(dead.is_empty(), "Models controls that save where nothing reads them: {dead:?}");
    }

    /// New-thread plan slice 5 (Nov 23): Devices' choice is "Pilots run on", the `sandbox` key the core's
    /// `pilot_place` reads, never `main_space`, which nothing read. Every key the page draws reaches the core.
    #[gpui::test]
    fn devices_choices_reach_the_core(cx: &mut gpui::TestAppContext) {
        ui::DRAWN_KEYS.with(|k| k.borrow_mut().clear());
        let _ = drawn("devices", cx);
        let keys = ui::DRAWN_KEYS.with(|k| k.borrow().clone());
        assert!(keys.iter().any(|k| k == "sandbox"), "Pilots run on saves the sandbox key: {keys:?}");
        let dead: Vec<&String> = keys.iter().filter(|k| real::home(k).is_none()).collect();
        assert!(dead.is_empty(), "Devices choices that save where nothing reads them: {dead:?}");
        assert_eq!(where_::PILOTS_RUN_ON, "Pilots run on");
    }

    /// Orchestrator on after-617 (Nov 23): Devices says its name once (the list's head names what its switches mean),
    /// and a computer's presence has one source.
    /// Contract change ("Connected" in green, "Offline, last seen 5m ago" in grey, beside the name): the
    /// state and when it was seen are the words beside the name, so the line says neither; it was "Seen ..." in the line.
    /// Contract change (online is just a green status mark): the state is a dot beside the name
    /// and its words the dot's tip; the line says none of it (it said "Direct link", "Via relay").
    #[gpui::test]
    fn devices_says_its_name_once_and_presence_once(cx: &mut gpui::TestAppContext) {
        let mut vcx = drawn("devices", cx);
        assert!(vcx.debug_bounds("section-head-Devices").is_none(), "no section label says the title again");
        assert!(vcx.debug_bounds(where_::LIST_HEAD_SEL).is_some(), "the list's head says what its switches do");
        // Contract change (the bots are "Pilots", never "agents": "Where Pilots run", "Run Pilots on this
        // computer"): the head names the Pilots its switches let run there.
        assert!(where_::LIST_HEAD.contains("Pilots"), "{}", where_::LIST_HEAD);
        for d in data::devices() {
            let seen = d.line.to_lowercase().contains("seen");
            assert!(!(d.online && seen), "{} reads Online and {}", d.name, d.line);
        }
        let now = nova_data::now_ms();
        for (online, path) in [(true, Some("relay")), (true, Some("direct")), (true, None), (false, None), (false, Some("relay"))] {
            let d = nova_data::seq_shell::peers::devices::DeviceRow { key: "k".into(), name: "Studio".into(), this: false, online, seen_at: Some(now), path: path.map(Into::into), memory: None, synced_at: None, folder: None, pair_number: None, agents: vec![], remote: false, account: false, form: None };
            let line = where_::device_line(&d, now);
            assert!(line.is_empty(), "a line repeats the state: {line}");
        }
        assert_eq!(where_::presence_word(false, Some(3_600_000)).0, "Offline, last seen 1h ago", "the dot's tip: when it was seen");
    }

    /// The light/dark switch had gone slow again. The crossfade redraws Appearance on every frame, and the
    /// Code font row asked the system for every installed font on each one (a CoreText walk, about 15 ms on the Mac:
    /// every fade frame went over 16 ms). The faces are listed once; later frames reuse them.
    #[gpui::test]
    fn appearance_lists_the_installed_fonts_once_not_per_frame(cx: &mut gpui::TestAppContext) {
        code_font::FONT_SCANS.with(|n| n.set(0));
        let mut vcx = drawn("appearance", cx);
        assert!(vcx.debug_bounds("code-font-family-row").is_some(), "the Code font row is drawn");
        // The crossfade's frames: each refreshes the window, so the page renders again.
        for _ in 0..5 {
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            });
        }
        let scans = code_font::FONT_SCANS.with(|n| n.get());
        assert_eq!(scans, 1, "six frames of Appearance asked for every font {scans} times");
    }

    /// Opens Settings at `slug` in a 1404 by 864 window, as the scenes draw it.
    fn drawn(slug: &str, cx: &mut gpui::TestAppContext) -> gpui::VisualTestContext {
        drawn_at(slug, 1404.0, cx)
    }

    /// `drawn` in a window `width` wide.
    fn drawn_at(slug: &str, width: f32, cx: &mut gpui::TestAppContext) -> gpui::VisualTestContext {
        use gpui::AppContext as _;
        cx.update(nova_kit::theme::init);
        let size = gpui::size(gpui::px(width), gpui::px(864.0));
        let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), size))), ..Default::default() };
        let slug = slug.to_string();
        let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| crate::Nova::new(Route::SettingsPage(slug.into()), nova_shell::Chrome::Mac))).unwrap());
        let vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        vcx
    }

    /// The look is a grid of the shared face that fits its card (#347); the colours are the Pilot palette's eight (bm3).
    /// Contract change (ui-r4 finding 17): the stepper's footer, step labels and Effort rows this test read are gone (the
    /// one flow's footer is `describe::tests::the_footer_is_one_decision_row_on_every_step`); the grid and the colour
    /// dots are the Look page's, so they are read there.
    #[gpui::test]
    fn the_look_grid_and_its_colours(cx: &mut gpui::TestAppContext) {
        let mut vcx = drawn("pilots/researcher/mark", cx);
        let b = |vcx: &mut gpui::VisualTestContext, s: &'static str| vcx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"));
        // Contract change: the Look step is the design grid (shape, one tile each) plus
        // the colour-dot row — one idiom per axis.
        let (grid, step) = (b(&mut vcx, "mark-grid"), b(&mut vcx, "settings-column"));
        assert!(grid.left() >= step.left() && grid.right() <= step.right(), "the shape grid sits inside the column: {grid:?}");
        assert!(b(&mut vcx, "colour-dots").top() >= grid.bottom(), "the colour dots sit under the shape grid");
        // Every one of the twelve shapes is shown whole, none clipped by the card, in a column as narrow as the settings
        // sheet's (605b: the card there is about 670 wide, and the last design once fell off the end).
        let (_nova, sheet) = cx.add_window_view(|_, _| crate::Nova::new(Route::NewThread, nova_shell::Chrome::Mac));
        sheet.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(964.)));
        sheet.update(|w, cx| open_sheet("pilots/researcher/mark", w, cx));
        for _ in 0..3 {
            sheet.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            });
        }
        sheet.run_until_parked();
        let mut narrow = sheet.clone();
        assert!(b(&mut narrow, "mark-grid").size.width < gpui::px(760.), "control: the sheet's card is narrower than the page's");
        for v in [&mut vcx, &mut narrow] {
            let grid = b(v, "mark-grid");
            for i in 0..nova_kit::marks::Shape::ALL.len() {
                let sel: &'static str = Box::leak(format!("mark-tile-box-{i}").into_boxed_str());
                let tile = b(v, sel);
                assert!(tile.right() <= grid.right() && tile.bottom() <= grid.bottom(), "shape {i} lies inside the grid: {tile:?} in {grid:?}");
            }
        }
        // Contract change (too few colours to choose from; was bm3's eight): the Pilot
        // palette's eight, then the vivid row's ten, blue and red still out.
        // Contract change (purples, pinks and greens sit together, not one long row and then four under; twelve split
        // six and six): the eight are
        // twelve, in hue order (kit `the_offered_colours_run_round_the_hue_wheel`), six and six; a Pilot palette colour
        // the twelve dropped is worn as its nearest, so every one of the eight still draws as an offered colour.
        let offered: Vec<usize> = pilots::colour_choices().collect();
        for c in nova_kit::marks::PILOT_COLOURS {
            assert!(offered.contains(&nova_kit::marks::WEARS[c]), "Pilot colour {c} wears an offered one: {offered:?}");
        }
        assert_eq!(offered.len(), 12, "six and six: {offered:?}");
        let mut rows: Vec<(i32, usize)> = Vec::new();
        for c in &offered {
            let sel: &'static str = Box::leak(format!("colour-dot-{c}").into_boxed_str());
            let top = f32::from(b(&mut vcx, sel).top()).round() as i32;
            match rows.iter_mut().find(|r| r.0 == top) {
                Some(r) => r.1 += 1,
                None => rows.push((top, 1)),
            }
        }
        assert!(rows.len() > 1 && rows.iter().all(|r| r.1 == rows[0].1), "the colours lie in equal rows: {rows:?}");
    }

    /// The twelve shapes lie in two rows of six at the smallest window at Large too (they wrapped five, five and two
    /// there, and the page grew a row). The planted control: tops in five, five and two read as three rows.
    #[gpui::test]
    fn the_shapes_lie_in_two_rows_of_six_at_the_smallest_window_at_large(cx: &mut gpui::TestAppContext) {
        let rows = |tops: &[i32]| {
            let mut rows: Vec<(i32, usize)> = Vec::new();
            for &top in tops {
                match rows.iter_mut().find(|r| r.0 == top) {
                    Some(r) => r.1 += 1,
                    None => rows.push((top, 1)),
                }
            }
            rows.into_iter().map(|r| r.1).collect::<Vec<_>>()
        };
        assert_eq!(rows(&[0, 0, 0, 0, 0, 9, 9, 9, 9, 9, 18, 18]), vec![5, 5, 2], "control: five, five and two");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Large, cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("pilots/researcher/mark".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_MIN_W), gpui::px(1064.)));
        for _ in 0..3 {
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            });
        }
        vcx.run_until_parked();
        let grid = vcx.debug_bounds("mark-grid").expect("the grid drawn");
        let mut tops = Vec::new();
        for i in 0..nova_kit::marks::Shape::ALL.len() {
            let sel: &'static str = Box::leak(format!("mark-tile-box-{i}").into_boxed_str());
            let tile = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
            assert!(tile.left() >= grid.left() && tile.right() <= grid.right(), "shape {i} lies inside the grid: {tile:?} in {grid:?}");
            tops.push(f32::from(tile.top()).round() as i32);
        }
        cx.update(|cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Default, cx));
        assert_eq!(rows(&tops), vec![6, 6], "two rows of six: {tops:?}");
    }

    /// Contract change: modes are automatic — the state machine plays them and
    /// nobody picks one, so the editor page is the mark card alone (one grid of faces and bodies,
    /// the colour dots under it); #434's legend goes away with the Body card.
    #[gpui::test]
    fn the_mark_editor_is_mark_and_colour_nothing_else(cx: &mut gpui::TestAppContext) {
        let mut vcx = drawn("pilots/researcher/mark", cx);
        for st in nova_kit::marks::State::ALL {
            let sel: &'static str = Box::leak(format!("mode-{}", st.name()).into_boxed_str());
            assert!(vcx.debug_bounds(sel).is_none(), "{sel}: no modes section on the editor");
        }
        assert!(vcx.debug_bounds("mark-grid").is_some() && vcx.debug_bounds("colour-dots").is_some(), "the mark card draws");
    }

    /// How Pilots move is the person's to set. Rewritten for Good Company (BRAND.md 18 and 19): the
    /// "Pilot motion" switch on General became Appearance, "Motion" (System, On, Off), which holds the Pilots and the
    /// shimmer together; the stored switch still defaults to on.
    #[gpui::test]
    fn appearance_offers_motion_and_steps(cx: &mut gpui::TestAppContext) {
        let mut vcx = drawn("appearance", cx);
        for row in ["motion-row", "steps-of-a-run", "rows-per-section", "bigger-pilot-rows", "two-line-threads", "theme-row", "accent-row", "code-font-family-row"] {
            assert!(vcx.debug_bounds(row).is_some(), "Appearance has the {row} row");
        }
        vcx.update(|_, cx| assert!(super::state::ui(cx).store.app("pilot_motion").on(), "on by default"));
        let mut vcx = drawn("general", cx);
        assert!(vcx.debug_bounds("theme-row").is_none() && vcx.debug_bounds("start-login").is_some(), "General keeps startup and updates, not the look");
    }

    /// Council run 3 (hierarchy), retuned by UI-RULES 10 batch 2 and Reason R1 (SOT Type scale): the page head 26/500
    /// (BRAND 5: Funnel Display at 26, audit r2 #55),
    /// Settings section heads 15/500, the selected nav row 14/600 and the others the row role 14/420.
    /// Empty-state filler in a page's own words: a "No ..." or "Nothing ..." line that says "yet", or a bare "No X".
    fn filler(src: &str) -> Vec<String> {
        let mut out = Vec::new();
        for line in src.lines().filter(|l| !l.trim_start().starts_with("//")) {
            let line = line.replace("\\\"", "");
            for (i, lit) in line.split('"').enumerate() {
                let words = lit.split_whitespace().count();
                let yet = (lit.starts_with("No ") || lit.starts_with("Nothing ")) && lit.contains(" yet");
                if i % 2 == 1 && (yet || (lit.starts_with("No ") && words == 2)) {
                    out.push(lit.to_string());
                }
            }
        }
        out
    }

    /// The rule for every lane (COMMON.md): people can read an interface without help, so it carries minimal
    /// friction.
    /// No empty-state filler ("No X yet") on Import, Profile, Members, Providers or Tools.
    #[test]
    fn settings_pages_say_no_empty_filler() {
        // Planted controls: the scan finds filler in code and passes it in a comment or a longer answer to a search.
        assert_eq!(filler("let s = \"No tools yet\";\nlet t = \"No invitations\";"), ["No tools yet", "No invitations"]);
        assert!(filler("// \"No tools yet\"\nlet s = \"No members match\";").is_empty());
        for (file, src) in [("account.rs", include_str!("account.rs")), ("providers.rs", include_str!("providers.rs")), ("tools.rs", include_str!("tools.rs"))] {
            assert!(filler(src).is_empty(), "{file}: {:?}", filler(src));
        }
    }

    #[gpui::test]
    fn general_reads_title_then_section_then_setting(cx: &mut gpui::TestAppContext) {
        use gpui::FontWeight;
        use nova_kit::typeface::Role;
        assert_eq!((Role::PAGE_HEAD.size, Role::PAGE_HEAD.weight), (26.0, FontWeight::MEDIUM));
        // Good Company type table, lighter: heads 15/500, rows 14/420, the picked row 14/500.
        assert_eq!((Role::SECTION_HEAD.size, Role::SECTION_HEAD.weight), (15.0, FontWeight::MEDIUM));
        assert_eq!((ListRow::MARKED_ROLE.size, ListRow::MARKED_ROLE.weight), (14.0, FontWeight::MEDIUM));
        assert_eq!((Role::ROW.size, Role::ROW.weight), (14.0, nova_kit::typeface::UI_WEIGHT), "unselected rows at the row role");
        let mut vcx = drawn("general", cx);
        let h = |vcx: &mut gpui::VisualTestContext, sel: &'static str| f32::from(vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn")).size.height);
        // Contract change (copy reason-ref/09-settings): the title at the settings title role (17), the
        // section label the quiet 13 line.
        // Nov 23 2026: each line box is its BRAND 5 line, 17 on 22 and 12 on 16.
        // Contract change (the larger Settings did not read as larger): the title at 20.
        assert_eq!(h(&mut vcx, "settings-title"), nova_kit::typeface::line_of(ui::PAGE_TITLE), "the page title is drawn at 20, on its own line");
        assert_eq!(h(&mut vcx, "card-head-title"), nova_kit::typeface::line_of(ui::SECTION_TITLE), "a section label is drawn at 12, on its 16 line");
        assert_eq!((ui::SECTION_TITLE.size, ui::SECTION_TITLE.weight), (12.0, nova_kit::typeface::UI_WEIGHT));
        for sel in ["settings-nav-general-bar", "settings-nav-providers-bar", "settings-nav-pilots-bar", "settings-nav-tools-bar"] {
            assert!(vcx.debug_bounds(sel).is_none(), "{sel}: the selected nav row paints no accent bar, only its fill");
        }
    }

    /// 776: the setup chat (627) is no nav page, so no row is drawn selected, and the rows sit where General has them.
    #[gpui::test]
    fn the_setup_chat_selects_no_nav_row_and_keeps_the_rows_still(cx: &mut gpui::TestAppContext) {
        let rows = ["settings-nav-general-label", "settings-nav-pilots-label", "settings-nav-devices-label"];
        let mut general = drawn("general", cx);
        assert!(general.debug_bounds("settings-nav-selected").is_some(), "General lights General");
        let at: Vec<_> = rows.iter().map(|s| general.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn")).origin).collect();
        let mut setup = drawn("setup", cx);
        assert!(setup.debug_bounds("settings-nav-selected").is_none(), "the setup chat selects no nav row");
        let now: Vec<_> = rows.iter().map(|s| setup.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn")).origin).collect();
        assert_eq!(now, at, "no nav row shifts when none is selected");
    }

    /// 776 round 2: in a window too narrow for the nav, the setup chat (no nav row) is drawn, not a panic. It names
    /// itself in a breadcrumb back to Settings and leaves no row to refocus on the way back.
    #[gpui::test]
    fn the_setup_chat_draws_in_a_window_too_narrow_for_the_nav(cx: &mut gpui::TestAppContext) {
        let mut vcx = drawn_at("setup", super::NAV_SHOWS_FROM - 100., cx);
        assert!(vcx.debug_bounds("settings-nav-general-label").is_none(), "the nav is hidden at this width");
        assert!(vcx.debug_bounds("header-crumb-back").is_some(), "the setup chat has a breadcrumb back to Settings");
        assert_eq!(vcx.update(|_, cx| cx.default_global::<super::NavFocus>().back_to.clone()), None, "no nav row to return focus to");
    }

    /// General said "Nova 0.2.0" (seq-shell's crate version) while the bundle said 0.1.0. General names the
    /// version the bundle and `sequence --version` take, the native workspace's.
    #[test]
    fn general_names_the_bundle_version() {
        let manifest = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../Cargo.toml"));
        let ws = &manifest[manifest.find("[workspace.package]").unwrap()..];
        let bundle = ws.lines().find_map(|l| l.trim().strip_prefix("version = ")).unwrap().trim_matches('"');
        assert_eq!(general::version_title(None), format!("Nova {bundle}"));
    }

    /// The person picks a version. The list holds every Nova release newest first with the running one; a newer
    /// pick downloads at once, an older one asks once, in place, before it goes back.
    #[gpui::test]
    fn the_version_list_downloads_a_newer_pick_and_asks_in_place_before_going_back(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::update::{Release, UpdateState};
        let rel = |v: &str| Release { version: v.into(), notes: String::new(), url: "file:///x".into(), sha256: "00".into(), size: 3 };
        let cur = general::APP_VERSION;
        let opts: Vec<String> = general::version_options(&[rel("90.0.0"), rel("100.0.0")]).iter().map(|o| o.to_string()).collect();
        assert_eq!(opts, ["100.0.0", "90.0.0", cur], "newest first by semver, the running version among them");
        cx.update(nova_kit::theme::init);
        cx.update(|cx| {
            state::ensure(cx);
            cx.global_mut::<state::Ui>().update_releases = vec![rel("9.1.0"), rel(cur), rel("0.0.9")];
        });
        let mut vcx = drawn("general", cx);
        assert!(vcx.debug_bounds("update-version").is_some(), "the version list is drawn");
        assert!(vcx.debug_bounds("update-auto").is_some(), "with the automatic check's switch");
        assert!(vcx.debug_bounds("update-back").is_none(), "nothing asks before a pick");
        vcx.update(|w, cx| general::pick_version("0.0.9".into(), w, cx));
        vcx.run_until_parked();
        assert_eq!(vcx.update(|_, cx| state::ui(cx).update_back.as_ref().map(|r| r.version.clone())), Some("0.0.9".into()));
        assert!(vcx.debug_bounds("update-back").is_some(), "going back asks in place");
        assert!(vcx.update(|_, cx| state::ui(cx).update.is_none()), "and downloads nothing yet");
        vcx.update(|w, cx| general::pick_version("9.1.0".into(), w, cx));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("update-back").is_none(), "a newer pick drops the question");
        assert_eq!(vcx.update(|_, cx| state::ui(cx).update.clone()), Some(UpdateState::Ready { release: rel("9.1.0"), path: String::new() }), "and fetches that version");
        assert!(vcx.debug_bounds("update-restart").is_some(), "then offers Restart now");
    }

    /// The alert bottom right: "Nova 0.x.y is available" with Update and Later, staying until answered; the card says when
    /// it last checked.
    #[gpui::test]
    fn the_update_alert_offers_update_and_later(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::update::Release;
        assert_eq!(general::checked_words(1_000, 1_030), "Checked just now");
        assert_eq!(general::checked_words(1_000, 1_000 + 5 * 60), "Checked 5m ago");
        let r = Release { version: "9.1.0".into(), notes: String::new(), url: "file:///x".into(), sha256: "00".into(), size: 3 };
        let mut vcx = drawn("general", cx);
        vcx.update(|_, cx| nova_kit::overlays::toast(general::alert(r), cx));
        vcx.run_until_parked();
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        assert_eq!(vcx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts()), vec![SharedString::from("Nova 9.1.0 is available")]);
        let sels: Vec<String> = vcx.debug_selectors().into_iter().map(|(s, _)| s).collect();
        assert!(sels.iter().any(|s| s.ends_with("-later")) && sels.iter().any(|s| s.starts_with("toast-") && s.ends_with("-action")), "Later and Update: {sels:?}");
    }

    /// app-update-1: General's Updates card from a fake feed result: up to date (Check now), available (the version,
    /// Download and the folded notes), downloaded (Restart to update); each state draws only its own control.
    #[gpui::test]
    fn the_updates_card_shows_each_feed_result(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::update::{Release, UpdateState};
        let release = Release { version: "9.1.0".into(), notes: "Faster start.".into(), url: "file:///x".into(), sha256: "00".into(), size: 3 };
        let cur = general::APP_VERSION;
        let up = UpdateState::from_check(cur, None);
        let available = UpdateState::from_check(cur, Some(release.clone()));
        let ready = UpdateState::Ready { release: release.clone(), path: "C:/u/SequenceNova.exe".into() };
        assert_eq!(general::update_title(&up), format!("Nova {cur}, up to date"));
        assert_eq!(general::update_title(&available), "9.1.0 is available");
        assert_eq!(general::update_title(&ready), "9.1.0 is ready");
        assert_eq!(general::update_title(&UpdateState::Refused), nova_data::seq_shell::update::REFUSED, "the one sentence, no version");
        let all = ["update-up-to-date", "update-available", "update-downloading", "update-ready", "update-refused"];
        for (state, sel, control) in [(up, "update-up-to-date", "check-updates"), (available, "update-available", "update-download"), (ready, "update-ready", "update-restart"), (UpdateState::Refused, "update-refused", "check-updates")] {
            cx.update(nova_kit::theme::init);
            cx.update(|cx| {
                state::ensure(cx);
                cx.global_mut::<state::Ui>().update = Some(state.clone());
                cx.global_mut::<state::Ui>().update_checked = Some(1);
            });
            ui::DRAWN_DETAILS.with(|d| d.borrow_mut().clear());
            let mut vcx = drawn("general", cx);
            let checked = ui::DRAWN_DETAILS.with(|d| d.borrow().iter().any(|(_, s, _)| s.starts_with("Checked")));
            assert_eq!(checked, sel != "update-refused", "{sel}: when it last checked, a second line except under a refusal");
            assert!(vcx.debug_bounds(sel).is_some(), "{sel} drawn");
            for other in all.iter().filter(|o| **o != sel) {
                assert!(vcx.debug_bounds(other).is_none(), "{sel}: {other} is not drawn");
            }
            assert!(vcx.debug_bounds(control).is_some(), "{sel}: its pill {control}");
            assert_eq!(vcx.debug_bounds("update-notes").is_some(), sel == "update-available", "{sel}: notes fold only when available");
            assert!(vcx.debug_bounds("update-notes-body").is_none(), "{sel}: the notes start folded");
        }
    }

    /// A refused automatic check over an update already staged: the card says the one sentence with Check now, Restart
    /// now is gone, the release list offers nothing, and no alert shows.
    #[gpui::test]
    fn a_refused_check_shows_one_sentence_and_raises_no_alert(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::update::{Checked, Release, UpdateState, REFUSED};
        let release = Release { version: "9.1.0".into(), notes: String::new(), url: "file:///x".into(), sha256: "00".into(), size: 3 };
        cx.update(nova_kit::theme::init);
        cx.update(|cx| {
            state::ensure(cx);
            let ui = cx.global_mut::<state::Ui>();
            ui.update = Some(UpdateState::Ready { release: release.clone(), path: String::new() });
            ui.update_releases = vec![release.clone()];
            ui.update_back = Some(Release { version: "0.0.9".into(), ..release.clone() });
        });
        let mut vcx = drawn("general", cx);
        assert!(vcx.debug_bounds("update-restart").is_some() && vcx.debug_bounds("update-back").is_some(), "the control: staged, Restart now, the way back open");
        vcx.update(|_, cx| general::auto_checked(Checked { refused: Some(REFUSED), ..Checked::default() }, cx));
        vcx.run_until_parked();
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        assert_eq!(vcx.update(|_, cx| state::ui(cx).update.clone()), Some(UpdateState::Refused), "the refusal wins over the staged update");
        assert!(vcx.update(|_, cx| state::ui(cx).update_releases.is_empty()), "nothing on offer");
        assert!(vcx.debug_bounds("update-refused").is_some() && vcx.debug_bounds("check-updates").is_some());
        assert!(vcx.debug_bounds("update-restart").is_none() && vcx.debug_bounds("update-download").is_none());
        assert!(vcx.debug_bounds("update-back").is_none(), "nor the way back to an older version");
        assert!(vcx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts()).is_empty(), "no alert");
    }

    /// A start that refused a staged update says why under the Updates card's title, beside Check now, at every start
    /// until what it says stops being true: a newly staged download (the card's Ready) ends it, kept file and all;
    /// drawing the card and a check that answers do not. Control: nothing kept, nothing said.
    #[gpui::test]
    fn a_start_that_refused_an_update_says_so_until_a_new_download_is_staged(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::update::{refused, Checked, Release, UpdateState, BUSY};
        let dir = std::env::temp_dir().join(format!("start-refused-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let start = |cx: &mut gpui::TestAppContext| {
            cx.update(|cx| {
                state::ensure(cx);
                cx.global_mut::<state::Ui>().update_refusal = None;
                general::start_refusal(&dir, cx);
            })
        };
        let shown = |cx: &mut gpui::TestAppContext| cx.update(|cx| state::ui(cx).update_refusal.clone());
        cx.update(nova_kit::theme::init);
        start(cx);
        let mut vcx = drawn("general", cx);
        assert!(vcx.debug_bounds("update-start-refused").is_none(), "control: nothing kept, nothing said");
        refused::keep(&dir, BUSY);
        start(cx);
        let mut vcx = drawn("general", cx);
        assert!(vcx.debug_bounds("update-start-refused").is_some() && vcx.debug_bounds("check-updates").is_some(), "the sentence, and Check now");
        start(cx);
        assert_eq!(shown(cx), Some(BUSY.into()), "drawn once, still true: the next start says it again");
        cx.update(|cx| general::auto_checked(Checked::default(), cx));
        assert_eq!(shown(cx), Some(BUSY.into()), "a check that answers with nothing new: the update still did not go in");
        start(cx);
        assert_eq!(shown(cx), Some(BUSY.into()), "nor after a restart");
        let release = Release { version: "9.1.0".into(), notes: String::new(), url: "file:///x".into(), sha256: "00".into(), size: 3 };
        cx.update(|cx| general::set_update(Some(UpdateState::Ready { release, path: String::new() }), None, cx));
        assert_eq!(shown(cx), None, "a new download staged: a fresh try supersedes it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T41, B19, 601: Theme is three skeleton preview cards, Text size a kit Segmented; Accent is a row of plain colour circles with no words, one per
    /// accent, and picking Dark stores dark.
    #[gpui::test]
    fn general_pickers_are_circles_and_two_segmented(cx: &mut gpui::TestAppContext) {
        use crate::pages::foundations::settings::{theme_choice, ThemeChoice};
        let mut vcx = drawn("appearance", cx);
        assert!(vcx.debug_bounds("text-size-glide").is_some(), "Text size: a kit Segmented with its glide");
        assert!(vcx.debug_bounds("theme-glide").is_none(), "Theme is skeleton cards, not a segmented");
        assert!(vcx.debug_bounds("accent-glide").is_none(), "the accent control is not segmented");
        for i in 0..general::ACCENTS.len() {
            let c = vcx.debug_bounds(Box::leak(format!("accent-{i}").into_boxed_str())).unwrap_or_else(|| panic!("accent-{i}: a circle"));
            assert_eq!(f32::from(c.size.width), f32::from(c.size.height), "accent-{i}: round");
        }
        assert!(vcx.debug_bounds(Box::leak(format!("accent-{}", general::ACCENTS.len()).into_boxed_str())).is_none(), "one circle per accent");
        assert!(include_str!("general.rs").replace("\r\n", "\n").split("fn accent_ctl").nth(1).and_then(|s| s.split("\n}\n").next().map(str::to_owned)).is_some_and(|s| !s.contains("label(") && !s.contains("Segmented")), "the accent control draws no text");
        let dark = vcx.debug_bounds("theme-card-1").expect("the Dark card").center();
        vcx.simulate_click(dark, gpui::Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(vcx.update(|_, cx| theme_choice(cx)), ThemeChoice::Dark, "picking Dark stores dark");
    }

    /// The picked theme card wears a thin 1 px ring (#1523: thin, not heavy); the others a 1 px card
    /// hairline. Good Company rewrote the colour: selection is ink, because sky is kept for "needs you" alone.
    #[gpui::test]
    fn the_picked_theme_card_wears_a_thin_ink_ring(cx: &mut gpui::TestAppContext) {
        use crate::pages::foundations::settings::ThemeChoice;
        let mut vcx = drawn("appearance", cx);
        // Pick in this app first: the stored choice is process-wide and other tests change it.
        let at = 0;
        let card = vcx.debug_bounds("theme-card-0").expect("the Light card").center();
        vcx.simulate_click(card, gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let scale = vcx.update(|w, _| w.scale_factor());
        let quads = vcx.update(|w, _| w.painted_quads());
        for i in 0..ThemeChoice::ALL.len() {
            let b = vcx.debug_bounds(Box::leak(format!("theme-card-{i}").into_boxed_str())).unwrap();
            // The latest frame's quad at the card's own bounds (the list keeps earlier frames too).
            let at_card = |q: &&gpui::Quad| {
                (q.bounds.origin.x.0 - f32::from(b.origin.x) * scale).abs() <= 1.0
                    && (q.bounds.size.width.0 - f32::from(b.size.width) * scale).abs() <= 1.0
                    && (q.bounds.size.height.0 - f32::from(b.size.height) * scale).abs() <= 1.0
                    && q.border_widths.left.0 > 0.
            };
            let quad = quads.iter().rfind(at_card).expect("the card's quad");
            let ring = quad.border_widths.left.0 / scale;
            assert_eq!(ring, 1.0, "theme-card-{i}: a thin ring, picked or not");
            let (ink, sky) = vcx.update(|_, cx| (cx.theme().text1, cx.theme().primary));
            assert_eq!(quad.border_color == ink, i == at, "theme-card-{i}: only the picked card wears the ink ring");
            assert_ne!(quad.border_color, sky, "theme-card-{i}: sky is not a selection colour");
        }
    }

    /// An unselected card read square. GPUI clips children to a rectangle, so the card's
    /// face is round only if its own left and right halves carry the corner: the quads at the card's inner left and
    /// right edges are rounded at their outer corners, for every card, picked or not.
    #[gpui::test]
    fn every_theme_card_face_is_rounded_at_its_outer_corners(cx: &mut gpui::TestAppContext) {
        use crate::pages::foundations::settings::ThemeChoice;
        let mut vcx = drawn("appearance", cx);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let scale = vcx.update(|w, _| w.scale_factor());
        let quads = vcx.update(|w, _| w.painted_quads());
        for i in 0..ThemeChoice::ALL.len() {
            let b = vcx.debug_bounds(Box::leak(format!("theme-card-{i}").into_boxed_str())).unwrap();
            let (left, right) = ((f32::from(b.left()) + 1.) * scale, (f32::from(b.right()) - 1.) * scale);
            let (top, bottom) = ((f32::from(b.top()) + 1.) * scale, (f32::from(b.bottom()) - 1.) * scale);
            let near = |a: f32, b: f32| (a - b).abs() <= 1.0;
            let corner = |at_right: bool| {
                quads.iter().filter(|q| near(q.bounds.origin.y.0, top) && near(q.bounds.origin.y.0 + q.bounds.size.height.0, bottom)).any(|q| {
                    if at_right {
                        near(q.bounds.origin.x.0 + q.bounds.size.width.0, right) && q.corner_radii.top_right.0 > 1.0 && q.corner_radii.bottom_right.0 > 1.0
                    } else {
                        near(q.bounds.origin.x.0, left) && q.corner_radii.top_left.0 > 1.0 && q.corner_radii.bottom_left.0 > 1.0
                    }
                })
            };
            let near_card: Vec<_> = quads.iter().filter(|q| near(q.bounds.origin.y.0, top)).map(|q| (q.bounds.origin.x.0, q.bounds.size.width.0, q.bounds.size.height.0, q.corner_radii.top_left.0)).collect();
            assert!(corner(false), "theme-card-{i}: its left face edge is rounded; want x {left}, y {top}..{bottom}; quads at that top: {near_card:?}");
            assert!(corner(true), "theme-card-{i}: its right face edge is rounded");
        }
    }

    /// Council run 3 (hierarchy), Reason R1 weights: in the New Pilot card its title is the strongest text and no page
    /// title repeats it above. Contract change (chat-style setup is dropped): the one form's title
    /// (`describe-title`), where the talk's question on each step was read.
    #[gpui::test]
    fn the_new_pilot_card_leads_with_its_question(cx: &mut gpui::TestAppContext) {
        use gpui::FontWeight;
        use nova_kit::typeface::Role;
        // Good Company: the question is the display size, 26 (BRAND.md section 4).
        assert_eq!((Role::QUESTION.size, Role::QUESTION.weight), (26.0, FontWeight::MEDIUM));
        assert_eq!((Role::CARD_HEAD.size, Role::CARD_HEAD.weight), (14.0, FontWeight::MEDIUM));
        // Contract change: Step 0 opens with the Funnel Display arrival question (like the site's
        // hl-arrival), while Steps 1..4 continue as chat bubbles in Role::MESSAGE (BRAND 16).
        describe::stage();
        let mut vcx = drawn("pilots/new", cx);
        let q = vcx.debug_bounds("describe-title").expect("the title");
        // Contract change (pop-ups read as one family, typography above all): New Pilot's head
        // is the one pop-up title (`controls::dialog::TITLE`), no longer the Funnel question.
        assert_eq!(f32::from(q.size.height), nova_kit::typeface::line_of(nova_kit::controls::dialog::TITLE), "the title reads at the pop-up title's line");
        assert!(vcx.debug_bounds("settings-title").is_none(), "no page title above it");
        // Contract change: faces and bodies are one roster. With the five Good Company shapes the
        // gallery lacked (Nov 19) it was 9 + 31 tiles. Contract change (Pilot states slice 5, Nov 20): six more bodies
        // make it 9 + 37 = 46 tiles. Contract change (Pilot shapes): the nine faces are the twelve shapes.
        assert_eq!((super::marks::shapes().len(), nova_kit::marks::body::GALLERY.len()), (12, 37), "twelve shapes and 37 bodies");
    }

    /// T97 (the marks ran off the card's right edge): the Look step's tiles sit inside the card at
    /// the window widths the card opens in. Contract change (ui-r4 finding 17): the one flow's look tiles, in its card.
    #[gpui::test]
    fn the_look_step_marks_stay_inside_the_modal_card(cx: &mut gpui::TestAppContext) {
        for width in [720.0, 900.0, 1100.0] {
            let mut vcx = drawn_at("pilots", width, cx);
            describe::stage();
            vcx.update(super::open_new_pilot);
            vcx.run_until_parked();
            let card = vcx.debug_bounds("describe-card").unwrap_or_else(|| panic!("{width}: the card is open"));
            let n = describe::looks().len();
            // The one form's tiles say whether they are worn (`:on`), as the first run's do.
            let worn = vcx.update(|_, cx| describe::state(cx).draft.as_ref().map_or(0, |d| d.mark));
            for i in 0..n {
                let sel: &'static str = Box::leak(format!("describe-look-{i}:{}", if i == worn { "on" } else { "off" }).into_boxed_str());
                let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{width}: {sel} drawn"));
                assert!(b.left() >= card.left() && b.right() <= card.right(), "{width}: tile {i} {b:?} runs past the card {card:?}");
            }
            // The form is taller than this window: the card keeps its foot in the window and scrolls the form.
            let foot = vcx.debug_bounds("describe-foot").expect("the foot");
            assert!(f32::from(foot.bottom()) <= 864. && foot.bottom() <= card.bottom(), "{width}: Create stays in the window: {foot:?} {card:?}");
            vcx.update(nova_kit::overlays::close);
            vcx.run_until_parked();
        }
    }

    /// Council (Nov 6, clarity 6.6): "Pilot is unexplained, Runs on is ambiguous". Every step has one quiet line
    /// under its question, and Settings says the same where Pilot, Look and Runs on first appear.
    #[gpui::test]
    fn pilot_look_and_runs_on_are_explained(cx: &mut gpui::TestAppContext) {
        // Owner 03:10Z (contract change): the New Pilot flow drops the caption under each step's question; the Pilots
        // pages keep their explaining lines. Contract change (ui-r4 finding 17): the stepper card this test also read is
        // gone; the one flow's footer is `describe::tests::the_footer_is_one_decision_row_on_every_step`.
        // The Pilot page shows one part at a time: the Model row is under "How it runs".
        // Contract change (COMMON rule 12, minimal friction: people can read an interface without help): the Pilots
        // list's tagline is gone (`pilots::setup_chat_tests`).
        cx.update(|cx| pilots::show_detail_tab(0, cx));
        for (slug, sel) in [("pilots/researcher/mark", "about-look"), ("pilots/researcher", "cap-model-researcher")] {
            let mut vcx = drawn(slug, cx);
            assert!(vcx.debug_bounds(sel).is_some(), "{slug}: {sel} drawn");
        }
    }

    /// A Pilot page's link names its part: "pilots/researcher/runs" opens How it runs, once; a tab picked after it
    /// stays picked on the same link.
    #[gpui::test]
    fn a_pilot_link_opens_the_part_it_names(cx: &mut gpui::TestAppContext) {
        let mut vcx = drawn("pilots/researcher/runs", cx);
        assert_eq!(vcx.update(|_, cx| pilots::detail_tab(cx)), 0, "the link opens How it runs");
        assert!(vcx.debug_bounds("cap-model-researcher").is_some(), "How it runs is the part drawn");
        vcx.update(|w, cx| {
            pilots::show_detail_tab(2, cx);
            w.refresh();
        });
        vcx.run_until_parked();
        assert_eq!(vcx.update(|_, cx| pilots::detail_tab(cx)), 2, "a tab picked after the link stays picked");
    }

    /// The ink of an embedded 16 px icon: the mean coverage of its raster at 4x (0 empty, 1 solid).
    fn ink(path: &str) -> f32 {
        use gpui::AssetSource;
        let bytes = nova_kit::assets::Assets.load(path).unwrap().unwrap();
        let r = gpui::SvgRenderer::new(std::sync::Arc::new(nova_kit::assets::Assets));
        let img = r.render_single_frame(&bytes, 2.0).unwrap();
        let px = img.as_bytes(0).unwrap();
        px.as_chunks::<4>().0.iter().map(|p| p[3] as f32 / 255.).sum::<f32>() / (px.len() / 4) as f32
    }

    /// Some icons read too bold (General, the tool icon) for a fine-line app. Every Settings nav icon
    /// carries about the same ink on its 16 grid: within a band around the nav's median, so none reads heavier.
    #[test]
    fn the_settings_nav_icons_carry_one_weight() {
        // The instrument: a solid square is heavier than an outline of the same box.
        let mut inks: Vec<(&str, f32)> = Vec::new();
        for (_, items) in GROUPS {
            for (slug, name, ..) in *items {
                let p = nova_kit::icons::path(name).unwrap_or_else(|| panic!("{slug}: {name} embedded"));
                inks.push((slug, ink(p)));
            }
        }
        let mut sorted: Vec<f32> = inks.iter().map(|i| i.1).collect();
        nova_data::sequence_core::sort::by(&mut sorted, &f32::total_cmp);
        let median = sorted[sorted.len() / 2];
        let report = inks.iter().map(|(s, v)| format!("{s} {v:.3}")).collect::<Vec<_>>().join(", ");
        for (slug, v) in &inks {
            assert!(*v <= median * NAV_INK_BAND.1 && *v >= median * NAV_INK_BAND.0, "{slug} carries {v:.3} against the nav's {median:.3}: {report}");
        }
    }

    /// How far a nav icon's ink may sit from the nav's median (lighter, heavier).
    const NAV_INK_BAND: (f32, f32) = (0.6, 1.3);

    /// Spacing direction (grok-ref 7a: use all of the space, generous spacing, no dead regions): the column is
    /// the body less 48 a side up to 880 and centred past it; sections stand 40 apart on every page (People too); a
    /// section's 15/600 head sits outside its card, 12 above it; row dividers stop 16 short of each edge; dark cards
    /// draw no border, light ones keep theirs.
    #[gpui::test]
    fn settings_pages_use_the_wider_column_and_roomier_sections(cx: &mut gpui::TestAppContext) {
        let b = |vcx: &mut gpui::VisualTestContext, s: &str| {
            let s: &'static str = Box::leak(s.to_string().into_boxed_str());
            vcx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"))
        };
        let f = |p: gpui::Pixels| f32::from(p);
        // "Models" was the wrong name for this page. The page lists the providers
        // a Pilot runs on (their accounts, programs and models), so the row and the page say Providers.
        let providers = GROUPS.iter().flat_map(|g| g.1.iter()).find(|r| r.0 == "providers").unwrap();
        assert_eq!(providers.3, "Providers");
        // Contract change (Settings should be a little bigger): the caps
        // grow from 880 and 736 to 960 and 800.
        assert_eq!((ui::PAGE_INSET, ui::COLUMN_MAX, ui::ROWS_MAX, ui::SECTION_GAP, ui::SECTION_HEAD_GAP, ui::ROW_PAD, ui::RULE_INSET), (48., 960., 800., 32., 8., 16., 0.));
        // Contract change (settings sections read more clearly apart): each section is one hairline
        // group again; its rows stay plain (BRAND 18), text 16 in from the group's edge, the rule its full width.
        for (w, wide) in [(1404.0, false), (1920.0, true)] {
            let mut vcx = drawn_at("appearance", w, cx);
            let (body, col) = (b(&mut vcx, "settings-scroll"), b(&mut vcx, "settings-column"));
            let want = (f(body.size.width) - 2. * ui::PAGE_INSET).min(ui::ROWS_MAX);
            assert!((f(col.size.width) - want).abs() <= 1., "at {w}: column {} is the body less its insets, at most 880 ({want})", f(col.size.width));
            assert!(f(col.left() - body.left()) >= ui::PAGE_INSET - 1., "at {w}: 48 from the body's edge");
            if wide {
                assert!((f(col.size.width) - ui::ROWS_MAX).abs() <= 1., "a wide window holds the 736 column of rows");
                assert!((f(col.left() - body.left()) - f(body.right() - col.right())).abs() <= 1., "the capped column is centred");
            }
            // Contract change (match a clean reference settings page item for item, reason-ref/09-settings): a section
            // is its quiet label over one group card, 8 under the label, a
            // device-pixel hairline round the rows and none between them; the rows keep the card's 16 inset.
            for (above, next) in [("Look", "Sidebar"), ("Sidebar", "Threads")] {
                let (sec, head) = (b(&mut vcx, &format!("table-{above}")), b(&mut vcx, &format!("section-head-{next}")));
                assert!((f(head.top() - sec.bottom()) - ui::SECTION_GAP).abs() <= 1., "at {w}: {above} to {next} is 32, not {}", f(head.top() - sec.bottom()));
            }
            for s in ["Look", "Sidebar", "Threads"] {
                let (head, card) = (b(&mut vcx, &format!("section-head-{s}")), b(&mut vcx, &format!("table-{s}-top")));
                assert!((f(card.top() - head.bottom()) - ui::SECTION_HEAD_GAP).abs() <= 1., "{s}: the label sits 8 above its card");
                assert!((f(head.left()) - f(card.left())).abs() <= 1. && (f(card.left()) - f(col.left())).abs() <= 1., "{s}: label and card start at the column's edge");
            }
            let card = b(&mut vcx, "table-Look-top");
            let row = b(&mut vcx, "accent-row");
            assert!(row.top() >= card.top() + gpui::px(ui::GROUP_PAD - 0.5) && row.left() == card.left() && row.right() == card.right(), "the row sits in its card: {row:?} in {card:?}");
            assert!(vcx.debug_bounds("accent-row-rule").is_none() && vcx.debug_bounds("text-size-rule").is_none(), "no lines between a card's rows");
            let (row, title, right) = (b(&mut vcx, "rows-per-section"), b(&mut vcx, "rows-per-section-title"), b(&mut vcx, "rows-per-section-right"));
            assert!((f(row.right() - right.right()) - ui::ROW_PAD).abs() <= 1. && (f(title.left() - row.left()) - ui::ROW_PAD).abs() <= 1., "title and controls keep the card's 16 inset");
        }
        // The section label is the brand's 12 label at the 420 UI weight (lighter).
        assert_eq!((ui::SECTION_TITLE.size, ui::SECTION_TITLE.weight), (12.0, nova_kit::typeface::UI_WEIGHT));
        // People's sections stand 40 apart too.
        let mut vcx = drawn("people/asks", cx);
        let (needs, friends) = (b(&mut vcx, "people-needs"), b(&mut vcx, "people-friends"));
        assert!((f(friends.top() - needs.bottom()) - ui::SECTION_GAP).abs() <= 1., "People: Needs you to Friends is 32, not {}", f(friends.top() - needs.bottom()));
        // Contract change (ui-w24: dark cards showed no edge): both themes draw the card's hairline.
        let (light, dark) = (nova_kit::Theme::light(), nova_kit::Theme::dark());
        assert!(ui::section_border(&light).a > 0.0 && ui::section_border(&dark).a > 0.0, "each section's group shows its hairline in both themes");
    }

    /// Every nav page's slug, from the nav.
    fn nav_pages() -> Vec<&'static str> {
        GROUPS.iter().flat_map(|(_, rows)| rows.iter().map(|r| r.0)).collect()
    }

    /// Owner direction (ui-w24, xAI "less is more"): one ink primary per view. Every nav page and every sample
    /// Pilot's own page draws at most one filled ink button; the rest are hairline secondaries or quiet text.
    #[gpui::test]
    fn every_settings_page_draws_at_most_one_ink_primary(cx: &mut gpui::TestAppContext) {
        let mut pages: Vec<String> = nav_pages().into_iter().map(String::from).collect();
        pages.extend(data::PILOTS.iter().map(|c| format!("pilots/{}", c.slug)));
        let mut report = Vec::new();
        for slug in &pages {
            let mut vcx = drawn(slug, cx);
            let n = vcx.debug_selectors().iter().filter(|r| r.0 == nova_kit::controls::INK_PRIMARY).count();
            report.push(format!("{slug} {n}"));
        }
        let over: Vec<&String> = report.iter().filter(|r| !r.ends_with(" 0") && !r.ends_with(" 1")).collect();
        assert!(over.is_empty(), "pages with more than one ink primary: {over:?} (all: {report:?})");
        assert!(pages.len() > 10, "the page set comes from the nav and the sample Pilots");
        assert!(report.iter().any(|r| r.ends_with(" 1")), "the counter finds a drawn ink primary somewhere: {report:?}");
    }

    /// #956 item 2: under its heading (the title row, and the one-line subtitle where a page hangs one) every nav
    /// page steps down by the one `TITLE_GAP`, block by block to its first section. It was 24, 22, 20, 18 or 14.
    #[gpui::test]
    fn every_nav_page_steps_down_from_its_title_by_the_one_gap(cx: &mut gpui::TestAppContext) {
        assert_eq!(ui::TITLE_GAP, 24.);
        let (mut titled, mut steps, mut stacked) = (0, 0, 0);
        for slug in nav_pages() {
            let mut vcx = drawn(slug, cx);
            let drawn = vcx.debug_selectors();
            let named = |name: &str| drawn.iter().filter(|r| r.0 == name).map(|r| r.1).collect::<Vec<_>>();
            let leads = named("settings-lead");
            // A page without a title row (People opens on its sections) has no step under one.
            let Some(title) = named("settings-title-row").first().copied() else {
                assert!(leads.is_empty(), "{slug}: a lead block and no title row");
                continue;
            };
            titled += 1;
            let mut foot = named("settings-subtitle").first().map_or(title.bottom(), |s| s.bottom());
            assert!(!leads.is_empty(), "{slug}: nothing steps down from the title by the shared gap");
            stacked += usize::from(leads.len() > 1);
            for (k, l) in leads.iter().enumerate() {
                let step = f32::from(l.top() - foot);
                assert!((step - ui::TITLE_GAP).abs() <= 0.5, "{slug}: lead block {k} sits {step} under the block above it, not {}", ui::TITLE_GAP);
                foot = l.bottom();
                steps += 1;
            }
        }
        assert!(titled * 2 > nav_pages().len() && steps > titled && stacked > 0, "the check saw titled pages ({titled}), their steps ({steps}) and pages with tabs or a bar ({stacked})");
    }

    /// #956 item 1: a row's hover or tint is painted with the kit's `fill_corners`, which rounds the corners the row
    /// shares with its section card. On every nav page, every named full-width shape on a section card that touches
    /// its top or bottom edge (its first and last rows) stays inside the card's rounded shape; a row between them stays
    /// square.
    #[gpui::test]
    fn a_first_or_last_rows_wash_stays_inside_its_cards_rounded_corners(cx: &mut gpui::TestAppContext) {
        use gpui::{Bounds, Corners, Pixels};
        // Contract change (BRAND 16, audit r2 (b)): a section card is a group of rows, corners 16.
        let r = gpui::px(nova_kit::units::radius::GROUP);
        // Whether a fill of `row` with radii `c` paints outside `card`'s rounded corners.
        let pokes = |row: Bounds<Pixels>, c: Corners<Pixels>, card: Bounds<Pixels>| {
            let (l, rt, t, b) = (row.left() < card.left() + r, row.right() > card.right() - r, row.top() < card.top() + r, row.bottom() > card.bottom() - r);
            (l && t && c.top_left < r) || (rt && t && c.top_right < r) || (rt && b && c.bottom_right < r) || (l && b && c.bottom_left < r)
        };
        let near = |a: Pixels, b: Pixels| (a - b).abs() < gpui::px(0.5);
        let (mut firsts, mut lasts, mut middles) = (0, 0, 0);
        for slug in nav_pages() {
            let mut vcx = drawn(slug, cx);
            let drawn = vcx.debug_selectors();
            for (_, card) in drawn.iter().filter(|d| d.0.starts_with("section-card-")) {
                for (name, row) in drawn.iter().filter(|d| !d.0.starts_with("section-card-") && near(d.1.left(), card.left()) && near(d.1.right(), card.right()) && d.1.top() > card.top() - gpui::px(0.5) && d.1.bottom() < card.bottom() + gpui::px(0.5)) {
                    let (top, bottom) = (near(row.top(), card.top()), near(row.bottom(), card.bottom()));
                    let inside = row.top() > card.top() + r && row.bottom() < card.bottom() - r;
                    let c = nova_kit::controls::fill_corners(*row, *card);
                    if top || bottom {
                        assert!(pokes(*row, Corners::default(), *card), "{slug} {name}: the check flags a square fill here");
                        assert!(!pokes(*row, c, *card), "{slug} {name}: its wash {c:?} runs past the card's rounded corner");
                        firsts += usize::from(top);
                        lasts += usize::from(bottom);
                    } else if inside {
                        assert_eq!(c, Corners::default(), "{slug} {name}: a row between the first and the last stays square");
                        middles += 1;
                    }
                }
            }
        }
        // Contract change (open rows): the last boxed sections on the nav pages (Pilots, Profile, Access,
        // Devices, a workspace's limits) are open tables now, so no section card is left to round a wash against. The
        // rule above still holds any card that comes back; this says none is drawn.
        let mut cards = vec![];
        for slug in nav_pages() {
            let mut vcx = drawn(slug, cx);
            cards.extend(vcx.debug_selectors().into_iter().filter(|d| d.0.starts_with("section-card-")).map(|d| format!("{slug}: {}", d.0)));
        }
        assert!(cards.is_empty(), "boxed sections left on the nav pages: {cards:?} (rows checked: first {firsts}, last {lasts}, between {middles})");
    }

    /// #956 item 3: the Built in rows' icons start at the row padding, where every other row's content starts (they
    /// sat at their own 15).
    #[gpui::test]
    fn the_built_in_tool_icons_start_at_the_row_padding(cx: &mut gpui::TestAppContext) {
        let mut vcx = drawn("tools", cx);
        let drawn = vcx.debug_selectors();
        let icons: Vec<_> = drawn.iter().filter(|d| d.0.starts_with("builtin-") && d.0.ends_with("-lead")).collect();
        // Contract change: the sample's card drew three switches (Browser, Terminal, Files) the running app never had.
        // It now draws the two rows the app has: how agents get the browser, and the computer switch.
        assert_eq!(icons.len(), 2, "Browser and Computer draw their icons: {}", icons.len());
        for (name, icon) in icons {
            let row = drawn.iter().find(|d| d.0 == name.trim_end_matches("-lead")).unwrap_or_else(|| panic!("{name}: its row")).1;
            // Contract change (reason-ref/09-settings): the rows sit in a group card, so the icon starts at
            // the card's row padding.
            assert_eq!(f32::from(icon.left() - row.left()), ui::ROW_PAD, "{name}: the icon starts at the row padding");
            assert_eq!(f32::from(icon.size.width), tools::BUILTIN_TILE, "{name}: a painted tool tile leads the row");
            // No line under a built-in row ("Ask each time" already says it).
            let row_name = name.trim_end_matches("-lead");
            assert!(drawn.iter().any(|d| d.0 == format!("{row_name}-title")), "{row_name}: its title is drawn");
            assert!(!drawn.iter().any(|d| d.0 == format!("{row_name}-detail")), "{row_name}: no second line");
        }
    }

    /// Browser leaves the rail (its row took a lot of the Settings nav's space; the Browser row in Settings > Tools >
    /// Built in is the only way in). Contract change: the rail lists no
    /// Browser row; the Browser detail is Tools' sub-page `tools/browser` and lights Tools; the old `browser` slug lands on
    /// the same detail.
    #[test]
    fn browser_is_a_sub_page_of_tools_and_off_the_rail() {
        let rows: Vec<_> = GROUPS.iter().flat_map(|(_, rows)| rows.iter()).collect();
        assert!(!rows.iter().any(|r| r.0 == "browser" || r.3 == "Browser"), "the rail lists no Browser");
        assert!(rows.iter().any(|r| r.0 == "tools"), "control: Tools is on the rail");
        assert_eq!(parse("tools/browser"), (Sub::Browser, "browser"), "Tools > Browser");
        assert_eq!(parse("browser").0, Sub::Browser, "the old slug lands on the detail");
        assert_eq!(nav_slug(Sub::Browser), "tools", "the detail lights Tools");
        assert_eq!(parse("tools/github"), (Sub::ToolCustomise, "github"), "control: another tool keeps its own page");
        // The scenes that stage the Browser page (menu_anchor's page list reads their routes) open Tools > Browser.
        let scenes: Vec<_> = crate::SCENES.iter().filter(|s| s.name.starts_with("settings-browser")).collect();
        assert!(scenes.len() >= 3, "the Browser scenes: {}", scenes.len());
        for s in scenes {
            assert_eq!((s.route)(), Route::SettingsPage("tools/browser".into()), "{}", s.name);
        }
    }

    /// A built-in row's tile draws a glyph that exists: a name with no icon leaves a blank gradient (Computer's was
    /// "computer", which the set does not have; the negative control).
    #[test]
    fn the_built_in_tool_tiles_name_icons_that_exist() {
        for g in tools::BUILTIN_GLYPHS {
            assert!(nova_kit::icons::path_at(g, 16.).is_some(), "{g} is in the icon set");
        }
        assert!(nova_kit::icons::path_at("computer", 16.).is_none(), "the old name draws nothing");
    }

    /// The import page wears the painted tiles too: each source leads with its agent's mark, the drop zone with the
    /// files tile.
    #[gpui::test]
    fn import_sources_lead_with_their_marks_and_the_drop_zone_with_a_tile(cx: &mut gpui::TestAppContext) {
        let mut vcx = drawn("import/idle", cx);
        let drawn = vcx.debug_selectors();
        let rows: Vec<_> = ["claude", "codex", "cursor"].iter().map(|id| format!("import-source-{id}")).collect();
        for name in &rows {
            assert!(drawn.iter().any(|d| d.0 == *name), "{name} is drawn");
        }
        for name in &rows {
            assert!(drawn.iter().any(|d| d.0 == format!("{name}-lead")), "{name}: leads with its agent's mark");
        }
        let tile = vcx.debug_bounds("dropzone-tile").expect("the drop zone's tile");
        assert_eq!(f32::from(tile.size.width), account::DROP_TILE);
    }

    /// The rail's selected fill glides (fluid and animated, as T3 Code's slider). Mid-move it
    /// sits between the row it left and the row picked; once the move ends it rests on the picked row.
    #[gpui::test]
    fn the_settings_selection_glides_between_rows(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext as _;
        use std::time::{Duration, Instant};
        cx.update(nova_kit::theme::init);
        let t0 = Instant::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        let size = gpui::size(gpui::px(1404.0), gpui::px(864.0));
        let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), size))), ..Default::default() };
        let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| crate::Nova::new(Route::SettingsPage("account".into()), nova_shell::Chrome::Mac))).unwrap());
        let vcx = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        let from = vcx.debug_bounds("settings-nav-glide").expect("the glide drawn under the selected row");
        assert_eq!(from.top(), vcx.debug_bounds("settings-nav-selected").unwrap().top(), "at rest the glide sits on the selected row");
        let start = t0 + Duration::from_millis(1000);
        nova_kit::motion::set_virtual_now(Some(start));
        vcx.update(|w, cx| super::go("privacy")(&gpui::ClickEvent::default(), w, cx));
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let to = vcx.debug_bounds("settings-nav-selected").expect("the picked row").top();
        nova_kit::motion::set_virtual_now(Some(start + Duration::from_millis(90)));
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let mid = vcx.debug_bounds("settings-nav-glide").unwrap().top();
        let (a, b) = (f32::from(from.top()).min(f32::from(to)), f32::from(from.top()).max(f32::from(to)));
        assert!(f32::from(mid) > a + 1. && f32::from(mid) < b - 1., "mid-move the glide is between rows: {a} < {mid:?} < {b}");
        nova_kit::motion::set_virtual_now(Some(start + Duration::from_millis(600)));
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert_eq!(vcx.debug_bounds("settings-nav-glide").unwrap().top(), to, "the glide rests on the picked row");
        nova_kit::motion::set_virtual_now(None);
    }

    /// Round 2, lane M (blur that cleans up a move): mid-glide with motion blur on, the rail's fill is drawn as
    /// its sweep over the shutter, longer than a row; switched off it is the row-high fill.
    #[gpui::test]
    fn the_settings_selection_glide_is_motion_blurred_while_it_moves(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext as _;
        use std::time::{Duration, Instant};
        cx.update(nova_kit::theme::init);
        let t0 = Instant::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        let size = gpui::size(gpui::px(1404.0), gpui::px(864.0));
        let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), size))), ..Default::default() };
        let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| crate::Nova::new(Route::SettingsPage("account".into()), nova_shell::Chrome::Mac))).unwrap());
        let vcx = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        let mut start = t0 + Duration::from_millis(1000);
        for (on, page) in [(true, "privacy"), (false, "account")] {
            nova_kit::motion::blur::set_enabled(on);
            nova_kit::motion::set_virtual_now(Some(start));
            vcx.update(|w, cx| super::go(page)(&gpui::ClickEvent::default(), w, cx));
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            nova_kit::motion::set_virtual_now(Some(start + Duration::from_millis(50)));
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            let h = f32::from(vcx.debug_bounds("settings-nav-glide").unwrap().size.height);
            if on {
                assert!(h > NAV_ROW + 2.0, "blur on: mid-glide the fill is its sweep, longer than a row ({h})");
            } else {
                assert!((h - NAV_ROW).abs() < 0.5, "blur off: the row-high fill ({h})");
            }
            start += Duration::from_millis(1000);
            nova_kit::motion::set_virtual_now(Some(start));
            vcx.update(|w, cx| w.draw(cx).clear(cx));
        }
        nova_kit::motion::blur::set_enabled(true);
        nova_kit::motion::set_virtual_now(None);
    }

    /// #1037 (a click in the settings side rail made the whole settings page flicker, the rail too): through the rail's own handler, Profile to Devices to Privacy, the rail and its selected row
    /// are drawn in every frame of each move, the rail at the one place.
    #[gpui::test]
    fn the_rail_is_drawn_still_in_every_frame_of_a_settings_switch(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext as _;
        use std::time::{Duration, Instant};
        cx.update(nova_kit::theme::init);
        let t0 = Instant::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        let size = gpui::size(gpui::px(1404.0), gpui::px(864.0));
        let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), size))), ..Default::default() };
        let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| crate::Nova::new(Route::SettingsPage("account".into()), nova_shell::Chrome::Mac))).unwrap());
        let vcx = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        let rail0 = vcx.debug_bounds("settings-nav").expect("the rail");
        let mut log = Vec::new();
        for (i, slug) in ["devices", "privacy"].into_iter().enumerate() {
            let start = t0 + Duration::from_millis(1000 * (i as u64 + 1));
            nova_kit::motion::set_virtual_now(Some(start));
            vcx.update(|w, cx| super::go(slug)(&gpui::ClickEvent::default(), w, cx));
            for ms in (0..=240).step_by(8) {
                nova_kit::motion::set_virtual_now(Some(start + Duration::from_millis(ms)));
                vcx.update(|w, cx| w.draw(cx).clear(cx));
                let (rail, sel) = (vcx.debug_bounds("settings-nav"), vcx.debug_bounds("settings-nav-selected"));
                log.push(format!("{slug}+{ms}: rail {:?} sel {:?} pane {:?}", rail.map(|b| b.origin), sel.map(|b| b.origin), vcx.debug_bounds("settings-scroll").map(|b| b.origin)));
                assert_eq!(rail, Some(rail0), "{slug} +{ms} ms: the rail drawn where it rests\n{}", log.join("\n"));
                assert!(sel.is_some(), "{slug} +{ms} ms: the selected row drawn\n{}", log.join("\n"));
            }
        }
        nova_kit::motion::set_virtual_now(None);
    }
}

#[cfg(test)]
mod nav_titles {
    /// Every nav row opens a page that wears its name: the row's label is some settings page's column title (603: the
    /// "Members" row opened a page titled "Access"). Derived from GROUPS, so a new row is checked without a list.
    #[test]
    fn every_nav_row_opens_a_page_titled_as_the_row() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/pages/settings");
        let sources: String = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "rs"))
            .map(|p| std::fs::read_to_string(p).unwrap())
            .collect();
        let rows: Vec<&str> = super::GROUPS.iter().flat_map(|(_, rows)| rows.iter().map(|r| r.3)).collect();
        assert!(rows.len() > 10, "{rows:?}");
        let untitled: Vec<&str> = rows.into_iter().filter(|l| !sources.contains(&format!("column(\"{l}\""))).collect();
        assert!(untitled.is_empty(), "nav rows whose page wears another title: {untitled:?}");
    }

    /// Team holds the people in a workspace (team screens teardown, slice 3b): Settings has no Members row, and the
    /// old Members route opens Team.
    #[test]
    fn members_left_settings_for_team() {
        use nova_shell::Route;
        let rows: Vec<&str> = super::GROUPS.iter().flat_map(|(_, rows)| rows.iter().map(|r| r.0)).collect();
        assert!(!rows.contains(&"access"), "no Members row: {rows:?}");
        assert_eq!(Route::SettingsPage("access".into()).moved(), Some(Route::Page("team".into())), "the old route opens Team");
        assert_eq!(Route::SettingsPage("privacy".into()).moved(), None, "control: a page still in Settings keeps its route");
    }

    /// The keys of `setting_meta`'s match in chat/items.rs: the settings a card or a doc link may name.
    fn setting_keys(src: &str) -> Vec<String> {
        let body = src.split("fn setting_meta(").nth(1).and_then(|b| b.split("other =>").next()).unwrap_or("");
        body.lines().filter_map(|l| l.trim().strip_prefix('"')?.split_once("\" =>").map(|(k, _)| k.to_string())).collect()
    }

    /// Why a link to Settings page `slug`, named `page` where the rail has no such row, is wrong: it leaves Settings,
    /// opens a page it does not name (General, the fallback), or says another name than the rail row it lights.
    fn misplaced(slug: &str, page: &str) -> Option<String> {
        if nova_shell::Route::SettingsPage(slug.into()).moved().is_some() {
            return Some(format!("{slug}: the page left Settings"));
        }
        let sub = super::parse(slug).0;
        if sub == super::Sub::General && slug != "general" {
            return Some(format!("{slug}: no such page, so General opens"));
        }
        let lit = super::nav_slug(sub);
        let row = super::GROUPS.iter().flat_map(|g| g.1.iter()).find(|r| r.0 == lit).map(|r| r.3);
        let said = crate::pages::surfaces::doc::settings_page_name(slug).unwrap_or(page);
        (row != Some(said)).then(|| format!("{slug}: says {said}, lights {row:?}"))
    }

    /// A setting card's and a doc link's "Settings, Limits" opened Members, a page with no limits; when Members left,
    /// they would have opened General. Every setting a link may name opens a page in Settings and says the name of
    /// the rail row it lights. Derived from `setting_meta`'s source, so a new key is checked without a list.
    #[test]
    fn every_setting_link_says_the_page_it_opens() {
        let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/chat/items.rs")).unwrap();
        let keys = setting_keys(&src);
        assert!(keys.len() > 20 && keys.iter().any(|k| k == "theme") && keys.iter().any(|k| k == "permission"), "{keys:?}");
        let bad: Vec<String> = keys.iter().chain(&["tool.github".to_string()]).filter_map(|k| {
            let (_, slug, page) = crate::chat::items::setting_meta(k);
            misplaced(slug, page).map(|why| format!("{k}: {why}"))
        }).collect();
        assert!(bad.is_empty(), "setting links that open another page than they say: {bad:#?}");
        // Controls: a page that left Settings, and a name the rail does not light, are caught; Chats is not.
        assert!(misplaced("team", "Team").is_some() && misplaced("sandboxes", "Sandboxes").is_some());
        assert_eq!(misplaced("threads", "Chats"), None);
    }
}

#[cfg(test)]
mod sheet_copy_tests;
