//! 601 General: Startup and Updates (app-update-1: seq_shell::update). The look of the app (mode, signal, text size,
//! the sidebar and motion) is Settings, Appearance; its controls live here and are drawn there.

use gpui::{div, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix, Button, ButtonKind, Segmented};
use gpui::prelude::FluentBuilder;
use nova_kit::controls::focus::KeyRing;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};

use super::state::{ui, update};
use super::ui::{app_setting, app_switch, column, gap, line, meta, row, open_section};
use nova_data::seq_shell::update::{Release, UpdateState};

/// Accent swatches (601): blue, green, purple, orange, black.
/// The signal choices (Good Company BRAND 2): sky (default), peach, grass, tangerine, or none (ink). Never purple.
pub const ACCENTS: [u32; 5] = [0x7cc4ff, 0xffb894, 0x3fc27a, 0xff9a4d, 0x141414];
/// The "none" signal: the ink of the mode on screen (near black by day, near white by night), so it never sinks into
/// the ground. It is stored as this value and drawn as the theme's first text colour.
pub const INK_SIGNAL: u32 = 0x141414;

/// Accent (just the colour and the circles): one plain colour circle per
/// accent, no text; the picked one sits in a ring.
pub const ACCENT_DOT: f32 = 20.0;

pub(crate) fn accent_ctl(window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let at = ui(cx).accent;
    let mut dots = div().flex().items_center().gap(u(10.));
    for (i, hex) in ACCENTS.into_iter().enumerate() {
        let picked = i == at;
        let sel: SharedString = format!("accent-{i}").into();
        let hs = hover_state(ElementId::Name(sel.clone()), window, cx);
        let h = hover_mix(&hs, window, cx);
        dots = dots.child(
            div()
                .id(ElementId::Name(sel.clone()))
                .debug_selector({ let sel = sel.clone(); move || sel.to_string() })
                .cursor_pointer()
                .size(u(ACCENT_DOT + 8.))
                .rounded_full()
                .bg(mix(gpui::transparent_black(), t.hover, h * 0.6))
                .flex()
                .items_center()
                .justify_center()
                .border(u(2.))
                .border_color(if picked { t.text1 } else { gpui::transparent_black() })
                .on_hover(fade_listener(hs))
                .map(|d| KeyRing::new(&ElementId::Name(sel.clone()), None, window, cx).on(d, (ACCENT_DOT + 8.) / 2., u(2.), &t))
                .on_click(move |_, w, cx| {
                    super::state::persist("settings.accent", &super::state::accent_hex(i));
                    update(w, cx, |s| s.accent = i);
                    super::state::save_accent(i, cx);
                })
                // A full hairline ring on every swatch (audit r9): the ink dot otherwise vanishes on
                // the dark card — its fill is the same #141416.
                .child(div().size(u(ACCENT_DOT)).rounded_full().bg(if hex == INK_SIGNAL { t.text1 } else { gpui::Hsla::from(gpui::rgb(hex)) }).border(nova_kit::units::hair(1.)).border_color(t.text3.opacity(0.6)))
        );
    }
    dots
}

/// Theme (Nov 23, after Reason's Overview): three tiles across the page's column, each a skeleton of the app painted
/// in that theme's own tokens (sidebar rows, two message lines, the composer), System split light and dark; the picked
/// tile sits in a thin ink ring, its word under it. The tiles share the column's width; their height is fixed.
pub const THEME_TILE_H: f32 = 120.0;
/// The gap between two tiles.
pub const THEME_TILE_GAP: f32 = 16.0;

