//! `SEQUENCE_SCRIPT=<file>`: a debug profile's scripted run of the real window, so a lane can shoot the app without
//! the OS pointer, keyboard or focus. Read only when `SEQUENCE_DEBUG_PROFILE` is set too, and run only by a build with
//! the `shot` feature (the shipped release has neither the feature nor the window's selector bounds).
//!
//! One step a line; blank lines and `#` lines are skipped:
//!   connect <agent>     that agent CLI added with its own sign-in, as Settings > Providers does (a fresh profile has none)
//!   pilot <Name>        a Claude Pilot with Full access, and its DM opened (a fresh profile has none)
//!   pilot <Name> <permission>   that Pilot with its own permission as stored: ask_first, act_then_tell, read_only
//!   work <pilot> <prompt>       that Pilot (its id) works on the prompt in a chat of its own while nobody is at it,
//!                       as its routines and tickets do: what it asks waits in Needs you. " | " starts a new line of
//!                       the prompt; the first line is the chat's title
//!   channel <name> <pilot>     a channel with the person and that Pilot (its id) in it, opened
//!   coding <pilot> <title>     a coding thread in a folder inside the debug profile, with the person and that Pilot
//!                       (its id) in it, opened
//!   open <route>        a route as the app saves it: new, home, dm:<pilot>, thread:<key>/<key>, page:<id>
//!   relays off          peer chats use no relay (LAN and DNS discovery are off already), kept before anything
//!                       starts them
//!   relays <url>        peer chats use only that relay, which must be on this machine (https://127.0.0.1:<port>, a
//!                       paired run's), kept before anything starts them
//!   github <token>      signed in to GitHub with that made-up token, as a finished sign-in keeps it and goes on (the
//!                       node starts and links by the account); the run points `SEQUENCE_GITHUB_API` at a fake GitHub
//!   folder <name>       this computer's work folder: a folder of that name inside the debug profile, as the folder
//!                       dialog's pick sets it
//!   type <text>         the text, key by key, into what has focus
//!   note <prefix> <file>   once an element whose handle is `<prefix>:<value>` is drawn (at most 60 s), the value
//!                       written to that file (a paired run's `$SHARE`: a pairing code the other computer types)
//!   typefile <file>     once that file has text (at most 120 s), the text, key by key, into what has focus
//!   waitfile <file>     until that file has text (at most 120 s): another run's note that it is done
//!   key <keystroke>     one keystroke, as GPUI writes it: enter, escape, cmd-k
//!   send                key enter
//!   click <selector>    a click at the centre of the element drawn with that `debug_selector`
//!   rightclick <selector>   a right-button click there (its context menu opens)
//!   hover <selector>    the pointer moved to its centre, no button down (a hover card opens there)
//!   press <selector>    the left button down there and held (a shot then shows the press)
//!   release <selector>  and up again there, which clicks it
//!   clock <ms>|off      the motion clock pinned that many ms after the script's first `clock`, so shots in between
//!                       are frames of a motion; `off` lets it run again
//!   wait <ms>           a fresh frame, then a pause (a quiet window is drawn only by a step: what the last step
//!                       began moves only from here)
//!   wait <selector>     a fresh frame each try, until that element is drawn (at most 60 s)
//!   theme light|dark
//!   chrome off|on       the person's own Chrome staged as installed, its remote debugging off or listening (a debug
//!                       profile never sees their real one)
//!   size small|default|large   the text size setting
//!   window <w> <h>      the window resized to that many points across and down (the smallest is 720 480)
//!   scroll <selector> <px>     a wheel scroll of that many px over the element, positive up the page
//!   pick export|import <path>  that button's next dialog is answered with the file, the other button still asks
//!                       (`~/` is the run's home)
//!   shot <name>         the window as <name>.png in `SEQUENCE_SCRIPT_OUT` (else beside the script)
//!   quit
//!
//! `SEQUENCE_SCRIPT_RELAUNCH=<file>`: the script the app runs instead after Restart now starts it again (the update's
//! end-to-end run shoots the new version too).
#![cfg_attr(not(feature = "shot"), allow(dead_code))]
use std::path::{Path, PathBuf};

pub const ENV: &str = "SEQUENCE_SCRIPT";
pub const OUT_ENV: &str = "SEQUENCE_SCRIPT_OUT";
pub const RELAUNCH_SCRIPT_ENV: &str = "SEQUENCE_SCRIPT_RELAUNCH";
const PROFILE_ENV: &str = "SEQUENCE_DEBUG_PROFILE";

/// The Pilot permissions a `pilot` line may name, as the store writes them.
const PERMISSIONS: [&str; 4] = ["full_autonomy", "act_then_tell", "ask_first", "read_only"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Connect(String),
    Pilot(String),
    PilotAs(String, String),
    Work(String, String),
    Channel(String, String),
    Coding(String, String),
    Open(String),
    Relays(Option<String>),
    GitHub(String),
    Folder(String),
    Type(String),
    /// The value after `<prefix>:` in a drawn handle, written to the file.
    Note(String, String),
    /// The file's text, typed once it has some.
    TypeFile(String),
    /// Until the file has text.
    WaitFile(String),
    Key(String),
    Click(String),
    RightClick(String),
    Hover(String),
    Press(String),
    Release(String),
    Clock(Option<u64>),
    WaitMs(u64),
    WaitFor(String),
    Theme(bool),
    /// The person's own Chrome staged: listening (`true`) or its switch off.
    Chrome(bool),
    Size(String),
    Window(u32, u32),
    Scroll(String, i32),
    /// The file the next Export team (`true`) or Import team (`false`) takes instead of its dialog.
    Pick(bool, String),
    Shot(String),
    Quit,
}

