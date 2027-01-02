//! From the first line of the program to each picture: what the system is asked for, the fonts, the look, the shaders, and
//! the order in which a picture is made.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use nova_desk::{Aside, Ground, Show};
use stencil_kit::{FontFace, Theme, ThemePack};
use stencil_platform::DialogResponse;
use stencil_ui::color::Rgba;
use stencil_ui::{Clipboard, Document, NodeId, Sheet, sheet, ui};
use stencil_window::system::{DialogId, DialogResult};
use stencil_window::{Chrome, Doc, GpuOptions, GpuPolicy, Host, Mode, Size, Vec2, Wake, WindowOptions};

use crate::areas::{self, Area};
use crate::lost::{self, Lost, Turn};
use crate::news::News;
use crate::nova::{Chosen, Nova, Start};
use crate::pace::Rate;
use crate::stood::{self, Stands};
use crate::{
    alerts, all, control, elastic, first, foot, glide, keys, left, moving, over, panes, plugs, press, reach, setup,
    talk,
};

/// Nova's pictures: `<i:folder/>`.
#[allow(dead_code, reason = "the kit writes the whole set, with what only a list of all icons would use")]
mod icons {
    include!(concat!(env!("OUT_DIR"), "/Icon.rs"));
}
pub use icons::Icon;

pub(crate) const LOOK: Sheet = sheet!("look.css", effects);
pub(crate) const LOOKS: Sheet = sheet!("looks.css", effects);
pub const FACES: [FontFace; 3] = [
    FontFace {
        family: "Geist",
        data: include_bytes!("../../assets/fonts/Geist.ttf"),
        weight: (100.0, 900.0),
        italic: false,
    },
    FontFace {
        family: "Geist Mono",
        data: include_bytes!("../fonts/GeistMono.ttf"),
        weight: (100.0, 900.0),
        italic: false,
    },
    // What is written on a drawing.
    FontFace {
        family: "Excalifont",
        data: include_bytes!("../fonts/Excalifont-Regular.ttf"),
        weight: (400.0, 400.0),
        italic: false,
    },
];
/// The kit's widgets in Nova's colours and type.
pub const THEME: ThemePack = ThemePack {
    tokens: &[sheet!("tokens.css")],
    fonts: &FACES,
    aliases: &[("system-ui", "Geist"), ("sans-serif", "Geist"), ("monospace", "Geist Mono"), ("cursive", "Geist")],
    ..ThemePack::EMPTY
};

/// Less wide than this the list at the left folds away.
const NARROW: f32 = panes::OVER;
/// The slim list still has room here.
const NARROW_SLIM: f32 = 640.0;
/// So many seconds after what it was asked for the window wakes.
pub const LATER: f64 = 0.0005;
/// So long after a picture nobody looks whether others hide the window.
const STILL: Duration = Duration::from_secs(1);

/// Everything the window is, for the kit.
pub struct Window {
    pub ui: Document,
    pub nova: Nova,
    pub areas: Vec<Box<dyn Area>>,
    pub(crate) root: NodeId,
    /// How wide it was when it was last drawn: a narrow one shows less.
    wide: f32,
    /// How large everything is drawn, in percent.
    size: u16,
    /// How many points of the screen a pixel of ours was when it was last drawn.
    points: f32,
    /// And how wide the list was, and what stands beside Nova's talk.
    left: (f32, f32),
    /// The system's windows that are open, and what is done with what is chosen there.
    dialogs: Vec<(DialogId, Chosen)>,
    /// A picture is being made: its places are measured already, so nothing may change now.
    drawing: bool,
    pub rate: Rate,
    counted: crate::counted::Counted,
    /// Where it stands on the screen.
    stands: Stands,
    /// The look that is drawn.
    ground: Option<Ground>,
    /// How much tint the glass has that is drawn.
    glass: Option<u16>,
    /// The grounds go over into another look until then.
    changes_look: Option<f64>,
    /// The last picture was for nobody.
    away: bool,
    /// Something went on since the last picture that nobody was to see.
    unseen: bool,
    /// When the last picture was.
    pub shown: Option<Instant>,
    /// So long after it nobody comes back to what they left.
    pub goes: Duration,
    /// Somebody waits until then and says so.
    pub looks: bool,
    /// The kit has the graphics card, so nothing of ours holds it any more.
    #[cfg(windows)]
    has_card: bool,
    /// Whether the graphics card is still there.
    pub lost: Lost,
    /// What the person is asked when it is not.
    asked: Option<DialogId>,
    /// It wakes when the wait for the card is over.
    waits: bool,
    /// Whether the person wants less movement, where the system says so.
    pub less: fn(bool) -> bool,
    /// The system says less movement, for the person or for a session alone.
    says_less: bool,
    /// The system says less transparency.
    says_solid: bool,
    /// All glass is solid now, see `solid`.
    solid: bool,
    /// Nova's sign in the bar of the system.
    menus: stencil_window::Menus,
    /// What the line about updates in the Mac's menu was made for.
    #[cfg(target_os = "macos")]
    bar: Option<Option<nova_setup::Version>>,
    #[cfg(feature = "measure")]
    meter: Option<crate::meter::Meter>,
}

/// As `--navigation` of each look, before there is a sheet.
pub fn first_ground(ground: Ground) -> u8 {
    match ground {
        Ground::Dusk => 43,
        Ground::Night => 26,
        Ground::Ultra => 7,
        Ground::Black => 11,
    }
}

/// As `--page` of each look, for what the system draws behind a page.
pub fn page_ground(ground: Ground) -> u8 {
    match ground {
        Ground::Dusk => 33,
        Ground::Night | Ground::Ultra => 17,
        Ground::Black => 4,
    }
}