/// The skeleton's miniature metrics, at about a fifth of the app's size: a bar's height and its round, the selected
/// row's inset, the composer pill's height. They sit on the grid's smallest steps (2, 8).
const SK_BAR: f32 = 5.0;
const SK_BAR_R: f32 = 2.5;
const SK_PICK_INSET: f32 = 2.0;
const SK_PILL: f32 = 14.0;
const SK_SIDE_TOP: f32 = 14.0;
const SK_PILL_BOTTOM: f32 = 10.0;
const SK_GAP: f32 = 8.0;
const SK_PAD: f32 = 10.0;
/// The main pane sits a step further in than the sidebar strip.
const SK_MAIN_TOP: f32 = SK_SIDE_TOP + 4.0;
const SK_MAIN_PAD: f32 = SK_PAD + 4.0;
/// The tile's corner less its 1 px border gives the face its corner. GPUI's overflow clip is a rectangle, so the
/// skeleton's own halves carry this corner (the unselected cards read square).
const THEME_CARD_R: f32 = 12.0;
/// The tile is its border and the face: no padding between them, or the face floats in blank space.
const THEME_CARD_BORDER: f32 = 1.0;
/// How far a tile's focus ring draws outside the tile; its card keeps this much more room.
pub const THEME_RING_OUT: f32 = 2.0;
pub const SK_FACE_R: f32 = THEME_CARD_R - THEME_CARD_BORDER;

/// A skeleton of the app in `t`'s tokens, filling its box: widths are shares of the box, so a tile of any width draws it.
fn skeleton(t: &nova_kit::Theme) -> Div {
    use gpui::relative;
    let bar = |share: f32, c: gpui::Hsla| div().h(u(SK_BAR)).w(relative(share)).rounded(u(SK_BAR_R)).bg(c);
    let side = div()
        .w(relative(0.28))
        .h_full()
        .flex_none()
        .rounded_l(u(SK_FACE_R))
        .bg(t.sidebar)
        .border_r(u(1.))
        .border_color(t.hairline)
        .pt(u(SK_SIDE_TOP))
        .px(u(SK_PAD))
        .flex()
        .flex_col()
        .gap(u(SK_GAP))
        .child(bar(0.8, t.text3.opacity(0.7)))
        .child(div().rounded(u(3.)).bg(t.selected).p(u(SK_PICK_INSET)).child(bar(0.85, t.text2.opacity(0.8))))
        .child(bar(0.75, t.text3.opacity(0.5)))
        .child(bar(0.6, t.text3.opacity(0.5)));
    let main = div()
        .flex_1()
        .h_full()
        .rounded_r(u(SK_FACE_R))
        .bg(t.bg)
        .pt(u(SK_MAIN_TOP))
        .px(u(SK_MAIN_PAD))
        .flex()
        .flex_col()
        .gap(u(SK_GAP))
        .child(bar(0.55, t.text1.opacity(0.75)))
        .child(bar(0.7, t.text3.opacity(0.6)))
        .child(bar(0.45, t.text3.opacity(0.6)))
        .child(div().flex_1())
        .child(div().mb(u(SK_PILL_BOTTOM)).h(u(SK_PILL)).rounded_full().bg(t.composer).border(u(1.)).border_color(t.border_card));
    div().size_full().flex().overflow_hidden().child(side).child(main)
}

