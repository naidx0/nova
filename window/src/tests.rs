//! The whole window without a screen: a real engine with the pretend agent, a pointer, keys, and frames as they come.

use std::rc::Rc;
use std::time::{Duration, Instant};

use stencil_kit::missing_tokens;
use stencil_ui::gfx::GpuInfo;
use stencil_ui::{
    EditCommand, HostRequest, InputEvent, Key, Modifiers, NodeId, Physical, Pointer, PointerButton, ScrollPhase,
};
use stencil_window::{Doc, FrameState};
use tempfile::TempDir;

use crate::nova::{Start, box_id};
use crate::start::{THEME, Window};

mod at_work;
mod flows;
mod places;
#[cfg(windows)]
mod real;
mod scrolls;

/// Milliseconds between two pictures.
const FRAME: f64 = 16.0;

pub struct Screen {
    pub window: Window,
    pub now: f64,
    /// Its engine ends with it.
    data: Rc<TempDir>,
    pub pictures: FrameState,
    /// What draws it, as in a window: one document has one renderer.
    draws: Option<(stencil_ui::gfx::Gpu, stencil_ui::gfx::Renderer)>,
}

/// An engine for this folder, in this process. It ends with the test.
pub fn engine(data: &TempDir) {
    let folder = data.path().to_string_lossy().into_owned();
    let tools = ["--exact", "--ignored", "tests::the_tools_of_an_agent"].map(|word| format!("--first={word}"));
    std::thread::spawn(move || nova_host::program([folder, "--pretend".into()].into_iter().chain(tools)));
}

/// `NOVA_ONE_BY_ONE=8 cargo nextest run ...`: in all these tests, as with `Screen::one_by_one`.
pub fn pause() -> u64 {
    std::env::var("NOVA_ONE_BY_ONE").ok().map_or(0, |it| it.parse().expect("so many milliseconds"))
}

/// Seconds that the processors worked for this program so far, on all its threads. Where many tests run beside each other the
/// clock on the wall also counts what the others do.
#[cfg(target_os = "linux")]
pub fn worked() -> f64 {
    let all = std::fs::read_to_string("/proc/self/stat").unwrap();
    // Its name comes before and can have spaces. A hundred of these are a second.
    let all: Vec<_> = all.rsplit_once(')').unwrap().1.split_whitespace().collect();
    all[11..13].iter().map(|it| it.parse::<f64>().unwrap() / 100.0).sum()
}

#[cfg(target_os = "macos")]
pub fn worked() -> f64 {
    let mut all = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: only these numbers are written, and zeros are numbers too.
    let all = unsafe {
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, all.as_mut_ptr()), 0);
        all.assume_init()
    };
    [all.ru_utime, all.ru_stime].iter().map(|it| it.tv_sec as f64 + f64::from(it.tv_usec) / 1e6).sum()
}

#[cfg(windows)]
pub fn worked() -> f64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let [mut began, mut ended, mut inside, mut ours] = [FILETIME::default(); 4];
    // SAFETY: only these numbers are written.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut began, &mut ended, &mut inside, &mut ours) }.unwrap();
    let seconds = |it: FILETIME| ((u64::from(it.dwHighDateTime) << 32) + u64::from(it.dwLowDateTime)) as f64 / 1e7;
    seconds(inside) + seconds(ours)
}

/// Not a test: this program again, as the one that gives an agent Nova's own tools.
#[test]
#[ignore = "the engine of a test starts it"]
fn the_tools_of_an_agent() {
    let mut args = std::env::args().skip_while(|a| a != "mcp").skip(1).peekable();
    if args.peek().is_some() {
        let _ = nova_mcp::program(args);
        // Who started it is gone by now, and the tests would complain that nobody hears how this one went.
        std::process::exit(0);
    }
}

/// Not a test either: this program as the pretend mail server that a person added.
#[test]
#[ignore = "the engine of a test starts it"]
fn a_server_of_the_person() {
    let args: Vec<_> = std::env::args().skip_while(|a| a != "pretend-server").collect();
    if !args.is_empty() {
        let _ = nova_host::program(args.into_iter());
    }
}

/// What a person pastes to have it.
pub fn server(name: &str, at: &std::path::Path, mail: bool) -> String {
    let me = std::env::current_exe().unwrap();
    let mut args = vec!["--exact".into(), "--ignored".into(), "tests::a_server_of_the_person".into()];
    args.extend(["pretend-server".into(), at.display().to_string()]);
    args.extend(mail.then(|| "mail".to_owned()));
    serde_json::json!({"mcpServers": {name: {"command": me, "args": args}}}).to_string()
}

thread_local! {
    /// How many cards of who helps and lines of a list were built.
    pub static BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How often all that Nova knows was put together as panels.
    pub static PUT_TOGETHER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Session 0 is that of services, where a program started from another computer lands. It never has a screen.
#[cfg(windows)]
pub fn has_screen() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ProcessIdToSessionId(process: u32, session: *mut u32) -> i32;
    }
    let mut session = 0;
    // SAFETY: this program itself, and a place for the answer.
    unsafe { ProcessIdToSessionId(std::process::id(), &mut session) != 0 && session != 0 }
}

/// The graphics card. On Windows with the finished shaders that the program brings: to compile them takes a minute, each time.
pub fn gpu() -> stencil_ui::gfx::Gpu {
    #[cfg(windows)]
    {
        let dir = std::env::temp_dir().join("nova-test-shaders");
        crate::shaders::give(&dir);
        stencil_ui::gfx::set_shader_cache(dir);
    }
    stencil_ui::gfx::Gpu::new().unwrap()
}

fn renders() -> (stencil_ui::gfx::Gpu, stencil_ui::gfx::Renderer) {
    let gpu = gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    renderer.set_gpu_timing(&gpu, true);
    renderer.set_options(&gpu, &stencil_window::GpuPolicy::render_options(&mut crate::lost::Lost::default()));
    (gpu, renderer)
}

/// What stands there, at the scale it was laid out for, as a window does it: letters are cut for that one.
pub fn drawn(
    ui: &mut stencil_ui::Document,
    gpu: &stencil_ui::gfx::Gpu,
    renderer: &mut stencil_ui::gfx::Renderer,
) -> stencil_ui::gfx::Image {
    ui.scene(gpu, renderer);
    let (size, scale, ground) = (ui.viewport, ui.scale, ui.canvas_color());
    let (scene, fonts) = ui.last_frame();
    let [w, h] = [size.w, size.h].map(|it| (it * scale) as u32);
    renderer.render_to_image(gpu, scene, fonts, w, h, scale, ground)
}

/// Every glass in this picture that lies in something that is only partly there. The kit draws such a parent by itself first,
/// so the glass sees nothing of what lies behind that and is clear until the parent is all there. It has to fade by itself.
/// One in another glass sees what is in that one, which is blurred already. `Screen` asks this after each picture.
pub fn clear_glass(doc: &stencil_ui::Document) -> Vec<String> {
    use stencil_ui::css::{Property, Value};
    let (mut clear, mut all) = (vec![], vec![(doc.root(), false)]);
    while let Some((node, fades)) = all.pop() {
        if doc.node(node).is_text() {
            continue;
        }
        let style = &doc.node(node).style().computed;
        let part = style.number(Property::Opacity).unwrap_or(1.0);
        if part == 0.0 {
            continue;
        }
        let glass = matches!(style.get(Property::BackdropFilter), Value::Filters(it) if !it.is_empty());
        if glass && fades && doc.visible(node) {
            let way: Vec<_> = doc
                .inclusive_ancestors(node)
                .map(|it| {
                    let it = doc.node(it);
                    let part = it.style().computed.number(Property::Opacity).unwrap_or(1.0);
                    format!("{:?} {part}", it.classes)
                })
                .collect();
            clear.push(way.join(" in "));
        }
        let fades = !glass && (fades || part < 1.0);
        all.extend(doc.children(node).iter().map(|&it| (it, fades)));
    }
    clear
}

/// One moment of a screen that shows 120 pictures a second, as a window comes to it: nothing asks for a picture but what the
/// window itself asks.
pub struct Moment {
    /// The window has something new to draw.
    pub drawn: bool,
    /// How many boxes were laid out for it.
    pub laid: u64,
    /// Milliseconds: what is worked out before it, and what drawing it takes.
    pub works: f64,
    pub draws: f64,
    /// Of what is worked out: what finds styles and places. The rest is building, and what was pressed.
    pub lays: f64,
    /// Of drawing: what the graphics card takes, where it tells.
    pub card: f64,
}

/// A number that somebody asked for: the words of a green test are shown to nobody. `NOVA_PICTURES=<folder>`.
pub fn notes(name: &str, words: &str) {
    if let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(format!("{name}.txt")), words).unwrap();
    }
}

impl Screen {
    /// The next one, while a hand is there: the window gives what moves every picture for a second after each touch. After an
    /// event call `pictures.invalidate`, as a window does.
    pub fn moment(&mut self) -> Moment {
        self.moment_of(|_| ())
    }

    /// The first one after something was done, which counts from there.
    pub fn moment_of(&mut self, does: impl FnOnce(&mut Self)) -> Moment {
        let policy = self.window.ui.frame_policy();
        self.window.ui.set_frame_policy(stencil_ui::anim::FramePolicy { interacting: true, ..policy });
        self.window.ui.take_flush_times();
        let from = Instant::now();
        does(self);
        self.goes_to_picture(self.now + 1000.0 / 120.0);
        let works = from.elapsed().as_secs_f64() * 1000.0;
        // It looks at the whole window, which no window does for a picture.
        self.sees_through_glass();
        let (drawn, took) = (self.window.ui.needs_paint(), self.window.ui.take_flush_times());
        let from = Instant::now();
        let card = if drawn { self.draw() } else { 0.0 };
        let draws = from.elapsed().as_secs_f64() * 1000.0;
        Moment { drawn, laid: took.laid_out, works, draws, lays: took.style_ms + took.layout_ms, card }
    }

    /// What `moment_of` draws with, and what that holds.
    pub fn card(&mut self) -> &mut stencil_ui::gfx::Renderer {
        &mut self.draws.get_or_insert_with(renders).1
    }

    /// As a window draws it, until the graphics card is ready with it: nothing is read back, which took longer than drawing in
    /// a large one. What the card took.
    fn draw(&mut self) -> f64 {
        let (gpu, renderer) = self.draws.get_or_insert_with(renders);
        let ui = &mut self.window.ui;
        let (size, scale, ground) = (ui.viewport, ui.scale, ui.canvas_color());
        let [w, h] = [size.w, size.h].map(|it| (it * scale).round() as u32);
        let (scene, fonts) = ui.frame(gpu, renderer);
        renderer.render_offscreen(gpu, scene, fonts, w, h, scale, ground);
        gpu.wait_idle();
        renderer.poll_gpu_timing();
        renderer.take_gpu_times().last().copied().unwrap_or_default()
    }

    /// How wide and high the picture is that the kit keeps of this part of the window, in points.
    pub fn drawn_at(&self, node: NodeId) -> [f32; 2] {
        let id = self.window.ui.fragment_roots().into_iter().find(|it| it.0 == node).expect("a part drawn by itself").1;
        let all = self.draws.as_ref().expect("a picture").1.memory(usize::MAX).largest;
        all.iter().find(|it| it.id == id).expect("its picture").px.map(|it| it as f32 / self.window.ui.scale)
    }

    /// What the pretend agent was told.
    pub fn log(&self) -> String {
        std::fs::read_to_string(self.data.path().join("pretend.log")).unwrap_or_default()
    }

    pub fn new() -> Self {
        Self::with(|_| ())
    }

    /// What the engine says comes one word after the other from now on, with so many milliseconds between two of them, as over a
    /// slow line. Here it comes in heaps, and what stands between two words of a heap is in no picture. A person sees it.
    pub fn one_by_one(&self, ms: u64) {
        self.window.nova.one_by_one.store(ms, std::sync::atomic::Ordering::Relaxed);
    }

    /// What its engine keeps.
    pub fn folder(&self) -> &std::path::Path {
        self.data.path()
    }

    /// With something in the folder before the engine looks there.
    pub fn with(before: impl FnOnce(&std::path::Path)) -> Self {
        let data = tempfile::tempdir().unwrap();
        before(data.path());
        engine(&data);
        Self::on(data)
    }

    /// The first start on a computer: the window is there before its engine, which comes with `engine_comes`.
    pub fn before_its_engine() -> Self {
        let data = Rc::new(tempfile::tempdir().unwrap());
        let window = open(&data, false, 1);
        let mut screen = Self { window, now: 0.0, data, pictures: FrameState::default(), draws: None };
        screen.run(200.0);
        screen
    }

    pub fn engine_comes(&self) {
        engine(&self.data);
    }

    /// On a folder that has its engine already.
    pub fn on(data: impl Into<Rc<TempDir>>) -> Self {
        Self::opened(data.into(), false, 1)
    }

    fn opened(data: Rc<TempDir>, small: bool, no: u32) -> Self {
        let mut screen =
            Self { window: open(&data, small, no), now: 0.0, data, pictures: FrameState::default(), draws: None };
        screen.run(200.0);
        screen.until("its computer answers", |s| {
            s.window.nova.desk.computers().iter().any(|c| c.reach == nova_desk::Reach::Here)
        });
        screen
    }

    /// One more window on the same engine, as on another device.
    pub fn beside(&self) -> Self {
        Self::on(self.data.clone())
    }

    /// The small window of the same program, over every other: see `over`.
    pub fn small(&self) -> Self {
        Self::opened(self.data.clone(), true, 1)
    }

    /// The second large window of the same program.
    pub fn second(&self) -> Self {
        Self::opened(self.data.clone(), false, 2)
    }

    /// A large window that came out of this one, with what it was given.
    pub fn holding(&self, nova: crate::nova::Nova) -> Self {
        let mut window = Window::of(nova);
        window.ui.set_viewport(1440.0, 900.0, 1.0);
        let mut screen =
            Self { window, now: 0.0, data: self.data.clone(), pictures: FrameState::default(), draws: None };
        screen.frame();
        screen
    }

    /// Closes the window and opens it again on the same folder.
    pub fn again(self) -> Self {
        self.again_with(|_| ())
    }

    /// The same, and this happens before its first picture.
    pub fn again_with(self, first: impl FnOnce(&mut Window)) -> Self {
        let Self { window, data, .. } = self;
        drop(window);
        let mut window = open(&data, false, 1);
        first(&mut window);
        let mut screen = Self { window, now: 0.0, data, pictures: FrameState::default(), draws: None };
        screen.run(200.0);
        screen
    }

    /// The pretend agent goes on behind its `hold` of this name.
    pub fn goes_on(&self, name: &str) {
        std::fs::write(self.folder().join(name), "").unwrap();
    }

    /// One picture.
    pub fn frame(&mut self) {
        // Its engine may have said something, which wakes a real window.
        self.pictures.invalidate();
        self.frame_at(self.now + FRAME);
    }

    /// The next picture while the clock as good as stands, however many there are.
    pub fn stands(&mut self) {
        self.pictures.invalidate();
        self.frame_at(self.now + 0.001);
    }

    pub fn frame_at(&mut self, now: f64) {
        self.goes_to_picture(now);
        self.sees_through_glass();
    }

    fn goes_to_picture(&mut self, now: f64) {
        self.now = now;
        // The kit's own way to a picture, which leaves out what this one does not need.
        let begun = self.pictures.begin(&mut self.window, now, now);
        self.pictures.finish(&mut self.window, begun);
    }

    fn sees_through_glass(&self) {
        let clear = clear_glass(&self.window.ui);
        assert!(clear.is_empty(), "glass that sees nothing of what lies behind it, as a parent of it fades: {clear:?}");
    }

    /// The next picture, with as much time gone in there as here since `from`, when its clock stood at `start`. How much that
    /// is.
    pub fn keeps_time(&mut self, from: Instant, start: f64) -> f64 {
        let at = from.elapsed().as_secs_f64() * 1000.0;
        self.pictures.invalidate();
        self.frame_at(start + at.max(self.now - start + 0.1));
        at
    }

    /// As much time passes in there as here.
    pub fn live(&mut self, ms: f64, mut each: impl FnMut(&mut Self, f64)) {
        let (from, start) = (Instant::now(), self.now);
        loop {
            let at = self.keeps_time(from, start);
            each(self, at);
            if at >= ms {
                return;
            }
            std::thread::sleep(Duration::from_millis(6));
        }
    }

    pub fn run(&mut self, ms: f64) {
        let end = self.now + ms;
        while self.now < end {
            self.frame();
        }
    }

    /// So many seconds pass at once.
    pub fn jump(&mut self, seconds: f64) {
        self.pictures.invalidate();
        self.frame_at(self.now + seconds * 1000.0);
        self.run(48.0);
    }

    /// What a test did by itself since the last picture is not to be seen yet, and who asks the page then is told of the one
    /// before. So it is drawn first, while next to no time goes by in here.
    fn draws_what_was_done(&mut self) {
        if self.window.nova.is_stirred() {
            self.pictures.invalidate();
            self.frame_at(self.now + 0.001);
        }
    }

