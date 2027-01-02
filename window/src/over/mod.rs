//! Nova over every program: a small window with the same one talk, for whoever is at something else. A shortcut, or Nova's
//! sign in the bar of the system, brings it with the caret and takes no program out of the front. It belongs to the program
//! of the large window and stays when that one closes, so the shortcut finds it at once.
//!
//! It stands ready and hidden, and its place is by its lower edge: words above the box push nothing. How such a panel is
//! called, placed and put away is as in Tern's quick terminal.

pub mod hand;
mod keys;
pub mod larges;
pub mod rights;
mod sees;
#[cfg(test)]
pub mod tests;

use std::cell::RefCell;
use std::time::Duration;

use nova_desk::{Command, Over as Lies, Sign, View};
use serde::{Deserialize, Serialize};
use stencil_ui::{Document, EventKind, Key, NodeId, Sheet, sheet};
use stencil_window::{
    Accelerator, Action, Backdrop, Chrome, Host, Image, Level, Material, Menu, Menus, Mode, Rect, Size, Tray, Vec2,
    WindowOptions,
};

use crate::areas::Area;
use crate::news::News;
use crate::nova::{Nova, Post, Start};
use crate::pages::{crossing, signed};
use crate::press::{hand, soon};
use crate::reach::{self, Reach};
use crate::talk::voice;
use crate::{alerts, all, devices, float, lost, pages, setup, start, windows};

pub use keys::{Asks, line};
pub use sees::{along, changed, takes_along};

pub const SHEET: Sheet = sheet!("over.css");

/// Neither the system nor its search nor the usual assistants have these: see docs/plans/over.md.
const KEYS: &str = if cfg!(target_os = "macos") { "Ctrl+Shift+Space" } else { "Alt+Shift+Space" };
const FILE: &str = "over.json";
/// Only blurred, so wide that no letter shows through. What the system calls glass has a grey of its own that nearly shuts it.
pub const BACKDROP: Backdrop = if cfg!(target_os = "macos") { Backdrop::Blur(28) } else { Backdrop::Material };
const WIDE: f32 = 440.0;
/// With the talk over the box it is so high at most.
const HIGH: f32 = 480.0;
/// It grows by so much at a time, so that words that stream do not pull at it.
const STEP: f32 = 66.0;
/// Over the box and under it, as in over.css.
const BAR: f32 = 44.0;
const UNDER: f32 = 8.0;
/// The first time: so much of the screen is left under it.
const LOW: f32 = 0.12;
/// The large window has its first picture long before that, and nobody waits for this one.
const AFTER: Duration = Duration::from_secs(1);

/// What the person set, and where they left it: the middle of its lower edge, in points of the screen.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Set {
    on: bool,
    keys: String,
    at: Option<(f32, f32)>,
    /// The person is at the page of what a Mac has to allow, and pressed there.
    allows: bool,
}

impl Default for Set {
    fn default() -> Self {
        Self { on: true, keys: KEYS.into(), at: None, allows: false }
    }
}

/// A large window, as the others know it.
struct Large {
    no: u32,
    post: Post,
    /// What stands in its tabs.
    holds: Vec<View>,
    /// The person closed it while others stay.
    gone: bool,
    /// None before it is there.
    window: Option<stencil_platform::Window>,
    #[cfg(test)]
    stands: Option<stencil_window::Rect>,
}

impl Large {
    fn of(nova: &Nova) -> Self {
        Self {
            no: nova.no,
            post: nova.post(),
            holds: nova.desk.in_tabs(),
            gone: false,
            window: None,
            #[cfg(test)]
            stands: None,
        }
    }

    /// Where it is on the screens now, when it is to be seen.
    fn stands(&self) -> Option<stencil_window::Rect> {
        #[cfg(test)]
        if self.stands.is_some() {
            return self.stands;
        }
        self.window.as_ref().filter(|it| it.is_visible()).map(stencil_platform::Window::frame)
    }
}

/// What the windows of this program know of each other. All live on its first thread.
#[derive(Default)]
struct Both {
    start: Option<Start>,
    set: Set,
    /// The one that was in front last is at the end.
    larges: Vec<Large>,
    /// The person types in it.
    front: bool,
    /// A tab on its way from one large window into another.
    goes: Option<larges::Goes>,
    /// What the large windows told the person, and which one of them did.
    told: Option<(u32, alerts::Told)>,
    /// It shows them the keys, to press once.
    tries: bool,
    small: Option<(Post, stencil_platform::Window)>,
    hand: Option<hand::Hand>,
    /// The keys that the system gave us, and whether it refused the ones that are set.
    has: Option<Accelerator>,
    refused: bool,
    ends: bool,
}

