//! Offscreen scene renders at 2x through GPUI's own `Window::render_to_image` (DirectX on Windows:
//! draw into the render target, copy to a staging texture, read back).
//!
//! Every scene renders from a clean state: `--scenes` runs each variant in its own child process
//! (`--scene <id> --theme .. --chrome .. --shot ..`), so nothing one scene leaves behind (an open
//! popover in the App-wide overlay layer, a page's state global, a thread-local preset) can reach
//! the next. `--jobs N` renders N at a time (default 4).
//!
//! A scale-1 display has no 2x surface and Windows clamps windows taller than the screen, so the
//! kit's zoom draws every CSS pixel as `2 / scale` logical pixels and the canvas is cut into
//! window-sized tiles that are stitched here. Tiles butt on whole device pixels (offsets are whole
//! multiples of the tile size), so there is no resampling at the seams.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{point, px, size, App, AppContext, Bounds, KeyDownEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Point, Pixels, TextRenderingMode, Window, WindowHandle};
use nova_kit::units::{set_zoom, WINDOW_H, WINDOW_W};
use nova_kit::{motion, Mode, Theme};
use nova_scenes::{find, pages::foundations::stages, registry::variant_id, Nova, Scene, SCENES};
use nova_shell::Chrome;

use crate::{quiet_display, window_options, Args};

/// The signed-in person every scene draws (sidebar footer, authorship).
pub const SCENE_PERSON: &str = "Jordan Lee";

struct Job {
    scene: &'static Scene,
    mode: Mode,
    chrome: Chrome,
    out: PathBuf,
}

/// Every id `--scene` and `--scenes` take: the numbered scenes and the `i-*` stage ids.
fn known_ids() -> String {
    SCENES.iter().chain(stages::STAGES.iter()).map(|s| s.id).collect::<Vec<_>>().join(", ")
}

fn jobs(args: &Args) -> Result<Vec<Job>, String> {
    if let Some(id) = &args.scene {
        let scene = find(id).ok_or_else(|| format!("no scene {id}; known: {}", known_ids()))?;
        let out = args.shot.clone().ok_or("--scene needs --shot <out.png>")?;
        return Ok(vec![Job { scene, mode: args.theme.unwrap_or(Mode::Light), chrome: args.chrome.unwrap_or(Chrome::Mac), out: out.into() }]);
    }
    let which = args.scenes.clone().unwrap_or_default();
    // `--scenes` resolves ids the way `--scene` does, so `i-*` stage ids render too; an id
    // that resolves to nothing fails loudly instead of silently rendering zero jobs.
    let mut scenes: Vec<&'static Scene> = Vec::new();
    if which == "all" {
        scenes.extend(SCENES.iter());
    } else {
        let mut seen = std::collections::HashSet::new();
        for id in which.split(',').map(str::trim).filter(|id| !id.is_empty()) {
            if seen.insert(id) {
                scenes.push(find(id).ok_or_else(|| format!("no scene {id}; known: {}", known_ids()))?);
            }
        }
    }
    if scenes.is_empty() {
        return Err("--scenes needs scene ids or 'all'".into());
    }
    let dir = PathBuf::from(args.out.clone().ok_or("--scenes needs --out <dir>")?);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut v = Vec::new();
    for scene in scenes {
        for &(mode, chrome) in scene.variants {
            if args.theme.is_some_and(|m| m != mode) || args.chrome.is_some_and(|c| c != chrome) {
                continue;
            }
            v.push(Job { scene, mode, chrome, out: dir.join(format!("{}.png", variant_id(scene, mode, chrome))) });
        }
    }
    Ok(v)
}

fn mode_arg(m: Mode) -> &'static str {
    match m {
        Mode::Light => "light",
        Mode::Dark => "dark",
    }
}

fn chrome_arg(c: Chrome) -> &'static str {
    match c {
        Chrome::Mac => "mac",
        Chrome::Win => "win",
    }
}

/// The child command that renders one job alone.
fn child_args(job: &Job) -> Vec<String> {
    vec![
        "--scene".into(),
        job.scene.id.into(),
        "--theme".into(),
        mode_arg(job.mode).into(),
        "--chrome".into(),
        chrome_arg(job.chrome).into(),
        "--shot".into(),
        job.out.display().to_string(),
    ]
}