/// The script this launch runs: only with a debug profile, so a normal launch never reads one.
pub fn requested(get: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let set = |k: &str| get(k).filter(|v| !v.trim().is_empty());
    set(PROFILE_ENV)?;
    let relaunched = set(nova_data::seq_shell::update::RELAUNCH_ENV).is_some();
    relaunched.then(|| set(RELAUNCH_SCRIPT_ENV)).flatten().or_else(|| set(ENV)).map(PathBuf::from)
}

/// Where the shots go: `SEQUENCE_SCRIPT_OUT`, else the script's folder.
pub fn out_dir(script: &Path, get: impl Fn(&str) -> Option<String>) -> PathBuf {
    get(OUT_ENV).filter(|v| !v.trim().is_empty()).map(PathBuf::from).unwrap_or_else(|| script.parent().map(Path::to_path_buf).unwrap_or_default())
}

pub fn parse(text: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (word, rest) = line.split_once(' ').map_or((line, ""), |(w, r)| (w, r.trim()));
        let need = |what: &str| if rest.is_empty() { Err(format!("line {}: {word} needs {what}", n + 1)) } else { Ok(rest.to_string()) };
        steps.push(match word {
            "connect" => Step::Connect(need("an agent")?),
            "pilot" => match need("a name")?.rsplit_once(' ') {
                Some((name, word)) if PERMISSIONS.contains(&word) => Step::PilotAs(name.into(), word.into()),
                _ => Step::Pilot(rest.into()),
            },
            "work" => {
                let r = need("a pilot and a prompt")?;
                let (who, what) = r.split_once(' ').ok_or_else(|| format!("line {}: work <pilot> <prompt>", n + 1))?;
                Step::Work(who.into(), what.trim().into())
            }
            "channel" => {
                let r = need("a name and a pilot")?;
                let (name, who) = r.rsplit_once(' ').ok_or_else(|| format!("line {}: channel <name> <pilot>", n + 1))?;
                Step::Channel(name.trim().into(), who.into())
            }
            "coding" => {
                let r = need("a pilot and a title")?;
                let (who, title) = r.split_once(' ').ok_or_else(|| format!("line {}: coding <pilot> <title>", n + 1))?;
                Step::Coding(who.into(), title.trim().into())
            }
            "open" => Step::Open(need("a route")?),
            "relays" => Step::Relays(match rest {
                "off" => None,
                url if on_this_machine(url) => Some(url.into()),
                _ => return Err(format!("line {}: relays off, or relays https://127.0.0.1:<port> (a relay on this machine)", n + 1)),
            }),
            "github" => Step::GitHub(need("a made-up token")?),
            "folder" => Step::Folder(match need("a folder name")? {
                name if one_folder(&name) => name,
                _ => return Err(format!("line {}: folder takes one folder name, made inside the debug profile", n + 1)),
            }),
            "type" => Step::Type(need("text")?),
            "note" => {
                let r = need("a prefix and a file")?;
                let (prefix, file) = r.split_once(' ').ok_or_else(|| format!("line {}: note <prefix> <file>", n + 1))?;
                Step::Note(prefix.into(), file.trim().into())
            }
            "typefile" => Step::TypeFile(need("a file")?),
            "waitfile" => Step::WaitFile(need("a file")?),
            "key" => Step::Key(need("a keystroke")?),
            "send" => Step::Key("enter".into()),
            "click" => Step::Click(need("a selector")?),
            "rightclick" => Step::RightClick(need("a selector")?),
            "hover" => Step::Hover(need("a selector")?),
            "press" => Step::Press(need("a selector")?),
            "release" => Step::Release(need("a selector")?),
            "clock" => match need("ms or off")?.as_str() {
                "off" => Step::Clock(None),
                r => Step::Clock(Some(r.parse().map_err(|_| format!("line {}: clock {r}", n + 1))?)),
            },
            "wait" => match need("ms or a selector")? {
                r if r.chars().all(|c| c.is_ascii_digit()) => Step::WaitMs(r.parse().map_err(|_| format!("line {}: wait {r}", n + 1))?),
                r => Step::WaitFor(r),
            },
            "theme" => match rest {
                "light" => Step::Theme(false),
                "dark" => Step::Theme(true),
                _ => return Err(format!("line {}: theme light or dark", n + 1)),
            },
            "chrome" => match rest {
                "off" => Step::Chrome(false),
                "on" => Step::Chrome(true),
                _ => return Err(format!("line {}: chrome off or on", n + 1)),
            },
            "size" => Step::Size(need("small, default or large")?),
            "window" => {
                let r = need("a width and a height")?;
                let (w, h) = r.split_once(' ').ok_or_else(|| format!("line {}: window <width> <height>", n + 1))?;
                let px = |v: &str| v.trim().parse::<u32>().map_err(|_| format!("line {}: window {v}", n + 1));
                Step::Window(px(w)?, px(h)?)
            }
            "scroll" => {
                let r = need("a selector and px")?;
                let (sel, px) = r.rsplit_once(' ').ok_or_else(|| format!("line {}: scroll <selector> <px>", n + 1))?;
                Step::Scroll(sel.to_string(), px.parse().map_err(|_| format!("line {}: scroll {px}", n + 1))?)
            }
            "pick" => {
                let r = need("export or import and a path")?;
                let usage = || format!("line {}: pick export|import <path>", n + 1);
                let (button, path) = r.split_once(' ').ok_or_else(usage)?;
                let export = match button {
                    "export" => true,
                    "import" => false,
                    _ => return Err(usage()),
                };
                Step::Pick(export, path.trim().into())
            }
            "shot" => Step::Shot(need("a name")?),
            "quit" => Step::Quit,
            _ => return Err(format!("line {}: unknown step {word}", n + 1)),
        });
    }
    Ok(steps)
}