/// A document of Nova's in the colours of this look.
#[cfg(test)]
thread_local! {
    /// How often all that is laid out was gone through to fit it: once more in a picture in which that wrote anything.
    pub static FITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub fn stands_on(ui: &mut Document, ground: Ground) {
    let (root, body) = (ui.root(), ui.body());
    for own in [Ground::Dusk, Ground::Black] {
        ui.toggle_class(root, own.key(), own == ground);
    }
    ui.toggle_class(body, "ultra-dark", ground == Ground::Ultra);
    #[cfg(windows)]
    crate::letters::colours(ui, ground);
}

pub fn options() -> WindowOptions {
    #[cfg(windows)]
    {
        crate::pages::listen();
        // Without it the kit asks as before.
        let _ = crate::beat::keep();
    }
    options_of(stood::opens(work(&std::env::args().collect::<Vec<_>>())))
}

pub fn options_of((size, position, ground): (Size, Option<Vec2>, Ground)) -> WindowOptions {
    // Match the frame before the first pane is drawn.
    let frame = f32::from(first_ground(ground)) / 255.0;
    nova_pages::ground_is(page_ground(ground));
    WindowOptions {
        title: "Nova".into(),
        size,
        position,
        min_size: stood::LEAST,
        background: Rgba::new(frame, frame, frame, 1.0),
        // A Mac has its own three buttons, in the middle of our top row.
        chrome: if cfg!(target_os = "macos") { Chrome::Integrated } else { Chrome::Client },
        titlebar_height: 50.0,
        traffic_lights_x: 14.0,
        material: cfg!(any(windows, target_os = "macos")).then_some(stencil_window::Material::Hud),
        ..WindowOptions::default()
    }
}

/// Windows compiles every shader at every start unless it finds them in a folder: 33 s.
pub fn gpu() -> GpuOptions {
    keeps_shaders();
    #[cfg(windows)]
    crate::card::drawn();
    #[cfg(target_os = "macos")]
    crate::shaders::hurries(true);
    wishes()
}

/// What Nova asks of the graphics card. Nothing here is drawn with more than one sample for a point (`render_options`): the kit
/// made each shader for that too, at every start, and no driver keeps what is never drawn.
fn wishes() -> GpuOptions {
    GpuOptions { never_msaa: true, ..GpuOptions::default() }
}

/// What is done once, without a window. `all`, or what the first picture needs, because somebody waits: on Windows this
/// program brings that, and only the driver of the card has to see it drawn. An update has the time for all.
pub fn shaders_made(all: bool) -> Result<(), String> {
    #[cfg(windows)]
    crate::card::draws(all);
    if !all && cfg!(windows) {
        return Ok(());
    }
    keeps_shaders();
    crate::shaders::make(wishes(), all)
}

fn keeps_shaders() {
    let Some(base) = shaders() else { return };
    let version = env!("CARGO_PKG_VERSION");
    crate::shaders::keep(&base, version);
    #[cfg(windows)]
    crate::shaders::give(&base.join(version));
}

/// Beside what else can be made again. Each version has a folder of its own in it.
pub fn shaders() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
    } else if cfg!(target_os = "macos") {
        std::env::home_dir()?.join("Library/Caches")
    } else {
        std::env::home_dir()?.join(".cache")
    };
    Some(base.join("nova-shaders"))
}

/// Where everything is kept on this computer. Not `Nova`: earlier programs left folders of that name. Not `nova-work`
/// either while the other window is in use: two engines of different age must not share a folder.
fn home() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::home_dir().map(|h| h.join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(std::env::home_dir()?.join(".local/share")))
    };
    base.map(|b| b.join("nova-work-new"))
}

/// The folder it was told to use, or its own.
pub fn folder(args: &[String]) -> Option<PathBuf> {
    let told = args.iter().position(|a| a == "--data").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // Also when it could not be put into its place: what is done now has to be there when it can.
    told.or_else(|| setup::settles(args).then(setup::data).flatten()).or_else(home)
}

#[cfg(windows)]
pub fn desktop_identity() -> stencil_platform::AppIdentity {
    // Explorer reads the executable resource. Stencil uses its own identity for the taskbar and Alt+Tab.
    static ICON: stencil_platform::AppIcon = stencil_platform::AppIcon {
        png: &[(512, include_bytes!("../../assets/nova.png"))],
        icns: &[],
        ico: include_bytes!("../../assets/nova.ico"),
    };
    stencil_platform::AppIdentity { icon: Some(&ICON), ..<Window as stencil_window::App>::identity() }
}

/// The folder of the Nova that was set up, or else that one.
fn work(args: &[String]) -> Option<PathBuf> {
    setup::here().map(setup::Here::data).or_else(|| folder(args))
}