pub(super) fn theme_tiles(window: &mut Window, cx: &mut App) -> Div {
    use crate::pages::foundations::settings::{choose_theme, theme_choice, ThemeChoice};
    use gpui::relative;
    let t = cx.theme().clone();
    let current = theme_choice(cx);
    let (light, dark) = (nova_kit::Theme::light(), nova_kit::Theme::dark());
    let mut tiles = div().debug_selector(|| "theme-row".into()).w_full().flex().gap(u(THEME_TILE_GAP));
    for (i, choice) in ThemeChoice::ALL.into_iter().enumerate() {
        let picked = choice == current;
        let sel: SharedString = format!("theme-card-{i}").into();
        let hs = hover_state(ElementId::Name(sel.clone()), window, cx);
        let h = hover_mix(&hs, window, cx);
        let face = match choice {
            ThemeChoice::Light => skeleton(&light),
            ThemeChoice::Dark => skeleton(&dark),
            // System: the light half and the dark half side by side, each a half of one whole skeleton.
            ThemeChoice::System => div()
                .size_full()
                .flex()
                .child(div().w(relative(0.5)).h_full().overflow_hidden().child(div().w(relative(2.)).h_full().child(skeleton(&light))))
                .child(div().w(relative(0.5)).h_full().overflow_hidden().child(div().w(relative(2.)).h_full().ml(relative(-1.)).child(skeleton(&dark)))),
        };
        let card = div()
            .id(ElementId::Name(sel.clone()))
            .debug_selector({ let sel = sel.clone(); move || sel.to_string() })
            .cursor_pointer()
            .w_full()
            .h(u(THEME_TILE_H))
            .rounded(u(THEME_CARD_R))
            // Picked is a thin ink ring, not a heavy border (audit r3).
            .border(u(THEME_CARD_BORDER))
            .border_color(if picked { t.text1 } else { mix(t.border_card, t.border_strong, h) })
            .on_hover(fade_listener(hs))
            .map(|d| KeyRing::new(&ElementId::Name(sel.clone()), None, window, cx).on(d, THEME_CARD_R, u(THEME_RING_OUT), &t))
            .on_click(move |_, w, cx| {
                choose_theme(choice, w, cx);
                if let Some(e) = super::state::save(super::data::MAIN, "theme", super::data::Val::Text(choice.word().into()), cx) {
                    eprintln!("could not save the theme: {e}");
                }
                w.refresh();
            })
            .child(div().size_full().rounded(u(SK_FACE_R)).overflow_hidden().child(face));
        let word = label(choice.word(), Role::SECONDARY, if picked { t.text1 } else { t.text2 }).debug_selector({ let w = format!("theme-word-{i}"); move || w.clone() });
        tiles = tiles.child(div().flex_1().min_w_0().flex().flex_col().items_center().gap(u(nova_kit::units::sp_3)).child(card).child(word));
    }
    tiles
}

/// Text size: saved like any device choice, and the UI type rescales at once (kit typeface scale, through the theme).
pub(super) fn text_size(cx: &mut App) -> Segmented {
    const SIZES: [&str; 3] = ["Small", "Default", "Large"];
    let cur = ui(cx).store.get(super::data::MAIN, "text_size").text();
    let at = SIZES.iter().position(|s| *s == cur.as_ref() as &str).unwrap_or(1);
    Segmented::view("text-size", SIZES, at).glide(72.).on_change(|i, w, cx| {
        let v = SIZES[i.min(2)].to_string();
        nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::parse(&v).unwrap_or_default(), cx);
        super::state::set_app("text_size", super::data::Val::Text(v.into()), w, cx);
    })
}

/// The key "Rows per section" is kept under, and its words: 3, 5, 10 or all (BRAND 10 and 18).
pub const ROWS_KEY: &str = "settings.rows_per_section";
const ROWS_WORDS: [&str; 4] = ["3", "5", "10", "All"];

/// The rows a sidebar section shows before "See all", as the person set it (5 until they choose).
pub fn rows_per_section() -> usize {
    let kept = crate::pages::foundations::settings::get(ROWS_KEY);
    let at = kept.as_deref().and_then(|k| ROWS_WORDS.iter().position(|w| w.eq_ignore_ascii_case(k))).unwrap_or(1);
    nova_shell::sidebar::ROWS_CHOICES[at]
}

pub(super) fn rows_ctl(_cx: &mut App) -> Segmented {
    let at = nova_shell::sidebar::ROWS_CHOICES.iter().position(|n| *n == rows_per_section()).unwrap_or(1);
    Segmented::view("rows-per-section", ROWS_WORDS, at).glide(48.).on_change(|i, w, _| {
        super::state::persist(ROWS_KEY, ROWS_WORDS[i.min(3)]);
        w.refresh();
    })
}