/// A name for one folder: no separator, drive or `.`/`..`, so the folder stays inside the debug profile.
fn one_folder(name: &str) -> bool {
    !name.contains(['/', '\\', ':']) && name != "." && name != ".."
}

/// A relay address on this machine: https, a loopback IP and a port, nothing after it (no `@host` can follow).
fn on_this_machine(url: &str) -> bool {
    let port = url.strip_prefix("https://127.0.0.1:").or_else(|| url.strip_prefix("https://[::1]:"));
    port.is_some_and(|p| p.strip_suffix('/').unwrap_or(p).parse::<u16>().is_ok())
}

/// The value a drawn handle carries after `<prefix>:`, if any is drawn with one.
fn noted<'a>(mut names: impl Iterator<Item = &'a str>, prefix: &str) -> Option<String> {
    names.find_map(|n| n.strip_prefix(prefix)?.strip_prefix(':').filter(|v| !v.is_empty()).map(str::to_string))
}

/// A file's text once it has some, trimmed.
fn kept(file: &Path) -> Option<String> {
    std::fs::read_to_string(file).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// Where a step runs: the runner itself (a wait, a shot, quit), the window alone (input, the clock, theme, size), or
/// the root view's update (the app's data and routes). Every step has one, so a new step cannot go nowhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    Runner,
    Window,
    Root,
}

fn route(step: &Step) -> Route {
    match step {
        Step::WaitMs(_) | Step::WaitFor(_) | Step::Note(..) | Step::TypeFile(_) | Step::WaitFile(_) | Step::Shot(_) | Step::Quit => Route::Runner,
        Step::Type(_) | Step::Key(_) | Step::Click(_) | Step::RightClick(_) | Step::Hover(_) | Step::Press(_) | Step::Release(_) | Step::Clock(_) | Step::Theme(_) | Step::Chrome(_) | Step::Size(_) | Step::Window(..) | Step::Scroll(..) | Step::Pick(..) => Route::Window,
        Step::Connect(_) | Step::Pilot(_) | Step::PilotAs(..) | Step::Work(..) | Step::Channel(..) | Step::Coding(..) | Step::Open(_) | Step::Relays(_) | Step::GitHub(_) | Step::Folder(_) => Route::Root,
    }
}

/// The runner draws a fresh frame before this step: a quiet window is drawn only by a step, and a motion starts on the
/// first frame drawn after the change that began it.
fn draws_first(step: &Step) -> bool {
    match step {
        Step::WaitFor(_) | Step::WaitMs(_) | Step::Note(..) => true,
        Step::TypeFile(_) | Step::WaitFile(_) | Step::Connect(_) | Step::Pilot(_) | Step::PilotAs(..) | Step::Work(..) | Step::Channel(..) | Step::Coding(..) | Step::Open(_) | Step::Relays(_) | Step::GitHub(_) | Step::Folder(_) | Step::Type(_) | Step::Key(_) | Step::Click(_) | Step::RightClick(_) | Step::Hover(_) | Step::Press(_) | Step::Release(_) | Step::Clock(_) | Step::Theme(_) | Step::Chrome(_) | Step::Size(_) | Step::Window(..) | Step::Scroll(..) | Step::Pick(..) | Step::Shot(_) | Step::Quit => false,
    }
}

#[cfg(feature = "shot")]
pub fn run(handle: gpui::WindowHandle<nova_scenes::Nova>, steps: Vec<Step>, out: PathBuf, cx: &mut gpui::App) {
    use std::time::{Duration, Instant};
    // A scripted run's shots never show the account that ran them.
    nova_kit::platform::set_me(Some("Jordan Lee"));
    cx.spawn(async move |cx| {
        let pause = |ms: u64| cx.background_executor().timer(Duration::from_millis(ms));
        pause(1500).await;
        for (i, step) in steps.into_iter().enumerate() {
            if draws_first(&step) {
                cx.update(|cx| drawn(handle, "", cx));
            }
            let done = match &step {
                Step::WaitMs(ms) => {
                    pause(*ms).await;
                    Ok(())
                }
                Step::WaitFor(sel) => {
                    let until = Instant::now() + Duration::from_secs(60);
                    loop {
                        let seen = cx.update(|cx| drawn(handle, sel, cx).is_some());
                        if seen {
                            break Ok(());
                        }
                        if Instant::now() > until {
                            break Err(format!("{sel} was not drawn in 60 s"));
                        }
                        pause(200).await;
                    }
                }
                Step::Note(prefix, file) => {
                    let until = Instant::now() + Duration::from_secs(60);
                    loop {
                        if let Some(v) = cx.update(|cx| drawn_value(handle, prefix, cx)) {
                            break std::fs::write(file, v).map_err(|e| format!("{file}: {e}"));
                        }
                        if Instant::now() > until {
                            break Err(format!("no {prefix}:<value> was drawn in 60 s"));
                        }
                        pause(200).await;
                    }
                }
                Step::TypeFile(file) | Step::WaitFile(file) => {
                    // The other run notes it once its window shows it, which may be a while after this run starts.
                    let until = Instant::now() + Duration::from_secs(120);
                    loop {
                        if let Some(text) = kept(Path::new(file)) {
                            break match step {
                                Step::TypeFile(_) => cx.update(|cx| act(handle, &Step::Type(text), &out, cx)),
                                _ => Ok(()),
                            };
                        }
                        if Instant::now() > until {
                            break Err(format!("{file} had no text in 120 s"));
                        }
                        pause(200).await;
                    }
                }
                Step::Quit => {
                    cx.update(|cx| cx.quit());
                    return;
                }
                other => cx.update(|cx| act(handle, other, &out, cx)),
            };
            match done {
                Ok(()) => eprintln!("script {}: {step:?}", i + 1),
                Err(e) => {
                    eprintln!("script {}: {step:?} failed: {e}", i + 1);
                    cx.update(|cx| cx.quit());
                    return;
                }
            }
            pause(250).await;
        }
    })
    .detach();
}