#[cfg_attr(
    feature = "harness",
    stencil_window::app(name = "nova-window", id = "app.trysequence.nova.window", display_name = "Nova", window = options, gpu_options = gpu, value_flags = ["--data"], plugins = [stencil_effects::Effects, crate::ribbon::Ribbon], extensions = [stencil_kit::chrome::Chrome, crate::pages::Seats, crate::signs::lent::Signs], harness)
)]
#[cfg_attr(
    not(feature = "harness"),
    stencil_window::app(name = "nova-window", id = "app.trysequence.nova.window", display_name = "Nova", window = options, gpu_options = gpu, value_flags = ["--data"], plugins = [stencil_effects::Effects, crate::ribbon::Ribbon], extensions = [stencil_kit::chrome::Chrome, crate::pages::Seats, crate::signs::lent::Signs])
)]
pub fn boot(args: &[String], _mode: Mode) -> Result<Window, String> {
    #[cfg(not(feature = "harness"))]
    keeps_no_notes();
    let here = setup::here();
    let data = work(args).ok_or("Nova can't find a folder to store its data.")?;
    // `<name>=<address>`, one or more: made-up services, for a walk that never leaves this computer.
    #[cfg(feature = "harness")]
    for (name, url) in std::env::var("NOVA_SERVICE").unwrap_or_default().split(' ').filter_map(|it| it.split_once('='))
    {
        nova_desk::services::pretend(name, url);
    }
    #[cfg(feature = "harness")]
    if args.iter().any(|a| a == "--pretend") {
        nova_desk::known::pretend(
            &std::env::var("NOVA_INSTALLS").unwrap_or_else(|_| "echo {agent} would come here".into()),
        );
    }
    #[cfg(feature = "harness")]
    if let Some(which) = args.iter().find_map(|a| a.strip_prefix("--scene")) {
        if which == "=play" {
            return Ok(Window::of(crate::replay::nova(data)?));
        }
        return Ok(Window::of(crate::scene::nova(data, which.trim_start_matches('='))?));
    }
    over::larges::settles(&data);
    let stands = Stands::of(&data);
    let start = Start {
        data,
        // A walk can bring a private host with fake protocol programs. Never replace it.
        program: if cfg!(feature = "harness") && args.iter().any(|a| a == "--test-host") {
            None
        } else {
            Some(match here {
                Some(here) => here.program(),
                None => std::env::current_exe().map_err(|e| e.to_string())?,
            })
        },
        pretend: args.iter().any(|a| a == "--pretend"),
        small: false,
        no: 1,
    };
    let mut window = Window::new(start.clone())?;
    let post = window.nova.post();
    rules_go(Duration::from_secs(300), move || post.send(|_| ()));
    window.stands = stands;
    over::begins(start, &window.nova);
    setup::links(&mut window.nova, args);
    crate::windows::knows(&mut window.nova);
    crate::alerts::leave::looks(&mut window.nova);
    Ok(window)
}

/// Of each language that code is written in the kit compiles hundreds of rules. What no line has needed from one of these times
/// to the next goes, and the next line that needs it compiles it anew. No window has to draw for that. What a window lets go
/// of before its pictures it would keep for as long as it draws none, so `wakes` makes it look too.
pub fn rules_go(often: Duration, wakes: impl Fn() + Send + 'static) {
    let all = move || {
        loop {
            std::thread::sleep(often);
            syntect::parsing::rests();
            wakes();
        }
    };
    let _ = std::thread::Builder::new().name("rules".into()).stack_size(64 << 10).spawn(all);
}

/// The kit writes down what each picture took, 208 bytes for each of up to 36,000 in every window, for who builds an app and
/// asks. Nobody asks this one. The record is handed only to what drives a window from outside, so this is such a thing, and
/// does nothing else.
#[cfg(not(feature = "harness"))]
fn keeps_no_notes() {
    use stencil_window::{Channel, ChannelHooks, set_channels};
    static HOOKS: ChannelHooks = ChannelHooks {
        attach: |_, _| {},
        adopt: |_| {},
        woke: |_| {},
        pump: |window, _| forgets(window.perf()),
        run: |_, _, line| Err(line.into()),
    };
    set_channels(|_| Channel { state: Box::new(()), hooks: &HOOKS });
}

/// The record begins anew after so many pictures.
#[cfg(any(test, not(feature = "harness")))]
pub fn forgets(perf: &mut stencil_window::perf::Perf) {
    if perf.frames().is_multiple_of(512) {
        perf.reset();
    }
}

/// What a browser does by itself where a pixel is no whole number of points: a line is as many whole ones as fit into it,
/// and words that would stand on half a one go down.
pub fn whole_points(points: f32) -> String {
    let line = points.floor().max(1.0) / points;
    let half = if points.fract() == 0.5 { 1.2 / points } else { 0.0 };
    format!("--line-wide: {line}px; --half-down: {half}px")
}

/// The kit's sheets for what Nova has of it: menus, hints and the tabs of a text. Those of its settings, its browser, its grids
/// and trees were a fifth of all rules, and took 1.5 MB.
pub fn of_the_kit() -> Vec<Sheet> {
    use stencil_kit::sheets::{BASE, CHROME_CONTROLS, CONTROLS};
    let ours = THEME.tokens.iter().copied().chain([BASE]).chain(THEME.skins.iter().copied());
    ours.chain([CONTROLS, CHROME_CONTROLS]).collect()
}

/// An empty document that looks as Nova does.
pub fn paper() -> Document {
    // A document knows of no glass that is made known after it.
    <stencil_effects::Effects as stencil_ui::Plugin>::register();
    <crate::ribbon::Ribbon as stencil_ui::Plugin>::register();
    static GLASS: std::sync::Once = std::sync::Once::new();
    GLASS.call_once(|| {
        stencil_ui::register_filter_fn(stencil_ui::FilterFnDesc {
            name: "nova-glass",
            parse: |_| Ok(Vec::new()),
            identity: None,
            to_gfx: |_, _, out| out.push(stencil_ui::gfx::Filter::ClearGlass(47.0)),
            active: None,
            spatial: false,
            reach: Some(|_, _, _, bounds| bounds.outset(3.0 * 47.0)),
            escapes: false,
        });
    });
    let mut ui = Document::new();
    stencil_window::perf::launch_mark("fonts_begin");
    stencil_kit::install_with(&mut ui, &[&THEME], &of_the_kit());
    stencil_window::perf::launch_mark("fonts_installed");
    Theme::Dark.apply(&mut ui);
    stencil_kit::add_sheets(&mut ui, stencil_markdown_view::SHEETS);
    ui.add_style(LOOK);
    ui.add_style(LOOKS);
    plugs::PLUGS.iter().flat_map(|it| it.kit).for_each(|sheet| _ = ui.add_compiled(sheet));
    areas::sheets().for_each(|sheet| ui.add_style(sheet));
    #[cfg(windows)]
    crate::letters::alike(&mut ui);
    #[cfg(target_os = "macos")]
    {
        let body = ui.body();
        ui.toggle_class(body, "retina-type", true);
    }
    ui.sheets_are_in();
    ui
}

