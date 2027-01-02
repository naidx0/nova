//! A real window on Windows with an agent at work in it, read back from the screen while the system plays its signs, and
//! compared with what Nova would have painted at that moment. Without a screen nothing is checked, and it says so.

use std::num::NonZeroIsize;
use std::sync::{Arc, Mutex};

use stencil_ui::NodeId;
use stencil_ui::gfx::{Beside, Gpu, Surface, with_next_picture};
use stencil_window::Extension;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use super::at_work::{agents, turns_the_wheel};
use super::{Screen, has_screen, notes, renders};
use crate::signs::lent::{Lent, Signs};

/// In dots, for a screen of GitHub is 1024 by 768.
const SIZE: [i32; 2] = [1000, 700];
/// Milliseconds between two moments that are painted to find the one of the screen.
const FINE: usize = 2;

struct Real {
    s: Screen,
    signs: Signs,
    surface: Option<Surface>,
    window: HWND,
    /// What the clock of the system says, in seconds, when that of the document is at nothing.
    began: f64,
    /// Pictures that went out.
    drawn: usize,
    /// When signs went to the system, by `clock`.
    went: Vec<f64>,
    /// How long whoever shows the pictures waited for each of these, in milliseconds.
    waited: Arc<Mutex<Vec<f64>>>,
}

/// Seconds of the clock by which the system shows its pictures.
fn clock() -> f64 {
    let (mut now, mut beats) = (0, 0);
    // SAFETY: two numbers are written.
    unsafe {
        QueryPerformanceCounter(&mut now).unwrap();
        QueryPerformanceFrequency(&mut beats).unwrap();
    }
    now as f64 / beats as f64
}

unsafe extern "system" fn plain(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this with a live window.
    unsafe { DefWindowProcW(window, message, w, l) }
}

/// The dots of the screen there, from the top: red, green and blue.
fn screen([x, y, wide, high]: [i32; 4]) -> Vec<[u8; 3]> {
    let mut dots = vec![[0_u8; 4]; (wide * high) as usize];
    // SAFETY: the picture is as large as the room that it is read into, and all of it is given back.
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let picture = CreateCompatibleBitmap(screen, wide, high);
        let old = SelectObject(memory, picture.into());
        let copied = BitBlt(memory, 0, 0, wide, high, Some(screen), x, y, SRCCOPY);
        SelectObject(memory, old);
        let head = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: wide,
            biHeight: -high,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut about = BITMAPINFO { bmiHeader: head, ..Default::default() };
        let to = Some(dots.as_mut_ptr().cast());
        GetDIBits(memory, picture, 0, high as u32, to, &mut about, DIB_RGB_COLORS);
        let _ = DeleteObject(picture.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        assert!(copied.is_ok(), "no picture of the screen");
    }
    dots.into_iter().map(|[b, g, r, _]| [r, g, b]).collect()
}

/// As in the tests of `nova-windows`.
fn waits_for_the_screen() {
    use windows::Win32::System::Threading::{CreateMutexW, INFINITE, WaitForSingleObject};
    // SAFETY: a name, and a handle that stays as long as this program.
    unsafe { WaitForSingleObject(CreateMutexW(None, false, w!("nova-has-the-screen")).unwrap(), INFINITE) };
}

impl Real {
    /// An agent works on one step, its talk is in front.
    fn new(scale: f32) -> Option<Self> {
        Self::with(scale, |s| agents(s, 1, "wait\n"))
    }

