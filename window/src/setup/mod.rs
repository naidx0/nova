//! How this program came to be here, that there is only one window for each folder of work, and how it makes room for a
//! newer one. All of it is `nova-setup`; here is what needs the window. Only a program that was packed settles down on a
//! computer: one that was just built runs where it lies.

mod engine;
pub mod known;
#[cfg(target_os = "macos")]
mod mac;
mod off;
mod one;
mod place;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod waits;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, OnceLock, mpsc};

use nova_desk::View;
use nova_model::{Kind, ThingId};
use nova_setup::Version;
use stencil_ui::{Document, NodeId, ui};
use tokio::sync::Notify;

use crate::clock;
use crate::control::switch_line;
use crate::nova::{HERE, Nova, Post};
use crate::over;
use crate::press::press;
use engine::Runs;
pub use off::trouble;
use one::One;
#[cfg(all(windows, feature = "harness"))]
pub use one::report_release;
pub use place::Here;
use place::{Begun, Line, Look};
pub use place::{data, here, settles, sites};

pub const LINK: &str = "nova:";
const NEWER: &str = "Update by itself";
/// The button for what is new. It stands there in every copy of Nova, so whoever looks for updates is led to it.
pub const NEWS: &str = "nova-news";
const RELEASES: &str = "https://github.com/naidx0/nova/releases";
/// A window to tell, and whether the person just switched checks back on.
static WINDOWS: OnceLock<mpsc::Sender<(Post, bool)>> = OnceLock::new();
/// So long the line at the bottom says what the update waits for.
const ONCE: std::time::Duration = std::time::Duration::from_secs(20);

/// What the bottom line says about this program itself, and the link that somebody pressed in another one.
#[derive(Default)]
pub struct Said {
    line: Line,
    look: Look,
    engine: Option<Runs>,
    /// What the engine waits for was said. After that it stands only in the settings.
    told: bool,
    /// The person does not want to wait for the engine: see `engine`.
    now: Arc<Notify>,
    shown: bool,
    /// The engine has said what there is. A link can be what starts the window, and then it is there before that.
    listed: bool,
    link: Option<String>,
    goes: Option<Goes>,
}

/// Before everything: the words that this program goes on with, or how it ends when it only answers.
pub fn words(args: Vec<String>) -> Result<Vec<String>, ExitCode> {
    let inner = |word: &str| {
        ["host", "mcp", nova_windows::MAY_SEE, nova_setup::SHADERS].contains(&word)
            || nova_chrome::is_call(word)
            || stencil_window::cli::child_flag(word)
    };
    match known::answer(&args, inner) {
        None => Ok(args),
        Some(_) if place::is_handed(&args) => Ok(known::kept(&args)),
        Some(answer) => Err(ExitCode::from(answer.says())),
    }
}

/// Before anything else of the window: is this the program that should show it? If not, how it ends. `folder`: where it
/// keeps its work when it has no place of its own.
pub fn begin(args: &[String], folder: Option<PathBuf>) -> Result<Option<ExitCode>, String> {
    let data = match place::begin(args, |places| One::of(&places.data, args))? {
        Begun::Window(Some(here)) => here.data(),
        Begun::Window(None) => {
            let Some(data) = folder else { return Ok(None) };
            #[cfg(target_os = "macos")]
            if let Some(code) = mac::begin(&data, args) {
                return Ok(Some(code));
            }
            #[cfg(not(target_os = "macos"))]
            if !nova_setup::Only::claim(&One::of(&data, args)) {
                return Ok(Some(ExitCode::SUCCESS));
            }
            data
        }
        Begun::Done(code) => return Ok(Some(code)),
        Begun::Off { home, quiet, work } => return off::off(&home, quiet, work).map(|()| Some(ExitCode::SUCCESS)),
    };
    One::of(&data, args).hears();
    Ok(None)
}

/// The engine works on without a window. On a Mac it goes when the person throws Nova away.
#[cfg(target_os = "macos")]
pub fn goes_with_the_app(folder: &std::path::Path) {
    mac::goes_with_the_app(folder);
}

/// The window has closed and everything is kept. When it made room, the version that counts opens now.
pub fn after() {
    place::after(|places| One::of(&places.data, &[]));
}

