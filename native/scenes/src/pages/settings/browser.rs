//! Tools > Browser: whether Pilots use a browser and which, after T3 Code's Browser settings
//! (`apps/web/src/components/settings/BrowserSettings*.tsx`, MIT, T3 Tools Inc.). A sub-page of Tools, reached from Tools
//! > Built in's Browser row (no row of its own on the Settings rail). The switch is the browser's one setting (the core's
//! > `tool_switches_*` `browser`, Main's `tools_enabled.browser`), the same one Tools > Built in and the chat's Browser card
//! > draw. The choice is the person's own running Chrome, attached with their Allow (the core's `browser_use`), or Nova's
//! > browser, where the person signs in themselves: no sign-in is copied from their Chrome. Approvals follow each run's
//! > access mode, so there is no asking choice here. T3's Open links in, floating preview, search engine and recording
//! > options have no behaviour in Nova yet; they ship with the browser work that gives them one, never as a switch that
//! > does nothing.

use gpui::{div, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window};
use nova_kit::controls::{Button, ButtonKind, Toggle};
use nova_kit::overlays::{self, Toast};

use super::state::{self, ui, update};
use super::data::{Val, MAIN};
use super::ui::{meta, open_section, row};

/// The page's slug: a sub-page of Tools. The old `browser` slug opens it too (`super::parse`).
pub const PAGE: &str = "tools/browser";


/// Nova's own browser, as (the core's word, the select's word).
pub const NOVA: (&str, &str) = ("nova", "Nova's browser");
/// The person's own browser in the select: its name and whose sign-ins it carries.
pub fn yours_word(name: &str) -> String {
    format!("Your {name} (signed in as you)")
}
/// What the row says in the select's place when this computer has no browser the app can drive.
pub const NO_BROWSER: &str = "Needs Chrome or Edge";

/// The person's own browser as the page shows it: its name, the page where its remote debugging switch is, and whether
/// it listens (the switch is on and it is running).
#[derive(Clone, Debug, PartialEq)]
pub struct Yours {
    pub name: &'static str,
    pub switch_url: String,
    pub listening: bool,
}

/// What the page draws from: the choice, whether Nova's browser can run, the person's own browser if any, and whether
/// the runs hold it now (their Allow given). Read once per reload of the page's data (files and a look on disk, which a
/// frame does not repeat).
#[derive(Clone, Debug, PartialEq)]
pub struct Now {
    pub choice: &'static str,
    pub available: bool,
    pub yours: Option<Yours>,
    pub attached: bool,
}

impl Now {
    /// The select's word for the choice in force.
    pub fn word(&self) -> String {
        match (&self.yours, self.choice) {
            (Some(y), "yours") => yours_word(y.name),
            _ => NOVA.1.to_string(),
        }
    }
}

struct BrowserNow {
    generation: u32,
    now: Now,
}
impl gpui::Global for BrowserNow {}

/// The Settings attach under way, or how it ended: the one line under the row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attaching {
    pub busy: bool,
    pub line: Option<String>,
}
impl gpui::Global for Attaching {}

/// The one line under the row, if any: what the attach waits on, why the runs use Nova's browser, or, while the
/// person's own browser is chosen and not yet attached, what they do for it.
pub fn line(now: &Now, attaching: &Attaching) -> Option<String> {
    let pending = now.yours.as_ref().filter(|_| now.choice == "yours" && !now.attached);
    attaching.line.clone().or_else(|| pending.map(waiting))
}

/// What the line says while the attach waits on the person. Only macOS can open the switch page from outside; elsewhere
/// its address is on the clipboard.
pub fn waiting(y: &Yours) -> String {
    match (y.listening, cfg!(target_os = "macos")) {
        (true, _) => format!("Click Allow in {}", y.name),
        (false, true) => format!("Turn on remote debugging in {}, then click Allow", y.name),
        (false, false) => format!("Paste {} in {}, turn it on, then click Allow", y.switch_url, y.name),
    }
}