pub fn page(arg: &str, window: &mut Window, cx: &mut App) -> Div {
    let startup = open_section("Startup", None, cx)
        // Start at login (543) moved here from Profile (1037); the default sandbox lives on Devices' Where Pilots run.
        .child(line("start-login", "Start at login", app_switch("start_at_login", cx), false).flush())
        .child(line("restore", "Restore last thread", app_switch("restore_last", cx), false).flush())
        .child(line("language", "Language", app_setting("language", cx), true).flush());
    // T3 Code's Confirmations (MIT, T3 Tools Inc.): the sidebar's Delete and Archive ask first when these are on (#2068).
    let confirm = open_section("Confirmations", None, cx)
        .child(line("c-delete", "Confirm thread deletion", app_switch(crate::pages::foundations::sidebar_menu::CONFIRM_DELETE, cx), false).flush().sub("Ask before deleting a thread and its chat history"))
        .child(line("c-archive", "Confirm thread archiving", app_switch(crate::pages::foundations::sidebar_menu::CONFIRM_ARCHIVE, cx), true).flush().sub("Ask before a thread is archived"));
    let _ = window;
    // The rail's System group is gone (T3 Code keeps one General page): Import's first card, with a row to the rest of
    // Import (the agents' histories and a file), then Advanced's cards.
    let more = row("import-more", "Past sessions and files").flush().role(Role::BODY).right(Button::icon_only("import-more-open", "chevron-right").on_click(super::go("import"))).last(true);
    let setup = super::account::import_cards_with("", Some(more.into_any_element()), window, cx).into_iter().next();
    let more: Vec<Div> = setup.into_iter().chain(super::system::advanced_cards(cx)).collect();
    column("General", None, cx)
        .child(super::ui::lead(startup))
        .child(gap(super::ui::CARD_GAP, confirm))
        .child(gap(super::ui::CARD_GAP, updates_card(arg, cx)))
        .children(more.into_iter().map(|c| gap(super::ui::CARD_GAP, c)))
}

/// The card's first line for a state.
pub fn update_title(s: &UpdateState) -> String {
    match s {
        UpdateState::UpToDate { current } => format!("Nova {current}, up to date"),
        UpdateState::Available { release, .. } => format!("{} is available", release.version),
        UpdateState::Downloading { release, .. } => format!("Downloading {}", release.version),
        UpdateState::Ready { release, .. } => format!("{} is ready", release.version),
        UpdateState::Refused => nova_data::seq_shell::update::REFUSED.into(),
    }
}

/// The app's version: the native workspace's, as the bundle and `sequence --version` say it (seq-shell's is not the app's).
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The automatic check's switch (on until the person turns it off), the version its alert last showed, and when a
/// check last answered (unix seconds); all kept on this device.
pub const AUTO_KEY: &str = "updates.auto_check";
pub const ALERTED_KEY: &str = "updates.alerted";
pub const CHECKED_KEY: &str = "updates.checked_at";

/// Whether the automatic check runs.
pub fn auto_on() -> bool {
    crate::pages::foundations::settings::flag(AUTO_KEY, true)
}

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// "Checked just now", "Checked 5m ago": when a check last answered.
pub fn checked_words(at: i64, now: i64) -> String {
    match ((now - at).max(0) / 60) as u32 {
        0 => "Checked just now".into(),
        m => format!("Checked {}", nova_kit::platform::ago(m)),
    }
}

/// The scenes' feed result (`general/update-available`, `general/update-ready`): no feed is read there.
pub(crate) fn sample_release() -> Release {
    Release {
        version: "0.3.0".into(),
        notes: "Nova updates itself from Settings.\nFaster start on a large store.".into(),
        url: String::new(),
        sha256: String::new(),
        size: 48_000_000,
    }
}

fn sample(arg: &str) -> Option<UpdateState> {
    let cur = APP_VERSION.to_string();
    let release = sample_release();
    match arg {
        "update-available" | "update-picker" => Some(UpdateState::from_check(&cur, Some(release))),
        "update-downloading" => Some(UpdateState::Downloading { release, done: 18_000_000, total: 48_000_000 }),
        "update-ready" => Some(UpdateState::Ready { release, path: String::new() }),
        "update-refused" => Some(UpdateState::Refused),
        _ => None,
    }
}