thread_local! {
    /// In a box: each of forty threads has room for what stands here itself, and only the first one uses it.
    static BOTH: RefCell<Box<Both>> = RefCell::default();
}

impl Both {
    fn large(&self) -> Option<&Post> {
        self.larges.last().map(|it| &it.post)
    }
}

fn both<T>(does: impl FnOnce(&mut Both) -> T) -> T {
    BOTH.with_borrow_mut(|it| does(it))
}

/// Nothing is lost with it but a place and a shortcut, so nobody is told when it cannot be written.
fn keep() {
    both(|b| {
        b.start.as_ref().and_then(|it| nova_first::whole(&it.data.join(FILE), &serde_json::to_vec(&b.set).ok()?).ok())
    });
}

/// Whether a window that only a program drives may do that: a test takes no keys from a person and puts nothing into their bar.
fn may(what: &str) -> bool {
    cfg!(not(any(test, feature = "harness"))) || std::env::var("NOVA_OVER").is_ok_and(|it| it.contains(what))
}

/// The large window was made. A little later the small one is, out of sight.
pub fn begins(start: Start, large: &Nova) {
    let set = std::fs::read(start.data.join(FILE)).ok().and_then(|it| serde_json::from_slice(&it).ok());
    let post = large.post();
    both(|b| {
        b.larges.push(Large::of(large));
        (b.set, b.start) = (set.unwrap_or_default(), Some(start));
    });
    if may("first") {
        post.send(rights::again);
    }
    std::thread::spawn(move || {
        std::thread::sleep(AFTER);
        post.send(|n| n.system(makes));
    });
}

fn makes(host: &mut Host) {
    let Some(start) = both(|b| b.start.clone().filter(|_| b.set.on && b.small.is_none() && may("window"))) else {
        return;
    };
    let Ok(nova) = Nova::open(Start { small: true, ..start }) else { return };
    let post = nova.post();
    let options = WindowOptions {
        title: "Nova".into(),
        size: Size::new(WIDE, BAR + UNDER + 98.0),
        min_size: Size::new(WIDE, BAR),
        background: stencil_ui::color::Rgba::TRANSPARENT,
        titlebar_height: 0.0,
        resizable: false,
        material: cfg!(target_os = "macos").then_some(Material::Hud),
        // Through glass one would see the frame and the cross that Windows itself gives such a window.
        chrome: if cfg!(target_os = "macos") { Chrome::Client } else { Chrome::Bare },
        level: Level::Floating,
        non_activating: true,
        all_spaces: true,
        visible: false,
        #[cfg(target_os = "macos")]
        text_accessories: false,
        ..WindowOptions::default()
    };
    let window = pages::plain(|| stencil_window::open_app(host, start::Window::of(nova), &options, "over"));
    both(|b| b.small = Some((post, window)));
    #[cfg(target_os = "macos")]
    {
        nova_windows::on_dock(|| tells(|_, host| large(host, |_| ())));
        nova_windows::on_sign(|| tells(turns));
    }
}

type Does = Box<dyn FnOnce(&mut Nova, &mut Host) + Send>;

/// Something for the small window, with the system at hand.
fn tells(does: impl FnOnce(&mut Nova, &mut Host) + Send + 'static) {
    if let Some(post) = both(|b| b.small.as_ref().map(|it| it.0.clone())) {
        post.send(|n| then(n, does));
    }
}

fn then(nova: &mut Nova, does: impl FnOnce(&mut Nova, &mut Host) + Send + 'static) {
    nova.my::<Mine>().does.push(Box::new(does));
}

#[derive(Default)]
struct Mine {
    /// The last words stand over the box.
    open: bool,
    /// How high box and words want to be.
    high: f32,
    /// The person types here.
    types: bool,
    /// Where it was put, so that one sees when somebody pulled it away from there.
    stood: Option<Rect>,
    does: Vec<Does>,
}

/// There is one to go out to.
pub fn is_there() -> bool {
    both(|b| b.small.is_some())
}

