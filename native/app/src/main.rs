//! `sequence`: the native Sequence Nova app.
//!
//! With no flags it opens the window on the 101 empty state (New thread). Scene flags render the
//! reference screens offscreen at 2x and exit (needs `--features shot`):
//!   --scene <id> [--theme light|dark] [--chrome mac|win] --shot <out.png>
//!   --scenes all|<id,id> --out <dir> [--jobs N]   every variant a reference PNG exists for, each
//!                                                  in its own process (N at a time, default 4)
//! `--scene <id>` alone opens the app window on that screen (live, any build).
//! `--background` starts with no window (Start at login's Run value): peers and routines still run.
//! Measurement flags: --startup-report, --exit-after <secs>, --quiet-window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(feature = "shot")]
mod shot;
// macOS only; the tests also run its menu checks on Windows.
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod mac;
mod crash;
mod place;
mod script;

use std::time::{Duration, Instant};

use gpui::{px, size, App, AppContext, Bounds, TitlebarOptions, WindowAppearance, WindowBounds, WindowOptions};
use nova_kit::units::{WINDOW_H, WINDOW_W};
use nova_kit::{Assets, Mode};
use nova_scenes::Nova;
use nova_shell::Chrome;

#[derive(Default)]
pub struct Args {
    pub scene: Option<String>,
    pub scenes: Option<String>,
    pub theme: Option<Mode>,
    pub chrome: Option<Chrome>,
    pub shot: Option<String>,
    pub out: Option<String>,
    pub startup_report: bool,
    pub bench_ui: bool,
    pub exit_after: Option<f64>,
    pub quiet_window: bool,
    /// `--background`: the app's work runs with no window (Start at login, 543).
    pub background: bool,
    /// `--scenes`: renders at a time, each in its own process.
    pub jobs: Option<usize>,
}

fn parse_args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--scene" => a.scene = it.next(),
            "--scenes" => a.scenes = it.next(),
            "--theme" => a.theme = it.next().and_then(|s| match s.as_str() { "dark" => Some(Mode::Dark), "light" => Some(Mode::Light), _ => None }),
            "--chrome" => a.chrome = it.next().as_deref().and_then(Chrome::parse),
            "--shot" => a.shot = it.next(),
            "--out" => a.out = it.next(),
            "--startup-report" => a.startup_report = true,
            "--bench-ui" => a.bench_ui = true,
            "--exit-after" => a.exit_after = it.next().and_then(|s| s.parse().ok()),
            "--quiet-window" => a.quiet_window = true,
            "--background" => a.background = true,
            "--jobs" => a.jobs = it.next().and_then(|s| s.parse().ok()),
            "--version" => {
                println!("{}", version_line(option_env!("NOVA_BUILD_COMMIT")));
                std::process::exit(0);
            }
            "--help" | "-h" => {
                print!("{HELP}");
                std::process::exit(0);
            }
            other => eprintln!("ignoring unknown argument {other}"),
        }
    }
    a
}

/// `--help`: the flags and the variables a run reads.
const HELP: &str = "\
Nova: the desktop app.

Usage: sequence [flags]

  --version             print the version and the commit it was built from
  --help, -h            print this
  --background          run the app's work with no window (Start at login)
  --quiet-window        open the window without taking focus
  --exit-after <s>      quit after that many seconds
  --startup-report      print the startup phases on the first frame
  --scene <id>          show one scene (a build with --features catalog)
  --scenes <ids>        render many scenes, one process each (--features shot)
  --shot <png>          render the scene to that file (--features shot)
  --out <dir>           where --scenes writes
  --jobs <n>            renders at a time for --scenes
  --theme light|dark    the scene's theme
  --chrome <state>      stage the person's Chrome for a scene
  --bench-ui            the UI benchmark (--features bench-ui)

Variables:
  SEQUENCE_DEBUG_PROFILE <folder>  a throwaway profile: store, data and secrets in that folder. A debug build opens
                                   no other profile, so it refuses to start without it (scenes and SEQUENCE_EMPTY=1
                                   read no profile)
  SEQUENCE_DATA <folder>           where seqd's data lives
  SEQUENCE_EMPTY=1                 open with no data at all
";

/// Why this run may not start: a debug build that would open a real profile with no `SEQUENCE_DEBUG_PROFILE` folder
/// named. A bare run of a dev build opened the person's own profile and upgraded its store; a debug build opens only
/// a throwaway one. A release build, a scene and an empty run start as before.
fn debug_refusal(debug: bool, real: bool, profile: Option<&std::ffi::OsStr>) -> Option<&'static str> {
    (debug && real && profile.is_none_or(|p| p.is_empty())).then_some(
        "This is a debug build of Nova, which opens only a throwaway profile: set SEQUENCE_DEBUG_PROFILE to a folder (see --help).",
    )
}

/// `--version`: the commit a release build was made from (scripts/release-local.sh sets NOVA_BUILD_COMMIT), so an installed
/// Nova.app says which build it is.
fn version_line(commit: Option<&str>) -> String {
    format!("Nova {} ({})", env!("CARGO_PKG_VERSION"), commit.filter(|c| !c.is_empty()).unwrap_or("commit unknown"))
}

/// Startup phases for `--startup-report`: (name, ms since main) in the order reached, printed on the first frame.
static PHASES: std::sync::Mutex<Vec<(&'static str, f64)>> = std::sync::Mutex::new(Vec::new());
static ENTERED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
pub(crate) fn phase(name: &'static str) {
    let ms = ENTERED.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0;
    PHASES.lock().unwrap().push((name, ms));
}

/// Milliseconds since this process was created, so the figure includes the loader.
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
    #[cfg(target_os = "macos")]
    unsafe {
        // Process start time (proc_bsdinfo, microseconds) against the wall clock now.
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let got = libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDTBSDINFO, 0, (&mut info as *mut libc::proc_bsdinfo).cast(), size);
        if got == size {
            if let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
                let start = info.pbi_start_tvsec as f64 * 1000.0 + info.pbi_start_tvusec as f64 / 1000.0;
                return (now.as_secs_f64() * 1000.0 - start).max(0.0);
            }
        }
    }
    f64::NAN
}

/// A display other than the primary one, for unattended runs that must not take focus.
pub fn quiet_display(cx: &App) -> Option<gpui::DisplayId> {
    let primary = cx.primary_display().map(|d| d.id());
    cx.displays().into_iter().map(|d| d.id()).find(|id| Some(*id) != primary)
}