/// The scenes' release list: the sample above the running version, the running one, and the one before.
fn sample_releases() -> Vec<Release> {
    let older = Release { version: "0.1.9".into(), ..sample_release() };
    let running = Release { version: APP_VERSION.into(), ..sample_release() };
    vec![sample_release(), running, older]
}

fn set_update(state: Option<UpdateState>, line: Option<String>, cx: &mut App) {
    let ui = cx.global_mut::<super::state::Ui>();
    ui.update = state;
    ui.update_line = line.map(SharedString::from);
    cx.refresh_windows();
}

/// A check's answer: the release list, when it answered, and the card's state, unless a download is under way. A refusal
/// wins over that too (the check itself withdrew an update already staged), and closes the way back to an older version.
fn apply_checked(c: nova_data::seq_shell::update::Checked, cx: &mut App) {
    super::state::ensure(cx);
    let at = now_secs();
    super::state::persist(CHECKED_KEY, &at.to_string());
    let state = UpdateState::from_checked(APP_VERSION, &c);
    let ui = cx.global_mut::<super::state::Ui>();
    ui.update_releases = c.releases;
    ui.update_checked = Some(at);
    ui.update_refusal = None;
    if state == UpdateState::Refused {
        ui.update_back = None;
    }
    if state == UpdateState::Refused || !matches!(ui.update, Some(UpdateState::Downloading { .. } | UpdateState::Ready { .. })) {
        ui.update = Some(state);
        ui.update_line = None;
    }
    cx.refresh_windows();
}

/// The automatic check's answer: applied, and one alert for a version above the last one alerted.
pub(crate) fn auto_checked(c: nova_data::seq_shell::update::Checked, cx: &mut App) {
    let newer = c.newer.clone();
    apply_checked(c, cx);
    if let Some(r) = newer {
        alert_once(r, cx);
    }
}

fn check_now(w: &mut Window, cx: &mut App) {
    if ui(cx).real.is_none() {
        return update(w, cx, |s| {
            s.update = sample("update-available");
            s.update_releases = sample_releases();
            s.update_checked = Some(now_secs());
        });
    }
    update(w, cx, |s| s.update_line = Some("Checking".into()));
    let (tx, rx) = nova_data::async_channel::bounded(1);
    drop(nova_data::seq_shell::rt::spawn(async move {
        let _ = tx.send(nova_data::seq_shell::Api::update_check(APP_VERSION.into()).await).await;
    }));
    cx.spawn(async move |cx| {
        if let Ok(found) = rx.recv().await {
            cx.update(|cx| match found {
                Ok(c) => apply_checked(c, cx),
                Err(e) => set_update(None, Some(e), cx),
            });
        }
    })
    .detach();
}

/// The automatic check (app only): [`STARTUP_DELAY`] after launch, then every [`POLL_EVERY`], as T3 Code's desktop
/// updater does; off while the switch is off, quiet when the feed does not answer. A version above the last one alerted
/// shows one alert bottom right.
///
/// [`STARTUP_DELAY`]: nova_data::seq_shell::update::STARTUP_DELAY
/// [`POLL_EVERY`]: nova_data::seq_shell::update::POLL_EVERY
pub fn at_launch(cx: &mut App) {
    use nova_data::seq_shell::update as up;
    super::state::ensure(cx);
    let kept = crate::pages::foundations::settings::get(CHECKED_KEY).and_then(|s| s.parse::<i64>().ok());
    cx.global_mut::<super::state::Ui>().update_checked = kept;
    start_refusal(&nova_data::seq_shell::live::data_dir(), cx);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(up::STARTUP_DELAY).await;
        loop {
            let on = auto_on();
            let (tx, rx) = nova_data::async_channel::bounded(1);
            drop(nova_data::seq_shell::rt::spawn_blocking(move || {
                let _ = tx.try_send(up::auto_check(on, &up::feed_url(), APP_VERSION, &nova_data::seq_shell::live::data_dir()));
            }));
            match rx.recv().await {
                Ok(Ok(Some(c))) => cx.update(|cx| auto_checked(c, cx)),
                Ok(Err(e)) => eprintln!("update check: {e}"),
                _ => {}
            }
            cx.background_executor().timer(up::POLL_EVERY).await;
        }
    })
    .detach();
}

