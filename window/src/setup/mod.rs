//! How this program came to be here, that there is only one window for each folder of work, and how it makes room for a
//! newer one. All of it is `nova-setup`; here is what needs the window. Only a program that was packed settles down on a
//! computer: one that was just built runs where it lies.

mod behind;
mod both;
#[cfg(test)]
mod both_tests;
mod engine;
pub mod known;
#[cfg(target_os = "macos")]
mod mac;
mod off;
mod one;
mod place;
mod stands;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod waits;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, OnceLock, mpsc};

use nova_desk::View;
use nova_model::{HowNew, Kind, ThingId, Up};
use nova_setup::Version;
use stencil_ui::{Document, NodeId, ui};
use tokio::sync::Notify;

use crate::clock;
use crate::control::switch_line;
use crate::devices;
use crate::nova::{HERE, Nova, Post};
use crate::over;
use crate::press::press;
use crate::signs;
pub use behind::{BEHIND, brings, run as behind};
pub use both::{draw as others, knows, turn};
use engine::Runs;
pub use off::trouble;
use one::One;
#[cfg(all(windows, feature = "harness"))]
pub use one::report_release;
pub use place::Here;
#[cfg(test)]
pub use place::tests::here_for_a_test;
use place::{Begun, Line, Look};
pub use place::{command, data, here, settles, sites};
use stands::{Does, Say, Small, State};

pub const LINK: &str = "nova:";
const NEWER: &str = "New versions come by themselves.";
/// The button for what is new. It stands there in every copy of Nova, so whoever looks for updates is led to it.
pub const NEWS: &str = "nova-news";
const RELEASES: &str = "https://github.com/naidx0/nova/releases";
/// A window to tell, and whether the person just switched checks back on.
static WINDOWS: OnceLock<mpsc::Sender<(Post, bool)>> = OnceLock::new();
/// So long the line at the bottom says what the update waits for.
const ONCE: std::time::Duration = std::time::Duration::from_secs(20);
/// So long it says that this one is new.
const NEW: std::time::Duration = std::time::Duration::from_secs(10);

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
    /// This version showed its first window just now, after an older one.
    new: Option<Version>,
    /// One that did not open here, and whether that was read, or said in a window before.
    back: Option<(Version, bool)>,
    link: Option<String>,
    goes: Option<Goes>,
    /// The engine that runs here is the one of this version.
    fits: bool,
    /// The person wants the newest here from another computer, and this window has it. What that one heard last.
    far: Option<HowNew>,
}