/// `--scenes`: renders every job in a child process of its own, `args.jobs` at a time, before any
/// GPUI app starts in this process. Exits non-zero when any render failed.
pub fn run_isolated(args: &Args) -> ! {
    let jobs = match jobs(args) {
        Ok(j) => j,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("cannot find this program to start renders: {e}");
            std::process::exit(2);
        }
    };
    let width = args.jobs.unwrap_or(4).clamp(1, 8).min(jobs.len().max(1));
    let next = AtomicUsize::new(0);
    let failed: Mutex<Vec<String>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..width {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(job) = jobs.get(i) else { break };
                let status = Command::new(&exe).args(child_args(job)).status();
                if !matches!(status, Ok(st) if st.success()) {
                    let why = match status {
                        Ok(st) => format!("exit {:?}", st.code()),
                        Err(e) => e.to_string(),
                    };
                    eprintln!("{}: render failed ({why})", job.out.display());
                    failed.lock().unwrap_or_else(|e| e.into_inner()).push(job.out.display().to_string());
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap_or_else(|e| e.into_inner());
    if failed.is_empty() {
        std::process::exit(0);
    }
    eprintln!("{} of {} renders failed", failed.len(), jobs.len());
    std::process::exit(1);
}

/// `--scene <id> --shot <out>`: one render in this process.
pub fn run(args: &Args, cx: &mut App) {
    let jobs = match jobs(args) {
        Ok(j) => j,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    // Renders never depend on who runs them: a neutral signed-in person, the reference's clock and
    // none of the person's local UI settings.
    nova_kit::platform::set_me(Some(SCENE_PERSON));
    // SEQUENCE_SHOT_PERSON=<name>: another signed-in person (a long name in the footer). SEQUENCE_SHOT_SIDEBAR_W=<css px>:
    // the sidebar dragged to that width.
    if let Ok(name) = std::env::var("SEQUENCE_SHOT_PERSON") {
        nova_kit::platform::set_me(Some(&name));
    }
    if let Some(w) = std::env::var("SEQUENCE_SHOT_SIDEBAR_W").ok().and_then(|v| v.trim().parse::<f32>().ok()) {
        nova_kit::units::set_sidebar_w(w);
    }
    nova_scenes::pages::foundations::settings::isolate();
    // SEQUENCE_SHOT_PANE_SHARE=0.25: the person dragged the code pane to that share before: the shot reads it from the
    // settings file in SEQUENCE_DATA (which must be a throwaway folder), as the app does when it starts again.
    if let Ok(share) = std::env::var("SEQUENCE_SHOT_PANE_SHARE") {
        nova_scenes::pages::foundations::settings::enable();
        nova_scenes::pages::foundations::settings::set(nova_scenes::pages::surfaces::PANE_SHARE_KEY, share.trim());
        // The store on, an unsaved theme follows the system: the render keeps the theme it was asked for.
        let word = if args.theme == Some(Mode::Dark) { "dark" } else { "light" };
        nova_scenes::pages::foundations::settings::set("settings.theme", word);
    }
    // SEQUENCE_SHOT_FAKES=<provider>|none: the shot draws the back end's own data (the repo's fake CLIs, a throwaway
    // folder) in place of scene samples, for evidence of a real-data page (1034). `none` is the clean machine; a provider
    // is signed in through the fake CLI's own login, then probed before the first frame.
    if let Ok(kind) = std::env::var("SEQUENCE_SHOT_FAKES") {
        prepare_fakes(&kind, cx);
        // 230s and 330r-330e: what they open is seeded in that throwaway store.
        for job in &jobs {
            nova_scenes::chat::r4_scene::prepare(job.scene.id, cx);
            nova_scenes::chat::gb_scene::prepare(job.scene.id, cx);
        }
    }
    // 616w-616o draw a thread from another computer on a back end of their own (two computers' stores), in any shot run.
    for job in &jobs {
        nova_scenes::chat::live_scene::prepare(job.scene.id, cx);
    }
    // The clock is frozen, so anything a scene opens on the overlay layer is drawn at rest.
    nova_kit::overlays::settle(cx);
    nova_kit::platform::set_clock_24(Some(false));
    // Fixed clock: hover tweens rest, the shimmer band sits mid-word, spinners hold one angle.
    motion::set_virtual_now(Some(Instant::now() + Duration::from_millis(560)));
    // The reference is a grey-scale 2x render; ClearType colour fringes would read as texture.
    cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
    let mut code = 0;
    for job in &jobs {
        let t0 = Instant::now();
        match capture(job, cx) {
            Ok((w, h, tiles)) => println!("wrote {} ({w}x{h}, {tiles} tiles, {:.0} ms)", job.out.display(), t0.elapsed().as_secs_f64() * 1000.0),
            Err(e) => {
                eprintln!("{}: {e:#}", job.out.display());
                code = 1;
            }
        }
    }
    cx.quit();
    if code != 0 {
        std::process::exit(code);
    }
}

/// Where the pointer sits while a scene draws: parked off-window so no shot carries a stray hover
/// (#389 — factory shots showed a hover over the model picker); a named hover scene
/// (`stages::hover`) places it deliberately, in scene CSS px plus the tile's canvas offset.
fn pointer(scene: &Scene, offset: Point<Pixels>) -> Point<Pixels> {
    match stages::hover(scene.id) {
        Some((x, y)) => {
            let z = nova_kit::units::zoom();
            point(px(x * z + f32::from(offset.x)), px(y * z + f32::from(offset.y)))
        }
        None => point(px(-1.), px(-1.)),
    }
}

/// SEQUENCE_SHOT_WIDTH=<css px> renders every scene at that width (the audit's 1100 and 520 passes).
fn width_override(v: Option<&str>) -> Option<f32> {
    v.and_then(|s| s.trim().parse::<f32>().ok()).filter(|w| *w >= 320.0)
}

/// SEQUENCE_SHOT_TILE=<w>x<h> draws in tiles of that many px, no larger than the window's (the tile check draws a scene
/// in quarter tiles: a tile drawn unlike its neighbours moves with the tile edges).
fn tile_override(v: Option<&str>) -> Option<(f32, f32)> {
    let (w, h) = v?.trim().split_once('x')?;
    let (w, h) = (w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?);
    (w >= 100.0 && h >= 100.0 && w <= WINDOW_W && h <= WINDOW_H).then_some((w, h))
}

/// SEQUENCE_SHOT_TEXT=small|default|large renders every scene at that text size (Small and Large are looked at, not
/// only tested).
fn text_override(v: Option<&str>) -> Option<nova_kit::typeface::TextSize> {
    v.and_then(|s| nova_kit::typeface::TextSize::parse(s.trim()))
}

/// `SEQUENCE_SHOT_FAKES`'s account: every value but `none` names the provider one signed-in account is on.
fn shot_account_kind(v: Option<&str>) -> Option<&str> {
    match v.map(str::trim) {
        None | Some("") | Some("none") => None,
        Some(kind) => Some(kind),
    }
}

/// A fake back end's first minute, before the first frame: the clean machine (`none`) has the CLIs but no account;
/// a provider value has its account signed in through the fake CLI's own login, then the status and limits probes have run.
fn prepare_fakes(kind: &str, cx: &mut App) {
    let booted = nova_data::testing::boot_fakes("shot");
    // A CLI with no account reads its own default home. In this one-purpose shot process that home is the boot's
    // throwaway one, never the person's.
    std::env::set_var("HOME", &booted.paths.home);
    std::env::set_var("USERPROFILE", &booted.paths.home);
    nova_data::install(booted, cx);
    let Some(api) = nova_data::api(cx) else { return };
    if let Some(kind) = shot_account_kind(Some(kind)) {
        if api.accounts_add(kind, "Work", nova_data::seq_shell::accounts::NewAccount::CliSignIn).is_ok() {
            let before = nova_scenes::pages::settings::clis::probe(&api);
            if let Some(cli) = before.iter().find(|c| c.kind == kind) {
                if kind == "claude" {
                    std::env::set_var("FAKE_LOGIN_PLAN", r#"{"email":"dev@example.com","subscriptionType":"max","rateLimitTier":"max20x"}"#);
                }
                let _ = nova_scenes::pages::settings::clis::sign_in(cli);
                std::env::remove_var("FAKE_LOGIN_PLAN");
            }
        }
        if let Ok(rx) = api.accounts_read_plans() {
            let _ = nova_data::seq_shell::rt::block_on(async { rx.recv().await });
        }
    }
    let (rows, auths) = nova_scenes::pages::settings::clis::probe_auth(&api);
    nova_scenes::pages::settings::clis::set_with_auth(cx, rows, auths);
    if let Some(kind) = shot_account_kind(Some(kind)) {
        let _ = api.provider_status_check_one(kind);
    }
    if shot_account_kind(Some(kind)).is_some() {
        let _ = api.limits_probe_wait();
    }
}

/// The real Usage evidence scene draws the probe the fake back end just finished, before its first frame.
fn prepare_real_usage(scene: &Scene, cx: &mut App) {
    if scene.id != "402l" {
        return;
    }
    let Some(api) = nova_data::api(cx) else { return };
    use nova_scenes::pages::home::{HomeState, Tab, UsageView};
    let _ = nova_scenes::pages::home::state(cx);
    let inputs = nova_scenes::pages::foundations::usage_corner::plan_inputs(cx);
    let plans = nova_scenes::pages::foundations::usage_corner::read_entries(&api, inputs);
    let limits = api.account_limits().unwrap_or_default();
    let s = cx.global_mut::<HomeState>();
    s.tab = Tab::Usage;
    s.usage_view = UsageView::Limits;
    s.real = true;
    s.plans = plans;
    s.limits = limits;
    s.usage_loaded = true;
}

fn width_of(scene: &Scene) -> f32 {
    width_override(std::env::var("SEQUENCE_SHOT_WIDTH").ok().as_deref()).unwrap_or(scene.width)
}

fn canvas_of(scene: &Scene) -> gpui::Size<Pixels> {
    size(nova_kit::units::u(width_of(scene)), nova_kit::units::u(scene.height))
}

/// Frames drawn before the first tile is kept (see `capture`).
const SETTLE_FRAMES: u32 = 2;

/// SEQUENCE_SHOT_SEAM=1 draws the first tile this many px off, a seam on purpose: the tile check's control must find it,
/// whatever the scene draws in its first frames (scripts/pr-shots.mjs `seam`).
const PLANTED_SEAM: f32 = 16.0;

/// How far tile (`tx`, `ty`) is drawn off: [`PLANTED_SEAM`] for the first tile when a seam is asked for, else none.
fn planted_shift(tx: u32, ty: u32, asked: Option<&str>) -> f32 {
    if tx == 0 && ty == 0 && asked.is_some_and(|v| v.trim() == "1") {
        PLANTED_SEAM
    } else {
        0.0
    }
}

fn capture(job: &Job, cx: &mut App) -> anyhow::Result<(u32, u32, usize)> {
    cx.set_global(Theme::for_mode(job.mode));
    if let Some(text) = text_override(std::env::var("SEQUENCE_SHOT_TEXT").ok().as_deref()) {
        nova_kit::theme::set_text_size(text, cx);
    }
    // SEQUENCE_SHOT_PICTURE=1: your face is the sample picture wherever it draws.
    if std::env::var_os("SEQUENCE_SHOT_PICTURE").is_some() {
        nova_scenes::pages::settings::picture::show_sample();
    }
    let tile = size(px(WINDOW_W), px(WINDOW_H));
    let display = quiet_display(cx);
    let bounds = Bounds::centered(display, tile, cx);
    let (scene, chrome) = (job.scene, job.chrome);
    let handle: WindowHandle<Nova> = cx.open_window(window_options(bounds, display, false), |_, cx| {
        cx.new(|_| {
            let mut v = Nova::new((scene.route)(), chrome);
            v.flags = scene.flags;
            // SEQUENCE_SHOT_PILL=claude,antigravity: the footer pill on only these of the sample's providers.
            if let Ok(keep) = std::env::var("SEQUENCE_SHOT_PILL") {
                let keep: Vec<&str> = keep.split(',').map(str::trim).collect();
                let all = nova_scenes::pages::foundations::usage_corner::marks(&nova_scenes::pages::foundations::usage_corner::sample_providers());
                v.set_footer_usage(all.into_iter().filter(|m| keep.contains(&m.logo.as_ref())).collect());
            }
            v.settings_sheet = true;
            // The frame drawn as the window opens already has the scene's width (CSS px, at zoom 1 until the scale is
            // known): Settings names the page it shows by the width (#613), so a frame at the tile's would stick.
            v.canvas = Some(canvas_of(scene));
            v
        })
    })?;
    prepare_real_usage(scene, cx);
    let scale = handle.update(cx, |_, w, _| w.scale_factor())?;
    set_zoom(2.0 / scale);
    let (cw, ch) = ((width_of(scene) * 2.0).round() as u32, (scene.height * 2.0).round() as u32);
    handle.update(cx, |v, _, _| v.canvas = Some(canvas_of(scene)))?;
    let (tile_w, tile_h) = tile_override(std::env::var("SEQUENCE_SHOT_TILE").ok().as_deref()).unwrap_or((WINDOW_W, WINDOW_H));
    let (tw, th) = ((tile_w * scale).round() as u32, (tile_h * scale).round() as u32);
    let (nx, ny) = (cw.div_ceil(tw), ch.div_ceil(th));
    // A chat's list, anchored to its end, settles over the first frames it draws: the first tile drew it unsettled,
    // shifted from its neighbours (a seam). These frames settle the view before any tile is kept.
    // SEQUENCE_SHOT_SETTLE=0: none.
    let settle = std::env::var("SEQUENCE_SHOT_SETTLE").ok().and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(SETTLE_FRAMES);
    for _ in 0..settle {
        handle.update(cx, |v, window, cx| {
            window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: pointer(scene, v.offset), pressed_button: None, modifiers: Modifiers::default() }), cx);
        })?;
        cx.update_window(handle.into(), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })?;
    }
    let mut canvas = image::RgbaImage::new(cw, ch);
    for ty in 0..ny {
        for tx in 0..nx {
            let plant = planted_shift(tx, ty, std::env::var("SEQUENCE_SHOT_SEAM").ok().as_deref());
            handle.update(cx, |v, _, _| v.offset = point(px(-(tx as f32) * tile_w), px(-(ty as f32) * tile_h - plant)))?;
            // Two passes (`stages::passes`): the first lays out and loads SVGs and keyed state, the second draws settled.
            let mut img = None;
            for pass in 0..stages::passes(scene.id) {
                // Park (or place) the pointer in the same update as the draw: a real OS move can
                // only land between updates, never between this and the hit test.
                handle.update(cx, |v, window, cx| {
                    window.dispatch_event(
                        PlatformInput::MouseMove(MouseMoveEvent { position: pointer(scene, v.offset), pressed_button: None, modifiers: Modifiers::default() }),
                        cx,
                    );
                    if stages::scrolls_nav_to_end(scene.id) {
                        nova_scenes::pages::settings::nav_scroll(cx).scroll_to_bottom();
                    }
                    // SEQUENCE_SHOT_SIDEBAR_END=1: the sidebar's list wheeled to its end, so a shot shows its last row.
                    if let Some(list) = std::env::var_os("SEQUENCE_SHOT_SIDEBAR_END").and(window.debug_bounds("sidebar-scroll")) {
                        let delta = gpui::ScrollDelta::Pixels(point(px(0.), px(-20000.)));
                        window.dispatch_event(PlatformInput::Scroll(gpui::ScrollEvent { position: list.center(), delta, ..Default::default() }), cx);
                    }
                    // SEQUENCE_SHOT_CHART_RISE=0.3: the usage charts held at that share of their rise (the animation's frames).
                    if let Some(share) = std::env::var("SEQUENCE_SHOT_CHART_RISE").ok().and_then(|v| v.parse::<f32>().ok()) {
                        nova_scenes::pages::home::freeze_rise(share, cx);
                    }
                    // SEQUENCE_SHOT_USAGE_POPOVER=1: the profile's usage popover open over its pill.
                    if let Some(ring) = std::env::var_os("SEQUENCE_SHOT_USAGE_POPOVER").filter(|_| pass == 0).and(window.debug_bounds("sb-usage-btn")) {
                        let at = nova_kit::overlays::place::Rect { x: f32::from(ring.left()), y: f32::from(ring.top()), w: f32::from(ring.size.width), h: f32::from(ring.size.height) };
                        nova_scenes::pages::foundations::usage_corner::open(at, window, cx);
                    }
                    // SEQUENCE_SHOT_USAGE_REFRESHING=1: a limits refresh running, held there (the popover's and Usage's
                    // refresh turn).
                    if std::env::var_os("SEQUENCE_SHOT_USAGE_REFRESHING").is_some() && pass == 0 {
                        nova_scenes::pages::foundations::usage_corner::hold_refresh(cx);
                    }
                    // SEQUENCE_SHOT_PICTURE_POPOVER=1: your picture's picker open over your face in the sidebar's foot.
                    if let Some(face) = std::env::var_os("SEQUENCE_SHOT_PICTURE_POPOVER").filter(|_| pass == 0).and(window.debug_bounds("profile-mark")) {
                        let at = nova_kit::overlays::place::Rect { x: f32::from(face.left()), y: f32::from(face.top()), w: f32::from(face.size.width), h: f32::from(face.size.height) };
                        nova_scenes::pages::foundations::picture_corner::open(at, window, cx);
                    }
                })?;
                // The focus, then a key nothing takes, so the ring shows as it does from the keyboard (outside the root
                // view's update: the key reaches its handlers).
                // SEQUENCE_SHOT_DECK_SWIPE=<ms>: Home's top Needs you card approved, drawn that many ms into its swipe.
                if let Some(ms) = std::env::var("SEQUENCE_SHOT_DECK_SWIPE").ok().and_then(|v| v.parse::<u64>().ok()).filter(|_| pass == 1) {
                    cx.update_window(handle.into(), |_, window, cx| deck_swipe(ms, window, cx))?;
                }
                // SEQUENCE_SHOT_RUN_FOLD=<ms>: 201lv's live run ends, drawn that many ms into its fold.
                if let Some(ms) = std::env::var("SEQUENCE_SHOT_RUN_FOLD").ok().and_then(|v| v.parse::<u64>().ok()).filter(|_| pass == 1) {
                    cx.update_window(handle.into(), |_, window, cx| run_fold(ms, window, cx))?;
                }
                if stages::focuses_back_link(scene.id) {
                    cx.update_window(handle.into(), |_, window, cx| {
                        window.focus(&nova_shell::back_link(cx), cx);
                        let key = Keystroke { modifiers: Modifiers::default(), key: "f19".into(), key_char: None };
                        window.dispatch_event(PlatformInput::KeyDown(KeyDownEvent { keystroke: key, is_held: false, prefer_character_input: false }), cx);
                    })?;
                }
                img = Some(cx.update_window(handle.into(), |_, window, cx| {
                    window.refresh();
                    let arena = window.draw(cx);
                    arena.clear(cx);
                    window.render_to_image()
                })??);
            }
            let img = img.expect("rendered");
            let (x0, y0) = (tx * tw, ty * th);
            let (w, h) = ((cw - x0).min(img.width()), (ch - y0).min(img.height()));
            let part = image::imageops::crop_imm(&img, 0, 0, w, h).to_image();
            image::imageops::replace(&mut canvas, &part, x0 as i64, y0 as i64);
        }
    }
    let rgb = image::DynamicImage::ImageRgba8(canvas).to_rgb8();
    save(&rgb, &job.out)?;
    handle.update(cx, |_, w, _| w.remove_window())?;
    set_zoom(1.0);
    Ok((cw, ch, (nx * ny) as usize))
}