impl Window {
    pub fn new(start: Start) -> Result<Self, String> {
        Ok(Self::of(Nova::open(start)?))
    }

    /// It opens where it stood, and what is kept of that lies here.
    pub fn stands_in(&mut self, folder: &std::path::Path) {
        self.stands = Stands::of(folder);
    }

    /// Glass is solid for who wants that, and where a blur costs more than it is worth: the processor draws it, or each picture
    /// goes over a line to another computer.
    fn solid(&self) -> bool {
        self.says_solid || self.lost.software || self.rate.far
    }

    pub fn of(nova: Nova) -> Self {
        crate::pages::tells();
        crate::signs::letters::tells();
        crate::shown::begins();
        let mut ui = paper();
        #[cfg(target_os = "macos")]
        crate::pages::clears(&mut ui);
        let body = ui.body();
        let root = ui!(retain &mut ui, body => <div class="window" class:over={nova.small} class:bare={nova.small && !cfg!(target_os = "macos")}></div>);
        press::listen(&mut ui);
        crate::talk::listen(&mut ui, root);
        elastic::listen(&mut ui);
        glide::listen(&mut ui);
        crate::float::listen(&mut ui);
        crate::pace::listen(&mut ui);
        moving::listen(&mut ui);
        let small = nova.small;
        if small {
            over::listen(&mut ui)
        } else {
            keys::listen(&mut ui)
        }
        all::listen(&mut ui);
        ui.set_selection_serializer(Some(std::rc::Rc::new(crate::shown::Copies)));
        let mut areas = if small { over::areas(root) } else { areas::all(root) };
        areas.iter_mut().for_each(|area| area.draw(&mut ui, &nova, &News::first()));
        Self {
            ui,
            nova,
            areas,
            root,
            wide: 0.0,
            size: 100,
            points: 0.0,
            left: (0.0, 0.0),
            dialogs: vec![],
            drawing: false,
            rate: Rate::default(),
            counted: Default::default(),
            stands: Stands::default(),
            ground: None,
            glass: None,
            changes_look: None,
            away: false,
            unseen: false,
            shown: None,
            goes: Duration::from_secs_f64(crate::lately::STAYS + 1.0),
            looks: false,
            #[cfg(windows)]
            has_card: false,
            lost: Lost::default(),
            // A test does not go by how this computer is set.
            less: if cfg!(test) { |system| system } else { nova_first::less_motion },
            says_less: false,
            says_solid: false,
            solid: false,
            asked: None,
            waits: false,
            menus: if small { over::sign() } else { stencil_window::Menus::default() },
            #[cfg(target_os = "macos")]
            bar: None,
            #[cfg(feature = "measure")]
            meter: crate::meter::Meter::start(),
        }
    }

    /// The next picture at this second. A little later, because a time that is counted in seconds and in milliseconds is
    /// not always the same number: one that came by a hair too early would be asked for again and again.
    fn wake(&mut self, at: f64) {
        self.ui.wake_at((at + LATER) * 1000.0);
    }

    /// Puts on the look that was chosen. The first one is there at once, and any other comes over the one before.
    fn stands_on(&mut self, now: f64) {
        let (ground, root) = (self.nova.desk.ground(), self.ui.root());
        if self.ground != Some(ground) {
            if self.ground.replace(ground).is_some() {
                self.ui.toggle_class(root, "changes-look", true);
                self.changes_look = Some(now + crate::rove::SLIDES / 1000.0);
            }
            stands_on(&mut self.ui, ground);
            crate::pages::stands_on(&self.nova, page_ground(ground));
            crate::pages::looks_anew(&mut self.ui, &mut self.nova);
        }
        let glass = self.nova.desk.glass();
        if self.glass.replace(glass) != Some(glass) {
            self.ui.style(root).var("--tint", &format!("{glass}%"));
        }
        match self.changes_look {
            Some(until) if now >= until => {
                self.ui.toggle_class(root, "changes-look", false);
                self.changes_look = None;
            }
            Some(until) => self.wake(until),
            None => {}
        }
    }

    /// Does what was pressed. True when there was something.
    fn pressed(&mut self) -> bool {
        for does in self.nova.take_first() {
            does(&mut self.ui, &self.nova);
        }
        let jobs = press::take(&mut self.ui);
        let some = !jobs.is_empty();
        if some {
            self.nova.stirs();
        }
        jobs.into_iter().for_each(|job| job(&mut self.nova));
        if let Some(next) = self.nova.turn() {
            self.wake(next);
        }
        some
    }

    /// Somebody opened Nova again.
    fn again(&mut self, args: &[String], host: &mut Host) -> bool {
        if self.nova.small {
            over::again(args.to_vec(), host)
        } else {
            setup::again(&mut self.nova, args)
        }
        self.ui.wake_at(self.ui.now);
        true
    }

    /// Shows what changed, and then does what waited for that, like moving the keyboard.
    fn show(&mut self) {
        let news = self.nova.take_news();
        if !news.is_empty() {
            self.areas.iter_mut().for_each(|area| area.draw(&mut self.ui, &self.nova, &news));
            press::goes(&mut self.ui, &self.nova);
        }
        for does in self.nova.take_later() {
            does(&mut self.ui, &self.nova);
        }
        self.does();
    }