    fn with(scale: f32, begins: impl FnOnce(&mut Screen)) -> Option<Self> {
        if !has_screen() {
            println!("NOT CHECKED: there is no screen here");
            return None;
        }
        waits_for_the_screen();
        // As at the start: the window gets a tree of ours, and from there comes what the signs are made with.
        crate::pages::listen();
        let mut s = Screen::new();
        s.window.rate.plays = true;
        begins(&mut s);
        s.window.ui.set_viewport(SIZE[0] as f32 / scale, SIZE[1] as f32 / scale, scale);
        let (gpu, renderer) = renders();
        // SAFETY: a plain window of this thread over all others. It lives as long as what draws into it.
        let window = unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let class = WNDCLASSW {
                lpfnWndProc: Some(plain),
                lpszClassName: w!("nova-real-test"),
                hbrBackground: CreateSolidBrush(COLORREF(0x0026_2626)),
                ..Default::default()
            };
            RegisterClassW(&class);
            let how = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP;
            let [wide, high] = SIZE;
            let window =
                CreateWindowExW(how, class.lpszClassName, w!(""), WS_POPUP, 0, 0, wide, high, None, None, None, None)
                    .unwrap();
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            window
        };
        let surface = Self::surface(window, &gpu);
        s.draws = Some((gpu, renderer));
        // The first look at the screen comes while the light is over the title in the list.
        let titles = crate::clock::TITLES;
        s.jump((2.0 * titles - 1800.0 - s.now % titles) / 1000.0);
        let began = clock() - s.now / 1000.0;
        let mut it = Self {
            s,
            signs: Signs::default(),
            surface: Some(surface),
            window,
            began,
            drawn: 0,
            went: vec![],
            waited: Arc::default(),
        };
        it.lives(2500);
        Some(it)
    }

    fn surface(window: HWND, gpu: &Gpu) -> Surface {
        // SAFETY: the window of this test, which lives longer.
        let made = unsafe { Surface::from_hwnd(gpu, NonZeroIsize::new(window.0 as isize).unwrap()) };
        let mut surface = made.unwrap();
        surface.set_opaque(gpu, false);
        surface.configure(gpu, SIZE[0] as u32, SIZE[1] as u32);
        surface
    }

    /// The graphics card went away and the kit draws with another one, as it does then.
    fn loses_its_card(&mut self) {
        self.surface = None;
        let (gpu, renderer) = renders();
        self.surface = Some(Self::surface(self.window, &gpu));
        self.s.draws = Some((gpu, renderer));
    }

    fn now(&self) -> f64 {
        (clock() - self.began) * 1000.0
    }

    /// As the kit does it with a real window: what is worked out, what the system gets, the picture.
    fn picture(&mut self) {
        let mut message = MSG::default();
        // SAFETY: the messages of this thread.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
        if !self.surface.as_ref().unwrap().buffer_free() {
            return;
        }
        self.s.pictures.invalidate();
        self.s.goes_to_picture(self.now().max(self.s.now + 0.01));
        let ui = &mut self.s.window.ui;
        let had = self.signs.out().len();
        Extension::<()>::updated(&mut self.signs, ui);
        let goes = self.signs.out().len() > had;
        if goes {
            self.went.push(clock());
        }
        let changed = self.signs.staged(Some(self.window.0 as isize), self.began);
        if !changed && !ui.needs_paint() {
            return;
        }
        let (gpu, renderer) = self.s.draws.as_mut().unwrap();
        ui.scene(gpu, renderer);
        // Right before and right after what the signs have done then.
        let from = Arc::new(Mutex::new(0.0));
        if goes {
            let from = from.clone();
            let begins = move |_: &_| *from.lock().unwrap() = clock();
            with_next_picture(self.window.0 as isize, Beside { before: Some(Box::new(begins)), ..Default::default() });
        }
        assert!(self.signs.goes_out(), "the system took them");
        if goes {
            let waited = self.waited.clone();
            let ends = move |_: &_| waited.lock().unwrap().push((clock() - *from.lock().unwrap()) * 1000.0);
            with_next_picture(self.window.0 as isize, Beside { before: Some(Box::new(ends)), ..Default::default() });
        }
        let (scale, ground) = (ui.scale, ui.canvas_color());
        let (scene, fonts) = ui.last_frame();
        renderer.render_surface(gpu, self.surface.as_mut().unwrap(), scene, fonts, scale, ground);
        self.drawn += 1;
    }

    fn lives(&mut self, ms: u64) {
        let until = clock() + ms as f64 / 1000.0;
        while clock() < until {
            self.picture();
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }

    /// Where each that the system has lies on the screen, with what is a dot beside it.
    fn places(&self) -> Vec<(NodeId, String, [i32; 4])> {
        let place = |(node, looks): (&NodeId, &crate::signs::lent::Looks)| {
            let [x, y, w, h] = looks.at;
            let [left, top] = [x, y].map(|it| (it.floor() as i32 - 1).max(0));
            let [right, bottom] = [((x + w).ceil() as i32 + 1).min(SIZE[0]), ((y + h).ceil() as i32 + 1).min(SIZE[1])];
            let doc = &self.s.window.ui;
            (*node, format!("{:?}", doc.node(*node).classes), [left, top, right - left, bottom - top])
        };
        self.signs.out().iter().map(place).collect()
    }

    /// Reads the screen, and finds the moment of which it is by painting all moments around that ourselves. For each sign how
    /// far its farthest dot is off, and how far a dot usually is. Last how many milliseconds the picture is behind.
    fn compares(&mut self, name: &str) -> (Vec<(String, f64, f64)>, f64) {
        let places = self.places();
        // Nova does nothing, and the system goes on alone. Our clock stays behind that long, for it goes only forwards.
        std::thread::sleep(std::time::Duration::from_millis(140));
        // SAFETY: waits for the next picture of the system.
        let _ = unsafe { DwmFlush() };
        let seen = screen([0, 0, SIZE[0], SIZE[1]]);
        let read = self.now();
        let turns = |it: &mut Self, lent: bool| {
            for (node, ..) in &places {
                let doc = &mut it.s.window.ui;
                if lent {
                    doc.set_state(*node, Lent)
                } else {
                    _ = doc.take_state::<Lent>(*node)
                }
                crate::clock::lends(doc, *node, lent);
                doc.mark_repaint(*node);
            }
        };
        turns(self, false);
        let to = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from);
        let mut moments: Vec<(f64, Vec<(String, f64, f64)>)> = vec![];
        let mut painted = vec![];
        // Every 2 ms: with 4 one of 1,600 signs lay so far between two of them that one dot was off by 50.
        for ms in (-120..=20).step_by(FINE).map(f64::from) {
            assert!(read + ms > self.s.now, "our clock was there already");
            self.s.pictures.invalidate();
            self.s.goes_to_picture(read + ms);
            places.iter().for_each(|it| self.s.window.ui.mark_repaint(it.0));
            let ours = self.s.image();
            let of = |(_, name, [x, y, w, h]): &(NodeId, String, [i32; 4])| {
                let (mut most, mut sum) = (0.0_f64, 0.0);
                for at in (*y..y + h).flat_map(|y| (*x..x + w).map(move |x| (y * SIZE[0] + x) as usize)) {
                    let off = (0..3).map(|k| (f64::from(ours.pixels[at].0[k]) - f64::from(seen[at][k])).abs());
                    let off = off.fold(0.0, f64::max);
                    (most, sum) = (most.max(off), sum + off);
                }
                (name.clone(), most, sum / f64::from(w * h))
            };
            moments.push((ms, places.iter().map(of).collect()));
            painted.extend(to.is_some().then_some(ours));
        }
        turns(self, true);
        self.s.draws.as_mut().unwrap().1.forget_screen();
        // All of them are of that moment, give or take half a picture of a screen. A sign goes on thirty times a second, so one
        // of the two can be one such step behind the other.
        let nearest = |at: usize, n: usize| {
            let far = if places[n].1.contains("glyph") { 32 } else { 8 } / FINE;
            let near = &moments[at.saturating_sub(far)..(at + far + 1).min(moments.len())];
            near.iter().map(|it| &it.1[n]).min_by(|a, b| a.2.total_cmp(&b.2)).cloned()
        };
        let all = |at: usize| -> Vec<_> { (0..places.len()).filter_map(|n| nearest(at, n)).collect() };
        // That moment is the one at which they fit best with the time each of them has. By what they are off at one and the
        // same moment a sign one step behind took it along, and then the light at the edge, which glides, was off by 22 to
        // 32 ms in 5 of 80 pictures at GitHub.
        let sums: Vec<f64> = (0..moments.len()).map(|at| all(at).iter().map(|it| it.2).sum()).collect();
        let at = (0..sums.len()).min_by(|a, b| sums[*a].total_cmp(&sums[*b])).expect("some moments");
        let (all, ms) = (all(at), moments[at].0);
        if let Some(to) = to {
            std::fs::create_dir_all(&to).unwrap();
            let write = |which: &str, dots: &[stencil_ui::color::Rgba8]| {
                let file = to.join(format!("{name}-{which}.png"));
                stencil_image::write_png(&file, SIZE[0] as u32, SIZE[1] as u32, dots).unwrap();
            };
            let seen: Vec<_> = seen.iter().map(|[r, g, b]| stencil_ui::color::Rgba8([*r, *g, *b, 255])).collect();
            write("screen", &seen);
            write("ours", &painted[at].pixels);
        }
        (all, ms)
    }
}