/// The deck's swipe `ms` in: the clock runs past every motion already going, the top card's face is clicked (which
/// focuses the deck) and Y approves it; the frame is then drawn `ms` later.
fn deck_swipe(ms: u64, window: &mut Window, cx: &mut App) {
    let Some(face) = window.debug_bounds("home-deck-face") else { return };
    motion::set_rest(false);
    let base = motion::now() + motion::SETTLE_PAST;
    motion::set_virtual_now(Some(base));
    let (position, modifiers) = (face.center(), Modifiers::default());
    window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position, modifiers, click_count: 1, first_mouse: false }), cx);
    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, modifiers, click_count: 1 }), cx);
    window.draw(cx).clear(cx);
    let key = Keystroke { modifiers, key: "y".into(), key_char: Some("y".into()) };
    window.dispatch_event(PlatformInput::KeyDown(KeyDownEvent { keystroke: key, is_held: false, prefer_character_input: false }), cx);
    motion::set_virtual_now(Some(base + Duration::from_millis(ms)));
}

/// The live run's fold `ms` in: the clock runs past every motion already going, the run ends, and the frame is drawn
/// `ms` later.
fn run_fold(ms: u64, window: &mut Window, cx: &mut App) {
    motion::set_rest(false);
    let base = motion::now() + motion::SETTLE_PAST;
    motion::set_virtual_now(Some(base));
    window.refresh();
    window.draw(cx).clear(cx);
    nova_scenes::chat::end_staged_run(cx);
    window.refresh();
    window.draw(cx).clear(cx);
    motion::set_virtual_now(Some(base + Duration::from_millis(ms)));
}