thread_local! {
    /// The address line whose Copy was last pressed, and when: it says Copied for a moment.
    static COPIED_AT: std::cell::RefCell<Option<(&'static str, std::time::Instant)>> = const { std::cell::RefCell::new(None) };
}

/// Whether their browser's switch page should be shown: it is there and does not listen yet.
pub fn needs_address(y: &Yours, attached: bool) -> bool {
    !y.listening && !attached
}

/// The page where the person turns remote debugging on, as text they can select, with Copy beside it (it says Copied
/// for a moment). Chrome accepts the address only typed or pasted into its own address bar, so the person always has
/// it in hand, whatever the open did (the first run did not let you copy that link). `prefix` names
/// the line's selectors: `<prefix>-address`, `-copy`, `-copied`.
pub fn address(prefix: &'static str, y: &Yours, cx: &mut App) -> AnyElement {
    use nova_kit::typeface::Role;
    use nova_kit::{u, ActiveTheme};
    let t = cx.theme().clone();
    let hold = nova_kit::motion::feedback::COPIED_HOLD;
    let done = COPIED_AT.with(|c| c.borrow().is_some_and(|(p, at)| p == prefix && at.elapsed() < hold));
    let url = y.switch_url.clone();
    let key = format!("{prefix}-address");
    let text = nova_kit::typeface::styled(Role::MONO, t.text2).child(nova_kit::selectable::selectable(key.clone(), gpui::StyledText::new(url.clone())));
    // Words only: a row's small button carries no glyph, so Copy reads the size of the Connect above it.
    let (words, sel) = if done { ("Copied", format!("{prefix}-address-copied")) } else { ("Copy", format!("{prefix}-address-copy")) };
    let copy = Button::setting(ElementId::Name(format!("{prefix}-address-copy").into()), words, ButtonKind::Secondary).on_click(move |_, window, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
        COPIED_AT.with(|c| *c.borrow_mut() = Some((prefix, std::time::Instant::now())));
        window.refresh();
        let w = window.window_handle();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(hold + std::time::Duration::from_millis(50)).await;
            let _ = w.update(cx, |_, window, _| window.refresh());
        })
        .detach();
    });
    div()
        .debug_selector(move || key.clone())
        .w_full()
        .flex()
        .items_center()
        .gap(u(nova_kit::units::sp_3))
        .child(div().flex_1().min_w_0().child(text))
        .child(div().debug_selector(move || sel.clone()).flex_none().child(copy))
        .into_any_element()
}

fn real_now() -> Now {
    use nova_data::seq_shell::browser::{attach, chrome::ChromeDriver};
    let yours = match attach::detect() {
        attach::Yours::None => None,
        attach::Yours::Off(b) => Some(Yours { name: b.name, switch_url: b.toggle_url(), listening: false }),
        attach::Yours::Ready(b) => Some(Yours { name: b.name, switch_url: b.toggle_url(), listening: true }),
    };
    // A kept `yours` with no browser of theirs here runs on Nova's (the core's `source_for`), so the page says so.
    let word = nova_data::Api::browser_choice_get().unwrap_or_default();
    let choice = if word == "yours" && yours.is_some() { "yours" } else { NOVA.0 };
    Now { choice, available: ChromeDriver::available(), yours, attached: false }
}

/// The page's [`Now`]: the person's own on their data (read again after each reload), the sample's otherwise.
pub fn browser_now(cx: &mut App) -> Now {
    if sample_stands_in() || ui(cx).real.is_none() {
        return SAMPLE.with(|s| s.borrow().clone());
    }
    let generation = ui(cx).store.generation;
    let kept = cx.try_global::<BrowserNow>().map(|b| (b.generation, b.now.clone()));
    if let Some((_, now)) = kept.clone().filter(|(g, _)| *g == generation) {
        return now;
    }
    let mut now = real_now();
    now.attached = kept.is_some_and(|(_, k)| k.attached);
    cx.set_global(BrowserNow { generation, now: now.clone() });
    if now.choice == "yours" {
        ask_attached(generation, cx);
    }
    now
}