    /// Goes on until it is so. The engine works in real time.
    pub fn until(&mut self, what: &str, so: impl Fn(&Self) -> bool) {
        self.draws_what_was_done();
        let end = Instant::now() + Duration::from_secs(20);
        while !so(self) {
            assert!(Instant::now() < end, "never: {what}\n{}\n{:?}", self.text(), self.window.nova.note());
            self.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// What was pressed in here goes out once the disk has it, and that is some pictures later on a Mac. For a second window that
    /// nobody draws after that.
    pub fn goes_out(&mut self) {
        self.frame();
        self.until("it is out", |s| s.window.nova.is_out());
    }

    /// What the engine says comes in while next to no time goes by in here. So what moves for it begins with all of it, however
    /// busy the machine is.
    pub fn comes(&mut self, what: &str, so: impl Fn(&Self) -> bool) {
        self.draws_what_was_done();
        let end = Instant::now() + Duration::from_secs(20);
        while !so(self) {
            assert!(Instant::now() < end, "never: {what}\n{}", self.text());
            self.pictures.invalidate();
            self.frame_at(self.now + 0.001);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// How much of it one sees, while its edge is on its way.
    pub fn seen(&self, node: NodeId) -> [f32; 4] {
        let r = crate::glide::seen(&self.window.ui, node);
        [r.x, r.y, r.w, r.h]
    }

    pub fn all(&self, what: &str) -> Vec<NodeId> {
        self.window.ui.query_all(what).unwrap()
    }

    pub fn one(&self, what: &str) -> NodeId {
        let all = self.all(what);
        assert_eq!(all.len(), 1, "{what} in\n{}", self.text());
        all[0]
    }

    pub fn text(&self) -> String {
        self.window.ui.text_content(self.window.ui.root())
    }

    pub fn says(&self, what: &str) -> String {
        self.all(what).into_iter().map(|it| self.window.ui.text_content(it)).collect::<Vec<_>>().join("\n")
    }

    /// What a person does, as the window hands it on: each by itself, whether or not a picture came between.
    pub fn does(&mut self, event: InputEvent) {
        self.takes(event);
    }

    /// The same, and whether anything took it.
    pub fn takes(&mut self, event: InputEvent) -> bool {
        let took = self.window.ui.handle_input(event);
        self.window.document_frame_done();
        took
    }

    pub fn middle(&mut self, node: NodeId) -> (f32, f32) {
        let r = self.window.ui.rect(node).raw();
        assert!(r.w > 0.0 && r.h > 0.0, "nothing to press: {r:?}");
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    /// Nobody presses what is not in sight yet: where its place opens just now, one waits until it is there.
    pub fn opens_first(&mut self, node: NodeId) {
        // A pane beside another one comes from its edge. A busy machine draws few pictures until what is in it is known.
        for _ in 0..40 {
            let Some(pane) = self.window.ui.closest(node, ".pane") else { break };
            let ([x, _, w, _], [from, _, wide, _]) = (self.rect(node), self.seen(pane));
            if (from..=from + wide).contains(&(x + w / 2.0)) {
                break;
            }
            self.frame();
        }
        for _ in 0..40 {
            let Some(place) = self.window.ui.closest(node, ".rolls.opens, .question") else { return };
            let ([_, y, _, h], [_, top, _, high]) = (self.rect(node), self.rect(place));
            // A question comes from below, out of the box.
            let hidden = self.window.ui.matches(place, ".question") && y < top - 0.5;
            if !hidden && y + h <= top + high + 0.5 {
                return;
            }
            self.frame();
        }
    }

    pub fn press_with(&mut self, node: NodeId, button: PointerButton) {
        self.opens_first(node);
        self.sees_first(node);
        let (x, y) = self.middle(node);
        self.press_at(x, y, button);
    }

    /// Nobody presses what comes under the pointer before it is there (`not-yet` in look.css).
    fn sees_first(&mut self, node: NodeId) {
        use stencil_ui::css::{Keyword, Property};
        let ui = &self.window.ui;
        let hidden = ui.node(node).style().computed.is(Property::PointerEvents, Keyword::None);
        if hidden && ui.attr(node, "disabled").is_none() {
            self.over(node);
            self.run(300.0);
        }
    }

    /// A finger, which is over nothing before it touches: how long it stays there.
    pub fn taps(&mut self, node: NodeId, ms: f64) {
        let (x, y) = self.middle(node);
        let pointer = Pointer { kind: stencil_ui::PointerType::Touch, id: 7, pressure: 0.5, ..Pointer::default() };
        let (button, mods) = (PointerButton::Primary, Modifiers::default());
        self.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        self.run(ms);
        self.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        self.frame();
    }

    /// Whatever is there.
    pub fn press_at(&mut self, x: f32, y: f32, button: PointerButton) {
        self.press_at_with(x, y, button, Modifiers::default());
    }

    pub fn press_modified(&mut self, node: NodeId, button: PointerButton, mods: Modifiers) {
        self.opens_first(node);
        self.sees_first(node);
        let (x, y) = self.middle(node);
        self.press_at_with(x, y, button, mods);
    }

    fn press_at_with(&mut self, x: f32, y: f32, button: PointerButton, mods: Modifiers) {
        let pointer = Pointer::default();
        self.does(InputEvent::PointerMove { x, y, pointer, mods });
        self.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        self.frame();
        self.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        self.run(48.0);
    }

    /// A press on one that helps says what it did last, and leads to its page from there.
    pub fn goes_to(&mut self, helper: NodeId) {
        // Its line is there a moment before its session is, and can be pressed from then on.
        self.until("it can be pressed", |s| s.window.ui.attr(helper, "disabled").is_none());
        self.press_with(helper, PointerButton::Primary);
    }

    /// The same, and no picture was drawn since.
    pub fn tap(&mut self, what: &str) {
        let ((x, y), button, pointer, mods) =
            (self.middle(self.one(what)), PointerButton::Primary, Pointer::default(), Modifiers::default());
        self.does(InputEvent::PointerMove { x, y, pointer, mods });
        self.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        self.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    }

    /// The pointer comes to its middle.
    pub fn over(&mut self, node: NodeId) {
        let ((x, y), pointer, mods) = (self.middle(node), Pointer::default(), Modifiers::default());
        self.does(InputEvent::PointerMove { x, y, pointer, mods });
        self.frame();
    }

    /// The pointer leaves everything that says something about where it is.
    pub fn over_nothing(&mut self) {
        let (x, y, pointer, mods) = (self.window.ui.viewport.w - 40.0, 300.0, Pointer::default(), Modifiers::default());
        self.does(InputEvent::PointerMove { x, y, pointer, mods });
        self.frame();
    }

    /// Takes hold of it and lets it go there, on the way in some steps.
    pub fn pulls(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.carries(from, to);
        let ((x, y), pointer, mods) = (to, Pointer::default(), Modifiers::default());
        self.does(InputEvent::PointerUp { x, y, button: PointerButton::Primary, pointer, mods });
        self.run(64.0);
    }

    /// The same, and it is still in the hand.
    pub fn carries(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
        self.does(InputEvent::PointerMove { x: from.0, y: from.1, pointer, mods });
        self.does(InputEvent::PointerDown { x: from.0, y: from.1, button, clicks: 1, pointer, mods });
        self.frame();
        for step in 1..=8 {
            let at = |a: f32, b: f32| a + (b - a) * step as f32 / 8.0;
            self.does(InputEvent::PointerMove { x: at(from.0, to.0), y: at(from.1, to.1), pointer, mods });
            self.frame();
        }
    }

    /// The words of each of them that has a place on the screen.
    pub fn sees(&mut self, what: &str) -> Vec<String> {
        let all = self.all(what).into_iter().filter(|it| self.window.ui.rect(*it).raw().w > 0.0).collect::<Vec<_>>();
        all.into_iter().map(|it| self.window.ui.text_content(it)).collect()
    }

    /// Whoever wants to see who helps presses their sign, and has them on a glass over the box.
    pub fn watch(&mut self) {
        self.until("who helps has a sign", |s| !s.all(".crew-switch").is_empty());
        // An agent that sends one after the other says something else between two of them, and its line is another one then.
        for _ in 0..20 {
            if !self.all(".crew-glass").is_empty() {
                return;
            }
            let Some(&switch) = self.all(".crew-switch").first() else {
                self.run(32.0);
                continue;
            };
            self.press_with(switch, PointerButton::Primary);
            self.over_nothing();
            // It has grown.
            self.run(300.0);
        }
    }

    pub fn rect(&mut self, node: NodeId) -> [f32; 4] {
        let r = self.window.ui.rect(node).raw();
        [r.x, r.y, r.w, r.h]
    }

    pub fn press(&mut self, what: &str) {
        let node = self.one(what);
        self.press_with(node, PointerButton::Primary);
    }

    /// All that the first page of Connections has, and not only what fits under the rest.
    pub fn every(&mut self) {
        if !self.all("#shop-every").is_empty() {
            self.press("#shop-every");
            self.run(300.0);
        }
    }

    /// One of those that stand there then.
    pub fn adds(&mut self, what: &str) {
        self.every();
        let it = self.one(what);
        self.window.ui.scroll_into_view(it, stencil_ui::ScrollBlock::Nearest);
        self.run(300.0);
        self.press(what);
    }

    /// A line of the page Connections, wherever it stands: with what one has, or with the agents that are not here.
    pub fn finds(&mut self, row: &str) -> NodeId {
        if self.all(row).is_empty() && !self.all("#overview").is_empty() {
            self.press("#overview");
            self.run(300.0);
        }
        if self.all(row).is_empty() {
            self.every();
            if !self.all("#add-agent").is_empty() {
                self.adds("#add-agent");
                self.run(300.0);
            }
        }
        self.run(64.0);
        // In half a window what one has and the rest stand there by turns.
        let line = self.one(row);
        let id = self.window.ui.attr(line, "id").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default();
        if !self.all(&format!("#open-{id}")).is_empty() {
            return line;
        }
        if self.rect(line)[2] == 0.0 {
            self.press("#half-yours");
            self.run(300.0);
        }
        self.window.ui.scroll_into_view(line, stencil_ui::ScrollBlock::Nearest);
        self.run(64.0);
        // What came meanwhile may have drawn it anew.
        self.one(row)
    }

    /// One line of the page Connections opened at the right. This is what it stands in there.
    pub fn opens(&mut self, row: &str) -> String {
        let line = self.finds(row);
        let id = self.window.ui.attr(line, "id").and_then(|it| Some(it.text()?.into_owned())).expect("a name");
        let open = format!("#open-{id}");
        if self.all(&open).is_empty() {
            self.press_with(line, PointerButton::Primary);
            self.run(300.0);
        }
        self.one(&open);
        open
    }

    /// The one press of a line there: in the line itself while it needs the person, else where it is open.
    pub fn act_of(&mut self, row: &str) -> String {
        let line = self.finds(row);
        let id = self.window.ui.attr(line, "id").and_then(|it| Some(it.text()?.into_owned())).expect("a name");
        let here = format!("#need-{id} [data-does=\"does\"]");
        if !self.all(&here).is_empty() {
            if self.rect(self.one(&here))[2] == 0.0 {
                self.press("#half-overview");
                self.run(300.0);
            }
            return here;
        }
        format!("{} [data-does=\"does\"]", self.opens(row))
    }

    pub fn acts(&mut self, row: &str) {
        let it = self.act_of(row);
        self.press(&it);
    }

    pub fn act_says(&mut self, row: &str) -> String {
        let it = self.act_of(row);
        self.says(&it)
    }

    /// What its line there says, and what stands at the right while it is open.
    pub fn told(&self, row: &str) -> String {
        let id = self.all(row).first().and_then(|it| Some(self.window.ui.attr(*it, "id")?.text()?.into_owned()));
        let open = id.map(|it| format!("#open-{it}")).filter(|it| !self.all(it).is_empty());
        self.says(row) + &open.map_or(String::new(), |it| format!(" {}", self.says(&it)))
    }

    /// Whether the line of it there says nothing but its name: it works, for every project and on this computer.
    pub fn works(&self, row: &str) -> bool {
        self.all(&format!("{row}.shop-line:not(.off)")).len() == 1
            && self.all(&format!("{row} .shop-end:not(.good)")).is_empty()
    }

    /// Away from the page in front, as with Ctrl and W.
    pub fn leaves(&mut self) {
        self.key(Key::Char('w'), Modifiers { primary: true, ..Modifiers::default() });
        self.run(300.0);
    }

    /// The gear, and there its first page: for who has begun nothing yet the settings open at what is not set up.
    pub fn general(&mut self) {
        self.press("#settings");
        if self.all("#list-appearance").is_empty() && !self.all("#list-general").is_empty() {
            return self.press("#list-general");
        }
        self.press("#list-appearance");
    }

    /// The gear, and one page there with all that it has.
    pub fn sheet(&mut self, name: &str) {
        self.general();
        // In a narrow window the row of them goes on sideways.
        let list = if name == "connected" { "#to-connections".into() } else { format!("#list-{name}") };
        let list = self.one(&list);
        self.window.ui.scroll_into_view(list, stencil_ui::ScrollBlock::Nearest);
        self.run(100.0);
        self.press_with(list, PointerButton::Primary);
        self.run(300.0);
        if let Some(more) = self.all("#settings-more").first().copied() {
            // A page can be longer than a small window, as that of the computers is on a Mac. A press under it would close it.
            self.window.ui.scroll_into_view(more, stencil_ui::ScrollBlock::Nearest);
            self.run(100.0);
            self.press("#settings-more");
            self.run(500.0);
        }
    }

    /// What is there under this node, by its place in the interface.
    pub fn part(&self, node: NodeId, what: &str) -> NodeId {
        *self.window.ui.query_all_in(node, what).unwrap().first().unwrap_or_else(|| panic!("no {what}"))
    }

    /// The one line where the words of a column begin, and the one where what stands at its right ends. A sign may hang
    /// left of the words. `but`: what stands in the middle, is a drawing, or is a column of its own.
    pub fn one_edge(&mut self, column: NodeId, but: &str, about: &str) {
        use stencil_ui::TextPos;
        use stencil_ui::css::Property;
        let (mut words, mut ends, mut all) = (vec![], vec![], vec![column]);
        while let Some(node) = all.pop() {
            let ui = &mut self.window.ui;
            if node != column && !ui.node(node).is_text() && (ui.matches(node, but) || !ui.visible(node)) {
                continue;
            }
            if ui.node(node).is_text() {
                // What has a ground of its own begins and ends with that.
                let ground = ui.inclusive_ancestors(node).find(|it| {
                    !ui.node(*it).is_text()
                        && ui.matches(*it, ".act:not(.bare), .act.asks, .plug-line > .act, .plug-kind > .act, .several")
                });
                let says = ui.text_content(node);
                if says.trim().is_empty() {
                    continue;
                }
                if let Some(ground) = ground {
                    let it = ui.rect(ground).raw();
                    words.push((it.x, it.y, it.y + it.h, says));
                    continue;
                }
                let [from, to] = [0, says.len()].map(|at| TextPos::new(ui, node, at));
                words.extend(ui.text_rects(from, to).iter().map(|it| (it.x, it.y, it.y + it.h, says.clone())));
                continue;
            }
            let it = ui.rect(node).raw();
            // The way out in the corner of a ribbon stands over its words, and begins no line.
            if ui.matches(node, ".icon > .ico, .shop-side .shop-sign") && !ui.matches(node, ".on-ribbon *") {
                words.push((it.x, it.y, it.y + it.h, "a sign to press".into()));
            }
            if ui.matches(node, "input, textarea") {
                let style = &ui.node(node).style().computed;
                let air = style.length(Property::PaddingLeft).map_or(0.0, |it| it.resolve(&style.length_context(0.0)));
                words.push((it.x + air, it.y, it.y + it.h, "a field".into()));
            }
            // A whole line is none of what stands at its end.
            let line = ui.matches(node, ".settings-line");
            if !line && ui.matches(
                node,
                ".act, .icon > .ico, .plug-end .ico, .centre-switch, .several, .settings-is, .settings-caps, .usage-until, .usage-does",
            ) {
                // One without a ground is seen where its words end.
                let bare = ui.matches(node, ".act.bare") && !ui.matches(node, ".plug-line > .act, .plug-kind > .act");
                let style = &ui.node(node).style().computed;
                let air = style.length(Property::PaddingRight).map_or(0.0, |it| it.resolve(&style.length_context(0.0)));
                let end = it.x + it.w - if bare { air } else { 0.0 };
                ends.push((end, it.y, it.y + it.h, ui.text_content(node)));
            }
            all.extend(ui.children(node).iter().copied());
        }
        type Edge = (f32, f32, f32, String);
        let beside = |a: &Edge, b: &Edge| a.1.max(b.1) + 2.0 < a.2.min(b.2);
        let firsts: Vec<_> = words.iter().filter(|a| !words.iter().any(|b| b.0 < a.0 - 1.0 && beside(a, b))).collect();
        assert!(!firsts.is_empty(), "{about}: nothing to see");
        let apart = |all: &[&Edge], air: f32| all.iter().any(|it| (it.0 - all[0].0).abs() > air);
        let says = |all: &[&Edge]| {
            let mut all: Vec<_> = all.iter().map(|it| format!("{:.1} at {:.0}: {}", it.0, it.1, it.3)).collect();
            all.sort();
            all.join("\n")
        };
        assert!(!apart(&firsts, 1.0), "{about}: more than one left edge\n{}", says(&firsts));
        // Only what stands at the right, and not what follows words in the middle of the line.
        let r = self.window.ui.rect(column).raw();
        let lasts = ends.iter().filter(|a| a.0 > r.x + r.w - 48.0);
        let lasts: Vec<_> = lasts.filter(|a| !ends.iter().any(|b| b.0 > a.0 + 1.0 && beside(a, b))).collect();
        // A sign has air of its own in its box: the cross of 16 has 4, the tick of 14 has 2.
        assert!(!apart(&lasts, 2.5), "{about}: more than one right edge\n{}", says(&lasts));
    }

    /// The words of each of them, from top to bottom.
    pub fn each(&self, what: &str) -> Vec<String> {
        self.all(what).into_iter().map(|it| self.window.ui.text_content(it)).collect()
    }

    /// The line of a menu that says this.
    pub fn choose(&mut self, says: &str) {
        // One that was chosen from is drawn a moment longer.
        let all = self.all(".pop:not(.closing) .mi");
        let line = all.iter().copied().find(|it| {
            // The keys that do the same stand behind it.
            let line = self.window.ui.text_content(*it);
            line.trim()
                .strip_prefix(says)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(&crate::keys::here("Ctrl")) || rest == "F2")
        });
        let line = line.unwrap_or_else(|| panic!("no {says} in {}", self.says(".mi")));
        self.press_with(line, PointerButton::Primary);
    }

    /// In the menu of the Inbox: this line, or one of those behind it.
    pub fn sifts(&mut self, path: &[&str]) {
        self.press("#filter-by");
        // It comes with its numbers, and those are the engine's.
        self.until("the menu", |s| !s.all(".pop:not(.closing) .mi").is_empty());
        self.run(300.0);
        for says in path {
            self.picks(says);
        }
    }

    /// Only what comes from there, by its name at the left of the Inbox.
    pub fn comes_from(&mut self, name: &str) {
        let find = |s: &Self| {
            let whole = |it| s.window.ui.attr(it, "aria-label").and_then(|it| it.text().map(|it| it.into_owned()));
            let is = |it: &NodeId| {
                s.window.ui.text_content(*it) == name || whole(*it).is_some_and(|it| it.starts_with(name))
            };
            s.all("[id^=\"from-\"]").into_iter().find(is)
        };
        // The engine says which there are.
        self.until(name, |s| find(s).is_some());
        let one = find(self).unwrap();
        self.press_with(one, PointerButton::Primary);
        self.run(300.0);
    }

    /// Every place it comes from, as it stands at the left of the Inbox.
    pub fn origins(&self) -> Vec<String> {
        self.each("[id^=\"from-\"]")
    }

    /// The line of the menu that begins so.
    pub fn picks(&mut self, says: &str) {
        let all = self.all(".pop:not(.closing) .mi");
        // Of a long menu only what is in sight can be pressed.
        let one =
            all.into_iter().rfind(|it| self.window.ui.text_content(*it).starts_with(says) && self.rect(*it)[3] > 0.0);
        let one = one.unwrap_or_else(|| panic!("no {says}: {:?}", self.each(".pop:not(.closing) .mi")));
        self.press_with(one, PointerButton::Primary);
        self.run(400.0);
    }

    /// To the page of changes of the newest turn that changed something: the lines at its end, and in them this file, or the one
    /// on top where none is called so. A turn that changed no code has all its files in one line.
    pub fn to_changes(&mut self, file: &str) {
        let line = *self.all(".proof-lines, .changed").last().expect("no turn changed something");
        if self.window.ui.has_class(line, "changed") {
            return self.press_with(line, PointerButton::Primary);
        }
        let proof = self.window.ui.closest(line, ".proof").unwrap();
        let files = |s: &Self| s.window.ui.query_all_in(proof, ".proof-file").unwrap();
        if files(self).is_empty() {
            self.press_with(line, PointerButton::Primary);
            self.run(400.0);
        }
        let all = files(self);
        let named = all.iter().find(|it| !file.is_empty() && self.window.ui.text_content(**it).starts_with(file));
        self.press_with(*named.unwrap_or(&all[0]), PointerButton::Primary);
    }

    pub fn key(&mut self, key: Key, mods: Modifiers) {
        self.holds(key, mods, false);
        self.lets_go(key, mods);
    }

    /// Whether something here took it. What nothing took goes to the menu of the system.
    pub fn takes_key(&mut self, key: Key, mods: Modifiers) -> bool {
        let took = self.takes(InputEvent::KeyDown { key, mods, repeat: false, physical: Physical::default() });
        self.lets_go(key, mods);
        took
    }

    /// Down and not up again. A key that is held says so again and again.
    pub fn holds(&mut self, key: Key, mods: Modifiers, repeat: bool) {
        self.does(InputEvent::KeyDown { key, mods, repeat, physical: Physical::default() });
        self.run(32.0);
    }

    pub fn lets_go(&mut self, key: Key, mods: Modifiers) {
        self.does(InputEvent::KeyUp { key, mods, physical: Physical::default() });
        self.run(32.0);
    }

    /// As the system does it: the key first, and the letter goes when nothing took that.
    pub fn backspace(&mut self) {
        let (key, mods) = (Key::Backspace, Modifiers::default());
        if !self.takes(InputEvent::KeyDown { key, mods, repeat: false, physical: Physical::default() }) {
            self.does(InputEvent::Command(EditCommand::DeleteBackward));
        }
        self.lets_go(key, mods);
    }

    pub fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.does(InputEvent::Text(letter.to_string()));
        }
        self.run(32.0);
    }

    /// As the system does it: the key first, and the command goes when nothing took that.
    pub fn commands(&mut self, letter: char, command: EditCommand) {
        let (key, mods) = (Key::Char(letter), Modifiers { primary: true, ..Modifiers::default() });
        if !self.takes(InputEvent::KeyDown { key, mods, repeat: false, physical: Physical::default() }) {
            self.does(InputEvent::Command(command));
        }
        self.lets_go(key, mods);
    }

    pub fn takes_all(&mut self) {
        self.commands('a', EditCommand::SelectAll);
    }

    /// All of where one is, as another program gets it.
    pub fn copies_all(&mut self) -> String {
        self.takes_all();
        self.commands('c', EditCommand::Copy);
        self.clipboard().expect("something was copied")
    }

    pub fn clipboard(&mut self) -> Option<String> {
        let mut asked = vec![];
        self.window.ui.drain_host_requests(&mut asked);
        asked.into_iter().find_map(|it| if let HostRequest::Clipboard { text, .. } = it { Some(text) } else { None })
    }

    /// In place of what stands in the field that has the keyboard.
    pub fn instead(&mut self, words: &str) {
        self.does(InputEvent::Command(EditCommand::SelectAll));
        self.types(words);
    }

    /// Changes a routine in its open row: when, and what it does.
    pub fn rewrites(&mut self, row: &str, when: &str, what: &str) {
        self.press("#routine-when");
        self.instead(when);
        self.press("#routine-what");
        self.instead(what);
        self.press(&format!("{row} [data-does=save]"));
        self.run(100.0);
        assert!(self.all(&format!("{row} [data-does=save]")).is_empty(), "it is taken");
    }

    pub fn typed(&self, field: &str) -> &str {
        self.window.ui.input_value(self.one(field))
    }

    pub fn wheel(&mut self, what: &str, dy: f32) {
        let node = self.one(what);
        let (x, y) = self.middle(node);
        self.does(InputEvent::Wheel {
            x,
            y,
            dx: 0.0,
            dy,
            precise: true,
            phase: ScrollPhase::default(),
            momentum: ScrollPhase::default(),
            mods: Modifiers::default(),
        });
        self.run(48.0);
    }

    /// One goes through a long list, and no more rows are made than one sees, and a few.
    pub fn makes_few_rows(&mut self, page: &str, list: &str) {
        for _ in 0..4 {
            self.wheel(page, 2_900.0);
            self.frame();
            let list = self.one(list);
            let (seen, made) = (self.window.ui.visible_items(list), self.window.ui.mounted_items(list));
            assert!(seen.len() > 5 && made.start <= seen.start && seen.end <= made.end, "{seen:?} in {made:?}");
            assert!(made.len() <= seen.len() + 10, "{} rows for {} in sight", made.len(), seen.len());
        }
        let list = self.one(list);
        assert!(self.window.ui.visible_items(list).start > 200, "it went through it");
    }

    /// These same rows must fit beside the talk and in the narrow sheet.
    pub fn known_pictures(&mut self, name: &str) {
        self.shots(name, &[(1440.0, 900.0), (900.0, 660.0)], 500.0);
        self.window.ui.set_viewport(1440.0, 900.0, 1.0);
        self.run(300.0);
    }

    /// What it looks like now, in a file.
    pub fn picture(&mut self, file: &std::path::Path) {
        // Some draw into the folder of the run before anything made it.
        file.parent().map_or(Ok(()), std::fs::create_dir_all).unwrap();
        let image = self.image();
        stencil_image::write_png(file, image.width, image.height, &image.pixels).unwrap();
    }

    /// The same into the folder that `NOVA_PICTURES` names, as this name. Without one there is no picture and nothing happens.
    pub fn shot(&mut self, name: &str) {
        let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&folder).unwrap();
        self.picture(&folder.join(format!("{name}.png")));
    }

    /// One at each of these sizes, after so many milliseconds.
    pub fn shots(&mut self, name: &str, sizes: &[(f32, f32)], ms: f64) {
        for (wide, high) in sizes.iter().filter(|_| std::env::var_os("NOVA_PICTURES").is_some()) {
            self.window.ui.set_viewport(*wide, *high, 2.0);
            self.run(ms);
            self.shot(&format!("{name}-{wide}"));
        }
    }

    /// In each of the four looks, narrow and wide.
    pub fn in_all_looks(&mut self, name: &str) {
        for look in nova_desk::Ground::ALL.into_iter().filter(|_| std::env::var_os("NOVA_PICTURES").is_some()) {
            self.window.nova.act(|d| d.set("frame", look.key()));
            self.shots(&format!("{name}-{}", look.key()), &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
        }
    }

    /// At rest and without the name of this computer. `NOVA_LOOK`: another look over ours, to choose between several without
    /// building each.
    pub fn still(&mut self, name: &str) {
        if std::env::var_os("NOVA_PICTURES").is_none() {
            return;
        }
        if let Ok(look) = std::env::var("NOVA_LOOK") {
            self.window.ui.add_sheet("look", &look);
        }
        // The small window has no foot.
        if let Some(foot) = self.all("#foot-says").pop() {
            self.window.ui.set_style(foot, "visibility: hidden");
        }
        self.run(300.0);
        // A diagram is drawn beside the pictures of the window.
        if !self.all(".mmd").is_empty() {
            self.image();
            std::thread::sleep(Duration::from_millis(300));
        }
        self.shot(name);
    }

    /// So narrow that nothing has room beside a talk. A plan opens out of the box then.
    pub fn no_side(&mut self) {
        let high = self.window.ui.viewport.h;
        self.window.ui.set_viewport(crate::panes::OVER - 20.0, high, 1.0);
        self.run(400.0);
    }

    pub fn still_at(&mut self, name: &str, wide: f32, high: f32) {
        if std::env::var_os("NOVA_PICTURES").is_some() {
            self.window.ui.set_viewport(wide, high, 2.0);
            self.run(300.0);
            self.still(name);
        }
    }

    pub fn image(&mut self) -> stencil_ui::gfx::Image {
        let (gpu, renderer) = self.draws.get_or_insert_with(renders);
        drawn(&mut self.window.ui, gpu, renderer)
    }

    /// The same picture again, drawn with the large programs that only a graphics card gets.
    pub fn image_of_a_card(&mut self) -> stencil_ui::gfx::Image {
        let (gpu, renderer) = self.draws.get_or_insert_with(renders);
        renderer.draws_whole(gpu, true);
        let image = drawn(&mut self.window.ui, gpu, renderer);
        renderer.draws_whole(gpu, false);
        image
    }

    /// The first sign of this line, where it lies on the screen. It stands on the ground of the line, and in no box of its own.
    pub fn bare_sign(&mut self, line: NodeId) -> [f32; 4] {
        let says = self.window.ui.text_content(line);
        let all = self.window.ui.query_all_in(line, ".ico, .site-mark, .plug-site-icon").unwrap();
        let at = self.rect(*all.first().unwrap_or_else(|| panic!("no sign: {says}")));
        let (image, scale) = (self.image(), self.window.ui.scale);
        let dot = |x: f32, y: f32| image.pixel((x * scale) as u32, (y * scale) as u32).rgb().0;
        for y in [at[1] - 2.0, at[1] + at[3] / 2.0, at[1] + at[3] + 1.0] {
            let (near, far) = (dot(at[0] - 3.0, y), dot(at[0] - 8.0, y));
            let apart: i32 = (0..3).map(|c| i32::from(near[c].abs_diff(far[c]))).sum();
            assert!(apart < 10, "{says}: something lies behind its sign, {near:?} beside {far:?}");
        }
        at
    }

    /// The next picture is made up to where the card would draw it: what that holds is there, and it is quick.
    #[cfg(not(windows))]
    pub fn scene(&mut self) {
        let (gpu, renderer) = self.draws.get_or_insert_with(renders);
        self.window.ui.scene(gpu, renderer);
    }

    /// The folder of this name, in the sheet for the project.
    pub fn works_in(&mut self, name: &str) {
        let button = self.all("[id^=project-], #new-project")[0];
        self.press_with(button, PointerButton::Primary);
        self.takes_folder(name);
    }

    /// The one of this name in the sheet that is open.
    pub fn takes_folder(&mut self, name: &str) {
        let all = self.all(".sheet:not(.bye) .folder-one");
        let line = all.into_iter().find(|it| self.window.ui.text_content(*it).starts_with(name));
        let line = line.unwrap_or_else(|| panic!("no {name} in {}", self.says(".sheet")));
        self.press_with(line, PointerButton::Primary);
    }

    /// Without it nobody is asked anything here: agents work as they do in a new Nova.
    pub fn asks_first(&mut self) {
        self.window.nova.act(|d| d.let_agents(0, nova_model::Rights::Asks));
    }

    /// Types it where the keyboard is and sends it.
    /// To an agent, also where the words look like some for the web.
    pub fn say(&mut self, words: &str) {
        self.types(words);
        self.for_an_agent();
        self.key(Key::Enter, Modifiers::default());
    }

    pub fn for_an_agent(&mut self) {
        if self.says(".pane.on .ways .goes.at .goes-first").starts_with("Search ") {
            self.key(Key::Tab, Modifiers::default());
        }
    }
}

fn open(data: &TempDir, small: bool, no: u32) -> Window {
    let start = Start { data: data.path().into(), program: None, pretend: true, small, no };
    let mut window = Window::new(start).unwrap();
    let (wide, high) = if small { (440.0, 150.0) } else { (1440.0, 900.0) };
    window.ui.set_viewport(wide, high, 1.0);
    window
}

#[test]
fn it_opens_with_a_box_that_has_the_keyboard() {
    let mut s = Screen::new();
    s.types("hello");
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(here).text, "hello");
    let field = s.window.ui.get_element_by_id(&box_id(here)).unwrap();
    assert_eq!(s.window.ui.focused(), Some(field));
}

/// Whoever presses Nova waits for this picture. What is new here belongs after it, unless one could not type without it.
#[test]
fn this_may_happen_before_the_first_picture_and_no_more() {
    let data = tempfile::tempdir().unwrap();
    let mut window = open(&data, false, 1);
    let mut pictures = FrameState::default();
    let begun = pictures.begin(&mut window, FRAME, FRAME);
    pictures.finish(&mut window, begun);
    let here = window.nova.here().unwrap();
    assert_eq!(window.ui.focused(), window.ui.get_element_by_id(&box_id(here)), "one types into the box in it");
    let asked: Vec<_> = window.nova.asked.iter().map(|up| format!("{up:?}")).collect();
    assert_eq!(asked, [""; 0], "asked of the engine");
}

/// Who can answer was known when the window closed. It stands in the first picture of the next one, whole, and does not fade
/// in as what is new does.
#[test]
fn the_first_picture_has_the_agents_of_the_last_time() {
    let mut s = Screen::new();
    s.until("who answers", |s| s.text().contains("Pretend is ready"));
    let Screen { window, data, .. } = s;
    drop(window);
    let mut s = Screen { window: open(&data, false, 1), now: 0.0, data, pictures: FrameState::default(), draws: None };
    s.frame();
    assert_eq!(s.says(".now-ready"), "Pretend is ready");
    assert!(s.says(".box").contains("fine"), "and its model: {}", s.says(".box"));
    let title = |s: &mut Screen| {
        let scale = s.window.ui.scale;
        let [x, y, w, h] = s.rect(s.one(".now-ready")).map(|it| (it * scale) as usize);
        let all = s.image();
        let line = |y: usize| all.pixels[y * all.width as usize..][x..x + w].to_vec();
        (y..y + h).flat_map(line).collect::<Vec<_>>()
    };
    let first = title(&mut s);
    s.run(1500.0);
    assert!(title(&mut s) == first, "it still comes in the first picture");
}

/// Who could answer the last time stands there at once. One that is gone since goes from the line, and nothing else moves.
#[test]
fn an_agent_that_is_gone_goes_from_the_first_picture_without_a_jump() {
    let tells = |data: &std::path::Path, names: &[(&str, &str)]| {
        let one = |(name, label): &(&str, &str)| serde_json::json!({"name": name, "label": label, "version": "2.1.300", "signed_in": true});
        let all = serde_json::Value::Array(names.iter().map(one).collect());
        std::fs::write(data.join("agents.json"), all.to_string()).unwrap();
    };
    // And the one that pretends.
    let two = [("claude", "Claude Code"), ("antigravity", "Antigravity")];
    for wide in [1440.0, 480.0] {
        let mut s = Screen::with(|data| tells(data, &two));
        s.until("who answers", |s| s.says(".now-ready") == "Pretend, Claude Code and Antigravity are ready");
        let Screen { window, data, .. } = s;
        drop(window);
        let mut s =
            Screen { window: open(&data, false, 1), now: 0.0, data, pictures: FrameState::default(), draws: None };
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.frame();
        assert_eq!(s.says(".now-ready"), "Pretend, Claude Code and Antigravity are ready");
        s.shot(&format!("names-{wide}"));
        let stands = |s: &mut Screen| [".now-ready", ".box"].map(|it| s.rect(s.one(it)));
        let first = stands(&mut s);
        // The look with which it began can still be at work, and who asks meanwhile hears what that one heard before.
        s.until("the first look is over", |s| !s.window.nova.desk.asks_agents(0));
        tells(s.folder(), &[]);
        s.window.nova.act(|d| d.look_again());
        s.until("the others are gone", |s| s.says(".now-ready") == "Pretend is ready");
        assert_eq!(stands(&mut s), first, "in a window of {wide}");
        s.run(1500.0);
        assert_eq!(stands(&mut s), first, "and later, in a window of {wide}");
    }
}

/// The window opens and what one left stands there with its words. Its engine is asked while the window is still being made: whoever
/// asks with the first picture has the answer in the second.
#[test]
fn the_first_picture_has_the_words_of_the_session_and_nothing_moves_after_it() {
    let mut s = Screen::new();
    let lines: Vec<_> = (0..90).map(|n| format!("say Line {n}.")).collect();
    s.does(InputEvent::Text(lines.join("\n")));
    s.key(Key::Enter, Modifiers::default());
    s.until("the last line", |s| s.says(".answer").contains("Line 89."));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    s.run(500.0);
    let thing = s.window.nova.desk.front().thing().unwrap();
    let data = s.data.clone();
    drop(s);
    let mut window = open(&data, false, 1);
    let opens = window
        .nova
        .asked
        .iter()
        .filter(|up| matches!(up, nova_model::Up::Open { thing: it, .. } if *it == thing))
        .count();
    assert_eq!(opens, 1, "asked while nothing is drawn yet: {:?}", window.nova.asked);
    let until = Instant::now() + Duration::from_secs(20);
    while window.nova.desk.rows(thing) == 0 {
        assert!(Instant::now() < until, "the engine never answered");
        std::thread::sleep(Duration::from_millis(5));
        window.nova.listen();
    }
    let mut s = Screen { window, now: 0.0, data, pictures: FrameState::default(), draws: None };
    let stands = |s: &mut Screen| {
        let all = s.all(".talk-row");
        all.into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it))).collect::<Vec<_>>()
    };
    s.frame();
    let first = stands(&mut s);
    assert!(first.iter().any(|(words, _)| words.contains("Line 89.")), "in the first picture: {}", s.text());
    s.run(1500.0);
    assert_eq!(stands(&mut s), first, "nothing fills in and nothing moves");
    let opens = s.window.nova.asked.iter().filter(|up| matches!(up, nova_model::Up::Open { .. })).count();
    assert_eq!(opens, 1, "and it was asked once");
}