fn save(img: &image::RgbImage, out: &Path) -> anyhow::Result<()> {
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    img.save(out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_run_one_child_per_variant() {
        let args = Args { scenes: Some("013,206".into()), out: Some(std::env::temp_dir().join("seq-shot-args").display().to_string()), ..Default::default() };
        let js = jobs(&args).expect("jobs");
        assert!(js.len() >= 2, "013 and 206 have variants");
        for j in &js {
            let a = child_args(j);
            assert_eq!(&a[0..2], &["--scene".to_string(), j.scene.id.to_string()]);
            assert!(a.contains(&"--shot".to_string()) && a.last().unwrap().ends_with(".png"), "{a:?}");
        }
    }

    #[test]
    fn shot_fakes_none_is_the_clean_machine() {
        assert_eq!(shot_account_kind(Some("none")), None);
        assert_eq!(shot_account_kind(Some(" claude ")), Some("claude"));
        assert_eq!(shot_account_kind(None), None);
    }

    #[test]
    fn shot_width_override_takes_a_sane_css_width_only() {
        assert_eq!(width_override(Some("1100")), Some(1100.0));
        assert_eq!(width_override(Some(" 520 ")), Some(520.0));
        assert_eq!(width_override(Some("100")), None);
        assert_eq!(width_override(Some("wide")), None);
        assert_eq!(width_override(None), None);
    }

    #[test]
    fn a_planted_seam_moves_the_first_tile_only_and_only_when_asked() {
        assert_eq!(planted_shift(0, 0, Some("1")), PLANTED_SEAM);
        assert_eq!(planted_shift(1, 0, Some("1")), 0.0);
        assert_eq!(planted_shift(0, 1, Some("1")), 0.0);
        assert_eq!(planted_shift(0, 0, None), 0.0);
        assert_eq!(planted_shift(0, 0, Some("0")), 0.0);
    }

    #[test]
    fn shot_tile_override_takes_a_tile_the_window_holds_only() {
        assert_eq!(tile_override(Some("702x432")), Some((702.0, 432.0)));
        assert_eq!(tile_override(Some(&format!(" {WINDOW_W}x{WINDOW_H} "))), Some((WINDOW_W, WINDOW_H)));
        assert_eq!(tile_override(Some(&format!("{}x432", WINDOW_W + 1.0))), None, "wider than the window");
        assert_eq!(tile_override(Some("50x50")), None);
        assert_eq!(tile_override(Some("702")), None);
        assert_eq!(tile_override(None), None);
    }

    #[test]
    fn shot_text_override_takes_the_three_sizes_only() {
        use nova_kit::typeface::TextSize;
        assert_eq!(text_override(Some("small")), Some(TextSize::Small));
        assert_eq!(text_override(Some(" Large ")), Some(TextSize::Large));
        assert_eq!(text_override(Some("default")), Some(TextSize::Default));
        assert_eq!(text_override(Some("huge")), None);
        assert_eq!(text_override(None), None);
    }

    #[test]
    fn shots_park_the_pointer_unless_the_scene_names_a_hover() {
        let s = |id: &str| find(id).unwrap_or_else(|| panic!("{id}"));
        for id in ["102", "104o", "b10b"] {
            let p = pointer(s(id), point(px(0.), px(0.)));
            assert!(f32::from(p.x) < 0. && f32::from(p.y) < 0., "{id} renders with no pointer hover");
        }
        // The named hover scene keeps a pointer (over the doc chip, far from the model picker).
        let p = pointer(s("i-card-hover"), point(px(0.), px(0.)));
        assert!(f32::from(p.x) > 0. && f32::from(p.y) > 0.);
    }

    #[test]
    fn scenes_accept_stage_ids_and_reject_unknown() {
        let args = |ids: &str| Args { scenes: Some(ids.into()), out: Some(std::env::temp_dir().join("seq-shot-stage-ids").display().to_string()), ..Default::default() };
        let js = jobs(&args("i-thread-menu")).expect("stage id resolves");
        assert_eq!(js.len(), 2, "i-thread-menu renders its light and dark mac variants");
        assert!(js.iter().all(|j| j.scene.id == "i-thread-menu"));
        let js = jobs(&args("013,i-thread-menu")).expect("mixed ids resolve");
        assert!(js.iter().any(|j| j.scene.id == "013") && js.iter().any(|j| j.scene.id == "i-thread-menu"));
        let err = jobs(&args("i-thread-menu,nope")).err().expect("an unknown id must fail loudly");
        assert!(err.contains("nope") && err.contains("i-onboarding-install"), "{err}");
        assert!(jobs(&args(" , ")).is_err(), "an empty id list must fail loudly");
    }
}