pub fn window_options(bounds: Bounds<gpui::Pixels>, display: Option<gpui::DisplayId>, focus: bool) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(nova_data::sequence_core::brand::APP_NAME.into()),
            appears_transparent: true,
            traffic_light_position: Some(nova_shell::chrome::traffic_light_position()),
        }),
        window_min_size: Some(size(px(nova_kit::units::WINDOW_MIN_W), px(480.))),
        display_id: display,
        focus,
        show: true,
        window_background: if nova_kit::platform::vibrancy() { gpui::WindowBackgroundAppearance::Blurred } else { gpui::WindowBackgroundAppearance::Opaque },
        ..Default::default()
    }
}

/// One plain line for the person: stderr, and on Windows a message box unless the run is unattended (the release build
/// has no console).
fn say(line: &str, boxed: bool) {
    eprintln!("{line}");
    #[cfg(windows)]
    if boxed {
        use windows::core::PCWSTR;
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, title) = (wide(line), wide(nova_data::sequence_core::brand::APP_NAME));
        unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONINFORMATION) };
    }
    #[cfg(not(windows))]
    let _ = boxed;
}

fn mode_for(a: WindowAppearance) -> Mode {
    match a {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Mode::Dark,
        _ => Mode::Light,
    }
}

/// The first screen: the catalog scene `--scene <id>` names, else where the person left off. An
/// unknown id, or a build without the scene catalog (the shipped release, ticket 1059), opens the app as usual.
/// How long a launch that reopens a saved route may take to draw its first frame (a warm start draws in well under a
/// second) before the app starts again without it.
const LAUNCH_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// The first frame never came: this process ends and the app starts again with the same arguments.
fn start_again() {
    eprintln!("the saved route did not draw in {} s: starting again on New thread", LAUNCH_WAIT.as_secs());
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn();
    }
    std::process::exit(1);
}

fn start_route(scene: Option<&str>) -> nova_shell::Route {
    #[cfg(feature = "catalog")]
    if let Some(id) = scene {
        match nova_scenes::find(id) {
            Some(s) => return (s.route)(),
            // scripts/bench/mem-map.ps1 reads this line to refuse a run on the wrong screen.
            None => eprintln!("unknown scene {id}: opening the app as usual"),
        }
    }
    #[cfg(not(feature = "catalog"))]
    if scene.is_some() {
        eprintln!("--scene needs the scene catalog: cargo build --features catalog");
    }
    nova_scenes::launch_route()
}

/// The profile a render names for itself: `fresh` when seq-vault would otherwise pick the OS credential store (neither
/// debug variable set). A debug run the caller started keeps its own: a profile it set, or a port alone, which seq-vault
/// refuses rather than reach the OS store.
#[cfg(any(feature = "shot", test))]
fn render_profile(profile: Option<&std::ffi::OsStr>, port: Option<&std::ffi::OsStr>, fresh: impl FnOnce() -> std::path::PathBuf) -> Option<std::path::PathBuf> {
    (seq_vault::backend_for(profile, port) == seq_vault::Backend::Os).then(fresh)
}

/// A render is a test run: it never reads, writes or deletes anything in the person's credential store. With no debug
/// variable set it names a throwaway profile of its own, made private and removed at exit, so seq-vault keeps its secrets
/// in that profile's test-only store. `--scenes` children inherit it.
#[cfg(any(feature = "shot", test))]
fn isolate_render() {
    let var = std::env::var_os;
    let fresh = || nova_data::testing::TestDir::new("nova-shot-profile").into_inner();
    if let Some(dir) = render_profile(var(seq_vault::DEBUG_PROFILE_VAR).as_deref(), var(seq_vault::DEBUG_PORT_VAR).as_deref(), fresh) {
        std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, dir);
    }
}

// A shipped build never has seq-vault's test switch, which keeps secrets in a throwaway store (CONTRIBUTING.md).
#[cfg(not(debug_assertions))]
const _: () = assert!(!seq_vault::TEST_SWITCH, "a release build linked seq-vault's test switch (`testing`, a dev-dependency feature)");
// Nor trusts a run's own relay root (seq-peer's `local-relay-ca`, debug builds only).
#[cfg(not(debug_assertions))]
const _: () = assert!(!nova_data::seq_shell::LOCAL_RELAY_CA, "a release build linked seq-peer's `local-relay-ca`");