/// From Nova's own window: the talk goes out of it, over every program.
pub fn out(nova: &mut Nova) {
    nova.shut();
    tells(comes);
}

/// The shortcut.
pub fn called(nova: &mut Nova, host: &mut Host) {
    // Nova's window is in front already, and has a place for this talk.
    let (large, tries) = both(|b| (b.large().cloned().filter(|_| b.front), b.tries));
    match large {
        Some(large) if tries => large.send(rights::tries),
        Some(large) => {
            return large.send(|n| {
                reach::come(n);
                voice::called(n);
            });
        }
        None => {}
    }
    turns(nova, host);
    voice::called(nova);
}

/// The keys are still held: they were for speaking, also when the window was there already.
pub fn stays_for_words(nova: &mut Nova) {
    if nova.small {
        then(nova, comes);
    } else if !nova.is_open(reach::NAME) {
        reach::come(nova);
    }
}

/// The sign in the bar means this window, whatever is in front. With the caret in it, it goes.
fn turns(nova: &mut Nova, host: &mut Host) {
    if nova.see::<Mine>().types && host.window().is_visible() { goes(nova, host) } else { comes(nova, host) }
}

/// There is something to stop, so it is in sight again when it was put away. The keyboard stays where it is.
pub fn shows(nova: &mut Nova) {
    if nova.small {
        then(nova, stands_there);
    }
}

fn stands_there(nova: &mut Nova, host: &mut Host) {
    if !host.window().is_visible() {
        // What was not read yet stands there at once.
        let sign = nova.desk.nova().and_then(|id| nova.desk.entry(id)).map(|it| it.sign);
        nova.my::<Mine>().open = !matches!(sign, None | Some(Sign::None | Sign::Seen));
        place(nova, host);
        host.window().show(false);
    }
}

fn comes(nova: &mut Nova, host: &mut Host) {
    stands_there(nova, host);
    host.window().make_key();
    nova.focus_box();
}

fn goes(nova: &mut Nova, host: &mut Host) {
    voice::leaves(nova);
    host.window().resign_key();
    host.window().hide();
    keep();
}

/// It was sent: the program below has the keyboard again, and the answer comes over the box.
pub fn sent(nova: &mut Nova) {
    if nova.small {
        nova.my::<Mine>().open = true;
        nova.system(|host| host.window().resign_key());
    }
}

/// Its own cross, Escape, and what closes any window.
pub fn shut(nova: &mut Nova) {
    then(nova, goes);
}

pub fn is_open(nova: &Nova) -> bool {
    nova.see::<Mine>().open
}

pub fn turn_over(nova: &mut Nova) {
    nova.my::<Mine>().open ^= true;
    nova.focus_box();
}

/// The same talk in the large window.
pub fn into(nova: &mut Nova) {
    shut(nova);
    then(nova, |_, host| large(host, reach::show));
}

/// The large window comes to the front, and opens again when it was closed.
pub fn large(host: &mut Host, does: impl FnOnce(&mut Nova) + Send + 'static) {
    if alone() {
        #[cfg(target_os = "macos")]
        nova_windows::in_dock(true);
        match start::boot(&lost::words(std::env::args().skip(1)), Mode::Window) {
            Ok(window) => _ = stencil_window::open_app(host, window, &start::options(), "main"),
            Err(why) => return eprintln!("{why}"),
        }
    }
    shows_in(host, None, does);
}

/// The same with this view, in the window in which it stands already, if there is one.
pub fn leads(host: &mut Host, to: View) {
    leads_and(host, to, move |n| n.act_then_type(|d| d.visit(to)));
}

pub fn leads_and(host: &mut Host, to: View, does: impl FnOnce(&mut Nova) + Send + 'static) {
    if alone() {
        return large(host, does);
    }
    shows_in(host, Some(to), does);
}

/// The large windows in which this stands come first, and of those the one that was in front last.
fn holder(b: &Both, view: Option<View>) -> Option<&Large> {
    let holds = view.and_then(|view| b.larges.iter().rev().find(|it| it.holds.contains(&view)));
    holds.or(b.larges.last())
}

/// It stands in another large window and not in this one.
pub fn elsewhere(nova: &Nova, view: View) -> bool {
    both(|b| holder(b, Some(view)).is_some_and(|it| it.no != nova.no && it.holds.contains(&view)))
        && !nova.desk.in_tabs().contains(&view)
}