    /// All words that somebody copied, with a button or the keys. The kit takes them from the document after this, and hands
    /// them to the system.
    fn copies(&self) {
        #[cfg(windows)]
        if self.nova.window.is_some() && self.ui.copied().is_some() {
            crate::copies::watches(self.nova.post());
        }
    }

    fn does(&mut self) {
        for does in self.nova.take_does() {
            does(&mut self.ui, &self.nova);
        }
    }
}

/// What the system calls this window.
pub fn window_of(host: &Host) -> Option<isize> {
    #[cfg(windows)]
    return Some(host.hwnd().get());
    #[cfg(target_os = "linux")]
    return Some(host).and(None);
    #[cfg(target_os = "macos")]
    nova_pages::window_of(host.metal_layer())
}

/// DWM tints the frame and the small window's material together.
#[cfg(windows)]
fn dark_frame(window: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};

    let dark = 1i32;
    // Older Windows versions have no such attribute.
    let _ = unsafe {
        DwmSetWindowAttribute(
            HWND(window as *mut _),
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            size_of_val(&dark) as u32,
        )
    };
}

impl Window {
    /// By real time: the clock of a window that gets no pictures stands.
    fn wakes_in(&self, time: Duration) {
        let post = self.nova.post();
        let waits = move || {
            std::thread::sleep(time);
            post.send(|n| n.was_long = true);
        };
        // Without a thread it lets go in the next picture, as before.
        _ = std::thread::Builder::new().name("lets go".into()).spawn(waits);
    }

    /// The last picture is so long ago that nobody comes back to what was left before it. Where nobody sees the window its clock
    /// goes on until now for that, once: nothing wakes it again before the next picture.
    fn goes(&mut self) -> bool {
        if !std::mem::take(&mut self.nova.was_long) {
            return false;
        }
        let since = self.shown.map_or(Duration::ZERO, |at| at.elapsed());
        if let Some(left) = self.goes.checked_sub(since).filter(|it| !it.is_zero()) {
            self.wakes_in(left);
            return false;
        }
        self.looks = false;
        if self.nova.undrawn {
            self.nova.clock = self.nova.clock.max(self.ui.now / 1000.0 + since.as_secs_f64());
        }
        self.nova.undrawn
    }
}

impl Doc for Window {
    fn ui(&mut self) -> &mut Document {
        &mut self.ui
    }

    fn gpu(&mut self) -> Option<&mut dyn GpuPolicy> {
        self.lost.most = self.rate.most(&self.ui);
        #[cfg(feature = "measure")]
        if let Some(most) = crate::meter::most() {
            self.lost.most = Some(most);
        }
        Some(&mut self.lost)
    }

    fn waker(&mut self, wake: Wake) {
        self.nova.post().wakes(wake);
    }

    /// A window that nobody sees gets no pictures, but its engine goes on, and so does what has to reach the disk.
    fn refresh(&mut self) {
        // The kit gives no more pictures to one that is made small, so after a while without any it is looked at here.
        let still = self.shown.is_none_or(|at| at.elapsed() > STILL);
        self.nova.undrawn = self.away || self.ui.occluded() || still && self.rate.covers();
        let was = std::mem::replace(&mut self.nova.unseen, self.rate.behind || self.nova.undrawn);
        // From that picture on it looks for the end of it, see `Rate::hidden`. What the system hides it also shows again.
        if self.nova.unseen && !was && !self.ui.occluded() && crate::pages::any_in_front(&self.nova) {
            self.ui.wake_at(self.ui.now);
        }
        self.rate.came |= self.nova.listen();
        let goes = self.goes();
        self.nova.turn();
        if goes {
            #[cfg(not(windows))]
            crate::weighs::gives_back();
        }
        // An agent does not wait until somebody looks.
        if self.nova.undrawn {
            self.unseen = true;
            plugs::hurries(&self.nova);
            self.does();
        }
    }