/// The update this start refused (`update::refused`): the card says it under its title until a check answers; drawn
/// once, the next start says nothing.
pub(crate) fn start_refusal(data_dir: &std::path::Path, cx: &mut App) {
    let Some(words) = nova_data::seq_shell::update::refused::kept(data_dir) else { return };
    cx.global_mut::<super::state::Ui>().update_refusal = Some((Some(data_dir.to_path_buf()), words.into()));
}

/// The alert, once per version: "Nova 0.x.y is available", Update and Later.
fn alert_once(r: Release, cx: &mut App) {
    let seen = crate::pages::foundations::settings::get(ALERTED_KEY);
    if !nova_data::seq_shell::update::should_alert(&r.version, seen.as_deref()) {
        return;
    }
    super::state::persist(ALERTED_KEY, &r.version);
    nova_kit::overlays::toast(alert(r), cx);
}

/// The alert's toast: it stays until Update or Later (Later is the next version's alert).
pub fn alert(r: Release) -> nova_kit::overlays::Toast {
    let text = format!("Nova {} is available", r.version);
    nova_kit::overlays::Toast::info(text).ttl(None).later("Later", |_, _| {}).action("Update", None, move |_, cx| start_download(r.clone(), true, cx))
}

fn download(release: Release, _w: &mut Window, cx: &mut App) {
    start_download(release, false, cx)
}

/// Downloads, checks and stages `release`; the card shows its progress, then Restart now. `toast`: say so bottom right
/// when it is ready (the download began from the alert, away from Settings).
fn start_download(release: Release, toast: bool, cx: &mut App) {
    super::state::ensure(cx);
    if ui(cx).real.is_none() {
        return set_update(Some(UpdateState::Ready { release, path: String::new() }), None, cx);
    }
    let total = release.size;
    set_update(Some(UpdateState::Downloading { release: release.clone(), done: 0, total }), None, cx);
    let (tx, rx) = nova_data::async_channel::unbounded::<Result<UpdateState, String>>();
    let step = tx.clone();
    let r = release.clone();
    drop(nova_data::seq_shell::rt::spawn_blocking(move || {
        let data = nova_data::seq_shell::live::data_dir();
        let got = nova_data::seq_shell::update::download(&r, &data, &mut |done, total| {
            let _ = step.try_send(Ok(UpdateState::Downloading { release: r.clone(), done, total }));
        });
        let staged = got.and_then(|p| {
            let path = p.to_string_lossy().into_owned();
            nova_data::seq_shell::Api::update_restart_later(path.clone()).map(|_| path)
        });
        let _ = tx.try_send(staged.map(|path| UpdateState::Ready { release: r.clone(), path }));
    }));
    cx.spawn(async move |cx| {
        while let Ok(s) = rx.recv().await {
            cx.update(|cx| match s {
                _ if ui(cx).update == Some(UpdateState::Refused) => {}
                Err(e) if e == nova_data::seq_shell::update::REFUSED => set_update(Some(UpdateState::Refused), None, cx),
                Ok(s) => {
                    if let (true, UpdateState::Ready { release, path }) = (toast, &s) {
                        let path = path.clone();
                        nova_kit::overlays::toast(nova_kit::overlays::Toast::done(format!("Nova {} is ready", release.version)).ttl(None).action("Restart now", None, move |_, cx| restart_now(path.clone(), cx)), cx);
                    }
                    set_update(Some(s), None, cx)
                }
                Err(e) => set_update(Some(UpdateState::from_check(APP_VERSION, Some(release.clone()))), Some(e), cx),
            });
        }
    })
    .detach();
}