/// This window closes, and keeps what is to be kept.
pub fn closes() {
    one::closes();
}

/// This window is on its way out, and one that it opens takes its place.
pub fn leaves() {
    one::leaves();
}

/// The engine that runs in this folder may be of another version. That one goes when nobody needs it any more.
pub fn change_engine(nova: &Nova, program: PathBuf) {
    let (post, now, folder) = (nova.post(), nova.see::<Said>().now.clone(), nova.data.clone());
    std::thread::spawn(move || {
        engine::change(&folder, &program, &now, |runs| post.send(move |nova| waits(nova, runs)));
    });
}

fn waits(nova: &mut Nova, runs: Option<Runs>) {
    let said = nova.see::<Said>();
    if said.engine == runs {
        return;
    }
    if said.engine.is_none() && !said.told {
        let post = nova.post();
        std::thread::spawn(move || {
            std::thread::sleep(ONCE);
            post.send(|nova| nova.my::<Said>().told = true);
        });
    }
    nova.my::<Said>().engine = runs;
}

/// What the update waits for, by name.
fn waiting(nova: &Nova) -> Option<String> {
    let works = nova.desk.things().filter(|it| it.busy() && matches!(it.kind, Kind::Thread { .. }));
    let here = works.filter(|it| nova.desk.road_of(it.id) == Some(HERE));
    Some(nova.see::<Said>().engine.as_ref()?.words(here.map(|it| it.name.clone()).collect()))
}

/// In the settings: what waits, and whether new versions come by themselves. The second only where they can come from.
pub fn update(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let (waits, looks, said) = (waiting(nova), place::looks(), nova.see::<Said>());
    let ready = if let Line::Ready(version) = &said.line { Some(*version) } else { None };
    let busy = matches!(said.look, Look::Looks | Look::Comes);
    ui!(retain doc, at =>
        <div>
            <div class="settings-line settings-told">
                <span>{concat!("Nova ", env!("CARGO_PKG_VERSION"))}<span class="settings-about" role="status">{|doc: &mut Document, at| stands(doc, at, said, looks)}</span></span>
                <button id={NEWS} class="act bare" on:click={press(move |n| news(n, ready))}>"What is new"</button>
                if ready.is_some() { <button id="newer-opens" class="act" title="Close this window and open the new version where you were" on:click={press(change)}>"Restart"</button> }
                else if looks == Some(true) { <button id="newer-look" class="act" disabled={busy} on:click={press(checks)}>"Check"</button> }
                else if looks.is_none() { <button id="newer-gets" class="act" on:click={press(|n| crate::broke::opens(n, format!("{RELEASES}/latest"), "The newest Nova"))}>"Get the newest"</button> }
            </div>
            if let Some(words) = &waits { <div class="settings-line"><span>{words}</span><button id="update-now" class="act" on:click={press(finish)}>"Finish now"</button></div> }
            if let Some(looks) = looks { <div>{|doc: &mut Document, at| switch_line(doc, at, "settings-line settings-told", (NEWER, None), ("newer", NEWER), looks, switch_updates)}</div> }
        </div>
    )
}

/// Whether this is the newest, in a few words.
fn stands(doc: &mut Document, at: NodeId, said: &Said, looks: Option<bool>) -> NodeId {
    let words = match (&said.line, said.look) {
        _ if looks.is_none() => "This copy does not update itself".into(),
        _ if looks == Some(false) => "Updates are off".into(),
        (Line::Ready(version), _) => format!("Nova {version} is ready"),
        (_, Look::Looks) => "Checking".into(),
        (_, Look::Comes) => "Getting the new version".into(),
        (Line::Refused(why), _) => why.clone(),
        (_, Look::Away) => "No connection to check".into(),
        (_, Look::Not) => "Checks every hour".into(),
        (_, Look::Looked(then)) => {
            return clock::tells(doc, at, then, |ms| format!("Up to date, checked {}", nova_desk::words::passed(ms)));
        }
    };
    ui!(retain doc, at => <span>{words}</span>)
}