    /// What came and what was pressed, then what that means, then the picture.
    fn tick(&mut self, _: f64) -> bool {
        crate::clock::begins(&mut self.ui);
        #[cfg(feature = "measure")]
        self.meter.iter_mut().for_each(crate::meter::Meter::begins);
        // `serve` has no screen that says how fast it is, and draws for one of 120.
        #[cfg(all(feature = "harness", not(test)))]
        if self.rate.screen == 0.0 {
            self.rate.screen = 120.0;
        }
        // The kit asks when the system says another thing. A session of Remote Desktop says the same, whatever the person
        // chooses in it.
        if self.says_less {
            self.ui.set_reduced_motion((self.less)(true));
        }
        crate::glide::goes_on(&mut self.ui);
        self.rate.set(&mut self.ui);
        let solid = self.solid();
        if std::mem::replace(&mut self.solid, solid) != solid {
            self.ui.set_reduced_transparency(solid);
        }
        self.drawing = true;
        self.nova.clock = self.ui.now / 1000.0;
        if self.rate.touched(&self.ui) {
            self.nova.desk.hands_are_here();
        }
        let desk = &self.nova.desk;
        let waits = || !desk.busy_now().is_empty() || crate::pages::any_in_front(&self.nova);
        let hidden = self.rate.hidden(&mut self.ui, waits);
        // The kit stops what runs by itself only on a Mac.
        self.ui.toggle_class(self.root, "unseen", hidden);
        self.ui.toggle_class(self.root, "no-light", self.rate.slow(self.ui.now));
        let uncovered = self.nova.unseen && !self.rate.behind;
        (self.nova.unseen, self.nova.undrawn) = (self.rate.behind, hidden);
        self.nova.rests = crate::pace::rests(&self.ui);
        if self.nova.unseen {
            plugs::hurries(&self.nova);
        }
        // With the second picture the first one is there.
        #[cfg(target_os = "macos")]
        if self.shown.is_some() {
            crate::shaders::hurries(false);
        }
        self.shown = Some(Instant::now());
        if !std::mem::replace(&mut self.looks, true) {
            self.wakes_in(self.goes);
        }
        self.nova.roomy = self.ui.viewport.w >= foot::ROOMY;
        self.nova.tall = self.ui.viewport.h >= talk::TALL;
        self.nova.high = self.ui.viewport.h;
        // A sign that is painted for nobody asks for no further picture. The system says so by itself when the window lies on
        // another desktop, and then it was not hidden here: its signs stood still for good.
        let away = hidden || self.ui.occluded();
        if std::mem::replace(&mut self.away, away) && !away {
            crate::signs::go_on(&mut self.ui);
        }
        if away {
            crate::clock::sleeps(&mut self.ui);
        }
        if hidden {
            // What came is shown in the first picture that somebody can see.
            self.refresh();
            return false;
        }
        self.nova.returns = std::mem::take(&mut self.unseen);
        #[cfg(feature = "harness")]
        crate::replay::plays(&mut self.ui, &mut self.nova);
        // Include engine mail already waiting when the first visible turn catches up.
        if uncovered {
            talk::uncovered(&mut self.ui);
            self.rate.came |= self.nova.listen();
        }
        // What one press does can bring the next.
        for _ in 0..4 {
            let pressed = self.pressed();
            if !self.nova.listen() && !pressed {
                break;
            }
        }
        let size = self.nova.desk.size();
        // Larger is as if the window were smaller.
        let wide = self.ui.viewport.w * 100.0 / f32::from(size);
        // The list makes room for a side when there is none for all three.
        let slim = self.nova.desk.slim();
        let (floor, list) = if slim { (NARROW_SLIM, panes::SLIM) } else { (NARROW, self.nova.list_wide()) };
        let least = list + panes::WITH_SIDE.0 + panes::WITH_SIDE.1 + 24.0;
        let narrow = wide < floor
            || wide < least
                && self
                    .nova
                    .desk
                    .tab()
                    .is_some_and(|t| t.panes().iter().any(|p| self.nova.desk.aside(p.id) == Some(Aside::Shown)));
        if self.wide != wide || self.size != size || self.nova.narrow != narrow {
            self.size = size;
            self.wide = wide;
            self.nova.wide = wide;
            self.nova.narrow = narrow;
            self.ui.toggle_class(self.root, "narrow", narrow);
            if !narrow && self.nova.is_open(left::OVER) {
                self.nova.shut();
            }
            self.nova.changed(Show::Tabs);
            self.nova.changed(Show::List);
        }
        self.nova.desk.set_most_beside(panes::most_beside(&self.nova));
        let larger = f32::from(size) / 100.0;
        let points = self.ui.scale * larger;
        let left = (self.nova.left_wide(), reach::panel(&self.nova));
        self.stands_on(self.nova.clock);
        self.ui.toggle_class(self.root, "slimmed", self.nova.slim());
        // Not asked for in the sheet: in a list that is drawn anew over a narrow window the kit looks at `@container` too early.
        self.ui.toggle_class(self.root, "slender", self.nova.list_wide() < left::SLENDER);
        self.ui.toggle_class(self.root, "screen", self.nova.screen && self.nova.large());
        if (self.points, self.left) != (points, left) {
            (self.points, self.left) = (points, left);
            // Its room does not grow with what is ours: `--tl-inset` comes from the kit, and is nothing in full screen.
            let theirs = format!("--theirs: calc(var(--tl-inset, 0px) / {larger})");
            let look = format!(
                "zoom: {larger}; --left-wide: {}px; --list-wide: {}px; --panel: {}px; {theirs}; {}",
                left.0,
                self.nova.list_wide(),
                left.1,
                whole_points(points)
            );
            self.ui.set_style(self.root, look);
            // The menus and hints of the kit stand beside the window.
            let all = self.ui.root();
            self.ui.style(all).var("--larger", larger);
            // One pixel of the screen, for a line that only hints at where something ends.
            self.ui.style(all).var("--thin", &format!("{}px", 1.0 / points));
        }
        self.show();
        let next = self.areas.iter_mut().filter_map(|area| area.beat(&mut self.ui, &self.nova)).reduce(f64::min);
        if let Some(next) = next {
            self.wake(next);
        }
        crate::clock::turn(&mut self.ui);
        false
    }

    fn fit(&mut self, _: f64) -> bool {
        self.drawing = true;
        #[cfg(test)]
        FITS.set(FITS.get() + 1);
        let (ui, nova) = (&mut self.ui, &self.nova);
        self.areas.iter_mut().for_each(|area| area.fit(ui, nova));
        false
    }

    /// After every key and press, and once in every picture. The next key may come before the next picture, and it belongs
    /// where this one led.
    fn document_frame_done(&mut self) {
        #[cfg(feature = "measure")]
        {
            self.meter.iter_mut().for_each(crate::meter::Meter::goes_on);
            crate::meter::lights(&mut self.ui);
        }
        #[cfg(feature = "harness")]
        crate::replay::sees(&mut self.ui, &self.nova);
        if std::mem::take(&mut self.drawing) {
            if self.ui.needs_paint() && !self.ui.occluded() {
                self.counted.picture(&self.nova.data, Instant::now(), &mut self.nova.flow.ways);
            }
        } else if press::urgent(&self.ui) {
            self.pressed();
            self.show();
        }
        self.copies();
    }

    /// A picture and files go into the talk. Words go where the keyboard is, as the kit does it.
    fn paste(&mut self, clipboard: &dyn Clipboard) -> bool {
        plugs::paste(&mut self.ui, clipboard) || talk::paste(&mut self.ui, &self.nova, clipboard)
    }