/// It waits for what these threads make, and beside a busy build those for what has time get no turn.
#[cfg(target_os = "macos")]
#[test]
fn nothing_that_the_first_picture_waits_for_stands_behind_other_programs() {
    use libc::qos_class_t::{QOS_CLASS_USER_INTERACTIVE, QOS_CLASS_UTILITY};
    let data = tempfile::tempdir().unwrap();
    // SAFETY: each test is a program of its own. It keeps its shaders at home.
    unsafe { std::env::set_var("HOME", data.path()) };
    let stand = |class: libc::qos_class_t| {
        let pool = stencil_thread::pool(stencil_thread::Qos::Utility);
        let is = pool.broadcast(|_| {
            let (mut is, mut less) = (class, 0);
            // SAFETY: both are written for the thread that asks.
            unsafe { libc::pthread_get_qos_class_np(libc::pthread_self(), &raw mut is, &raw mut less) };
            is as u32
        });
        is.into_iter().all(|it| it == class as u32)
    };
    assert!(stand(QOS_CLASS_UTILITY));
    let _ = crate::start::gpu();
    let (mut window, mut pictures) = (open(&data, false, 1), FrameState::default());
    let mut picture = |now| {
        pictures.invalidate();
        let begun = pictures.begin(&mut window, now, now);
        pictures.finish(&mut window, begun);
    };
    picture(FRAME);
    assert!(stand(QOS_CLASS_USER_INTERACTIVE), "until the first picture");
    picture(2.0 * FRAME);
    assert!(stand(QOS_CLASS_UTILITY), "what has time hurries for ever");
}

fn card() -> GpuInfo {
    GpuInfo {
        name: "a card".into(),
        backend: "Direct3D 11",
        driver: String::new(),
        software: false,
        cpu: false,
        cpu_missing: false,
    }
}

#[test]
fn a_graphics_card_that_is_gone_opens_another_window_and_only_when_it_goes_on_somebody_is_asked() {
    use crate::lost::{Turn, opened_before, turn};
    let card = card();
    let mut s = Screen::new();
    let mut other = s.second();
    crate::over::larges::there_are(&[&s.window.nova, &other.window.nova]);
    let mut goes = |ago, before| {
        opened_before(Duration::from_secs(ago), before);
        [&mut s, &mut other].map(|it| it.window.gpu().unwrap().lost(&card, None));
        [&s, &other].map(|it| turn(&it.window.nova, Instant::now()))
    };
    // Long after the last time it is the first one again, whatever that Nova opened for.
    for before in [0, 2] {
        assert_eq!(goes(60, before), [Some(Turn::Opens(1)), None], "one of them opens Nova again");
    }
    // A session that changes takes the card twice, and nobody can answer anything there. On a Mac there is none.
    for before in 0..=2 {
        let soon = cfg!(windows) && before < 2;
        assert_eq!(goes(2, before), [None, Some(Turn::Asks(soon))], "after {before}, or it opens itself for ever");
    }
}

/// The one in front closes while Nova waits. The other one stood there dead for good.
#[cfg(windows)]
#[test]
fn a_window_that_is_closed_while_nova_waits_for_the_card_leaves_no_other_one_dead() {
    use crate::lost::{Turn, opened_before, turn};
    let mut s = Screen::new();
    let mut other = s.second();
    crate::over::larges::there_are(&[&s.window.nova, &other.window.nova]);
    opened_before(Duration::from_secs(2), 0);
    let card = card();
    for it in [&mut s, &mut other] {
        it.window.gpu().unwrap().lost(&card, None);
        turn(&it.window.nova, Instant::now());
    }
    crate::over::stays(2);
    drop(other);
    let wait = crate::lost::waits().unwrap();
    assert_eq!(turn(&s.window.nova, Instant::now() + wait), Some(Turn::Opens(1)));
}

#[test]
fn who_types_faster_than_pictures_come_loses_no_letter() {
    let mut s = Screen::new();
    let key = |key, primary| InputEvent::KeyDown {
        key,
        mods: Modifiers { primary, ..Modifiers::default() },
        repeat: false,
        physical: Physical::default(),
    };
    "say One".chars().for_each(|c| s.does(InputEvent::Text(c.into())));
    s.does(key(Key::Enter, false));
    s.does(InputEvent::Text("more".into()));
    let first = s.window.nova.here().unwrap();
    s.does(key(Key::Char('t'), true));
    s.does(InputEvent::Text("next".into()));
    s.frame();
    let next = s.window.nova.here().unwrap();
    let says = |s: &Screen, thing| s.window.nova.desk.paper(thing).text.to_string();
    assert_ne!(first, next);
    assert_eq!([says(&s, first), says(&s, next)], ["more", "next"]);
    let field = s.window.ui.get_element_by_id(&box_id(next)).unwrap();
    assert_eq!(s.window.ui.input_value(field), "next");
    assert_eq!(s.says(".bubble p"), "", "the new one is empty");
}

#[test]
fn a_second_message_right_behind_the_first_leaves_the_box_too() {
    let mut s = Screen::new();
    let enter = InputEvent::KeyDown {
        key: Key::Enter,
        mods: Modifiers::default(),
        repeat: false,
        physical: Physical::default(),
    };
    for words in ["say One\nwait", "say Two"] {
        s.does(InputEvent::Text(words.into()));
        s.does(enter.clone());
    }
    // It waited for the end of the first, because the window had not heard yet that this one runs.
    s.until("the second is read", |s| s.says(".talk").contains("And: say Two"));
    let here = s.window.nova.here().unwrap();
    let field = s.window.ui.get_element_by_id(&box_id(here)).unwrap();
    assert_eq!((s.window.ui.input_value(field), s.window.nova.desk.paper(here).text), ("", ""));
}

#[test]
fn every_picture_has_its_size() {
    let mut s = Screen::new();
    // Until then the lower row of the box is hidden, with its icons.
    s.until("the agents were looked for", |s| s.all(".agents-come").is_empty());
    let all = s.all("svg");
    assert!(all.len() > 5);
    for icon in all {
        let r = s.window.ui.rect(icon).raw();
        assert!(r.w >= 9.0 && r.h >= 9.0, "{r:?}");
    }
}

#[test]
fn what_is_said_is_answered_in_the_talk() {
    let mut s = Screen::new();
    s.say("hello");
    s.until("an answer", |s| !s.says(".answer").is_empty());
    assert_eq!(s.says(".bubble p"), "hello");
    assert_eq!(s.all(".session").len(), 1, "it stands at the left");
}

/// A test that goes somewhere by itself and waits for words right behind it is told of the page to which it went.
#[test]
fn who_waits_for_words_reads_the_page_that_comes_of_what_was_done() {
    let mut s = Screen::new();
    let both = ["One", "Two"].map(|says| {
        s.press("#new-tab");
        s.run(100.0);
        s.say(&format!("say {says}"));
        s.until("the answer", |s| s.says(".pane.on .answer").contains(says));
        s.window.nova.here().unwrap()
    });
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(both[0])));
    s.until("an answer", |s| !s.says(".pane.on .answer").is_empty());
    assert!(s.says(".pane.on .answer").contains("One"), "{}", s.text());
}

#[test]
fn the_kit_finds_all_its_colours_in_ours() {
    let missing: Vec<_> = missing_tokens(&THEME).iter().map(|it| it.name.clone()).collect();
    assert!(missing.is_empty(), "{missing:?}");
}

/// The page of Memory went back to what it was, and its letters and the look of a panel in the hand stayed behind (#743, 42).
#[test]
fn every_size_of_letters_has_somebody_who_uses_it_and_so_has_all_that_is_in_the_hand() {
    let page = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../DESIGN.md")).unwrap();
    let front = page.split("---").nth(1).unwrap();
    let lines = front.lines().skip_while(|it| *it != "typography:").skip(1).take_while(|it| it.starts_with(' '));
    let names: Vec<_> = lines.filter_map(|it| it.trim().split_once(": ")).map(|it| it.0).collect();
    assert!(names.len() > 10, "they were read: {names:?}");
    let (sheets, code) = (files("css"), files("rs"));
    let used = |name: &str| {
        let var = format!("var(--{})", if name == "gauge" { "gauge-type" } else { name });
        sheets.iter().chain(&code).any(|it| it.1.contains(&var))
    };
    assert_eq!(names.into_iter().filter(|it| !used(it)).collect::<Vec<_>>(), [""; 0]);
    let moving = &sheets.iter().find(|it| it.0 == "moving.css").unwrap().1;
    let rules = moving.split("*/").map(|it| it.split("/*").next().unwrap()).collect::<String>();
    let of = rules.split('}').filter_map(|it| it.split('{').next());
    let classes = of.flat_map(|it| it.split('.').skip(1)).filter_map(|it| {
        it.split(|c: char| c != '-' && !c.is_alphanumeric()).next().filter(|it| it.starts_with(char::is_alphabetic))
    });
    let named = |it: &str| {
        code.iter().any(|(_, code)| code.split(|c: char| c != '-' && !c.is_alphanumeric()).any(|word| word == it))
    };
    assert_eq!(classes.filter(|it| !named(it)).collect::<Vec<_>>(), [""; 0]);
}

/// DESIGN.md names a value and `tokens.css` has the same one.
#[test]
fn tokens_are_those_of_the_brand_page() {
    let page = include_str!("../../DESIGN.md");
    let ours = include_str!("tokens.css");
    let front = page.split("---").nth(1).unwrap();
    let part = |name: &'static str| {
        let lines = front.lines().skip_while(move |l| *l != format!("{name}:")).skip(1);
        lines.take_while(|l| l.starts_with(' ')).filter_map(|l| l.trim().split_once(": "))
    };
    let mut seen = 0;
    for (name, value) in part("colors") {
        let want = format!("--{name}: {};", value.trim_matches('"'));
        assert!(ours.contains(&want), "{want}");
        seen += 1;
    }
    for (name, value) in part("rounded") {
        assert!(ours.contains(&format!("--r-{name}: {};", value.trim_matches('"'))), "{name}");
        seen += 1;
    }
    for (name, value) in part("typography") {
        let get =
            |what: &str| value.split(what).nth(1).unwrap().split([',', '}']).next().unwrap().trim().trim_matches('"');
        let [family, size, weight, line] = ["fontFamily: ", "fontSize: ", "fontWeight: ", "lineHeight: "].map(get);
        let name = if name == "gauge" { "gauge-type" } else { name };
        let want = format!("--{name}: {weight} {size}/{line} '{family}';");
        assert!(ours.contains(&want), "{want}");
        seen += 1;
    }
    assert!(seen > 40, "the page was read: {seen}");
    // Of two things with one name the later one wins.
    for (name, _) in ours.split("--").filter_map(|it| it.split_once(": #")) {
        assert_eq!(ours.matches(&format!("--{name}: ")).count(), 1, "--{name}");
    }
}

/// Every file of the window that ends so, with its name.
fn files(ends: &str) -> Vec<(String, String)> {
    let mut all = vec![];
    let mut rooms = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
    while let Some(room) = rooms.pop() {
        for it in std::fs::read_dir(room).unwrap().map(|it| it.unwrap().path()) {
            let name = it.file_name().unwrap().to_string_lossy().into_owned();
            if it.is_dir() {
                rooms.push(it);
            } else if name.ends_with(&format!(".{ends}")) {
                all.push((name, std::fs::read_to_string(it).unwrap()));
            }
        }
    }
    all
}

/// The letters of a sheet that name no token. A part of the letters around it is no size of its own.
fn own_letters(sheet: &str) -> Vec<&str> {
    let said = sheet.split(['{', '}', ';']).map(str::trim).filter_map(|it| it.split_once(':'));
    let own = said.filter(|(what, is)| match *what {
        "font" => !["var(--", "inherit"].iter().any(|it| is.trim().starts_with(it)),
        "font-size" => !is.contains("em"),
        what => what.starts_with("--") && is.contains("'Geist"),
    });
    own.map(|(_, is)| is.trim()).collect()
}

#[test]
fn no_sheet_writes_a_size_of_its_own() {
    assert_eq!(
        own_letters(
            ".a { font: 400 13px/18px 'Geist'; color: red } .b { font-size: 12px; } .c { --talk: 1px 'Geist' }"
        )
        .len(),
        3
    );
    assert_eq!(own_letters(".a { font: var(--talk); font-size: 0.9em } button { font: inherit }").len(), 0);
    let all: Vec<_> = files("css").into_iter().filter(|it| it.0 != "tokens.css").collect();
    assert!(all.len() > 15, "they were found: {}", all.len());
    let own: Vec<_> =
        all.iter().flat_map(|(name, sheet)| own_letters(sheet).into_iter().map(move |it| (name, it))).collect();
    assert!(own.is_empty(), "{own:?}");
}

/// The weights of a sheet that are none of those in `tokens.css`.
fn own_weights(sheet: &str) -> Vec<&str> {
    let said = sheet.split(['{', '}', ';']).map(str::trim).filter_map(|it| it.split_once(':'));
    let own = said.filter(|(what, _)| *what == "font-weight").map(|(_, is)| is.trim());
    own.filter(|is| !["inherit", "var(--calm-weight)", "var(--inked)", "var(--found)"].contains(is)).collect()
}

/// Thick letters everywhere are found nowhere ("look very thick"): all is calm, and one weight says what comes first.
#[test]
fn there_are_two_weights_and_no_sheet_writes_one_of_its_own() {
    assert_eq!(
        own_weights(".a { font-weight: 500; } .b { font-weight: var(--found) } .c { font-weight: 600 }").len(),
        2
    );
    let all: Vec<_> = files("css").into_iter().filter(|it| it.0 != "tokens.css").collect();
    let own: Vec<_> =
        all.iter().flat_map(|(name, sheet)| own_weights(sheet).into_iter().map(move |it| (name, it))).collect();
    assert!(own.is_empty(), "{own:?}");
    let tokens = include_str!("tokens.css");
    for is in ["--calm-weight: 400;", "--inked: 430;", "--found: 500;"] {
        assert!(tokens.contains(is), "{is}");
    }
    let types: Vec<_> = tokens.split(';').filter(|it| it.contains("px/")).collect();
    let strong = |it: &&&str| !it.contains(": 400 ");
    let name = |it: &&str| it.rsplit_once("--").unwrap().1.to_owned();
    // A line that was not read and how it stands, a question, and a count on its badge.
    let found: Vec<_> = types.iter().filter(strong).map(name).collect();
    assert_eq!(
        found,
        [
            "row-name: 500 14.5px/18px 'Geist'",
            "row-state: 500 13.5px/17px 'Geist'",
            "asked: 500 14.5px/22px 'Geist'",
            "count: 500 11.5px/14px 'Geist'",
            "asked-wide: 500 15px/24px 'Geist'"
        ]
    );
}

/// Rules that change the room behind the words of a line that fades, and not where it fades. Its last letters would be half
/// gone when all of them are there, too.
fn fades_over_words(sheet: &str) -> Vec<&str> {
    let rules = sheet.split('}').filter_map(|it| it.rsplit_once('{'));
    let rules = rules.map(|(what, says)| (what.rsplit(['{', '/']).next().unwrap_or("").trim(), says));
    let own = rules.filter(|(what, says)| {
        what.contains(".fades")
            && says.split(';').any(|it| it.trim().starts_with("padding"))
            && !says.contains("mask-image")
    });
    own.map(|(what, _)| what).collect()
}

#[test]
fn a_line_that_fades_has_room_for_that_behind_its_words() {
    let own = ".a > .fades { padding-right: 0; } @container x (width < 9px) { .b.fades { color: red; padding: 0 } }";
    assert_eq!(fades_over_words(own), [".a > .fades", ".b.fades"]);
    let ours = ".fades { padding-right: 9px; mask-image: none } .a > .fades { margin-right: 0 } .b { padding: 0 }";
    assert!(fades_over_words(ours).is_empty());
    let all = files("css");
    assert!(all.iter().filter(|(_, sheet)| sheet.contains(".fades")).count() > 5, "they were found");
    let own: Vec<_> =
        all.iter().flat_map(|(name, sheet)| fades_over_words(sheet).into_iter().map(move |it| (name, it))).collect();
    assert!(own.is_empty(), "{own:?}");
}

/// What a sheet says moves, with a time or a curve that is not one of `tokens.css`.
fn own_motion(sheet: &str) -> Vec<&str> {
    let said = sheet
        .split(['{', '}', ';'])
        .map(str::trim)
        .filter(|it| it.starts_with("transition") || it.starts_with("animation"));
    let own = said.filter(|it| {
        // The names of the tokens go, and what waits for nothing. A number that is left, or a curve, is one of its own.
        let words = it.split([' ', ',', ':']).filter(|word| !word.starts_with("var(--") && *word != "0s");
        words.into_iter().any(|word| {
            word.contains("cubic-bezier")
                || word.starts_with("ease")
                || word == "linear"
                || word.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        })
    });
    own.collect()
}

/// Two times and one curve for all that moves: `--comes`, `--goes` and `--lands`.
#[test]
fn no_sheet_writes_a_time_of_its_own() {
    let own = ".a { transition: opacity 120ms; } .b { animation: x var(--comes) ease-out } .c { transition: left var(--comes) cubic-bezier(0, 0, 1, 1) } .d { transition-duration: .2s }";
    assert_eq!(own_motion(own).len(), 4);
    let ours = ".a { transition: left var(--comes) var(--lands), visibility 0s var(--goes); animation: appears var(--comes) var(--lands) } .b { animation: none; animation-play-state: paused; animation: lit var(--shines) }";
    assert_eq!(own_motion(ours).len(), 0);
    let all: Vec<_> = files("css").into_iter().filter(|(name, _)| name != "tokens.css").collect();
    let moves: usize =
        all.iter().map(|(_, sheet)| sheet.matches("transition:").count() + sheet.matches("animation:").count()).sum();
    assert!(moves > 40, "they were found: {moves}");
    let own: Vec<_> =
        all.iter().flat_map(|(name, sheet)| own_motion(sheet).into_iter().map(move |it| (name, it))).collect();
    assert!(own.is_empty(), "{own:?}");
}

/// What stands behind the last blank of each selector that shows something under the pointer.
fn comes_under_the_pointer(sheet: &str) -> Vec<String> {
    let rules = sheet.split('}').filter_map(|it| it.rsplit_once('{'));
    let shows = rules.filter(|(_, does)| does.split(';').any(|it| it.trim() == "opacity: 1"));
    let mut all = vec![];
    for (of, _) in shows {
        // A comma inside of brackets parts no selectors.
        let mut deep = 0;
        let parts = of.split(|c: char| {
            deep += i32::from(c == '(') - i32::from(c == ')');
            c == ',' && deep == 0
        });
        // A drawn part of the thing itself comes, and the thing was there.
        for part in parts.filter(|it| it.contains(":hover") && !it.contains("::")) {
            let last = part.rsplit(":hover").next().unwrap_or_default();
            all.extend(last.rsplit_once('.').map(|(_, it)| {
                let ends = it.find(|c: char| !c.is_alphanumeric() && c != '-').unwrap_or(it.len());
                it[..ends].to_owned()
            }));
        }
    }
    all
}

/// A press on what nobody saw did something: a finger at the end of a session settled it. What comes only under the pointer
/// says beside its `opacity: 0` that it is no place to press until then.
#[test]
fn what_comes_only_under_the_pointer_is_no_place_to_press_before() {
    // They are signs in a button, or say something, and are none themselves.
    // The computer that begins its line stays when the others go: "alone".
    const SIGNS: [&str; 7] = ["arrow", "over-down", "made-beside", "mail-sign", "reach-grip", "told", "alone"];
    let (mut found, mut takes) = (0, vec![]);
    for (name, sheet) in files("css") {
        for it in comes_under_the_pointer(&sheet).into_iter().filter(|it| !SIGNS.contains(&it.as_str())) {
            found += 1;
            let hides = |rule: &str| {
                let Some((of, does)) = rule.rsplit_once('{') else { return false };
                of.contains(&format!(".{it}")) && does.contains("pointer-events: none")
            };
            if !sheet.split('}').any(hides) {
                takes.push(format!("{name}: .{it}"));
            }
        }
    }
    assert!(takes.is_empty(), "hidden, and they take a press: {takes:?}");
    assert!(found > 15, "they were found: {found}");
}

/// `item(Icon::Pencil, "Rename", ..)` in the source: the picture and the words of each line of a menu that always says the same.
fn lines_of_menus(source: &str) -> Vec<(&str, &str)> {
    let lines = source.split("(Icon::").skip(1).filter_map(|it| {
        let (icon, rest) = it.split_once(", ")?;
        let says = rest
            .strip_prefix("words::")
            .and_then(|it| it.split([',', ' ']).next())
            .or_else(|| rest.strip_prefix('"')?.split('"').next())?;
        // Two marks of one maker have one colour, or none, and that is no line of a menu.
        (icon.chars().all(char::is_alphanumeric) && !says.is_empty() && !says.starts_with("color: "))
            .then_some((icon, says))
    });
    lines.collect()
}

/// The class of every button in the source. One without a class belongs to a row of `several`.
fn classes_of_buttons(source: &str) -> Vec<&str> {
    let tags = source.split("<button").skip(1).map(|it| it.split("on:click").next().unwrap_or(it));
    tags.filter_map(|it| it.split_once("class=\"")?.1.split('"').next()).collect()
}

#[test]
fn the_bar_to_scroll_is_lighter_than_what_it_lies_on() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let ui = &mut s.window.ui;
    let body = ui.body();
    let room = "position: fixed; left: 0; top: 0; z-index: 99; width: 200px; height: 100px; background: var(--page); overflow-y: auto";
    stencil_ui::ui!(retain ui, body => <div class="tried" style={room}><div style="height: 900px"></div></div>);
    s.run(100.0);
    let light = |s: &mut Screen| {
        let image = s.image();
        let rows = image.pixels.chunks(image.width as usize).take(200);
        rows.flat_map(|row| &row[..400]).map(|it| u64::from(it.0[1])).sum::<u64>()
    };
    let still = light(&mut s);
    s.wheel(".tried", 40.0);
    let scrolls = light(&mut s);
    assert!(scrolls > still, "{scrolls} and {still}");
}

