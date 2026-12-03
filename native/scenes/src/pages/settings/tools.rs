//! 614 Tools (filter, search, 4 columns of tool cards running past the column as drawn, Built in),
//! 614b one tool's settings (repos, what pilots can do, who can use it), 615 Plugins. On the person's data the
//! tools are their MCP servers (`connectors_list`): Attach and Detach switch one on or off for every agent, and Who can
//! use it switches it per pilot.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, AppContext, Div, ElementId, Entity, Global, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::seq_shell::computer::Grant;
use nova_data::seq_shell::connectors::{Auth, CatalogRow, Known, ToolState, CATALOG};
use nova_data::seq_shell::providers::Connect;
use nova_data::seq_shell::through_agents;
use nova_kit::overlays::menu::{Lead, MenuEntry, MenuItem};
use nova_data::sequence_core::connectors::{read_only, validate, Draft, Kind, Scope, GRANTS_NOTICE_KEY};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use nova_kit::controls::{search_input, search_matches, search_query, Button, ButtonKind, Segmented, TextField};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};

use super::data::{self, MAIN, TOOLS};
use super::go;
use super::real::{self, ToolRow};
use super::state::{ui, update};
use super::ui::{app_switch, brand, column, face, gap, line, meta, row, open_section};
use nova_kit::controls::Toggle;
use nova_kit::overlays::{self, Toast};
use nova_kit::units::{sp_2, sp_3, sp_4};

/// Repos a tool can be given (614b "+ Add repo" adds the next one).
const REPOS: [&str; 5] = ["website", "mobile-app", "docs", "infra", "design"];

/// The Pilots a tool lets in: its per-Pilot switches (614b Who can use it), else every Pilot while it is on.
fn allowed(on: bool, says: impl Fn(&str) -> Option<bool>, cx: &mut App) -> Vec<super::data::PilotRow> {
    ui(cx).pilots().into_iter().filter(|c| on && says(c.slug.as_ref()).unwrap_or(true)).collect()
}

/// The sample's Who can use it switches (614b keeps one set, "gh.<pilot>", for every tool).
fn sample_switches(cx: &mut App) -> Vec<(String, bool)> {
    let st = ui(cx);
    st.pilots().into_iter().map(|c| (c.slug.to_string(), st.store.get(MAIN, &format!("gh.{}", c.slug)).on())).collect()
}

/// A connected tool's right cell: the Pilots that can use it, their faces then their names.
fn who_cell(i: usize, who: Vec<super::data::PilotRow>, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let mut faces = div().flex_none().flex().items_center().gap(u(sp_2));
    for c in who.iter().take(4) {
        faces = faces.child(face(&c.slug, 16., t.bg, cx));
    }
    let names: SharedString = who.iter().map(|c| c.name.to_string()).collect::<Vec<_>>().join(", ").into();
    div().debug_selector(move || format!("tool-who-{i}")).flex().items_center().gap(u(8.)).when(!who.is_empty(), |d| d.child(faces).child(meta(names, cx)))
}

/// BRAND 18: a tool is one row. Its logo, its name and one line; then Connect, or the Pilots that can use it and
/// the way into its own page.
#[allow(clippy::too_many_arguments)]
/// A connector's, a tool's or a plugin's row: the kit's list row, as Settings' other lists are. One height whether or
/// not a line hangs under the name, the logo bare in the lead column (no tile), the name where every row's title
/// starts, and the line under it at the kit row's size.
fn list_row(id: ElementId, name: impl Into<SharedString>, logo: AnyElement) -> super::ui::Row {
    use nova_kit::controls::{item::ITEM_TITLE, LEAD};
    let lead = div().w(u(LEAD)).flex().justify_center().child(logo);
    row(id, name).flush().lead(lead, super::ui::LIST_PAD, super::ui::LIST_TITLE_X).role(ITEM_TITLE).sub_meta().height(super::ui::LIST_ROW)
}

/// A row's state at its end: a glyph and its word ("Connected", "Added"), never a dot or a word alone.
fn state_mark(mark: nova_kit::controls::StatusMark, cx: &App) -> Div {
    mark.glyph().build(cx.theme())
}

#[allow(clippy::too_many_arguments)]
fn tool_row(i: usize, key: String, logo: gpui::AnyElement, name: SharedString, sub: SharedString, on: bool, wait: bool, who: Vec<super::data::PilotRow>, slug: String, connect: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static, end: Option<Div>, last: bool, cx: &mut App) -> Div {
    let r = list_row(ElementId::Name(format!("tool-{i}").into()), name, logo).last(last);
    let r = if sub.is_empty() { r } else { r.sub(sub) };
    let r = match (end, on) {
        // The row's own end (Try again on a server that did not answer, or Connected), its page behind the chevron.
        (Some(end), _) => r.right(end).chevron().on_click(go(slug)),
        (None, true) => r.right(who_cell(i, who, cx)).chevron().on_click(go(slug)),
        (None, false) => {
            let k = key.clone();
            r.right(div().debug_selector(move || format!("tile-{k}-connect")).child(Button::setting(ElementId::Name(format!("attach-{i}").into()), "Connect", ButtonKind::Secondary).on_click(connect)))
        }
    };
    div().debug_selector(move || format!("tile-{key}")).child(div().when(wait, |d| d.debug_selector(move || format!("tool-{i}-waiting"))).child(r))
}

/// What a common MCP server lets a Pilot do, and its own icon (Tools, Memory and Fetch shared one icon and did not
/// say what they allow). Others say what any server gives.
/// A built-in tool row leads with its painted tile (the tool tiles, wherever tools are named).
/// 28, so the glyph reads on its gradient (at 20 the
/// glyph was 12 and barely showed).
pub const BUILTIN_TILE: f32 = 28.0;
/// The glyph on each built-in row's tile: Browser, then Computer. Computer's was "computer", a name with no icon, so
/// its tile was a blank gradient; a test holds every name here to the icon set.
pub const BUILTIN_GLYPHS: [&str; 2] = ["globe", "monitor"];

pub fn purpose(name: &str) -> (Option<&'static str>, &'static str) {
    let n = name.trim().to_ascii_lowercase();
    let n = n.trim_start_matches("mcp-").trim_start_matches("server-");
    match n {
        "memory" => (Some("brain"), "Keeps notes a Pilot can recall in later runs"),
        "fetch" => (Some("globe"), "Reads a web page from a link"),
        "filesystem" | "files" => (Some("folder"), "Reads and writes files in the folders you allow"),
        "git" => (Some("git-branch"), "Reads and changes local git repositories"),
        "browser" | "playwright" | "puppeteer" => (Some("pointer"), "Opens pages, clicks and fills forms in a browser"),
        "terminal" | "shell" | "desktop-commander" => (Some("terminal"), "Runs commands on this computer"),
        "time" => (Some("clock"), "Tells the time in any time zone"),
        "sequential-thinking" | "thinking" => (Some("lightbulb"), "Works a problem through step by step"),
        "search" | "brave-search" | "exa" | "tavily" => (Some("search"), "Searches the web"),
        "tools" => (Some(nova_kit::icons::TOOLS_ICON), "Adds the tools this server lists"),
        _ => (None, "Adds the tools this server lists"),
    }
}

/// A tool's mark: its vendor's logo, else its own icon from [`purpose`], else a plug.
fn tool_mark(tool: &ToolRow, size: f32, cx: &App) -> gpui::AnyElement {
    let branded = nova_kit::logos::key(&tool.brand).is_some() || nova_kit::icons::path(&format!("brand-{}", tool.brand)).is_some();
    if branded {
        return brand(&tool.brand, size, cx);
    }
    let glyph = purpose(&tool.id).0.or(purpose(&tool.name).0).unwrap_or("plug");
    icon(glyph, size, cx.theme().text1).into_any_element()
}

/// The person's tools (their MCP servers), when the app runs on their data.
fn real_tools(cx: &mut App) -> Option<Vec<ToolRow>> {
    ui(cx).real.as_ref().map(|r| r.lists.tools.clone())
}

/// Runs a tool write on the person's data, reads the lists again and says a refusal in one line.
fn tool_write(f: impl FnOnce(&nova_data::Api) -> Result<(), String>, window: &mut Window, cx: &mut App) {
    let e = ui(cx).real.as_ref().and_then(|r| f(&r.api).err());
    update(window, cx, |s| s.reload());
    if let Some(e) = e {
        overlays::toast(Toast::error("Could not change that tool").detail(e), cx);
    }
}

/// The core's built-in tool switches on the person's data (`tool_switches_get`: "browser and computer
/// tools", off by default); `None` on the sample, where Built in is local UI settings, and on a back end
/// that does not serve them; there the Built-in chip and card stay out (the Nov 7 dead-end rule).
fn builtin(cx: &mut App) -> Option<nova_data::seq_mcp::ToolSwitches> {
    ui(cx).real.as_ref()?.lists.builtin
}

thread_local! {
    /// Scenes: the page opens on its Built in chip.
    static BUILT_IN_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Scenes: the Add MCP server sheet opens once the page is drawn (the overlay layer cannot be asked mid-draw).
    static ADD_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Scenes and tests: the macOS permissions computer use lacks, in place of this computer's.
    static GRANTS_STAGE: RefCell<Option<Vec<Grant>>> = const { RefCell::new(None) };
    /// What computer use lacks as macOS last said: asked when first drawn and again each time the app comes back to the
    /// front, since a grant is given in System Settings, away from the app. Nothing asks at idle.
    static GRANTS_HELD: RefCell<Option<Vec<Grant>>> = const { RefCell::new(None) };
    /// Whether the window was in front when last drawn.
    static FRONT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Scenes: the sample's Computer switch turns on once the page is drawn.
    static COMPUTER_ON_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Scenes and tests: computer use lacks `missing` (`None`: what this computer has not allowed), read at once.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_grants(missing: Option<Vec<Grant>>) {
    grant_later(missing);
    GRANTS_HELD.with(|h| *h.borrow_mut() = None);
}

/// Tests: the person allows in System Settings, away from the app: macOS says `missing` from now, and the app hears it
/// when it next comes to the front.
#[cfg(any(test, feature = "catalog"))]
pub fn grant_later(missing: Option<Vec<Grant>>) {
    GRANTS_STAGE.with(|g| *g.borrow_mut() = missing);
}

/// Scenes: the sample's Computer switch is on and macOS has allowed neither permission yet.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_computer_grants() {
    stage_grants(Some(vec![Grant::Accessibility, Grant::ScreenRecording]));
    COMPUTER_ON_STAGE.with(|b| b.set(true));
}

/// What computer use still needs on this computer, as macOS last said (staged in scenes and tests). Settings > Tools and
/// the first run read this one answer, so a grant shows done in both.
pub fn missing_grants() -> Vec<Grant> {
    let ask = || GRANTS_STAGE.with(|g| g.borrow().clone()).unwrap_or_else(nova_data::seq_shell::computer::missing_grants);
    GRANTS_HELD.with(|h| h.borrow_mut().get_or_insert_with(ask).clone())
}

/// The permissions computer use asks macOS for, each with whether it is still missing; none where the system asks for
/// none (staged in scenes and tests).
pub fn grants() -> Vec<(Grant, bool)> {
    if !cfg!(target_os = "macos") && GRANTS_STAGE.with(|g| g.borrow().is_none()) {
        return Vec::new();
    }
    let missing = missing_grants();
    [Grant::Accessibility, Grant::ScreenRecording].into_iter().map(|g| (g, missing.contains(&g))).collect()
}

/// Notes whether the window is in front; coming back to it, macOS is asked again.
pub fn note_front(window: &Window) {
    let front = window.is_window_active();
    let was = FRONT.with(|f| f.replace(front));
    if front && !was {
        GRANTS_HELD.with(|h| *h.borrow_mut() = None);
    }
}

/// A grant's link: its list's name and where System Settings shows it (Privacy and Security).
pub fn grant_link(g: Grant) -> (&'static str, &'static str) {
    match g {
        Grant::Accessibility => ("Accessibility", "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"),
        Grant::ScreenRecording => ("Screen Recording", "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"),
    }
}

/// macOS reads Screen Recording once, as the app opens.
pub const REOPEN: &str = "Reopen the app after granting";

/// Under the Computer row while it is on and macOS lacks a permission: a row for each list that still needs the app,
/// its Open going to that list, and the line to reopen it under the last. One short button a row, so a narrow card
/// cuts a title before it cuts a control.
fn grant_rows(title_x: f32) -> Vec<super::ui::Row> {
    let missing = missing_grants();
    let n = missing.len();
    missing.into_iter().enumerate().map(|(i, g)| {
        let (name, url) = grant_link(g);
        let slug = name.to_lowercase().replace(' ', "-");
        let sel = format!("builtin-grant-{slug}");
        let said = sel.clone();
        // It opens System Settings, where the person allows it: not a decision button.
        let open = div().debug_selector(move || said).child(Button::setting(ElementId::Name(sel.into()), "Open", ButtonKind::Secondary).icon("external").on_click(move |_, _, cx| cx.open_url(url)));
        // No tile of its own: the title starts under the Computer row's.
        let r = row(ElementId::Name(format!("builtin-grant-row-{slug}").into()), name).flush().lead(div().size(u(BUILTIN_TILE)), super::ui::ROW_PAD, title_x).role(Role::BODY).right(open);
        if i + 1 == n { r.sub(REOPEN).height(56.).last(true) } else { r }
    }).collect()
}

/// Scenes: Tools opens on its Built in chip, the card alone on the page.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_built_in() {
    BUILT_IN_STAGE.with(|b| b.set(true));
}

/// Scenes: the Add MCP server sheet opens once the page is drawn.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_add() {
    ADD_STAGE.with(|b| b.set(true));
}

/// Computer use runs on Windows and macOS (seq-shell computer::start); elsewhere its switch would do nothing.
pub const NO_COMPUTER: &str = "Windows and macOS only";

/// What the Browser row says it uses: the person's own browser, Nova's, or that this computer has none to drive.
fn browser_word(now: &super::browser::Now) -> String {
    match (&now.yours, now.choice) {
        (Some(y), "yours") => format!("Your {}", y.name),
        _ if now.available || now.yours.is_some() => super::browser::NOVA.1.to_string(),
        _ => super::browser::NO_BROWSER.to_string(),
    }
}

/// The Built-in card: the browser and the computer as tools, two rows of one calm, identical shape: the tile, the
/// name, its switch and a chevron, the Browser row also saying
/// which browser it uses. A click on the Browser row is the way into Tools > Browser, where that is chosen; Computer has no
/// page, so its chevron's place stays empty and the switches line up. `computer` is the row's switch (the core's on the
/// person's data, a local one in the sample), `on` whether it is on: then the permissions macOS still lacks follow it.
fn builtin_rows(computer: AnyElement, on: bool, cx: &mut App) -> Div {
    let now = super::browser::browser_now(cx);
    let lead = |glyph: &'static str| nova_kit::icons::tool_tile(glyph, BUILTIN_TILE);
    let title_x = super::ui::ROW_PAD + BUILTIN_TILE + 12.;
    // The choice is on the row as words, not a line under it.
    let which = meta(browser_word(&now), cx).debug_selector(|| "builtin-browser-choice".into());
    let page = super::browser::PAGE;
    // The switch keeps its clicks to itself, so a flip never also opens the page.
    let own = |e: AnyElement| div().flex_none().on_mouse_up(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(e).into_any_element();
    let browser = row("builtin-browser", "Browser").flush().lead(lead(BUILTIN_GLYPHS[0]), super::ui::ROW_PAD, title_x).role(Role::BODY).right(which).right(own(super::browser::browser_switch("builtin-browser-switch", cx))).chevron().on_click(go(page));
    let card = open_section("Built in", None, cx).child(browser);
    let grants = if on { grant_rows(title_x) } else { Vec::new() };
    let last = grants.is_empty();
    let no_page = div().debug_selector(|| "builtin-computer-no-page".into()).flex_none().size(u(BUILTIN_CHEVRON));
    card.child(row("builtin-computer", "Computer").flush().lead(lead(BUILTIN_GLYPHS[1]), super::ui::ROW_PAD, title_x).role(Role::BODY).right(computer).right(no_page).last(last)).children(grants)
}

/// A row's chevron box ([`super::ui::Row::chevron`]): the Computer row keeps its place empty.
const BUILTIN_CHEVRON: f32 = 16.0;

/// The Built-in card on the person's data: the browser's row, and the computer switch writing `tool_switches_set`
/// through [`tool_write`] (open runs see it on their next tools listing, no restart).
fn builtin_card(cx: &mut App) -> Option<Div> {
    let sw = builtin(cx)?;
    let here = cfg!(any(windows, target_os = "macos"));
    let computer = if here {
        let toggle = Toggle::new(ElementId::Name("builtin-computer-switch".into()), sw.computer).on_change(move |on, w, cx| tool_write(move |api| api.tool_switches_set(None, Some(on)).map(drop), w, cx));
        div().debug_selector(|| "builtin-computer-switch".into()).child(toggle).into_any_element()
    } else {
        meta(NO_COMPUTER, cx).debug_selector(|| "builtin-computer-none".into()).into_any_element()
    };
    Some(builtin_rows(computer, here && sw.computer, cx))
}

// A sub-row starts under the row's text.
const SUB_X: f32 = super::ui::LIST_TITLE_X;
fn real_page(tools: Vec<ToolRow>, filter: usize, bar: Div, _window: &mut Window, cx: &mut App) -> Div {
    let col = tools_head(cx).children(read_only_notice(&tools, cx)).child(super::ui::lead(bar));
    // The Built-in chip keeps its card alone on screen, as the sample's does.
    if filter == 3 {
        if let Some(built_in) = builtin_card(cx) {
            return col.child(super::ui::lead(built_in));
        }
    }
    let mut grid = open_section("More tools", None, cx);
    let listed = listed(cx);
    let q = search_query(SEARCH, cx);
    let shown: Vec<ToolRow> = tools.into_iter().filter(|x| (filter != 1 || x.attached()) && !listed.iter().any(|l| *l == x.id || *l == *x.brand)).filter(|x| search_matches(&q, &[x.name.as_ref(), x.id.as_ref()])).collect();
    let none = shown.is_empty();
    let waits = waiting(cx);
    let n = shown.len();
    for (i, tool) in shown.into_iter().enumerate() {
        let on = tool.attached();
        let slug = format!("tools/{}", tool.id);
        let wait = waits.iter().any(|w| *w == *tool.id);
        // A server that failed when it was last asked says so, and why, where the row says what it does, until it is
        // asked again.
        let checking = super::mcp_add::checking(&tool.id, cx);
        let sub: SharedString = match (&tool.broken, wait) {
            (_, true) => WAITING.into(),
            (Some(why), false) if !checking => format!("{NOT_WORKING}: {why}").into(),
            (_, false) => super::mcp_add::fresh(&tool.id, cx).unwrap_or_else(|| purpose(&tool.id).1.into()),
        };
        let retry = (tool.broken.is_some() && !wait).then(|| try_again(format!("tile-{}-retry", tool.id), tool.id.to_string(), checking));
        let id = tool.id.clone();
        let who = allowed(on, |c| tool.pilots.iter().find(|(id, _)| id == c).map(|(_, on)| *on), cx);
        // On for the agents and answering: Connected, as a connected catalogue row says, before who may use it.
        let connected = (on && tool.broken.is_none() && !wait).then(|| {
            let sel = format!("tile-{}-connected", tool.id);
            let mark = state_mark(nova_kit::controls::StatusMark::ok(format!("tool-{}", tool.id), "Connected"), cx).debug_selector(move || sel.clone());
            div().flex().items_center().gap(u(12.)).child(mark).child(who_cell(i, who.clone(), cx))
        });
        let end = retry.or(connected);
        let to = slug.clone();
        let connect = move |e: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            let id = id.clone();
            tool_write(move |api| real::attach(api, &id, true), w, cx);
            go(to.clone())(e, w, cx);
        };
        grid = grid.child(tool_row(i, tool.id.to_string(), tool_mark(&tool, ROW_ICON, cx), tool.name.clone(), sub, on, wait, who, slug, connect, end, i + 1 == n, cx));
    }
    // With search words, a card none of them is in is left out.
    // The connectors on offer are what there is to add (minimal friction: no "No tools yet").
    let connectors = connectors_section(cx);
    let body = (!none).then_some(grid);
    let built_in = if search_matches(&q, &[BUILT_IN_WORDS]) { builtin_card(cx) } else { None };
    let parts: Vec<Div> = connectors.into_iter().chain(body).chain(built_in).collect();
    stacked(col, parts, cx)
}