impl Drop for Real {
    fn drop(&mut self) {
        self.surface = None;
        crate::pages::leaves(self.window.0 as isize);
        // SAFETY: the window of this test.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

/// At each scale that Windows offers.
#[test]
fn what_windows_plays_looks_on_the_screen_as_what_we_paint() {
    let mut told = String::new();
    let mut wrong = vec![];
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        let Some(mut it) = Real::new(scale) else { return };
        let places = it.places();
        told += &format!("at {scale}: the system has {:?}\n", places.iter().map(|it| &it.1).collect::<Vec<_>>());
        // A narrow window has no list, and so no title.
        if places.len() < 3 || scale == 1.0 && !places.iter().any(|it| it.1.contains("\"name\"")) {
            wrong.push(format!("at {scale} the system has only {places:?}"));
        }
        for n in 0..4 {
            it.lives(150 + 170 * n);
            let (all, ms) = it.compares(&format!("real-{scale}-{n}"));
            told += &format!("  {ms} ms: {all:.1?}\n");
            wrong.extend(all.iter().filter(|it| it.1 > 40.0 || it.2 > 4.0).map(|it| format!("at {scale}: {it:.1?}")));
        }
    }
    println!("{told}");
    notes("what-windows-plays", &told);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// While the system plays them the window comes to a screen with other dots and gets another ground, its graphics card goes away
/// and Nova draws with another one. Each time the system has them again, each once and where it belongs.
#[test]
fn after_other_dots_and_another_card_each_sign_is_on_the_screen_once() {
    let Some(mut it) = Real::new(1.25) else { return };
    let (mut told, mut wrong) = (String::new(), vec![]);
    for what in ["other dots", "another card", "another ground", "a card again"] {
        match what {
            "other dots" => it.s.window.ui.set_viewport(SIZE[0] as f32 / 2.0, SIZE[1] as f32 / 2.0, 2.0),
            "another ground" => {
                let body = it.s.window.ui.body();
                it.s.window.ui.toggle_class(body, "ultra-dark", true);
            }
            _ => it.loses_its_card(),
        }
        // Rows and words come to their places, and it has to be calm for a moment.
        it.lives(2500);
        let (all, ms) = it.compares(&format!("after-{}", what.replace(' ', "-")));
        told += &format!("{what}, {ms} ms: {all:.1?}\n");
        if all.len() < 3 {
            wrong.push(format!("{what}: the system has only {all:?}"));
        }
        wrong.extend(all.iter().filter(|it| it.1 > 40.0 || it.2 > 4.0).map(|it| format!("{what}: {it:.1?}")));
    }
    println!("{told}");
    notes("after-other-dots", &told);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// They go to the system and come back again and again, and somebody watches the screen all the time. No picture lacks one, and
/// none has one twice: then the sign would be brighter. Its dots are half clear, and twice over each other they have 1.48 to 1.56
/// of the usual light. 1.5 was allowed here before, so what this looks for was found only now and then.
#[test]
fn no_sign_is_missing_on_the_screen_while_they_go_to_the_system_and_come_back() {
    let Some(mut it) = Real::new(1.0) else { return };
    // The one over the box is nearly as bright all the time. The arc in the tab and in the list grows and shrinks by itself.
    let signs = it.places().into_iter().filter(|it| it.1.contains("glyph")).map(|it| it.2);
    let ends = watches(signs.max_by_key(|it| it[1]).expect("a sign"));
    it.lives(1600);
    let (mut turns, mut when) = (0, vec![]);
    // A busy computer needs longer until they are at rest: with twelve tries it was there and back 8 times, and nothing was wrong.
    while turns < 12 && when.len() < 2 * 40 {
        when.push(("to us", clock()));
        it.s.window.rate.far = true;
        it.lives(120);
        let ours = it.places().is_empty();
        when.push(("to the system", clock()));
        it.s.window.rate.far = false;
        it.lives(400);
        turns += usize::from(ours && !it.places().is_empty());
    }
    let all = ends();
    let [least, middle, most] = lights(&all);
    let mut told = format!(
        "{} looks at the screen, {turns} times there and back: from {least:.2} to {most:.2} of the usual light\n",
        all.len()
    );
    for (at, light) in all.iter().filter(|it| !(0.85..1.15).contains(&(it.1 / middle))) {
        let last = when.iter().rfind(|it| it.1 <= *at).map(|(to, then)| (*to, ((at - then) * 1000.0).round()));
        told += &format!("  {:.2}, {last:?} ms ago\n", light / middle);
    }
    println!("{told}");
    notes("there-and-back", &told);
    assert!(turns >= 10, "{told}");
    assert!(least > 0.8 && most < 1.2, "{told}");
}

/// Looks at this place of the screen again and again, until what it gives is called: when each look was, and how much light lay
/// there on the ground of its first dot.
fn watches(at: [i32; 4]) -> impl FnOnce() -> Vec<(f64, f64)> {
    looks_at(at, |dots| {
        let ground = f64::from(dots[0][0]);
        dots.iter().map(|it| (f64::from(it[0]) - ground).abs()).sum::<f64>()
    })
}

/// The same with what `of` says to the dots of each look.
fn looks_at<T: Send + 'static>(
    at: [i32; 4],
    of: impl Fn(Vec<[u8; 3]>) -> T + Send + 'static,
) -> impl FnOnce() -> Vec<(f64, T)> {
    let ends = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let end = ends.clone();
    let looks = std::thread::spawn(move || {
        let mut all = vec![];
        while !end.load(std::sync::atomic::Ordering::Relaxed) {
            let dots = screen(at);
            all.push((clock(), of(dots)));
        }
        all
    });
    move || {
        ends.store(true, std::sync::atomic::Ordering::Relaxed);
        looks.join().unwrap()
    }
}

/// The light that is usual, between how many times of it at least and at most.
fn lights(all: &[(f64, f64)]) -> [f64; 3] {
    let mut sorted: Vec<_> = all.iter().map(|it| it.1).collect();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted[sorted.len() / 2];
    [sorted[0] / middle, middle, sorted[sorted.len() - 1] / middle]
}

/// A list over all else with nothing in it but the sign of an agent at work, and room for that to go up and down. It is the one
/// that is as bright all the time: of the arc one could not tell whether it is missing or only short.
fn one_in_a_list(s: &mut Screen) {
    let doc = &mut s.window.ui;
    let (body, list, row) = (doc.body(), doc.create(stencil_ui::Tag::Div), doc.create(stencil_ui::Tag::Div));
    doc.append(body, list);
    doc.append(list, row);
    doc.add_class(list, "one-in-a-list");
    let place = "position: fixed; left: 300px; top: 100px; width: 200px; height: 400px; overflow-y: auto";
    doc.set_style(list, format!("{place}; background: #202020; z-index: 99999"));
    doc.set_style(row, "display: flex; box-sizing: border-box; height: 1200px; padding: 300px 0 0 60px");
    crate::signs::over_box(doc, row);
}

/// The system plays a sign, and the list in which that stands goes on: by itself, and under a hand that turns the wheel. In every
/// look at the screen the sign is there, where it was or where it goes. In both places it is for no longer than two refreshes:
/// nothing of what is there for its way home lies over the pictures behind that one, in which the list goes on.
#[test]
fn a_sign_that_moves_on_is_never_missing_on_the_screen() {
    const TWO: f64 = 40.0;
    // Only a window that has drawn says which signs the system may have.
    let Some(mut it) = Real::with(1.0, |_| ()) else { return };
    one_in_a_list(&mut it.s);
    let list = it.s.one(".one-in-a-list");
    it.s.window.ui.set_scroll(list, 0.0, 100.0);
    it.lives(1000);
    let [x, _, w, _] = it.places().first().expect("the system has it").2;
    let ends = watches([x, 110, w, 380]);
    it.lives(600);
    // How far in each picture, in how many of them, and whether a hand does it.
    let ways = [
        ("by itself, 24 dots", 24.0, 1, false),
        ("by itself, 4 dots", 4.0, 1, false),
        ("glides by itself", 4.0, 6, false),
        ("the wheel, 24 dots", 24.0, 1, true),
        ("the wheel, 4 dots", 4.0, 1, true),
        ("the wheel goes on", 24.0, 4, true),
    ];
    let (mut when, mut turns) = (vec![], 0);
    for n in 0..8 * ways.len() {
        let (what, by, pictures, hand) = ways[n / 8];
        let waits = clock();
        while it.places().is_empty() && clock() - waits < 3.0 {
            it.lives(30);
        }
        // All that was there for its way to the system is gone again.
        it.lives(150);
        let had = !it.places().is_empty();
        when.push((what, clock()));
        for _ in 0..pictures {
            let by = if n % 2 == 0 { by } else { -by };
            if hand {
                let (x, y) = it.s.middle(list);
                let (phase, mods) = (stencil_ui::ScrollPhase::default(), stencil_ui::Modifiers::default());
                let turn = stencil_ui::InputEvent::Wheel {
                    x,
                    y,
                    dx: 0.0,
                    dy: by,
                    precise: true,
                    phase,
                    momentum: phase,
                    mods,
                };
                it.s.does(turn);
            } else {
                let at = it.s.window.ui.node(list).scroll.y;
                it.s.window.ui.set_scroll(list, 0.0, at + by);
            }
            it.lives(12);
        }
        it.lives(120);
        turns += usize::from(had && it.places().is_empty());
    }
    let all = ends();
    let [_, middle, _] = lights(&all);
    let (mut told, mut wrong) = (format!("{} looks at the screen, {turns} times it came home\n", all.len()), vec![]);
    for (what, ..) in ways {
        let (mut looks, mut least, mut most, mut none, mut twice) = (0, f64::MAX, 0.0_f64, vec![], vec![]);
        for (n, (_, from)) in when.iter().enumerate().filter(|it| it.1.0 == what) {
            let until = when.get(n + 1).map_or(f64::MAX, |it| it.1);
            let its = all.iter().filter(|it| (*from..until).contains(&it.0));
            let its: Vec<_> = its.map(|(at, light)| ((at - from) * 1000.0, light / middle)).collect();
            looks += its.len();
            least = its.iter().fold(least, |a, it| a.min(it.1));
            most = its.iter().fold(most, |a, it| a.max(it.1));
            none.extend(its.iter().filter(|it| it.1 < 0.8).map(|it| it.0.round()));
            // From the first look that shows both to the last.
            let both: Vec<_> = its.iter().filter(|it| it.1 > 1.2).map(|it| it.0).collect();
            twice.extend(both.first().map(|first| (both[both.len() - 1] - first).round()));
        }
        told += &format!("{what}: {looks} looks, {least:.2} to {most:.2} of the usual light; ");
        told += &format!("not there {none:?} ms after it began, twice for {twice:?} ms\n");
        if !none.is_empty() || twice.iter().any(|it| *it > TWO) {
            wrong.push(what);
        }
    }
    println!("{told}");
    notes("moves-on", &told);
    assert!(turns >= 40, "{told}");
    assert!(wrong.is_empty(), "{wrong:?}\n{told}");
}

/// A session asks something and goes to the top of the list, and those over it go down by one. Somebody watches the list: once the
/// words under a name have set off, that name is gone from where it stood, too. What the system leaves in place of one that goes
/// (`Over::changes`) would lie over the row that comes there, which had the wrong name for a moment then.
#[test]
fn no_name_stays_on_the_screen_where_another_row_comes() {
    /// Where the list is.
    const LIST: [i32; 4] = [30, 60, 190, 640];
    let Some(mut it) = Real::with(1.0, crate::calm_tests::list_of_a_day) else { return };
    let dot = |x: i32, y: i32| ((y - LIST[1]) * LIST[2] + x - LIST[0]) as usize;
    let inside = |[x, y, w, h]: [i32; 4]| {
        let [right, bottom] = [(x + w).min(LIST[0] + LIST[2]), (y + h).min(LIST[1] + LIST[3])];
        [x.max(LIST[0]), y.max(LIST[1]), right, bottom]
    };
    // Which dots there are letters, and how many of them are still lit.
    let letters = |was: &[[u8; 3]], at: [i32; 4]| -> Vec<(usize, f64)> {
        let [left, top, right, bottom] = inside(at);
        let ground = f64::from(was[dot(left, top)][0]);
        let all = (top..bottom).flat_map(|y| (left..right).map(move |x| dot(x, y)));
        all.filter(|it| (f64::from(was[*it][0]) - ground).abs() > 40.0).map(|it| (it, ground)).collect()
    };
    let lit = |look: &[[u8; 3]], of: &[(usize, f64)]| {
        let lit = of.iter().filter(|(at, ground)| (f64::from(look[*at][0]) - ground).abs() > 20.0).count();
        lit as f64 / of.len().max(1) as f64
    };
    let (mut told, mut stayed, mut names) = (String::new(), 0, 0);
    let mut asked: Option<String> = None;
    for n in 0..16 {
        if let Some(name) = asked.take() {
            crate::calm_tests::asks(&mut it.s, &name, false);
        }
        // The rows come to their places, and the system has the names. On a slow machine that takes a while.
        let mut had = vec![];
        for _ in 0..16 {
            it.lives(500);
            had = it.places().into_iter().filter(|it| it.1.contains("\"name\"")).collect::<Vec<_>>();
            if had.len() >= 3 {
                break;
            }
        }
        had.sort_by_key(|it| it.2[1]);
        let Some(last) = had.last().map(|it| it.0) else { break };
        let under = |it: &Real, node: NodeId| -> [i32; 4] {
            let doc = &it.s.window.ui;
            let row = doc.closest(node, ".session").expect("its row");
            let at = doc.rect_now(doc.query_all_in(row, ".works-in").unwrap()[0]).raw();
            [at.x as i32, at.y as i32, at.w as i32, at.h as i32]
        };
        let was = screen(LIST);
        // The one that asks says something else under its name at once, so there the one over it says when they set off.
        let places: Vec<_> = had[..had.len() - 1].iter().map(|one| (one.2, under(&it, one.0))).collect();
        let name = it.s.window.ui.text_content(last);
        let all = looks_at(LIST, |dots| dots);
        crate::calm_tests::asks(&mut it.s, &name, true);
        it.lives(300);
        let all = all();
        asked = Some(name);
        for (stood, under) in &places {
            let (title, line) = (letters(&was, *stood), letters(&was, *under));
            let stale = all.iter().filter(|it| lit(&it.1, &line) < 0.7 && lit(&it.1, &title) > 0.9).map(|it| it.0);
            let stale: Vec<_> = stale.collect();
            let long = stale.first().map_or(0.0, |first| (stale[stale.len() - 1] - first) * 1000.0);
            let gone = all.iter().filter(|it| lit(&it.1, &line) < 0.7).count();
            told += &format!("{n}: at {}, {} dots of letters and {} under them, ", stood[1], title.len(), line.len());
            told += &format!(
                "{} looks, {gone} after it set off, its name stayed in {} for {long:.0} ms\n",
                all.len(),
                stale.len()
            );
            if gone > 0 && title.len() > 50 && line.len() > 20 {
                (stayed, names) = (stayed + usize::from(!stale.is_empty()), names + 1);
            }
        }
    }
    told += &format!("{stayed} of {names} names were seen where another row had come already\n");
    println!("{told}");
    notes("names-that-stay", &told);
    assert!(names >= 20 && stayed == 0, "{told}");
}

/// Seconds that all processors together were busy so far, and those of this program.
fn busy() -> [f64; 2] {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes};
    let seconds = |it: FILETIME| ((u64::from(it.dwHighDateTime) << 32) + u64::from(it.dwLowDateTime)) as f64 / 1e7;
    let [mut idle, mut kernel, mut user, mut began, mut ended, mut ours, mut inside] = [FILETIME::default(); 7];
    // SAFETY: only these numbers are written.
    unsafe {
        GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).unwrap();
        GetProcessTimes(GetCurrentProcess(), &mut began, &mut ended, &mut inside, &mut ours).unwrap();
    }
    // What the kernel says has the time in which nothing ran in it.
    [seconds(kernel) + seconds(user) - seconds(idle), seconds(ours) + seconds(inside)]
}