/// What is new in the version that waits, or in this one.
fn news(nova: &mut Nova, ready: Option<Version>) {
    let version = ready.map_or_else(|| env!("CARGO_PKG_VERSION").to_owned(), Version::whole);
    crate::broke::opens(nova, format!("{RELEASES}/tag/v{version}"), "What is new in Nova");
}

fn checks(nova: &mut Nova) {
    if let Some(windows) = WINDOWS.get() {
        nova.my::<Said>().look = Look::Looks;
        let _ = windows.send((nova.post(), true));
    }
}

fn switch_updates(nova: &mut Nova) {
    place::look_or_not();
    let said = nova.my::<Said>();
    (said.line, said.look) = (Line::Nothing, Look::Not);
    if place::looks() == Some(true) {
        checks(nova);
    }
}

/// What stands in the settings before somebody takes Nova off: what goes and what stays, and whether the work goes too.
struct Goes {
    size: String,
    /// What is lost with the work.
    lost: String,
    work: bool,
}

/// In the settings, for every system. The first press says what goes, the second does it.
pub fn away(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let (can, goes) = (here().is_some(), nova.see::<Said>().goes.as_ref());
    ui!(retain doc, at =>
        <div>
            if can { <div class="settings-line"><span>"Take Nova off this computer"</span>
                <button id="take-off" class="act" aria-expanded={goes.is_some()} on:click={press(offers)}>{if goes.is_some() { "Cancel" } else { "Take off" }}</button></div> }
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, goes.is_some(), |doc, at| {
                let Some(it) = goes else { return at };
                ui!(retain doc, at => <div><div class="settings-line settings-told"><span class="settings-about settings-goes">{format!("Your work {} ({})", if it.work { "goes" } else { "stays" }, it.size)}</span></div>
                <div>{|doc: &mut Document, at| switch_line(doc, at, "settings-line settings-told", ("Delete my work too", it.work.then_some(it.lost.as_str())), ("take-work", "Delete my work too"), it.work, |nova| {
                    if let Some(it) = &mut nova.my::<Said>().goes { it.work = !it.work; }
                })}</div>
                <div class="settings-line"><span></span><button id="takes-off" class="act" class:device-sure={it.work} on:click={press(goes_now)}>{if it.work { "Take Nova off and delete my work" } else { "Take Nova off" }}</button></div></div>)
            })}
        </div>
    )
}

fn offers(nova: &mut Nova) {
    if nova.my::<Said>().goes.take().is_some() {
        return;
    }
    // How much work there is takes a while to count.
    let (post, data) = (nova.post(), nova.data.clone());
    std::thread::spawn(move || {
        let (size, lost) = off::with_the_work(&data);
        post.send(|nova| {
            nova.my::<Said>().goes = Some(Goes { size, lost, work: false });
            // It is the last line of the settings, and what comes under it would lie below their edge.
            nova.later(|doc, _| {
                if let Some(it) = doc.get_element_by_id("takes-off") {
                    crate::unroll::keeps(doc, it);
                }
            });
        });
    });
}

fn goes_now(nova: &mut Nova) {
    let Some(goes) = nova.my::<Said>().goes.take() else { return };
    if let Some(Err(why)) = here().map(|it| it.goes(goes.work)) {
        nova.tell(format!("Nova could not be taken off: {why}."));
    }
}

/// The window was drawn for the first time.
pub fn shown(nova: &mut Nova) {
    // Whoever asks for `my` is drawn again, and this comes with every picture.
    if nova.see::<Said>().shown {
        return;
    }
    nova.my::<Said>().shown = true;
    over::larges::rest(nova);
    #[cfg(target_os = "macos")]
    {
        mac::shown();
        tells(nova);
    }
    if let Some(words) = place::stays_out() {
        nova.warn(words, false);
    }
    let Some(here) = here() else { return };
    // The small window keeps the process alive. Only one downloader may append to the partial file.
    let windows = WINDOWS.get_or_init(|| {
        let (send, receive) = mpsc::channel();
        let first = nova.post();
        std::thread::spawn(move || {
            if let Some(words) = here.said() {
                first.send(|nova| nova.tell(words));
            } else if let Some(version) = here.is_new() {
                first.send(move |nova| {
                    nova.tell_with(format!("Nova is now {version}"), "What is new", |n| news(n, None));
                });
            }
            drop(first);
            here.shown();
            place::look(here, receive, |post: &Post, how, line| {
                post.send(move |nova| {
                    let said = nova.my::<Said>();
                    if place::looks() != Some(true) {
                        (said.line, said.look) = (Line::Nothing, Look::Not);
                        return;
                    }
                    said.look = how;
                    if let Some(line) = line {
                        said.line = line;
                    }
                })
            });
        });
        send
    });
    let _ = windows.send((nova.post(), false));
}