/// T46: each catalogue connector's state in the scenes (no store): GitHub connected, the rest offered.
#[derive(Default)]
struct SampleConnectors(Option<HashMap<String, ToolState>>);
impl Global for SampleConnectors {}

/// The open token fields: each catalogue connector's, with its text.
#[derive(Default)]
struct TokenForm(HashMap<String, Entity<TextField>>);
impl Global for TokenForm {}

fn token_form(id: &str, cx: &App) -> Option<Entity<TextField>> {
    cx.try_global::<TokenForm>().and_then(|f| f.0.get(id).cloned())
}

/// Connector `id`'s token field, new and empty.
fn token_field(id: &str, cx: &mut App) -> Entity<TextField> {
    let field = cx.new(|cx| TextField::new("Paste the token", Role::BODY, cx).secure());
    cx.default_global::<TokenForm>().0.insert(id.to_string(), field.clone());
    field
}

fn open_token_field(id: &str, cx: &mut App) {
    token_field(id, cx);
    cx.refresh_windows();
}

fn close_token_field(id: &str, cx: &mut App) {
    cx.default_global::<TokenForm>().0.remove(id);
    cx.refresh_windows();
}

/// Try again on a row whose server did not answer (`sel` its handle): asks connector `id` now, whatever its last
/// answer's age, and the page reads again on the answer. Off while that ask is under way (`busy`).
fn try_again(sel: String, id: String, busy: bool) -> Div {
    let b = Button::setting(ElementId::Name(sel.clone().into()), "Try again", ButtonKind::Secondary).on_click(move |_, w, cx| {
        // The row under it opens the server's page; Try again stays here.
        cx.stop_propagation();
        if let Some(api) = nova_data::api(cx) {
            super::mcp_add::recount(api, id.clone(), w.window_handle(), cx);
        }
    });
    div().debug_selector(move || sel.clone()).child(if busy { b.disabled() } else { b })
}

/// What a tool waiting for its sign-in reads, on its tile and on its Connectors row alike.
const WAITING: &str = "Waiting for sign-in";
/// What a row whose server failed when it was last asked says at its end.
const NOT_WORKING: &str = "Not working";
/// When a row out of the month's free credits gets them back: the code holds it until the month turns, and knows no
/// date of the service's own.
const CREDITS_BACK: &str = "The free credits come back when the month turns.";

/// The tools whose Connectors row waits for its sign-in, by catalogue id and by connector id: their tiles read the
/// row's state, never a second one.
fn waiting(cx: &mut App) -> Vec<String> {
    let rows = catalogue(cx).into_iter().filter(|r| r.state == ToolState::NeedsSignIn);
    rows.flat_map(|r| [r.known.id.to_string()].into_iter().chain(r.connector)).collect()
}

/// The scenes' catalogue: every entry of `CATALOG` with its sample state.
pub fn sample_catalogue(cx: &mut App) -> Vec<CatalogRow> {
    let states = cx.default_global::<SampleConnectors>().0.get_or_insert_with(|| HashMap::from([("github".to_string(), ToolState::Connected)])).clone();
    CATALOG
        .iter()
        .map(|k| {
            let why = NOT_RENEWED.with(|m| m.borrow().get(k.id).cloned());
            let staged = sign_in_line(k.id).is_some() || why.is_some();
            let state = states.get(k.id).copied().or_else(|| staged.then_some(ToolState::NeedsSignIn)).unwrap_or(ToolState::Available);
            let (state, why) = STAGED_ROW.with(|m| m.borrow().get(k.id).cloned()).unwrap_or((state, why));
            CatalogRow { known: k.clone(), state, connector: (state != ToolState::Available).then(|| k.id.to_string()), brought_by: None, why }
        })
        .collect()
}

fn set_sample(id: &str, state: ToolState, cx: &mut App) {
    let mut all = sample_catalogue(cx).into_iter().map(|r| (r.known.id.to_string(), r.state)).collect::<HashMap<_, _>>();
    all.insert(id.to_string(), state);
    cx.set_global(SampleConnectors(Some(all)));
    cx.refresh_windows();
}

/// #771: the services the Connectors list draws, by catalogue and connector id: the tile grid leaves them out, so
/// each service is drawn once, with one Connect.
fn listed(cx: &mut App) -> Vec<String> {
    let services = through_agents::SERVICES.iter().map(|s| s.0.to_string());
    catalogue(cx).into_iter().flat_map(|r| [r.known.id.to_string()].into_iter().chain(r.connector)).chain(services).collect()
}

/// The catalogue Tools shows: the person's (`tools_catalog`) on their data, else the sample.
fn catalogue(cx: &mut App) -> Vec<CatalogRow> {
    match ui(cx).real.as_ref() {
        Some(r) => r.lists.catalog.clone(),
        None => sample_catalogue(cx),
    }
}

/// The words a sign-in ends with when the server refused it with `error=access_denied` (seq-accounts `mcp_auth` asserts
/// them): the scenes show these, never words the code does not produce.
#[cfg(any(test, feature = "catalog"))]
pub const REFUSED_SAMPLE: &str = "the server said: \"access_denied\"";

thread_local! {
    /// #720: the catalogue connectors signing in through their server's own sign-in, by id, each with the one Connect
    /// line under its row (`None` before its first step).
    static SIGNING_IN: RefCell<HashMap<String, Option<Connect>>> = RefCell::default();
    /// Each catalogue connector's latest sign-in, by id: the steps of one cancelled or replaced are not drawn.
    static SIGN_IN_RUN: RefCell<HashMap<String, u64>> = RefCell::default();
    /// Scenes: why a catalogue connector's saved sign-in was not renewed (`CatalogRow::why`), by id.
    static NOT_RENEWED: RefCell<HashMap<String, String>> = RefCell::default();
    /// Scenes: a catalogue connector's state and why, by id, over the sample's.
    static STAGED_ROW: RefCell<HashMap<String, (ToolState, Option<String>)>> = RefCell::default();
}

/// Scenes: catalogue connector `id` reads `state`, saying `why`.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_row(id: &str, state: ToolState, why: Option<String>) {
    STAGED_ROW.with(|m| m.borrow_mut().insert(id.to_string(), (state, why)));
}

/// Scenes: catalogue connector `id` waits for its sign-in because its saved one was not renewed, for `why`.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_not_renewed(id: &str, why: String) {
    NOT_RENEWED.with(|m| m.borrow_mut().insert(id.to_string(), why));
}

/// A new sign-in of `id`: its number; the steps of every earlier one are dropped from here on.
fn next_run(id: &str) -> u64 {
    SIGN_IN_RUN.with(|m| *m.borrow_mut().entry(id.to_string()).and_modify(|n| *n += 1).or_insert(1))
}

fn is_run(id: &str, run: u64) -> bool {
    SIGN_IN_RUN.with(|m| m.borrow().get(id) == Some(&run))
}

/// What Sign in says on a row only the agent's own CLI brought (no connector of Nova's to sign in).
pub const BROUGHT_ONLY: &str = "Claude Code brought this one; sign in to it in Claude Code (/mcp)";

/// Scenes: catalogue connector `id` waits for its sign-in, its Connect line at `line`.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_sign_in(id: &str, line: Option<Connect>) {
    SIGNING_IN.with(|m| m.borrow_mut().insert(id.to_string(), line));
}

fn sign_in_line(id: &str) -> Option<Option<Connect>> {
    SIGNING_IN.with(|m| m.borrow().get(id).cloned())
}

fn set_line(id: &str, line: Option<Option<Connect>>, cx: &mut App) {
    SIGNING_IN.with(|m| match line {
        Some(l) => m.borrow_mut().insert(id.to_string(), l),
        None => m.borrow_mut().remove(id),
    });
    cx.refresh_windows();
}

/// #720: an HTTP connector's own sign-in (`connector_sign_in`) off the UI thread; each step redraws its Connect line and
/// Connected clears it (the row says so).
fn sign_in(id: &'static str, connector: Option<String>, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else {
        return set_line(id, Some(Some(Connect::Starting)), cx);
    };
    let Some(connector) = connector else {
        return set_line(id, Some(Some(Connect::Failed { reason: BROUGHT_ONLY.into() })), cx);
    };
    let run = next_run(id);
    let (tx, rx) = nova_data::async_channel::unbounded();
    nova_data::seq_shell::rt::spawn(async move {
        let on = move |c| {
            let _ = tx.try_send(c);
        };
        let _ = api.connector_sign_in(connector, on).await;
    });
    set_line(id, Some(Some(Connect::Starting)), cx);
    cx.spawn(async move |cx| {
        while let Ok(step) = rx.recv().await {
            let line = (!matches!(step, Connect::Connected { .. })).then_some(Some(step));
            let _ = cx.update(|cx| is_run(id, run).then(|| set_line(id, line, cx)));
        }
    })
    .detach();
}

/// Connect: a token connector asks for its token; an OAuth one is installed signed out, its sign-in page opens and the
/// row waits for the token it gives. An HTTP one also offers its server's own sign-in (Sign in, #720) beside the token
/// field, which stays the route that works until Nova is registered as an MCP client (#817).
/// Cancel while a sign-in is open: it keeps nothing, its browser wait ends, and the row offers Sign in again.
fn cancel_sign_in(id: &'static str, connector: Option<String>, cx: &mut App) {
    next_run(id);
    if let (Some(api), Some(c)) = (nova_data::api(cx), connector) {
        api.connector_sign_in_cancel(c);
    }
    set_line(id, None, cx);
}

/// Why the row's saved sign-in was not renewed, in the server's plain words, under the row.
fn renew_line(id: &'static str, why: &str, cx: &App) -> Div {
    let t = cx.theme().clone();
    let mut words = why.chars();
    let words: String = words.next().map(|c| c.to_uppercase().chain(words).collect()).unwrap_or_default();
    let d = div().flex().items_center().gap(u(10.)).pl(u(SUB_X)).pr(u(14.)).pb(u(10.));
    d.child(icon("x", 12., t.bad_text)).child(label(words, Role::SECONDARY, t.bad_text)).debug_selector(move || format!("connector-{id}-renew"))
}

fn connect_clicked(k: &'static Known, window: &mut Window, cx: &mut App) {
    // A connected GitHub never asks for a token. GitHub connects on Nova's GitHub sign-in: signed
    // in, Connect installs it at once; signed out (or in the scenes), it opens that sign-in, never a token field.
    if k.id == nova_data::seq_shell::connectors::GITHUB {
        match ui(cx).real.as_ref().map(|r| r.api.tools_connect(k.id.to_string(), None)) {
            Some(Ok(_)) => update(window, cx, |s| s.reload()),
            _ => super::navigate(nova_shell::Route::SettingsPage("account".into()), window, cx),
        }
        return;
    }
    if k.auth == Auth::OAuth {
        // Sign-in is one click, never a pasted token. An HTTP server
        // signs in through its own sign-in (MCP authorization, the client registered for us): Connect installs it
        // and opens the browser at once. A Google entry waits on its row (#1051), never on a pasted token.
        let connector = match ui(cx).real.as_ref().map(|r| r.api.tools_connect(k.id.to_string(), None)) {
            Some(Ok(c)) => Some(c.id),
            Some(Err(e)) => return overlays::toast(Toast::error("Could not connect").detail(e), cx),
            None => {
                set_sample(k.id, ToolState::NeedsSignIn, cx);
                Some(k.id.to_string())
            }
        };
        update(window, cx, |s| s.reload());
        if k.kind == Kind::Http {
            sign_in(k.id, connector, cx);
        }
        return;
    }
    open_token_field(k.id, cx);
}

/// The rows whose Advanced is open: a token field for a server that signs in, Google's client form.
#[derive(Default)]
struct AdvancedOpen(BTreeSet<String>);
impl Global for AdvancedOpen {}

fn advanced_open(id: &str, cx: &App) -> bool {
    cx.try_global::<AdvancedOpen>().is_some_and(|a| a.0.contains(id))
}

/// "Advanced" under a row: the developer route (a token, a client of your own), folded until asked for.
fn advanced(id: &'static str, cx: &App) -> Div {
    let open = advanced_open(id, cx);
    let b = Button::new(ElementId::Name(format!("connector-advanced-{id}").into()), ButtonKind::Text)
        .label("Advanced")
        .icon(if open { "chevron-up" } else { "chevron-down" })
        .on_click(move |_, _, cx| {
            let a = &mut cx.default_global::<AdvancedOpen>().0;
            if !a.remove(id) {
                a.insert(id.to_string());
            }
            cx.refresh_windows();
        });
    under().child(div().debug_selector(move || format!("connector-{id}-advanced")).child(b))
}

/// What a row that cannot sign in with one click yet says, plainly, under its name.
fn not_yet(id: &'static str, words: &'static str, cx: &App) -> Div {
    under().debug_selector(move || format!("connector-{id}-not-yet")).child(label(words, Role::SECONDARY, cx.theme().text2))
}

/// A server with no sign-in of its own takes a token.
const TOKEN_NOT_YET: &str = "Make a token in the service and paste it here.";

/// Gmail, Drive and Calendar come through the person's agent (`seq_shell::through_agents`): one click, no client ids
/// or secrets, and a pick of agent (Claude, Codex or Antigravity) when there are several. What the agents said, which
/// are on this computer, whether a read is under way, and whether the person went out to connect one (the rows read
/// again when they come back).
#[derive(Default)]
struct Agents {
    seen: Option<Vec<(&'static str, &'static str)>>,
    on: Vec<&'static str>,
    reading: bool,
    out: bool,
    active: bool,
}
impl Global for Agents {}

/// The services connected through an agent (service, agent), and the agents on this computer.
type AgentsSaid = (Vec<(&'static str, &'static str)>, Vec<&'static str>);

thread_local! {
    /// Scenes: what the agents say, in place of their CLIs.
    static AGENT_STAGE: RefCell<Option<AgentsSaid>> = const { RefCell::new(None) };
    /// How many times the agents were asked.
    static AGENT_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Each row's Connect or Manage, where its menus anchor.
    static AGENT_SLOTS: RefCell<HashMap<&'static str, overlays::AnchorSlot>> = RefCell::default();
    /// Scenes: the row whose menu opens once the page has drawn, which menu, and the frames left to wait for its pill.
    static PICK_STAGE: std::cell::Cell<Option<(&'static str, Staged, u8)>> = const { std::cell::Cell::new(None) };
}

/// Scenes: the menu a staged row opens.
#[derive(Clone, Copy)]
enum Staged {
    /// The agents that could bring the service.
    Agents,
    /// Manage's menu.
    Manage,
}

/// Scenes: `seen` (service, agent) are connected, and `on` are on this computer.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_agents(seen: Vec<(&'static str, &'static str)>, on: Vec<&'static str>) {
    AGENT_STAGE.with(|s| *s.borrow_mut() = Some((seen, on)));
}

/// Scenes: `service`'s picker opens once the page has drawn.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_pick(service: &'static str) {
    PICK_STAGE.with(|p| p.set(Some((service, Staged::Agents, PICK_FRAMES))));
}