/// DESIGN.md, "One family": a button is an `act`, an `icon`, a `row` or a `head`, and looks as look.css says.
#[test]
fn what_one_presses_is_one_of_the_family() {
    // A whole line or a card with more than words in it, a part of one, a word in a text, and the tabs with what stands at them.
    const OWN: &str = " told-chapter told-does told-file told-head told-line told-quiet told-service account-one ask-away ask-day ask-line ask-one call-in canvas-asks canvas-color card-plan card-whole centre-run centre-switch ch-does-it ch-place ch-pull-name ch-said ch-sheet ch-step ch-title changed chart-dot comb-one cross entry file file-heading folder-one foot-number from \
        given-picture goes helper helpers-line hit kept-go key-leads kind knows-lead knows-panel knows-says lend-tile look-face made-go mate-on may may-goes may-one minute-plan model-one model-star models-ends models-opens moment-head more-tabs need-mark need-opens need-part need-words new nova-link nova-tile on-air opened-go over-fold page-address panel-opens \
        part-colour part-day part-end part-hour part-only part-open part-pick piece-one pl-goes place plug-one proof-file proof-one read-tiny over-sign room-card seen-more seen-old seen-shot seen-tile send share shop-line shop-one shop-what shuts site skill-opens step-now stuck tab-sound talk-runs inlay-use took tool-name trace-row waits-says what work-line yes-along ";
    let strange = |class: &str| {
        !class.split(' ').any(|it| ["act", "icon", "row", "head", "types"].contains(&it))
            && !OWN.contains(&format!(" {} ", class.split(' ').next().unwrap()))
    };
    let planted = classes_of_buttons(r#"<button class="act main"><button id="b" class="my-own">"#);
    assert_eq!(planted.into_iter().filter(|it| strange(it)).collect::<Vec<_>>(), ["my-own"]);
    let all: Vec<_> = files("rs").into_iter().filter(|it| !it.0.contains("tests")).collect();
    let found: Vec<_> = all
        .iter()
        .flat_map(|(name, source)| classes_of_buttons(source).into_iter().map(move |it| (name, it)))
        .collect();
    assert!(found.len() > 150, "they were found: {}", found.len());
    let strange: Vec<_> = found.into_iter().filter(|it| strange(it.1)).collect();
    assert!(strange.is_empty(), "{strange:?}");
}

/// The buttons with a sign that stop something, each whole.
fn stops_drawn(source: &str) -> Vec<&str> {
    let all = source.split("<button").skip(1).filter_map(|it| it.split("</button>").next());
    all.filter(|it| (it.contains("STOP") || it.replace("Stopped", "").contains("Stop")) && it.contains("<i")).collect()
}

/// One stop sign in all of Nova: the square of the round button, from one drawing, wherever a turn is stopped. One command
/// ends with the cross at the end of its line, for the square beside it is that of all the turn.
#[test]
fn a_stop_is_drawn_from_one_picture_everywhere() {
    let other = |it: &str| match it.contains("STOP_COMMAND") {
        true => !it.contains("<i:x/>"),
        false => it.contains("<i class") || !it.contains("<i:stop/>") && !it.contains("Icon::Stop"),
    };
    let planted = r#"<button title={words::STOP}><i class="square"></i></button><button title={words::STOP}><i:stop/></button><button>"Stop"</button>
        <button title={words::STOP_COMMAND}><i:stop/></button><button title={words::STOP_COMMAND}><i:x/></button>"#;
    assert_eq!(stops_drawn(planted).into_iter().map(other).collect::<Vec<_>>(), [true, false, true, false]);
    let all: Vec<_> = files("rs").into_iter().filter(|it| !it.0.contains("tests")).collect();
    let found: Vec<_> = all
        .iter()
        .flat_map(|(name, source)| stops_drawn(source).into_iter().map(move |it| (name.as_str(), it)))
        .collect();
    assert!(found.len() >= 7, "they were found: {found:?}");
    // A page that loads has the cross of every browser: it takes nothing from anybody's work.
    let others: Vec<_> =
        found.into_iter().filter(|it| other(it.1) && !it.1.contains("title=\"Stop\" aria-label=\"Stop\"")).collect();
    assert!(others.is_empty(), "{others:?}");
    let menus: Vec<_> = all.iter().flat_map(|(_, source)| lines_of_menus(source)).filter(|it| it.1 == "STOP").collect();
    assert!(!menus.is_empty() && menus.iter().all(|it| it.0 == "Stop"), "{menus:?}");
    // The phone page takes the same file.
    let sheet = include_str!("../../crates/nova-road/web/style.css");
    let drawn: Vec<_> =
        sheet.lines().filter(|it| it.contains("content:") && (it.contains(".halt") || it.contains("=Stop"))).collect();
    assert!(!drawn.is_empty() && drawn.iter().all(|it| it.contains("icons/stop.svg")), "{drawn:?}");
}

/// Remote Desktop says less movement for its session. What that means for the person is asked, and both ways of sitting there
/// come to the same.
#[test]
fn a_session_that_stops_all_movement_is_not_the_person_who_wants_that() {
    let mut s = Screen::new();
    for (less, wants) in [((|_| false) as fn(bool) -> bool, false), (|it| it, true)] {
        s.window.less = less;
        for system in [false, true, false, true] {
            let said = stencil_ui::Preferences { reduce_motion: system, ..Default::default() };
            assert_eq!(s.window.preferences(said).reduce_motion, system && wants);
        }
    }
}

/// The person said it since, in the settings of the computer.
static WANTS_LESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn wants_less(yes: bool) {
    WANTS_LESS.store(yes, std::sync::atomic::Ordering::Relaxed);
}

/// As in a session of Remote Desktop: the system says less movement from the first to the last picture.
fn over_remote_desktop(s: &mut Screen) {
    s.window.less = |_| WANTS_LESS.load(std::sync::atomic::Ordering::Relaxed);
    let said = stencil_ui::Preferences { reduce_motion: true, ..Default::default() };
    let follows = s.window.preferences(said);
    s.window.ui.set_preferences(follows);
}

/// The kit asks only when what the system says is another thing, and over Remote Desktop it says the same whatever the person
/// chooses there. Nova went on moving, or stood still, until it was opened again.
#[test]
fn what_a_person_chooses_while_the_session_says_less_movement_holds_at_once() {
    let mut s = Screen::new();
    over_remote_desktop(&mut s);
    for less in [false, true, false, true] {
        wants_less(less);
        s.frame();
        assert_eq!(s.window.ui.reduced_motion, less);
    }
    // At the screen itself the system says each change.
    let follows = s.window.preferences(stencil_ui::Preferences::default());
    s.window.ui.set_preferences(stencil_ui::Preferences { reduce_motion: false, ..follows });
    s.frame();
    assert!(!s.window.ui.reduced_motion);
}

/// The person changes their mind, the session is cut while an agent works, and it comes back after ten minutes from another
/// computer: another size, another scale and other graphics. The window is whole each time, and its signs go on.
#[test]
fn a_session_that_is_cut_and_comes_back_has_a_whole_window_whose_signs_go_on() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    over_remote_desktop(&mut s);
    s.say("wait");
    s.until("it works", |s| !s.all(".session.busy .glyph").is_empty() && !s.all(".talk-does .glyph").is_empty());
    let moves = |s: &mut Screen, after: &str| {
        let signs = [".session.busy .glyph", ".talk-does .glyph"];
        let mut seen = signs.map(|_| std::collections::HashSet::new());
        for _ in 0..12 {
            asked(s, 150.0);
            s.frame();
            let (image, scale) = (s.image(), s.window.ui.scale);
            for (what, seen) in signs.iter().zip(&mut seen) {
                let [x, y, w, h] = s.rect(s.one(what)).map(|it| (it * scale) as usize);
                let row = |y: usize| &image.pixels[y * image.width as usize + x..][..w];
                seen.insert((y..y + h).flat_map(row).map(|it| it.0[0]).collect::<Vec<_>>());
            }
        }
        let seen = seen.map(|it| it.len());
        assert!(seen.iter().all(|it| *it > 4), "{signs:?} stand still after {after}: {seen:?} pictures");
    };
    for less in [true, false, true] {
        wants_less(less);
        s.frame();
        moves(&mut s, if less { "less movement" } else { "all of it" });
    }
    for (wide, high, scale) in [(1200.0, 800.0, 1.0), (1920.0, 1080.0, 1.5), (1440.0, 900.0, 2.0)] {
        s.window.ui.set_occluded(true);
        (0..5).for_each(|_| s.frame());
        s.jump(600.0);
        s.window.ui.set_viewport(wide, high, scale);
        s.draws = None;
        s.window.ui.set_occluded(false);
        s.run(400.0);
        let [x, y, w, h] = s.rect(s.one(".box"));
        assert!(x >= 0.0 && y >= 0.0 && x + w <= wide && y + h <= high, "the box is outside of {wide} by {high}");
        let shows = s.image();
        assert_eq!([shows.width, shows.height], [wide, high].map(|it| (it * scale) as u32));
        moves(&mut s, &format!("it came back at {scale}"));
        // As graphics have it that never drew this window before.
        let shows = s.image();
        s.draws = None;
        assert!(s.image().pixels == shows.pixels, "something of the one before is left at {scale}");
    }
}

/// Milliseconds of the processor that this program has used, with its engine and the graphics where those are made here.
fn used() -> f64 {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn GetProcessTimes(
                it: *mut std::ffi::c_void,
                times: *mut u64,
                end: *mut u64,
                a: *mut u64,
                b: *mut u64,
            ) -> i32;
        }
        let [mut born, mut ended, mut system, mut own] = [0u64; 4];
        // SAFETY: this program itself, and four places for the answer.
        let done = unsafe { GetProcessTimes(GetCurrentProcess(), &mut born, &mut ended, &mut system, &mut own) };
        assert_ne!(done, 0, "Windows does not say it");
        (system + own) as f64 / 1e4
    }
    #[cfg(not(windows))]
    {
        unsafe extern "C" {
            fn clock() -> std::ffi::c_ulong;
        }
        // SAFETY: it takes nothing. In microseconds here.
        unsafe { clock() as f64 / 1e3 }
    }
}

/// Twenty of all kinds, over the window.
fn twenty_signs(s: &mut Screen) {
    use crate::signs::{self, Form, Mood};
    let doc = &mut s.window.ui;
    let (body, all) = (doc.body(), doc.create(stencil_ui::Tag::Div));
    doc.set_style(all, "position: fixed; left: 0; top: 0; width: 900px; height: 40px; z-index: 999; display: flex");
    doc.append(body, all);
    (0..10).for_each(|place| _ = signs::works(doc, all, place));
    (0..4).for_each(|_| _ = signs::one_of_many(doc, all, false));
    for does in [nova_desk::Shape::Run, nova_desk::Shape::Write] {
        signs::now(doc, all, does);
    }
    signs::over_box(doc, all);
    signs::writes(doc, all);
    (0..2).for_each(|_| _ = signs::face(doc, all, Mood::Works, ("", Form::Soft), 24));
}

/// Only what the window asks for itself, for so many seconds, drawn where something is new: how often it woke, how often it was
/// drawn, milliseconds of the processor, and those of them that drawing took, each for one second. `away`: the system itself says that nobody sees it.
pub fn costs(s: &mut Screen, away: bool, seconds: f64) -> [f64; 4] {
    let (end, from, mut woke, mut drawn) = (s.now + seconds * 1000.0, used(), 0, 0);
    let mut draws = 0.0;
    while let Some(at) = s.window.ui.next_timer_due().filter(|at| *at < end) {
        // The kit says it before each picture.
        s.window.ui.set_occluded(away);
        s.frame_at(at.max(s.now + 1000.0 / 120.0));
        woke += 1;
        if !away && s.window.ui.needs_paint() {
            let from = used();
            s.draw();
            draws += used() - from;
            drawn += 1;
        }
    }
    s.now = end;
    [f64::from(woke), f64::from(drawn), used() - from, draws].map(|it| it / seconds)
}

/// The numbers stand in the words of this test, which are kept: `.config/nextest.toml`.
#[test]
fn twenty_signs_with_less_motion_are_few_pictures_and_none_where_nobody_sees_them() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.say("wait");
    s.until("it works", |s| !s.all(".session.busy").is_empty());
    twenty_signs(&mut s);
    s.window.ui.blur();
    let mut all = vec![];
    for (what, less, away, covered) in [
        ("all movement", false, false, false),
        ("less movement", true, false, false),
        ("less, covered by others", true, false, true),
        ("less, hidden by the system", true, true, false),
        ("less, seen again", true, false, false),
    ] {
        s.window.ui.set_reduced_motion(less);
        s.window.rate.covered = Some(if covered { |_| true } else { |_| false });
        // The kit gives one picture when the system says that somebody sees the window again, or that nobody does.
        s.window.ui.set_occluded(away);
        s.frame();
        // What was ordered before still comes. Where the processor draws, all movement takes ten times as long as it lasts.
        let (first, then) = if less { (12.0, 10.0) } else { (1.0, 3.0) };
        costs(&mut s, away, first);
        let it = costs(&mut s, away, then);
        println!(
            "20 signs, {what}: woken {:.1}, drawn {:.1} and {:.2} ms of the processor a second, {:.2} of them to draw",
            it[0], it[1], it[2], it[3]
        );
        all.push(it);
    }
    let [_, less, covered, hidden, again] = all[..] else { unreachable!() };
    for [_, drawn, ..] in [less, again] {
        assert!((7.0..=12.0).contains(&drawn), "{drawn} pictures a second");
    }
    assert_eq!([covered[1], hidden[1]], [0.0; 2], "drawn for nobody");
    assert!(covered[0] <= 6.0 && hidden[0] <= 1.0, "woken for nobody: {covered:?} {hidden:?}");
}

/// Nova writes, or something is fetched, and no agent works. Its signs with less motion come too seldom to count as something
/// that moves, and they were drawn eight times a second behind other windows.
#[test]
fn signs_that_no_agent_has_are_not_drawn_behind_other_windows() {
    let mut s = Screen::new();
    twenty_signs(&mut s);
    s.window.ui.blur();
    for less in [true, false] {
        s.window.ui.set_reduced_motion(less);
        s.window.rate.covered = Some(|_| false);
        // Nova's face looks about for half a minute.
        costs(&mut s, false, 36.0);
        assert!(costs(&mut s, false, 4.0)[1] > 7.0, "they do not move");
        s.window.rate.covered = Some(|_| true);
        costs(&mut s, false, 2.0);
        let [woken, drawn, ..] = costs(&mut s, false, 10.0);
        assert_eq!(drawn, 0.0, "drawn a second for nobody, less motion: {less}");
        assert!(woken <= 6.0, "woken {woken} times a second");
    }
}

#[test]
fn a_light_system_still_gets_a_dark_window() {
    let mut s = Screen::new();
    for dark in [false, true, false] {
        let system =
            stencil_ui::Preferences { dark, reduce_motion: !dark, increase_contrast: dark, ..Default::default() };
        assert_eq!(s.window.preferences(system), stencil_ui::Preferences { dark: true, ..system });
    }
    assert!(matches!(s.window.backdrop(), stencil_window::Backdrop::Blur(0) | stencil_window::Backdrop::Opaque));
}

/// Glass is `.glass`: how clear it is and its shadow stand in one place.
#[test]
fn only_the_family_makes_glass() {
    let made = |sheet: &str| sheet.contains("backdrop-filter: var(--pop-filter)");
    let all: Vec<_> = files("css").into_iter().filter(|it| made(&it.1)).map(|it| it.0).collect();
    assert_eq!(all, ["look.css"]);
}

#[test]
fn the_same_thing_has_the_same_picture_in_every_menu() {
    assert_eq!(
        lines_of_menus(
            r#"item(Icon::X, "Close", f); item(Icon::Plus, words::NEW, f); Some(Icon::X); (Icon::X, "color: red")"#
        ),
        [("X", "Close"), ("Plus", "NEW")]
    );
    let all: Vec<_> = files("rs").into_iter().filter(|it| it.0 != "tests.rs").collect();
    let mut pictures = std::collections::BTreeMap::<&str, std::collections::BTreeSet<&str>>::new();
    for (icon, says) in all.iter().flat_map(|(_, source)| lines_of_menus(source)) {
        pictures.entry(says).or_default().insert(icon);
    }
    assert!(pictures.len() > 25, "they were found: {pictures:?}");
    let two: Vec<_> = pictures.iter().filter(|it| it.1.len() > 1).collect();
    assert!(two.is_empty(), "{two:?}");
}

#[test]
fn a_new_session_works_in_the_folder_that_was_chosen() {
    let mut s = Screen::new();
    let folder = tempfile::tempdir().unwrap();
    crate::talk::projects::of(&mut s.window.nova, folder.path());
    s.run(64.0);
    let name = folder.path().file_name().unwrap().to_string_lossy().into_owned();
    s.works_in(&name);
    assert_eq!(s.says("button.word"), name);
    s.say("hello");
    s.until("an answer", |s| !s.says(".answer").is_empty());
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.project_at(here).unwrap().name, name);
}

#[test]
fn a_question_is_answered_with_one_press() {
    let mut s = Screen::new();
    s.asks_first();
    s.say("ask rm -r old");
    s.until("a question", |s| !s.all(".question").is_empty());
    assert!(s.says(".question .output").contains("rm -r old"));
    s.run(250.0);
    s.press(".question .two .pill.main");
    // No step tells what became of this one, so the talk keeps the question with its answer.
    s.until("it goes on", |s| s.all(".question").is_empty() && s.says(".answered").contains("rm -r old"));
}

#[test]
fn on_a_battery_what_moves_gets_every_picture_too() {
    use stencil_ui::anim::{AnimClass, FramePolicy, Pace};
    let mut s = Screen::new();
    // As the kit does before every picture on a battery.
    let kits = FramePolicy { pace: Pace::Saving, ..s.window.ui.frame_policy() };
    s.window.ui.set_frame_policy(kits);
    s.frame();
    let given = [AnimClass::Motion, AnimClass::Repaint].map(|it| s.window.ui.frame_policy().hz(it));
    // This computer may be told to save power.
    let wanted = if nova_first::saves_power() { [Some(60.0), Some(30.0)] } else { [None, None] };
    assert_eq!(given, wanted);
}

/// On another desktop the system itself says that nobody sees the window, and a sign that was painted just then asked for no
/// further picture: it stood still for good, though its agent worked. Neither that nor two hundred changes of its row, nor
/// ten minutes, stop one now. Only the pictures that the window asks for itself are drawn here.
#[test]
fn a_sign_at_work_never_stands_still() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.say("wait");
    s.until("it works", |s| !s.all(".session.busy .glyph").is_empty() && !s.all(".talk-does .glyph").is_empty());
    let here = s.window.nova.here().unwrap();
    let moves = |s: &mut Screen, after: &str| {
        for what in [".session.busy .glyph", ".talk-does .glyph"] {
            let at = s.rect(s.one(what));
            let mut seen = std::collections::HashSet::new();
            for _ in 0..12 {
                asked(s, 150.0);
                s.frame();
                let image = s.image();
                seen.insert(dots(&image, at).iter().map(|it| it.0[0]).collect::<Vec<_>>());
            }
            assert!(seen.len() > 4, "{what} stands still after {after}: {} pictures", seen.len());
        }
    };
    moves(&mut s, "nothing");
    for _ in 0..200 {
        s.window.nova.act(|_| ());
        s.window.nova.changed(nova_desk::Show::Thing(here));
        s.frame();
    }
    moves(&mut s, "200 changes of its row");
    s.jump(600.0);
    moves(&mut s, "ten minutes");
    s.window.ui.set_occluded(true);
    for _ in 0..5 {
        // Its row changes, so it is painted, and nobody sees that.
        s.all(".glyph").into_iter().for_each(|it| s.window.ui.mark_repaint(it));
        s.frame();
        s.image();
    }
    s.window.ui.set_occluded(false);
    s.frame();
    moves(&mut s, "another desktop");
}

/// The light goes by the clock, so fewer pictures make it no slower. When far too few come for a while it goes out, and the
/// names stand bright until the computer has rested.
#[test]
fn a_computer_that_cannot_keep_up_gets_no_light_that_stutters() {
    let mut s = Screen::new();
    s.window.rate.plays = true;
    s.say("wait");
    s.until("it works", |s| !s.all(".session.busy .name").is_empty());
    let slow = |s: &Screen| s.window.ui.has_class(s.window.root, "no-light");
    let every = |s: &mut Screen, ms: f64, count: usize| {
        for _ in 0..count {
            s.pictures.invalidate();
            s.frame_at(s.now + ms)
        }
    };
    // A round of the light begins.
    let left = 23_000.0 - s.now % 23_000.0;
    s.jump(left / 1000.0);
    // The kit draws the light by itself. The window has work of its own seldom, and that says nothing about the computer.
    for _ in 0..8 {
        s.pictures.invalidate();
        for _ in 0..10 {
            s.frame_at(s.now + 8.0)
        }
    }
    assert!(!slow(&s), "a picture came every 8 ms");
    every(&mut s, 1000.0 / 30.0, 12);
    assert!(!slow(&s), "thirty a second are what a computer that saves power shows");
    let stood = [".box", ".session", ".talk"].map(|it| s.rect(s.one(it)));
    every(&mut s, 80.0, 12);
    every(&mut s, 10.0, 2);
    assert!(slow(&s));
    assert_eq!([".box", ".session", ".talk"].map(|it| s.rect(s.one(it))), stood, "only the light goes");
    let may = s.window.ui.state::<crate::signs::lent::May>(s.window.ui.root());
    assert!(may.is_some_and(|it| it.0), "it has to draw what the system would play");
    s.jump(61.0);
    s.frame();
    assert!(!slow(&s));
}

#[test]
fn the_system_hears_that_it_is_at_work_only_while_something_moves() {
    let mut s = Screen::new();
    s.run(200.0);
    assert!(s.window.rate.at_work());
    // The next picture comes when it is asked for.
    s.now += 1000.0;
    s.frame();
    assert!(!s.window.rate.at_work());
}

/// Only the pictures that the window asks for itself, as the screen gives them, and how many those are.
pub fn asked(s: &mut Screen, ms: f64) -> usize {
    let (end, mut count) = (s.now + ms, 0);
    while let Some(at) = s.window.ui.next_app_timer_due().filter(|at| *at < end) {
        assert!(s.now < end, "timer still due at {at} after reaching {} (end {end})", s.now);
        // The kit also runs node timers after the tick. A clock otherwise stays due forever.
        s.frame_at(at.max(s.now + FRAME));
        count += 1;
    }
    s.now = end;
    count
}

#[test]
fn once_nothing_moves_the_window_rests() {
    let mut s = Screen::new();
    s.run(500.0);
    // Nova's face blinks and looks about for half a minute after something happened.
    asked(&mut s, 35_000.0);
    let count = asked(&mut s, 10_000.0);
    // The line where one types goes on and off twice a second.
    assert!(count <= 22, "{count} pictures in ten seconds, and nothing moved");
    assert!(!s.window.rate.at_work());
}

/// The line where one types, the numbers at the foot and the window's own look each have a clock, and sometimes they strike
/// together. That kept the window at work for ever.
/// The dots of some words, as they stand on the screen.
pub fn dots(image: &stencil_ui::gfx::Image, [x, y, w, h]: [f32; 4]) -> Vec<stencil_ui::color::Rgba8> {
    let [x, y, w, h] = [x, y, w, h].map(|it| (it * 2.0) as usize);
    (y..y + h).flat_map(|y| image.pixels[y * image.width as usize + x..][..w].to_vec()).collect()
}

/// Every size of type there is, in a picture of the window at every scale Windows offers, and with everything larger: a
/// capital is as high as its size says and stands where it stands at every other scale. A picture that was laid out for one
/// scale and drawn at another had small letters with wide gaps between them.
#[test]
fn letters_are_as_large_as_their_size_at_every_scale() {
    let all: Vec<(&str, f32)> = include_str!("tokens.css")
        .split(';')
        .filter_map(|it| {
            let (name, says) = it.rsplit_once("--")?.1.split_once(": ")?;
            let size =
                says.contains("'Geist").then(|| says.split("px/").next()?.rsplit(' ').next()?.parse().ok())??;
            Some((name, size))
        })
        .collect();
    assert!(all.len() > 25, "{all:?}");
    let (mut wrong, mut farthest) = (vec![], 0.0);
    for (larger, scales) in [(100, [1.0, 1.25, 1.5, 1.75, 2.0].as_slice()), (125, &[1.5])] {
        let mut s = Screen::new();
        s.window.nova.act(|d| d.show_size(larger));
        s.run(100.0);
        let (ui, at) = (&mut s.window.ui, s.window.root);
        let place = |(n, (name, _)): (usize, &(&str, f32))| {
            format!(
                "position: fixed; z-index: 99; left: {}px; top: {}px; width: 60px; height: 60px; background: #000; color: #fff; font: var(--{name})",
                n % 8 * 60,
                n / 8 * 60
            )
        };
        let places: Vec<_> = all.iter().enumerate().map(place).collect();
        stencil_ui::ui!(retain ui, at => <div>for it in &places, key = it.clone() { <div class="tried" style={it}>"H"</div> }</div>);
        assert_eq!(s.all(".tried").len(), all.len());
        for scale in scales.iter().copied() {
            s.window.ui.set_viewport(1440.0, 900.0, scale);
            s.run(300.0);
            let image = s.image();
            let dots = image.width as f32 / 1440.0;
            let grown = dots * larger as f32 / 100.0;
            for ((name, size), node) in all.iter().zip(s.all(".tried")) {
                let [x, y, w, h] = s.rect(node).map(|it| (it * dots) as usize);
                // How light the lightest dot of each row is: the two stems, or nothing. The bar between them is lighter than thin
                // stems, so a whole row is one like the middle one of all that are lit.
                let rows: Vec<_> = (y..y + h)
                    .map(|y| {
                        image.pixels[y * image.width as usize + x..][..w]
                            .iter()
                            .map(|it| f32::from(it.0[1]) / 255.0)
                            .fold(0.0, f32::max)
                    })
                    .collect();
                let mut lit: Vec<_> = rows.iter().copied().filter(|it| *it > 0.2).collect();
                lit.sort_by(f32::total_cmp);
                let whole = lit[lit.len() / 2];
                let high = rows.iter().map(|it| (it / whole).min(1.0)).sum::<f32>();
                // Both files of Geist have capitals of 710 in 1000.
                farthest = f32::max(farthest, (high - size * grown * 0.71).abs());
                // Of a dot that a letter covers in part one sees more than that part, and at one dot to a point there is such
                // a row at both ends of a capital. Drawn for another scale it is wrong by three and more.
                if (high - size * grown * 0.71).abs() > if dots == 1.0 { 0.7 } else { 0.5 } {
                    wrong.push(format!(
                        "{name} {size}px at {scale}, {larger} percent: {high:.1} dots high and not {:.1}",
                        size * grown * 0.71
                    ));
                }
            }
        }
    }
    println!("farthest {farthest:.2} dots");
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// How many letters the window knows on Windows, and how many names in exact colours lead to them, over a day in short. A name
/// takes some thirty bytes. Every second picture is drawn, as a window does it.
#[test]
#[ignore = "a measure"]
fn what_the_names_of_letters_come_to() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let says = |s: &mut Screen, what: &str| {
        s.image();
        let holds = s.draws.as_ref().unwrap().1.memory(0);
        println!(
            "NAMES {what:32} {:6} names of {:5} letters, {:5} KB of pages",
            holds.names,
            holds.letters,
            holds.glyphs >> 10
        );
    };
    let draws = |s: &mut Screen, many: usize| {
        for _ in 0..many {
            s.frame();
            s.frame();
            s.image();
        }
    };
    draws(&mut s, 10);
    says(&mut s, "after the start");
    for turn in 1..=4 {
        s.say("stream 6");
        s.until("it writes", |s| !s.window.nova.desk.running().is_empty());
        while !s.window.nova.desk.running().is_empty() {
            draws(&mut s, 1);
        }
        draws(&mut s, 20);
        says(&mut s, &format!("after answer {turn} that streamed"));
    }
    for (turn, lang) in ["rust", "python", "typescript"].into_iter().enumerate() {
        let code: String = (0..20).map(|n| format!("fn pays_{n}(it: u32) {{ return \"{n}\"; }} // {n}\\n")).collect();
        s.say(&format!("say ```{lang}\\n{code}```"));
        s.until("the code", |s| s.all(".answer pre").len() > turn);
        draws(&mut s, 20);
        says(&mut s, &format!("after code in {lang}"));
    }
    for round in 1..=3 {
        for name in ["#new-tab", "#control", "#settings", ".model", ".session", ".tab"] {
            for node in s.all(name).into_iter().take(3) {
                let [x, y, w, h] = s.rect(node);
                let (pointer, mods) = (Pointer::default(), Modifiers::default());
                s.does(InputEvent::PointerMove { x: x + w / 2.0, y: y + h / 2.0, pointer, mods });
                draws(&mut s, 12);
            }
        }
        s.over_nothing();
        draws(&mut s, 12);
        says(&mut s, &format!("after round {round} of the pointer"));
    }
    for look in ["dusk", "night", "ultra", "black", "night"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        draws(&mut s, 20);
        says(&mut s, &format!("in {look}"));
    }
}