/// A quiet window off the main display may not be drawn by the OS, so a step draws a fresh frame before it looks.
#[cfg(feature = "shot")]
fn fresh_bounds(window: &mut gpui::Window, sel: &str, cx: &mut gpui::App) -> Option<gpui::Bounds<gpui::Pixels>> {
    window.refresh();
    let arena = window.draw(cx);
    arena.clear(cx);
    window.debug_bounds(sel)
}

#[cfg(feature = "shot")]
fn drawn(handle: gpui::WindowHandle<nova_scenes::Nova>, sel: &str, cx: &mut gpui::App) -> Option<gpui::Bounds<gpui::Pixels>> {
    use gpui::AppContext as _;
    cx.update_window(handle.into(), |_, window, cx| fresh_bounds(window, sel, cx)).ok().flatten()
}

#[cfg(feature = "shot")]
fn drawn_value(handle: gpui::WindowHandle<nova_scenes::Nova>, prefix: &str, cx: &mut gpui::App) -> Option<String> {
    use gpui::AppContext as _;
    cx.update_window(handle.into(), |_, window, cx| {
        fresh_bounds(window, "", cx);
        noted(window.debug_selector_names(), prefix)
    })
    .ok()
    .flatten()
}

/// The window's pixels without their alpha, made in the RGBA's own buffer: an RGB copy beside it was a second 14.6 MB
/// block, and macOS malloc keeps freed large blocks resident for 20 to 60 s, so a run reading idle memory after a shot
/// read both (`tests/script_shot_footprint.rs`).
#[cfg(feature = "shot")]
fn rgb_in_place(img: image::RgbaImage) -> image::RgbImage {
    let (w, h) = img.dimensions();
    let mut px = img.into_raw();
    let n = px.len() / 4;
    for i in 1..n {
        px.copy_within(i * 4..i * 4 + 3, i * 3);
    }
    px.truncate(n * 3);
    image::RgbImage::from_raw(w, h, px).expect("an RGBA image's pixels fit its own size in RGB")
}