/// Somebody opened Nova again, perhaps with a link: this window comes to the front, or makes room for a newer one.
pub fn again(nova: &mut Nova, args: &[String]) {
    if let Some(here) = here() {
        if here.replaces(args, false) {
            return over::larges::all_close(nova);
        }
        if let Some(words) = here.said() {
            nova.tell(words);
        }
    }
    #[cfg(target_os = "macos")]
    tells(nova);
    nova.system(|host| host.activate_app());
    links(nova, args);
}

#[cfg(target_os = "macos")]
fn tells(nova: &mut Nova) {
    if let Some(words) = mac::words() {
        nova.tell(words);
    }
}

/// `nova://9f3ab2`, pressed in another program, shows what it names. It comes from anywhere, so it can only show something
/// and never do anything.
pub fn links(nova: &mut Nova, args: &[String]) {
    if let Some(link) = args.iter().rfind(|a| a.starts_with(LINK)) {
        nova.my::<Said>().link = Some(link.clone());
        go(nova);
    }
}

/// The engine has said what there is.
pub fn listed(nova: &mut Nova) {
    if !nova.see::<Said>().listed {
        nova.my::<Said>().listed = true;
        go(nova);
    }
}

fn go(nova: &mut Nova) {
    if !nova.see::<Said>().listed {
        return;
    }
    let Some(link) = nova.my::<Said>().link.take() else { return };
    let end = link.trim_start_matches(LINK).trim_matches('/');
    let from = nova.desk.nova().unwrap_or(ThingId(Default::default()));
    let link = format!("{LINK}{end}");
    // Another window has it open already.
    if let Some(view) = nova.desk.named_by(from, &link).map(View::Thing).filter(|it| over::elsewhere(nova, *it)) {
        return nova.system(move |host| over::leads(host, view));
    }
    nova.act_then_type(|desk| desk.follow(from, &link));
}

/// There is something to say beside the gear.
pub fn says(nova: &Nova) -> bool {
    let said = nova.see::<Said>();
    said.engine.is_some() && !said.told || !matches!(said.line, Line::Nothing)
}

/// Beside the gear, in the line at the bottom.
pub fn lines(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let said = nova.see::<Said>();
    let engine = waiting(nova).filter(|_| !said.told);
    let ready = if let Line::Ready(version) = &said.line { Some(format!("Nova {version} is ready")) } else { None };
    let refused = if let Line::Refused(why) = &said.line { Some(why) } else { None };
    ui!(retain doc, at =>
        <div class="foot-news" role="status">
            if let Some(words) = &ready {
                <button id="ready" class="act bare" title="Close this window and open the new version where you were"
                    on:click={press(change)}>{words}</button>
            }
            if let Some(words) = refused { <span class="foot-refused fades" title={words}>{words}</span> }
            if let Some(words) = &engine {
                <span class="foot-refused fades" title={words}>{words}</span>
                <button id="engine-changes" class="act bare foot-still" on:click={press(finish)}>"Finish now"</button>
            }
        </div>
    )
}

/// The one press. The window closes with everything kept, and the new one opens where it was.
fn change(nova: &mut Nova) {
    let Some(here) = here() else { return };
    match here.take() {
        Ok(()) => {
            nova.my::<Said>().line = Line::Nothing;
            over::larges::all_close(nova);
        }
        Err(why) => nova.tell(format!("Nova could not change over: {why}.")),
    }
}

/// What it waits for stands beside the button, and that is cut off.
fn finish(nova: &mut Nova) {
    let said = nova.my::<Said>();
    said.engine = None;
    said.now.notify_one();
}