/// Dragged to a screen of another scale, or with everything larger, and back: nothing cut for the one is drawn on the other.
/// The document and the renderer stay the same, as in a window.
#[test]
fn a_window_that_goes_to_another_screen_and_back_has_the_same_dots() {
    let mut s = Screen::new();
    s.say("say The same words, **bold** and `code`");
    s.until("the end", |s| !s.all(".told").is_empty());
    let parts = [".bubble", ".answer", ".tab.on"];
    let shows = |s: &mut Screen, scale: f32, larger| {
        s.window.nova.act(|d| d.show_size(larger));
        s.window.ui.set_viewport(1200.0, 800.0, scale);
        // Words are drawn while it changes too, not only when it is at rest.
        (0..5).for_each(|_| {
            s.frame();
            s.image();
        });
        s.run(1000.0);
        // The box has a caret and the list a time.
        let image = s.image();
        parts.map(|what| {
            let [x, y, w, h] = s.rect(s.one(what)).map(|it| (it * scale) as usize);
            (y..y + h).flat_map(|y| image.pixels[y * image.width as usize + x..][..w].to_vec()).collect::<Vec<_>>()
        })
    };
    let all = [(1.0, 100), (2.0, 100), (1.25, 100), (1.5, 100), (1.0, 125), (1.0, 200)];
    let first = all.map(|(scale, larger)| shows(&mut s, scale, larger));
    assert!(first.iter().flatten().all(|it| it.iter().any(|dot| *dot != it[0])), "there are letters");
    let same = |is: [Vec<_>; 3], n: usize, about: &str| {
        for ((is, was), what) in is.iter().zip(&first[n]).zip(parts) {
            let other = is.iter().zip(was).filter(|it| it.0 != it.1).count();
            assert_eq!((is.len(), other), (was.len(), 0), "{what} {about}");
        }
    };
    for (n, (scale, larger)) in all.into_iter().enumerate().rev() {
        same(shows(&mut s, scale, larger), n, &format!("at {scale}, {larger} percent"));
    }
    // As a renderer has it that never saw another scale.
    s.draws = None;
    same(shows(&mut s, 2.0, 100), 1, "from a new renderer");
}

/// The letters a renderer keeps are numbered by the document they came from. Another document has other fonts under these
/// numbers, so its words got letters of two weights when one renderer drew both. In a window that is one document and one
/// renderer from its first picture to its last, whatever comes and goes in it.
#[test]
fn the_same_words_have_the_same_dots_whatever_was_drawn_between() {
    let words = |s: &mut Screen| {
        s.window.ui.set_viewport(1200.0, 800.0, 2.0);
        // The words under the pointer have another light, and it lies where it pressed last.
        s.over_nothing();
        s.run(600.0);
        let (image, at) = (s.image(), s.one(".answer"));
        dots(&image, s.rect(at))
    };
    let talk = |other: bool| {
        let mut s = Screen::new();
        if other {
            s.window.ui.set_viewport(900.0, 700.0, 1.0);
            s.general();
            s.run(400.0);
            // A font gets its number when it is drawn first.
            s.image();
            s.window.ui.set_viewport(1200.0, 800.0, 2.0);
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
        }
        s.say("say The same words, **bold** and `code`");
        s.until("the end", |s| !s.all(".told").is_empty());
        s
    };
    let mut one = talk(false);
    let first = words(&mut one);
    assert!(first.iter().any(|it| *it != first[0]), "there are letters");
    // Another size, another page of the same window, and a picture that comes and goes.
    let root = one.window.ui.root();
    let picture = stencil_ui::gfx::ImageData {
        width: 64,
        height: 64,
        format: stencil_ui::gfx::ImageFormat::Rgba8Premul,
        bytes: vec![200; 64 * 64 * 4],
    };
    let key = one.window.ui.add_mipmapped_image_for(root, picture);
    one.general();
    one.window.ui.set_viewport(900.0, 700.0, 1.0);
    one.run(400.0);
    one.image();
    one.window.ui.remove_image(key);
    one.key(Key::Escape, Modifiers::default());
    one.run(600.0);
    assert!(words(&mut one) == first, "in one window");
    // A second one, whose fonts were asked for in another order.
    let mut two = talk(true);
    assert!(words(&mut two) == first, "in a second window");
    assert!(words(&mut one) == first, "and in the first after it");
}

/// The kit leaves out whole pictures of the screen for a limit: so many it takes together for one.
#[test]
fn what_only_shows_life_gets_every_nth_picture_and_a_hand_every_one() {
    let mut s = Screen::new();
    s.run(2000.0);
    for (screen, nth) in [
        (60.0, 1),
        (59.94, 1),
        (75.0, 1),
        (100.0, 1),
        (119.88, 2),
        (120.0, 2),
        (143.98, 2),
        (144.0, 2),
        (165.0, 2),
        (180.0, 3),
        (240.0, 4),
        (360.0, 6),
    ] {
        s.window.rate.screen = screen;
        let most = s.window.rate.most(&s.window.ui);
        let left = most.map_or(1, |most| (screen / f64::from(most) - 1e-3).ceil() as u32);
        assert_eq!(left, nth, "{screen} a second, {most:?}");
        assert!(screen / f64::from(left) >= 59.9, "{screen} a second");
    }
    s.window.rate.screen = 144.0;
    s.say("wait");
    s.until("it works", |s| !s.all(".session.busy").is_empty());
    s.run(1100.0);
    let most = |s: &Screen| s.window.rate.most(&s.window.ui);
    assert_eq!(most(&s), Some(72), "an agent works and nobody touches anything");
    let (x, y) = {
        let it = s.one(".talk-scroll");
        s.middle(it)
    };
    let wheel = InputEvent::Wheel {
        x,
        y,
        dx: 0.0,
        dy: 40.0,
        precise: true,
        phase: ScrollPhase::default(),
        momentum: ScrollPhase::default(),
        mods: Modifiers::default(),
    };
    for (what, event) in [
        ("a scroll", wheel),
        ("the pointer", InputEvent::PointerMove { x, y, pointer: Pointer::MOUSE, mods: Modifiers::default() }),
    ] {
        s.does(event);
        assert_eq!(most(&s), None, "{what}: already the very next picture");
        s.run(900.0);
        assert_eq!(most(&s), None, "{what}: and what glides on after it");
        s.run(200.0);
        assert_eq!(most(&s), Some(72), "{what}: over");
    }
}

/// The light of a talk, on a screen that shows so many a second and lets a window draw as this one does: the kit sets its own
/// pace before each picture (15 repaints a second here) and draws only what is due. Of a run along the line every picture of
/// the screen has its place on the curve, and none is missing, whatever comes meanwhile. Then nothing is drawn for it.
#[test]
fn the_light_of_a_talk_has_its_place_in_every_picture_and_then_rests() {
    use crate::clock::{LINE, RUNS};
    use stencil_ui::anim::{FramePolicy, Pace};
    use stencil_ui::css::{Property, Value};
    for screen in [60.0, 120.0] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1300.0, 900.0, 2.0);
        s.say("say Go\nwait");
        // The words of its line are the last ones too: with others it would be measured against a width that is gone.
        s.until("it has answered", |s| {
            !s.all(".edge-light").is_empty()
                && s.says(".answer") == "Go"
                && s.says(".talk-says") == nova_desk::words::WRITES
        });
        // Nobody touches it any more, and it has all it wants to say.
        s.run(1500.0);
        s.window.rate.screen = screen;
        let place = |s: &Screen, what: &str| {
            let it = s.one(what);
            let Value::Positions(at) = s.window.ui.node(it).style().computed.get(Property::BackgroundPosition).clone()
            else {
                panic!("no place")
            };
            let percent_base = s.window.ui.rect_now(it).raw().w - 160.0;
            at[0].x.resolve(&stencil_ui::css::LengthContext { percent_base, ..Default::default() })
        };
        let mut odd = false;
        let mut shows = |s: &mut Screen| {
            s.now += 1000.0 / screen;
            let now = s.now;
            // The kit leaves out every second one of the screen.
            odd = !odd;
            if odd && s.window.rate.most(&s.window.ui).is_some_and(|most| f64::from(most) < screen - 1.0) {
                return false;
            }
            let policy = s.window.ui.frame_policy();
            s.window.ui.set_frame_policy(FramePolicy { pace: Pace::Saving, ..policy });
            s.frame_at(now);
            true
        };
        // The next pass starts left of the line. Rounding at the far edge is not a start, and neither is a picture that comes
        // by a hair before it.
        let until = s.now + LINE;
        while place(&s, ".edge-light") >= 0.0 || !crate::clock::shoots(&s.window.ui) {
            assert!(s.now < until, "{screen}: the line never started");
            shows(&mut s);
        }
        let mut run = vec![];
        let mut words = vec![];
        for at in 0..(RUNS / 1000.0 * screen) as usize {
            assert!(shows(&mut s), "{screen}: picture {at} was left out");
            // Its row changes, as when text comes.
            if at % 7 == 0 {
                let t = s.window.nova.here().unwrap();
                s.window.nova.changed(nova_desk::Show::Thing(t));
            }
            run.push(place(&s, ".edge-light"));
            words.push(place(&s, ".talk-says"));
        }
        let steps: Vec<_> = run.windows(2).map(|it| it[1] - it[0]).collect();
        assert!(steps[..steps.len() - 2].iter().all(|it| *it > 0.0), "{screen}: it stood still: {steps:?}");
        // From one step to the next it changes no more than the curve does.
        let most = steps.iter().copied().fold(0.0, f32::max);
        assert!(steps.windows(2).all(|it| (it[1] - it[0]).abs() < most * 0.08), "{screen}: it jumped: {steps:?}");
        assert!(steps[2] < most / 3.0, "{screen}: it starts gently: {steps:?}");
        let words: Vec<_> = words.windows(2).map(|it| it[1] - it[0]).take(30).collect();
        assert!(words.iter().all(|it| (it - words[0]).abs() < 0.1 && *it > 0.0), "{screen}: the words: {words:?}");
        assert!(run.len() as f64 > RUNS / 1000.0 * screen * 0.95, "{screen}: {} pictures", run.len());
        let rest_end = s.now + LINE - RUNS - 200.0;
        // Neither light can come back when the kit takes over at its slower pace.
        let width = s.window.ui.rect_now(s.one(".talk-says")).raw().w;
        let (mut stands, mut beyond) = (*run.last().unwrap(), false);
        for _ in 0..(screen / 2.0) as usize {
            shows(&mut s);
            let (line, over) = (place(&s, ".edge-light"), place(&s, ".talk-says"));
            assert!(line >= stands - 0.01, "{screen}: the light went back from {stands} to {line}");
            assert!(!beyond || over >= width, "{screen}: it came back over the words, {over} of {width}");
            (stands, beyond) = (line, beyond || over >= width);
        }
        assert!(beyond, "it has left the words");
        assert!(crate::clock::runs(&s.window.ui).is_some_and(|left| left > 0.0), "both rest");
        // The next pass is over the words alone. The line cannot supply its pictures.
        let until = s.now + LINE / 2.0;
        while place(&s, ".talk-says") >= width {
            assert!(s.now < until, "{screen}: the words never lit again");
            shows(&mut s);
        }
        let mut last = place(&s, ".talk-says");
        assert!(last < 0.0, "{screen}: the start was missed");
        // 60 a second are enough for this one: 5 points of a band of 96 without an edge.
        let (mut drawn, mut each) = (0, 0);
        while last < width {
            each += 1;
            if !shows(&mut s) {
                continue;
            }
            drawn += 1;
            let now = place(&s, ".talk-says");
            if drawn > 1 {
                assert!((now - last - 5.0).abs() < 0.1, "{screen}: over the words from {last} to {now}");
            }
            last = now;
        }
        assert!((f64::from(each) / screen * 60.0 - f64::from(drawn)).abs() <= 1.0, "{screen}: {drawn} of {each}");
        for _ in 0..(screen / 2.0) as usize {
            shows(&mut s);
            let (now, says) = (place(&s, ".talk-says"), s.says(".talk-says"));
            assert!(now >= width, "{screen}: the light flashed over the words, {now} of {width}, {says:?}");
        }
        let edge = s.window.ui.rect_now(s.one(".edge-light")).raw().w;
        for at in [stands, place(&s, ".edge-light")] {
            assert!((at - edge).abs() <= edge * f32::EPSILON, "{screen}: it rests at {edge}, got {at}");
        }
        let stands = place(&s, ".edge-light");
        s.run(rest_end - s.now);
        assert_eq!(place(&s, ".edge-light"), stands, "it rests");
        s.window.ui.set_reduced_motion(true);
        assert_eq!(crate::clock::runs(&s.window.ui), None, "no pictures for a light with less motion");
    }
}

/// The first words of an answer come while the light is over the line. It goes on where it is.
#[test]
fn the_light_over_the_words_goes_on_where_it_is_when_an_answer_comes() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1300.0, 900.0, 2.0);
    s.say("hold\nsay Go\nwait");
    s.until("it works", |s| s.says(".talk-says") == nova_desk::words::WAITS);
    s.run(1500.0);
    let looks = |s: &Screen| {
        let it = s.one(".talk-says");
        let style = &s.window.ui.node(it).style().computed;
        let stencil_ui::css::Value::Positions(at) = style.get(stencil_ui::css::Property::BackgroundPosition).clone()
        else {
            panic!("no place")
        };
        (at[0].x.resolve(&Default::default()), s.says(".talk-says"), it)
    };
    let steps = |s: &mut Screen, ms: f64| {
        let now = s.now + ms;
        s.now = now;
        s.frame_at(now);
    };
    // From the start of a pass on, so that none begins meanwhile.
    while looks(&s).0 >= -60.0 {
        steps(&mut s, 8.0);
    }
    while looks(&s).0 < 40.0 {
        steps(&mut s, 8.0);
    }
    let mut all = vec![looks(&s)];
    std::fs::write(s.folder().join("go"), "").unwrap();
    // The clock of the window hardly goes while the other program answers, however long that takes.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut after = 0;
    while after < 100 {
        assert!(std::time::Instant::now() < end, "the answer never came: {:?}", all.last());
        let came = all.last().unwrap().1 != all[0].1;
        after += usize::from(came);
        steps(&mut s, if came { 0.5 } else { 0.01 });
        let now = looks(&s);
        if all.last() != Some(&now) {
            all.push(now);
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let back = all.windows(2).find(|it| it[1].0 < it[0].0 - 0.01 || it[1].0 > it[0].0 + 1.0);
    assert!(back.is_none(), "it jumped: {back:?}");
}

/// Once the band has left the words the kit takes its slower pace, and that can go back by a part of a beat. The answer comes with
/// shorter words a moment before that.
#[test]
fn the_light_is_not_seen_again_when_shorter_words_come_as_it_leaves() {
    use stencil_ui::anim::{FramePolicy, Pace};
    use stencil_ui::css::{Property, Value};
    let mut least = vec![];
    // The slower pace has beats of its own, and the band leaves between two of them.
    for later in (0..8).map(|it| f64::from(it) * 9.0) {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1300.0, 900.0, 2.0);
        s.say("hold\nsay Go\nwait");
        s.until("it works", |s| s.says(".talk-says") == nova_desk::words::WAITS);
        s.run(1500.0 + later);
        s.window.rate.screen = 120.0;
        let looks = |s: &Screen| {
            let it = s.one(".talk-says");
            let Value::Positions(at) = s.window.ui.node(it).style().computed.get(Property::BackgroundPosition).clone()
            else {
                panic!("no place")
            };
            (at[0].x.resolve(&Default::default()), s.window.ui.rect_now(it).raw().w)
        };
        let shows = |s: &mut Screen, ms: f64| {
            s.now += ms;
            let policy = s.window.ui.frame_policy();
            s.window.ui.set_frame_policy(FramePolicy { pace: Pace::Saving, ..policy });
            let now = s.now;
            s.frame_at(now);
        };
        while looks(&s).0 >= 0.0 {
            shows(&mut s, 1000.0 / 120.0);
        }
        while looks(&s).0 < 100.0 {
            shows(&mut s, 1000.0 / 120.0);
        }
        let before = looks(&s);
        std::fs::write(s.folder().join("go"), "").unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while s.says(".talk-says") == nova_desk::words::WAITS {
            assert!(std::time::Instant::now() < end, "the answer never came");
            std::thread::sleep(std::time::Duration::from_millis(2));
            s.now += 0.01;
            let now = s.now;
            s.frame_at(now);
        }
        let mut all = vec![looks(&s)];
        for _ in 0..60 {
            shows(&mut s, 1000.0 / 120.0);
            all.push(looks(&s));
        }
        assert!(all.iter().all(|it| it.1 < before.1), "shorter words: {before:?}, {all:?}");
        let left = |wide: f32| all.iter().skip_while(move |it| it.0 < wide).map(|it| it.0).fold(f32::MAX, f32::min);
        assert!(left(all[0].1) >= all[0].1, "it was over them again: {before:?}, {all:?}");
        least.push((before.1, all[0].1, left(before.1)));
    }
    notes(
        "light-leaves",
        &format!("words before, words now, least place once it was past the words before: {least:?}"),
    );
}

/// From the press on the line has one light, through all that its engine says of the beginning.
#[test]
fn the_light_over_the_words_stays_the_same_from_the_press_to_the_answer() {
    for model in ["fine", "slow"] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1300.0, 900.0, 2.0);
        let thing = s.window.nova.here().unwrap();
        s.window.nova.act(|d| {
            d.pick(thing, nova_model::Pick { agent: "pretend".into(), model: Some(model.into()), effort: None })
        });
        s.say("hold\nsay Go\nwait");
        let looks = |s: &Screen| {
            let it = s.all(".talk-says").first().copied()?;
            let style = &s.window.ui.node(it).style().computed;
            let stencil_ui::css::Value::Positions(at) =
                style.get(stencil_ui::css::Property::BackgroundPosition).clone()
            else {
                return None;
            };
            Some((at[0].x.resolve(&Default::default()), s.says(".talk-says"), it))
        };
        let (mut all, mut words) = (vec![], std::collections::BTreeSet::new());
        // Its engine works in real time, and on a busy computer the answer takes more pictures than these.
        let end = Instant::now() + Duration::from_secs(20);
        let mut at = 0;
        while at < 900 || words.len() < 2 && Instant::now() < end {
            if at == 400 {
                std::fs::write(s.folder().join("go"), "").unwrap();
            }
            at += 1;
            s.now += 0.5;
            let now = s.now;
            s.frame_at(now);
            let now = looks(&s);
            words.extend(now.as_ref().map(|it| it.1.clone()));
            let new = all.last() != Some(&now);
            if new && (now.is_some() || !all.is_empty()) {
                all.push(now);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let mut said: Vec<_> = all.iter().map(|it| it.as_ref().map(|it| (&*it.1, it.2))).collect();
        said.dedup();
        assert!(said.len() > 1 && said.iter().all(Option::is_some), "{model}: the line went away: {said:?}");
        let back = all.windows(2).find(|it| it[1].as_ref().unwrap().0 < it[0].as_ref().unwrap().0 - 0.01);
        assert!(back.is_none(), "{model}: it began anew: {back:?} in {said:?}");
        assert!(said.windows(2).all(|it| it[0].unwrap().1 == it[1].unwrap().1), "{model}: another line: {said:?}");
    }
}

#[test]
fn pictures_that_only_fall_together_are_nothing_that_moves() {
    let mut s = Screen::new();
    s.run(500.0);
    asked(&mut s, 3000.0);
    assert!(!s.window.rate.at_work());
    for later in [400.0, 0.5, 16.0] {
        let at = s.now + later;
        s.window.ui.wake_at(at);
        s.frame_at(at);
    }
    assert!(!s.window.rate.at_work(), "three clocks are no movement");
    s.run(100.0);
    assert!(s.window.rate.at_work(), "a picture after the other is");
}

#[test]
fn hidden_by_other_windows_it_draws_nothing_and_is_right_when_it_is_seen_again() {
    let mut s = Screen::new();
    // It works on after its words. Only then something would move, and only then it has to look.
    s.say("stream 3\nwait");
    s.until("words come", |s| !s.says(".answer").is_empty());
    s.window.rate.covered = Some(|_| true);
    s.run(300.0);
    let before = s.text();
    // Its engine works in real time.
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        s.frame();
        assert!(!s.window.ui.animating(), "signs that move go on");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(s.text(), before, "it was drawn for nobody");
    let same = s.window.ui.generation();
    let looks = asked(&mut s, 10_000.0);
    assert!((39..=100).contains(&looks), "{looks} looks in ten seconds");
    assert_eq!(s.window.ui.generation(), same, "a look changed something, and that is a picture");
    s.window.rate.covered = Some(|_| false);
    s.frame();
    assert!(s.text().len() > before.len() + 20, "the first picture has what came meanwhile");
}

/// Windows does not say when others no longer lie over a window. So what is new is drawn there once all is still, and it is
/// right whenever they go away.
#[test]
fn behind_other_windows_and_at_rest_nothing_wakes_it_and_what_comes_is_drawn() {
    let mut s = Screen::new();
    s.say("say Good\nwait");
    s.until("it works", |s| s.says(".answer").contains("Good"));
    s.window.rate.covered = Some(|_| true);
    s.run(300.0);
    let here = s.window.nova.here().unwrap();
    s.window.nova.act(|desk| desk.stop(here));
    // Its engine says so in real time. Pictures come there only with news and with a look: one after the other would be
    // something that moves.
    let end = Instant::now() + Duration::from_secs(20);
    while !s.says(".talk-scroll").contains("Stopped after") || s.window.nova.desk.due().is_some() {
        assert!(Instant::now() < end, "the end of it is not drawn: {}", s.text());
        std::thread::sleep(Duration::from_millis(20));
        s.pictures.invalidate();
        s.frame_at(s.now + 300.0);
    }
    assert!(s.window.nova.unseen, "somebody saw it");
    s.window.ui.blur();
    // Nova's face looks about for half a minute, as it does when one sees it.
    asked(&mut s, 60_000.0);
    let wakes = asked(&mut s, 50_000.0);
    assert!(wakes <= 1, "woken {wakes} times in 50 seconds, and only the minutes go on");
    assert!(s.window.nova.unseen);
    s.window.nova.act(|desk| desk.rename(here, "Tea for two"));
    s.frame();
    assert!(s.says(".session").contains("Tea for two"), "what came is not drawn");
    assert!(s.window.nova.unseen, "somebody saw it");
    s.window.rate.covered = Some(|_| false);
    s.frame();
    assert!(!s.window.nova.unseen, "it is seen again");
}

/// A session that waits for its plan can do so for days, and a covered window looked four times a second all that time.
#[test]
fn behind_other_windows_nothing_wakes_it_while_a_session_waits_for_its_plan() {
    let mut s = Screen::new();
    s.say("limit 95");
    let here = s.window.nova.here().unwrap();
    s.until("it waits", |s| s.window.nova.desk.waits_for_plan(here).is_some());
    s.window.rate.covered = Some(|_| true);
    s.run(300.0);
    s.window.ui.blur();
    // Nova's face looks about for half a minute, as it does when one sees it, and with a new minute the times are said anew.
    asked(&mut s, 70_000.0);
    let wakes = asked(&mut s, 45_000.0);
    assert!(wakes <= 1, "woken {wakes} times in 45 seconds, and nobody works");
}