/// Before everything: the words that this program goes on with, or how it ends when it only answers.
pub fn words(args: Vec<String>) -> Result<Vec<String>, ExitCode> {
    let inner = |word: &str| {
        ["host", "mcp", BEHIND, nova_windows::MAY_SEE, nova_setup::SHADERS].contains(&word)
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
        post.send(|nova| {
            nova.my::<Said>().fits = true;
            tells_far(nova);
        });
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
    tells_far(nova);
}

/// How Nova stands, for the line at the bottom and for the settings.
fn stands(nova: &Nova) -> stands::State {
    let said = nova.see::<Said>();
    let works = nova
        .desk
        .things()
        .filter(|_| said.engine.is_some())
        .filter(|it| it.busy() && matches!(it.kind, Kind::Thread { .. }));
    let here = works.filter(|it| nova.desk.road_of(it.id) == Some(HERE)).map(|it| it.name.clone()).collect();
    stands::state(said, place::looks(), place::mine(), here)
}

fn does(what: Does) -> impl Fn(&mut Nova) + Copy {
    move |nova| match what {
        Does::Update => change(nova),
        Does::Finish => finish(nova),
        Does::Check => checks(nova),
        Does::News => news(nova, None),
        Does::Tell => crate::broke::tell(nova),
        Does::Seen => {
            if let Some((_, seen)) = &mut nova.my::<Said>().back {
                *seen = true;
            }
        }
        Does::Get => crate::broke::opens(nova, format!("{RELEASES}/latest"), "The newest Nova"),
    }
}

/// In the settings, over the lines of the computers: which Nova is the newest, or what comes, and what is new in it. What a
/// computer does about it stands in its own line.
pub fn update(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let state = stands(nova);
    let (_, mut say) = state.says();
    let newest = both::newest(nova);
    // The list of new versions is not all that is known: another computer can have a newer one.
    let set = state.set();
    let older = matches!(set, State::Newest(_) | State::New(_)) && newest > place::mine();
    if older || matches!(set, State::Newest(Some(_)) | State::New(_)) {
        say.words = format!("Latest version: {newest}");
    }
    let goes = older && both::is_for_this(nova);
    let does_it = say.does.filter(|it| *it != Does::Update && !goes);
    let all = both::over_all(nova);
    let ready = ready(nova);
    let id = does_it.map_or("", |it| match it {
        Does::Update => "newer-opens",
        Does::Finish => "update-now",
        Does::Check => "newer-look",
        Does::News => "newer-news",
        Does::Tell => "newer-tells",
        Does::Seen => "newer-seen",
        Does::Get => "newer-gets",
    });
    let turns = say.small == Some(Small::Turns);
    // Nothing beside it jumps for the moment in which there is nothing to press.
    let rests = matches!(set, State::Looks | State::Comes(..));
    let node = ui!(retain doc, at =>
        <div class="settings-line update-over">
            <span class="update-stands" role="status">
                if turns { <span class="update-turns">{|doc: &mut Document, at| signs::waits(doc, at)}</span> }
                <span class="update-words">{&say.words}</span>
                if let Some(Small::Under(words)) = say.small { <span class="settings-about">{words}</span> }
            </span>
            <button id={NEWS} class="act bare" on:click={press(move |n| news(n, ready))}>"What is new"</button>
            for it in does_it, key = it.word() { <button id={id} class="act update-does" class:bare={it == Does::Check} on:click={press(does(it))}>{it.word()}</button> }
            if rests { <span class="act bare update-rests" aria-hidden="true">{Does::Check.word()}</span> }
            if let Some(will) = all { {|doc: &mut Document, at| both::button(doc, at, "Update all", &will)} }
        </div>
    );
    let words = doc.children(node)[0];
    match say.small {
        Some(Small::Ago(then)) => {
            clock::names(doc, words, "title", then, |ms| format!("Checked {}", nova_desk::words::passed(ms)));
        }
        _ => clock::forgets(doc, words, "title", say.tip.as_deref().unwrap_or_default()),
    }
    node
}

/// Whether new versions come without a press. Only where they can come from.
pub fn comes(doc: &mut Document, at: NodeId) -> NodeId {
    ui!(retain doc, at =>
        <div>if let Some(looks) = place::looks() { <div>{|doc: &mut Document, at| switch_line(doc, at, "settings-line", (NEWER, None), ("newer", NEWER), looks, switch_updates)}</div> }</div>
    )
}

/// In the line of this computer: the one that is ready here opens.
fn opens(doc: &mut Document, at: NodeId) -> NodeId {
    ui!(retain doc, at => <button id="newer-opens" class="act update-does main" on:click={press(does(Does::Update))}>{Does::Update.word()}</button>)
}

/// The name of the line in the Mac's own menu Nova, where everybody looks for it.
#[cfg(any(target_os = "macos", test))]
pub const MENU: &str = "updates";

/// The menus of the Mac's bar: what every program has, and under About whether there is a newer Nova.
#[cfg(any(target_os = "macos", test))]
pub fn bar(ready: Option<Version>) -> stencil_platform::Menu {
    use stencil_platform::{Action, Menu, Submenu};
    let words = ready.map_or_else(|| "Check for Updates…".into(), |version| format!("Update to {version}…"));
    let mut bar = Menu::standard();
    bar.items[0] = Submenu::app_menu(Menu::new().item(Action::new(MENU, words))).into();
    bar
}

/// The version that a press on Update opens.
pub fn ready(nova: &Nova) -> Option<Version> {
    if let Line::Ready(version) = nova.see::<Said>().line { Some(version) } else { None }
}

/// That line was pressed. The settings open where they say it, and it looks, unless one is here already.
#[cfg(any(target_os = "macos", test))]
pub fn asked(nova: &mut Nova) {
    if ready(nova).is_none() && place::looks() == Some(true) {
        checks(nova);
    }
    to_line(nova);
}

/// To the line of this Nova, and never to the button there that stops the sessions.
pub fn to_line(nova: &mut Nova) {
    let list = crate::control::List::Computers;
    crate::control::to_row(
        nova,
        list,
        false,
        ".settings-page .update-does:not(#update-now), .settings-page #newer".into(),
    );
}

/// What is new in the version that waits, or in this one.
fn news(nova: &mut Nova, ready: Option<Version>) {
    nova.my::<Said>().new = None;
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
pub const OFF: &str = "Take Nova off this computer";

pub fn can_go() -> bool {
    here().is_some()
}

pub fn away(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let (can, goes) = (here().is_some(), nova.see::<Said>().goes.as_ref());
    ui!(retain doc, at =>
        <div>
            if can { <div class="settings-line"><span>{OFF}</span>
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
    both::shown(nova);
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
    if WINDOWS.get().is_some() {
        // The first one says it at the bottom. This one knows it for the settings.
        nova.my::<Said>().back = here.is_bad(None).map(|(version, _)| (version, true));
    }
    let windows = WINDOWS.get_or_init(|| {
        let (send, receive) = mpsc::channel();
        let first = nova.post();
        std::thread::spawn(move || {
            let said = here.said();
            let bad = here.is_bad(said.as_deref());
            // Said once ever, so not asked for while something else is said.
            let new = if said.is_none() { here.is_new() } else { None };
            first.send(move |nova| {
                nova.my::<Said>().back = bad.map(|(version, now)| (version, !now));
                nova.my::<Said>().new = new;
                if let Some(words) = said.filter(|_| !bad.is_some_and(|(_, now)| now)) {
                    nova.tell(words);
                }
            });
            if new.is_some() {
                std::thread::spawn(move || {
                    std::thread::sleep(NEW);
                    first.send(|nova| nova.my::<Said>().new = None);
                });
            }
            here.shown();
            place::look(here, receive, |post: &Post, how, line| {
                post.send(move |nova| {
                    let said = nova.my::<Said>();
                    if place::looks() != Some(true) {
                        (said.line, said.look) = (Line::Nothing, Look::Not);
                        tells_far(nova);
                        return both::news(nova);
                    }
                    said.look = how;
                    if let Some(line) = line {
                        said.line.takes(line);
                    }
                    tells_far(nova);
                    both::news(nova);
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

/// Where one who was in no session comes from, and the link as the desk reads it.
fn whole(nova: &Nova, link: &str) -> (ThingId, String) {
    let end = link.trim().trim_start_matches(LINK).trim_matches('/');
    (nova.desk.nova().unwrap_or(ThingId(Default::default())), format!("{LINK}{end}"))
}

/// The window does not know yet whether there is such a thing.
pub const NOT_YET: &str = "Nova is still starting. Press Enter again in a moment.";

/// Whether what was typed is a link of Nova and nothing else. One that invites leads elsewhere.
pub fn is_link(typed: &str) -> bool {
    let typed = typed.trim();
    match typed.strip_prefix("nova://") {
        Some(end) => !end.is_empty() && !end.starts_with("join/") && !end.contains(char::is_whitespace),
        // As a talk has it. Other words that begin so stay words.
        None => typed.starts_with(LINK) && nova_model::tools::end_of(typed).is_some(),
    }
}

/// What such a link names.
pub fn named(nova: &Nova, link: &str) -> Option<ThingId> {
    let (from, link) = whole(nova, link);
    nova.desk.named_by(from, &link)
}

/// Goes to what it names, or says that this is not here any more. False when it is no link.
pub fn follows(nova: &mut Nova, typed: &str) -> bool {
    let is = is_link(typed);
    if is && (nova.see::<Said>().listed || named(nova, typed).is_some()) {
        leads(nova, typed);
    } else if is {
        nova.tell(NOT_YET);
    }
    is
}

fn go(nova: &mut Nova) {
    if !nova.see::<Said>().listed {
        return;
    }
    if let Some(link) = nova.my::<Said>().link.take() {
        leads(nova, &link);
    }
}

fn leads(nova: &mut Nova, link: &str) {
    if link.starts_with(devices::INVITES) {
        return devices::pressed(nova, link);
    }
    let (from, link) = whole(nova, link);
    // Another window has it open already.
    if let Some(view) = named(nova, &link).map(View::Thing).filter(|it| over::elsewhere(nova, *it)) {
        return nova.system(move |host| over::leads(host, view));
    }
    nova.act_then_type(|desk| desk.follow(from, &link));
}

/// Asked with every picture, and what comes of it is on the disk. Nearly always there is nothing.
fn foot(nova: &Nova) -> Option<Say> {
    (!stands::quiet(nova.see::<Said>())).then(|| stands(nova).says().0).flatten()
}

/// There is something to say beside the gear.
pub fn says(nova: &Nova) -> bool {
    foot(nova).is_some()
}

/// Beside the gear, in the line at the bottom.
pub fn lines(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let Some(say) = foot(nova) else { return at };
    let id = say.does.map_or("", |it| match it {
        Does::Update => "ready",
        Does::Finish => "engine-changes",
        _ => "news-does",
    });
    ui!(retain doc, at =>
        <div class="foot-news" role="status">
            <span class="foot-refused fades" title={say.tip.clone()}>{&say.words}</span>
            for it in say.does, key = it.word() { <button id={id} class="act foot-still" class:main={it == Does::Update} class:bare={it == Does::News} on:click={press(does(it))}>{it.word()}</button> }
        </div>
    )
}

/// The one press. The window closes with everything kept, and the new one opens where it was.
fn change(nova: &mut Nova) {
    if let Err(why) = changes(nova) {
        nova.tell(why);
    }
}

fn changes(nova: &mut Nova) -> Result<(), String> {
    let Some(here) = here() else { return Ok(()) };
    here.take().map_err(|why| format!("Nova could not change over: {why}."))?;
    nova.my::<Said>().line = Line::Nothing;
    over::larges::all_close(nova);
    Ok(())
}

/// The person pressed it at another computer, and this window is open here. So it does what a press here does, and says each
/// step to the engine, which hands it on.
pub fn comes_newest(nova: &mut Nova) {
    nova.my::<Said>().far = Some(HowNew::Looks);
    if place::looks() == Some(true) && ready(nova).is_none() {
        checks(nova);
    }
    tells_far(nova);
}

fn tells_far(nova: &mut Nova) {
    let said = nova.see::<Said>();
    let Some(had) = said.far.clone() else { return };
    let far = far(stands(nova).set(), said.fits);
    if far != had {
        nova.my::<Said>().far = (!far.is_over()).then(|| far.clone());
        nova.ask_road(HERE, Up::Newest(far.clone()));
    }
    if matches!(far, HowNew::Opens { .. })
        && let Err(why) = changes(nova)
    {
        nova.my::<Said>().far = None;
        nova.ask_road(HERE, Up::Newest(HowNew::Refused { why }));
    }
}

/// What another computer hears of it. `fits`: the engine here is as new as this window.
fn far(it: &State, fits: bool) -> HowNew {
    match it {
        State::Copy => HowNew::Cannot,
        State::Off => HowNew::Off,
        State::Looks | State::Newest(None) => HowNew::Looks,
        State::Comes(version, percent) => HowNew::Getting { version: version.whole(), percent: *percent },
        State::Ready(version) => HowNew::Opens { version: version.whole() },
        // The engine knows by name what works in it.
        State::Waits { version, .. } => HowNew::Waits { version: version.whole(), sessions: vec![], terminals: 0 },
        State::Newest(Some(_)) | State::New(_) if !fits => {
            HowNew::Waits { version: place::mine().whole(), sessions: vec![], terminals: 0 }
        }
        State::Newest(Some(_)) | State::New(_) => HowNew::Newest,
        State::Away => HowNew::Away,
        State::Refused { why, .. } => HowNew::Refused { why: why.clone() },
        State::Full(_) => HowNew::NoRoom,
        State::Back { bad, .. } => HowNew::Bad { version: bad.whole() },
        State::Over(_, under) => far(under, fits),
    }
}

/// What it waits for stands beside the button, and that is cut off.
fn finish(nova: &mut Nova) {
    let said = nova.my::<Said>();
    said.engine = None;
    said.now.notify_one();
}