/// Scenes: row `id`'s Manage menu opens once the page has drawn.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_manage(id: &'static str) {
    PICK_STAGE.with(|p| p.set(Some((id, Staged::Manage, PICK_FRAMES))));
}

/// Whether Tools row `id` comes through an agent.
fn through_agent(id: &str) -> bool {
    through_agents::SERVICES.iter().any(|s| s.0 == id)
}

/// Asks the agents what comes through them: their CLIs off the UI thread (Claude's `mcp list` takes seconds), the
/// sample's at once.
fn read_agents(cx: &mut App) {
    AGENT_READS.with(|c| c.set(c.get() + 1));
    let Some(api) = nova_data::api(cx).filter(|_| AGENT_STAGE.with(|s| s.borrow().is_none())) else {
        let staged = AGENT_STAGE.with(|s| s.borrow().clone());
        let (seen, on) = staged.unwrap_or_else(|| (vec![("gmail", "claude"), ("calendar", "claude")], vec!["claude", "codex"]));
        let a = cx.default_global::<Agents>();
        (a.seen, a.on) = (Some(seen), on);
        return;
    };
    cx.default_global::<Agents>().reading = true;
    let (tx, rx) = nova_data::async_channel::bounded(1);
    nova_data::seq_shell::rt::spawn(async move {
        let through = api.tools_through().await;
        let _ = tx.send((through, api.tools_agents())).await;
    });
    cx.spawn(async move |cx| {
        // A read that never answers settles as nothing connected, so the page does not ask again every frame.
        let (seen, on): AgentsSaid = rx.recv().await.unwrap_or_default();
        cx.update(|cx| {
            let a = cx.default_global::<Agents>();
            (a.seen, a.on, a.reading) = (Some(seen), on, false);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The agents are asked once the page draws, and again when the person comes back from connecting one.
fn agents_now(window: &Window, cx: &mut App) {
    let active = window.is_window_active();
    let a = cx.default_global::<Agents>();
    let back = a.out && active && !a.active;
    a.active = active;
    if back {
        a.out = false;
    }
    if back || (a.seen.is_none() && !a.reading) {
        read_agents(cx);
    }
}

/// Opens `agent`'s page for its connectors, where a service is added or removed; the rows read again on the way back.
fn open_agent_page(agent: &str, cx: &mut App) {
    if let Some(url) = through_agents::connectors_page(agent) {
        cx.open_url(url);
    }
    cx.default_global::<Agents>().out = true;
}

/// An agent's name ("Codex" for "codex").
fn agent_name(agent: &'static str) -> &'static str {
    through_agents::AGENTS.iter().find(|a| a.0 == agent).map_or(agent, |a| a.1)
}

/// Where row `id`'s menus open: under its Connect or its Manage, once drawn.
fn slot_rect(id: &str, cx: &mut App) -> Option<overlays::Rect> {
    let slot = AGENT_SLOTS.with(|s| s.borrow().get(id).cloned())?;
    slot.rect(cx)
}

/// Opens `agent`'s page for its connectors and keeps the pick, which leads service `id`'s fallback (a
/// run uses whichever agent is running the Pilot, falling back to another that has it; the choice is saved).
fn connect_with(id: &'static str, agent: &'static str, window: &mut Window, cx: &mut App) {
    open_agent_page(agent, cx);
    if ui(cx).real.is_some() {
        tool_write(move |api| api.tools_through_pick(id.into(), agent.into()), window, cx);
    }
}

/// The agents a service already comes through, in the order a run falls back through them.
fn agents_with(id: &str, cx: &mut App) -> Vec<&'static str> {
    cx.default_global::<Agents>().seen.iter().flatten().filter(|s| s.0 == id).map(|s| s.1).collect()
}

/// The agents on this computer that do not bring service `id` yet: Connect adds one of them.
fn agents_to_add(id: &str, cx: &mut App) -> Vec<&'static str> {
    let have = agents_with(id, cx);
    cx.default_global::<Agents>().on.iter().copied().filter(|a| !have.contains(a)).collect()
}

/// Connect on a service: with no agent on this computer, Providers; with one left to add, its connectors page; with
/// several, a picker of them.
fn connect_through(id: &'static str, window: &mut Window, cx: &mut App) {
    if cx.default_global::<Agents>().on.is_empty() {
        return super::navigate(nova_shell::Route::SettingsPage("providers".into()), window, cx);
    }
    match agents_to_add(id, cx).as_slice() {
        [] => {}
        [one] => connect_with(id, one, window, cx),
        _ => pick_agent(id, window, cx),
    }
}

/// The picker of the agents on this computer that do not bring `id` yet, under its Connect or Manage.
fn pick_agent(id: &'static str, window: &mut Window, cx: &mut App) {
    let Some(anchor) = slot_rect(id, cx) else { return };
    let more = agents_to_add(id, cx);
    let entries = through_agents::AGENTS
        .iter()
        .filter(|a| more.contains(&a.0))
        .map(|&(agent, name, _)| MenuEntry::Item(MenuItem::new(agent, agent_lead(agent, cx), name).on_select(move |w, cx| connect_with(id, agent, w, cx))))
        .collect();
    overlays::open_menu(format!("connector-{id}-agents"), anchor, overlays::Placement::MENU, PICK_W, entries, None, None, window, cx);
}

/// The icon an agent's menu row leads with: the mark its row draws ([`brand`], through `logos`), so Codex is its own
/// mark, not the OpenAI knot its models carry.
fn agent_mark(agent: &str) -> Option<&'static str> {
    let k = nova_kit::logos::key(agent)?;
    nova_kit::icons::path(&format!("brand-{k}"))?.strip_prefix("icons/")?.strip_suffix(".svg")
}

/// An agent's mark at the head of a menu row, in the theme's logo colour.
fn agent_lead(agent: &str, cx: &App) -> Lead {
    let t = cx.theme();
    match (agent_mark(agent), nova_kit::logos::key(agent)) {
        (Some(mark), Some(k)) => Lead::Tinted(mark, nova_kit::logos::colour(k, t.mode, t.text1)),
        (Some(mark), None) => Lead::Tinted(mark, t.text1),
        _ => Lead::None,
    }
}

/// The agent picker's width: room for Antigravity beside its mark.
const PICK_W: f32 = 200.;

/// Manage's menu width: room for "Add through another agent" beside its icon.
const MANAGE_W: f32 = 240.;

/// How many frames a staged menu waits for its row's pill to draw (a page that never draws it gives up).
const PICK_FRAMES: u8 = 3;

/// Scenes: the staged menu opens once its row's pill has drawn.
fn stage_picker(window: &mut Window, cx: &mut App) {
    let Some((id, menu, left)) = PICK_STAGE.with(|p| p.take()) else { return };
    window.defer(cx, move |w, cx| {
        if slot_rect(id, cx).is_some() {
            match menu {
                Staged::Agents => pick_agent(id, w, cx),
                Staged::Manage => open_manage(id, w, cx),
            }
        } else if left > 1 {
            PICK_STAGE.with(|p| p.set(Some((id, menu, left - 1))));
            w.refresh();
        }
    });
}

/// Whether Nova has a server of its own for row `id`: a catalogue connector's, or a Google one it added before.
fn own_server(id: &str, cx: &mut App) -> bool {
    catalogue(cx).iter().any(|r| r.known.id == id && r.state != ToolState::Available)
}

/// The one action on a connected row (coordinator: "A connected row should have one action. Give every connected row
/// the same "Manage" pill"); its menus open under it.
fn manage(id: &'static str) -> Div {
    let slot = AGENT_SLOTS.with(|s| s.borrow_mut().entry(id).or_default().clone());
    let b = Button::setting(ElementId::Name(format!("connector-manage-{id}").into()), "Manage", ButtonKind::Secondary).on_click(move |_, w, cx| open_manage(id, w, cx));
    div().debug_selector(move || format!("connector-manage-{id}")).relative().child(b).child(slot.probe())
}

/// Manage's menu: Add through another agent (the fallback a run takes) while an agent could still bring the service,
/// then Remove. A catalogue connector is Nova's own server, which every agent gets, so it has Remove alone.
fn open_manage(id: &'static str, window: &mut Window, cx: &mut App) {
    let Some(anchor) = slot_rect(id, cx) else { return };
    let none_here = cx.default_global::<Agents>().on.is_empty();
    let mut entries = Vec::new();
    if through_agent(id) && (none_here || !agents_to_add(id, cx).is_empty()) {
        entries.push(MenuEntry::Item(MenuItem::new("add", Lead::Icon("plus"), "Add through another agent").on_select(move |w, cx| connect_through(id, w, cx))));
    }
    entries.push(MenuEntry::Item(MenuItem::new("remove", Lead::Icon("trash"), "Remove").on_select(move |w, cx| remove_connected(id, w, cx))));
    overlays::open_menu(format!("connector-{id}-manage"), anchor, overlays::Placement::MENU, MANAGE_W, entries, None, None, window, cx);
}

/// Remove on a connected row. Nova's own server for it goes at once. A service that comes through agents is taken out
/// of one agent: the one it comes through, or with several, the one picked.
fn remove_connected(id: &'static str, window: &mut Window, cx: &mut App) {
    if own_server(id, cx) {
        remove_clicked(id.to_string(), window, cx);
    }
    match agents_with(id, cx).as_slice() {
        [] => {}
        [one] => remove_through(id, one, cx),
        vias => {
            let Some(anchor) = slot_rect(id, cx) else { return };
            let entries = vias
                .iter()
                .map(|&agent| MenuEntry::Item(MenuItem::new(agent, agent_lead(agent, cx), agent_name(agent)).on_select(move |_, cx| remove_through(id, agent, cx))))
                .collect();
            overlays::open_menu(format!("connector-{id}-remove-from"), anchor, overlays::Placement::MENU, PICK_W, entries, None, None, window, cx);
        }
    }
}

/// On Manage, removing just Claude or Codex removes it there and nowhere else. Takes service `id` out
/// of `agent` alone, through that agent's own CLI (`tools_through_remove`, off the UI thread), then the rows read
/// again; a claude.ai connector, which only the person can take out of their account, opens its page. The scenes drop
/// that one pair.
fn remove_through(id: &'static str, agent: &'static str, cx: &mut App) {
    let Some(api) = nova_data::api(cx).filter(|_| AGENT_STAGE.with(|s| s.borrow().is_none())) else {
        AGENT_STAGE.with(|s| s.borrow_mut().iter_mut().for_each(|(seen, _)| seen.retain(|p| *p != (id, agent))));
        if let Some(seen) = cx.default_global::<Agents>().seen.as_mut() {
            seen.retain(|p| *p != (id, agent));
        }
        cx.refresh_windows();
        return;
    };
    let (tx, rx) = nova_data::async_channel::bounded(1);
    nova_data::seq_shell::rt::spawn(async move {
        let _ = tx.send(api.tools_through_remove(id.into(), agent.into()).await).await;
    });
    cx.spawn(async move |cx| {
        let said = rx.recv().await.unwrap_or_else(|_| Err("it did not answer".into()));
        cx.update(|cx| match said {
            Ok(through_agents::Removal::Removed) => read_agents(cx),
            Ok(through_agents::Removal::OnPage(_)) => open_agent_page(agent, cx),
            Err(e) => overlays::toast(Toast::error("Could not remove that").detail(e), cx),
        });
    })
    .detach();
}

/// A service that comes through an agent: "via" and each agent's mark (its name on hover), and Manage; Connect while
/// nothing brings it. A server Nova added for it before (its own Google sign-in) counts as connected, with the dot;
/// one still waiting for that sign-in can be removed.
fn agent_row(id: &'static str, (name, does, logo): (&'static str, &'static str, &'static str), nova: Option<&CatalogRow>, last: bool, cx: &mut App) -> Div {
    use nova_kit::overlays::KitTooltip;
    let t = cx.theme().clone();
    let vias = agents_with(id, cx);
    let own = nova.map(|r| r.state);
    let mut right = div().flex().items_center().gap(u(12.));
    if !vias.is_empty() {
        // "via" plus the provider's icon replaces "via Claude", at row-icon size, with the name as a tooltip; connected
        // via Claude and via Codex shows both icons. No green dot where "via" is shown, because the via icons already
        // say it's connected.
        let marks: Vec<_> = vias
            .iter()
            .map(|&agent| {
                let sel = format!("connector-{id}-via-{agent}");
                div().id(ElementId::Name(sel.clone().into())).debug_selector(move || sel.clone()).flex_none().child(brand(agent, ROW_ICON, cx)).kit_tooltip(agent_name(agent))
            })
            .collect();
        right = right.child(div().debug_selector(move || format!("connector-{id}-via")).flex().items_center().gap(u(8.)).child(label("via", Role::SECONDARY, t.text2)).children(marks));
    } else if own == Some(ToolState::Connected) {
        right = right.child(state_mark(nova_kit::controls::StatusMark::ok(format!("connector-{id}"), "Connected"), cx));
    }
    if !vias.is_empty() || own == Some(ToolState::Connected) {
        right = right.child(manage(id));
    } else {
        let slot = AGENT_SLOTS.with(|s| s.borrow_mut().entry(id).or_default().clone());
        let b = Button::setting(ElementId::Name(format!("connector-connect-{id}").into()), "Connect", ButtonKind::Secondary).on_click(move |_, w, cx| connect_through(id, w, cx));
        right = right.child(div().debug_selector(move || format!("connector-connect-{id}")).relative().child(b).child(slot.probe()));
        if own == Some(ToolState::NeedsSignIn) {
            let b = Button::setting(ElementId::Name(format!("connector-remove-{id}").into()), "Remove", ButtonKind::Secondary).on_click(move |_, w, cx| remove_clicked(id.to_string(), w, cx));
            right = right.child(div().debug_selector(move || format!("connector-remove-{id}")).child(b));
        }
    }
    // R2: once the agents are read and none is on this computer, no agent offers the service: the row says so, and
    // where to add one, where it says what the service does.
    let a = cx.default_global::<Agents>();
    let none_here = a.seen.is_some() && a.on.is_empty() && vias.is_empty() && own != Some(ToolState::Connected);
    let sub: SharedString = if none_here { format!("No agent on this computer offers {name}. Add one under Providers.").into() } else { does.into() };
    let row = list_row(ElementId::Name(format!("connector-{id}").into()), name, brand(logo, ROW_ICON, cx)).sub(sub).right(right).last(last);
    div().debug_selector(move || format!("connector-{id}")).child(row)
}

/// The size a row's icons are drawn at (its lead logo, and the marks of the agents a service comes through): the kit
/// row's.
const ROW_ICON: f32 = nova_kit::controls::LEAD_ICON;

/// Google Calendar, which comes through an agent only (Nova has no server of its own for it).
const CALENDAR: (&str, &str, &str) = ("Google Calendar", "Pilots read and add calendar events.", "calendar");

/// A field boxed as every field under a row is.
fn boxed(field: Entity<TextField>, cx: &App) -> Div {
    let t = cx.theme();
    // min_w_0: at a narrow column the field gives way, so the Save pill beside it stays inside the card (ui-w24).
    nova_kit::controls::field_well(t).flex_1().min_w_0().overflow_hidden().h(u(32.)).px(u(10.)).child(field)
}

/// A line under a row's text (the token field, the client form).
fn under() -> Div {
    div().flex().items_center().gap(u(10.)).pl(u(SUB_X)).pr(u(14.)).pb(u(10.))
}

fn save_token(id: String, token: String, window: &mut Window, cx: &mut App) {
    if ui(cx).real.is_some() {
        let id = id.clone();
        tool_write(move |api| api.tools_connect(id, Some(token)).map(|_| ()), window, cx);
    } else if !token.trim().is_empty() {
        set_sample(&id, ToolState::Connected, cx);
    }
    set_line(&id, None, cx);
    close_token_field(&id, cx);
}

fn remove_clicked(id: String, window: &mut Window, cx: &mut App) {
    set_line(&id, None, cx);
    close_token_field(&id, cx);
    if ui(cx).real.is_some() {
        tool_write(move |api| api.tools_remove(id).map(|_| ()), window, cx);
    } else {
        set_sample(&id, ToolState::Available, cx);
    }
}

fn connector_row(r: &CatalogRow, last: bool, cx: &mut App) -> Div {
    let k: &'static Known = CATALOG.iter().find(|k| k.id == r.known.id).expect("a catalogue entry");
    let id = k.id;
    let state: Div = match r.state {
        ToolState::Available => div(),
        // A state is a glyph and its word; Manage beside it holds the rest.
        ToolState::Connected => div().flex().items_center().child(state_mark(nova_kit::controls::StatusMark::ok(format!("connector-{id}"), "Connected"), cx)),
        ToolState::NeedsSignIn => div().flex().items_center().child(state_mark(nova_kit::controls::StatusMark::neutral(format!("connector-{id}"), WAITING), cx)),
        ToolState::Broken => div().flex().items_center().child(state_mark(nova_kit::controls::StatusMark::bad(format!("connector-{id}"), NOT_WORKING), cx)),
    };
    let action: Div = match r.state {
        ToolState::Available => {
            let b = Button::setting(ElementId::Name(format!("connector-connect-{id}").into()), "Connect", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, w, cx| connect_clicked(k, w, cx));
            div().debug_selector(move || format!("connector-connect-{id}")).child(b)
        }
        // Broken is still set up: Manage holds Remove and the rest.
        ToolState::Connected | ToolState::Broken => manage(id),
        // Waiting for its sign-in is not connected yet: Remove gives it up.
        ToolState::NeedsSignIn => {
            let b = Button::setting(ElementId::Name(format!("connector-remove-{id}").into()), "Remove", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, w, cx| remove_clicked(id.to_string(), w, cx));
            div().debug_selector(move || format!("connector-remove-{id}")).child(b)
        }
    };
    // #720: an HTTP connector waiting for its sign-in offers its server's own sign-in, unless one is under way, and
    // always keeps the paste-a-token route under the row (the one that works until #817).
    let line = sign_in_line(id).flatten();
    let busy = line.as_ref().is_some_and(|l| !matches!(l, Connect::Failed { .. }));
    let waits = r.state == ToolState::NeedsSignIn && k.auth == Auth::OAuth && k.kind == Kind::Http;
    // Out of the month's credits: only a call that goes through, a new key or a sign-in ends it, so the row offers the
    // last two, never Try again (listing the tools costs nothing and proves nothing).
    let credits = nova_data::sequence_core::connectors::limit_words(nova_data::sequence_core::connectors::Limit::Credits);
    let spent = r.state == ToolState::Broken && r.why.as_deref() == Some(credits);
    let offers = waits || spent;
    let again = (offers && !busy).then(|| {
        let c = r.connector.clone();
        let b = Button::setting(ElementId::Name(format!("connector-sign-in-{id}").into()), "Sign in", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| sign_in(id, c.clone(), cx));
        div().debug_selector(move || format!("connector-{id}-sign-in")).child(b)
    });
    // #771: beside its Sign in a waiting row drops the words, so the row fits a 720 window at Large text. Good Company:
    // no status dot, the Sign in button says what it waits for.
    let state = if again.is_some() { div() } else { state };
    let retry = r.connector.clone().filter(|_| r.state == ToolState::Broken && !spent).map(|c| {
        let busy = super::mcp_add::checking(&c, cx);
        try_again(format!("connector-{id}-retry"), c, busy)
    });
    let right = div().flex().items_center().gap(u(12.)).child(state.debug_selector(move || format!("connector-{id}-state"))).children(again).children(retry).child(action);
    let open = token_form(id, cx).filter(|_| !offers || advanced_open(id, cx)).or_else(|| (offers && advanced_open(id, cx)).then(|| token_field(id, cx)));
    let fold = offers && !busy;
    let back = spent.then(|| under().debug_selector(move || format!("connector-{id}-back")).child(label(CREDITS_BACK, Role::META, cx.theme().text3)));
    let renew = r.why.as_deref().filter(|_| waits && line.is_none()).map(|why| renew_line(id, why, cx));
    // What to know before connecting it (a search's cost), until it is connected.
    let before = matches!(r.state, ToolState::Available | ToolState::NeedsSignIn) && !k.note.is_empty();
    let note = before.then(|| under().debug_selector(move || format!("connector-{id}-note")).child(label(k.note, Role::META, cx.theme().text3)));
    // A broken row says what its server last answered, where the row says what it does.
    let sub: SharedString = match (&r.state, &r.why) {
        (ToolState::Broken, Some(why)) => why.clone().into(),
        _ => k.does.into(),
    };
    let row = list_row(ElementId::Name(format!("connector-{id}").into()), k.name, brand(k.logo, ROW_ICON, cx))
        .sub(sub)
        .right(right)
        .last(last && open.is_none() && line.is_none() && renew.is_none() && !fold && note.is_none() && back.is_none());
    let mut d = div().debug_selector(move || format!("connector-{id}")).child(row).children(note).children(back);
    if let Some(l) = &line {
        // Under the row's text, as the token field is.
        let mut l2 = super::providers::connect_line(id, l, cx).pl(u(SUB_X));
        if busy {
            // While the browser is out: Cancel, the one way to stop it short of Remove.
            let c = r.connector.clone();
            let cancel = Button::setting(ElementId::Name(format!("connector-cancel-{id}").into()), "Cancel", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| cancel_sign_in(id, c.clone(), cx));
            let cancel = div().debug_selector(move || format!("connector-{id}-cancel")).child(cancel);
            l2 = l2.when(matches!(l, Connect::Starting), |d| d.child(div().flex_1())).child(cancel);
        }
        d = d.child(l2.debug_selector(move || format!("connector-{id}-line")));
    }
    d = d.children(renew);
    if fold {
        d = d.child(advanced(id, cx));
    }
    if let Some(field) = open {
        if !offers {
            d = d.child(not_yet(id, TOKEN_NOT_YET, cx));
        }
        let f2 = field.clone();
        let save = Button::primary(ElementId::Name(format!("connector-save-{id}").into()), "Save token").on_click(move |_, w, cx| {
            let token = f2.read(cx).text().to_string();
            save_token(id.to_string(), token, w, cx);
        });
        let get = Button::setting(ElementId::Name(format!("connector-get-{id}").into()), "Get a token", nova_kit::controls::ButtonKind::Secondary).icon("external").on_click(move |_, _, cx| cx.open_url(k.sign_in));
        d = d.child(under().debug_selector(move || format!("connector-{id}-token")).child(boxed(field, cx)).child(get).child(save));
    }
    d
}

/// The search field's key, what the page says when the words are in no tool, and the words the Built in card answers to.
pub const SEARCH: &str = "tools";
pub const NO_MATCH: &str = "No tools match";
const BUILT_IN_WORDS: &str = "Built in Browser Computer";

/// T46: Connectors, the catalogue of well-known MCP servers. Connect installs one for every Pilot's CLI. The search
/// words narrow it by a connector's name; `None` when they are in none.
fn connectors_section(cx: &mut App) -> Option<Div> {
    let q = search_query(SEARCH, cx);
    let mut rows: Vec<(&'static str, Option<CatalogRow>)> = Vec::new();
    for r in catalogue(cx) {
        let id = r.known.id;
        rows.push((id, Some(r)));
        if id == "drive" {
            rows.push(("calendar", None));
        }
    }
    let name = |r: &(&'static str, Option<CatalogRow>)| r.1.as_ref().map_or(CALENDAR.0, |c| c.known.name);
    rows.retain(|r| search_matches(&q, &[name(r), r.0]));
    let n = rows.len();
    // No connector is offered: no empty group card (the page's own empty state says so).
    if n == 0 {
        return None;
    }
    let mut s = open_section("Connectors", None, cx).debug_selector(|| "tools-connectors".into());
    for (i, (id, r)) in rows.iter().enumerate() {
        let last = i + 1 == n;
        s = s.child(match r {
            Some(r) if !through_agent(id) => connector_row(r, last, cx),
            Some(r) => agent_row(id, (r.known.name, r.known.does, r.known.logo), Some(r), last, cx),
            None => agent_row(id, CALENDAR, None, last, cx),
        });
    }
    Some(s)
}

/// The page's cards one under the other: the first led, the rest a card gap apart; with none, the line that says the
/// search words are in no tool.
fn stacked(col: Div, parts: Vec<Div>, cx: &App) -> Div {
    if parts.is_empty() {
        return col.child(super::ui::lead(div().debug_selector(|| "tools-none".into()).child(super::ui::meta(NO_MATCH, cx))));
    }
    parts.into_iter().enumerate().fold(col, |col, (i, p)| if i == 0 { col.child(super::ui::lead(p)) } else { col.child(gap(super::ui::CARD_GAP, p)) })
}

pub fn page(window: &mut Window, cx: &mut App) -> Div {
    agents_now(window, cx);
    note_front(window);
    stage_picker(window, cx);
    // Scenes: the sheet opens after the page is drawn (the layer is not openable mid-draw).
    if ADD_STAGE.with(|b| b.replace(false)) {
        window.defer(cx, |w, cx| super::mcp_add::open(nova_data::api(cx), w, cx));
    }
    let _t = cx.theme().clone();
    let (filter, attached) = (if BUILT_IN_STAGE.with(|b| b.get()) { 3 } else { ui(cx).tool_filter }, ui(cx).attached.clone());
    // The Built-in chip draws on the person's data only while the core serves its two switches
    // (`tool_switches_get`); the sample always keeps the spec'd look.
    let real = ui(cx).real.is_some();
    let filters: &[&str] = if real && builtin(cx).is_none() { &data::TOOL_FILTERS[..data::TOOL_FILTERS.len() - 1] } else { data::TOOL_FILTERS };
    let bar = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(u(8.))
        .child(Segmented::filter("tool-filter", filters.iter().copied(), filter.min(filters.len() - 1)).on_change(|i, w, cx| update(w, cx, |s| s.tool_filter = i)))
        .child(div().flex_1().child(search_input(SEARCH, "Search tools", cx)))
        .child(div().debug_selector(|| "add-mcp".into()).child(Button::setting("add-mcp", "Add MCP server", nova_kit::controls::ButtonKind::Secondary).icon("plus").on_click(|_, w, cx| super::mcp_add::open(nova_data::api(cx), w, cx))));
    let mut grid = open_section("More tools", None, cx);
    let switches = sample_switches(cx);
    let waits = waiting(cx);
    let listed = listed(cx);
    let q = search_query(SEARCH, cx);
    let shown: Vec<usize> = data::tools_for(filter).into_iter().filter(|&i| !listed.iter().any(|l| l == TOOLS[i].brand)).filter(|&i| search_matches(&q, &[TOOLS[i].name, TOOLS[i].brand])).collect();
    for (k, &i) in shown.iter().enumerate() {
        let tool = &TOOLS[i];
        let on = attached.get(i).copied().unwrap_or(false);
        let wait = !on && waits.iter().any(|w| w == tool.brand);
        let sub: SharedString = if on { tool.account.unwrap_or("harbor").into() } else if wait { WAITING.into() } else { "".into() };
        let slug = format!("tools/{}", tool.brand);
        let who = allowed(on, |c| switches.iter().find(|(s, _)| s == c).map(|(_, on)| *on), cx);
        let to = slug.clone();
        let connect = move |e: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            update(w, cx, |s| s.attached[i] = true);
            go(to.clone())(e, w, cx);
        };
        grid = grid.child(tool_row(i, tool.brand.to_string(), brand(tool.brand, ROW_ICON, cx), tool.name.into(), sub, on, wait, who, slug, connect, None, k + 1 == shown.len(), cx));
    }
    // The sample's card is the one the person's data draws: the same two rows, kept in the page's local settings.
    if COMPUTER_ON_STAGE.with(|b| b.replace(false)) {
        ui(cx);
        cx.global_mut::<super::state::Ui>().store.set(MAIN, "builtin.computer", super::data::Val::On(true));
    }
    let computer_on = ui(cx).store.get(MAIN, "builtin.computer").on();
    let computer = div().debug_selector(|| "builtin-computer-switch".into()).child(app_switch("builtin.computer", cx)).into_any_element();
    let built_in = builtin_rows(computer, computer_on, cx);
    if let Some(tools) = real_tools(cx) {
        return real_page(tools, filter, bar, window, cx);
    }
    let col = tools_head(cx).child(super::ui::lead(bar));
    if filter == 3 {
        return col.child(super::ui::lead(built_in));
    }
    let grid = (!shown.is_empty() || q.is_empty()).then_some(grid);
    let built_in = search_matches(&q, &[BUILT_IN_WORDS]).then_some(built_in);
    let parts: Vec<Div> = connectors_section(cx).into_iter().chain(grid).chain(built_in).collect();
    stacked(col, parts, cx)
}

/// #1051 rule 7: what the one-time notice says once existing tools turned read only.
pub const READ_ONLY_NOTICE: &str = "Your tools are read only now: Pilots can read but not draft, change or send, and an Always allow you gave a tool covers reads only. Open a tool to turn a scope back on.";

/// #1051 rule 7: the one-time notice on Tools, while the person has a tool and has not dismissed it (`Got it`), with
/// one row per tool that opens it (a store that had no tools when the grants turned read only never shows it: LOW 3).
fn read_only_notice(tools: &[ToolRow], cx: &mut App) -> Option<Div> {
    let r = ui(cx).real.as_ref()?;
    let seen = r.api.store.lock().unwrap().kv(GRANTS_NOTICE_KEY).ok().flatten().is_some();
    if tools.is_empty() || seen {
        return None;
    }
    let ok = Button::setting("grants-notice-ok", "Got it", ButtonKind::Secondary).on_click(|_, w, cx| {
        let e = ui(cx).real.as_ref().and_then(|r| r.api.store.lock().unwrap().set_kv(GRANTS_NOTICE_KEY, "1").err());
        update(w, cx, |s| s.reload());
        if let Some(e) = e {
            overlays::toast(Toast::error("Could not keep that").detail(e.to_string()), cx);
        }
    });
    let mut card = open_section("Read only", None, cx).child(row("grants-notice-row", READ_ONLY_NOTICE).flush().role(Role::SECONDARY).right(div().debug_selector(|| "grants-notice-ok".into()).child(ok)));
    for (i, tool) in tools.iter().enumerate() {
        let id = tool.id.clone();
        let r = row(ElementId::Name(format!("grants-notice-tool-{id}").into()), tool.name.clone()).flush().lead(tool_mark(tool, 18., cx), 14., 44.).role(Role::BODY).sub("Read only").on_click(go(format!("tools/{id}"))).last(i + 1 == tools.len());
        card = card.child(div().debug_selector(move || format!("grants-notice-tool-{id}")).child(r));
    }
    Some(super::ui::lead(card.debug_selector(|| "grants-notice".into())))
}

/// #1051: a scope's pill word.
fn scope_word(s: Scope) -> &'static str {
    match s {
        Scope::Read => "Read",
        Scope::Draft => "Draft",
        Scope::Write => "Write",
        Scope::Send => "Send",
    }
}

/// #1051: the provider's own page that revokes the grant on its side (Disconnect opens it), by catalogue id
/// (`extra["catalog"]`, never the name). Google lists the apps that hold an account's grant on its Connections page and
/// Slack on its apps management page; both are browser links, not app traffic.
pub fn revoke_page(catalog: &str) -> Option<&'static str> {
    match catalog {
        "github" => Some("https://github.com/settings/personal-access-tokens"),
        "gmail" | "drive" => Some("https://myaccount.google.com/connections"),
        "slack" => Some("https://slack.com/apps/manage"),
        "linear" => Some("https://linear.app/settings/account/security"),
        "notion" => Some("https://www.notion.so/profile/integrations"),
        "supermemory" => Some("https://console.supermemory.ai"),
        "web-search" => Some("https://www.firecrawl.dev/app/api-keys"),
        _ => None,
    }
}

/// Scenes: the scope line of a catalogue tool, from its catalogue server's table (what the person's row of it draws).
fn sample_covers(brand: &str) -> Vec<(Scope, Vec<&'static str>)> {
    let Some(k) = CATALOG.iter().find(|k| k.id == brand) else { return vec![] };
    let d = Draft { name: k.name.into(), kind: k.kind, command: k.command.into(), args: k.args.iter().map(|a| a.to_string()).collect(), url: k.url.into() };
    validate(&d, &[], &[]).map(|c| real::covers_of(&c)).unwrap_or_default()
}

/// Scenes: each sample tool's grant, read only until a pill turns a scope on.
#[derive(Default)]
struct SampleGrants(HashMap<String, BTreeSet<Scope>>);
impl Global for SampleGrants {}

/// Scenes: the sample tools whose sends never ask.
#[derive(Default)]
struct SampleNeverAsk(std::collections::HashSet<String>);
impl Global for SampleNeverAsk {}

/// Who a grant row is for: its account line, the tool's name and logo, and its provider's revoke page.
struct Who<'a> {
    line: String,
    name: &'a str,
    logo: &'a str,
    revoke: Option<&'static str>,
}