/// Restart now: the staged release goes in as Nova starts again.
fn restart_now(path: String, cx: &mut App) {
    if ui(cx).real.is_none() {
        return;
    }
    match nova_data::seq_shell::Api::update_restart_now(path) {
        Ok(()) => cx.quit(),
        Err(e) => set_update(ui(cx).update.clone(), Some(e), cx),
    }
}

/// A pick in the version list: a newer one downloads at once; an older one asks first, in place.
pub(crate) fn pick_version(v: SharedString, w: &mut Window, cx: &mut App) {
    if v.as_ref() == APP_VERSION {
        return update(w, cx, |s| s.update_back = None);
    }
    let Some(r) = ui(cx).update_releases.iter().find(|r| r.version == v.as_ref()).cloned() else { return };
    if nova_data::seq_shell::update::cmp_versions(&r.version, APP_VERSION) == std::cmp::Ordering::Less {
        return update(w, cx, |s| s.update_back = Some(r));
    }
    update(w, cx, |s| s.update_back = None);
    download(r, w, cx);
}

/// The version list's words: every release newest first, the running version among them.
pub fn version_options(releases: &[Release]) -> Vec<SharedString> {
    let mut vs: Vec<String> = releases.iter().map(|r| r.version.clone()).collect();
    if !vs.iter().any(|v| v == APP_VERSION) {
        vs.push(APP_VERSION.into());
    }
    nova_data::sequence_core::sort::by(&mut vs, &|a, b| nova_data::seq_shell::update::cmp_versions(b, a));
    vs.into_iter().map(SharedString::from).collect()
}

/// The progress bar the Usage page's Top Pilots draw: a 3 px track, the done part filled.
fn bar(done: u64, total: u64, cx: &App) -> Div {
    let t = cx.theme();
    let share = if total == 0 { 0.0 } else { (done as f32 / total as f32).clamp(0.0, 1.0) };
    div().debug_selector(|| "update-progress".into()).w(u(160.)).h(u(3.)).rounded(u(nova_kit::units::radius::PILL)).bg(t.fill).child(div().w(u(160. * share)).h_full().rounded(u(nova_kit::units::radius::PILL)).bg(t.text1))
}

/// The Updates card's title: the feed result's, else "Nova <the app's version>".
pub fn version_title(state: Option<&UpdateState>) -> String {
    state.map(update_title).unwrap_or_else(|| format!("Nova {APP_VERSION}"))
}