/// A part of the kit whose sheet Nova does not have would stand there without its look. Each of those sheets is about classes of
/// its own.
#[test]
fn nothing_in_nova_is_a_part_of_the_kit_whose_sheet_it_does_not_have() {
    let has: Vec<_> = crate::start::of_the_kit().iter().map(|it| it.name).collect();
    let others = stencil_kit::SHEETS.iter().filter(|it| !has.contains(&it.name));
    let scopes = others.flat_map(|it| it.css.split("@scope (").skip(1)).map(|it| it.split(')').next().unwrap());
    let classes: Vec<_> = scopes.flat_map(|it| it.split(',').map(|it| it.trim().rsplit('.').next().unwrap())).collect();
    assert!(classes.len() > 20 && classes.contains(&"pf"), "{classes:?}");

    let is = |line: &str, class: &str| {
        let within = |it: &str| it.split('"').next().unwrap().split_whitespace().any(|it| it == class);
        line.split("class=\"").skip(1).any(within)
            || line.contains(&format!("class:{class}="))
            || line.contains("_class(") && line.contains(&format!("\"{class}\""))
    };
    let (mut left, mut wrong) = (vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")], vec![]);
    // It finds what stands there: written out, by the way, and put there later.
    let mut known = vec!["bubble", "begins", "retina-type"];
    while let Some(it) = left.pop() {
        left.extend(it.read_dir().into_iter().flatten().map(|it| it.unwrap().path()));
        if it.extension().is_some_and(|it| it == "rs") {
            for line in std::fs::read_to_string(&it).unwrap().lines() {
                known.retain(|class| !is(line, class));
                wrong.extend(classes.iter().filter(|class| is(line, class)).map(|class| format!("{class}: {line}")));
            }
        }
    }
    assert!(known.is_empty(), "{known:?} were not found");
    assert!(wrong.is_empty(), "its sheet belongs into `of_the_kit`:\n{}", wrong.join("\n"));
}

/// The system of a Mac says by itself when somebody can see the window again.
#[test]
fn on_another_desktop_no_clock_wakes_it_and_all_are_right_when_it_is_seen_again() {
    let mut s = Screen::new();
    s.say("say Good\nwait");
    s.until("a clock", |s| s.says(".answer").contains("Good") && !s.all(".clock").is_empty());
    // What is typed is kept after a second, and who can answer is asked for until it is known. Both end.
    s.until("all is done", |s| s.window.nova.desk.due().is_none());
    let clock = s.all(".clock")[0];
    // The kit sets it before each picture, from what the system says.
    let unseen = |s: &mut Screen, ms: f64| {
        let (start, mut wakes) = (s.now, vec![]);
        while let Some(at) = s.window.ui.next_app_timer_due().filter(|at| *at < start + ms) {
            s.window.ui.set_occluded(true);
            s.frame_at(at.max(s.now + FRAME));
            wakes.push(s.now - start);
        }
        s.now = start + ms;
        wakes
    };
    s.window.ui.set_occluded(true);
    s.frame();
    // At its start it ordered a look for ten seconds later, whether it is known by then who can answer. The kit takes no
    // order back, so that one still comes.
    unseen(&mut s, 12_000.0);
    let before = s.window.ui.text_content(clock);
    std::thread::sleep(Duration::from_millis(2100));
    let wakes = unseen(&mut s, 60_000.0);
    assert_eq!(wakes, [0.0; 0], "wakes in a minute that nobody sees");
    assert_eq!(s.window.ui.text_content(clock), before);
    s.window.ui.set_occluded(false);
    s.frame();
    assert_ne!(s.window.ui.text_content(clock), before, "the first picture says an old time");
    let count = asked(&mut s, 5_000.0);
    assert!(count >= 4, "it does not go on: {count}");
}

#[test]
fn stop_is_one_press_and_the_box_keeps_the_keyboard() {
    let mut s = Screen::new();
    s.say("say Begun\nwait");
    s.until("it works", |s| s.says(".answer").contains("Begun"));
    let here = s.window.nova.here().unwrap();
    s.until("the button stops", |s| s.window.nova.desk.paper(here).stops);
    s.press(".send");
    s.until("it stopped", |s| !s.window.nova.desk.paper(here).stops);
    s.until("the note", |s| s.says(".talk-scroll").contains("Stopped after"));
    let row = s.says(".session");
    assert!(!row.contains("Error") && s.all(".session.wrong").is_empty(), "nothing went wrong: {row}");
    s.types("next");
    assert_eq!(s.window.nova.desk.paper(here).text, "next");
    s.press(".send");
    s.until("the next message", |s| s.all(".row-mine .bubble").len() == 2);
    s.run(600.0);
    let foot = |[_, y, _, h]: [f32; 4]| y + h;
    let air = s.rect(s.all(".row-mine .bubble")[1])[1] - foot(s.rect(s.all(".ended")[0]));
    // The line that says so has 6 under its letters, so that is 24 (decided 64).
    assert!((air - 18.0).abs() <= 1.0, "it stands {air} below what is over");
}

#[test]
fn closed_and_opened_again_everything_is_there() {
    let mut s = Screen::new();
    s.say("say The first talk");
    s.until("an answer", |s| s.says(".answer").contains("The first talk"));
    s.press("#new-tab");
    s.types("half a thought");
    let mut s = s.again();
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(here).text, "half a thought");
    assert_eq!(s.all(".tab").len(), 2);
    let first = s.all(".tab")[0];
    s.press_with(first, PointerButton::Primary);
    s.until("its words", |s| s.says(".answer").contains("The first talk"));
}

#[test]
fn a_sheet_opens_over_its_word_and_goes_with_escape_or_a_press_beside_it() {
    let mut s = Screen::new();
    s.say("say One line");
    s.until("an answer", |s| s.says(".answer").contains("One line") && !s.all(".model").is_empty());
    s.press(".model");
    s.run(200.0);
    let (sheet, word) = (s.one(".sheet"), s.one(".model"));
    let (sheet, word) = (s.window.ui.rect(sheet).raw(), s.window.ui.rect(word).raw());
    assert!(sheet.y + sheet.h <= word.y && sheet.h > 60.0, "{sheet:?} over {word:?}");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    assert!(s.all(".sheet").is_empty());
    s.types("on");
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(here).text, "on", "the box has the keyboard again");
    s.press(".model");
    s.run(200.0);
    s.press(".answer");
    s.run(300.0);
    assert!(s.all(".sheet").is_empty());
}

#[test]
fn two_panes_stand_side_by_side_and_close_one_by_one() {
    let mut s = Screen::new();
    s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
    assert_eq!(s.all(".pane").len(), 2);
    s.run(300.0);
    let [a, b] = [0, 1].map(|i| s.window.ui.rect(s.all(".pane")[i]).raw());
    assert_eq!((b.x - (a.x + a.w), a.y, a.h), (8.0, b.y, b.h), "8 px between them");
    s.types("in the second");
    let second = s.one(".pane.on .pane-head .shuts");
    s.press_with(second, PointerButton::Primary);
    assert_eq!(s.all(".pane").len(), 1);
}

#[test]
fn a_narrow_window_has_the_list_over_it_when_it_is_asked_for() {
    let mut s = Screen::new();
    s.say("say The first talk");
    s.until("an answer", |s| s.says(".answer").contains("The first talk"));
    s.press("#new-tab");
    s.window.ui.set_viewport(800.0, 700.0, 1.0);
    s.run(64.0);
    assert!(s.all(".session").is_empty(), "there is no room for it");
    let panes = s.one(".panes");
    assert_eq!(s.window.ui.rect(panes).raw().w, 784.0, "the panes have it");
    s.press("#fold");
    s.run(200.0);
    s.press(".session .what");
    s.run(300.0);
    assert!(s.all(".sheet").is_empty() && s.says(".answer").contains("The first talk"));
    s.window.ui.set_viewport(1200.0, 700.0, 1.0);
    s.run(64.0);
    assert_eq!(s.all(".session").len(), 1, "it is beside them again");
}

#[test]
fn a_new_tab_is_a_box_with_what_it_can_be_under_it_and_its_box_stands_still() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.until("the agents were looked for", |s| s.all(".agents-come").is_empty() && !s.all(".model").is_empty());
    let place = |s: &mut Screen| {
        let node = s.one(".fresh .box");
        s.rect(node)
    };
    let first = place(&mut s);
    assert_eq!([first[2], first[3]], [592.0, 88.0]);
    let kinds = s.all(".kind").into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it))).collect::<Vec<_>>();
    assert_eq!(kinds.iter().map(|it| &*it.0).collect::<Vec<_>>(), ["Page", "Terminal", "Canvas", "Project"]);
    for (name, [_, y, _, high]) in &kinds {
        assert_eq!(
            [*high, *y],
            [32.0, first[1] + first[3] + 8.0],
            "{name} is quiet and under the box, in one line with the others"
        );
    }
    // Also in the least window there is, where the last one stood alone in a second line.
    let wide = s.window.ui.viewport;
    s.window.ui.set_viewport(crate::stood::LEAST.w, 900.0, 1.0);
    s.run(200.0);
    let [x, _, w, _] = place(&mut s);
    let all: Vec<_> = s.all(".kind").into_iter().map(|it| s.rect(it)).collect();
    assert!(all.iter().all(|it| it[1] == all[0][1] && it[0] >= x && it[0] + it[2] <= x + w), "{all:?} under {x} {w}");
    s.window.ui.set_viewport(wide.w, wide.h, 1.0);
    s.run(200.0);
    // The box is for an agent already, and which one stands in it.
    s.press(".pane.on .model");
    s.run(200.0);
    assert_eq!(s.all(".models").len(), 1, "{}", s.text());
    s.key(Key::Escape, Modifiers::default());
    s.run(200.0);
    s.types("example.test");
    assert!(s.says(".goes.at").contains("example.test"), "it is a page: {}", s.text());
    assert_eq!(place(&mut s), first, "typing moves nothing");
    s.types(" is broken");
    assert!(s.says(".goes.at").starts_with("Ask "), "words are for an agent: {}", s.text());
    assert_eq!(place(&mut s), first, "typing moves nothing");
    assert!(s.all("[id^=computer-]").is_empty(), "there is only the one");
    s.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    s.window.nova.focus_box();
    s.run(64.0);
    s.types("example.test");
    s.key(Key::Enter, Modifiers::default());
    s.run(64.0);
    assert!(s.says(".page-address").starts_with("example.test"), "{}", s.text());
}

#[test]
fn find_without_words_has_what_was_used_last_first() {
    let mut s = Screen::new();
    for says in ["say One is here", "say Two is here"] {
        s.press("#new-tab");
        s.say(says);
        s.until("an answer", |s| s.says(".answer") == says[4..]);
        s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    }
    s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(200.0);
    // One is in the second. So the key and Enter lead back and forth between two.
    for (there, answer) in [("One is here", "One is here"), ("Two is here", "Two is here")] {
        assert_eq!(s.each(".hit .more"), [there]);
        s.key(Key::Enter, Modifiers::default());
        s.run(300.0);
        assert_eq!(s.says(".pane.on .answer"), answer);
        s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
        s.run(200.0);
    }
}

#[test]
fn find_brings_a_thread_by_a_word_of_it_and_does_what_a_key_does() {
    let mut s = Screen::new();
    s.say("say The first talk");
    s.until("an answer", |s| s.says(".answer").contains("The first talk"));
    s.press("#new-tab");
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    s.key(Key::Char('k'), ctrl);
    s.types("first");
    s.until("it is found", |s| s.says(".hit .has").contains("first"));
    s.until("what it said last, under its name", |s| s.says(".hit.on .more") == "The first talk");
    assert_eq!(s.says(".hit.on .name"), s.says(".session .name"));
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert!(s.all(".find").is_empty() && s.says(".answer").contains("The first talk"));
    s.press("#find");
    s.types("split");
    assert_eq!(s.says(".hit.on .name"), "New session beside");
    s.key(Key::Down, Modifiers::default());
    assert_eq!(s.says(".hit.on .name"), "New session below");
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(s.all(".pane").len(), 2);
    // Nothing is left of it, and the words go into the box again.
    s.key(Key::Char('k'), ctrl);
    s.run(200.0);
    assert_eq!(s.each(".find h3"), ["Last used", "Do"]);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.types("on");
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(here).text, "on");
}

/// Words that wait stand last in the talk, and the answer before them still comes.
#[test]
fn the_line_says_that_it_writes_while_more_words_wait() {
    let mut s = Screen::new();
    s.say("stream 4");
    s.until("it writes", |s| s.says(".talk-says") == "Writing the answer");
    s.say("say Two");
    s.until("they stand there", |s| s.text().contains("say Two"));
    let here = s.window.nova.here().unwrap();
    let (mut seen, mut looks) = (vec![], 0);
    for _ in 0..40 {
        s.run(50.0);
        std::thread::sleep(Duration::from_millis(25));
        // A computer with much to do makes the pauses longer, and then the answer may be over before the last look.
        if !s.window.nova.desk.paper(here).works {
            break;
        }
        looks += 1;
        let says = s.says(".talk-says");
        if seen.last() != Some(&says) {
            seen.push(says);
        }
    }
    assert_eq!((seen, looks > 9), (vec!["Writing the answer".to_owned()], true), "{looks} looks");
}

/// The program sends them in jerks, with up to 190 ms of nothing between two pieces, and three do it at the same time.
#[test]
fn words_come_evenly_with_three_sessions_at_work() {
    // A table is one once its first row is whole (`closed` in nova-desk), so these are there together. Until 28 December they
    // counted as words that came at once, and with a cell of the next row there were too many.
    const TABLE: &str = "PartBeforeAfterreader4.2 ms0.3 ms";
    let mut s = Screen::new();
    for i in 0..3 {
        if i > 0 {
            s.press("#new-tab");
        }
        s.say("stream 12");
    }
    s.until("words stream", |s| s.says(".answer").contains("are three parts to look at"));
    assert_eq!(s.all(".session.busy .name").len(), 3, "all three are at work");
    let (from, began) = (Instant::now(), s.now);
    let (mut last, mut came, mut most, mut since, mut gap) =
        (s.says(".answer"), 0, (0, String::new()), Instant::now(), Duration::ZERO);
    let mut drawn = Instant::now();
    while from.elapsed() < Duration::from_secs(3) {
        let late = std::mem::replace(&mut drawn, Instant::now()).elapsed();
        // Here the clock of the window is the real one.
        s.now = (began + from.elapsed().as_secs_f64() * 1000.0 - FRAME).max(s.now - FRAME);
        s.frame();
        let now = s.says(".answer");
        if now.len() != last.len() {
            came += 1;
            // A busy computer holds up a picture, and the next one has to catch up.
            let same = now.bytes().zip(last.bytes()).take_while(|(a, b)| a == b).count();
            let table = if now.as_bytes()[same..].starts_with(TABLE.as_bytes()) { TABLE.len() } else { 0 };
            let letters = now.len().abs_diff(last.len()).saturating_sub(table);
            if late < Duration::from_millis(40) && letters > most.0 {
                let at = format!("{late:?} late, {:?} after the last, at {same} of {}", since.elapsed(), now.len());
                let end: String = String::from_utf8_lossy(&now.as_bytes()[same..]).chars().take(120).collect();
                most = (letters, format!("{at}: {end:?}"));
            }
            gap = gap.max(since.elapsed());
            (since, last) = (Instant::now(), now);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let (most, which) = most;
    println!("words in {came} pictures, at most {most} letters ({which}), {gap:?} without any");
    assert!(came > 20, "words in {came} pictures");
    // A piece has up to 47 letters.
    assert!(most < 40, "{most} letters at once: {which}");
}

#[test]
fn a_session_gets_another_name_and_goes_for_good_with_a_second_press() {
    let mut s = Screen::new();
    s.say("say Done with it");
    s.until("an answer", |s| s.says(".answer").contains("Done with it"));
    let menu = |s: &mut Screen, choose: &str| {
        let line = s.one(".session .what");
        s.press_with(line, PointerButton::Secondary);
        s.choose(choose);
    };
    menu(&mut s, "Rename");
    s.types("The parser");
    s.key(Key::Enter, Modifiers::default());
    s.until("its name", |s| s.says(".session .name") == "The parser");
    s.types("on");
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(here).text, "on", "the box has the keyboard again");
    menu(&mut s, "Rename");
    s.types("Another");
    s.key(Key::Escape, Modifiers::default());
    assert_eq!(s.says(".session .name"), "The parser", "it keeps its name");
    menu(&mut s, "Delete");
    s.run(200.0);
    s.press("#delete-no");
    s.run(200.0);
    assert_eq!(s.all(".session").len(), 1);
    menu(&mut s, "Delete");
    s.run(200.0);
    s.press("#delete-yes");
    s.until("it is gone", |s| s.all(".list .session").is_empty());
}

/// A session that said this and rests.
fn rested(s: &mut Screen, words: &str) {
    s.press("#new-tab");
    s.say(&format!("say {words}"));
    s.until("an answer", |s| s.says(".answer").contains(words));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
}

fn right(s: &mut Screen, what: &str, choose: &str) {
    let line = s.one(what);
    s.press_with(line, PointerButton::Secondary);
    s.choose(choose);
    s.run(200.0);
}

fn names(s: &Screen) -> Vec<String> {
    s.all(".session .name").into_iter().map(|it| s.window.ui.text_content(it)).collect()
}

#[test]
fn a_group_of_ones_own_is_made_filled_named_and_taken_away() {
    let mut s = Screen::new();
    rested(&mut s, "Done with it");
    s.press("#list-more");
    s.choose("New group");
    s.types("Launch");
    s.key(Key::Enter, Modifiers::default());
    s.until("its name", |s| s.says(".group .fades") == "Launch");
    right(&mut s, "[id^=\"side-\"]", "Put in a group");
    s.choose("Launch");
    s.until("it is in it", |s| s.all("[id^=\"in-\"]").len() == 1 && s.all("[id^=\"side-\"]").is_empty());
    s.press(".group");
    s.run(400.0);
    assert!(s.all(".list .session").is_empty() && s.says(".group").contains('1'), "folded it says how many");
    right(&mut s, ".group", "Rename");
    s.types("Release");
    s.key(Key::Enter, Modifiers::default());
    s.until("its other name", |s| s.says(".group").contains("Release"));
    right(&mut s, ".group", "Remove the group, keep its sessions");
    s.until("it is in Default again", |s| s.all(".group").is_empty() && s.all("[id^=\"side-\"]").len() == 1);
}

#[test]
fn a_session_on_a_replaced_computer_can_drop_its_pending_changes() {
    use nova_model::{Down, Host, HostId, Kind, PROTOCOL, Row, StartId, Thing, ThingId, Workspace, WorkspaceId};
    let mut s = Screen::new();
    let (id, space) = (ThingId::new(), WorkspaceId::new());
    let hello = || Down::Welcome {
        protocol: PROTOCOL,
        host: Host {
            id: HostId::new(),
            name: "Studio".into(),
            system: "macos".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        },
        start: StartId::new(),
        nova: ThingId::new(),
    };
    s.window.nova.act(|d| {
        d.link("other");
        d.hear("other", hello());
        let mut thread = Thing::new(id, space, Kind::Thread { pick: None }, "Review".into(), 1);
        thread.rev = 1;
        let mut project = Workspace::new(space, "Shop".into(), None, 1);
        project.rev = 1;
        let rows = vec![Row::Workspace(project), Row::Thing(thread)];
        d.hear("other", Down::Rows { rev: 1, rows, anew: true });
        d.hear("other", Down::Bye { words: String::new() });
        d.hear("other", hello());
        d.rename(id, "Check invoices");
    });
    s.until("the waiting name", |s| names(s).iter().any(|name| name.contains("Check invoices")));
    let line = s.one(".session .what");
    s.press_with(line, PointerButton::Secondary);
    s.run(300.0);
    // Not at 900: the list folds away there, and its menu with it.
    s.shots("read", &[(1440.0, 900.0)], 500.0);
    s.choose("Forget what was not sent");
    s.until("the original name", |s| names(s).iter().any(|name| name.contains("Review")));
}

#[test]
fn what_is_pinned_stands_on_top_and_stays_there() {
    let mut s = Screen::new();
    rested(&mut s, "The first");
    rested(&mut s, "The second");
    s.until("both", |s| names(s).len() == 2);
    assert!(names(&s)[0].contains("second"), "what was used last: {:?}", names(&s));
    right(&mut s, ".line:last-child .what", "Pin on top");
    s.until("it is on top", |s| names(s)[0].contains("first"));
    assert_eq!(s.says(".pins"), "Pinned", "and says so");
    let pin = s.all(".session .pin")[0];
    s.press_with(pin, PointerButton::Primary);
    s.until("the pin is out", |s| s.all(".pins").is_empty());
    // Where it was begun, at once: what the person does themselves waits for no pointer (decided 88).
    assert!(names(&s)[0].contains("second"), "{:?}", names(&s));
    // The keyboard is on the pin now. What can be done goes with the pointer all the same.
    let shows = |s: &Screen, what: &str| {
        let node = s.one(&format!(".session:has(:focus) {what}"));
        s.window.ui.node(node).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0)
    };
    let (x, y) = s.middle(s.one(".pane.on textarea"));
    s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: Modifiers::default() });
    s.run(300.0);
    assert_eq!((shows(&s, ".can"), shows(&s, ".end")), (0.0, 1.0), "one lies over the other");
}

#[test]
fn a_session_gets_another_name_with_two_presses_or_f2_and_its_tab_has_the_same_menu() {
    let mut s = Screen::new();
    rested(&mut s, "Done with it");
    let line = s.one(".session .what");
    s.press_with(line, PointerButton::Primary);
    let ((x, y), pointer, mods) = (s.middle(line), Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerDown { x, y, button: PointerButton::Primary, clicks: 2, pointer, mods });
    s.does(InputEvent::PointerUp { x, y, button: PointerButton::Primary, pointer, mods });
    s.run(48.0);
    s.types("First of all");
    s.key(Key::Enter, Modifiers::default());
    s.until("its name", |s| names(s) == ["First of all"]);
    // Also when the list is folded together.
    s.press("#default");
    s.run(400.0);
    assert!(s.all(".session").is_empty());
    s.key(Key::F(2), Modifiers::default());
    s.types("Second");
    s.key(Key::Enter, Modifiers::default());
    s.until("its other name", |s| names(s) == ["Second"]);
    right(&mut s, ".tab.on", "Pin on top");
    s.until("it is pinned", |s| s.says(".pins") == "Pinned");
}

#[test]
fn what_stands_beside_another_gets_its_name_over_its_pane() {
    let mut s = Screen::new();
    rested(&mut s, "Done with it");
    s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
    s.say("say The second one");
    s.until("an answer", |s| s.says(".pane.on .answer").contains("The second one"));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    s.key(Key::F(2), Modifiers::default());
    s.types("A shorter headline");
    s.key(Key::Enter, Modifiers::default());
    s.until("its name", |s| s.says(".pane.on h2") == "A shorter headline");
    let here = s.window.nova.here().unwrap();
    assert!(!s.says(".pane.on .talk").contains("headline"), "nobody was told: {}", s.says(".pane.on .talk"));
    s.types("on");
    assert_eq!(s.window.nova.desk.paper(here).text, "on");
}

#[test]
fn a_session_says_as_much_as_one_wants() {
    let mut s = Screen::new();
    rested(&mut s, "Done with it");
    s.press("#new-tab");
    let folder = tempfile::tempdir().unwrap();
    crate::talk::projects::of(&mut s.window.nova, folder.path());
    s.run(64.0);
    s.works_in(&folder.path().file_name().unwrap().to_string_lossy());
    s.say("say In a project");
    s.until("its answer", |s| s.says(".answer").contains("In a project"));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    let looks = |s: &mut Screen, says: &str| {
        let line = s.all(".session").into_iter().find(|it| s.window.ui.text_content(*it).contains(says)).unwrap();
        let high = s.window.ui.rect(line).raw().h;
        let count = |what: &str| s.window.ui.query_all_in(line, what).unwrap().len();
        (high, count(".works-in"))
    };
    let both = |s: &mut Screen| (looks(s, "Say In a project"), looks(s, "Say Done with it"));
    // Two lines are chosen, and one that rests has both.
    assert_eq!(both(&mut s), ((58.0, 1), (58.0, 1)));
    assert!(!s.says(".left").contains("No project"), "{}", s.says(".left"));
    // How much a line says is chosen in Settings, and no more in the menu of the list as well.
    for (choose, placed, nowhere) in [("1", (36.0, 0), (36.0, 0)), ("3", (76.0, 2), (76.0, 2))] {
        s.window.nova.act(|d| d.set("lines", choose));
        s.run(400.0);
        assert_eq!(both(&mut s), (placed, nowhere), "{choose}");
    }
}

#[test]
fn what_else_a_pane_can_do_is_under_its_three_dots() {
    let mut s = Screen::new();
    s.say("say Done with it");
    s.until("an answer", |s| s.says(".answer").contains("Done with it"));
    let choose = |s: &mut Screen, says: &str| {
        s.press(".pane:first-child .pane-head [title=\"More\"]");
        s.choose(says);
        s.run(200.0);
    };
    choose(&mut s, "New session below");
    let [a, b] = [0, 1].map(|i| s.window.ui.rect(s.all(".pane")[i]).raw());
    assert!(b.y > a.y && a.x == b.x, "one over the other: {a:?} {b:?}");
    choose(&mut s, "Fill the room");
    assert_eq!(s.all(".pane").len(), 1);
    choose(&mut s, "Back to its place");
    assert_eq!(s.all(".pane").len(), 2);
    choose(&mut s, "Settle");
    s.until("it is settled", |s| s.all(".list .session").is_empty());
}

fn talk_with_changes() -> Screen {
    let mut s = Screen::new();
    rested(&mut s, "The price changed.");
    let talk = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act(|d| d.open_tool(talk, nova_desk::Opens::Changes));
    s.run(400.0);
    s.press(&format!("#pane-{talk} .field"));
    assert_eq!(s.all(".pane").len(), 2);
    assert_eq!(s.all(".pane.on .side-turns.on").len(), 1);
    s
}

fn show_waiting_side(s: &mut Screen, name: &str) {
    let tab = s.window.nova.desk.tab().unwrap();
    let side = tab.tooled_panes()[0];
    let tools = tab.tools(side).to_vec();
    assert_eq!(s.window.nova.desk.aside(tab.at), Some(nova_desk::Aside::Shown));
    assert!(s.all(".tool").is_empty());
    s.still(&format!("{name}-before"));
    s.press(".pane.on .side-turns[title=\"Show the side\"]");
    s.run(400.0);
    s.still(&format!("{name}-after"));
    let tab = s.window.nova.desk.tab().unwrap();
    assert_eq!(tab.full, None, "{name}");
    assert_eq!(tab.tools(side), tools.as_slice());
    assert_eq!(s.all(&format!("#pane-{side} .tool.on")).len(), 1, "{name}");
}

fn pane_menu(s: &mut Screen, line: &str) {
    s.press(".pane.on .pane-head [title=More]");
    s.choose(line);
    s.run(400.0);
}

fn show_from_fill(wide: f32) {
    let mut s = talk_with_changes();
    // Hiding the side deliberately and bringing it back leaves the talk in front.
    s.press(".side-turns");
    s.run(400.0);
    assert!(s.all(".tool").is_empty());
    s.press(".side-turns");
    s.run(400.0);
    assert_eq!(s.all(".tool.on").len(), 1);
    pane_menu(&mut s, "Fill the room");
    s.window.ui.set_viewport(wide, 900.0, 1.0);
    s.run(400.0);
    assert!(s.window.nova.large());
    show_waiting_side(&mut s, &format!("side-filled-{wide}"));
}