    fn attached(&mut self, host: &mut Host) {
        self.stands.begins(host);
        self.nova.window = window_of(host);
        #[cfg(windows)]
        {
            self.rate.window = host.hwnd().get();
            dark_frame(self.rate.window);
        }
        // To compare: a build for tests draws them itself when it is told to.
        let draws = cfg!(feature = "harness") && std::env::var_os("NOVA_DRAWS_SIGNS").is_some();
        self.rate.plays = cfg!(any(windows, target_os = "macos")) && !self.nova.small && !draws;
        #[cfg(target_os = "macos")]
        {
            nova_pages::stays_dark();
            nova_windows::ends_whole();
        }
    }

    fn preferences(&mut self, system: stencil_ui::Preferences) -> stencil_ui::Preferences {
        // The platform has just changed the frame before telling us.
        #[cfg(windows)]
        if !system.dark && self.rate.window != 0 {
            dark_frame(self.rate.window);
        }
        self.says_less = system.reduce_motion;
        self.says_solid = system.reduce_transparency;
        self.solid = self.solid();
        stencil_ui::Preferences {
            dark: true,
            reduce_motion: (self.less)(system.reduce_motion),
            reduce_transparency: self.solid,
            ..system
        }
    }

    fn sync(&mut self, host: &mut Host) {
        self.stands.sees(host, self.nova.desk.ground());
        self.rate.sees(host);
        over::has_window(&self.nova, host);
        self.nova.window = self.nova.window.or_else(|| window_of(host));
        // The kit learns it with the next picture, and that one would still be late.
        if self.rate.moves(&self.ui) {
            host.set_frame_limit(None);
        }
        #[cfg(feature = "measure")]
        if let Some(most) = crate::meter::most() {
            host.set_frame_limit(Some(most.into()));
        }
        let screen = !self.nova.small && host.is_fullscreen();
        if std::mem::replace(&mut self.nova.screen, screen) != screen {
            self.nova.changed(Show::Tabs);
        }
        crate::float::hangs(&mut self.nova, host);
        #[cfg(windows)]
        host.set_maximize_rect(self.ui.get_element_by_id("maximize").map(|it| self.ui.rect(it).raw()));
        if self.nova.small {
            over::sync(&mut self.nova, host)
        } else if self.shown.is_some() {
            setup::shown(&mut self.nova);
            #[cfg(target_os = "macos")]
            {
                let ready = setup::ready(&self.nova);
                if self.bar != Some(ready) {
                    self.bar = Some(ready);
                    self.menus.set_bar(Some(setup::bar(ready)));
                }
            }
        }
        #[cfg(windows)]
        if self.shown.is_some() && !std::mem::replace(&mut self.has_card, true) {
            crate::card::let_go();
        }
        if self.nova.see::<over::rights::Page>().opens_again {
            self.nova.my::<over::rights::Page>().opens_again = false;
            lost::reopen(&mut self.nova);
        }
        match lost::turn(&self.nova, Instant::now()) {
            Some(Turn::Opens(row)) => {
                lost::opens(row, false);
                // When its question still stands, that one is answered, and all close with the answer.
                let press = DialogResponse::Button { index: 0, checked: None };
                if !self.asked.is_some_and(|it| host.answer_dialog(it, press).is_ok()) {
                    over::larges::all_close(&mut self.nova);
                }
            }
            Some(Turn::Asks(soon)) => self.asked = Some(host.message_box(&lost::question(soon))),
            None => {}
        }
        // Each window wakes for the end of the wait, for nobody knows which one is there then.
        if !self.waits
            && let Some(wait) = lost::waits()
        {
            self.waits = true;
            let post = self.nova.post();
            std::thread::spawn(move || {
                std::thread::sleep(wait);
                post.send(|_| ());
            });
        }
        self.nova.take_asks().into_iter().for_each(|ask| ask(host));
        self.copies();
        for (dialog, then) in self.nova.take_dialogs() {
            self.dialogs.push((host.open_dialog(&dialog), then));
        }
        for (dialog, then) in self.nova.take_saves() {
            self.dialogs.push((host.save_dialog(&dialog), then));
        }
    }

    fn host_event(&mut self, host: &mut Host, event: &stencil_window::Event) -> bool {
        use stencil_window::Event;
        let (id, files) = match event {
            Event::Dialog { id, result: DialogResult::Message { button, .. } }
                if self.asked.take_if(|it| it == id).is_some() =>
            {
                lost::answered(*button == 0);
                over::larges::all_close(&mut self.nova);
                return true;
            }
            Event::Dialog { id, result: DialogResult::Open { files, .. } } => (id, files.clone()),
            Event::Dialog { id, result: DialogResult::Save(to) } => (id, to.iter().cloned().collect()),
            // Whichever window said it: it leads into the large one, which opens again for it.
            Event::NotificationClicked { id, action } => {
                let Some(it) = alerts::pressed(&mut self.nova, id, action.as_deref()) else { return false };
                if let alerts::Pressed::Leads(to, of, reply) = it {
                    over::leads_and(host, to, move |n| alerts::leads(n, to, of, reply.as_ref()));
                }
                self.ui.wake_at(self.ui.now);
                return true;
            }
            Event::SecondInstance { args, .. } => return self.again(args, host),
            // A Mac hands links over like this.
            Event::OpenUrl(link) => return self.again(std::slice::from_ref(link), host),
            Event::GlobalShortcut(_) => {
                over::called(&mut self.nova, host);
                self.ui.wake_at(self.ui.now);
                return true;
            }
            Event::CloseRequested if self.nova.small => return over::closes(&mut self.nova, host),
            Event::CloseRequested => {
                over::stays(self.nova.no);
                return false;
            }
            _ => return false,
        };
        let Some(at) = self.dialogs.iter().position(|(it, _)| it == id) else { return false };
        let (_, then) = self.dialogs.swap_remove(at);
        if !files.is_empty() {
            then(&mut self.nova, files);
        }
        self.ui.wake_at(self.ui.now);
        true
    }