/// Updates: the state ("Nova 0.x.y, up to date", "0.x.z is available" with its notes folded) and its one control
/// (Check now, Update, the progress bar, Restart now), when it last checked, the version list (an older pick asks in
/// place), and the automatic check's switch.
pub fn updates_card(arg: &str, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let scene = ui(cx).real.is_none();
    let state = ui(cx).update.clone().or_else(|| sample(arg));
    let releases = if ui(cx).update_releases.is_empty() && scene && sample(arg).is_some() { sample_releases() } else { ui(cx).update_releases.clone() };
    let checked = ui(cx).update_checked.or_else(|| (scene && sample(arg).is_some()).then(|| now_secs() - 5 * 60));
    let back = ui(cx).update_back.clone();
    let notes_open = ui(cx).update_notes;
    let note_line = ui(cx).update_line.clone();
    let start_refused = ui(cx).update_refusal.as_ref().map(|(_, w)| w.clone()).or_else(|| (scene && arg == "update-start-refused").then(|| nova_data::seq_shell::update::BUSY.into()));
    let title = version_title(state.as_ref());
    let refused = state == Some(UpdateState::Refused);
    let (sel, control, action): (&'static str, &'static str, gpui::AnyElement) = match state.clone() {
        None | Some(UpdateState::UpToDate { .. } | UpdateState::Refused) => (if refused { "update-refused" } else { "update-up-to-date" }, "check-updates", Button::setting("check-updates", "Check now", ButtonKind::Secondary).on_click(|_, w, cx| check_now(w, cx)).into_any_element()),
        Some(UpdateState::Available { release, .. }) => ("update-available", "update-download", Button::setting("update-download", "Update", ButtonKind::Secondary).on_click(move |_, w, cx| download(release.clone(), w, cx)).into_any_element()),
        Some(UpdateState::Downloading { done, total, .. }) => ("update-downloading", "update-progress-row", bar(done, total, cx).into_any_element()),
        Some(UpdateState::Ready { path, .. }) => ("update-ready", "update-restart", Button::setting("update-restart", "Restart now", ButtonKind::Primary).on_click(move |_, _, cx| restart_now(path.clone(), cx)).into_any_element()),
    };
    let notes = match &state {
        Some(UpdateState::Available { release, .. }) if !release.notes.trim().is_empty() => Some(release.notes.clone()),
        _ => None,
    };
    let mut status = row("update-status", title).flush().right(div().debug_selector(move || sel.into()).child(div().debug_selector(move || control.into()).child(action)));
    if let Some(at) = checked.filter(|_| !refused && start_refused.is_none()) {
        status = status.sub(checked_words(at, now_secs()));
    }
    let mut card = open_section("Updates", None, cx).child(status);
    // A start's refusal, whole on its own line under the title: never cut.
    if let Some(words) = start_refused {
        card = card.child(div().debug_selector(|| "update-start-refused".into()).w_full().min_w_0().px(u(nova_kit::units::sp_8)).pb(u(nova_kit::units::sp_6)).child(meta(words, cx).w_full().min_w_0().whitespace_normal()));
        if let Some(dir) = cx.global_mut::<super::state::Ui>().update_refusal.as_mut().and_then(|(d, _)| d.take()) {
            nova_data::seq_shell::update::refused::clear(&dir);
        }
    }
    if let Some(n) = notes {
        let fold = Button::new("update-notes", ButtonKind::Text).label(if notes_open { "Hide notes" } else { "Notes" }).on_click(|_, w, cx| update(w, cx, |s| s.update_notes = !s.update_notes));
        card = card.child(row("update-notes-row", "What is new").flush().right(div().debug_selector(|| "update-notes".into()).child(fold)));
        if notes_open {
            let mut body = div().debug_selector(|| "update-notes-body".into()).px(u(16.)).py(u(12.)).flex().flex_col().gap(u(4.));
            for (i, l) in n.lines().filter(|l| !l.trim().is_empty()).enumerate() {
                body = body.child(div().id(ElementId::Name(format!("update-note-{i}").into())).child(label(l.to_string(), Role::SECONDARY, t.text2)));
            }
            card = card.child(body);
        }
    }
    let picker = super::ui::choice_of("update-version", APP_VERSION, version_options(&releases)).on_pick(pick_version);
    card = card.child(line("update-version", "Version", div().debug_selector(|| "update-version".into()).child(picker), false).flush());
    if let Some(r) = back {
        let words = format!("Go back to {}?", r.version);
        let go = Button::setting("update-back-go", "Go back", ButtonKind::Secondary).on_click(move |_, w, cx| {
            let r = r.clone();
            update(w, cx, |s| s.update_back = None);
            download(r, w, cx);
        });
        card = card.child(line("update-back", words, div().debug_selector(|| "update-back".into()).child(go), false).flush());
    }
    let on = auto_on();
    let auto = nova_kit::controls::Toggle::new("update-auto", on).on_change(|on, w, _| {
        super::state::persist(AUTO_KEY, if on { "true" } else { "false" });
        w.refresh();
    });
    card = card.child(line("update-auto", "Check automatically", div().debug_selector(|| "update-auto".into()).child(auto), note_line.is_none()).flush());
    if let Some(l) = note_line {
        card = card.child(div().debug_selector(|| "update-line".into()).px(u(16.)).py(u(12.)).child(meta(l, cx)));
    }
    card
}