/// Whether the runs hold the person's own browser, from the core off the window's thread (the driver's lock can wait
/// on a run); the page draws again when the answer differs.
fn ask_attached(generation: u32, cx: &mut App) {
    let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) else { return };
    let job = nova_data::seq_shell::rt::spawn(async move { api.browser_status().await });
    cx.spawn(async move |cx| {
        let attached = matches!(job.await, Ok(Ok(s)) if s["attached"] == true);
        cx.update(|cx| {
            let differs = cx.try_global::<BrowserNow>().is_some_and(|b| b.generation == generation && b.now.attached != attached);
            if differs {
                cx.global_mut::<BrowserNow>().now.attached = attached;
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

/// The sample's browser switch in the page's local settings: the Tools sample's Built in card draws the same key.
const SAMPLE_SWITCH: &str = "builtin.browser";

/// Whether agents may use the browser (Main's): the core's one switch on the person's data (on when the core does not
/// say), the sample's otherwise.
pub fn browser_on(cx: &mut App) -> bool {
    let st = ui(cx);
    match st.real.as_ref() {
        Some(r) => r.lists.builtin.is_none_or(|s| s.browser),
        None => st.store.get(MAIN, SAMPLE_SWITCH).on(),
    }
}

/// [`browser_on`] in workspace `ws`: its own setting over Main's on the person's data (a chat's Browser card names one).
pub fn browser_on_in(ws: &str, cx: &mut App) -> bool {
    let api = ui(cx).real.as_ref().map(|r| r.api.clone());
    match api.filter(|_| ws != MAIN) {
        Some(api) => api.store.lock().is_ok_and(|s| nova_data::seq_shell::browser::enabled(&s, &nova_data::seq_shell::live::data_dir(), Some(ws))),
        None => browser_on(cx),
    }
}

/// Turn the browser on or off for every run (Main's setting); open runs see it on their next tool listing.
pub fn set_browser_on(on: bool, window: &mut Window, cx: &mut App) {
    set_browser_on_in(MAIN, on, window, cx)
}

/// [`set_browser_on`] for workspace `ws` (Main for [`MAIN`]).
pub fn set_browser_on_in(ws: &str, on: bool, window: &mut Window, cx: &mut App) {
    let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) else {
        return state::set_app(SAMPLE_SWITCH, Val::On(on), window, cx);
    };
    let e = if ws == MAIN {
        api.tool_switches_set(Some(on), None).err()
    } else {
        api.store.lock().map_err(|e| e.to_string()).and_then(|s| nova_data::seq_shell::browser::set_enabled(&s, Some(ws), on)).err()
    };
    update(window, cx, |s| s.reload());
    if let Some(e) = e {
        overlays::toast(Toast::error("Could not change the browser").detail(e), cx);
    }
}

/// The browser's switch, wherever it is drawn (this page, Tools > Built in): the one setting, never a copy.
pub fn browser_switch(id: &'static str, cx: &mut App) -> AnyElement {
    let on = browser_on(cx);
    div().debug_selector(move || id.into()).flex_none().child(Toggle::new(ElementId::Name(id.into()), on).on_change(set_browser_on)).into_any_element()
}

/// Which browser, wherever it is picked (this page, Tools > Built in): the person's own when this computer has one, and
/// Nova's. Only those two: approvals follow each run's access mode, so nothing asks each time.
pub fn browser_select(id: &'static str, now: &Now) -> AnyElement {
    let mut options: Vec<SharedString> = now.yours.iter().map(|y| yours_word(y.name).into()).collect();
    options.push(NOVA.1.into());
    let select = super::ui::choice_of(id, now.word(), options).on_pick(|word, w, cx| set_browser(&word, w, cx));
    div().debug_selector(move || id.into()).flex_none().child(select).into_any_element()
}

fn attaching(cx: &App) -> Attaching {
    cx.try_global::<Attaching>().cloned().unwrap_or_default()
}

/// The select's word `word` becomes the browser agents use. Nova's is kept at once and the person's own is let go.
/// Theirs is attached off the window's thread (`browser_use`): its switch page opens where needed, the line says what
/// it waits on, and the person answers in their browser; then the line goes, or says why Nova's browser is kept.
pub fn set_browser(word: &str, window: &mut Window, cx: &mut App) {
    let now = browser_now(cx);
    let id = if word == NOVA.1 {
        NOVA.0
    } else if now.yours.as_ref().is_some_and(|y| yours_word(y.name) == word) {
        "yours"
    } else {
        return;
    };
    let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) else {
        SAMPLE.with(|s| s.borrow_mut().choice = id);
        cx.set_global(Attaching::default());
        return window.refresh();
    };
    if id == NOVA.0 {
        let e = nova_data::Api::browser_choice_set(id.to_string()).err();
        cx.set_global(Attaching::default());
        // Lets go of the person's own browser, if it was attached; the choice is already kept.
        std::mem::drop(nova_data::seq_shell::rt::spawn(async move { api.browser_use(NOVA.0.to_string(), || {}).await }));
        update(window, cx, |s| s.reload());
        if let Some(e) = e {
            overlays::toast(Toast::error("Could not change the browser").detail(e), cx);
        }
        return;
    }
    attach(Some(api), now, window, cx);
}

/// Attach the person's own browser (the select's pick, Open Chrome, the first run's Your Chrome), saying on the line
/// what it waits on: on their data `browser_use` opens the remote debugging page where the switch is off, the line turns
/// to the Allow the moment their browser listens, and the row turns connected when they answer. The sample (no `api`)
/// has the person allow at once.
fn attach(api: Option<std::sync::Arc<nova_data::Api>>, now: Now, window: &mut Window, cx: &mut App) {
    let Some(y) = now.yours.clone() else { return };
    if attaching(cx).busy {
        return;
    }
    let api = api.filter(|_| !sample_stands_in());
    let Some(api) = api else {
        SAMPLE.with(|s| {
            let mut s = s.borrow_mut();
            s.choice = "yours";
            s.attached = true;
            if let Some(y) = s.yours.as_mut() {
                y.listening = true;
            }
        });
        cx.set_global(Attaching::default());
        return cx.refresh_windows();
    };
    if !y.listening && !cfg!(target_os = "macos") {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(y.switch_url.clone()));
    }
    cx.set_global(Attaching { busy: true, line: Some(waiting(&y)) });
    window.refresh();
    let (on, listens) = nova_data::async_channel::bounded::<()>(1);
    let job = nova_data::seq_shell::rt::spawn(async move { api.browser_use("yours".to_string(), move || { let _ = on.try_send(()); }).await });
    let allow = waiting(&Yours { listening: true, ..y });
    cx.spawn(async move |cx| {
        if listens.recv().await.is_ok() {
            cx.update(|cx| {
                if attaching(cx).busy {
                    cx.set_global(Attaching { busy: true, line: Some(allow) });
                    cx.refresh_windows();
                }
            });
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        let r = job.await.unwrap_or_else(|e| Err(e.to_string()));
        cx.update(|cx| {
            if cx.has_global::<BrowserNow>() {
                cx.global_mut::<BrowserNow>().now.attached = r.is_ok();
            }
            cx.set_global(Attaching { busy: false, line: r.err() });
            state::ensure(cx);
            cx.global_mut::<state::Ui>().reload();
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Scenes and tests: the sample's browser stands in on the person's data too (the first run's computer step).
fn sample_stands_in() -> bool {
    SAMPLE_ON_DATA.with(|s| s.get())
}

/// Scenes and tests: the sample's browser is `now`, on the person's data too; `None` gives the page back its own.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_now(now: Option<Now>) {
    SAMPLE_ON_DATA.with(|s| s.set(now.is_some()));
    if let Some(now) = now {
        SAMPLE.with(|s| *s.borrow_mut() = now);
    }
}

/// The person's own browser as the first run's computer step draws it, from this page's state: it (`None` where this
/// computer has none, and the row is left out), whether it is chosen and attached, the page's one line under it, and
/// whether its attach is under way.
pub fn first_run_yours(cx: &mut App) -> Option<(Yours, bool, Option<String>, bool)> {
    let now = browser_now(cx);
    let busy = attaching(cx);
    let y = now.yours.clone()?;
    Some((y, now.choice == "yours" && now.attached, line(&now, &busy), busy.busy))
}

/// The first run's Your Chrome: one press chooses it and attaches it in the background, as Open Chrome does here.
pub fn use_yours(window: &mut Window, cx: &mut App) {
    let api = ui(cx).real.as_ref().map(|r| r.api.clone());
    let now = browser_now(cx);
    attach(api, now, window, cx);
}

thread_local! {
    static SAMPLE_ON_DATA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Scenes: the sample's browsers (their own Chrome, listening and attached, and Nova's).
    static SAMPLE: std::cell::RefCell<Now> = std::cell::RefCell::new(Now {
        choice: "yours",
        available: true,
        yours: Some(Yours { name: "Chrome", switch_url: "chrome://inspect/#remote-debugging".into(), listening: true }),
        attached: true,
    });
}

/// Scenes: the page on the person's own Chrome, listening, chosen and attached (the sample's start).
#[cfg(any(test, feature = "catalog"))]
pub fn stage_yours() {
    SAMPLE.with(|s| {
        let mut s = s.borrow_mut();
        s.choice = "yours";
        s.attached = true;
        if let Some(y) = s.yours.as_mut() {
            y.listening = true;
        }
    });
}

/// Scenes: the page on Nova's browser (where the Sign-ins row stood: no sign-in is copied any more).
#[cfg(any(test, feature = "catalog"))]
pub fn stage_nova() {
    SAMPLE.with(|s| s.borrow_mut().choice = NOVA.0);
}

/// Scenes: the person picked their own Chrome, whose switch is off, and it is not yet attached: the hint and Open Chrome.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_waiting() {
    SAMPLE.with(|s| {
        let mut s = s.borrow_mut();
        s.choice = "yours";
        s.attached = false;
        if let Some(y) = s.yours.as_mut() {
            y.listening = false;
        }
    });
}

/// The page's head (the coordinator: "Tools > Browser" with a back control): Tools, a link back to the Tools page the
/// Browser row is on, then the page's name, as the header draws a page under its parent.
fn head(window: &mut Window, cx: &mut App) -> Div {
    super::ui::crumb_column("Tools", "tools", "Browser", "browser-back", window, cx)
}

/// The hint's action: Open Chrome (on macOS the core opens the remote debugging page in their Chrome; elsewhere that page
/// cannot be opened from outside, so its address goes on the clipboard for the person to paste). Either way the attach
/// starts and waits for their Allow.
fn open_chrome(y: &Yours) -> AnyElement {
    let words = if cfg!(target_os = "macos") { format!("Open {}", y.name) } else { "Copy address".to_string() };
    let action = Button::setting("browser-open-chrome", words, ButtonKind::Secondary).on_click(|_, w, cx| {
        let api = ui(cx).real.as_ref().map(|r| r.api.clone());
        let now = browser_now(cx);
        attach(api, now, w, cx);
    });
    div().debug_selector(|| "browser-open-chrome".into()).flex_none().child(action).into_any_element()
}

pub fn page(window: &mut Window, cx: &mut App) -> Div {
    let now = browser_now(cx);
    let busy = attaching(cx);
    let switch = row("browser-on", "Let Pilots use the browser").flush().right(browser_switch("browser-switch", cx));
    let mut access = row("browser-access", "Browser").flush();
    let mut address = None;
    if now.available || now.yours.is_some() {
        if let Some(y) = now.yours.as_ref().filter(|y| now.choice == "yours" && needs_address(y, now.attached)) {
            address = Some(div().px(nova_kit::u(super::ui::ROW_PAD)).pb(nova_kit::u(nova_kit::units::sp_4)).child(self::address("browser", y, cx)));
        }
        access = access.right(browser_select("browser-choice", &now));
        // Their Chrome chosen and not yet attached: the hint says what to do, and the row carries the way to do it.
        let pending = now.yours.as_ref().filter(|_| now.choice == "yours" && !now.attached && !busy.busy);
        if let Some(y) = pending {
            access = access.right(open_chrome(y));
        }
        if let Some(l) = line(&now, &busy) {
            access = access.sub(l);
        }
    } else {
        access = access.right(meta(NO_BROWSER, cx).debug_selector(|| "browser-none".into()));
    }
    head(window, cx).child(super::ui::lead(open_section("Pilot access", None, cx).child(switch).child(access).children(address)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Browser page on the person's data. Contract change (no "Ask each time"; use the person's own
    /// browser; the coordinator: "one settings model, not two copies of the same switch"): the select holds the
    /// person's own browser and Nova's, and the browser's one switch is its own: a pick leaves it as it was (on by
    /// default) and writes nothing into `tools.json`. A test never reaches the person's own browser, so here the default
    /// is Nova's and the select offers it alone; picking it is kept, and a word that is no choice writes nothing. The
    /// row draws its select where a browser is installed, else the words that say what is missing.
    #[gpui::test]
    fn the_browser_choice_is_kept_and_leaves_the_switch_alone(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::browser::{self, BrowserChoice};
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("browser-page-choice");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let data = nova_data::seq_shell::live::data_dir();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools/browser".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
        vcx.run_until_parked();
        let installed = browser::chrome::ChromeDriver::available();
        assert!(vcx.debug_bounds("browser-access").is_some(), "the Browser row draws");
        assert_eq!(vcx.debug_bounds("browser-choice").is_some(), installed, "the select draws where a browser is installed");
        assert_eq!(vcx.debug_bounds("browser-none").is_some(), !installed, "else the row says what is missing");
        let now = vcx.update(|_, cx| super::browser_now(cx));
        assert_eq!((browser::choice(&data), now.choice, now.yours.clone()), (BrowserChoice::Nova, "nova", None), "a test never sees the person's own browser");

        let api = vcx.update(|_, cx| nova_data::api(cx).unwrap());
        let state = |vcx: &mut gpui::VisualTestContext| (
            browser::choice(&data),
            api.tool_switches_get().unwrap().browser,
            data.join(nova_data::seq_mcp::TOOL_SWITCHES_FILE).exists(),
            vcx.update(|_, cx| super::browser_now(cx).choice),
        );
        assert_eq!(state(vcx), (BrowserChoice::Nova, true, false, "nova"), "on by default, nothing written");
        vcx.update(|w, cx| super::set_browser("Nova's browser", w, cx));
        assert_eq!(state(vcx), (BrowserChoice::Nova, true, false, "nova"));
        vcx.update(|w, cx| super::set_browser("Your Chrome (signed in as you)", w, cx));
        assert_eq!(state(vcx), (BrowserChoice::Nova, true, false, "nova"), "no browser of theirs here: the pick is no choice");
        vcx.update(|w, cx| super::set_browser("Ask each time", w, cx));
        assert_eq!(state(vcx), (BrowserChoice::Nova, true, false, "nova"), "Ask each time is gone");
        api.tool_switches_set(Some(false), None).unwrap();
        vcx.update(|w, cx| super::set_browser("Nova's browser", w, cx));
        assert!(!state(vcx).1, "a pick does not turn the browser back on");
    }

    /// The page in the sample (their Chrome listening, chosen): the switch, on, and the Browser row whose select offers
    /// their Chrome and Nova's and nothing else (the coordinator: the sample "must show the real default and never offer
    /// 'Ask each time'"), with no line. Contract change (we hold none of their secrets): Nova's
    /// browser no longer brings a Sign-ins row; the page is the same rows on either choice.
    #[gpui::test]
    fn the_sample_offers_two_browsers_and_novas_brings_no_sign_ins(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        stage_yours();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools/browser".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("browser-switch").is_some(), "the browser's switch draws");
        assert!(vcx.update(|_, cx| browser_on(cx)), "on by default");
        assert_eq!(vcx.update(|_, cx| super::browser_now(cx).word()), "Your Chrome (signed in as you)", "their Chrome is the sample's pick");
        assert!(vcx.debug_bounds("browser-access-detail").is_none() && vcx.debug_bounds("browser-open-chrome").is_none(), "attached: nothing to say");
        let b = vcx.debug_bounds("browser-choice").expect("the select draws");
        vcx.simulate_click(b.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let id = vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).expect("the menu opened");
        let opt = |n: usize| Box::leak(format!("{id}-opt{n}").into_boxed_str()) as &'static str;
        assert!(vcx.debug_bounds(opt(0)).is_some() && vcx.debug_bounds(opt(1)).is_some(), "their Chrome and Nova's");
        assert!(vcx.debug_bounds(opt(2)).is_none(), "and nothing else: no Ask each time");
        vcx.update(nova_kit::overlays::close_all);
        vcx.update(|w, cx| set_browser("Nova's browser", w, cx));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("browser-signins").is_none() && vcx.debug_bounds("browser-signins-bring").is_none(), "Nova's browser: no Sign-ins row");
        stage_yours();
    }

    /// The one line: what the attach waits on while it runs, why Nova's browser is kept when it ended badly, and, while
    /// their Chrome is chosen but not yet attached, what the person does for it, with Open Chrome on the row. Contract
    /// change (the coordinator: "put the 'Turn on remote debugging in Chrome, then click Allow' hint under the picker in
    /// Settings > Browser whenever 'Your Chrome' is picked and not yet attached"): the
    /// hint is the attach's own words, where it said only that remote debugging is off, and a listening Chrome the runs
    /// do not hold yet asks for the Allow.
    #[gpui::test]
    fn the_line_says_what_the_attach_waits_on_or_why_novas_browser_is_kept(cx: &mut gpui::TestAppContext) {
        let chrome = |listening| Yours { name: "Chrome", switch_url: "chrome://inspect/#remote-debugging".into(), listening };
        let now = |choice, listening, attached| Now { choice, available: true, yours: Some(chrome(listening)), attached };
        let idle = Attaching::default();
        assert_eq!(line(&now("yours", true, true), &idle), None, "attached: nothing to say");
        assert_eq!(line(&now("nova", false, false), &idle), None, "Nova's chosen: their switch is theirs");
        assert_eq!(line(&now("yours", false, false), &idle), Some(waiting(&chrome(false))), "chosen, switch off: turn it on, then Allow");
        assert_eq!(line(&now("yours", true, false), &idle).as_deref(), Some("Click Allow in Chrome"), "chosen and listening, not yet attached: the Allow");
        let said = Attaching { busy: false, line: Some("Chrome said no, so Pilots use Nova's browser".into()) };
        assert_eq!(line(&now("nova", true, false), &said), said.line, "how the attach ended wins");
        assert_eq!(waiting(&chrome(true)), "Click Allow in Chrome");
        let off = waiting(&chrome(false));
        if cfg!(target_os = "macos") {
            assert_eq!(off, "Turn on remote debugging in Chrome, then click Allow");
        } else {
            assert_eq!(off, "Paste chrome://inspect/#remote-debugging in Chrome, turn it on, then click Allow");
        }

        cx.update(nova_kit::theme::init);
        stage_waiting();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools/browser".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let drawn = |vcx: &mut gpui::VisualTestContext, at: Attaching| {
            vcx.update(|_, cx| cx.set_global(at));
            vcx.update(|w, _| w.refresh());
            vcx.run_until_parked();
            (vcx.debug_bounds("browser-access-detail").is_some(), vcx.debug_bounds("browser-open-chrome").is_some())
        };
        assert_eq!(drawn(vcx, Attaching { busy: true, line: Some(waiting(&chrome(false))) }), (true, false), "while it waits: the line, no Open Chrome");
        assert_eq!(drawn(vcx, Attaching::default()), (true, true), "switch off: the hint and Open Chrome");
        stage_yours();
        SAMPLE.with(|s| s.borrow_mut().attached = false);
        assert_eq!(drawn(vcx, Attaching::default()), (true, true), "listening, not yet attached: the Allow hint and Open Chrome");
        stage_yours();
        assert_eq!(drawn(vcx, Attaching::default()), (false, false), "control: attached, no line, no action");
    }

    /// The hint's row carries what to do about it (the coordinator: "Add a small 'Open Chrome' action that opens
    /// chrome://inspect/#remote-debugging in their Chrome, and have the row move to connected on its own once Allow is
    /// clicked. Test: the hint row carries the action, and the state flips without a reload"). Contract change: Open
    /// Chrome takes Turn on's place, and a listening Chrome not yet attached carries it too. Its click attaches (on the
    /// person's data `browser_use`, which opens the switch page and waits for the Allow; in the sample the person allows
    /// at once), and the row turns connected in the same window, with no reopen: no hint, no action.
    #[gpui::test]
    fn the_hint_row_opens_chrome_and_turns_connected_on_its_own(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        stage_waiting();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools/browser".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let row = vcx.debug_bounds("browser-access").expect("the Browser row");
        let action = vcx.debug_bounds("browser-open-chrome").expect("Open Chrome is drawn");
        assert!(row.contains(&action.center()), "on the hint's row");
        assert!(vcx.debug_bounds("browser-access-detail").is_some(), "beside the hint");
        vcx.simulate_click(action.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(vcx.update(|_, cx| browser_now(cx).attached), "the person allowed: attached");
        assert!(vcx.debug_bounds("browser-access-detail").is_none() && vcx.debug_bounds("browser-open-chrome").is_none(), "connected in the same window: no hint, no action");
        stage_yours();
    }

    /// Nova 0.2.1: the remote debugging page's address was never shown and could not be copied. Settings >
    /// Browser shares the first run's attach, so its row shows the address too while their Chrome is chosen with its
    /// switch off: selectable, with Copy, which puts it on the clipboard and says Copied. Attached: no address (control).
    #[gpui::test]
    fn the_browser_row_shows_the_switch_address_with_copy(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        stage_waiting();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools/browser".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|w, _| w.refresh());
            vcx.run_until_parked();
            vcx.update(|window, cx| window.draw(cx).clear(cx));
        };
        // The kit records painted runs in debug builds only.
        #[cfg(debug_assertions)]
        vcx.update(|_, cx| nova_kit::selectable::forget_painted(cx));
        draw(vcx);
        let line = vcx.debug_bounds("browser-address").expect("the address shows");
        let card = vcx.debug_bounds("table-Pilot access-top").expect("its card");
        let room = gpui::px(super::super::ui::ROW_PAD - 0.5);
        assert!(line.left() >= card.left() + room && line.right() <= card.right() - room, "inside its card with the rows' inset: {line:?} in {card:?}");
        #[cfg(debug_assertions)]
        {
            let painted = vcx.update(|_, cx| nova_kit::selectable::painted(cx));
            assert!(painted.iter().any(|(k, _)| k.as_ref() == "browser-address"), "selectable: {painted:?}");
        }
        let copy = vcx.debug_bounds("browser-address-copy").expect("Copy beside it");
        vcx.simulate_click(copy.center(), gpui::Modifiers::none());
        draw(vcx);
        assert_eq!(vcx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text())).as_deref(), Some("chrome://inspect/#remote-debugging"));
        assert!(vcx.debug_bounds("browser-address-copied").is_some(), "Copied");
        stage_yours();
        draw(vcx);
        assert!(vcx.debug_bounds("browser-address").is_none(), "control: attached, no address");
    }

    /// Contract change (the coordinator: "Browser should be listed in Settings > Tools as a tool, like the Computer row:
    /// on/off, which browser (your Chrome or Nova's own), and a link to Settings > Browser"; then: "The Browser
    /// row in Settings > Tools > Built in becomes the only way in. Its gear, or a click on the row, opens the Browser
    /// detail as a sub-page of Tools: "Tools > Browser" with a back control"; then: "Make the Built in rows calm
    /// and identical in shape ... Browser row: icon, "Browser", the current choice as meta text ..., its switch, and a
    /// chevron. A row click opens Tools > Browser ... Drop the inline select and the gear"): Tools > Built in's Browser
    /// row is the browser's switch, the same one this page draws (one setting: turning it off there reads off here),
    /// the choice in words, and the way in. A click on the row opens `tools/browser`, headed Tools > Browser, whose Tools
    /// goes back; a click on the row's switch stays on Tools. Its switch lines up with the Computer row's. No sign-ins.
    #[gpui::test]
    fn the_tools_row_opens_the_browser_detail_and_its_crumb_goes_back(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        stage_yours();
        let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        vcx.update(|w, cx| update(w, cx, |s| s.tool_filter = 3));
        vcx.run_until_parked();
        let route = |vcx: &mut gpui::VisualTestContext| vcx.update(|_, cx| nova.read(cx).route.clone());
        let tools = nova_shell::Route::SettingsPage("tools".into());
        let detail = nova_shell::Route::SettingsPage("tools/browser".into());
        let click = |vcx: &mut gpui::VisualTestContext, sel: &'static str| {
            nova_kit::motion::skip_ahead(std::time::Duration::from_millis(400));
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
            vcx.simulate_click(b.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
            vcx.update(|window, cx| window.draw(cx).clear(cx));
        };
        assert!(vcx.debug_bounds("builtin-browser").is_some() && vcx.debug_bounds("builtin-computer").is_some(), "Built in keeps its two rows");
        for sel in ["builtin-browser-switch", "builtin-browser-choice", "builtin-computer-switch"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{sel} on the Built in rows");
        }
        assert!(vcx.debug_bounds("choice-builtin-browser-choice-value").is_none(), "no select on the row: its choice is words");
        assert!(vcx.debug_bounds("builtin-browser-settings").is_none(), "no gear: the row is the way in");
        let (b, c) = (vcx.debug_bounds("builtin-browser-switch").unwrap(), vcx.debug_bounds("builtin-computer-switch").unwrap());
        assert!((b.right() - c.right()).abs() < gpui::px(1.), "one shape: the two switches line up: {b:?} {c:?}");
        assert!(vcx.debug_bounds("builtin-signins-bring").is_none(), "no sign-ins");
        assert!(vcx.update(|_, cx| browser_on(cx)), "on by default");
        let tools_title = vcx.debug_bounds("settings-title").expect("the Tools page's title").size.height;
        click(vcx, "builtin-browser-switch");
        assert!(!vcx.update(|_, cx| browser_on(cx)), "the row's switch is the page's");
        assert_eq!(route(vcx), tools, "control: the switch is not the way in");

        click(vcx, "builtin-browser-choice");
        assert_eq!(route(vcx), detail, "a click on the row opens Tools > Browser");
        assert!(vcx.debug_bounds("browser-switch").is_some() && vcx.debug_bounds("browser-choice").is_some(), "the switch and the picker");
        let (back, title) = (vcx.debug_bounds("browser-back").expect("the way back"), vcx.debug_bounds("settings-title").expect("the page's title"));
        assert!(back.right() <= title.left(), "Tools, then Browser");
        assert_eq!(title.size.height, tools_title, "the crumb is set as every Settings page's title");
        assert_eq!(back.size.height, tools_title, "and so is its Tools");
        click(vcx, "browser-back");
        assert_eq!(route(vcx), tools, "Tools goes back");
        vcx.update(|w, cx| update(w, cx, |s| s.tool_filter = 3));
        vcx.run_until_parked();
        click(vcx, "builtin-browser-title-label");
        assert_eq!(route(vcx), detail, "a click on its name opens it too");
        vcx.update(|w, cx| set_browser_on(true, w, cx));
        assert!(vcx.update(|_, cx| browser_on(cx)));
    }
}