fn main() {
    let args = parse_args();
    // Before the crash handler, a store, a folder or the keychain is touched.
    let real = nova_data::wants_real(args.scene.is_some() || args.scenes.is_some() || args.shot.is_some());
    if let Some(why) = debug_refusal(cfg!(debug_assertions), real, std::env::var_os(seq_vault::DEBUG_PROFILE_VAR).as_deref()) {
        eprintln!("{why}");
        std::process::exit(2);
    }
    crash::install();
    crash::note_recent();
    // A render request on a build without the shot feature fails loudly before GPUI boots (#779).
    #[cfg(not(feature = "shot"))]
    if args.scenes.is_some() || (args.scene.is_some() && args.shot.is_some()) {
        eprintln!("scene rendering needs: cargo build --features shot");
        std::process::exit(2);
    }
    let entered = Instant::now();
    let _ = ENTERED.set(entered);
    #[cfg(feature = "shot")]
    if args.scenes.is_some() || (args.scene.is_some() && args.shot.is_some()) {
        isolate_render();
    }
    // Many scenes: one child process each, so every scene starts from a clean App.
    #[cfg(feature = "shot")]
    if args.scenes.is_some() {
        shot::run_isolated(&args);
    }
    // The app proper reads the person's data (the Tauri app's store and folders); scenes and SEQUENCE_EMPTY read none.
    let scene = args.scene.is_some() || args.scenes.is_some() || args.shot.is_some();
    let paths = nova_data::wants_real(scene).then(|| {
        nova_data::Paths::app().unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(2)
        })
    });
    // Restart now started this process: the app it replaces lets go of the store first.
    if let Some(paths) = paths.as_ref().filter(|_| std::env::var_os(nova_data::seq_shell::update::RELAUNCH_ENV).is_some()) {
        if !nova_data::seq_shell::update::wait_for_store(&paths.store, paths.tauri_id.as_deref(), std::time::Duration::from_secs(20)) {
            eprintln!("update: the previous app still holds the store");
        }
    }
    // A staged update (Settings, General, Updates) goes in before anything else opens, then the new exe starts. A
    // refusal is kept for that card to say.
    if let (Some(paths), Ok(exe)) = (&paths, std::env::current_exe()) {
        match nova_data::seq_shell::update::refused::apply_at_start(&paths.data, &exe, env!("CARGO_PKG_VERSION")) {
            Ok(nova_data::seq_shell::update::Applied::Replaced(new)) => {
                let mut c = std::process::Command::new(new);
                c.args(std::env::args_os().skip(1));
                nova_data::sequence_core::process::hide_console(&mut c);
                if c.spawn().is_ok() {
                    std::process::exit(0);
                }
            }
            Ok(_) => {}
            Err(e) => eprintln!("update: {e}"),
        }
    }
    // The app proper takes the login shell's PATH before any thread starts, so a Finder launch runs the same CLIs as
    // a terminal one (provider doctor step 1: one detector).
    if paths.is_some() {
        nova_data::launch_env();
    }
    phase("pre_gpui");
    let app = gpui_platform::application().with_assets(Assets);
    phase("app_new");
    app.run(move |cx: &mut App| {
        phase("gpui_run");
        nova_kit::init(cx);
        #[cfg(target_os = "macos")]
        mac::init(cx);
        phase("mac_init");
        if let Some(paths) = paths {
            match nova_data::boot(paths, None) {
                Ok(booted) => {
                    phase("boot");
                    // What today's app runs in the background: routines, automations, the CLI update check.
                    nova_data::start_services(&booted, true);
                    phase("services");
                    // Nova's gh runs for github.com use the Nova GitHub App's sign-in when there is one.
                    nova_data::seq_shell::github_app::install();
                    nova_data::install(booted, cx);
                    // Settings live-sync follows `settings://changed` from launch, even before Settings is opened.
                    nova_scenes::pages::settings::live::follow(cx);
                    // The top bar's take-over follows computer use from launch.
                    nova_scenes::takeover::follow(cx);
                    // Notifications toast from launch, not only once the panel has opened.
                    nova_scenes::pages::foundations::notifications::store(cx);
                    // Provider checks are person-asked; the app only follows their results from launch.
                    nova_scenes::pages::settings::clis::at_launch(cx);
                    // Nova's own updates: the automatic check and its alert (Settings, General, Updates).
                    nova_scenes::pages::settings::updates_at_launch(cx);
                    // Old threads named from a greeting take it back, once per data folder.
                    nova_scenes::chat::naming::repair_at_launch(cx);
                    // Warm CLI sessions close with the app, as in the Tauri app.
                    cx.on_app_quit(|cx| {
                        if let Some(live) = nova_data::api(cx).and_then(|a| a.live.get().cloned()) {
                            live.close_sessions();
                        }
                        async {}
                    })
                    .detach();
                }
                Err(e) => {
                    say(&e.to_string(), !args.quiet_window && args.exit_after.is_none());
                    std::process::exit(if e == nova_data::BootError::AlreadyOpen { 0 } else { 2 })
                }
            }
        }
        // Only the app proper reads and writes the person's local UI settings (scene renders and
        // tests never do).
        if args.scenes.is_none() && args.shot.is_none() {
            nova_scenes::pages::foundations::settings::enable();
        }

        // `--scene <id>` without `--shot` opens the app on that screen instead of rendering it; a
        // build without the shot feature already exited on a render request.
        #[cfg(feature = "shot")]
        if args.scenes.is_some() || (args.scene.is_some() && args.shot.is_some()) {
            // `--scenes` never reaches here (run_isolated exits).
            shot::run(&args, cx);
            return;
        }

        // `--background` (the Run key's start at login): boot and services run; no window opens and the
        // message loop keeps the process up.
        if args.background {
            #[cfg(target_os = "macos")]
            mac::set_menus(cx);
            return;
        }

        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        // A debug profile's scripted run (`script.rs`) never takes the person's focus or screen.
        let script = script::requested(|k| std::env::var(k).ok());
        let quiet = args.quiet_window || script.is_some();
        let display = if quiet { quiet_display(cx) } else { None };
        let bounds = Bounds::centered(display, size(px(WINDOW_W), px(WINDOW_H)), cx);
        // The window reopens where the person left it (place.rs); runs that measure or draw scenes open centred.
        let restore = !(quiet || args.bench_ui || args.startup_report || args.scene.is_some());
        let mut options = window_options(bounds, display, !quiet);
        if restore {
            let screens: Vec<Bounds<gpui::Pixels>> = cx.displays().iter().map(|d| d.bounds()).collect();
            let min = size(px(nova_kit::units::WINDOW_MIN_W), px(480.));
            if let Some(b) = nova_scenes::pages::foundations::settings::get(place::KEY).and_then(|s| place::decode(&s, &screens, min)) {
                options.window_bounds = Some(b);
            }
            cx.on_app_quit(|_| {
                place::save();
                async {}
            })
            .detach();
        }
        phase("pre_window");
        // The window's first frame draws inside `open_window`: a saved route that hangs it would leave the app running
        // with no window. The watch starts the app again, which opens New thread (`launch_route`).
        let start = start_route(args.scene.as_deref());
        let drawn = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        if nova_scenes::launch_restoring() {
            nova_scenes::launch_watch(drawn.clone(), LAUNCH_WAIT, start_again);
        }
        let handle = cx
            .open_window(options, |window, cx| {
                phase("ns_window");
                let saved = nova_scenes::launch_appearance(mode_for(window.appearance()));
                nova_kit::theme::open_in(args.theme.unwrap_or(saved), cx);
                let view = cx.new(|_| {
                    let mut v = Nova::new(start, args.chrome.unwrap_or_else(Chrome::native));
                    v.settings_sheet = true;
                    v
                });
                nova_scenes::pages::foundations::first_launch(&view, cx);
                if restore {
                    place::note(window.window_bounds());
                    view.update(cx, |_, cx| cx.observe_window_bounds(window, |_, window, _| place::note(window.window_bounds())).detach());
                }
                phase("view");
                view
            })
            .expect("open window");
        phase("window");
        handle
            .update(cx, |_, window, _| {
                window.on_next_frame(move |_, _| {
                    drawn.store(true, std::sync::atomic::Ordering::SeqCst);
                    nova_scenes::launch_drawn();
                });
            })
            .ok();

        if args.startup_report {
            handle
                .update(cx, |_, window, _| {
                    window.on_next_frame(move |_, _| {
                        println!(
                            "first_frame_ms_since_process_start={:.1} first_frame_ms_since_main={:.1}",
                            ms_since_process_start(),
                            entered.elapsed().as_secs_f64() * 1000.0
                        );
                        let phases = PHASES.lock().unwrap();
                        println!("startup_phases_ms_since_main {}", phases.iter().map(|(n, ms)| format!("{n}={ms:.1}")).collect::<Vec<_>>().join(" "));
                    });
                })
                .ok();
        }
        // The menu bar waits for the first frame (mac::set_menus), after the startup report's callback above.
        #[cfg(target_os = "macos")]
        let report = args.startup_report;
        #[cfg(target_os = "macos")]
        handle
            .update(cx, |_, window, _| {
                window.on_next_frame(move |_, cx| {
                    mac::set_menus(cx);
                    if report {
                        let phases = PHASES.lock().unwrap();
                        let menus = phases.iter().find(|(n, _)| *n == "menus").map_or(f64::NAN, |p| p.1);
                        println!("menus_ms_since_main={menus:.1}");
                    }
                });
            })
            .ok();
        #[cfg(feature = "bench-ui")]
        if args.bench_ui {
            bench_ui(handle, cx);
        }
        #[cfg(not(feature = "bench-ui"))]
        if args.bench_ui {
            eprintln!("--bench-ui needs a build with `--features bench-ui`");
        }
        if let Some(path) = script {
            #[cfg(feature = "shot")]
            match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| script::parse(&t)) {
                Ok(steps) => script::run(handle, steps, script::out_dir(&path, |k| std::env::var(k).ok()), cx),
                Err(e) => eprintln!("{}: {e}", path.display()),
            }
            #[cfg(not(feature = "shot"))]
            eprintln!("{} needs a build with --features shot: not run", path.display());
        }
        if let Some(secs) = args.exit_after {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs_f64(secs)).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    });
}