fn shows_in(_: &mut Host, view: Option<View>, does: impl FnOnce(&mut Nova) + Send + 'static) {
    if let Some(large) = both(|b| holder(b, view).map(|it| it.post.clone())) {
        large.send(|n| {
            does(n);
            n.system(|host| {
                host.activate_app();
                host.window().show(true);
            });
        });
    }
}

/// Somebody opened Nova again while only this one hears it.
pub fn again(args: Vec<String>, host: &mut Host) {
    if alone() && setup::here().is_some_and(|here| here.replaces(&args, true)) {
        return host.close();
    }
    large(host, move |n| setup::again(n, &args));
}

/// Where it stands: by the middle of its lower edge, whole on one of these screens. Without a place, or when its screen is
/// gone, low in the middle of the one at which the person is.
fn stands(at: Option<(f32, f32)>, high: f32, larger: f32, screens: &[Rect], pointer: Vec2) -> Option<Rect> {
    let on =
        |(x, y): (f32, f32)| screens.iter().find(|it| x >= it.x && x <= it.x + it.w && y >= it.y && y <= it.y + it.h);
    let here = on((pointer.x, pointer.y)).or(screens.first())?;
    let first = (here.x + here.w / 2.0, here.y + here.h * (1.0 - LOW));
    let ((x, y), screen) = at.and_then(|at| Some((at, on(at)?))).unwrap_or((first, here));
    let (wide, high) = ((WIDE * larger).min(screen.w), (high * larger).min(screen.h));
    let left = (x - wide / 2.0).clamp(screen.x, screen.x + screen.w - wide);
    Some(Rect::new(left.round(), (y - high).max(screen.y).round(), wide, high.round()))
}

fn place(nova: &mut Nova, host: &Host) {
    let screens: Vec<Rect> = host.displays().iter().map(|it| it.work_area).collect();
    let (at, pointer) = (both(|b| b.set.at), host.cursor_position().unwrap_or_default());
    let to = stands(at, nova.see::<Mine>().high, nova.larger(), &screens, pointer);
    if let Some(to) = to.filter(|_| to != nova.see::<Mine>().stood) {
        host.window().set_frame(to);
        nova.my::<Mine>().stood = Some(to);
    }
}

/// With each picture and each word: what is to be done with the window itself.
pub fn sync(nova: &mut Nova, host: &mut Host) {
    keys::takes(host);
    // Somebody pulled it to another place. Its size is ours.
    let (now, stood) = (host.window().frame(), nova.see::<Mine>().stood);
    if host.window().is_visible() && stood.is_some_and(|it| it.size() == now.size() && it.origin() != now.origin()) {
        both(|b| b.set.at = Some((now.x + now.w / 2.0, now.y + now.h)));
        nova.my::<Mine>().stood = Some(now);
    }
    if !nova.see::<Mine>().does.is_empty() {
        std::mem::take(&mut nova.my::<Mine>().does).into_iter().for_each(|does| does(nova, host));
    }
    if host.window().is_visible() {
        place(nova, host);
    }
}

/// Which window has the keyboard.
pub fn focus(nova: &mut Nova, on: bool) {
    if !on {
        // Nobody is heard who does not see it.
        voice::leaves(nova);
    }
    if !nova.small {
        let no = nova.no;
        return both(|b| {
            if on {
                b.larges.sort_by_key(|it| it.no == no);
            }
            // One that loses it to another large one may say so after that one has it.
            if on || b.larges.last().is_none_or(|it| it.no == no) {
                b.front = on;
            }
        });
    }
    nova.my::<Mine>().types = on;
    if on {
        sees::looks(nova);
    }
}

/// Nova's sign in the bar of the system.
pub fn sign() -> Menus {
    let mut menus = Menus::default();
    // Windows shows the program's own picture.
    let png = cfg!(target_os = "macos").then_some(include_bytes!("../../../assets/nova-bar.png"));
    let icon =
        png.and_then(|it| stencil_image::decode(stencil_image::Format::Png, it, stencil_image::Limits::EMBEDDED).ok());
    let one = |id: &str, name: &str| Action::new(id, name);
    let menu = Menu::new()
        .item(one("over", "Nova over every program"))
        .item(one("open", "Open Nova"))
        .item(one("quit", "Quit Nova"));
    menus.set_tray(may("bar").then(|| Tray {
        icon: icon.map(|it| Image {
            width: it.width,
            height: it.height,
            scale: 2.0,
            pixels: it.pixels.into(),
            template: true,
        }),
        tooltip: Some("Nova".into()),
        menu: Some(menu),
        title: None,
    }));
    menus
}