    fn backdrop(&self) -> stencil_window::Backdrop {
        if self.nova.small {
            return over::BACKDROP;
        }
        #[cfg(not(target_os = "macos"))]
        return crate::pages::backdrop(&self.nova);
        #[cfg(target_os = "macos")]
        crate::pages::backdrop()
    }

    fn menus(&mut self) -> Option<&mut stencil_window::Menus> {
        Some(&mut self.menus)
    }

    fn menu_action(&mut self, what: &str) {
        #[cfg(target_os = "macos")]
        if what == setup::MENU {
            return setup::asked(&mut self.nova);
        }
        over::chosen(&mut self.nova, what);
    }

    fn tray_clicked(&mut self) {
        over::chosen(&mut self.nova, "over");
    }

    fn window_focus(&mut self, focused: bool) {
        over::focus(&mut self.nova, focused);
        if !self.nova.small {
            over::rights::focus(&mut self.nova, focused)
        }
        self.nova.act(|desk| desk.focus(focused));
        crate::pages::in_front(&mut self.nova, focused);
        if focused {
            crate::alerts::leave::looks(&mut self.nova);
            self.nova.retry_connections();
            crate::usage::look(&mut self.nova);
            control::back(&mut self.nova);
            crate::changes::back(&mut self.nova);
            first::back(&mut self.nova);
        } else {
            moving::breaks(&mut self.ui);
            self.stands.keep();
            plugs::hurries(&self.nova);
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        over::larges::closes(&mut self.nova);
        let gone = over::larges::gives(&self.nova);
        // A program has one place, and a test has many windows in one program.
        let ends = !cfg!(test) && over::last(self.nova.small, self.nova.no);
        if ends {
            setup::closes();
        }
        self.stands.keep();
        self.areas.clear();
        self.nova.leave();
        if let Some(other) = gone {
            #[cfg(windows)]
            crate::pages::leaves(self.nova.window.unwrap_or_default());
            over::larges::forgets(&self.nova, &other);
        }
        // What this one had to do for the card is the part of another one now.
        if !ends && lost::is_gone() {
            over::wakes();
        }
        if ends {
            lost::start();
            over::ends();
            // Not in `main`: the kit ends the program without going back there.
            setup::after();
            // The program itself needs seconds to end, and the next one need not wait for that.
            setup::leaves();
        }
        // Windows ends no program before each of its threads had its turn.
        nova_first::lifts();
        #[cfg(all(windows, feature = "harness"))]
        setup::report_release("before exit");
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn the_running_window_has_the_same_icon_as_the_launcher() {
        stencil_platform::set_app_identity(super::desktop_identity());
        // The kit registers the generated identity a second time as its event loop starts.
        stencil_platform::set_app_identity(<super::Window as stencil_window::App>::identity());
        let icon = stencil_platform::app_identity().icon.expect("Windows would use its generic icon");
        assert!(icon.ico == include_bytes!("../../assets/nova.ico"));
        // Windows asks for a PNG at registration when showing notifications.
        assert!(icon.png_for(256) == include_bytes!("../../assets/nova.png"));
    }

    /// Each rule of the sheets held room for what most of them never ask for, lists of one or two had room for four, and a table
    /// stayed that is only needed while they come in: 3.4 MB in every window.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_rule_of_the_sheets_has_no_room_for_what_it_does_not_ask_for() {
        let holds = || {
            // SAFETY: it only counts what is alive in the heap.
            let it = unsafe { libc::mallinfo2() };
            it.uordblks + it.hblkhd
        };
        // What all of them share comes with the first one.
        drop(super::paper());
        let before = holds();
        let ui = super::paper();
        let with = holds() - before;
        let rules: usize = ui.sheets().iter().map(|it| it.rules).sum();
        println!("{with} bytes for {rules} rules");
        assert!(with / rules < 700, "{} bytes for each of {rules} rules", with / rules);
    }

    /// Each of some thousand rules lay there taken apart for matching, and what a window shows asks for the parts of one in
    /// fifteen: 1.4 MB in fourteen thousand pieces.
    #[test]
    fn a_rule_is_taken_apart_when_something_asks_for_it() {
        let counts = |ui: &stencil_ui::Document| {
            let all = ui.sheets();
            (all.iter().map(|it| it.asked).sum::<usize>(), all.iter().map(|it| it.rules).sum::<usize>())
        };
        let (asked, rules) = counts(&super::paper());
        assert_eq!(asked, 0, "of {rules} rules, and nothing stands on the page yet");
        let mut s = crate::tests::Screen::new();
        s.frame();
        let start = counts(&s.window.ui);
        s.general();
        let settings = counts(&s.window.ui);
        println!("{start:?} after a start, {settings:?} with the settings open");
        assert!(start.0 > 0 && start.0 <= settings.0, "{start:?} {settings:?}");
        assert!(settings.0 * 10 < settings.1, "{} of {} rules lie there taken apart", settings.0, settings.1);
    }

    /// Else what a window draws with would be missing, and it would wait for it.
    #[test]
    fn what_is_never_made_is_never_asked_for() {
        use stencil_window::GpuPolicy as _;
        assert!(super::wishes().never_msaa);
        assert_eq!(crate::lost::Lost::default().render_options().msaa, 1);
    }
}