/// `--bench-ui` (build with `--features bench-ui`): the real window, real Metal, real text. Each step changes one
/// thing the person does (theme, text size, compact sidebar), waits for its motion to finish and prints GPUI's own
/// draw-time histogram for just that step: `PERF <step> frames=N p50_ms p99_ms max_ms over16=N`. Then quits.
#[cfg(feature = "bench-ui")]
fn bench_ui(handle: gpui::WindowHandle<Nova>, cx: &mut App) {
    use nova_scenes::pages::foundations::settings::{choose_theme, set, ThemeChoice};
    type Act = Box<dyn Fn(&mut gpui::Window, &mut App)>;
    let theme = |c: ThemeChoice| -> Act { Box::new(move |w, cx| choose_theme(c, w, cx)) };
    // The theme card's click: the switch plus the saved setting (pages/settings/general.rs theme_ctl).
    let click = |c: ThemeChoice| -> Act {
        Box::new(move |w, cx| {
            let t0 = std::time::Instant::now();
            choose_theme(c, w, cx);
            let t1 = t0.elapsed();
            let _ = nova_scenes::pages::settings::state::save(nova_scenes::pages::settings::data::MAIN, "theme", nova_scenes::pages::settings::data::Val::Text(c.word().into()), cx);
            w.refresh();
            eprintln!("CLICK {}: switch {:.1} ms, save {:.1} ms", c.word(), t1.as_secs_f64() * 1e3, (t0.elapsed() - t1).as_secs_f64() * 1e3);
            let word = c.word();
            w.on_next_frame(move |_, _| eprintln!("CLICK {word}: next frame at {:.1} ms", t0.elapsed().as_secs_f64() * 1e3));
        })
    };
    let size = |t: &'static str| -> Act {
        Box::new(move |_, cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::parse(t).unwrap_or_default(), cx))
    };
    let compact = |on: bool| -> Act {
        Box::new(move |w, _| {
            set("settings.compact_sidebar", if on { "true" } else { "false" });
            w.refresh();
        })
    };
    // The sidebar button: the sidebar slides shut and open.
    let shut = |on: bool| -> Act {
        Box::new(move |w, _| {
            nova_kit::units::set_sidebar_shut(on);
            w.refresh();
        })
    };
    // Navigation runs after the update that asked for it (the Nova entity is being updated inside `handle.update`).
    let go = |r: nova_shell::Route| -> Act { Box::new(move |w, cx| { let r = r.clone(); w.defer(cx, move |w, cx| nova_shell::navigate(r, w, cx)); }) };
    // Each event is deferred: a step runs inside the window's update, and an event handled there would update the view
    // again (a panic: "already being updated").
    // Synthetic input into this window only (round 2 recordings): the pointer at `y` below the sidebar's nav top, a
    // press there held across two steps, a click on the workspace switcher, and Escape. Never the system's pointer.
    let row = nova_kit::platform::title_row_on(cfg!(target_os = "macos"));
    let z = nova_kit::zoom();
    let at = move |x: f32, y: f32| gpui::point(gpui::px(x * z), gpui::px(y * z));
    let hover = move |y: f32| -> Act {
        Box::new(move |w, cx| {
            let ev = gpui::MouseMoveEvent { position: at(row.x + 60.0, row.nav_y + y), pressed_button: None, modifiers: gpui::Modifiers::none() };
            w.defer(cx, move |w, cx| { w.dispatch_event(gpui::PlatformInput::MouseMove(ev), cx); });
        })
    };
    let down = move |y: f32| -> Act {
        Box::new(move |w, cx| {
            let ev = gpui::MouseDownEvent { button: gpui::MouseButton::Left, position: at(row.x + 60.0, row.nav_y + y), modifiers: gpui::Modifiers::none(), click_count: 1, first_mouse: false };
            w.defer(cx, move |w, cx| { w.dispatch_event(gpui::PlatformInput::MouseDown(ev), cx); });
        })
    };
    let up = move |y: f32| -> Act {
        Box::new(move |w, cx| {
            let ev = gpui::MouseUpEvent { button: gpui::MouseButton::Left, position: at(row.x + 60.0, row.nav_y + y), modifiers: gpui::Modifiers::none(), click_count: 1 };
            w.defer(cx, move |w, cx| { w.dispatch_event(gpui::PlatformInput::MouseUp(ev), cx); });
        })
    };
    let switcher = move || -> Act {
        Box::new(move |w, cx| {
            let p = at(row.x + 40.0, row.centre_y);
            let d = gpui::MouseDownEvent { button: gpui::MouseButton::Left, position: p, modifiers: gpui::Modifiers::none(), click_count: 1, first_mouse: false };
            w.defer(cx, move |w, cx| { w.dispatch_event(gpui::PlatformInput::MouseDown(d), cx); });
            let u = gpui::MouseUpEvent { button: gpui::MouseButton::Left, position: p, modifiers: gpui::Modifiers::none(), click_count: 1 };
            w.defer(cx, move |w, cx| { w.dispatch_event(gpui::PlatformInput::MouseUp(u), cx); });
        })
    };
    let escape = || -> Act {
        Box::new(|w, cx| {
            let ev = gpui::KeyDownEvent { keystroke: gpui::Keystroke::parse("escape").expect("escape"), is_held: false, prefer_character_input: false };
            w.defer(cx, move |w, cx| { w.dispatch_event(gpui::PlatformInput::KeyDown(ev), cx); });
        })
    };
    let mut steps: Vec<(&'static str, Act, u64)> = vec![
        ("idle", Box::new(|_, _| {}), 1500),
        ("theme_dark", theme(ThemeChoice::Dark), 900),
        ("theme_light", theme(ThemeChoice::Light), 900),
        ("theme_dark_again", theme(ThemeChoice::Dark), 900),
        ("text_large", size("Large"), 700),
        ("text_small", size("Small"), 700),
        ("text_medium", size("Medium"), 700),
        ("compact_on", compact(true), 700),
        ("compact_off", compact(false), 700),
        ("go_settings", go(nova_shell::Route::Settings), 900),
        ("go_settings_appearance", go(nova_shell::Route::SettingsPage("appearance".into())), 700),
        ("click_theme_light", click(ThemeChoice::Light), 900),
        ("click_theme_dark", click(ThemeChoice::Dark), 900),
        ("go_settings_providers", go(nova_shell::Route::SettingsPage("providers".into())), 900),
        ("go_settings_agents", go(nova_shell::Route::SettingsPage("agents".into())), 700),
        ("go_settings_tools", go(nova_shell::Route::SettingsPage("tools".into())), 700),
        ("go_settings_skills", go(nova_shell::Route::SettingsPage("skills".into())), 700),
        ("go_factory", go(nova_shell::Route::Factory), 900),
        ("go_automations", go(nova_shell::Route::Automations), 900),
        ("go_dm", go(nova_shell::Route::Dm("Lead".into())), 900),
        ("go_new_thread", go(nova_shell::Route::NewThread), 900),
        ("go_home", go(nova_shell::Route::Home), 900),
        ("go_settings_2nd", go(nova_shell::Route::Settings), 900),
        ("text_large_2nd", size("Large"), 700),
        ("text_medium_2nd", size("Medium"), 700),
        ("sidebar_close", shut(true), 700),
        ("sidebar_open", shut(false), 700),
    ];
    steps.extend([
        ("hover_1", hover(14.0), 90),
        ("hover_2", hover(46.0), 90),
        ("hover_3", hover(78.0), 90),
        ("hover_4", hover(110.0), 90),
        ("hover_5", hover(142.0), 90),
        ("hover_6", hover(110.0), 90),
        ("hover_7", hover(46.0), 400),
        ("press_down", down(46.0), 260),
        ("press_up", up(46.0), 800),
        ("menu_open", switcher(), 700),
        ("menu_close", escape(), 700),
        ("sheet_close", escape(), 700),
    ]);
    // Every Settings rail page, first visit then a revisit: `FRAMES` splits each into its first frame and the rest.
    let mut steps = steps;
    let rail: Vec<&'static str> = nova_scenes::pages::settings::GROUPS.iter().flat_map(|(_, rows)| rows.iter().map(|r| r.0)).collect();
    for pass in ["first", "again"] {
        for slug in &rail {
            let name: &'static str = Box::leak(format!("settings_{pass}_{slug}").into_boxed_str());
            steps.push((name, go(nova_shell::Route::SettingsPage((*slug).into())), 700));
        }
    }
    if let Ok(only) = std::env::var("NOVA_BENCH_ONLY") {
        steps.retain(|(n, _, _)| *n == "idle" || only.split(',').any(|o| n.contains(o)));
    }
    // A populated profile (what a real one looks like): 200 threads in the sidebar and one session of 4000 rows.
    let seeded_keys = nova_data::api(cx).and_then(|api| {
        let s = api.store.lock().unwrap();
        let (mut short, mut long) = (None, None);
        // NOVA_BENCH_THREADS: a larger sidebar (scale runs); 200 by default.
        let n: usize = std::env::var("NOVA_BENCH_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(200);
        for i in 0..n {
            let t = s.create_thread(&format!("Bench thread {i}"), "Lead", None).ok()?;
            for m in 0..3 {
                s.add_message(t, if m % 2 == 0 { "user" } else { "assistant" }, "text", &format!("message {m} of thread {i}")).ok()?;
            }
            if i == 50 {
                short = Some(t);
            }
            if i == 100 {
                long = Some(t);
            }
        }
        let t = long?;
        for m in 0..4000 {
            let body = format!("Row {m}: the quick brown fox jumps over the lazy dog, again and again, to give this row some width to wrap on a narrow window. `code {m}`");
            s.add_message(t, if m % 2 == 0 { "user" } else { "assistant" }, "text", &body).ok()?;
        }
        Some((nova_scenes::real::thread_key(short?), nova_scenes::real::thread_key(t)))
    });
    let filtered = std::env::var("NOVA_BENCH_ONLY").is_ok();
    if let Some((sk, lk)) = seeded_keys.filter(|_| !filtered) {
        let open_long = go(nova_shell::Route::Channel(lk.clone().into()));
        let open_short = go(nova_shell::Route::Channel(sk.clone().into()));
        // A long streamed reply into the open short thread, through the live turn's own path: one delta every 2 ms.
        let stream = |from: usize, to: usize| -> Act {
            let key = sk.clone();
            Box::new(move |w, cx| {
                let view = nova_scenes::chat::thread(&key, cx);
                let t0 = std::time::Instant::now();
                if from == 0 {
                    view.update(cx, |v, cx| v.bench_text("Here is the plan. ", cx));
                    w.on_next_frame(move |_, _| eprintln!("STREAM first token on screen after {:.1} ms", t0.elapsed().as_secs_f64() * 1e3));
                }
                cx.spawn(async move |cx| {
                    for i in from.max(1)..to {
                        cx.background_executor().timer(Duration::from_millis(2)).await;
                        let d = if i % 40 == 39 { format!("word{i}.\n\n") } else if i % 97 == 0 { format!("**bold{i}** ") } else { format!("word{i} ") };
                        cx.update(|cx| view.update(cx, |v, cx| v.bench_text(&d, cx)));
                    }
                })
                .detach();
            })
        };
        let open_long_2nd = go(nova_shell::Route::Channel(lk.into()));
        // The short thread's Details pane, opened and closed through its own toggle.
        let details = || -> Act {
            let key = sk.clone();
            Box::new(move |_, cx| nova_scenes::chat::thread(&key, cx).update(cx, |v, cx| v.toggle_details(cx)))
        };
        // The + menu under the short thread's chat box, then closed.
        let plus = || -> Act {
            let key = sk.clone();
            Box::new(move |w, cx| {
                let composer = nova_scenes::chat::thread(&key, cx).read(cx).composer.downgrade();
                let rect = nova_kit::overlays::Rect { x: 340., y: 640., w: 28., h: 28. };
                nova_scenes::chat::view::open_add_menu(composer, false, None, Some(rect), w, cx);
            })
        };
        let close_menu: Act = Box::new(|w, cx| nova_kit::overlays::close_all(w, cx));
        // The first sidebar section folded and unfolded, as its header's click does (nova.rs toggle_section).
        let fold = |h: gpui::WindowHandle<Nova>| -> Act {
            Box::new(move |w, cx| {
                w.defer(cx, move |_, cx| {
                    let _ = h.update(cx, |n, _, cx| {
                        if let Some(c) = n.collapsed.first_mut() {
                            *c = !*c;
                        }
                        cx.notify();
                    });
                })
            })
        };
        // A live window resize: 60 steps, one a frame, narrower then back, as a drag of the corner does.
        let resize: Act = Box::new(|w, cx| {
            let start = w.bounds().size;
            let h = w.window_handle();
            cx.spawn(async move |cx| {
                for i in 0..60u32 {
                    cx.background_executor().timer(Duration::from_millis(16)).await;
                    let k = if i < 30 { i } else { 60 - i } as f32;
                    let size = gpui::size(start.width - gpui::px(8. * k), start.height - gpui::px(4. * k));
                    let _ = cx.update_window(h, |_, w, _| w.resize(size));
                }
            })
            .detach();
        });
        let tail: Vec<(&'static str, Act, u64)> = vec![
            ("go_long_session", open_long, 1500),
            ("switch_thread_short", open_short, 900),
            ("stream_1k", stream(0, 1000), 4000),
            ("stream_10k", stream(1000, 10000), 30000),
            ("switch_thread_long_2nd", open_long_2nd, 1200),
            ("switch_thread_short_2nd", go(nova_shell::Route::Channel(sk.clone().into())), 900),
            ("details_open", details(), 900),
            ("details_close", details(), 900),
            ("plus_menu_open", plus(), 700),
            ("plus_menu_close", close_menu, 700),
            ("sidebar_fold", fold(handle), 700),
            ("sidebar_unfold", fold(handle), 700),
            ("window_resize", resize, 1600),
            ("long_theme_light", theme(ThemeChoice::Light), 900),
            ("long_theme_dark", theme(ThemeChoice::Dark), 900),
            ("long_text_large", size("Large"), 900),
            ("long_text_medium", size("Medium"), 900),
            ("long_compact_on", compact(true), 900),
            ("long_compact_off", compact(false), 900),
        ];
        steps.extend(tail);
    } else if !filtered {
        eprintln!("bench-ui: no data api; the populated steps are skipped.");
    }
    // NOVA_BENCH_MEM=1: twenty threads with long histories opened one after another, then left for Home; `MEM` lines
    // give the process RSS after each, so a view kept after its thread closes shows as memory that never comes back.
    if std::env::var("NOVA_BENCH_MEM").is_ok() {
        let keys: Vec<String> = nova_data::api(cx)
            .map(|api| {
                let s = api.store.lock().unwrap();
                let keys: Vec<String> = (0..20)
                    .filter_map(|i| {
                        let t = s.create_thread(&format!("Long thread {i}"), "Lead", None).ok()?;
                        for m in 0..1500 {
                            let body = format!("Row {m} of {i}: the quick brown fox jumps over the lazy dog, again, to give this row width to wrap. `code {m}`");
                            s.add_message(t, if m % 2 == 0 { "user" } else { "assistant" }, "text", &body).ok()?;
                        }
                        Some(nova_scenes::real::thread_key(t))
                    })
                    .collect();
                keys
            })
            .unwrap_or_default();
        steps.push(("mem_base", go(nova_shell::Route::Home), 3000));
        for k in keys {
            steps.push((Box::leak(format!("mem_open_{k}").into_boxed_str()), go(nova_shell::Route::Channel(k.into())), 900));
        }
        steps.push(("mem_opened", Box::new(|_, _| {}), 2000));
        steps.push(("mem_closed", go(nova_shell::Route::Home), 5000));
    }
    // NOVA_BENCH_MEMORY=N: N notes of the person's, from nine chats in turn (a topic is a key: one live note per topic,
    // so the chats gather them), every seventh used, then Memory's Graph drawn
    // with them: `memory_graph_open`, its steady frames, and a drag's tilt easing back (`memory_graph_tilt`).
    if let Some(n) = std::env::var("NOVA_BENCH_MEMORY").ok().and_then(|v| v.parse::<usize>().ok()) {
        if let Some(api) = nova_data::api(cx) {
            const TOPICS: [&str; 9] = ["Deploys", "Style", "Testing", "Release", "Design", "Pricing", "Hiring", "Support", "Docs"];
            let s = api.store.lock().unwrap();
            for i in 0..n {
                let t = TOPICS[i % TOPICS.len()];
                let origin = nova_data::serde_json::json!({ "kind": "chat", "ref": (i % TOPICS.len() + 1).to_string(), "label": format!("# {}", t.to_lowercase()) });
                let args = nova_data::serde_json::json!({ "by": "me", "layer": "person", "origin": origin, "text": format!("Bench note {i}: a remembered fact long enough to wrap in the hover card, about {}.", t.to_lowercase()) });
                let uid = nova_data::sequence_core::memapi::call(&s, "memory_remember", &args).ok().and_then(|v| v["uid"].as_str().map(str::to_string));
                if let Some(e) = uid.filter(|_| i % 7 == 0).and_then(|u| s.mem_by_uid(&u).ok().flatten()) {
                    for _ in 0..(i % 23) {
                        let _ = s.mem_note_opened(e.id);
                    }
                }
            }
        }
        let open: Act = Box::new(|w, cx| {
            nova_scenes::pages::memory::show_part(2, cx);
            let r = nova_shell::sidebar::memory();
            w.defer(cx, move |w, cx| nova_shell::navigate(r, w, cx));
        });
        steps.push(("memory_graph_open", open, 1500));
        // What the page draws from: the notes the person's Memory reads, so a run that seeded none says so.
        steps.push((
            "memory_graph_steady",
            Box::new(|w, cx| {
                let seen = nova_data::api(cx).map_or(0, |api| nova_scenes::pages::settings::real::memory(&api, None).notes.len());
                eprintln!("MEMORY notes on the page: {seen}");
                w.refresh();
            }),
            1500,
        ));
        steps.push(("memory_graph_tilt", Box::new(|w, cx| nova_scenes::pages::memory::tilt(80., 40., w, cx)), 1200));
    }
    // NOVA_BENCH_STEPS=a,b: only the steps named (a recording of a few motions); NOVA_BENCH_WAIT scales each wait.
    if let Ok(only) = std::env::var("NOVA_BENCH_STEPS") {
        let only: Vec<&str> = only.split(',').map(str::trim).collect();
        steps.retain(|s| only.contains(&s.0));
    }
    let scale: u64 = std::env::var("NOVA_BENCH_WAIT").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    // With --quiet-window the bench never takes the keyboard from whoever is at the computer: a visible window draws
    // without being key.
    if !std::env::args().any(|a| a == "--quiet-window") {
        cx.activate(true);
        handle.update(cx, |_, w, _| w.activate_window()).ok();
    }
    cx.spawn(async move |cx| {
        gpui::set_trace_enabled(true);
        let mut frames = gpui::FrameTimingCollector::new();
        cx.background_executor().timer(Duration::from_millis(2500)).await;
        let snap = |cx: &mut gpui::AsyncApp| cx.update(|cx| handle.update(cx, |_, w, _| w.frame_duration_snapshot().draw_duration_histogram).ok());
        let mut prev = snap(cx);
        let force = std::env::var("NOVA_BENCH_FORCE_DRAW").is_ok();
        for (name, act, wait) in steps {
            cx.update(|cx| {
                handle.update(cx, |_, w, cx| act(w, cx)).ok();
            });
            if force {
                // A locked screen presents nothing: draw each frame by hand, so the main thread's work (layout, real
                // CoreText shaping, glyph rasterizing) is still timed; only the GPU's present is skipped.
                for _ in 0..wait * scale / 8 {
                    cx.background_executor().timer(Duration::from_millis(8)).await;
                    cx.update(|cx| cx.update_window(handle.into(), |_, w, cx| w.draw(cx).clear(cx)).ok());
                }
            } else {
                cx.background_executor().timer(Duration::from_millis(wait * scale)).await;
            }
            if name.starts_with("mem_") {
                let rss = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().ok();
                let kb: f64 = rss.and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok()).unwrap_or(f64::NAN);
                println!("MEM {name} rss_mb={:.1}", kb / 1024.);
            }
            let draws: Vec<gpui::FrameTiming> =
                frames.collect_unseen().into_iter().filter_map(|e| if let gpui::FrameEvent::Draw(t) = e { Some(t) } else { None }).collect();
            if !draws.is_empty() {
                // The page's first frame: the slowest of the step's first four draws (the route lands a draw or two
                // after the action, behind the veil's first frame). Steady: every draw after it.
                let ms = |d: Duration| d.as_secs_f64() * 1e3;
                let head = draws.len().min(4);
                let at = (0..head).max_by_key(|&i| draws[i].draw_duration()).unwrap_or(0);
                let first = &draws[at];
                let steady = draws[at + 1..].iter().map(|t| t.draw_duration()).max().unwrap_or_default();
                let hz = first.refresh_interval.map_or(0., |r| 1. / r.as_secs_f64());
                let seq: Vec<String> = draws.iter().map(|t| format!("{:.1}", ms(t.draw_duration()))).collect();
                eprintln!(
                    "FRAMES {name}: first={:.2} ms at={at} (layout {:.2}, prepaint {:.2}, paint {:.2}) steady_max={:.2} ms steady_n={} hz={hz:.0} seq=[{}]",
                    ms(first.draw_duration()),
                    ms(first.phases.request_layout),
                    ms(first.phases.prepaint),
                    ms(first.phases.paint),
                    ms(steady),
                    draws.len() - at - 1,
                    seq.join(" ")
                );
            }
            let slow = draws.into_iter().max_by_key(|t| t.draw_duration());
            if let Some(t) = slow {
                eprintln!(
                    "SLOWEST {name}: draw={:.1} ms (render+layout-request {:.1}, prepaint {:.1}, paint {:.1}) invalidations={}",
                    t.draw_duration().as_secs_f64() * 1e3,
                    t.phases.request_layout.as_secs_f64() * 1e3,
                    t.phases.prepaint.as_secs_f64() * 1e3,
                    t.phases.paint.as_secs_f64() * 1e3,
                    t.invalidations
                );
            }
            let (Some(now), Some(before)) = (snap(cx), prev.take()) else { break };
            let mut d = now.clone();
            let _ = d.subtract(&before);
            let ms = |v: u64| v as f64 / 1e6;
            println!(
                "PERF {name} total_frames={} frames={} p50_ms={:.2} p95_ms={:.2} p99_ms={:.2} max_ms={:.2} over16={}",
                now.len(),
                d.len(),
                ms(d.value_at_quantile(0.5)),
                ms(d.value_at_quantile(0.95)),
                ms(d.value_at_quantile(0.99)),
                ms(d.max()),
                d.count_between(16_700_000, u64::MAX)
            );
            prev = Some(now);
        }
        if !force && prev.as_ref().is_some_and(|h| h.len() <= 2) {
            eprintln!("bench-ui: the window drew no frames after the first two. A locked or sleeping screen does not present; unlock it and run again.");
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_debug_build_refuses_a_real_profile_without_a_debug_profile() {
        use std::ffi::OsStr;
        let folder = Some(OsStr::new("/tmp/p"));
        assert!(super::debug_refusal(true, true, None).is_some(), "a bare debug run");
        assert!(super::debug_refusal(true, true, Some(OsStr::new(""))).is_some(), "an empty profile names no folder");
        assert!(super::debug_refusal(true, true, folder).is_none(), "control: a debug profile starts");
        assert!(super::debug_refusal(false, true, None).is_none(), "a release build starts as before");
        assert!(super::debug_refusal(true, false, None).is_none(), "a scene or an empty run reads no profile");
        let why = super::debug_refusal(true, true, None).unwrap();
        // The variable the vault reads for its throwaway store is the one named: they cannot drift apart.
        assert!(why.contains(seq_vault::DEBUG_PROFILE_VAR) && why.matches(". ").count() == 0, "one sentence: {why}");
    }

    /// The flags `parse_args` reads (every quoted word that starts with a dash, `-h` too) that `help` does not name as a
    /// word of its own (`--help` is not `-h`).
    fn missing_from_help<'a>(src: &'a str, help: &str) -> (Vec<&'a str>, Vec<&'a str>) {
        let parse = &src[src.find("fn parse_args").unwrap()..src.find("fn version_line").unwrap()];
        let flags: Vec<&str> = parse.split('"').filter(|w| w.starts_with('-') && !w.contains(' ')).collect();
        let named: Vec<&str> = help.split(|c: char| c.is_whitespace() || c == ',').collect();
        let missing = flags.iter().copied().filter(|f| !named.contains(f)).collect();
        (flags, missing)
    }

    #[test]
    fn help_names_every_flag_parse_args_reads() {
        let src = include_str!("main.rs");
        let (flags, missing) = missing_from_help(src, super::HELP);
        assert!(flags.len() >= 15 && flags.contains(&"-h"), "control: the flags are read, one dash and two: {flags:?}");
        assert!(missing.is_empty(), "--help leaves out {missing:?}");
        // Control: a help that lost `-h` (and kept `--help`) is caught.
        let planted = super::HELP.replacen("--help, -h", "--help", 1);
        assert_ne!(planted, super::HELP, "the control plants into the real help");
        assert_eq!(missing_from_help(src, &planted).1, vec!["-h"]);
    }

    use super::{isolate_render, ms_since_process_start, render_profile, start_route, version_line};

    #[test]
    fn the_version_line_names_the_build_commit_or_says_it_is_unknown() {
        assert_eq!(version_line(Some("6884e4fcd")), format!("Nova {} (6884e4fcd)", env!("CARGO_PKG_VERSION")));
        assert_eq!(version_line(Some("")), format!("Nova {} (commit unknown)", env!("CARGO_PKG_VERSION")));
        assert_eq!(version_line(None), format!("Nova {} (commit unknown)", env!("CARGO_PKG_VERSION")));
    }

    /// A plain `cargo build` from a checkout (the Windows PC's) names its commit too: build.rs reads HEAD when no
    /// release script set NOVA_BUILD_COMMIT.
    #[test]
    fn a_build_from_a_checkout_names_its_commit() {
        let c = option_env!("NOVA_BUILD_COMMIT").unwrap_or_default();
        assert!(c.len() >= 12 && c[..12].chars().all(|x| x.is_ascii_hexdigit()), "{c:?}");
        assert!(!version_line(option_env!("NOVA_BUILD_COMMIT")).contains("commit unknown"));
    }

    /// `--startup-report` prints the time since the process was created, loader included. It was NaN on macOS (only the
    /// Windows branch existed), so no Mac startup figure could be taken. A live process is young and the figure finite.
    #[test]
    fn the_startup_clock_reads_on_this_platform() {
        let ms = ms_since_process_start();
        assert!(ms.is_finite(), "no process start time on this platform: {ms}");
        assert!((0.0..600_000.0).contains(&ms), "a test process is younger than ten minutes, got {ms} ms");
    }

    #[test]
    fn an_unknown_scene_id_opens_the_app_as_usual() {
        assert_eq!(start_route(Some("no-such-scene")), nova_scenes::launch_route());
        assert_eq!(start_route(None), nova_scenes::launch_route());
    }

    /// 1059: the shipped build has no scene catalog, so a known id opens the app as usual too.
    #[cfg(not(feature = "catalog"))]
    #[test]
    fn without_the_catalog_a_scene_id_opens_the_app_as_usual() {
        assert_eq!(start_route(Some("001")), nova_scenes::launch_route());
    }

    #[cfg(feature = "catalog")]
    #[test]
    fn with_the_catalog_a_scene_id_opens_its_screen() {
        assert_eq!(start_route(Some("001")), nova_shell::Route::Tokens);
    }

    /// A render names a profile of its own exactly when seq-vault would otherwise pick the person's credential store.
    #[test]
    fn a_render_names_its_own_profile_only_where_the_os_store_would_be_used() {
        use std::ffi::OsStr;
        let fresh = std::env::temp_dir().join("seq-shot-fresh-profile");
        let given = std::env::temp_dir().join("seq-shot-given-profile");
        let port = Some(OsStr::new("9333"));
        assert_eq!(render_profile(None, None, || fresh.clone()), Some(fresh.clone()), "unset: the render's own");
        assert_eq!(render_profile(Some(given.as_os_str()), None, || fresh.clone()), None, "set: the caller's is kept");
        assert_eq!(render_profile(Some(given.as_os_str()), port, || fresh.clone()), None, "set with a port: kept");
        // A port alone, or an empty or relative profile: seq-vault refuses every call, never the OS store.
        for (profile, port) in [(None, port), (Some(OsStr::new("")), None), (Some(OsStr::new("rel")), None)] {
            assert!(matches!(seq_vault::backend_for(profile, port), seq_vault::Backend::Refused(_)));
            assert_eq!(render_profile(profile, port, || fresh.clone()), None, "{profile:?} {port:?}: left as the caller set it");
        }
    }

    /// After the render setup, this process's secrets go to a throwaway test-only store, never the OS credential store;
    /// a `--scenes` child, which inherits the profile, keeps it.
    #[test]
    fn after_the_render_setup_secrets_never_reach_the_os_store() {
        use seq_vault::{Backend, DEBUG_PORT_VAR, DEBUG_PROFILE_VAR};
        let _env = nova_data::testing::EnvGuard::new(&[DEBUG_PROFILE_VAR, DEBUG_PORT_VAR]);
        std::env::remove_var(DEBUG_PROFILE_VAR);
        std::env::remove_var(DEBUG_PORT_VAR);
        // The control: with neither variable the rule picks the OS store (this test build swaps it for its own
        // throwaway one, seq-vault's test switch; a shipped render has no such switch).
        assert_eq!(seq_vault::backend_for(None, None), Backend::Os, "the control: neither variable is the OS store");
        isolate_render();
        let Backend::Profile(dir) = seq_vault::backend() else { panic!("a render picked {:?}", seq_vault::backend()) };
        let profile = std::env::var_os(DEBUG_PROFILE_VAR).expect("the render's profile");
        assert!(dir.starts_with(&profile) && std::path::Path::new(&profile).is_dir(), "{dir:?} in {profile:?}");
        let store = seq_vault::default_store();
        seq_vault::connector_store_in(&*store, "shot-test", "TOKEN", "kept-here").expect("the test-only store keeps it");
        assert_eq!(seq_vault::connector_load_from(&*store, "shot-test", "TOKEN"), Ok(Some("kept-here".into())));
        assert!(dir.is_dir(), "the secret went to the profile's folder");
        isolate_render();
        assert_eq!(std::env::var_os(DEBUG_PROFILE_VAR), Some(profile), "a child render keeps the profile it inherited");
    }
}