/// What Windows needs beside Nova, by turns: nothing on the screen changes, Nova paints the signs, the system plays them. GitHub
/// has no graphics card, so there the processor does what a card does elsewhere: only the one beside the other says something.
#[test]
#[ignore = "a measurement"]
fn what_windows_needs_beside_nova() {
    const TURNS: usize = 4;
    const LONG: u64 = 5;
    let Some(mut it) = Real::new(1.0) else { return };
    let kinds = ["nothing changes", "Nova paints", "the system plays"];
    let mut all = [[0.0_f64; 3]; 3];
    for _ in 0..TURNS {
        for (n, sum) in all.iter_mut().enumerate() {
            it.s.window.rate.far = n < 2;
            it.lives(1500);
            assert_eq!(it.places().is_empty(), n < 2, "{}", kinds[n]);
            let (from, drawn) = (busy(), it.drawn);
            if n == 0 {
                std::thread::sleep(std::time::Duration::from_secs(LONG));
            } else {
                it.lives(LONG * 1000);
            }
            let to = busy();
            let ours = to[1] - from[1];
            *sum = [sum[0] + to[0] - from[0] - ours, sum[1] + ours, sum[2] + (it.drawn - drawn) as f64];
        }
    }
    let every = (TURNS as u64 * LONG) as f64;
    let mut told =
        "| | all others, ms of a processor in a second | this test | pictures a second |\n|---|---|---|---|\n"
            .to_owned();
    for (kind, [others, ours, drawn]) in kinds.iter().zip(all) {
        told +=
            &format!("| {kind} | {:.1} | {:.1} | {:.1} |\n", others / every * 1e3, ours / every * 1e3, drawn / every);
    }
    println!("{told}");
    notes("beside-nova", &told);
}