/// The scope tools line's pitch: it wraps inside the grant card at 720.
const COVERS_PITCH: f32 = 16.;

/// #1051 LOW 5: the meta line under the pills, each scope with the tools it covers (three named, then a count).
fn covers_line(covers: &[(Scope, Vec<&'static str>)]) -> String {
    let each = covers.iter().map(|(s, t)| {
        let more = if t.len() > 3 { format!(" and {} more", t.len() - 3) } else { String::new() };
        format!("{}: {}{more}", scope_word(*s), t[..t.len().min(3)].join(", "))
    });
    each.collect::<Vec<_>>().join(". ")
}

/// #1051 slice 4: the grant row on 614b: who (the account), what agents may do (one pill per scope: a click turns it
/// on or off through `set`, and a line naming the tools each covers), and Disconnect, which forgets the sign-in here
/// (`off`, true once it removed the tool) and then opens the provider's revoke page.
fn grant_card(who: Who, grants: &BTreeSet<Scope>, covers: &[(Scope, Vec<&'static str>)], never: (bool, NeverAsk), set: SetScope, off: OnDisconnect, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let revoke = who.revoke;
    let says = if revoke.is_some() { format!("Also revokes at {}", who.name) } else { "Disconnect forgets it here".into() };
    let b = Button::setting("tool-disconnect", "Disconnect", ButtonKind::Destructive).on_click(move |_, w, cx| {
        // H2: the provider's page only once the tool is gone here; a refusal or a row already gone opens nothing.
        if off(w, cx) {
            if let Some(url) = revoke {
                cx.open_url(url);
            }
        }
    });
    let b = if revoke.is_some() { b.icon("external") } else { b };
    let account = row("grant-account", who.line).flush().lead(brand(who.logo, 20., cx), 16., 48.).sub(says).right(div().debug_selector(|| "grant-disconnect".into()).child(b));
    let mut pills = div().flex().flex_wrap().gap(u(sp_3));
    for s in Scope::ALL {
        let (on, set) = (grants.contains(&s), set.clone());
        let b = Button::setting(ElementId::Name(format!("scope-{}", s.as_str()).into()), scope_word(s), if on { ButtonKind::Primary } else { ButtonKind::Secondary });
        let b = if on { b.icon("check") } else { b }.on_click(move |_, w, cx| set(s, !on, w, cx));
        pills = pills.child(div().debug_selector(move || format!("scope-{}", s.as_str())).child(b));
    }
    // Rule 6: sends ask every time unless this is on; it means nothing while Send is off, so it is drawn only then.
    let sends = grants.contains(&Scope::Send);
    let (on, flip) = never;
    let switch = Toggle::new("grant-never-ask", on).on_change(move |on, w, cx| flip(on, w, cx));
    let never_row = line("grant-never-ask-row", "Never ask for sends", div().debug_selector(|| "grant-never-ask".into()).child(switch), true).flush();
    let tools = (!covers.is_empty()).then(|| {
        let d = div().debug_selector(|| "grant-scope-tools".into()).px(u(super::ui::ROW_PAD)).pb(u(sp_4)).child(meta(covers_line(covers), cx).w_full().whitespace_normal().line_height(u(COVERS_PITCH)).debug_selector(|| "grant-scope-tools-text".into()));
        d.when(sends, |d| d.border_b(nova_kit::units::hair(0.5)).border_color(t.hairline))
    });
    // Allow and its scopes: the row's 16 inset each side, the pills on the right, wrapping under one another when the
    // card is too narrow for them on one line (Large text at the smallest window), so nothing runs past the card.
    let scopes = div()
        .debug_selector(|| "grant-scopes".into())
        .min_h(u(super::ui::ONE_LINE_H))
        .px(u(super::ui::ROW_PAD))
        .py(u(sp_3))
        .flex()
        .items_center()
        .gap(u(12.))
        .child(label("Allow", super::ui::ROW_LABEL, t.text1).debug_selector(|| "grant-scopes-title".into()))
        .child(pills.flex_1().min_w_0().justify_end().debug_selector(|| "grant-scopes-right".into()));
    open_section("Access", None, cx).debug_selector(|| "grant-card".into()).child(account).child(scopes).children(tools).when(sends, |d| d.child(never_row))
}

/// The grant row's "Never ask for sends" setter.
type NeverAsk = Rc<dyn Fn(bool, &mut Window, &mut App)>;
/// A scope pill's setter (scope, on).
type SetScope = Rc<dyn Fn(Scope, bool, &mut Window, &mut App)>;
/// Disconnect: true once the tool is gone here.
type OnDisconnect = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

/// H2: Disconnect by the connector's own id (`connector_remove`, never the catalogue's `tools_remove`): its row, its
/// secrets and saved Always allow rules go, then its Always allow is dropped from the hub too, also when the row was
/// already gone (fail closed). True once it removed the row.
fn disconnect(api: &nova_data::Api, id: &str) -> Result<bool, String> {
    let gone = api.connector_remove(id.to_string())?;
    api.remove_rule(format!("connector:{id}"))?;
    Ok(gone)
}

/// 614b on the person's data: the tool's name, Detach, the grant row and which pilots may use it.
fn real_customise(tool: ToolRow, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let id = tool.id.clone();
    let head = div()
        .h(u(72.))
        .px(u(16.))
        .rounded(u(nova_kit::units::radius::CARD))
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_card)
        .flex()
        .items_center()
        .child(tool_mark(&tool, 32., cx))
        .child(
            nova_kit::controls::card::title_detail(
                label(tool.name.clone(), Role::SECTION_HEAD, t.text1).truncate(),
                Some(meta(format!("{}. {}", purpose(&tool.id).1, if tool.attached() { "Connected" } else { "Not connected" }), cx).truncate()),
            )
            .ml(u(14.))
            .flex_1()
            .min_w(gpui::px(0.)),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .ml(u(sp_4))
                .gap(u(8.))
                .child(Button::secondary("tool-detach", "Detach").on_click(move |e, w, cx| {
                    let id = id.clone();
                    tool_write(move |api| real::attach(api, &id, false), w, cx);
                    go("tools")(e, w, cx);
                }))
                .child(Button::primary("tool-done", "Done").on_click(go("tools"))),
        );
    // Giving a tool lets a Pilot call it in its runs; its permission decides whether it asks first (the person
    // sees what giving it allows).
    let gives = format!("A Pilot switched on can use {} in its runs: {}. Its permission decides whether it asks you first.", tool.name, purpose(&tool.id).1.to_lowercase());
    let mut who = open_section("Who can use it", None, cx).child(div().px(u(14.)).py(u(10.)).border_b(nova_kit::units::hair(0.5)).border_color(t.hairline).child(meta(gives, cx)));
    let team = ui(cx).pilots();
    let n = team.len();
    for (i, c) in team.into_iter().enumerate() {
        let on = tool.pilots.iter().find(|(id, _)| id.as_str() == c.slug.as_ref()).map_or(tool.attached(), |(_, on)| *on);
        let (tool_id, pilot) = (tool.id.clone(), c.slug.to_string());
        let switch = Toggle::new(ElementId::Name(format!("who-sw-{}-{}", tool.id, c.slug).into()), on).on_change(move |on, w, cx| {
            let (tool_id, pilot) = (tool_id.clone(), pilot.clone());
            tool_write(move |api| real::let_pilot(api, &tool_id, &pilot, on), w, cx);
        });
        who = who.child(
            row(ElementId::Name(format!("who-{}", c.slug).into()), c.name.clone()).flush()
                .lead(face(&c.slug, 18., t.card, cx), 14., 44.)
                .role(Role::BODY)
                .right(switch)
                .last(i + 1 == n),
        );
    }
    let who_line = format!("Your {} account, connected {}", tool.name, crate::pages::home::backend::date(tool.since));
    let (sid, oid) = (tool.id.clone(), tool.id.clone());
    let set: SetScope = Rc::new(move |s, on, w, cx| {
        let id = sid.clone();
        tool_write(move |api| api.connector_set_scope(id, s, on).map(drop), w, cx);
    });
    let off: OnDisconnect = Rc::new(move |w, cx| {
        let gone = ui(cx).real.as_ref().map(|r| disconnect(&r.api, &oid));
        update(w, cx, |s| s.reload());
        match gone {
            Some(Ok(true)) => {
                super::navigate(nova_shell::Route::SettingsPage("tools".into()), w, cx);
                true
            }
            Some(Ok(false)) => {
                overlays::toast(Toast::error("That tool was already gone").detail("Nothing was removed here, so its provider page was not opened."), cx);
                false
            }
            Some(Err(e)) => {
                overlays::toast(Toast::error("Could not disconnect that tool").detail(e), cx);
                false
            }
            None => false,
        }
    });
    let nid = tool.id.clone();
    let never: NeverAsk = Rc::new(move |on, w, cx| {
        let id = nid.clone();
        tool_write(move |api| api.connector_set_never_ask_sends(id, on).map(drop), w, cx);
    });
    let revoke = tool.catalog.as_deref().and_then(revoke_page);
    let grant = grant_card(Who { line: who_line, name: &tool.name, logo: &tool.brand, revoke }, &tool.grants, &tool.covers, (tool.never_ask_sends, never), set, off, cx);
    column("Tools", None, cx).child(super::ui::lead(head)).child(gap(super::ui::CARD_GAP, grant)).child(gap(super::ui::CARD_GAP, who))
}

pub fn customise(which: &str, window: &mut Window, cx: &mut App) -> Div {
    if let Some(tools) = real_tools(cx) {
        match tools.into_iter().find(|x| x.id == which || x.catalog.as_deref() == Some(which)) {
            Some(tool) => return real_customise(tool, cx),
            None if CATALOG.iter().any(|k| k.id == which) => {
                // A catalogue connector that is not installed has no detail page of its own yet: its Connect row is
                // the Tools page, which is where the deep link lands.
                return page(window, cx);
            }
            None => {
                let back = Button::secondary("tool-gone", "Tools").on_click(go("tools"));
                return column("Tools", None, cx).child(div().h(u(420.)).child(nova_kit::controls::empty_state(nova_kit::icons::TOOLS_ICON, "That tool is gone", Some(back), cx)));
            }
        }
    }
    let t = cx.theme().clone();
    let tool = TOOLS.iter().find(|x| x.brand == which).unwrap_or(&TOOLS[0]);
    let (access, repos) = (ui(cx).repo_access, ui(cx).repos.clone());
    let head = div()
        .h(u(72.))
        .px(u(16.))
        .rounded(u(nova_kit::units::radius::CARD))
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_card)
        .flex()
        .items_center()
        .child(brand(tool.brand, 32., cx))
        .child(
            nova_kit::controls::card::title_detail(label(tool.name, Role::SECTION_HEAD, t.text1).truncate(), Some(meta(format!("Attached just now as {}", tool.account.unwrap_or("harbor")), cx).truncate()))
                .ml(u(14.))
                .flex_1()
                .min_w(gpui::px(0.)),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .ml(u(sp_4))
                .gap(u(8.))
                .child(Button::secondary("tool-detach", "Detach").on_click({
                    let i = TOOLS.iter().position(|x| x.brand == tool.brand).unwrap_or(0);
                    move |e, w, cx| {
                        update(w, cx, |s| s.attached[i] = false);
                        go("tools")(e, w, cx);
                    }
                }))
                .child(Button::primary("tool-done", "Done").on_click(go("tools"))),
        );
    let access_ctl = Segmented::view("repo-access", ["All repos", "Selected"], access).on_change(|i, w, cx| update(w, cx, |s| s.repo_access = i));
    let mut chips = div().px(u(14.)).py(u(8.)).flex().flex_wrap().gap(u(6.));
    if access == 1 {
        for (i, r) in repos.iter().enumerate() {
            chips = chips.child(
                div()
                    .h(u(30.))
                    .pl(u(10.))
                    .pr(u(6.))
                    .flex()
                    .items_center()
                    .gap(u(6.))
                    .rounded(u(nova_kit::units::radius::CHIP))
                    .border(u(1.))
                    .border_color(t.border_strong)
                    .child(label(r.clone(), Role::BODY, t.text1))
                    .child(
                        div()
                            .id(ElementId::Name(format!("repo-remove-{i}").into()))
                            .size(u(16.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(u(nova_kit::units::radius::BUTTON))
                            .cursor_pointer()
                            .hover(|d| d.bg(t.hover))
                            .on_click(move |_, w, cx| update(w, cx, |s| {
                                if i < s.repos.len() {
                                    s.repos.remove(i);
                                }
                            }))
                            .child(icon("x", 12., t.text2)),
                    ),
            );
        }
        chips = chips.child(
            Button::setting("add-repo", "Add repo", nova_kit::controls::ButtonKind::Secondary).icon("plus").on_click(|_, w, cx| {
                update(w, cx, |s| {
                    if let Some(next) = REPOS.iter().find(|r| !s.repos.iter().any(|x| x.as_ref() == **r)) {
                        s.repos.push((*next).into());
                    }
                })
            }),
        );
    }
    let grants = cx.default_global::<SampleGrants>().0.get(tool.brand).cloned().unwrap_or_else(read_only);
    let key = tool.brand;
    let set: SetScope = Rc::new(move |s, on, _, cx| {
        let g = cx.default_global::<SampleGrants>().0.entry(key.to_string()).or_insert_with(read_only);
        if on { g.insert(s) } else { g.remove(&s) };
        cx.refresh_windows();
    });
    let never_on = cx.default_global::<SampleNeverAsk>().0.contains(key);
    let never: NeverAsk = Rc::new(move |on, _, cx| {
        let s = &mut cx.default_global::<SampleNeverAsk>().0;
        if on { s.insert(key.to_string()) } else { s.remove(key) };
        cx.refresh_windows();
    });
    let i = TOOLS.iter().position(|x| x.brand == tool.brand).unwrap_or(0);
    let off: OnDisconnect = Rc::new(move |w, cx| {
        update(w, cx, |s| s.attached[i] = false);
        super::navigate(nova_shell::Route::SettingsPage("tools".into()), w, cx);
        true
    });
    let who = Who { line: format!("{} on {}", tool.account.unwrap_or("harbor"), tool.name), name: tool.name, logo: tool.brand, revoke: revoke_page(tool.brand) };
    let grant = grant_card(who, &grants, &sample_covers(tool.brand), (never_on, never), set, off, cx);
    let repos_card = open_section("Repos", None, cx).child(line("repo-access-row", "Access", access_ctl, access != 1).flush()).when(access == 1, |d| d.child(chips));
    let mut who = open_section("Who can use it", None, cx);
    let team = ui(cx).pilots();
    let n = team.len();
    for (i, c) in team.into_iter().enumerate() {
        who = who.child(
            row(ElementId::Name(format!("who-{}", c.slug).into()), c.name.clone()).flush()
                .lead(face(&c.slug, 18., t.card, cx), 14., 44.)
                .role(Role::BODY)
                .right(app_switch(format!("gh.{}", c.slug), cx))
                .last(i + 1 == n),
        );
    }
    column("Tools", None, cx).child(super::ui::lead(head)).child(gap(super::ui::CARD_GAP, grant)).child(gap(super::ui::CARD_GAP, repos_card)).child(gap(super::ui::CARD_GAP, who))
}

/// Tools' two tabs (Settings condensation, slice 3): the tools and MCP servers Pilots use, and the plugins that bundle
/// them. Each tab is its route (`tools`, `plugins`), so both keep their links.
pub fn tools_tabs(on_plugins: bool) -> Div {
    let tabs = Segmented::view("tools-tabs", TOOLS_TABS, usize::from(on_plugins)).on_change(|i, w, cx| {
        let to = if i == 1 { "plugins" } else { "tools" };
        super::navigate(nova_shell::Route::SettingsPage(to.into()), w, cx);
    });
    div().debug_selector(|| "tools-tabs".into()).flex().child(tabs)
}

/// The tabs' words.
pub const TOOLS_TABS: [&str; 2] = ["Tools & MCP", "Plugins"];

/// The Tools page's head: its title with its tabs on the title's row (so the page keeps its height), Tools & MCP picked.
fn tools_head(cx: &App) -> Div {
    column("Tools", Some(tools_tabs(false).into_any_element()), cx)
}

/// Plugins in the Customize sheet: the list alone, under its own name.
pub fn plugins(window: &mut Window, cx: &mut App) -> Div {
    plugins_with(false, window, cx)
}

/// Plugins as Tools' second tab (the `plugins` route).
pub fn plugins_page(window: &mut Window, cx: &mut App) -> Div {
    plugins_with(true, window, cx)
}

fn plugins_with(tabbed: bool, window: &mut Window, cx: &mut App) -> Div {
    super::plugins::open_staged(window, cx);
    let head = |cx: &App| if tabbed { column("Tools", Some(tools_tabs(true).into_any_element()), cx) } else { column("Plugins", None, cx) };
    // The sample's tiles are not offered on the person's data (the shipped catalog lists under Add a plugin). Installed ones show
    // with what each tool may do.
    if let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) {
        let found = nova_data::data_dir(cx)
            .zip(api.store.lock().unwrap().connectors().ok())
            .map(|(dir, all)| super::plugins::installed(&all, &dir))
            .unwrap_or_default();
        if !found.is_empty() {
            let mut page = head(cx);
            for p in &found {
                page = page.child(gap(super::ui::CARD_GAP, super::plugins::card(p, cx)));
            }
            return page.child(gap(super::ui::CARD_GAP, super::plugins::add_section(cx)));
        }
        // With none installed, the page is the way to add one (minimal friction).
        return head(cx).child(super::ui::lead(super::plugins::add_section(cx)));
    }
    let added = ui(cx).plugins.clone();
    let mut grid = open_section("Plugins", None, cx);
    let n = data::PLUGINS.len();
    for (i, (b, name, line_, _)) in data::PLUGINS.iter().enumerate() {
        let on = added.get(i).copied().unwrap_or(false);
        let mut r = list_row(ElementId::Name(format!("plugin-{i}").into()), *name, brand(b, ROW_ICON, cx)).detail_at(super::ui::DETAIL_X, *line_).last(i + 1 == n);
        r = match on {
            true => r.right(state_mark(nova_kit::controls::StatusMark::ok(format!("plugin-{i}"), "Added"), cx)),
            false => r.right(Button::setting(ElementId::Name(format!("plugin-add-{i}").into()), "Add", ButtonKind::Secondary).on_click(move |_, w, cx| update(w, cx, |s| s.plugins[i] = true))),
        };
        grid = grid.child(r);
    }
    head(cx)
        .child(super::ui::lead(grid))
        .child(gap(super::ui::CARD_GAP, super::plugins::card(&super::plugins::sample(), cx)))
        .child(gap(super::ui::CARD_GAP, super::plugins::add_section(cx)))
}

#[cfg(test)]
mod tests {
    /// What a connector runs and how it signs in: "api.githubcopilot.com/mcp | Token" (the app's " | " separator;
    /// rule 6 bans the middle dot).
    fn connector_line(k: &nova_data::seq_shell::connectors::Known) -> String {
        use nova_data::seq_shell::connectors::Auth;
        let server = if k.url.is_empty() { k.args.last().copied().unwrap_or(k.command).to_string() } else { k.url.trim_start_matches("https://").trim_end_matches('/').to_string() };
        let auth = match k.auth {
            // GitHub signs in with Nova's GitHub App (Settings > Profile); a token is the Advanced route only.
            Auth::Token if k.id == nova_data::seq_shell::connectors::GITHUB => "Sign in",
            Auth::Token => "Token",
            Auth::OAuth => "Sign in",
        };
        format!("{server} | {auth}")
    }

    /// Contract change (consistency first, Devices' pills included; the coordinator's call for Tools: every row action
    /// the same small outlined pill as Remove and Add MCP server). Before, every Connect was plain, so a column of
    /// offers was not a wall of
    /// pills. Read off this file, so a new Connect cannot slip in as plain text.
    #[test]
    fn every_connect_on_the_tools_page_is_the_pill_remove_is() {
        fn kinds(src: &str, word: &str) -> Vec<String> {
            let said = format!("\"{word}\", ");
            src.lines().filter(|l| l.contains(said.as_str()) && l.contains("ButtonKind::")).map(|l| l.split("ButtonKind::").nth(1).unwrap_or("").chars().take_while(|c| c.is_alphanumeric()).collect()).collect()
        }
        let planted = "Button::setting(id, \"Connect\", ButtonKind::Text)";
        assert_eq!(kinds(planted, "Connect"), vec!["Text".to_string()], "control: the scan reads plain text");
        let src = include_str!("tools.rs");
        let page = &src[..src.find("#[cfg(test)]").unwrap_or(src.len())];
        let found = kinds(page, "Connect");
        assert!(found.len() >= 3, "every Connect is read: {found:?}");
        let remove = kinds(page, "Remove");
        assert!(!remove.is_empty() && remove.iter().all(|k| k == "Secondary"), "Remove is the outlined pill: {remove:?}");
        assert!(found.iter().all(|k| k == "Secondary"), "a Connect drawn as plain text: {found:?}");
        // Coordinator, after4: "Give every connected row the same "Manage" pill".
        let manage = kinds(page, "Manage");
        assert!(!manage.is_empty() && manage.iter().all(|k| k == "Secondary"), "Manage is the outlined pill: {manage:?}");
    }

    /// The same: drawn, Connect stands as tall as Manage and Add MCP server.
    /// Contract change (coordinator, after4: "A connected row should have one action. Give every connected row the same
    /// "Manage" pill"): GitHub, connected, measured its Remove; it draws Manage now.
    #[gpui::test]
    fn connect_manage_and_add_stand_the_same_height(cx: &mut gpui::TestAppContext) {
        let cx = tools_window(cx);
        let h = |cx: &mut gpui::VisualTestContext, s: &'static str| f32::from(cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn")).size.height);
        let (connect, manage, add) = (h(cx, "connector-connect-drive"), h(cx, "connector-manage-github"), h(cx, "add-mcp"));
        assert!(connect == manage && manage == add, "one height: Connect {connect}, Manage {manage}, Add MCP server {add}");
    }

    use super::purpose;

    /// Tools, Memory and Fetch drew one stand-in icon with no word on what they allow.
    #[test]
    fn common_servers_draw_their_own_icon_and_say_what_they_allow() {
        let [tools, memory, fetch] = ["tools", "memory", "fetch"].map(purpose);
        let icons = [tools.0, memory.0, fetch.0];
        assert!(icons.iter().all(|i| i.is_some_and(|i| nova_kit::icons::path(i).is_some())), "{icons:?}");
        assert!(icons[0] != icons[1] && icons[1] != icons[2] && icons[0] != icons[2], "{icons:?}");
        assert!(memory.1 != fetch.1 && !memory.1.is_empty() && !fetch.1.is_empty());
        assert_eq!(purpose("server-memory"), memory);
        assert_eq!(purpose("someone-else").0, None, "an unknown server draws a plug");
    }

    /// T46: Tools offers a Connectors catalogue; GitHub and Gmail are in it, every entry draws its brand's own logo
    /// (RULES 16) and names its MCP server and sign-in, and a connected one reads Connected.
    #[gpui::test]
    fn tools_list_the_connector_catalogue_with_real_logos(cx: &mut gpui::TestAppContext) {
        use nova_shell::Route;
        use nova_data::seq_shell::connectors::CATALOG;
        for k in CATALOG {
            assert!(nova_kit::logos::key(k.logo).is_some(), "{}: a real logo", k.id);
            assert!(connector_line(k).contains(" | "), "{}", k.id);
        }
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("tools-connectors").is_some(), "the Connectors section");
        for id in ["github", "gmail"] {
            let sel: &'static str = Box::leak(format!("connector-{id}").into_boxed_str());
            assert!(cx.debug_bounds(sel).is_some(), "{sel} drawn");
        }
        // Contract change: GitHub's state was a bare dot beside its action. Every list's state is a glyph and its
        // word now, so it reads Connected beside its check.
        let state = cx.debug_bounds("connector-github-state").expect("GitHub's state");
        assert!(f32::from(state.size.width) > 40.0, "GitHub's state is its glyph and the word Connected: {state:?}");
        assert!(cx.debug_bounds("status-connector-github-mark").is_some() && cx.debug_bounds("status-connector-github-label").is_some(), "the check and the word");
        assert!(cx.debug_bounds("connector-gmail-state").map_or(0.0, |b| f32::from(b.size.width)) < 1.0, "Gmail is offered");
    }

    /// #720: an HTTP connector signing in reads Waiting for sign-in, and its Connect line (the browser out at the
    /// sign-in host) is drawn under its row, across the row's width; a row with no sign-in draws none.
    /// Contract change (R2, decided: Slack comes through the person's agent, and Nova's own Slack sign-in waits): this #720
    /// sign-in test drew Slack, which no longer signs in on its own; Linear signs in the same way (its server's own
    /// sign-in, over HTTP), so it is the example now.
    #[gpui::test]
    fn an_http_connector_signing_in_draws_its_connect_line_under_its_row(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::providers::Connect;
        use nova_shell::Route;
        let line = Connect::Browser { url: "https://linear.app/oauth/authorize".into(), host: Some("linear.app".into()) };
        super::stage_sign_in("linear", Some(line));
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let state = cx.debug_bounds("connector-linear-state").expect("Linear's state");
        assert!(f32::from(state.size.width) > 40.0, "Linear reads Waiting for sign-in");
        let row = cx.debug_bounds("connector-linear").expect("Linear's row");
        let l = cx.debug_bounds("connector-linear-line").expect("the Connect line");
        assert!(l.origin.y >= state.origin.y + state.size.height, "under the row");
        let right = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.origin.x + b.size.width);
        assert!((right(l) - right(row)).abs() <= 1.0, "across the row: {} vs {}", right(l), right(row));
        assert!(cx.debug_bounds("connector-github-line").is_none(), "no sign-in, no line");
    }

    /// Linear waiting for its sign-in keeps the paste-a-token route under its row (the field, Get a token,
    /// Save token) beside its Sign in, and its tile above reads the row's state, not "Not connected".
    /// Contract change (sign in, never go searching for codes): the paste route stays, folded under Advanced; Sign in
    /// is the row's way in.
    /// Contract change (R2, decided: Slack comes through the person's agent, and Nova's own Slack sign-in waits): this #720
    /// sign-in test drew Slack, which no longer signs in on its own; Linear signs in the same way (its server's own
    /// sign-in, over HTTP), so it is the example now.
    #[gpui::test]
    fn a_waiting_http_connector_keeps_its_paste_route_and_one_state(cx: &mut gpui::TestAppContext) {
        use nova_shell::Route;
        super::stage_sign_in("linear", None);
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let row = cx.debug_bounds("connector-linear").expect("Linear's row");
        assert!(cx.debug_bounds("connector-linear-token").is_none(), "no token field until Advanced is opened");
        let adv = cx.debug_bounds("connector-linear-advanced").expect("Advanced under the row");
        cx.simulate_click(adv.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let paste = cx.debug_bounds("connector-linear-token").expect("the paste-a-token route");
        assert!(paste.origin.y > row.origin.y, "under the row");
        assert!(cx.debug_bounds("connector-linear-sign-in").is_some(), "Sign in beside it");
        assert!(cx.debug_bounds("tile-linear").is_none(), "#771: Linear is drawn once, by its row, with its one state");
        assert!(cx.debug_bounds("connector-github-token").is_none(), "a connected row has no paste field");
    }

    /// A sign-in the server refused leaves the paste-a-token route under the row's line.
    /// Contract change (R2, decided: Slack comes through the person's agent, and Nova's own Slack sign-in waits): this #720
    /// sign-in test drew Slack, which no longer signs in on its own; Linear signs in the same way (its server's own
    /// sign-in, over HTTP), so it is the example now.
    #[gpui::test]
    fn a_refused_sign_in_leaves_the_paste_route(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::providers::Connect;
        use nova_shell::Route;
        super::stage_sign_in("linear", Some(Connect::Failed { reason: super::REFUSED_SAMPLE.into() }));
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let line = cx.debug_bounds("connector-linear-line").expect("the refusal");
        // Contract change (one-click setups): the paste route is under
        // Advanced, which sits under the refusal.
        let adv = cx.debug_bounds("connector-linear-advanced").expect("Advanced under the refusal");
        assert!(adv.origin.y >= line.origin.y + line.size.height, "under the refusal");
        cx.simulate_click(adv.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let paste = cx.debug_bounds("connector-linear-token").expect("the paste-a-token route");
        assert!(paste.origin.y >= line.origin.y + line.size.height, "under the refusal");
        assert!(cx.debug_bounds("connector-linear-sign-in").is_some(), "Sign in again");
    }

    /// Contract change (the person's agents drive every connection; it replaces #1051's Google client form). Gmail,
    /// Drive and Calendar come through the person's agent: a connected one says which; the others offer Connect. No
    /// client id or secret field anywhere, Advanced included.
    /// Contract change (coordinator, after4: "Drop the green dot where "via" is shown, because the via icons already
    /// say it's connected; keep the dot only on rows with no via, like GitHub"): Gmail said "via" beside its dot.
    #[gpui::test]
    fn google_services_say_which_agent_they_come_through(cx: &mut gpui::TestAppContext) {
        super::stage_agents(vec![("gmail", "claude")], vec!["claude"]);
        let cx = tools_window(cx);
        assert!(cx.debug_bounds("connector-gmail-via").is_some(), "Gmail says it comes via Claude");
        assert!(cx.debug_bounds("status-connector-gmail-mark").is_none(), "with no dot: the via marks say it");
        assert!(cx.debug_bounds("status-connector-github-mark").is_some(), "GitHub, with no via, keeps its dot");
        assert!(cx.debug_bounds("connector-connect-gmail").is_none(), "and no Connect");
        assert!(cx.debug_bounds("connector-connect-drive").is_some(), "Drive, not connected yet, offers Connect");
        assert!(cx.debug_bounds("connector-calendar").is_some(), "Calendar has its row");
        for id in ["gmail", "drive", "calendar"] {
            for part in ["client", "advanced", "not-yet", "token", "sign-in"] {
                let sel: &'static str = Box::leak(format!("connector-{id}-{part}").into_boxed_str());
                assert!(cx.debug_bounds(sel).is_none(), "{sel}: nothing to fill in");
            }
        }
        let src = include_str!("tools.rs");
        let banned = |s: &str| ["\"Client id\"", "\"Client secret\"", "\"Get a client\""].iter().any(|w| s.contains(w));
        assert!(banned("TextField::new(\"Client id\", Role::BODY, cx)"), "control: the scan finds a client field");
        assert!(!banned(src.split("#[cfg(test)]").next().unwrap_or(src)), "no client id or secret field in Tools");
    }

    /// "via" plus the provider's icon replaces "via Claude", at
    /// row-icon size, with the name as a tooltip; connected via Claude and via Codex shows both icons; the
    /// row shows the icons, and Connect's picker adds another agent. Gmail through Claude and Codex draws both marks
    /// in that order at the row's icon size, each naming its agent on hover only.
    /// Contract change (coordinator, after4: "Give every connected row the same "Manage" pill, opening a small menu with
    /// "Add through another agent" (the fallback) and "Remove""): another agent is added through Manage, not a
    /// Connect beside the marks.
    #[gpui::test]
    fn a_service_shows_the_mark_of_each_agent_it_comes_through(cx: &mut gpui::TestAppContext) {
        super::stage_agents(vec![("gmail", "claude"), ("gmail", "codex")], vec!["claude", "codex", "antigravity"]);
        let cx = tools_window(cx);
        let claude = cx.debug_bounds("connector-gmail-via-claude").expect("Claude's mark");
        let codex = cx.debug_bounds("connector-gmail-via-codex").expect("Codex's mark");
        assert!(cx.debug_bounds("connector-gmail-via-antigravity").is_none(), "Antigravity does not bring it");
        assert!(claude.right() <= codex.left(), "in the order they come: {claude:?} {codex:?}");
        for b in [claude, codex] {
            assert_eq!((f32::from(b.size.width), f32::from(b.size.height)), (super::ROW_ICON, super::ROW_ICON), "row-icon size");
        }
        assert!(cx.debug_bounds("tooltip-Codex").is_none(), "the name is not written out");
        cx.simulate_mouse_move(codex.center(), None, gpui::Modifiers::none());
        cx.executor().advance_clock(std::time::Duration::from_millis(600));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("tooltip-Codex").is_some(), "hovered, the mark names its agent");
        click(cx, "connector-manage-gmail");
        click(cx, "connector-gmail-manage-add");
        assert_eq!(cx.opened_url().as_deref(), Some("https://antigravity.google/docs/mcp"), "the one agent left opens at once");
    }

    /// The same ask: "Connect's picker adds another agent". On a service Claude already brings, Manage's Add through
    /// another agent offers the other agents on this computer, not Claude again.
    /// Contract change (coordinator, after4: "Give every connected row the same "Manage" pill, opening a small menu with
    /// "Add through another agent" (the fallback) and "Remove""): the picker opens from Manage, no longer a Connect.
    #[gpui::test]
    fn adding_an_agent_to_a_connected_service_offers_the_others(cx: &mut gpui::TestAppContext) {
        super::stage_agents(vec![("drive", "claude")], vec!["claude", "codex", "antigravity"]);
        let cx = tools_window(cx);
        click(cx, "connector-manage-drive");
        click(cx, "connector-drive-manage-add");
        assert!(cx.debug_bounds("connector-drive-agents-claude").is_none(), "Claude already brings it");
        assert!(cx.debug_bounds("connector-drive-agents-codex").is_some(), "Codex is offered");
        assert!(cx.debug_bounds("connector-drive-agents-antigravity").is_some(), "Antigravity is offered");
    }

    /// Coordinator, after4: "A connected row should have one action. Give every connected row the same "Manage" pill...
    /// Unconnected rows keep Connect." GitHub (Nova's own server) and Gmail and Calendar (through agents) each draw
    /// Manage and nothing else to press; Drive, not connected, keeps Connect. The connected rows are read off the page's
    /// own state.
    #[gpui::test]
    fn every_connected_row_has_one_manage_pill(cx: &mut gpui::TestAppContext) {
        super::stage_agents(vec![("gmail", "claude"), ("gmail", "codex"), ("calendar", "claude")], vec!["claude", "codex", "antigravity"]);
        let cx = tools_window(cx);
        let mut connected: Vec<&'static str> = cx.update(|_, cx| {
            let own: Vec<&'static str> = super::catalogue(cx).into_iter().filter(|r| r.state == super::ToolState::Connected).map(|r| r.known.id).collect();
            let through: Vec<&'static str> = super::through_agents::SERVICES.iter().map(|s| s.0).filter(|id| !super::agents_with(id, cx).is_empty()).collect();
            own.into_iter().chain(through).collect()
        });
        connected.sort();
        connected.dedup();
        assert!(connected.contains(&"github") && connected.contains(&"gmail"), "Nova's own server and a service through agents: {connected:?}");
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        for id in &connected {
            assert!(cx.debug_bounds(leak(format!("connector-manage-{id}"))).is_some(), "{id}: Manage");
            for other in [format!("connector-connect-{id}"), format!("connector-remove-{id}"), format!("connector-{id}-sign-in")] {
                assert!(cx.debug_bounds(leak(other.clone())).is_none(), "{id}: one action, not {other}");
            }
        }
        assert!(cx.debug_bounds("connector-connect-drive").is_some(), "Drive, not connected, keeps Connect");
        assert!(cx.debug_bounds("connector-manage-drive").is_none(), "and has no Manage");
    }

    /// The same: Manage holds Add through another agent and Remove. Every agent on this computer already bringing Gmail,
    /// there is no one to add. GitHub, Nova's own server that every agent gets, has Remove alone, and Remove takes it off.
    #[gpui::test]
    fn manage_holds_add_and_remove(cx: &mut gpui::TestAppContext) {
        super::stage_agents(vec![("gmail", "claude"), ("calendar", "claude")], vec!["claude", "codex"]);
        let cx = tools_window(cx);
        click(cx, "connector-manage-calendar");
        assert!(cx.debug_bounds("connector-calendar-manage-add").is_some(), "Add through another agent");
        assert!(cx.debug_bounds("connector-calendar-manage-remove").is_some(), "Remove");
        cx.update(nova_kit::overlays::close);
        cx.run_until_parked();
        super::stage_agents(vec![("gmail", "claude"), ("gmail", "codex")], vec!["claude", "codex"]);
        cx.update(|_, cx| super::read_agents(cx));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        click(cx, "connector-manage-gmail");
        assert!(cx.debug_bounds("connector-gmail-manage-add").is_none(), "both agents here bring Gmail: none to add");
        assert!(cx.debug_bounds("connector-gmail-manage-remove").is_some(), "Remove");
        cx.update(nova_kit::overlays::close);
        cx.run_until_parked();
        click(cx, "connector-manage-github");
        assert!(cx.debug_bounds("connector-github-manage-add").is_none(), "GitHub goes to every agent: nothing to add");
        click(cx, "connector-github-manage-remove");
        assert!(cx.debug_bounds("connector-connect-github").is_some(), "removed, GitHub offers Connect again");
        assert!(cx.debug_bounds("connector-manage-github").is_none(), "and has no Manage");
    }

    /// The same: Remove on a service that comes through agents takes it out of one agent; through two, a picker of
    /// them, each with its own mark, and the one picked goes while the other stays.
    /// Contract change (on Manage, removing just Claude or Codex removes it there and nowhere else): Remove opened the
    /// agent's connectors page for the person to remove it there; now that agent's own CLI takes its entry out (`tools_through_remove`), and only a claude.ai connector still opens its page.
    #[gpui::test]
    fn remove_takes_a_service_out_of_that_agent_alone(cx: &mut gpui::TestAppContext) {
        super::stage_agents(vec![("gmail", "claude"), ("gmail", "codex"), ("calendar", "claude")], vec!["claude", "codex"]);
        let cx = tools_window(cx);
        click(cx, "connector-manage-calendar");
        click(cx, "connector-calendar-manage-remove");
        assert!(!cx.update(|_, cx| nova_kit::overlays::is_open("connector-calendar-remove-from", cx)), "no picker for one agent");
        assert!(cx.debug_bounds("connector-calendar-via").is_none(), "Calendar no longer comes through Claude");
        assert!(cx.debug_bounds("connector-connect-calendar").is_some(), "so it offers Connect");
        click(cx, "connector-manage-gmail");
        click(cx, "connector-gmail-manage-remove");
        assert!(cx.debug_bounds("connector-gmail-remove-from-claude").is_some(), "Claude, which brings it");
        click(cx, "connector-gmail-remove-from-codex");
        assert!(cx.debug_bounds("connector-gmail-via-codex").is_none(), "Codex no longer brings Gmail");
        assert!(cx.debug_bounds("connector-gmail-via-claude").is_some(), "Claude still does");
        assert!(cx.debug_bounds("connector-manage-gmail").is_some(), "Gmail is still connected");
        assert_eq!(cx.opened_url(), None, "nothing was sent to a page");
    }

    /// Coordinator, after4 shots: the picker's Codex row led with the OpenAI knot while the row's "via" drew Codex's own
    /// mark. Every agent a picker can offer leads with the file its row draws (`brand`, through `logos`).
    #[test]
    fn an_agents_menu_row_leads_with_the_mark_its_row_draws() {
        let file = |name: &str| nova_kit::icons::path(name).map(String::from);
        let row = |agent: &str| nova_kit::logos::key(agent).map(nova_kit::logos::file);
        // Control: Codex's models carry another file, so the check tells the two apart.
        let knot = nova_kit::catalog::Provider::parse("codex").and_then(|p| file(p.icon()));
        assert!(knot.is_some() && knot != row("codex"), "control: {knot:?}");
        for (agent, ..) in super::through_agents::AGENTS {
            assert_eq!(super::agent_mark(agent).and_then(file), row(agent), "{agent}: the menu's mark is the row's");
        }
    }

    fn click(cx: &mut gpui::VisualTestContext, s: &'static str) {
        let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"));
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }

    /// One click connects. With one agent on this computer, Connect opens its connectors page
    /// in the browser; when the person comes back to the window, the rows ask the agents again.
    #[gpui::test]
    fn connect_opens_the_one_agents_page_and_reads_again_on_return(cx: &mut gpui::TestAppContext) {
        super::stage_agents(vec![], vec!["claude"]);
        let cx = tools_window(cx);
        let b = cx.debug_bounds("connector-connect-gmail").expect("Gmail's Connect");
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.opened_url().as_deref(), Some("https://claude.ai/settings/connectors"), "Claude's connectors page");
        assert!(!cx.update(|_, cx| nova_kit::overlays::is_open("connector-gmail-agents", cx)), "no picker for one agent");
        let asked = super::AGENT_READS.with(|c| c.get());
        cx.deactivate_window();
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        cx.update(|w, _| w.activate_window());
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        assert!(super::AGENT_READS.with(|c| c.get()) > asked, "back in the window, the rows read again");
    }

    /// A pick of agent (Claude, Codex or Antigravity). With several agents
    /// on this computer, Connect opens a picker of those only; a pick opens that agent's page.
    #[gpui::test]
    fn connect_picks_among_the_agents_on_this_computer(cx: &mut gpui::TestAppContext) {
        super::stage_agents(vec![], vec!["claude", "antigravity"]);
        let cx = tools_window(cx);
        let b = cx.debug_bounds("connector-connect-drive").expect("Drive's Connect");
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("connector-drive-agents-claude").is_some(), "Claude is offered");
        assert!(cx.debug_bounds("connector-drive-agents-codex").is_none(), "Codex is not on this computer");
        let ag = cx.debug_bounds("connector-drive-agents-antigravity").expect("Antigravity is offered");
        cx.simulate_click(ag.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.opened_url().as_deref(), Some("https://antigravity.google/docs/mcp"), "Antigravity's page");
    }

    /// Sign in, never a pasted token, in one click. Connect on
    /// a service whose server signs in (Linear, Slack) starts that sign-in at once: the browser line, no token field. A
    /// service with no sign-in of its own (Notion) says so plainly over its token field.
    #[gpui::test]
    fn connect_signs_in_with_one_click_where_the_server_can(cx: &mut gpui::TestAppContext) {
        let cx = tools_window(cx);
        let click = |cx: &mut gpui::VisualTestContext, s: &'static str| {
            let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"));
            cx.simulate_click(b.center(), gpui::Modifiers::none());
            cx.run_until_parked();
        };
        click(cx, "connector-connect-linear");
        assert!(cx.debug_bounds("connector-linear-line").is_some(), "one click: the sign-in is under way");
        assert!(cx.debug_bounds("connector-linear-token").is_none(), "no token to find and paste");
        click(cx, "connector-connect-notion");
        assert!(cx.debug_bounds("connector-notion-token").is_some(), "Notion takes a token");
        assert!(cx.debug_bounds("connector-notion-not-yet").is_some(), "and says plainly there is no one-click sign-in yet");
    }

    /// A connected GitHub never asks for a token. GitHub signs in with Nova's GitHub
    /// App: Connect on a GitHub row that is not connected opens that sign-in (Settings > Profile), never a token field,
    /// and the row says it signs in.
    #[gpui::test]
    fn connect_on_github_opens_the_github_sign_in_not_a_token_field(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        cx.update(|_, cx| super::set_sample("github", nova_data::seq_shell::connectors::ToolState::Available, cx));
        cx.run_until_parked();
        let k = nova_data::seq_shell::connectors::CATALOG.iter().find(|k| k.id == "github").unwrap();
        assert!(connector_line(k).ends_with("| Sign in"), "{}", connector_line(k));
        let connect = cx.debug_bounds("connector-connect-github").expect("GitHub offers Connect");
        cx.simulate_click(connect.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("connector-github-token").is_none(), "no token field");
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), nova_shell::Route::SettingsPage("account".into()), "Profile, where Nova signs in to GitHub");
    }

    /// Connect on a signed-out GitHub lands on Profile with GitHub's Sign in drawn, and the Settings list
    /// marks Profile, not Tools.
    #[gpui::test]
    fn connect_lands_on_profile_with_sign_in_and_profile_marked(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        cx.update(|_, cx| super::set_sample("github", nova_data::seq_shell::connectors::ToolState::Available, cx));
        cx.update(|_, cx| super::super::github::set_sample_signed_in(false, cx));
        cx.run_until_parked();
        let tools_mark = cx.debug_bounds("settings-nav-selected").expect("Tools marked");
        let connect = cx.debug_bounds("connector-connect-github").expect("Connect");
        cx.simulate_click(connect.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("profile-github-sign-in").is_some(), "GitHub's Sign in is drawn");
        let mark = cx.debug_bounds("settings-nav-selected").expect("a page marked");
        assert!(mark.top() < tools_mark.top(), "Profile (above Tools) is marked: {mark:?} vs {tools_mark:?}");
        nova_kit::motion::run_out();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let glide = cx.debug_bounds("settings-nav-glide").expect("the marked fill");
        assert!((glide.top() - mark.top()).abs() < gpui::px(1.), "the fill sits on Profile: {glide:?} vs {mark:?}");
    }

    /// The fake MCP server (tests/fixtures/fake-mcp) over HTTP at `port` with 2 tools, stopped when dropped.
    struct FakeServer(std::process::Child);

    impl FakeServer {
        fn start(port: u16) -> FakeServer {
            use std::io::BufRead;
            let server = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/fake-mcp/server.mjs");
            let mut cmd = std::process::Command::new("node");
            cmd.args([server, "--http", "--tools", "2", "--port", &port.to_string()]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped());
            nova_data::sequence_core::process::hide_console(&mut cmd);
            let mut child = cmd.spawn().expect("node starts the fake server");
            let mut line = String::new();
            std::io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
            assert_eq!(line.trim(), format!("PORT {port}"), "the server listens where it was asked");
            FakeServer(child)
        }
    }

    impl Drop for FakeServer {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Coordinator, after #85: a server that stopped answering read "Not working: the server did not answer: error
    /// sending request for url (<connector url>)" and offered Connect. It reads its reason in plain words and offers
    /// Try again, which asks the server now, inside the ten minutes a last answer otherwise stands for. Its page (the
    /// row's chevron) keeps Disconnect.
    #[gpui::test]
    fn a_server_that_stopped_answering_offers_try_again_and_try_again_asks_it_now(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::connectors::{Draft, Kind};
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("tools-try-again");
        let api = booted.api.clone();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let draft = Draft { name: "Docs".into(), kind: Kind::Http, command: String::new(), args: vec![], url: format!("http://127.0.0.1:{port}/mcp") };
        let c = nova_data::seq_shell::rt::block_on(api.connector_add(draft, None)).unwrap();
        assert!(c.last_error.is_some() && c.checked_at.is_some(), "its first count found nothing there: {c:?}");
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1000.)));
        cx.run_until_parked();
        let at = |cx: &mut gpui::VisualTestContext| (nova.read_with(cx, |n, _| n.route.clone()), cx.update(|_, cx| super::super::sheet::shown(cx)));
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let (tile, retry, connect) = (leak(format!("tile-{}", c.id)), leak(format!("tile-{}-retry", c.id)), leak(format!("tile-{}-connect", c.id)));
        let details = |cx: &mut gpui::VisualTestContext| {
            super::super::ui::DRAWN_DETAILS.with(|d| d.borrow_mut().clear());
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            });
            super::super::ui::DRAWN_DETAILS.with(|d| d.borrow().iter().map(|(_, s, _)| s.clone()).collect::<Vec<_>>())
        };
        assert!(cx.debug_bounds(tile).is_some(), "the server's row");
        let said = details(cx);
        let plain = format!("Not working: nothing answered at 127.0.0.1:{port}");
        assert!(said.contains(&plain), "{plain:?} in {said:?}");
        assert!(cx.debug_bounds(retry).is_some(), "Try again");
        assert!(cx.debug_bounds(connect).is_none(), "no Connect on a server that does not answer");
        // The server comes up; its last answer is fresh, so only Try again asks it now.
        let _server = FakeServer::start(port);
        let before = at(cx);
        let b = cx.debug_bounds(retry).unwrap();
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while cx.debug_bounds(retry).is_some() {
            assert!(std::time::Instant::now() < end, "Try again never brought the row back");
            cx.run_until_parked();
            cx.update(|w, _| w.refresh());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let now = api.store.lock().unwrap().connector(&c.id).unwrap().unwrap();
        assert_eq!((now.last_error.as_deref(), now.tool_count), (None, Some(2)), "asked again, it listed its tools");
        assert!(cx.debug_bounds(connect).is_some(), "control: a working server not on yet offers Connect");
        assert!(!details(cx).iter().any(|s| s.starts_with("Not working")), "no Not working line");
        assert_eq!(at(cx), before, "Try again stays on Tools, never opening the row's page");
    }

    /// Coordinator, after #89 (its shot 05): a server added through Add MCP server that answered with its tools read
    /// "2 tools" and still offered Connect. Connect switched it on for the agents: until it was pressed no Pilot got
    /// the server. Adding it is connecting it, as the catalogue's Connect is: Save switches it on for every agent, and
    /// the row says Connected, with no Connect.
    #[gpui::test]
    fn a_server_added_that_answers_reads_connected_with_no_connect(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("tools-added-connected");
        let api = booted.api.clone();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let _server = FakeServer::start(port);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1000.)));
        cx.run_until_parked();
        let click = |cx: &mut gpui::VisualTestContext, s: &'static str| {
            let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
            cx.simulate_click(b.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            cx.update(|_, cx| nova_kit::overlays::settle(cx));
            cx.run_until_parked();
        };
        let until = |cx: &mut gpui::VisualTestContext, what: &str, done: &dyn Fn(&mut gpui::VisualTestContext) -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
            while !done(cx) {
                assert!(std::time::Instant::now() < end, "never happened: {what}");
                cx.run_until_parked();
                cx.update(|w, cx| w.draw(cx).clear(cx));
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        };
        click(cx, "add-mcp");
        cx.simulate_input("Docs");
        click(cx, "mcp-add-kind-seg1");
        click(cx, "mcp-add-next");
        click(cx, "mcp-add-url");
        cx.simulate_input(&format!("http://127.0.0.1:{port}/mcp"));
        click(cx, "mcp-add-next");
        click(cx, "mcp-add-save");
        let stored = || api.store.lock().unwrap().connectors().unwrap().into_iter().find(|c| c.name == "Docs");
        // Save's count is over once the row's line is its answer.
        let counted = |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| super::super::mcp_add::fresh("c-docs", cx).is_some_and(|l| l.as_ref() != "Checking\u{2026}"));
        until(cx, "the server to be added and counted", &|cx| counted(cx));
        assert_eq!(stored().and_then(|c| c.tool_count), Some(2), "it answered with its tools");
        let c = stored().unwrap();
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let (connected, connect) = (leak(format!("tile-{}-connected", c.id)), leak(format!("tile-{}-connect", c.id)));
        until(cx, "the row to be drawn", &|cx| cx.debug_bounds(leak(format!("tile-{}", c.id))).is_some());
        assert!(c.providers.values().any(|on| *on), "Save switched it on for the agents: {:?}", c.providers);
        assert!(cx.debug_bounds(connected).is_some(), "the row says Connected");
        assert!(cx.debug_bounds(connect).is_none(), "and offers no Connect");
    }

    /// R2, decided: "Slack connects the way Gmail and Drive do: Connect opens the person's own agent's connection page
    /// and reads again on return." Slack through Claude reads "via" with Claude's mark and Manage, and Nova's own Slack
    /// sign-in (Sign in, Advanced, the token field) is offered nowhere. An agent that does not bring it yet is offered
    /// through Connect, as for Gmail.
    #[gpui::test]
    fn slack_comes_through_the_persons_agent_never_a_sign_in_of_novas_own(cx: &mut gpui::TestAppContext) {
        super::stage_agents(vec![("slack", "claude")], vec!["claude", "codex"]);
        let cx = tools_window(cx);
        assert!(cx.debug_bounds("connector-slack-via-claude").is_some(), "Slack through Claude shows Claude's mark");
        assert!(cx.debug_bounds("connector-manage-slack").is_some(), "and Manage");
        for none in ["connector-slack-sign-in", "connector-slack-advanced", "connector-slack-token", "connector-slack-line"] {
            assert!(cx.debug_bounds(none).is_none(), "{none}: no sign-in of Nova's own");
        }
    }

    /// The control: with agents here and none bringing Slack yet, its row offers Connect (to an agent's page), not Sign
    /// in, and says what it does.
    #[gpui::test]
    fn slack_through_no_agent_yet_offers_connect(cx: &mut gpui::TestAppContext) {
        super::stage_agents(vec![], vec!["claude", "codex"]);
        let cx = tools_window(cx);
        assert!(cx.debug_bounds("connector-connect-slack").is_some(), "Connect");
        assert!(cx.debug_bounds("connector-slack-sign-in").is_none(), "not Sign in");
        assert!(cx.debug_bounds("connector-slack-via").is_none(), "through no agent yet");
    }

    /// R2: "When no agent the person has offers Slack, the row says so in plain words." With no agent on this computer
    /// the row says none offers it and where to add one, instead of what it does; Connect leads to Providers.
    #[gpui::test]
    fn with_no_agent_here_slacks_row_says_none_offers_it(cx: &mut gpui::TestAppContext) {
        super::stage_agents(vec![], vec![]);
        let cx = tools_window(cx);
        super::super::ui::DRAWN_DETAILS.with(|d| d.borrow_mut().clear());
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
        let said = super::super::ui::DRAWN_DETAILS.with(|d| d.borrow().iter().map(|(_, s, _)| s.clone()).collect::<Vec<_>>());
        let plain = "No agent on this computer offers Slack. Add one under Providers.";
        assert!(said.iter().any(|s| s == plain), "{plain:?} in {said:?}");
        assert!(cx.debug_bounds("connector-connect-slack").is_some(), "Connect, to Providers");
    }

    fn tools_window(cx: &mut gpui::TestAppContext) -> &mut gpui::VisualTestContext {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        cx
    }

    /// A Web search row broken for a reason that is not its credits keeps Try again (the server may answer now) and no
    /// credits line; out of credits says when they come back in words, never a date the code does not have.
    #[gpui::test]
    fn web_search_broken_for_another_reason_keeps_try_again(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::connectors::WEB_SEARCH;
        super::stage_row(WEB_SEARCH, super::ToolState::Broken, Some("the server did not answer".into()));
        let cx = tools_window(cx);
        assert!(cx.debug_bounds("connector-web-search-retry").is_some(), "Try again");
        assert!(cx.debug_bounds("connector-web-search-back").is_none(), "no credits line");
        assert!(cx.debug_bounds("connector-web-search-sign-in").is_none());
        assert!(!super::CREDITS_BACK.chars().any(|c| c.is_ascii_digit()), "no date: {}", super::CREDITS_BACK);
        assert!(super::CREDITS_BACK.contains("month"), "{}", super::CREDITS_BACK);
    }

    /// #771: each service is drawn once with one Connect: no tile repeats a Connectors row, and an unconnected tile
    /// has no "Who can use it" line to say it must be connected first.
    #[gpui::test]
    fn each_service_is_drawn_once(cx: &mut gpui::TestAppContext) {
        let cx = tools_window(cx);
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        // Calendar comes through the person's agent too, so it is a Connectors row, not a tile.
        let ids = nova_data::seq_shell::connectors::CATALOG.iter().map(|k| k.id).chain(["calendar"]);
        for id in ids {
            assert!(cx.debug_bounds(leak(format!("connector-{id}"))).is_some(), "{id}: its row");
            assert!(cx.debug_bounds(leak(format!("tile-{id}"))).is_none(), "{id}: no second tile");
        }
        let github = super::super::data::TOOLS.iter().position(|t| t.brand == "github").unwrap();
        assert!(cx.debug_bounds(leak(format!("tool-who-{github}"))).is_none(), "no GitHub tile beside its row");
        assert!(cx.debug_bounds("tile-x").is_some(), "the other tools keep their tiles");
        let figma = super::super::data::TOOLS.iter().position(|t| t.brand == "figma").unwrap();
        assert!(cx.debug_bounds(leak(format!("tool-who-{figma}"))).is_none(), "no Connect it first under Connect");
    }

    /// #771: at 1404 x 864 every connected tool is above the fold; at 720 px wide nothing runs past the window.
    #[gpui::test]
    fn the_tools_page_fits(cx: &mut gpui::TestAppContext) {
        let cx = tools_window(cx);
        let bottom = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.origin.y + b.size.height);
        let right = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.origin.x + b.size.width);
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        // Contract change (Settings grew so it shows; a wider rail and
        // taller rows): the first connector and the first connected tile stay above the fold; the last (X) is drawn
        // and the page scrolls to it. Calendar is a Connectors row now (through the person's
        // agent), the connected service checked here.
        for sel in ["connector-github", "connector-calendar"] {
            let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
            assert!(bottom(b) <= 864., "{sel} above the fold: {}", bottom(b));
        }
        assert!(cx.debug_bounds("tile-x").is_some(), "tile-x drawn");
        cx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(864.)));
        cx.run_until_parked();
        for sel in ["connector-github", "connector-linear", "tile-postgres"] {
            let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
            assert!(right(b) <= 720., "{sel} inside 720 px: {}", right(b));
        }
    }

    /// #720 round 3: while the browser is out the line offers Cancel, and no second Sign in.
    /// Contract change (R2, decided: Slack comes through the person's agent, and Nova's own Slack sign-in waits): this #720
    /// sign-in test drew Slack, which no longer signs in on its own; Linear signs in the same way (its server's own
    /// sign-in, over HTTP), so it is the example now.
    #[gpui::test]
    fn an_open_sign_in_offers_cancel_on_its_line(cx: &mut gpui::TestAppContext) {
        let url = "https://example.test/authorize".into();
        super::stage_sign_in("linear", Some(nova_data::seq_shell::providers::Connect::Browser { url, host: None }));
        let cx = tools_window(cx);
        let line = cx.debug_bounds("connector-linear-line").expect("the browser line");
        let cancel = cx.debug_bounds("connector-linear-cancel").expect("Cancel while the browser is out");
        assert!(cancel.origin.y >= line.origin.y && cancel.origin.y < line.origin.y + line.size.height, "on the line");
        assert!(cx.debug_bounds("connector-linear-sign-in").is_none(), "no second Sign in while one is open");
    }

    /// #720 round 3: a row whose saved sign-in was not renewed says why, in the code's own words, and offers Sign in.
    /// Contract change (R2, decided: Slack comes through the person's agent, and Nova's own Slack sign-in waits): this #720
    /// sign-in test drew Slack, which no longer signs in on its own; Linear signs in the same way (its server's own
    /// sign-in, over HTTP), so it is the example now.
    #[gpui::test]
    fn a_failed_renew_says_why_under_its_row(cx: &mut gpui::TestAppContext) {
        let why = nova_data::seq_shell::connectors::not_renewed(nova_data::seq_shell::connectors::REFRESH_REFUSED);
        super::stage_not_renewed("linear", why);
        let cx = tools_window(cx);
        assert!(cx.debug_bounds("connector-linear-renew").is_some(), "why the saved sign-in was not renewed");
        assert!(cx.debug_bounds("connector-linear-sign-in").is_some(), "Sign in under a failed renew");
        assert!(cx.debug_bounds("connector-linear-cancel").is_none(), "no Cancel without an open sign-in");
    }

    /// #1051 slice 4: 614b's grant row is read only at first, a pill click turns its scope on, and at 720 px the row
    /// (account line, Disconnect, four pills) stays inside the window.
    #[gpui::test]
    fn the_grant_row_toggles_a_scope_and_fits_at_720(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::connectors::Scope;
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools/github".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        cx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(1064.)));
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let right = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.origin.x + b.size.width);
        for sel in ["grant-card", "grant-account", "grant-disconnect", "scope-read", "scope-send"] {
            let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
            assert!(right(b) <= 720., "{sel} inside 720 px: {}", right(b));
        }
        // The scope tools line is wider than the card at 720, so it wraps inside the card (the 614m shot of PR 1259 ran
        // it past the card and the window on one line).
        let card = right(cx.debug_bounds("grant-card").unwrap());
        let line = cx.debug_bounds("grant-scope-tools-text").expect("the scope tools line");
        let said = super::covers_line(&super::sample_covers("github"));
        let w = cx.update(|window, _| super::super::ui::text_w(&said, nova_kit::typeface::Role::META, window));
        assert!(w > card - f32::from(line.origin.x), "control: at 720 the line is wider than the card leaves it ({w})");
        assert!(right(line) <= card, "the line ends inside the card: {} > {card}", right(line));
        assert!(f32::from(line.size.height) >= 2. * super::COVERS_PITCH, "the line wraps: {line:?}");
        let grants = |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| cx.default_global::<super::SampleGrants>().0.get("github").cloned());
        assert_eq!(grants(cx), None, "read only until a pill is clicked");
        let send = cx.debug_bounds("scope-send").unwrap().center();
        cx.simulate_click(send, gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(grants(cx), Some([Scope::Read, Scope::Send].into()));
    }

    /// A Pilot's connector card deep link names the catalogue id before the connector is installed. On the person's
    /// data that link opens Tools with the connector's Connect row, never the "tool is gone" dead end.
    #[gpui::test]
    fn a_missing_catalog_connector_deep_link_opens_its_tools_row(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_with_clis("tools-deep-link", nova_data::testing::fake_clis());
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
        });
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools/gmail".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(cx.debug_bounds("connector-gmail").is_some(), "Gmail's Connect row");
        assert!(cx.debug_bounds("tool-gone").is_none(), "not the dead end");
    }

    /// #1051 rule 7 (PR 1256 review): the notice says tools are read only now and that an Always allow covers reads only.
    #[test]
    fn the_read_only_notice_says_always_allow_covers_reads_only() {
        let says = super::READ_ONLY_NOTICE;
        assert!(says.contains("read only") && says.contains("Always allow") && says.contains("reads only"), "{says}");
    }

    /// #1051: Disconnect opens each catalogue provider's own revoke page, an https link.
    #[test]
    fn every_catalogue_provider_has_a_revoke_page() {
        for k in nova_data::seq_shell::connectors::CATALOG {
            assert!(super::revoke_page(k.logo).is_some_and(|u| u.starts_with("https://")), "{}", k.id);
        }
    }

    /// #846: the paste-a-token field is secure; it takes the token in bullets, with no copy or cut.
    #[gpui::test]
    fn the_paste_a_token_field_is_secure(cx: &mut gpui::TestAppContext) {
        let cx = tools_window(cx);
        let field = cx.update(|_, cx| super::token_field("slack", cx));
        assert!(field.read_with(cx, |f, _| f.is_secure()), "the token field is secure");
    }

    /// Settings condensation, slice 3: Tools' tabs move between the tools and the plugins, both light Tools on the rail,
    /// and Plugins is no rail row of its own.
    #[gpui::test]
    fn tools_tabs_move_between_the_tools_and_the_plugins(cx: &mut gpui::TestAppContext) {
        use gpui::Modifiers;
        use nova_shell::Route;
        cx.update(nova_kit::theme::init);
        let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
        vcx.run_until_parked();
        let click = |vcx: &mut gpui::VisualTestContext, sel: &'static str| {
            let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
            vcx.simulate_click(b.center(), Modifiers::none());
            vcx.run_until_parked();
        };
        assert!(vcx.debug_bounds("tools-tabs").is_some(), "Tools draws its tabs");
        click(vcx, "tools-tabs-seg1");
        assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::SettingsPage("plugins".into()), "the second tab opens the plugins");
        assert!(vcx.debug_bounds("tools-tabs").is_some() && vcx.debug_bounds("plugin-0").is_some(), "the plugins draw under the tabs");
        assert!(vcx.debug_bounds("settings-nav-tools-label").is_some() && vcx.debug_bounds("settings-nav-plugins-label").is_none(), "one Tools row on the rail");
        assert!(!crate::pages::settings::GROUPS.iter().flat_map(|(_, rows)| rows.iter()).any(|r| r.0 == "plugins"), "Plugins left the rail");
        click(vcx, "tools-tabs-seg0");
        assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::SettingsPage("tools".into()));
    }

    /// Computer use runs on macOS as on Windows: the Built in card's Computer row is a switch there. Switched on while
    /// a macOS permission is missing, the card links to that list in System Settings with one line to reopen the app;
    /// with nothing missing it adds nothing.
    #[gpui::test]
    fn the_computer_switch_runs_on_macos_and_links_what_it_still_needs(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::computer::Grant;
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("tools-computer");
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
        });
        super::stage_built_in();
        super::stage_grants(Some(vec![Grant::ScreenRecording]));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        draw(cx);
        let here = cfg!(any(windows, target_os = "macos"));
        assert_eq!(cx.debug_bounds("builtin-computer-switch").is_some(), here, "a switch where computer use runs");
        assert_eq!(cx.debug_bounds("builtin-computer-none").is_some(), !here, "a word where it does not");
        assert!(cx.debug_bounds("builtin-grant-row-screen-recording").is_none(), "off: nothing to allow yet");
        if !here {
            return;
        }
        let switch = cx.debug_bounds("builtin-computer-switch").unwrap();
        cx.simulate_click(switch.center(), gpui::Modifiers::none());
        draw(cx);
        let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
        assert!(api.tool_switches_get().unwrap().computer, "the switch is the core's");
        let row = cx.debug_bounds("builtin-computer").expect("the Computer row");
        let grants = cx.debug_bounds("builtin-grant-row-screen-recording").expect("on with Screen Recording missing: its row");
        assert!(grants.origin.y >= row.bottom() - gpui::px(0.5), "under the Computer row: {grants:?} {row:?}");
        assert!(cx.debug_bounds("builtin-grant-screen-recording").is_some(), "the missing list's Open");
        assert!(cx.debug_bounds("builtin-grant-row-screen-recording-detail").is_some(), "the last row says to reopen the app");
        assert!(cx.debug_bounds("builtin-grant-row-accessibility").is_none() && cx.debug_bounds("builtin-grant-accessibility").is_none(), "an allowed one has none");
        super::stage_grants(Some(Vec::new()));
        cx.update(|window, _| window.refresh());
        draw(cx);
        assert!(cx.debug_bounds("builtin-grant-row-screen-recording").is_none(), "nothing missing: nothing added");
    }

    /// The links open System Settings at Privacy and Security's Accessibility and Screen Recording lists.
    #[test]
    fn each_grant_links_its_privacy_list() {
        use nova_data::seq_shell::computer::Grant;
        assert_eq!(super::grant_link(Grant::Accessibility).1, "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
        assert_eq!(super::grant_link(Grant::ScreenRecording).1, "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture");
        assert_eq!(super::grant_link(Grant::ScreenRecording).0, "Screen Recording");
    }

    /// A row drawn as the kit's list row: its height, its logo's box in the lead column, its name where every row's
    /// title starts.
    fn is_the_kits_row(cx: &mut gpui::VisualTestContext, sel: &str) {
        use nova_kit::controls::{item::ITEM_PAD, ITEM_H, ITEM_TEXT_X, LEAD};
        let css = |p: gpui::Pixels| f32::from(p) / f32::from(nova_kit::units::u(1.));
        let mut at = |s: String| {
            let s: &'static str = Box::leak(s.into_boxed_str());
            cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"))
        };
        let (row, lead, name) = (at(sel.to_string()), at(format!("{sel}-lead")), at(format!("{sel}-title-label")));
        assert_eq!(css(row.size.height), ITEM_H, "{sel}: the one row height");
        assert_eq!((css(lead.origin.x - row.origin.x), css(lead.size.width)), (ITEM_PAD, LEAD), "{sel}: its logo in the lead column");
        assert_eq!(css(name.origin.x - row.origin.x), ITEM_TEXT_X, "{sel}: its name where every row's title starts");
    }

    /// A state drawn as its glyph and its word: never the 6 px dot alone, never the word alone.
    fn is_a_glyph_and_a_word(cx: &mut gpui::VisualTestContext, id: &str) {
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let mark = cx.debug_bounds(leak(format!("status-{id}-mark"))).unwrap_or_else(|| panic!("{id}: its state's mark"));
        assert_eq!(f32::from(mark.size.width) / f32::from(nova_kit::units::u(1.)), nova_kit::controls::STATUS_GLYPH, "{id}: a glyph, not the dot");
        assert!(cx.debug_bounds(leak(format!("status-{id}-label"))).is_some(), "{id}: and its word");
    }

    /// Connector and tool rows are the kit's list row, as Settings' other lists are: one height whether or not a line
    /// hangs under the name, the logo bare in the lead column, the name where every row's title starts, the small
    /// pill, and a connected row's state as a glyph and its word. They stood 68 high with a line under the name and 52
    /// without, and a connected row drew a bare dot beside Manage.
    #[gpui::test]
    fn connector_and_tool_rows_are_the_kits_list_row(cx: &mut gpui::TestAppContext) {
        super::stage_agents(vec![("gmail", "claude")], vec!["claude"]);
        let cx = tools_window(cx);
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
        cx.run_until_parked();
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        // The tools under More tools, read off the page: connected ones (a line under the name) and offered ones.
        let tools: Vec<String> = (0..super::TOOLS.len()).map(|i| format!("tool-{i}")).filter(|s| cx.debug_bounds(leak(s.clone())).is_some()).collect();
        assert!(tools.len() >= 2, "More tools draws its rows: {tools:?}");
        // Nova's own server connected, a service through an agent, one an agent could bring, one only offered.
        for sel in ["github", "gmail", "drive", "slack"].map(|id| format!("connector-{id}")).into_iter().chain(tools) {
            is_the_kits_row(cx, &sel);
        }
        is_a_glyph_and_a_word(cx, "connector-github");
        for b in ["connector-manage-github", "connector-manage-gmail", "connector-connect-drive", "connector-connect-slack"] {
            let h = f32::from(cx.debug_bounds(b).unwrap_or_else(|| panic!("{b} drawn")).size.height) / f32::from(nova_kit::units::u(1.));
            assert_eq!(h, nova_kit::controls::PillSize::Small.height(), "{b}: the small pill");
        }
    }

    /// The same for a connector that waits for its sign-in: its words carry the waiting glyph.
    /// Contract change (R2, decided: Slack comes through the person's agent, and Nova's own Slack sign-in waits): this #720
    /// sign-in test drew Slack, which no longer signs in on its own; Linear signs in the same way (its server's own
    /// sign-in, over HTTP), so it is the example now.
    #[gpui::test]
    fn a_waiting_connector_says_so_with_a_glyph_and_its_words(cx: &mut gpui::TestAppContext) {
        let url = "https://example.test/authorize".into();
        super::stage_sign_in("linear", Some(nova_data::seq_shell::providers::Connect::Browser { url, host: None }));
        let cx = tools_window(cx);
        is_a_glyph_and_a_word(cx, "connector-linear");
    }

    /// The same for Plugins: each is the kit's list row, and one already added says so with a glyph and the word. It
    /// drew the bare word "Added" where the others drew an Add pill.
    #[gpui::test]
    fn plugin_rows_are_the_kits_list_row_and_added_is_a_state(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("plugins".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let added = cx.update(|_, cx| super::ui(cx).plugins.clone());
        assert_eq!(added.len(), super::data::PLUGINS.len());
        assert!(added.contains(&true) && added.contains(&false), "the sample has plugins added and plugins on offer: {added:?}");
        for (i, on) in added.iter().enumerate() {
            is_the_kits_row(cx, &format!("plugin-{i}"));
            if *on {
                is_a_glyph_and_a_word(cx, &format!("plugin-{i}"));
            } else {
                let mark: &'static str = Box::leak(format!("status-plugin-{i}-mark").into_boxed_str());
                assert!(cx.debug_bounds(mark).is_none(), "plugin {i}: on offer, no state");
            }
        }
    }
}