/// It was pressed, or a line of its menu.
pub fn chosen(nova: &mut Nova, what: &str) {
    match (what, both(|b| b.large().cloned())) {
        ("open", _) => then(nova, |_, host| large(host, |_| ())),
        ("quit", Some(_)) => larges::all_close(nova),
        ("quit", None) => ends(),
        _ => then(nova, turns),
    }
}

/// The person closes a large window. With the last one the program stays with the small one, unless a newer Nova waits for
/// its place.
pub fn stays(no: u32) {
    if both(|b| b.larges.len() > 1) {
        return both(|b| b.larges.iter_mut().filter(|it| it.no == no).for_each(|it| it.gone = true));
    }
    if is_there() && !setup::here().is_some_and(setup::Here::is_old) {
        #[cfg(target_os = "macos")]
        nova_windows::in_dock(false);
        both(|b| {
            b.larges.clear();
            b.front = false;
        });
    }
}

/// No large window is open.
pub fn alone() -> bool {
    both(|b| b.larges.is_empty())
}

/// Whether it is this large window that says what needs the person: the one that was in front last.
pub fn calls(nova: &Nova) -> bool {
    both(|b| b.larges.last().is_none_or(|it| it.no == nova.no))
}

/// This window and those that are there, as numbers: the large ones, the one that was in front last at the end, or the small
/// one when there is no other.
pub fn there(nova: &Nova) -> (u32, Vec<u32>) {
    // The large ones count from one.
    const SMALL: u32 = 0;
    let all: Vec<_> = both(|b| b.larges.iter().filter(|it| !it.gone).map(|it| it.no).collect());
    (if nova.small { SMALL } else { nova.no }, if all.is_empty() { vec![SMALL] } else { all })
}

/// Every window has its turn, also one that is hidden.
pub fn wakes() {
    let all: Vec<_> =
        both(|b| b.larges.iter().map(|it| &it.post).chain(b.small.as_ref().map(|it| &it.0)).cloned().collect());
    all.into_iter().for_each(|it| it.send(|_| ()));
}

/// What another large window told the person, for the one that says it from now on.
pub fn told_by_another(nova: &Nova) -> Option<alerts::Told> {
    both(|b| b.told.as_ref().filter(|it| it.0 != nova.no && !nova.small).map(|it| it.1.clone()))
}

pub fn told(nova: &Nova) {
    if !nova.small {
        both(|b| b.told = Some((nova.no, nova.see::<alerts::Told>().clone())));
    }
}

/// What the person set here is so in the other large windows at once.
pub fn shares(nova: &mut Nova, name: &str, bytes: &[u8]) {
    if nova.small || !nova_desk::SHARED.contains(&name) {
        return;
    }
    let Some(bytes) = nova.desk.shares(name, bytes) else { return };
    let others: Vec<_> = both(|b| b.larges.iter().filter(|it| it.no != nova.no).map(|it| it.post.clone()).collect());
    for other in others {
        let (name, bytes) = (name.to_owned(), bytes.clone());
        other.send(move |n| {
            let bytes = match &*name {
                nova_desk::GAVE => crossing::gave_too(n, &bytes),
                nova_desk::MARKS => crossing::settled_too(n, &bytes),
                nova_desk::DOORS => signed::kept_too(n, &bytes),
                _ => n.act(|d| d.hear_shared(&name, &bytes)),
            };
            n.keeps_too(name, bytes);
        });
    }
}

/// It is there.
pub fn has_window(nova: &Nova, host: &Host) {
    both(|b| {
        if let Some(it) = b.larges.iter_mut().find(|it| it.no == nova.no && !nova.small && it.window.is_none()) {
            it.window = Some(host.window().clone());
        }
    });
}

/// Its tabs are others now.
pub fn holds(nova: &Nova) {
    let is = nova.desk.in_tabs();
    let changed = both(|b| {
        let its = b.larges.iter_mut().find(|it| it.no == nova.no && !nova.small && it.holds != is);
        its.map(|it| it.holds = is).is_some()
    });
    if changed {
        tells_open();
    }
}

