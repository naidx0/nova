//! nova-probe: timers and drivers around the native app, for docs/redesign/research/PERFORMANCE.md.
//!
//! It mirrors native/app/src/main.rs (same platform, assets, fonts, theme, window options, root view and
//! first-launch check) and adds what the app does not carry, so no native source needs a hook: startup phase
//! marks, an idle window, a walk over every registered page with memory samples, a long-thread scroll and
//! hover driver, and a scene renderer that reuses one window. GPUI's own frame timer is read from stderr:
//! with ZED_MEASUREMENTS=1 every drawn frame prints "frame duration: <d>" (draw plus present, CPU side).
//!
//!   nova-probe startup [--route new|home|automations|factory|settings] [--prewarm-d3d]
//!   nova-probe idle --secs 10 [--route home]
//!   nova-probe walk --cycles 5
//!   nova-probe thread --messages 2000                         (feature chat)
//!   nova-probe shots --out <dir> [--scenes all|101,102] [--shard i/n] [--fresh-window]
//!              [--passes-first 2] [--passes 1] [--encoders 2]  (feature shot)
//! Common: --quiet-window (secondary display, no focus), --report <file> (append the result lines),
//! --no-inactive-cap (GPUI caps unfocused windows at 30 frames a second; this draws as an active window would).
//! Memory is this process's working set and private bytes (K32GetProcessMemoryInfo), in MB of 10^6 bytes.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(feature = "shot")]
mod shots;
#[cfg(feature = "chat")]
mod thread;

use std::io::Write;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui::{px, size, App, AppContext, AsyncApp, Bounds, TitlebarOptions, WindowAppearance, WindowBounds, WindowHandle, WindowOptions};
use nova_kit::units::{WINDOW_H, WINDOW_W};
use nova_kit::{Assets, Mode};
use nova_scenes::{Nova, SceneFlags, SCENES};
use nova_shell::{Chrome, Route};

#[derive(Clone, Debug)]
pub struct Args {
    pub mode: String,
    pub route: String,
    pub quiet: bool,
    pub prewarm_d3d: bool,
    pub secs: f64,
    pub cycles: usize,
    pub messages: usize,
    pub out: Option<String>,
    pub scenes: String,
    pub shard: (usize, usize),
    pub fresh_window: bool,
    pub passes_first: usize,
    pub passes: usize,
    pub encoders: usize,
}

fn parse_args() -> Args {
    let mut a = Args {
        mode: "startup".into(),
        route: "new".into(),
        quiet: false,
        prewarm_d3d: false,
        secs: 10.0,
        cycles: 5,
        messages: 2000,
        out: None,
        scenes: "all".into(),
        shard: (0, 1),
        fresh_window: false,
        passes_first: 2,
        passes: 1,
        encoders: 2,
    };
    let mut it = std::env::args().skip(1).peekable();
    if let Some(m) = it.peek().filter(|s| !s.starts_with("--")).cloned() {
        a.mode = m;
        it.next();
    }
    while let Some(arg) = it.next() {
        let mut val = || it.next().unwrap_or_default();
        match arg.as_str() {
            "--route" => a.route = val(),
            "--quiet-window" => a.quiet = true,
            "--prewarm-d3d" => a.prewarm_d3d = true,
            "--secs" => a.secs = val().parse().unwrap_or(10.0),
            "--cycles" => a.cycles = val().parse().unwrap_or(5),
            "--messages" => a.messages = val().parse().unwrap_or(2000),
            "--out" => a.out = Some(val()),
            "--scenes" => a.scenes = val(),
            "--shard" => {
                let v = val();
                let mut p = v.split('/').map(|s| s.parse::<usize>().unwrap_or(0));
                a.shard = (p.next().unwrap_or(0), p.next().unwrap_or(1).max(1));
            }
            "--fresh-window" => a.fresh_window = true,
            "--passes-first" => a.passes_first = val().parse().unwrap_or(2),
            "--passes" => a.passes = val().parse().unwrap_or(1),
            "--encoders" => a.encoders = val().parse().unwrap_or(2),
            "--no-inactive-cap" => {
                let _ = NO_INACTIVE_CAP.set(true);
            }
            "--report" => {
                let _ = REPORT.set(val());
            }
            other => eprintln!("ignoring unknown argument {other}"),
        }
    }
    a
}

static REPORT: OnceLock<String> = OnceLock::new();
static NO_INACTIVE_CAP: OnceLock<bool> = OnceLock::new();