#[test]
fn show_the_side_beside_a_filled_talk() {
    show_from_fill(1440.0);
}

#[test]
fn show_the_side_over_a_filled_talk() {
    show_from_fill(899.0);
}

fn two_order_talks(below: bool) -> Screen {
    let mut s = Screen::new();
    rested(&mut s, "The first order.");
    s.key(Key::Char('d'), Modifiers { primary: true, shift: below, ..Modifiers::default() });
    s.say("say The second order.");
    s.until("both talks", |s| s.all(".answer").len() == 2 && s.window.nova.desk.running().is_empty());
    s.run(400.0);
    s
}

#[test]
fn showing_changes_keeps_typing_in_the_talk_when_every_pane_fits() {
    fn check(s: &mut Screen, panes: usize) {
        let talk = s.window.nova.desk.tab().unwrap().at;
        let field = format!("#pane-{talk} .field");
        let button = format!("#pane-{talk} .side-turns");
        assert_eq!(s.all(".pane").len(), panes);
        s.press(&format!("{button}.on"));
        s.run(400.0);
        assert_eq!(s.all(".pane").len(), panes - 1);
        assert!(s.all(".ch-page").is_empty());
        assert_eq!(s.window.ui.focused(), Some(s.one(&field)));

        s.press(&format!("{button}[title=\"Show the side\"]"));
        s.run(400.0);
        assert_eq!(s.all(".pane").len(), panes);
        assert_eq!(s.all(".ch-page").len(), 1);
        let focused = s.window.ui.focused() == Some(s.one(&field));
        s.types("Next order");
        s.shot(&format!("show-side-{panes}"));
        assert_eq!((focused, s.typed(&field)), (true, "Next order"), "{panes} panes");
    }

    check(&mut talk_with_changes(), 2);
    let mut s = two_order_talks(false);
    let talk = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act(|d| d.open_tool(talk, nova_desk::Opens::Changes));
    s.run(400.0);
    s.press(&format!("#pane-{talk} .field"));
    check(&mut s, 3);
}

#[test]
fn show_the_side_when_only_two_of_three_panes_fit() {
    let mut s = two_order_talks(false);
    // An empty side goes before either talk, even with the keyboard in its owner.
    let talk = s.window.nova.desk.tab().unwrap().at;
    s.press(".pane.on .side-turns");
    s.run(400.0);
    assert_eq!(s.all(".pane").len(), 3);
    s.press(&format!("#pane-{talk} .field"));
    s.window.ui.set_viewport(900.0, 900.0, 1.0);
    s.run(400.0);
    assert_eq!(s.all(".answer").len(), 2);
    show_waiting_side(&mut s, "side-behind");
}

#[test]
fn leaving_fill_from_the_menu_returns_the_keyboard_to_the_talk() {
    let mut s = talk_with_changes();
    let shortcut = Modifiers { primary: true, shift: true, ..Modifiers::default() };
    let focused = |s: &Screen| s.window.ui.focused() == Some(s.one(".pane.on .field"));
    for full in [true, false] {
        s.key(Key::Enter, shortcut);
        s.run(400.0);
        assert_eq!(s.window.nova.large(), full);
        assert!(focused(&s));
    }
    pane_menu(&mut s, "Fill the room");
    assert!(s.window.nova.large());
    let filled = focused(&s);
    s.still("fill-focus-before");
    pane_menu(&mut s, "Back to its place");
    let restored = focused(&s);
    s.types("Next order");
    s.still("fill-focus-after");
    assert_eq!(s.all(".pane").len(), 2);
    assert_eq!((filled, restored), (true, true), "focus on entering and leaving");
    assert_eq!(s.typed(".pane.on .field"), "Next order");
}

#[test]
fn the_lower_pane_menu_stays_inside_when_it_opens_upwards_at_zoom() {
    let mut s = two_order_talks(true);
    s.window.nova.act(|d| d.show_size(150));
    s.window.ui.set_viewport(1440.0, 1350.0, 1.0);
    s.run(400.0);
    let more = ".pane.on .pane-head [title=More]";
    let [left, top, _, height] = s.rect(s.one(more));
    // The same button is visible both times. Only the bottom of the window moves off screen.
    let mut open = |hangs, name: &str| {
        s.window.nova.my::<crate::float::Hangs>().1 = hangs;
        s.press(more);
        s.run(400.0);
        s.still(name);
        let rect = s.rect(s.one(".pop"));
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        rect
    };
    let down = open(0.0, "zoom-more-down");
    let up = open(450.0, "zoom-more-up");
    let [x, y, w, h] = up;
    assert!(top + height < 900.0 && left + w > 1440.0, "button at {left}, {top}");
    assert!(down[1] >= top + height && down[0] + down[2] <= 1440.0, "down {down:?}, up {up:?}");
    assert!(x >= 0.0 && x + w <= 1440.0 && y >= 0.0 && y + h <= top, "down {down:?}, up {up:?}, top {top}");
    assert!((top - y - h - 4.0 * 1.5).abs() < 1.0, "gap at 150%: {}", top - y - h);
}

#[test]
fn who_asks_has_the_question_in_the_place_of_its_picture_and_the_inbox_says_how_many() {
    let mut s = Screen::new();
    s.asks_first();
    s.say("ask rm -r old");
    s.until("a question", |s| !s.all(".question").is_empty());
    s.until("the list says it", |s| !s.all(".session.asks .stands .ico").is_empty());
    // The head says it, folded or open: in a long list its line can be out of sight (decided 88).
    assert_eq!(s.says(".first-head"), "Default1 needs you");
    s.press("#default");
    s.run(400.0);
    assert_eq!(s.says(".first-head"), "Default1 needs you", "folded nothing else would");
    s.press("#default");
    s.run(400.0);
    let rect = |s: &mut Screen, what: &str| {
        let node = s.one(what);
        s.window.ui.rect(node).raw()
    };
    let middle = |s: &mut Screen, what: &str| {
        let r = rect(s, what);
        r.y + r.h / 2.0
    };
    let theirs: &[_] = if cfg!(target_os = "macos") { &[] } else { &["#minimize", "#close"] };
    let all: Vec<_> = ["#find", ".tab", "#new-tab"].iter().chain(theirs).map(|what| middle(&mut s, what)).collect();
    assert!(all.iter().all(|it| (it - all[0]).abs() <= 0.5), "the top bar has one middle: {all:?}");
    // The number is on the shoulder of its picture, which stays in the middle of its place.
    let (place, picture) = (rect(&mut s, "#control"), rect(&mut s, "#control .ico"));
    assert!((place.x + place.w / 2.0 - picture.x - picture.w / 2.0).abs() <= 0.5, "{place:?} {picture:?}");
    let many = rect(&mut s, "#control .many");
    assert!(many.x > picture.x + picture.w / 2.0 && many.y < picture.y, "{many:?} on {picture:?}");
    // On its tab it stands where the picture was, as large as that. At its line in the list the word says it alone.
    let sign = rect(&mut s, ".tab .mark .needs .ico");
    assert_eq!((sign.w, sign.h), (16.0, 16.0));
    assert!(s.all(".session .needs").is_empty());
    assert!(s.all(".tab .rests").is_empty());
    assert_eq!(s.says("#control"), "1");
}