/// Each large window hears what is open in the others.
fn tells_open() {
    let all: Vec<_> = both(|b| {
        let others = |no| b.larges.iter().filter(move |it| it.no != no).flat_map(|it| it.holds.iter().copied());
        let open = |it: &Large| (it.post.clone(), others(it.no).filter_map(View::thing).collect());
        if b.larges.is_empty() { vec![] } else { b.larges.iter().map(open).collect() }
    });
    all.into_iter().for_each(|(post, open)| post.send(|n| n.act(|d| d.open_beside(open))));
}

/// Whether the program ends with this window.
pub fn last(small: bool, no: u32) -> bool {
    let ends = both(|b| {
        if small {
            (b.small, b.has, b.refused) = (None, None, false);
            return b.larges.is_empty() && !b.ends;
        }
        let had = b.larges.len();
        b.larges.retain(|it| it.no != no);
        b.ends = had > 0 && b.larges.is_empty();
        b.ends
    });
    tells_open();
    ends
}

/// The program ends: this one goes too.
pub fn ends() {
    both(|b| b.ends = true);
    lets_go();
}

/// Closes the small one for good, when it is not wanted any more.
fn lets_go() {
    if let Some(small) = both(|b| b.small.as_ref().map(|it| it.1.clone())) {
        small.request_close();
    }
}

/// What closes a window only puts this one away. False: it goes for good.
pub fn closes(nova: &mut Nova, host: &mut Host) -> bool {
    let stays = both(|b| b.set.on && !b.ends);
    if stays {
        goes(nova, host);
    }
    stays
}

/// It hears no keys of the large window but the one that puts it away.
pub fn listen(doc: &mut Document) {
    let root = doc.root();
    doc.on(root, EventKind::KeyDown, |doc, ev| {
        if !all::key(doc, ev) && ev.key == Some(Key::Escape) && doc.top_layer().is_none() {
            ev.prevent();
            hand(doc, |n| {
                if !windows::escape(n) {
                    shut(n)
                }
            });
        }
    });
}

pub fn areas(window: NodeId) -> Vec<Box<dyn Area>> {
    vec![
        Box::new(Small { window, reach: Reach::new(window), mine: None }),
        Box::new(float::Float::new(window)),
        Box::new(devices::Watch::default()),
        Box::new(crate::elastic::Back),
    ]
}

struct Small {
    window: NodeId,
    reach: Reach,
    /// Nova's talk as it stood here with the last picture.
    mine: Option<View>,
}

impl Area for Small {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        doc.toggle_class(self.window, "folded", !is_open(nova));
        self.reach.draw(doc, nova, news);
    }

    /// Whatever else is opened from here belongs in the large window.
    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        let mine = View::Thing(nova.desk.nova()?);
        let (front, over) = (nova.desk.front(), nova.desk.over());
        // What lies in front with the first picture, or when another computer's Nova takes over, nobody opened here.
        if self.mine.replace(mine) != Some(mine) {
            if front != mine {
                soon(doc, move |n| n.act(|d| d.go(mine)));
            }
            return None;
        }
        if front != mine || over != Lies::Nothing {
            soon(doc, move |n| {
                n.act(|d| d.go(mine));
                match (over, front) {
                    (Lies::Settings, _) => then(n, |_, host| large(host, |n| n.act(|d| d.run(Command::Settings)))),
                    (_, View::New(_)) => {}
                    _ if front == mine => {}
                    _ => then(n, move |_, host| large(host, move |n| n.act(|d| d.go(front)))),
                }
            });
        }
        None
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        self.reach.fit(doc, nova);
        let part = nova.larger();
        let mut last = |what: &str| doc.query_all(what).ok()?.last().map(|it| doc.rect(*it).raw());
        let Some(dock) = last(".dock-in") else { return };
        let mut high = BAR + dock.h / part + UNDER;
        // From what the person said last to the end of the answer.
        if is_open(nova)
            && let Some((said, end)) = last(".row-mine").zip(last(".talk-end"))
        {
            let words = (end.y + end.h - said.y - dock.h) / part;
            high = (high + (words / STEP).ceil().max(1.0) * STEP).min(HIGH);
        }
        // Who answers is chosen from a list over the box.
        if reach::choosing(nova) {
            high = HIGH;
        }
        if (nova.see::<Mine>().high - high).abs() > 0.5 {
            soon(doc, move |n| n.my::<Mine>().high = high);
        }
    }
}