/// One result line: stdout, stderr (so it interleaves with GPUI's frame lines) and the report file.
pub fn emit(line: impl AsRef<str>) {
    let line = line.as_ref();
    println!("{line}");
    eprintln!("probe: {line}");
    if let Some(path) = REPORT.get() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// A marker in the stderr stream, between GPUI's "frame duration" lines.
pub fn mark(name: &str) {
    eprintln!("probe-mark: {name}");
}

#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCountersEx {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_usage: usize,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> isize;
    fn K32GetProcessMemoryInfo(process: isize, counters: *mut ProcessMemoryCountersEx, cb: u32) -> i32;
}

/// (working set, private bytes) of this process in MB (10^6 bytes), as Win32_Process reports them.
pub fn mem() -> (f64, f64) {
    let mut c = ProcessMemoryCountersEx { cb: std::mem::size_of::<ProcessMemoryCountersEx>() as u32, ..Default::default() };
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    if ok == 0 {
        return (f64::NAN, f64::NAN);
    }
    (c.working_set_size as f64 / 1e6, c.private_usage as f64 / 1e6)
}

pub fn mem_line(label: &str) -> String {
    let (ws, pv) = mem();
    format!("mem {label}: ws_mb={ws:.1} private_mb={pv:.1}")
}

/// Milliseconds since this process was created, so the figure includes the loader (as the app's).
fn ms_since_process_start() -> f64 {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let (mut c, mut e, mut k, mut us) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        if GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut us).is_ok() {
            let now = GetSystemTimePreciseAsFileTime();
            let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
            return t(now).saturating_sub(t(c)) as f64 / 10_000.0;
        }
    }
    f64::NAN
}

/// Creates a D3D11 device on a background thread and keeps it, so the GPU driver is loaded and initialised
/// while the main thread builds the platform (OLE, DirectWrite). Returns the thread's own duration.
fn prewarm_d3d() -> std::thread::JoinHandle<f64> {
    std::thread::spawn(|| {
        let t = Instant::now();
        #[cfg(windows)]
        unsafe {
            use windows::Win32::Foundation::HMODULE;
            use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
            use windows::Win32::Graphics::Direct3D11::{D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION};
            let mut device = None;
            let _ = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            );
            // Kept for the life of the process: releasing the last device can unload the driver again.
            std::mem::forget(device);
        }
        t.elapsed().as_secs_f64() * 1000.0
    })
}

pub fn quiet_display(cx: &App) -> Option<gpui::DisplayId> {
    let primary = cx.primary_display().map(|d| d.id());
    cx.displays().into_iter().map(|d| d.id()).find(|id| Some(*id) != primary)
}

/// native/app/src/main.rs `window_options`, unchanged unless --no-inactive-cap.
pub fn window_options(bounds: Bounds<gpui::Pixels>, display: Option<gpui::DisplayId>, focus: bool) -> WindowOptions {
    let defaults = WindowOptions::default();
    let inactive_frame_interval = if NO_INACTIVE_CAP.get().copied().unwrap_or(false) { None } else { defaults.inactive_frame_interval };
    WindowOptions {
        inactive_frame_interval,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Sequence".into()),
            appears_transparent: true,
            traffic_light_position: Some(nova_shell::chrome::traffic_light_position()),
        }),
        window_min_size: Some(size(px(720.), px(480.))),
        display_id: display,
        focus,
        show: true,
        ..Default::default()
    }
}

fn mode_for(a: WindowAppearance) -> Mode {
    match a {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Mode::Dark,
        _ => Mode::Light,
    }
}

pub fn route_named(name: &str) -> Route {
    match name {
        "home" => Route::Home,
        "automations" => Route::Automations,
        "factory" => Route::Factory,
        "settings" => Route::Settings,
        "tokens" => Route::Tokens,
        _ => Route::NewThread,
    }
}

pub async fn sleep(cx: &AsyncApp, ms: u64) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

fn quit_after(cx: &mut App, secs: f64) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs_f64(secs)).await;
        let _ = cx.update(|cx| cx.quit());
    })
    .detach();
}