/// The line between sessions and pages is the only one. Everything else is apart by tone and by air.
#[test]
fn there_is_one_line_in_the_window_and_no_other() {
    // The rim of the box, half a point, the ring that is the sign of one that waits, the edge in the colour of the page
    // that keeps what one pulls over two pictures visible on a white one, an empty box to tick: filled it looks switched off, and the ring round the chosen dot of the
    // chart, which is a mark of the drawing. So is the dark round the mark in a limit: it is seen on what is full and on what is not.
    // The edge of a switch that is off is as that of the empty box: a lighter ground looks switched on.
    // A ribbon is a picture, and in the drawing that was chosen it has an edge inside: on Ultra black its ground is nearly that of the sheet.
    let may = [
        "1.5px solid var(--send)",
        "var(--box-rim)",
        "var(--ask)",
        "var(--twig)",
        "0 0 0 1px var(--page)",
        "0 0 0 1px var(--on-white)",
        "inset 0 0 0 1.5px var(--words3)",
        "inset 0 0 0 1px var(--gauge-line)",
    ];
    let look = ("look.css", include_str!("look.css"));
    let mut bad = vec![];
    for (area, sheet) in crate::areas::sheets().map(|it| (it.name, it.css)).chain([look]) {
        let rules = sheet.split("*/").map(|part| part.split("/*").next().unwrap_or("")).collect::<String>();
        for (head, body) in rules.split('}').filter_map(|rule| rule.rsplit_once('{')) {
            for one in body.split(';').filter_map(|it| it.split_once(':').map(|(name, is)| (name.trim(), is.trim()))) {
                let line = match one {
                    ("border-radius" | "border-collapse", _) => false,
                    (name, is) if name.starts_with("border") => !is.starts_with('0') && is != "none",
                    ("box-shadow", is) => {
                        is.split(", ").any(|it| it.trim_start_matches("inset ").starts_with("0 0 0 "))
                    }
                    _ => false,
                };
                if line && !may.iter().any(|it| one.1.contains(it)) {
                    bad.push(format!("{area}: {} {{ {}: {} }}", head.trim(), one.0, one.1));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The words between the quotes of a piece of Rust, without its comments, and what stands before and behind each.
fn quoted(code: &str) -> Vec<(&str, &str, &str)> {
    let (mut all, mut at) = (vec![], 0);
    while let Some(from) = code[at..].find(['"', '/', '\'']).map(|it| at + it) {
        let rest = &code[from..];
        at = if rest.starts_with("//") {
            from + rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with("'\"'") || rest.starts_with("'\\") {
            from + 2 + rest[2..].find('\'').unwrap_or(0) + 1
        } else if let Some(inner) = rest.strip_prefix('"') {
            let hashes = code[..from].len() - code[..from].trim_end_matches('#').len();
            let raw = code[..from - hashes].ends_with('r');
            let end = if raw {
                inner.find(&format!("\"{}", "#".repeat(hashes))).unwrap()
            } else {
                let mut skip = false;
                inner
                    .find(|c| {
                        let ends = c == '"' && !skip;
                        skip = c == '\\' && !skip;
                        ends
                    })
                    .unwrap()
            };
            all.push((&code[..from], &rest[1..=end], &rest[end + 2..]));
            from + end + 2
        } else {
            from + 1
        };
    }
    all
}

/// Where the word stands that a session was called by once. What is only code has no spaces and is a key or a path.
fn threads_in(file: &str, text: &str) -> Vec<String> {
    let has = |words: &str| {
        let (mut deep, mut plain) = (0, String::new());
        for c in words.chars() {
            deep += i32::from(c == '{');
            plain.push(if deep > 0 { '.' } else { c });
            deep -= i32::from(c == '}' && deep > 0);
        }
        let plain = plain.replace("main thread", "").replace("thread.md", "");
        plain
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|it| matches!(it.to_lowercase().as_str(), "thread" | "threads"))
    };
    let code = |it: &(&str, &str, &str)| {
        let key = it.2.trim_start().starts_with([':', ']']) || it.0.ends_with(['[', '=']) || it.1.contains('/');
        !it.1.contains(' ') && key || it.0.trim_end().ends_with("reason =")
    };
    match file.rsplit('.').next().unwrap() {
        "rs" => quoted(text).into_iter().filter(|it| has(it.1) && !code(it)).map(|it| it.1.into()).collect(),
        "md" => text.lines().filter(|it| has(it)).map(Into::into).collect(),
        // Names of fields have no space.
        _ => text
            .lines()
            .flat_map(|line| {
                line.replace("\\\"", "'").split('"').skip(1).step_by(2).map(String::from).collect::<Vec<_>>()
            })
            .filter(|it| it.contains(' ') && has(it))
            .collect(),
    }
}

/// One thing has one name. In the code, in the protocol and in the store it is still a thread.
#[test]
fn a_session_is_called_a_session_wherever_a_person_reads_it() {
    for (file, planted) in [
        ("a.rs", r##"let a = '"'; many(n, "thread", "x"); // "a thread""##),
        ("a.rs", r##"no("This \"thread\" is gone.")"##),
        ("a.rs", r##"x(r#"Threads, "all""#)"##),
        ("a.md", "Name threads as links"),
        ("a.json", r#""description": "Read a thread""#),
        ("a.mjs", r#"node("p", thread.name, "Say it in a thread")"#),
    ] {
        assert_eq!(threads_in(file, planted).len(), 1, "{planted}");
    }
    let code = r##"json!({"thread": 1, "threads":2}); it["thread"]; "mutation($a: ID!) { b { thread { id } } }"; "The main thread"; f("{thread} is")"##;
    assert_eq!(threads_in("a.rs", code), Vec::<String>::new());
    let window = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut folders = vec![window.join("src")];
    for it in std::fs::read_dir(window.join("../crates")).unwrap() {
        let it = it.unwrap().path();
        // It plays the whole program for tests, and nobody else reads what it says.
        if !it.ends_with("nova-play") {
            folders.extend(["src", "web"].map(|part| it.join(part)).into_iter().filter(|it| it.is_dir()));
        }
    }
    let (mut read, mut bad) = (0, vec![]);
    while let Some(folder) = folders.pop() {
        for it in std::fs::read_dir(folder).unwrap() {
            let path = it.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            // `steps.rs` is a measurement of the store, and it is only there for tests.
            let tests = name.contains("tests") || name == "steps.rs" || name == "README.md";
            if path.is_dir() && !tests {
                folders.push(path);
                continue;
            }
            if tests || !["rs", "md", "json", "mjs", "html"].contains(&name.rsplit('.').next().unwrap()) {
                continue;
            }
            read += 1;
            // Those that take over the old name of one that nobody wrote in.
            let old = if name == "thing.rs" {
                &["New thread"][..]
            } else if path.ends_with("find/mod.rs") || path.ends_with("nova-model/src/used.rs") {
                // What others call it is read there, and said in a word of ours.
                &["thread", "threads"][..]
            } else if path.ends_with("nova-desk/src/does.rs") {
                // Only the search reads it: whoever still types the old word finds a new session.
                &["new session chat agent page browser thread"][..]
            } else if path.ends_with("nova-desk/src/command.rs") {
                // What the programs of others are given is read there, and nothing of it is said.
                &["--test-threads", "--threads", "cargo +nightly test -p till adds -- --nocapture --test-threads=1"][..]
            } else if path.ends_with("nova-host/src/tools/meant.rs") {
                // What the person typed is read there, also with the old word, and nothing of it is said.
                &["thread", "threads", "ASK THE ARCHITECTURE THREAD OF Q3!"][..]
            } else if path.ends_with("nova-road/src/picture.rs") {
                // The name of a part of the page on the phone, between its two programs.
                &["threads"][..]
            } else {
                &[]
            };
            let all = threads_in(&name, &std::fs::read_to_string(&path).unwrap());
            bad.extend(
                all.into_iter().filter(|it| !old.contains(&&**it)).map(|it| format!("{}: {it}", path.display())),
            );
        }
    }
    assert!(read > 200, "{read} files were read");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// What one reads in a day with several sessions, and where it was cut, stood apart or touched its neighbour.
#[test]
fn names_have_their_room_where_there_is_room() {
    let mut s = Screen::new();
    s.asks_first();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let begin = |s: &mut Screen, words: &str| {
        s.say(words);
        s.until("it asks", |s| !s.all(".question").is_empty());
    };
    begin(
        &mut s,
        "called Refund rules for gifts\nchoose Who gets the money back when a gift is returned? The giver: as the bank wants it, Who returns it: as a voucher, Nobody",
    );
    s.run(300.0);
    let (pill, key) = (s.all(".act.pill")[0], s.all(".act.pill kbd")[0]);
    let words = s.window.ui.children(pill)[0];
    let ([x, ..], [kx, _, kw, _], [wx, ..]) = (s.rect(pill), s.rect(key), s.rect(words));
    assert_eq!((kx - x, wx - kx - kw), (10.0, 10.0), "the number is a key before what it answers");
    let there: Vec<_> = s.all(".act.pill").into_iter().map(|it| s.rect(it)[3]).collect();
    s.press("#new-tab");
    begin(&mut s, "called Clear out old builds\nask rm -r builds");
    s.press("#new-tab");
    s.run(300.0);
    let cut =
        |s: &Screen, what: &str| s.all(what).into_iter().map(|it| s.window.ui.max_scroll(it).x).fold(0.0, f32::max);
    assert!(s.all(".goes-second").len() == 2 && cut(&s, ".goes-second") < 1.0, "{:?}", s.each(".goes-second"));
    s.press("#control");
    s.run(300.0);
    let who = s.each(".mail-waits .mail-who");
    assert!(who.iter().any(|it| it.contains("old builds")) && cut(&s, ".mail-who") < 1.0, "{who:?}");
    s.key(Key::Enter, Modifiers::default());
    s.run(400.0);
    let ([_, y, _, h], [x, dy, w, dh]) = (s.rect(s.one(".need-own")), s.rect(s.one(".need-dots")));
    let acts = s.rect(s.one(".need-answers"));
    assert!(
        (dy + dh / 2.0 - y - h / 2.0).abs() < 1.0 && (x + w - acts[0] - acts[2]).abs() < 1.0,
        "the dots stand at the end of the field and not in a row of their own"
    );
    let field = s.rect(s.one(".need-own"));
    assert_eq!((field[0], field[2]), (acts[0], acts[2]), "which is as wide as the answers");
    // One question looks the same in both places.
    let here = s.all(".need-answer");
    let (key, words) = (s.part(here[0], "kbd"), s.part(here[0], ".need-answer-words > span"));
    let ([x, ..], [kx, _, kw, _], [wx, ..]) = (s.rect(here[0]), s.rect(key), s.rect(words));
    assert_eq!((kx - x, wx - kx - kw), (10.0, 10.0), "its number, too");
    let here: Vec<_> = here.into_iter().map(|it| s.rect(it)[3]).collect();
    assert_eq!(here, there, "as high as in the session, with what it means in the same line");
}

/// The sign of "Sent" was black on black: its drawing did not say that it takes the colour of the words beside it.
#[test]
fn each_drawing_takes_the_colour_of_its_words() {
    // The hand of an agent has colours of its own, and those of a service get theirs in `build.rs`.
    let own = ["services", "hand.svg"];
    let (mut left, mut seen, mut black) =
        (vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("icons")], 0, vec![]);
    while let Some(it) = left.pop() {
        if own.contains(&&*it.file_name().unwrap().to_string_lossy()) {
            continue;
        }
        if it.is_dir() {
            left.extend(it.read_dir().unwrap().map(|it| it.unwrap().path()));
        } else if it.extension().is_some_and(|it| it == "svg") {
            seen += 1;
            // Without a word about it a shape has the colour of what it is in, and in nothing it is black.
            let (drawing, mut fills) = (std::fs::read_to_string(&it).unwrap(), vec![String::new()]);
            for tag in drawing.split('<').skip(1).filter_map(|it| Some(it.split_once('>')?.0)) {
                let name = tag.split(|c: char| c.is_whitespace() || c == '/').next().unwrap();
                if tag.starts_with('/') {
                    fills.pop();
                } else if !tag.starts_with(['?', '!']) {
                    let says = tag.split_once(" fill=\"").and_then(|it| it.1.split_once('"')).map(|it| it.0.to_owned());
                    let fill = says.unwrap_or_else(|| fills.last().unwrap().clone());
                    let shape = ["path", "circle", "ellipse", "rect", "line", "polyline", "polygon"].contains(&name);
                    if shape && !["currentColor", "none"].contains(&&*fill) {
                        black.push(it.clone());
                    }
                    if !tag.ends_with('/') {
                        fills.push(fill);
                    }
                }
            }
        }
    }
    assert!(seen > 80 && black.is_empty(), "{seen} seen, and black for ever: {black:?}");
}

/// The card of a number at the foot had no ground once its glass had another name: the words lay bare on the talk.
#[test]
fn every_value_that_a_sheet_asks_for_is_set() {
    let sheets = crate::areas::sheets()
        .map(|it| it.css)
        .chain([include_str!("look.css"), include_str!("tokens.css")])
        .collect::<String>();
    let (mut rooms, mut code) =
        (vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))], String::new());
    while let Some(room) = rooms.pop() {
        for it in std::fs::read_dir(room).unwrap().map(|it| it.unwrap().path()) {
            if it.is_dir() {
                rooms.push(it);
            } else if it.extension().is_some_and(|it| it == "rs") {
                code += &std::fs::read_to_string(it).unwrap();
            }
        }
    }
    // One with a second value may be missing.
    let asked: std::collections::BTreeSet<_> = sheets
        .split("var(")
        .skip(1)
        .filter_map(|it| it.split_once(')'))
        .map(|(name, _)| name)
        .filter(|name| !name.contains(','))
        .collect();
    let bare: Vec<_> =
        asked.iter().filter(|name| !sheets.contains(&format!("{name}:")) && !code.contains(**name)).collect();
    assert!(asked.len() > 60, "the sheets were read: {}", asked.len());
    assert!(bare.is_empty(), "nothing sets {bare:?}");
}

/// What a sheet draws, each by its whole name. A comma in brackets is within one name.
fn drawn_names(sheet: &str) -> Vec<String> {
    let rules = sheet.split("*/").map(|part| part.split("/*").next().unwrap_or("")).collect::<String>();
    let heads = rules.split('}').filter_map(|rule| rule.rsplit_once('{')).map(|(head, _)| head);
    let mut names = vec![];
    for head in heads {
        let mut deep = 0;
        let ends = |it: char| {
            deep += i32::from(it == '(') - i32::from(it == ')');
            it == ',' && deep == 0
        };
        names.extend(head.rsplit('{').next().unwrap_or("").split(ends).map(|one| one.trim().to_owned()));
    }
    names
}

#[test]
fn a_comma_in_brackets_begins_no_name() {
    let sheet =
        "/* .no, */ .hit:is(:hover, .on), .row > b { color: red } @media (x) { .hit:not(.a, :is(.b, .c)) { top: 0 } }";
    assert_eq!(drawn_names(sheet), [".hit:is(:hover, .on)", ".row > b", ".hit:not(.a, :is(.b, .c))"]);
}

/// A name that two areas use looks in one as the other wants it: a question stood in the middle of its row once.
#[test]
fn no_two_areas_draw_the_same_name() {
    let mut owners: std::collections::HashMap<String, &str> = std::collections::HashMap::new();
    let mut reach = Vec::new();
    let mut seen = 0;
    let look = ("look.css", include_str!("look.css"));
    for (area, sheet) in crate::areas::sheets().map(|it| (it.name, it.css)).chain([look]) {
        for one in drawn_names(sheet) {
            // One class alone is a claim on that name. Behind another one, or with a second, it is not.
            let Some(whole) = one.strip_prefix('.') else { continue };
            let name = whole.split([':', ' ']).next().unwrap_or("").to_owned();
            if name.contains(['.', '>', '[']) {
                continue;
            }
            if let Some((_, under)) = whole.split_once(' ') {
                reach.push((name, under.to_owned(), area));
                continue;
            }
            seen += 1;
            let was = owners.insert(name.clone(), area);
            assert!(was.is_none_or(|was| was == area), ".{name} is drawn by {area} and by {was:?}");
        }
    }
    assert!(seen > 100 && reach.len() > 100, "the sheets were read: {seen}, {}", reach.len());
    // Nor does one put a name that is drawn elsewhere on something of its own, as a state: the look of the other one comes
    // with it. The finished and the failed in the list stood further in once.
    for (area, sheet) in crate::areas::sheets().map(|it| (it.name, it.css)) {
        for one in drawn_names(sheet) {
            for name in one.split([' ', '>', ':', ')', '(', '+', '~', '\n']).flat_map(|part| part.split('.').skip(1)) {
                let name = name.split(['[', '#']).next().unwrap_or("");
                let was = owners.get(name).copied().unwrap_or(area);
                assert!(was == area || was == look.0, ".{name} is drawn by {was}, and {area} uses it too");
            }
        }
    }
    // A state has no sheet that names it, so the code is read. An answer on its way was once a red square of 20.
    let mut states = 0;
    for folder in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap().flatten() {
        let area = format!("{}.css", folder.file_name().display());
        let files = std::fs::read_dir(folder.path()).into_iter().flatten().flatten();
        let code = files.map(|it| std::fs::read_to_string(it.path()).unwrap_or_default()).collect::<String>();
        let puts: std::collections::HashSet<&str> =
            code.split("class=\"").skip(1).filter_map(|it| it.split('"').next()).flat_map(|it| it.split(' ')).collect();
        // With the name of its area in it, it is meant.
        for name in code.split(" class:").skip(1).filter_map(|it| Some(it.split_once('=')?.0)) {
            states += 1;
            if name.contains('-') {
                continue;
            }
            let was = owners.get(name).copied().unwrap_or(look.0);
            assert!(was == area || was == look.0, "{area}: .{name} is drawn by {was}");
            // Alone before another name it reaches whatever is called so under it. What a plan asks was once as narrow as
            // a group of the slim list.
            for (_, under, by) in reach.iter().filter(|(it, _, by)| it == name && *by != area && *by != look.0) {
                // Each name on the way has to be there, not only the last one.
                let mut all = under
                    .split('.')
                    .skip(1)
                    .map(|it| it.split([':', '[', ')', ' ', '>', '+', '~']).next().unwrap_or(""));
                let last = under.rsplit([' ', '>', '+', '~']).next().unwrap_or("");
                let reached = last.starts_with('.') && all.all(|it| puts.contains(it));
                assert!(!reached, "{area}: .{name} is also a state of {by}, where `.{name} {under}` is drawn");
            }
        }
    }
    assert!(states > 60, "the code was read: {states}");
}

#[test]
fn who_only_waits_is_woken_rarely_and_never_twice_for_the_same_moment() {
    let mut s = Screen::new();
    s.run(3000.0);
    let from = s.now;
    // One moment in a thousand is not the same number in seconds and in milliseconds.
    for _ in 0..6000 {
        let next = s.window.ui.app_wake().expect("the line below looks again and again");
        s.frame_at(s.now.max(next));
    }
    assert!(s.now - from > 6_000_000.0, "6000 pictures in only {} ms", s.now - from);
}

/// Everything 1.5 times as large in a window 1.5 times as large is the same picture, only larger: whatever is measured and
/// written again must know how large everything is drawn, or it stands elsewhere.
#[test]
fn everything_larger_is_the_same_window_only_larger() {
    /// Every node, where it is, as if nothing were larger.
    fn places(s: &mut Screen, size: u16, open: Option<&str>) -> Vec<(String, [f32; 4])> {
        s.window.nova.act(|d| {
            while d.size() != size {
                d.resize(if d.size() < size { 1 } else { -1 });
            }
        });
        let part = f32::from(size) / 100.0;
        // The air that a line over the box left under the last words goes with a new size, and here every size begins without.
        s.window.ui.set_viewport(1200.0 * part, 700.0 * part, 1.0);
        s.run(50.0);
        s.window.ui.set_viewport(1200.0 * part, 800.0 * part, 1.0);
        s.over_nothing();
        s.run(900.0);
        if let Some(open) = open {
            s.press(open);
            s.run(400.0);
            assert!(!s.all(".sheet, .pop").is_empty(), "{open}");
        }
        // How busy the computer is has other digits each time, and the plate lies on another size.
        let counts = |it: &NodeId| {
            s.window.ui.rendered(*it) && s.window.ui.closest(*it, "#foot, .settings-size .plate").is_none()
        };
        // A menu of the kit stands beside the window, not in it.
        let all = s.all(".window *, .pop, .pop *").into_iter().filter(counts).collect::<Vec<_>>();
        let place = |it| {
            let r = s.window.ui.rect(it).raw();
            let called =
                ["class", "id"].map(|name| s.window.ui.attr(it, name).and_then(|a| a.text().map(|it| it.into_owned())));
            (format!("{called:?}"), [r.x, r.y, r.w, r.h].map(|n| n / part))
        };
        let all = all.into_iter().map(place).collect();
        if open.is_some() {
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
        }
        all
    }
    fn same(s: &mut Screen, when: &str, open: Option<&str>, wrong: &mut Vec<String>) {
        let one = places(s, 100, open);
        for size in [150, 80] {
            let other = places(s, size, open);
            if one.len() != other.len() {
                wrong.push(format!("{when} at {size}: {} things and {}", one.len(), other.len()));
            }
            let off = |a: &[f32; 4], b: &[f32; 4]| a.iter().zip(b).any(|(a, b)| (a - b).abs() > 2.5);
            let all = one.iter().zip(&other).filter(|((x, a), (y, b))| x == y && off(a, b));
            wrong.extend(all.take(4).map(|((name, a), (_, b))| format!("{when} at {size}: {name} {a:?} is {b:?}")));
        }
        places(s, 100, None);
    }
    let mut s = Screen::new();
    // The ribbon of the set up comes when all was looked at.
    s.run(2_500.0);
    let mut wrong = vec![];
    same(&mut s, "a new tab", None, &mut wrong);
    s.types("what is the differ");
    s.run(200.0);
    same(&mut s, "a word that is finished", None, &mut wrong);
    s.press("#new-tab");
    s.say("say The first one\nstream 1");
    s.until("it rests", |s| !s.says(".answer").is_empty() && s.window.nova.desk.running().is_empty());
    same(&mut s, "a talk that is longer than the window", None, &mut wrong);
    s.press("#new-tab");
    s.say("say Before it\nchoose Left, Right");
    s.until("a question", |s| !s.all(".question").is_empty());
    same(&mut s, "a question", None, &mut wrong);
    same(&mut s, "the models", Some("button[aria-label^=\"Model\"]"), &mut wrong);
    same(&mut s, "Find", Some("button[aria-label=\"Find anything\"]"), &mut wrong);
    same(&mut s, "a menu", Some("#list-more"), &mut wrong);
    s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
    same(&mut s, "two beside each other", None, &mut wrong);
    s.general();
    same(&mut s, "the settings", None, &mut wrong);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The kit draws a hint beside the window, as it does a menu.
#[test]
fn a_hint_grows_with_everything() {
    let mut s = Screen::new();
    let mut hint = |size| {
        s.window.nova.act(|d| d.show_size(size));
        s.over_nothing();
        s.run(900.0);
        let tab = s.one("#new-tab");
        s.over(tab);
        s.run(1500.0);
        let mut layer = stencil_kit::TooltipLayer::default();
        assert!(layer.sync(&mut s.window.ui), "it has a hint");
        s.run(400.0);
        let it = s.one(".tooltip");
        let [_, _, wide, high] = s.rect(it);
        s.window.ui.remove(it);
        [wide, high]
    };
    let [one, two] = [hint(100), hint(200)];
    assert!(one[1] > 15.0 && (0..2).all(|n| (two[n] / one[n] - 2.0).abs() < 0.05), "{one:?} and {two:?}");
}

/// Its letters lie in a texture of the graphics card. On Windows that had its full size from the first letter on: 21 MB, two
/// thirds of all that a small window holds there.
#[test]
fn the_letters_of_a_window_take_as_much_of_the_graphics_card_as_they_need() {
    let mut s = Screen::new();
    s.say("say **The till** was read `twice` today 🙂 and *closed* at six.");
    s.until("its words", |s| s.says(".answer").contains("at six."));
    s.draw();
    let holds = s.draws.as_ref().unwrap().1.memory(0).glyphs;
    assert!(holds > 4 + 1 && holds < 6 << 20, "{holds} bytes for a few lines");
}

/// The outlines of its signs lie there too. Each window had room for 4 MB of them from its first picture on, on every system. All
/// pages together need 0.2, and half of that are the signs of other makers on the page Connections.
#[test]
fn the_outlines_of_a_window_take_as_much_of_the_graphics_card_as_they_need() {
    let mut s = Screen::new();
    let draws = |s: &mut Screen| (0..8).for_each(|_| _ = s.draw());
    draws(&mut s);
    s.general();
    draws(&mut s);
    s.press("#to-connections");
    s.run(600.0);
    s.every();
    draws(&mut s);
    let holds = s.draws.as_ref().unwrap().1.memory(0).outlines;
    assert!(holds > 0 && holds <= 1 << 19, "{holds} bytes for the signs of three pages");
}

/// Nothing in its picture lets through what lies behind the window, until a page of the web is open. So Windows needs no last draw
/// over all of each picture that makes it so, and glass takes nothing out of the page before it lies over it.
#[test]
fn a_window_lets_nothing_through_by_itself() {
    let mut s = Screen::new();
    let mut lets = vec![];
    let mut looks = |s: &mut Screen, what| {
        s.run(600.0);
        _ = s.draw();
        if !s.card().frame_timings().opaque {
            lets.push(what);
        }
    };
    looks(&mut s, "a start");
    s.say("say The till takes the order once now.");
    s.until("an answer", |s| s.says(".answer").contains("once now") && s.window.nova.desk.running().is_empty());
    looks(&mut s, "a talk");
    s.types("/");
    looks(&mut s, "the names over the box");
    s.key(Key::Escape, Modifiers::default());
    s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    looks(&mut s, "the search");
    s.key(Key::Escape, Modifiers::default());
    s.general();
    looks(&mut s, "the settings");
    assert!(lets.is_empty(), "{lets:?} let something through");
}

/// Trial: each page as before and as now: with colours on Windows that let a trace through, and with whole ones. No dot is further off
/// than two of 255, and less than one in ten thousand by more than one. None of them was opaque on Windows before, and all are now.
/// `NOVA_PICTURES=<folder>` keeps them, and how many draws each takes.
#[test]
fn zz_trial_pages_before_and_now_0() {
    pages_before_and_now(0, 1.0);
}

#[test]
fn zz_trial_pages_before_and_now_1() {
    pages_before_and_now(1, 1.0);
}

#[test]
fn zz_trial_pages_before_and_now_2() {
    pages_before_and_now(2, 1.0);
}

#[test]
fn zz_trial_pages_before_and_now_3() {
    pages_before_and_now(3, 1.0);
}

#[test]
fn zz_trial_pages_before_and_now_4() {
    pages_before_and_now(0, 1.5);
}

#[test]
fn zz_trial_pages_before_and_now_5() {
    pages_before_and_now(1, 1.5);
}

#[test]
fn zz_trial_pages_before_and_now_6() {
    pages_before_and_now(2, 1.5);
}

#[test]
fn zz_trial_pages_before_and_now_7() {
    pages_before_and_now(3, 1.5);
}

fn pages_before_and_now(ground: usize, scale: f32) {
    fn colours(doc: &mut stencil_ui::Document, ground: nova_desk::Ground, before: bool) {
        if !cfg!(windows) {
            return;
        }
        let root = doc.root();
        let looks = include_str!("looks.css").split('}');
        let own = looks.filter(|it| it.contains(&format!(":root.{}, ", ground.key())));
        for line in include_str!("tokens.css").split(';').chain(own.flat_map(|it| it.split(';'))) {
            if let Some((name, colour)) = line.rsplit_once("--").and_then(|(_, it)| it.split_once(": #")) {
                let name = format!("--{name}");
                if before {
                    doc.style(root).var(&name, format!("rgb(from #{colour} r g b / 99.7%)").as_str());
                } else {
                    doc.style(root).clear_var(&name);
                }
            }
        }
    }
    let mut s = Screen::new();
    s.window.ui.add_sheet("trial", "* { caret-color: transparent !important; }");
    let code = "```rust\\nfn pay(order: &Order) -> Result<Paid> {\\n    charge(order)\\n}\\n```\\n\\n";
    let (mut said, mut wrong) = (vec![], vec![]);
    let mut pair = |s: &mut Screen, ground, what: String| {
        s.run(1500.0);
        let mut of = |s: &mut Screen, before: bool| {
            colours(&mut s.window.ui, ground, before);
            s.run(1000.0);
            let (gpu, renderer) = s.draws.get_or_insert_with(renders);
            renderer.draws_whole(gpu, false);
            let image = s.image();
            if let Some(to) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) {
                std::fs::create_dir_all(&to).unwrap();
                let file = to.join(format!("{what}-{}.png", if before { "before" } else { "now" }));
                stencil_image::write_png(&file, image.width, image.height, &image.pixels).unwrap();
            }
            let (gpu, renderer) = s.draws.get_or_insert_with(renders);
            renderer.draws_whole(gpu, false);
            _ = s.draw();
            let t = s.card().frame_timings();
            (image, t.draws, t.opaque)
        };
        let (before, now) = (of(s, true), of(s, false));
        wrong.extend(
            (before.2 && cfg!(windows) || !now.2)
                .then(|| format!("{what}: opaque {} before and {} now", before.2, now.2)),
        );
        let (wide, scale) = (now.0.width as usize, s.window.ui.scale);
        // The face of Nova at the left looks around.
        let face = |n: usize| {
            let [x, y] = [n % wide, n / wide].map(|it| it as f32 / scale);
            (10.0..55.0).contains(&x) && (60.0..110.0).contains(&y)
        };
        let apart = before.0.pixels.iter().zip(&now.0.pixels).enumerate();
        // What a screen gets: the colours as they lie in the picture, and nothing behind them.
        let shows = |it: [u8; 4], n: usize| ((u32::from(it[n]) * u32::from(it[3]) + 127) / 255) as u8;
        let apart: Vec<u8> = apart
            .map(
                |(at, (a, b))| {
                    if face(at) { 0 } else { (0..3).map(|n| shows(a.0, n).abs_diff(shows(b.0, n))).max().unwrap() }
                },
            )
            .collect();
        let most = *apart.iter().max().unwrap();
        let [some, more] = [0, 1].map(|least| apart.iter().filter(|it| **it > least).count());
        let at = apart.iter().position(|it| *it == most).unwrap();
        let at = [at % now.0.width as usize, at / now.0.width as usize];
        // Letters had that trace too, so a few dots on their edges were rounded once more.
        let few = more * 10_000 <= apart.len();
        wrong.extend(
            (most > 2 || !few).then(|| format!("{what}: {most} of 255 apart at {at:?}, {more} dots by more than one")),
        );
        said.push(format!(
            "{what}: {} draws before ({}), {} now ({}), {some} dots differ, {more} by more than one, {most} at most, at {at:?}",
            before.1, before.2, now.1, now.2
        ));
    };
    s.window.ui.set_viewport(1280.0, 800.0, scale);
    let ground = nova_desk::Ground::ALL[ground];
    crate::looks_tests::wears(&mut s, ground);
    let named = |what: &str| format!("{}-{scale}-{what}", ground.key());
    pair(&mut s, ground, named("start"));
    s.say(&format!("say {}", code.repeat(20)));
    s.until("an answer", |s| !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty());
    s.run(1000.0);
    s.wheel(".talk-scroll", -480.0);
    pair(&mut s, ground, named("code"));
    s.types("/");
    pair(&mut s, ground, named("names"));
    s.key(Key::Escape, Modifiers::default());
    s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    pair(&mut s, ground, named("search"));
    s.key(Key::Escape, Modifiers::default());
    s.general();
    pair(&mut s, ground, named("settings"));
    notes(&format!("pairs-{}-{scale}", ground.key()), &said.join("\n"));
    assert!(wrong.is_empty(), "{}\n{}", wrong.join("\n"), said.join("\n"));
}

/// What the glass of the box and of what lies over it costs in a picture, against the same without: the talk moves under it.
/// `cargo test -- --ignored --exact --nocapture tests::what_the_glass_costs`
#[test]
#[ignore = "a measurement, for a machine that is still"]
fn what_the_glass_costs() {
    let long =
        "The till takes the order once now, and a second press while it is on its way does nothing.\\n\\n".repeat(60);
    // The strip that ends the talk above the row, and the mask that would do the same.
    let bare = ".talk .box-above::before { display: none; }";
    let mask =
        format!("{bare} .talk .talk-scroll {{ mask-image: linear-gradient(to bottom, #000 80%, transparent 84%); }}");
    let slab = ".talk .box-above::before { display: none; } .talk .talk-now { background: var(--page); }";
    // The last two are what is drawn without a graphics card, now and in 0.0.10.
    for (name, solid, sheet) in [
        ("glass", false, ""),
        ("glass without the strip", false, bare),
        ("glass with a mask for the strip", false, &*mask),
        ("solid", true, ""),
        ("solid as in 0.0.10", true, slab),
        ("solid again", true, ""),
        ("solid as in 0.0.10 again", true, slab),
    ] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.window.lost.software = solid;
        s.window.ui.add_sheet("other", sheet);
        s.say(&format!("say {long}\nhold"));
        s.until("it holds", |s| s.says(".answer").len() > 4000 && s.all(".talk-now").len() == 1);
        s.run(600.0);
        let mut took = vec![];
        for n in 0..120 {
            s.wheel(".talk-scroll", if n < 60 { -20.0 } else { 20.0 });
            s.frame();
            let start = std::time::Instant::now();
            std::hint::black_box(s.image());
            took.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        println!("{name} mean over {} renders: {:.3} ms", took.len(), took.iter().sum::<f64>() / took.len() as f64);
        took.sort_by(f64::total_cmp);
        println!("{name}: {:.2} ms in the middle, {:.2} at 95 of 100", took[60], took[114]);
    }
}

/// What thirty sessions at work cost in a second, without the graphics card's own part: the rings before their times, and what
/// was there until 25 December, a light over each title.
/// `cargo test -- --ignored --exact --nocapture tests::what_thirty_at_work_cost`
#[test]
#[ignore = "a measurement"]
fn what_thirty_at_work_cost() {
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    for round in 0..8 {
        let what = ["nothing", "thirty lights", "thirty rings", "thirty rings and passes"][round % 4];
        let mut s = Screen::new();
        s.run(1000.0);
        let doc = &mut s.window.ui;
        let body = doc.body();
        let all = doc.create(stencil_ui::Tag::Div);
        doc.set_style(all, "position: absolute; left: 20px; top: 200px");
        doc.append(body, all);
        for n in 0..30 {
            let name = doc.create(stencil_ui::Tag::Div);
            doc.append_text(name, &format!("Why the nightly build is slow {n}"));
            doc.append(all, name);
            match what {
                "thirty lights" => {
                    doc.toggle_class(name, "talk-says", true);
                    crate::clock::shine(doc, Some(name), crate::clock::Light::Words);
                }
                "thirty rings" => _ = crate::signs::one_of_many(doc, name, false),
                "thirty rings and passes" => {
                    ["session", "busy"].into_iter().for_each(|it| doc.toggle_class(name, it, true));
                    let title = doc.create(stencil_ui::Tag::Span);
                    doc.toggle_class(title, "name", true);
                    doc.append_text(title, "Why the nightly build is slow");
                    doc.append(name, title);
                    crate::clock::passes(doc, Some(title), true);
                    _ = crate::signs::one_of_many(doc, name, false);
                }
                _ => {}
            }
        }
        s.run(1000.0);
        let (mut drawn, mut took) = (0, 0.0);
        let begins = s.window.ui.now;
        for n in 1..=2700 {
            let from = Instant::now();
            s.window.ui.update(begins + f64::from(n) * 1000.0 / 120.0);
            if s.window.ui.needs_paint() {
                s.window.ui.scene(&gpu, &mut renderer);
                drawn += 1;
            }
            took += from.elapsed().as_secs_f64() * 1000.0;
        }
        println!(
            "{what}: {:.1} pictures a second, {:.2} ms a second, {:.2}% of a core",
            f64::from(drawn) / 22.5,
            took / 22.5,
            took / 225.0
        );
    }
}

/// Every page and pop-up that has no pictures of its own: `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_rest() {
    use nova_model::{Kind, Profile};
    // What floats is opened anew at each width, and Escape puts it away.
    let shot = |s: &mut Screen, name: &str, open: &dyn Fn(&mut Screen)| {
        for (w, h) in [(1440.0, 900.0), (900.0, 700.0)] {
            s.window.ui.set_viewport(w, h, 2.0);
            s.run(300.0);
            open(s);
            s.run(700.0);
            s.shot(&format!("rest-{name}-{w}"));
            s.key(Key::Escape, Modifiers::default());
            s.run(300.0);
        }
    };
    let k = |s: &mut Screen| s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    let mut s = Screen::new();
    shot(&mut s, "usage-empty", &|s| s.press("#usage"));
    s.press("#new-tab");
    s.say("used 300 34 108\nsay There");
    s.until("the plan", |s| !s.all("#says-plan-pretend").is_empty());
    for n in 0..100 {
        let project = s.window.nova.act(|d| d.make_project(0, &format!("Project {n}"), None));
        if n < 8 {
            s.press("#new-tab");
            s.say(&format!(
                "say {} {n}",
                ["Weekly prices", "Clear out the old builds of last year", "Refund rules"][n % 3]
            ));
            s.until("its session", |s| s.window.nova.desk.tabs().len() >= n + 2);
            let id = s.window.nova.here().unwrap();
            s.window.nova.act(|d| d.move_to(id, project));
        }
    }
    s.until("all rest", |s| s.window.nova.desk.running().is_empty());
    let thing = s.window.nova.here().unwrap();
    shot(&mut s, "projects", &|_| ());
    shot(&mut s, "usage", &|s| s.press("#usage"));
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(thing)));
    for list in ["appearance", "agents", "browser", "notifications", "connected", "keys", "computers"] {
        shot(&mut s, &format!("settings-{list}"), &|s| {
            s.general();
            s.press(&if list == "connected" { "#to-connections".into() } else { format!("#list-{list}") });
        });
    }
    shot(&mut s, "find", &k);
    shot(&mut s, "find-words", &|s| {
        k(s);
        s.types("re");
    });
    shot(&mut s, "find-nothing", &|s| {
        k(s);
        s.types("zzqx");
    });
    shot(&mut s, "menu-session", &|s| {
        if let [line, ..] = s.all(".session.on")[..] {
            s.press_with(line, PointerButton::Secondary);
        }
    });
    shot(&mut s, "card", &|s| {
        if let [line, ..] = s.all(".session.on")[..] {
            s.over_nothing();
            s.run(200.0);
            s.over(line);
            s.run(900.0);
        }
    });
    s.over_nothing();
    shot(&mut s, "menu-tab", &|s| {
        if let [tab, ..] = s.all(".tab.on")[..] {
            s.press_with(tab, PointerButton::Secondary);
        }
    });
    shot(&mut s, "menu-plus", &|s| s.press(&format!("#plus-{thing}")));
    shot(&mut s, "foot-plan", &|s| s.press("#says-plan-pretend"));
    shot(&mut s, "foot-memory", &|s| {
        if let [it, ..] = s.all("#says-memory")[..] {
            s.press_with(it, PointerButton::Primary);
        }
    });
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.window.nova.act(|d| d.run(nova_desk::Command::Nova));
    s.until("its place", |s| !s.all(".nova-does").is_empty());
    shot(&mut s, "nova-empty", &|_| ());
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    for words in [
        "Every day at 8 say Two orders",
        "Every Monday at 9 say The week in numbers",
        "\"checks failed\" means \"look at it\"",
    ] {
        s.window.nova.act(|d| {
            if !d.add_routine(words) {
                d.add_rule(0, words)
            }
        });
        s.run(300.0);
    }
    shot(&mut s, "nova", &|_| ());
    for name in ["Stripe docs", "shop.local"] {
        s.window.nova.act(|d| {
            let new = d.new_tab(nova_desk::Strip::Browser);
            d.start(new, Kind::Page { url: format!("https://example.com/{name}"), profile: Profile::Mine }, name);
        });
        s.until("the page", |s| s.says(".opened-all").contains(name));
    }
    shot(&mut s, "page", &|_| ());
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(thing)));
    s.run(300.0);
    s.window.nova.act(|d| {
        d.page_beside(thing, Kind::Page { url: "https://example.com/beside".into(), profile: Profile::Mine }, "Orders")
    });
    shot(&mut s, "page-beside", &|_| ());
    s.window.ui.set_viewport(1100.0, 760.0, 2.0);
    s.run(700.0);
    s.shot("rest-page-beside-1100");
}

#[test]
fn a_glass_in_something_that_fades_is_clear_and_found_and_one_that_fades_by_itself_is_not() {
    let mut s = Screen::new();
    let mut looks = |parent: &str, own: &str| {
        let doc = &mut s.window.ui;
        let body = doc.body();
        let [all, faded, glass] = [(); 3].map(|()| doc.create(stencil_ui::Tag::Div));
        let stripes = "repeating-linear-gradient(to right, #fff 0px, #fff 4px, #000 4px, #000 8px)";
        doc.set_style(
            all,
            format!(
                "position: fixed; left: 0; top: 0; z-index: 99; width: 300px; height: 300px; background: {stripes}"
            ),
        );
        doc.set_style(faded, parent);
        doc.set_style(glass, format!("position: absolute; left: 50px; top: 50px; width: 200px; height: 200px; {own}"));
        doc.add_class(glass, "glass");
        doc.append(body, all);
        doc.append(all, faded);
        doc.append(faded, glass);
        // Not by `frame`, which would end this test there.
        let now = s.now + 16.0;
        s.now = now;
        s.window.ui.update(now);
        let found = clear_glass(&s.window.ui);
        let image = s.image();
        let across = image.width as f32 / s.window.ui.viewport.w;
        let at = |x: f32| image.pixels[(150.0 * across) as usize * image.width as usize + (x * across) as usize].0[0];
        let row: Vec<u8> = (130..170).map(|x| at(x as f32)).collect();
        s.window.ui.remove(all);
        (found.len(), row.iter().max().unwrap() - row.iter().min().unwrap())
    };
    let (found, sharp) = looks("opacity: 0.9", "");
    let (none, soft) = looks("", "opacity: 0.9");
    let (still, whole) = looks("", "");
    assert_eq!((found, none, still), (1, 0, 0));
    assert!(sharp > 100 && soft < 60 && whole < 20, "stripes behind it: {sharp}, {soft} and {whole}");
}

/// Whoever reads in the head of a script how it runs finds what it names there.
#[test]
fn the_head_of_the_front_script_names_only_what_is_here() {
    let head = include_str!("../tests/front.sh").lines().take_while(|it| it.starts_with('#')).skip(1);
    let top = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the repository");
    let words = head.flat_map(|line| line.split(|c: char| c.is_whitespace() || "(),:".contains(c)));
    for word in words.filter(|it| it.contains('/') || it.ends_with(".py")) {
        assert!(top.join(word).exists(), "{word}");
    }
}

/// The note comes while one holds something.
#[test]
fn what_is_in_the_hand_lies_over_a_note() {
    use stencil_ui::{InputEvent, Pointer};
    let mut s = Screen::new();
    s.say("say Here");
    s.until("one is in a talk", |s| s.says(".answer").contains("Here"));
    s.run(100.0);
    let from = s.middle(s.one(".tab.on"));
    let mut words_at = |s: &mut Screen, to: (f32, f32)| {
        let (pointer, mods) = (Pointer::default(), Modifiers::default());
        s.does(InputEvent::PointerMove { x: to.0, y: to.1, pointer, mods });
        s.run(100.0);
        let node = s.one(".carried .grows");
        let [x, y, w, h] = s.rect(node);
        let image = s.image();
        let bright = |x: u32, y: u32| image.pixels[(y * image.width + x) as usize].0[0] > 170;
        let (x, y) = (x.round() as u32, y.round() as u32);
        (0..h as u32)
            .flat_map(|b| (0..w as u32).map(move |a| (a, b)))
            .map(|(a, b)| bright(x + a, y + b))
            .collect::<Vec<_>>()
    };
    s.carries(from, (600.0, 500.0));
    let page = words_at(&mut s, (601.0, 500.0));
    s.window.nova.tell("Something that is good to know while one holds a tab");
    s.run(700.0);
    let [x, y, w, h] = s.rect(s.one(".note"));
    let card = words_at(&mut s, ((x + w / 2.0).round(), (y + h / 2.0).round()));
    let all = page.iter().filter(|it| **it).count();
    let seen = page.iter().zip(&card).filter(|(page, card)| **page && **card).count();
    assert!(all > 30 && seen * 10 >= all * 9, "{seen} of {all} points of its words are seen");
}