#[cfg(feature = "shot")]
fn act(handle: gpui::WindowHandle<nova_scenes::Nova>, step: &Step, out: &Path, cx: &mut gpui::App) -> Result<(), String> {
    use gpui::{Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
    // A shot draws the window, so it runs outside the root view's update (as `shot.rs` does).
    if let Step::Shot(name) = step {
        use gpui::AppContext as _;
        let img = cx
            .update_window(handle.into(), |_, window, cx| {
                window.refresh();
                let arena = window.draw(cx);
                arena.clear(cx);
                window.render_to_image()
            })
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
        let path = out.join(format!("{name}.png"));
        return rgb_in_place(img).save(&path).map_err(|e| e.to_string());
    }
    let os = cx.platform_info().os;
    let key = |s: &str| Keystroke::parse_with_os(s, os).map_err(|e| format!("{s}: {e}"));
    // Input and theme go through the window alone: dispatching inside the root view's update would lease it twice.
    if route(step) == Route::Window {
        use gpui::AppContext as _;
        let r = cx.update_window(handle.into(), |_, window, cx| -> Result<(), String> {
            match step {
                Step::Type(text) => {
                    for c in text.chars() {
                        let k = Keystroke {
                            modifiers: Modifiers { shift: c.is_uppercase(), ..Modifiers::default() },
                            key: if c == ' ' { "space".into() } else { c.to_lowercase().to_string() },
                            key_char: Some(c.to_string()),
                        };
                        window.dispatch_keystroke(k, cx);
                    }
                }
                Step::Key(s) => {
                    window.dispatch_keystroke(key(s)?, cx);
                }
                Step::Click(sel) | Step::RightClick(sel) => {
                    let b = fresh_bounds(window, sel, cx).ok_or_else(|| format!("{sel} is not drawn"))?;
                    let position = b.center();
                    let m = Modifiers::default();
                    let button = if matches!(step, Step::RightClick(_)) { MouseButton::Right } else { MouseButton::Left };
                    window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { position, modifiers: m, button, click_count: 1, first_mouse: false }), cx);
                    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { position, modifiers: m, button, click_count: 1 }), cx);
                }
                Step::Hover(sel) => {
                    let position = fresh_bounds(window, sel, cx).ok_or_else(|| format!("{sel} is not drawn"))?.center();
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() }), cx);
                }
                Step::Press(sel) | Step::Release(sel) => {
                    let position = fresh_bounds(window, sel, cx).ok_or_else(|| format!("{sel} is not drawn"))?.center();
                    let m = Modifiers::default();
                    let input = if matches!(step, Step::Press(_)) {
                        PlatformInput::MouseDown(MouseDownEvent { position, modifiers: m, button: MouseButton::Left, click_count: 1, first_mouse: false })
                    } else {
                        PlatformInput::MouseUp(MouseUpEvent { position, modifiers: m, button: MouseButton::Left, click_count: 1 })
                    };
                    window.dispatch_event(input, cx);
                }
                Step::Clock(at) => {
                    thread_local!(static FIRST: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) });
                    let first = FIRST.with(|f| {
                        let v = f.get().unwrap_or_else(nova_kit::motion::now);
                        f.set(Some(v));
                        v
                    });
                    nova_kit::motion::set_virtual_now(at.map(|ms| first + std::time::Duration::from_millis(ms)));
                    window.refresh();
                }
                Step::Size(word) => {
                    let size = nova_kit::typeface::TextSize::parse(word).ok_or_else(|| format!("no text size {word}"))?;
                    nova_kit::theme::set_text_size(size, cx);
                    window.refresh();
                }
                Step::Scroll(sel, dy) => {
                    let position = fresh_bounds(window, sel, cx).ok_or_else(|| format!("{sel} is not drawn"))?.center();
                    let delta = gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(*dy as f32)));
                    window.dispatch_event(PlatformInput::Scroll(gpui::ScrollEvent { position, delta, ..Default::default() }), cx);
                }
                Step::Theme(dark) => {
                    cx.set_global(nova_kit::Theme::for_mode(if *dark { nova_kit::Mode::Dark } else { nova_kit::Mode::Light }));
                    window.refresh();
                }
                Step::Chrome(listening) => {
                    use nova_scenes::pages::settings::browser::{stage_now, Now, Yours};
                    let yours = Yours { name: "Chrome", switch_url: "chrome://inspect/#remote-debugging".into(), listening: *listening };
                    stage_now(Some(Now { choice: "nova", available: true, yours: Some(yours), attached: false }));
                    window.refresh();
                }
                Step::Pick(export, path) => {
                    use nova_scenes::pages::settings::team_file::{stage_pick, Picked};
                    let home = nova_data::sequence_core::fakeguard::user_home()?;
                    let path = path.strip_prefix("~/").map_or_else(|| PathBuf::from(path), |rest| home.join(rest));
                    stage_pick(if *export { Picked::Export } else { Picked::Import }, path);
                }
                Step::Window(w, h) => {
                    window.resize(gpui::size(gpui::px(*w as f32), gpui::px(*h as f32)));
                    window.refresh();
                }
                _ => {}
            }
            Ok(())
        });
        return r.map_err(|e| e.to_string())?;
    }
    let r = handle.update(cx, |nova, window, cx| -> Result<(), String> {
        match step {
            Step::Connect(agent) => {
                let api = nova_data::api(cx).ok_or("no app data")?;
                api.accounts_use_default(agent, agent, "default").map_err(|e| e.to_string())?;
                // As Settings > Providers does: open chats (New) read again the model they start on.
                nova_scenes::chat::providers_changed(cx);
                // As a sign-in ends: the agent is asked for its models, so the picker lists an ACP agent's.
                nova_scenes::pages::settings::agent_page::refresh_models(cx);
            }
            Step::Pilot(_) | Step::PilotAs(..) => {
                use nova_data::sequence_core::{pilots::Permission, teammates::Draft};
                let (name, word) = match step {
                    Step::PilotAs(name, word) => (name, word.as_str()),
                    Step::Pilot(name) => (name, "full_autonomy"),
                    _ => unreachable!(),
                };
                let permission: Permission = nova_data::serde_json::from_value(nova_data::serde_json::json!(word)).map_err(|e| e.to_string())?;
                let api = nova_data::api(cx).ok_or("no app data")?;
                let made = api.pilot_create(&Draft { name: name.clone(), agent: "claude".into(), ..Default::default() }).map_err(|e| e.to_string())?;
                {
                    let s = api.store.lock().map_err(|e| e.to_string())?;
                    let mut t = s.teammate(&made.id).map_err(|e| e.to_string())?.ok_or("the Pilot was not kept")?;
                    t.pilot.permission = Some(permission);
                    t.approval = Some(permission.mode());
                    s.put_teammate(&t).map_err(|e| e.to_string())?;
                }
                api.teammate_dm(made.id.clone(), None).map_err(|e| e.to_string())?;
                if cx.has_global::<nova_scenes::pages::settings::state::Ui>() {
                    cx.global_mut::<nova_scenes::pages::settings::state::Ui>().reload();
                }
                nova.go_to(nova_shell::Route::Dm(made.id.into()), window, cx);
            }
            Step::Work(who, what) => {
                let api = nova_data::api(cx).ok_or("no app data")?;
                // The chat's folder, inside the debug profile.
                let profile = std::env::var_os(PROFILE_ENV).map(PathBuf::from).ok_or("no debug profile")?;
                let dir = profile.join("work");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let dir = dir.canonicalize().map_err(|e| e.to_string())?.to_string_lossy().into_owned();
                let prompt = what.replace(" | ", "\n");
                let title = prompt.lines().next().unwrap_or_default().to_string();
                let tid = api.create_thread(title, "claude".into(), None, Some(dir.clone()), None).map_err(|e| e.to_string())?;
                // The chat is the Pilot's, as a side thread or ticket of its own is: Needs you names it as the asker.
                {
                    let s = api.store.lock().map_err(|e| e.to_string())?;
                    let t = s.teammate(who).map_err(|e| e.to_string())?.ok_or_else(|| format!("no Pilot {who}"))?;
                    s.add_message(tid, "agent", "teammate", &nova_data::sequence_core::teammates::marker(&t)).map_err(|e| e.to_string())?;
                }
                let (a, who) = (api.clone(), who.clone());
                let emit: nova_data::seq_shell::Emit = std::sync::Arc::new(|_| true);
                // Started and left to run: its question, if any, waits in Needs you.
                drop(nova_data::seq_shell::rt::spawn(async move {
                    let mode = nova_data::sequence_core::approval::Mode::Ask;
                    if let Err(e) = a.run_agent(tid, prompt, "claude".into(), mode, None, None, Some(dir), Some(true), None, Some(who), emit).await {
                        eprintln!("work: {e}");
                    }
                }));
            }
            Step::Channel(name, who) => {
                let api = nova_data::api(cx).ok_or("no app data")?;
                let c = {
                    let s = api.store.lock().map_err(|e| e.to_string())?;
                    let c = s.create_thread_as(name, "claude", None, "project", None).map_err(|e| e.to_string())?;
                    s.add_thread_person(c, "me", "Jordan Lee").map_err(|e| e.to_string())?;
                    s.add_thread_teammate(c, who, "me").map_err(|e| e.to_string())?.ok_or_else(|| format!("no Pilot {who}"))?;
                    c
                };
                nova.go_to(nova_shell::Route::Channel(nova_scenes::real::thread_key(c).into()), window, cx);
            }
            Step::Coding(who, title) => {
                let api = nova_data::api(cx).ok_or("no app data")?;
                let profile = std::env::var_os(PROFILE_ENV).map(PathBuf::from).ok_or("no debug profile")?;
                let dir = profile.join("code");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let dir = dir.canonicalize().map_err(|e| e.to_string())?.to_string_lossy().into_owned();
                let c = {
                    let s = api.store.lock().map_err(|e| e.to_string())?;
                    let c = s.create_thread_as(title, "claude", None, "chat", Some(&dir)).map_err(|e| e.to_string())?;
                    s.add_thread_person(c, "me", "Jordan Lee").map_err(|e| e.to_string())?;
                    s.add_thread_teammate(c, who, "me").map_err(|e| e.to_string())?.ok_or_else(|| format!("no Pilot {who}"))?;
                    c
                };
                nova.go_to(nova_shell::Route::Channel(nova_scenes::real::thread_key(c).into()), window, cx);
            }
            Step::Open(route) => {
                let r = nova_scenes::decode_route(route).ok_or_else(|| format!("no route {route}"))?;
                nova.go_to(r, window, cx);
            }
            Step::Relays(url) => {
                use nova_data::seq_shell::peers::machine::{PeersSettings, RelaysSetting};
                // Read by the node when it starts, so it never reaches a public relay; a node already up has used them.
                if nova_data::peers(cx).is_some() {
                    return Err("relays goes before anything starts peer chats".into());
                }
                let relays = url.as_ref().map_or(RelaysSetting::Off, |u| RelaysSetting::Custom(vec![u.clone()]));
                let d = cx.try_global::<nova_data::Data>().ok_or("no app data")?;
                let dir = d.paths.data.join("peers");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let mut db = nova_data::seq_shell::peers::store::PeerDb::open(&dir.join("peers.db"))?;
                db.write(|t| t.put("settings", &PeersSettings { relays, ..PeersSettings::default() }))?;
            }
            Step::GitHub(token) => {
                use nova_data::seq_shell::github_app as gh;
                gh::keep_debug(&*seq_vault::default_store(), &gh::Site::here(), token)?;
                nova_scenes::pages::settings::github::app_finish(Ok(()), cx);
            }
            Step::Folder(name) => {
                let api = nova_data::api(cx).ok_or("no app data")?;
                let profile = std::env::var_os(PROFILE_ENV).map(PathBuf::from).ok_or("no debug profile")?;
                let dir = profile.join(name);
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                api.devices_set_folder(dir.to_string_lossy().into_owned())?;
            }
            // A step routed here that the root does not run fails the script rather than passing as done.
            other => return Err(format!("{other:?} is not a step the root view runs")),
        }
        Ok(())
    });
    r.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
    }

    /// A normal launch never reads a script: without a debug profile the variable is ignored, whatever it names.
    #[test]
    fn a_script_runs_only_in_a_debug_profile() {
        assert_eq!(requested(env(&[(ENV, "/tmp/walk.txt")])), None, "a normal launch");
        assert_eq!(requested(env(&[(ENV, "/tmp/walk.txt"), (PROFILE_ENV, "")])), None, "an empty profile is none");
        assert_eq!(requested(env(&[(PROFILE_ENV, "/tmp/p")])), None, "a profile with no script");
        assert_eq!(requested(env(&[(ENV, "/tmp/walk.txt"), (PROFILE_ENV, "/tmp/p")])), Some(PathBuf::from("/tmp/walk.txt")));
        let after = [(ENV, "/tmp/walk.txt"), (PROFILE_ENV, "/tmp/p"), (RELAUNCH_SCRIPT_ENV, "/tmp/after.txt")];
        assert_eq!(requested(env(&after)), Some(PathBuf::from("/tmp/walk.txt")), "the first launch runs the first script");
        let relaunched = [after[0], after[1], after[2], (nova_data::seq_shell::update::RELAUNCH_ENV, "1")];
        assert_eq!(requested(env(&relaunched)), Some(PathBuf::from("/tmp/after.txt")), "Restart now's launch runs the second");
        assert_eq!(out_dir(Path::new("/tmp/s/walk.txt"), env(&[])), PathBuf::from("/tmp/s"));
        assert_eq!(out_dir(Path::new("/tmp/s/walk.txt"), env(&[(OUT_ENV, "/tmp/o")])), PathBuf::from("/tmp/o"));
    }

    /// The shot's RGB, made in place, is the window's RGBA with its alpha dropped, as `to_rgb8` made it.
    #[cfg(feature = "shot")]
    #[test]
    fn a_shot_drops_only_the_alpha() {
        let rgba = image::RgbaImage::from_fn(5, 3, |x, y| image::Rgba([x as u8 * 40, y as u8 * 70, (x * y) as u8, 128 + x as u8]));
        assert_eq!(rgb_in_place(rgba.clone()), image::DynamicImage::ImageRgba8(rgba).to_rgb8());
    }

    /// A step at an element's centre moves the window's pointer there, so it goes through the
    /// window. `hover` went to the root view's update, which ran nothing for it, and a strip's hover card never opened
    /// while the script logged the step as done. The control: the app's own steps still go to the root.
    #[test]
    fn a_step_at_an_element_goes_through_the_window() {
        let steps = parse("click a\nhover a\npress a\nrelease a\nscroll a 40\ntype x\nkey enter").unwrap();
        for s in &steps {
            assert_eq!(route(s), Route::Window, "{s:?} is input, so the window runs it");
        }
        for s in parse("connect claude\npilot Ada\nchannel site ada\ncoding ada Fix the form\nopen new\nrelays off\ngithub fake_ana\nfolder desk").unwrap() {
            assert_eq!(route(&s), Route::Root, "{s:?} is the app's");
        }
    }

    /// Lane ONBOARD (Dec 1): a debug profile never sees the person's own Chrome, so the first run's Chrome row could not
    /// be shot. `chrome off` stages an installed Chrome whose remote debugging is off, and `chrome on` one that listens;
    /// the window runs it. Any other word is refused.
    #[test]
    fn chrome_stages_the_persons_own_browser() {
        assert_eq!(parse("chrome off\nchrome on").unwrap(), [Step::Chrome(false), Step::Chrome(true)]);
        assert_eq!(route(&Step::Chrome(false)), Route::Window);
        assert!(parse("chrome maybe").is_err(), "only on or off");
    }

    /// A native file dialog cannot be driven from the window: `pick export|import` hands that button's next dialog its
    /// file, and only that one's.
    #[test]
    fn pick_names_the_next_team_file() {
        assert_eq!(parse("pick import ~/Team files/Studio.nova-team.json").unwrap(), [Step::Pick(false, "~/Team files/Studio.nova-team.json".into())]);
        assert_eq!(parse("pick export ~/Out.nova-team.json").unwrap(), [Step::Pick(true, "~/Out.nova-team.json".into())]);
        assert_eq!(route(&Step::Pick(false, "x".into())), Route::Window);
        assert!(parse("pick").is_err(), "a button and a path are needed");
        assert!(parse("pick import").is_err(), "a path is needed");
        assert!(parse("pick ~/Studio.nova-team.json").is_err(), "the button it is for is named");
        assert!(!draws_first(&Step::Pick(false, "x".into())), "it changes nothing drawn");
    }

    /// A `wait 500` after a change used to pause on an undrawn window: the shot after it was the first frame of the
    /// motion the change began (a menu at opacity 0). Both waits now draw a frame first, so the pause runs the motion out.
    #[test]
    fn a_wait_draws_a_frame_before_it_pauses() {
        assert!(draws_first(&Step::WaitMs(500)), "a timed wait draws");
        assert!(draws_first(&Step::WaitFor("composer".into())), "control: a wait for an element draws, as it always did");
        for s in parse("click a\ntheme dark\nshot a\nquit").unwrap() {
            assert!(!draws_first(&s), "{s:?} draws nothing before it runs");
        }
    }

    /// Two runs linked by their GitHub account (verify-nova's `linked`): the peer network kept on this machine, the
    /// sign-in to a fake GitHub and the work folder are the app's own steps, each with its word.
    #[test]
    fn linking_by_account_has_its_preconditions() {
        assert_eq!(parse("relays off\ngithub fake_ana\nfolder desk").unwrap(), [Step::Relays(None), Step::GitHub("fake_ana".into()), Step::Folder("desk".into())]);
        assert_eq!(parse("relays https://127.0.0.1:4433\nrelays https://[::1]:4433/").unwrap(), [Step::Relays(Some("https://127.0.0.1:4433".into())), Step::Relays(Some("https://[::1]:4433/".into()))]);
        for far in ["relays on", "relays https://relay.example.com", "relays https://127.0.0.1:4433@relay.example.com", "relays http://127.0.0.1:4433", "relays https://localhost:4433", "relays https://127.0.0.1.example.com:4433"] {
            assert!(parse(far).unwrap_err().contains("a relay on this machine"), "{far}");
        }
        assert!(parse("github").unwrap_err().contains("github needs a made-up token"));
        assert!(parse("folder").unwrap_err().contains("folder needs a folder name"));
        // The folder stays inside the debug profile: a name that climbs out or names another place is refused.
        for out in ["folder ../..", "folder ..", "folder .", "folder a/b", "folder a\\b", "folder /tmp", "folder C:x"] {
            assert!(parse(out).unwrap_err().contains("one folder name"), "{out}");
        }
        assert_eq!(parse("folder Desk 2").unwrap(), [Step::Folder("Desk 2".into())], "control: a plain name");
    }

    /// Linking by code across two runs: one window notes the code its handle carries, the other types it from that
    /// file. Only a handle with the prefix and a value counts; a file not written yet, or empty, is not ready.
    #[test]
    fn a_code_shown_on_one_run_is_typed_on_another() {
        assert_eq!(
            parse("note pairing-code /tmp/p/share/code\ntypefile /tmp/p/share/code").unwrap(),
            [Step::Note("pairing-code".into(), "/tmp/p/share/code".into()), Step::TypeFile("/tmp/p/share/code".into())]
        );
        assert!(parse("note pairing-code").unwrap_err().contains("note <prefix> <file>"));
        assert!(parse("typefile").unwrap_err().contains("typefile needs a file"));
        assert_eq!(route(&Step::Note("a".into(), "f".into())), Route::Runner, "it waits for the handle, as wait does");
        assert_eq!(route(&Step::TypeFile("f".into())), Route::Runner, "it waits for the file");
        // The other run's done file: the first computer stays up until the second has linked, with no fixed pause.
        assert_eq!(parse("waitfile /tmp/p/share/linked").unwrap(), [Step::WaitFile("/tmp/p/share/linked".into())]);
        assert!(parse("waitfile").unwrap_err().contains("waitfile needs a file"));
        assert_eq!(route(&Step::WaitFile("f".into())), Route::Runner, "it waits for the file");
        assert!(!draws_first(&Step::WaitFile("f".into())), "it changes nothing drawn");
        let names = ["pairing", "pairing-code", "pairing-copy", "pairing-code:K7M2QX"];
        assert_eq!(noted(names.iter().copied(), "pairing-code"), Some("K7M2QX".into()));
        assert_eq!(noted(["pairing-code", "pairing-code:"].into_iter(), "pairing-code"), None, "control: no value, nothing noted");
        assert_eq!(noted(["pairing-codex:1"].into_iter(), "pairing-code"), None, "control: another handle");
        let dir = std::env::temp_dir().join(format!("script-note-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("code");
        assert_eq!(kept(&file), None, "not written yet");
        std::fs::write(&file, "").unwrap();
        assert_eq!(kept(&file), None, "empty");
        std::fs::write(&file, "K7M2QX\n").unwrap();
        assert_eq!(kept(&file), Some("K7M2QX".into()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_script_reads_one_step_a_line() {
        let steps = parse("# walk\nconnect claude\npilot Ada\npilot Bo ask_first\nwork bo ASK Bash touch notes.md\nchannel site launch ada\nopen dm:ada\n\ntype look into it\nsend\nclick details-compact\nrightclick sb-meta-place-n1\nhover msg-chip-0\nclock 0\npress sb-toggle\nclock 48\nrelease sb-toggle\nclock off\nwait 500\nwait details-pane\ntheme dark\nsize large\nwindow 720 480\nscroll chat-list 600\nshot 01-dm\nquit\n").unwrap();
        assert_eq!(
            steps,
            [
                Step::Connect("claude".into()),
                Step::Pilot("Ada".into()),
                Step::PilotAs("Bo".into(), "ask_first".into()),
                Step::Work("bo".into(), "ASK Bash touch notes.md".into()),
                Step::Channel("site launch".into(), "ada".into()),
                Step::Open("dm:ada".into()),
                Step::Type("look into it".into()),
                Step::Key("enter".into()),
                Step::Click("details-compact".into()),
                Step::RightClick("sb-meta-place-n1".into()),
                Step::Hover("msg-chip-0".into()),
                Step::Clock(Some(0)),
                Step::Press("sb-toggle".into()),
                Step::Clock(Some(48)),
                Step::Release("sb-toggle".into()),
                Step::Clock(None),
                Step::WaitMs(500),
                Step::WaitFor("details-pane".into()),
                Step::Theme(true),
                Step::Size("large".into()),
                Step::Window(720, 480),
                Step::Scroll("chat-list".into(), 600),
                Step::Shot("01-dm".into()),
                Step::Quit,
            ]
        );
        assert!(parse("fly away").unwrap_err().contains("unknown step fly"));
        assert!(parse("click").unwrap_err().contains("click needs a selector"));
        assert!(parse("hover").unwrap_err().contains("hover needs a selector"));
        assert!(parse("work bo").unwrap_err().contains("work <pilot> <prompt>"));
        assert_eq!(parse("pilot Ada Lovelace").unwrap(), [Step::Pilot("Ada Lovelace".into())], "a name of two words");
        assert_eq!(parse("coding ada Fix the form").unwrap(), [Step::Coding("ada".into(), "Fix the form".into())], "a coding thread's title keeps its words");
        assert!(parse("theme blue").is_err());
        assert!(parse("clock soon").unwrap_err().contains("clock soon"));
        assert!(parse("scroll chat-list far").unwrap_err().contains("scroll far"));
        assert!(parse("window 720").unwrap_err().contains("window <width> <height>"));
        assert!(parse("window wide 480").unwrap_err().contains("window wide"));
    }
}