fn main() {
    let at_main = ms_since_process_start();
    let args = parse_args();
    let entered = Instant::now();
    let since = move || entered.elapsed().as_secs_f64() * 1000.0;
    let prewarm = args.prewarm_d3d.then(prewarm_d3d);

    let app = gpui_platform::application().with_assets(Assets);
    let t_platform = since();
    app.run(move |cx: &mut App| {
        let t_run = since();
        nova_kit::typeface::register(cx);
        let t_fonts = since();
        nova_kit::theme::init(cx);
        let t_theme = since();

        #[cfg(feature = "shot")]
        if args.mode == "shots" {
            shots::run(&args, cx);
            return;
        }

        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let display = if args.quiet { quiet_display(cx) } else { None };
        let bounds = Bounds::centered(display, size(px(WINDOW_W), px(WINDOW_H)), cx);
        let route = route_named(&args.route);
        let marks = std::rc::Rc::new(std::cell::Cell::new((0.0f64, 0.0f64)));
        let m2 = marks.clone();
        let handle: WindowHandle<Nova> = cx
            .open_window(window_options(bounds, display, !args.quiet), move |window, cx| {
                let t_window = since();
                nova_kit::theme::set_mode(mode_for(window.appearance()), cx);
                let view = cx.new(|_| Nova::new(route, Chrome::native()));
                nova_scenes::pages::foundations::first_launch(&view, cx);
                m2.set((t_window, since()));
                view
            })
            .expect("open window");
        let t_open = since();

        match args.mode.as_str() {
            "startup" => {
                let (t_window, t_view) = marks.get();
                handle
                    .update(cx, move |_, window, _| {
                        window.on_next_frame(move |_, _| {
                            let t_frame = since();
                            let pre = prewarm.map(|h| h.join().unwrap_or(f64::NAN));
                            emit(format!(
                                "startup first_frame_ms_since_process_start={:.1} main_at={at_main:.1} phases_since_main_ms: platform={t_platform:.1} run={t_run:.1} fonts={t_fonts:.1} theme={t_theme:.1} window={t_window:.1} view={t_view:.1} open_returned={t_open:.1} next_frame={t_frame:.1}{}",
                                ms_since_process_start(),
                                pre.map(|p| format!(" prewarm_thread_ms={p:.1}")).unwrap_or_default()
                            ));
                        });
                    })
                    .ok();
                quit_after(cx, args.secs.min(3.0));
            }
            "idle" => {
                let secs = args.secs;
                cx.spawn(async move |cx| {
                    sleep(cx, 3000).await;
                    emit(mem_line("idle+3s"));
                    mark("idle-begin");
                    sleep(cx, (secs * 1000.0) as u64).await;
                    mark("idle-end");
                    emit(mem_line(&format!("idle+{:.0}s", 3.0 + secs)));
                    let _ = cx.update(|cx| cx.quit());
                })
                .detach();
            }
            "walk" => walk(handle, args.cycles, cx),
            #[cfg(feature = "chat")]
            "thread" => thread::run(handle, &args, cx),
            other => {
                eprintln!("unknown mode {other}");
                cx.quit();
            }
        }
    });
}

/// Opens every registered page (each scene's route and flags), returns to Home, and samples memory after each
/// cycle. Growth from cycle 2 on is a leak; cycle 1 is caches warming (glyphs, SVG sprites, page state).
fn walk(handle: WindowHandle<Nova>, cycles: usize, cx: &mut App) {
    let mut seen = Vec::new();
    let pages: Vec<(&'static str, fn() -> Route, SceneFlags)> = SCENES
        .iter()
        .filter(|s| {
            let new = !seen.contains(&s.id);
            seen.push(s.id);
            new
        })
        .map(|s| (s.id, s.route, s.flags))
        .collect();
    cx.spawn(async move |cx| {
        sleep(cx, 3000).await;
        emit(format!("walk pages={} cycles={cycles}", pages.len()));
        emit(mem_line("home-start"));
        for cycle in 1..=cycles {
            let t = Instant::now();
            for (_, route, flags) in &pages {
                let _ = handle.update(cx, |v, _, cx| {
                    v.route = route();
                    v.flags = *flags;
                    cx.notify();
                });
                sleep(cx, 120).await;
            }
            let _ = handle.update(cx, |v, _, cx| {
                v.route = Route::Home;
                v.flags = SceneFlags::default();
                cx.notify();
            });
            let walk_ms = t.elapsed().as_secs_f64() * 1000.0;
            sleep(cx, 2000).await;
            emit(format!("{} walk_ms={walk_ms:.0}", mem_line(&format!("home-after-cycle-{cycle}"))));
        }
        let _ = cx.update(|cx| cx.quit());
    })
    .detach();
}