/// So many go from step to step, and in front one more does, under an answer that is longer than the window. `much`: how
/// long that is, and for how many half minutes they go.
fn agents_under_much(s: &mut Screen, others: usize, much: usize) {
    s.window.rate.screen = 60.0;
    // What stands over the box is another with each of them.
    let steps = |many: usize, long: usize| {
        let step = |k| format!("read {k}.ts\nsleep {long}\nrun npm test {k}\nsleep {long}\nran npm test {k} => ok\n");
        (0..many).map(step).collect::<String>()
    };
    for n in 0..others {
        s.say(&format!("say Begun {n}.\n{}wait", steps(6 * much, 2600)));
        s.until("it works", |s| s.says(".answer").contains(&format!("Begun {n}.")));
        s.press("#new-tab");
    }
    s.say(&(0..24 * much).map(|n| format!("say Line {n} is not as the one before.\n")).collect::<String>());
    s.until("all is said", |s| {
        s.window.nova.desk.running().len() == others && s.text().contains(&format!("Line {} ", 24 * much - 1))
    });
    s.say(&format!("{}wait", steps(12 * much, 1200)));
    s.until("all at work", |s| s.window.nova.desk.running().len() == others + 1);
    s.window.ui.blur();
}

/// How even a talk goes under the wheel while five agents go from step to step, by turns: Nova paints the signs, the system
/// plays them, and something takes them back every two seconds. A thread of its own looks at the talk on the screen after each refresh, as a person does. GitHub has no graphics
/// card, so only the one beside the other says something.
#[test]
#[ignore = "a measurement"]
fn how_even_a_talk_scrolls_while_agents_work() {
    use std::sync::atomic::{AtomicBool, Ordering};
    const TURNS: usize = 5;
    const LONG: f64 = 8.0;
    const AFTER: f64 = 0.15;
    let Some(mut it) = Real::with(1.0, |s| agents_under_much(s, 4, 5)) else { return };
    let mut nth = 0;
    for _ in 0..20 {
        turns_the_wheel(&mut it.s, 0);
        it.lives(16);
    }
    let kinds = ["Nova paints", "the system plays"];
    // Milliseconds between two pictures that differ, how often signs went to the system, and the longest right after that.
    let mut all: [(Vec<f64>, usize, Vec<f64>); 2] = Default::default();
    for _ in 0..TURNS {
        for (n, (gaps, went, after)) in all.iter_mut().enumerate() {
            it.s.window.rate.far = n == 0;
            it.lives(2500);
            it.went.clear();
            let ends = AtomicBool::new(false);
            let changes: Vec<f64> = std::thread::scope(|all| {
                let looks = all.spawn(|| {
                    let (mut was, mut at) = (vec![], vec![]);
                    while !ends.load(Ordering::Relaxed) {
                        // SAFETY: waits for the next refresh.
                        let _ = unsafe { DwmFlush() };
                        let now = screen([150, 200, 700, 150]);
                        if now != was {
                            at.push(clock());
                            was = now;
                        }
                    }
                    at
                });
                let (begins, first) = (clock(), nth);
                let mut back = begins + 1.0;
                while clock() - begins < LONG {
                    let due = first + ((clock() - begins) * 60.0) as usize;
                    while nth < due {
                        turns_the_wheel(&mut it.s, nth);
                        nth += 1;
                    }
                    if n == 1 && clock() > back {
                        it.s.window.rate.far = true;
                        back += 2.0;
                    }
                    it.picture();
                    if it.signs.out().is_empty() {
                        it.s.window.rate.far = n == 0;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                ends.store(true, Ordering::Relaxed);
                looks.join().unwrap()
            });
            let apart: Vec<_> = changes.windows(2).map(|it| (it[0], (it[1] - it[0]) * 1000.0)).collect();
            for at in &it.went {
                let near = apart.iter().filter(|(from, long)| from + long / 1000.0 >= *at && *from <= at + AFTER);
                after.extend(near.map(|it| it.1).max_by(f64::total_cmp));
            }
            *went += it.went.len();
            gaps.extend(apart.iter().map(|it| it.1));
        }
    }
    let nth = |all: &mut Vec<f64>, of: f64| {
        all.sort_by(f64::total_cmp);
        all.get(((all.len() as f64 - 1.0) * of).round().max(0.0) as usize).copied().unwrap_or(f64::NAN)
    };
    let mut told =
        "| | pictures a second | ms between two: middle | 19 of 20 | 99 of 100 | worst | signs went to the system | \
                    longest right after that: middle | worst |\n|---|---|---|---|---|---|---|---|---|\n"
            .to_owned();
    for (kind, (mut gaps, went, mut after)) in kinds.iter().zip(all) {
        let every = gaps.len() as f64 / (TURNS as f64 * LONG);
        let [middle, most, nearly, worst] = [0.5, 0.95, 0.99, 1.0].map(|it| nth(&mut gaps, it));
        let [usual, longest] = [0.5, 1.0].map(|it| nth(&mut after, it));
        told += &format!(
            "| {kind} | {every:.1} | {middle:.1} | {most:.1} | {nearly:.1} | {worst:.1} | {went} | {usual:.1} | {longest:.1} |\n"
        );
    }
    let mut waited = std::mem::take(&mut *it.waited.lock().unwrap());
    let [many, middle, most, worst] =
        [waited.len() as f64, nth(&mut waited, 0.5), nth(&mut waited, 0.95), nth(&mut waited, 1.0)];
    told += &format!(
        "\nWith each of {many} the picture waited, in ms: middle {middle:.1}, 19 of 20 {most:.1}, worst {worst:.1}.\n"
    );
    println!("{told}");
    notes("scrolls-beside-agents", &told);
}
