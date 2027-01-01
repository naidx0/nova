//! Nova: a window on Windows draws into the very buffers that it shows
//! (`canvas/onto.rs`), as one on a Mac does (`nova_tests.rs`).

use std::{num::NonZeroIsize, sync::mpsc};

use stencil_color::Rgba;
use windows::{
	Win32::{
		Foundation::HWND,
		System::RemoteDesktop::ProcessIdToSessionId,
		UI::WindowsAndMessaging::{
			CreateWindowExW, DestroyWindow, WS_EX_NOREDIRECTIONBITMAP, WS_POPUP,
		},
	},
	core::{PCWSTR, w},
};

use crate::{
	Beside, BlendMode, Gpu, Layer, Paint, Presented, Radii, Rect, Renderer, Scene, Surface,
	gpu::d3d11::texels,
	nova_scenes::{NoGlyphs, SIZE, crowded, list, next, squares},
	with_next_picture,
};

/// Half of what lies behind such a window comes through.
const GLASS: Rgba = Rgba([1.0, 1.0, 1.0, 0.5]);

/// A window of the system that nobody sees, for as long as its surface lives.
struct Place(HWND);

impl Drop for Place {
	fn drop(&mut self) {
		// SAFETY: made below, by this thread.
		unsafe { DestroyWindow(self.0) }.unwrap();
	}
}

struct Window {
	/// Goes before the window that it lies over.
	surface: Surface,
	place:   Place,
	size:    [u32; 2],
	clear:   Rgba,
	/// Nothing behind it comes through, whatever it draws.
	closed:  bool,
}

impl Window {
	/// `None` in the session of the services, where Windows makes no swapchain,
	/// and beside Direct3D 11.
	fn new(gpu: &Gpu, clear: Rgba) -> Option<Self> {
		Self::of(gpu, clear, false)
	}

	/// `alone`: with a chain of its own, as where nothing can be composed.
	fn of(gpu: &Gpu, clear: Rgba, alone: bool) -> Option<Self> {
		let mut session = 0;
		// SAFETY: `session` outlives the call that fills it in.
		unsafe { ProcessIdToSessionId(std::process::id(), &raw mut session) }.unwrap();
		if session == 0 || gpu.api() != crate::gpu::Api::Direct3D11 {
			return None;
		}
		let (style, [wide, high]) = (WS_EX_NOREDIRECTIONBITMAP, SIZE.map(|it| it as i32));
		// SAFETY: a hidden window of a system class.
		let hwnd = unsafe {
			CreateWindowExW(
				style,
				w!("STATIC"),
				PCWSTR::null(),
				WS_POPUP,
				0,
				0,
				wide,
				high,
				None,
				None,
				None,
				None,
			)
		}
		.unwrap();
		let place = Place(hwnd);
		let it = NonZeroIsize::new(hwnd.0 as isize).unwrap();
		// SAFETY: the window goes after the surface.
		let mut surface = unsafe { Surface::from_hwnd(gpu, it) }.unwrap();
		if alone {
			surface.inner_mut().alone();
		}
		let mut window = Self { surface, place, size: SIZE, clear, closed: false };
		window.closes(gpu, clear.0[3] == 1.0);
		window.becomes(gpu, SIZE);
		Some(window)
	}

	fn closes(&mut self, gpu: &Gpu, closed: bool) {
		self.surface.set_opaque(gpu, closed);
		self.closed = closed;
	}

	fn becomes(&mut self, gpu: &Gpu, size: [u32; 2]) {
		self.surface.configure(gpu, size[0], size[1]);
		self.size = size;
	}

	/// As the shell does it: once nothing of a frame that was not shown is on
	/// its way any more, the drawing first, then the showing.
	fn draws(&mut self, gpu: &Gpu, renderer: &mut Renderer, scene: &Scene) -> Presented {
		while renderer.submitting() {
			std::thread::yield_now();
		}
		renderer.draw(gpu, &mut self.surface, scene, &mut NoGlyphs, 1.0, self.clear);
		renderer.present(gpu, &mut self.surface)
	}

	/// What it shows now.
	fn front(&self) -> Vec<[u8; 4]> {
		self.surface.settle();
		self.surface.inner().front()
	}

	/// Each dot that is another one than it was before (`was`) lies in a part
	/// that Windows was told of since: the rest it may leave as it is, on the
	/// screen and on another computer that shows this one. What it shows now is
	/// `was` then. Returns [`Surface::shown`].
	fn tells(&self, was: &mut Vec<[u8; 4]>, when: &str) -> Vec<(bool, Vec<[i32; 4]>)> {
		let (now, wide) = (self.front(), self.size[0] as usize);
		let shown = self.surface.inner().shown();
		// Told of nothing it takes all of a frame.
		if !shown.iter().any(|it| it.1.is_empty()) {
			assert_eq!(now.len(), was.len(), "{when}: of another size, and told of {shown:?}");
			for (y, (is, was)) in now.chunks(wide).zip(was.chunks(wide)).enumerate() {
				let new = (0..wide).filter(|&x| is != was && is[x] != was[x]);
				for (x, y) in new.map(|x| (x as i32, y as i32)) {
					let holds = |it: &[i32; 4]| (it[0]..it[2]).contains(&x) && (it[1]..it[3]).contains(&y);
					let told = shown.iter().flat_map(|it| &it.1).any(holds);
					assert!(told, "{when}: {x},{y} is new, and Windows was told of {shown:?}");
				}
			}
		}
		*was = now;
		shown
	}

	/// It shows the same as this scene drawn whole, dot by dot. By one of 255
	/// a dot may differ: what shines through a blur is blurred anew only where
	/// it changed.
	fn is_whole(&self, gpu: &Gpu, whole: &mut Renderer, scene: &Scene, when: &str) {
		whole.release_side_canvases();
		let expected = whole
			.render_to_premul_rgba(gpu, scene, &mut NoGlyphs, self.size, 1.0, self.clear)
			.unwrap();
		let front = self.front();
		assert_eq!(front.len(), expected.len(), "{when}");
		for (n, (&[b, g, r, a], is)) in front.iter().zip(expected).enumerate() {
			let (wide, has, mut is) = (self.size[0] as usize, [r, g, b, a], is.0);
			if self.closed {
				is[3] = 255;
				assert_eq!(a, 255, "{when}, something comes through at {},{}", n % wide, n / wide);
			}
			let same = (0..4).all(|i| has[i].abs_diff(is[i]) <= 1);
			assert!(same, "{when}, at {},{}: {has:?} for {is:?}", n % wide, n / wide);
		}
	}
}

/// The window's picture and the one that is drawn on are one: none of its own
/// lies beside the buffers, and none is copied as a whole.
#[test]
fn nova_a_window_draws_into_the_buffer_that_it_shows() {
	let gpu = Gpu::new().unwrap();
	let Some(mut window) = Window::new(&gpu, Rgba::WHITE) else { return };
	let mut renderer = Renderer::new(&gpu);
	let mut colors: Vec<u64> = (0..84).collect();
	for n in 0..6 {
		colors[n] = 500 + n as u64;
		assert_eq!(window.draws(&gpu, &mut renderer, &squares(&colors)), Presented::Shown);
	}
	renderer.trim_fragments();
	assert_eq!(renderer.memory(0).root.frames, 0, "bytes of a picture of its own");
	let timings = renderer.frame_timings();
	assert_eq!((timings.passes, timings.created), (1, 0), "one pass and no target");
}

/// Each buffer gets a mark in a corner that no frame changes, before it is
/// drawn into. It stays where only what changed is drawn and copied, and goes
/// with a frame that draws all.
#[test]
fn nova_a_frame_touches_nothing_but_what_changed() {
	let gpu = Gpu::new().unwrap();
	let Some(mut window) = Window::new(&gpu, Rgba::WHITE) else { return };
	let mut renderer = Renderer::new(&gpu);
	let mut colors: Vec<u64> = (0..84).collect();
	for n in 0..12_u8 {
		colors[usize::from(n % 5)] = 500 + u64::from(n);
		let mark = [n + 1, 2, 3, 255];
		window.surface.settle();
		window.surface.inner().mark(mark);
		assert_eq!(window.draws(&gpu, &mut renderer, &squares(&colors)), Presented::Shown);
		// Until then there is one that holds no frame yet.
		if n >= 4 {
			assert_eq!(window.front().last(), Some(&mark), "frame {n} touched the corner");
		}
	}
	window.clear = Rgba::BLACK;
	assert_eq!(window.draws(&gpu, &mut renderer, &squares(&colors)), Presented::Shown);
	assert_eq!(window.front().last(), Some(&[0, 0, 0, 255]), "another ground");
}

/// Windows hears which part of a picture is new. It composes no more than that
/// then, and passes no more on to another computer, where a caret that blinked
/// was a whole window. After a frame that was drawn and never shown it takes
/// all of the next one.
#[test]
fn nova_windows_hears_which_part_of_a_picture_is_new() {
	let gpu = Gpu::new().unwrap();
	let Some(mut window) = Window::new(&gpu, Rgba::WHITE) else { return };
	let mut renderer = Renderer::new(&gpu);
	let mut colors: Vec<u64> = (0..84).collect();
	let mut was = vec![];
	for n in 0..20_usize {
		let skips = n % 5 == 4;
		if skips {
			colors[30 + n] = 600;
			let (scene, clear) = (squares(&colors), window.clear);
			assert!(renderer.draw(&gpu, &mut window.surface, &scene, &mut NoGlyphs, 1.0, clear));
		}
		colors[n % 7] = 500 + n as u64;
		assert_eq!(window.draws(&gpu, &mut renderer, &squares(&colors)), Presented::Shown);
		let told = window.tells(&mut was, &format!("frame {n}"));
		let [(_, parts)] = &told[..] else { panic!("frame {n}: {told:?}") };
		if n == 0 || skips {
			assert!(parts.is_empty(), "frame {n}: {parts:?}");
			continue;
		}
		// What changed is drawn anew in squares of 128, and one of these lies in
		// four of them at the most.
		let area: i32 = parts.iter().map(|it| (it[2] - it[0]) * (it[3] - it[1])).sum();
		assert!((1..=4 * 128 * 128).contains(&area), "frame {n}: {parts:?}");
	}
	assert_eq!(gpu.failures(), 0);
}

/// Nothing comes through a window until a page of the web is open, so what it
/// shows was made opaque with one more draw over all of it, for a caret too.
/// It is so by itself where its ground is and where it has no hole.
#[test]
fn nova_an_opaque_picture_is_not_made_opaque_once_more() {
	let gpu = Gpu::new().unwrap();
	let (mut renderer, mut whole) = (Renderer::new(&gpu), Renderer::new(&gpu));
	let all = [(Rgba::WHITE, false, false), (Rgba::WHITE, true, true), (GLASS, false, true)];
	for (ground, hole, needs) in all {
		let Some(mut window) = Window::new(&gpu, ground) else { return };
		window.closes(&gpu, true);
		let (mut colors, mut was) = ((0..84).collect::<Vec<_>>(), vec![]);
		for n in 0..6 {
			colors[n] = 500 + n as u64;
			let mut scene = squares(&colors);
			if hole {
				cuts(&mut scene);
			}
			assert_eq!(window.draws(&gpu, &mut renderer, &scene), Presented::Shown);
			let when = format!("ground {ground:?}, hole: {hole}, frame {n}");
			window.is_whole(&gpu, &mut whole, &scene, &when);
			let made: Vec<_> = window.tells(&mut was, &when).iter().map(|it| it.0).collect();
			assert_eq!(made, [needs], "{when}");
		}
	}
	assert_eq!(gpu.failures(), 0);
}

/// The hole for a page of the web.
fn cuts(scene: &mut Scene) {
	let page = Rect::new(300.0, 200.0, 240.0, 160.0);
	scene.push_layer(Layer { blend: BlendMode::DestinationOut, ..Layer::new(page) });
	scene.fill(page, Radii::default(), &Paint::Solid(Rgba::BLACK));
	scene.pop_layer();
}

/// Squares of these colors, and among them that hole.
fn holed(colors: &[u64]) -> Scene {
	let mut scene = squares(colors);
	cuts(&mut scene);
	scene
}

/// Nothing comes through a window until a page of the web is open, and its
/// pictures are made opaque before they are shown. The hole through which one
/// sees the page can be in one of these already: a picture is drawn first, and
/// then the window is switched. The next one shows the hole, though nothing of
/// it changed.
#[test]
fn nova_a_hole_is_open_as_soon_as_something_comes_through_the_window() {
	let gpu = Gpu::new().unwrap();
	let Some(mut window) = Window::new(&gpu, Rgba::WHITE) else { return };
	let (mut renderer, mut whole) = (Renderer::new(&gpu), Renderer::new(&gpu));
	let scene = holed(&(0..84).collect::<Vec<_>>());
	for closed in [true, false, true, false] {
		window.closes(&gpu, closed);
		// Each of the buffers, and the first once more.
		for n in 0..4 {
			// As the shell does it where the same is shown again.
			renderer.forget_screen();
			assert_eq!(window.draws(&gpu, &mut renderer, &scene), Presented::Shown);
			window.is_whole(&gpu, &mut whole, &scene, &format!("closed: {closed}, picture {n}"));
		}
	}
	assert_eq!(gpu.failures(), 0);
}

/// Who looks at a picture right before it goes out, to cut the still of a sign
/// out of it, finds there what one sees then: all of it, though little was
/// drawn anew, and opaque where nothing comes through the window. So it is
/// with the first picture after the window was switched too.
#[test]
fn nova_a_picture_is_whole_before_it_goes_out() {
	let gpu = Gpu::new().unwrap();
	let Some(mut window) = Window::new(&gpu, Rgba::WHITE) else { return };
	let (mut renderer, mut whole) = (Renderer::new(&gpu), Renderer::new(&gpu));
	let mut colors: Vec<u64> = (0..84).collect();
	for n in 0..24 {
		let closed = n / 4 % 2 == 0;
		if n % 4 == 0 {
			window.closes(&gpu, closed);
		}
		colors[n * 3] = 500 + n as u64;
		let (says, hears) = mpsc::channel();
		let before = move |picture: &_| says.send(texels(picture)).unwrap();
		let does = Beside { before: Some(Box::new(before)), ..Beside::default() };
		with_next_picture(window.place.0.0 as isize, does);
		let (scene, when) = (holed(&colors), format!("closed: {closed}, picture {n}"));
		assert_eq!(window.draws(&gpu, &mut renderer, &scene), Presented::Shown);
		window.is_whole(&gpu, &mut whole, &scene, &when);
		assert!(hears.recv().unwrap() == window.front(), "{when}: another than the one shown");
	}
	assert_eq!(gpu.failures(), 0);
}

/// Every buffer that shows holds the same as one that was drawn whole, however
/// far it was behind: after small changes, large ones, none, frames that were
/// drawn and never shown, another size, a hole that comes and goes, and what
/// the same canvas draws between. And Windows hears of each dot that is new.
#[test]
fn nova_a_buffer_brought_up_to_date_shows_the_same_as_a_whole_one() {
	let gpu = Gpu::new().unwrap();
	let list = list();
	let scene_of = |colors: &[u64], scrolled: f32, pane: Option<f32>, hole: bool| {
		let mut scene = crowded(colors, &list, scrolled, pane);
		if hole {
			cuts(&mut scene);
		}
		scene
	};
	let all = [(Rgba::WHITE, true), (GLASS, false), (GLASS, true), (Rgba::WHITE, false)];
	for (clear, closed) in all {
		let Some(mut window) = Window::new(&gpu, clear) else { return };
		window.closes(&gpu, closed);
		let (mut renderer, mut whole) = (Renderer::new(&gpu), Renderer::new(&gpu));
		let mut colors: Vec<u64> = (0..84).collect();
		let (mut scrolled, mut pane, mut hole, mut was) = (0.0, None, false, vec![]);
		let mut seed = 7;
		for step in 0..80 {
			// A few frames in a row go through all of them.
			for _ in 0..=next(&mut seed, 3) {
				let changes = match next(&mut seed, 12) {
					0 => 0,
					1 => 84,
					n => n / 3 + 1,
				};
				for _ in 0..changes {
					colors[next(&mut seed, 84) as usize] = next(&mut seed, 1000);
				}
				match next(&mut seed, 8) {
					0 => scrolled = next(&mut seed, 2400) as f32,
					1 => scrolled += 7.0,
					2 => pane = Some(next(&mut seed, 400) as f32),
					3 => pane = None,
					4 => hole = !hole,
					_ => {},
				}
				let scene = scene_of(&colors, scrolled, pane, hole);
				match next(&mut seed, 16) {
					0 | 1 => {
						// Drawn, and the next one is drawn over it.
						renderer.draw(&gpu, &mut window.surface, &scene, &mut NoGlyphs, 1.0, clear);
						colors[3] = next(&mut seed, 1000);
					},
					2 => renderer.forget_screen(),
					3 | 4 => {
						// The same canvas draws something else between two frames.
						renderer.render_offscreen(
							&gpu,
							&squares(&[1]),
							&mut NoGlyphs,
							90,
							64,
							1.0,
							Rgba::BLACK,
						);
					},
					n @ (5 | 6) => {
						if n == 6 {
							// One is drawn and not shown when the size changes.
							renderer.draw(&gpu, &mut window.surface, &scene, &mut NoGlyphs, 1.0, clear);
						}
						let size = if window.size == SIZE { [860, 700] } else { SIZE };
						window.becomes(&gpu, size);
					},
					7 => {
						// Seen through for a moment, or closed, in the same buffers.
						for opaque in [!closed, closed] {
							window.closes(&gpu, opaque);
							if next(&mut seed, 2) == 0 {
								window.draws(&gpu, &mut renderer, &scene);
							}
						}
					},
					_ => {},
				}
				let scene = scene_of(&colors, scrolled, pane, hole);
				let shown = window.draws(&gpu, &mut renderer, &scene);
				assert_eq!(shown, Presented::Shown, "step {step}");
			}
			let scene = scene_of(&colors, scrolled, pane, hole);
			let when = format!("step {step}, {clear:?}, closed: {closed}, hole: {hole}");
			window.is_whole(&gpu, &mut whole, &scene, &when);
			window.tells(&mut was, &when);
		}
	}
	assert_eq!(gpu.failures(), 0);
}

/// A frame is drawn and waits to be shown, and in that moment the window gets
/// larger. The frame holds buffers of the chain, so nobody can resize that one,
/// and a window with a chain of its own gets no second one while the first
/// lives. The next frame is there all the same, and Windows refused nothing.
#[test]
fn nova_a_window_that_grows_while_a_frame_waits_shows_the_next_one() {
	let gpu = Gpu::new().unwrap();
	for alone in [false, true] {
		let refused = gpu.error_scope();
		let Some(mut window) = Window::of(&gpu, Rgba::WHITE, alone) else { return };
		let (mut renderer, mut whole) = (Renderer::new(&gpu), Renderer::new(&gpu));
		let mut colors: Vec<u64> = (0..84).collect();
		for n in 0..8_usize {
			let when = format!("{n}, alone: {alone}");
			colors[n] = 500 + n as u64;
			assert_eq!(window.draws(&gpu, &mut renderer, &squares(&colors)), Presented::Shown, "{when}");
			colors[n + 20] = 600 + n as u64;
			let (waits, clear) = (squares(&colors), window.clear);
			assert!(renderer.draw(&gpu, &mut window.surface, &waits, &mut NoGlyphs, 1.0, clear), "{when}");
			assert_eq!(window.surface.inner().another(), !alone, "a second chain, {when}");
			window.becomes(&gpu, if n % 2 == 0 { [860, 700] } else { SIZE });
			if n % 4 > 1 {
				// It is still to be shown, and is too small or too large by now.
				assert_eq!(renderer.present(&gpu, &mut window.surface), Presented::Late, "{when}");
			}
			colors[n + 40] = 700 + n as u64;
			let scene = squares(&colors);
			assert_eq!(window.draws(&gpu, &mut renderer, &scene), Presented::Shown, "{when}");
			window.is_whole(&gpu, &mut whole, &scene, &when);
		}
		assert_eq!(refused.end(), Ok(()), "alone: {alone}");
		assert_eq!(gpu.failures(), 0, "alone: {alone}");
	}
}

/// Trial: how long this program and the composer were busy so far, ms.
fn busy() -> [f64; 2] {
	let ours = format!("(Get-Process -Id {}).CPU", std::process::id());
	let asks = format!("{ours}; (Get-Process dwm | Measure-Object -Property CPU -Sum).Sum");
	let said = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &asks]).output().unwrap();
	let said = String::from_utf8_lossy(&said.stdout).replace(',', ".");
	let mut said = said.split_whitespace().map(|it| it.parse::<f64>().map_or(f64::NAN, |it| it * 1e3));
	[said.next().unwrap_or(f64::NAN), said.next().unwrap_or(f64::NAN)]
}

/// Trial, red on purpose so that one can read it: a window on the screen with a square that changes and a list that rolls. The time of this
/// thread and the card for a picture, the middle of 60, and how busy this program and the composer are for one that comes each 33 ms.
#[test]
fn zz_trial_what_a_picture_takes() {
	use std::{fmt::Write as _, sync::atomic::Ordering::Relaxed, time::{Duration, Instant}};
	use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetWindowPos, ShowWindow};
	let gpu = Gpu::new().unwrap();
	let Some(mut window) = Window::new(&gpu, Rgba([0.1, 0.1, 0.1, 1.0])) else { panic!("no window here") };
	// SAFETY: its own window.
	_ = unsafe { ShowWindow(window.place.0, SW_SHOWNOACTIVATE) };
	let mut said = format!("{:?}\n", gpu.device.info());
	let list = list();
	for size in [SIZE, [1440, 900], [2560, 1440]] {
		// SAFETY: its own window.
		unsafe { SetWindowPos(window.place.0, None, 0, 0, size[0] as i32, size[1] as i32, SWP_NOACTIVATE) }.unwrap();
		window.becomes(&gpu, size);
		let mut renderer = Renderer::new(&gpu);
		let (mut scrolled, mut seed) = (0.0, 7);
		let mut colors: Vec<u64> = (0..84).collect();
		for round in 0..2 {
			for (name, seals, tells_nothing, empties) in [
				("before", true, true, false),
				("not drawn over", false, true, false),
				("and told", false, false, false),
				("and emptied by Windows", false, false, true),
			] {
				crate::EMPTIES.store(empties, Relaxed);
				crate::SEALS.store(seals, Relaxed);
				crate::TELLS_NOTHING.store(tells_nothing, Relaxed);
				write!(said, "{size:?} round {round}, {name}:").unwrap();
				for what in ["nothing", "one square", "the list"] {
					if what == "nothing" && (round > 0 || !seals) {
						continue;
					}
					let mut shows = |window: &mut Window, renderer: &mut Renderer| {
						match what {
							"nothing" => return 0.0,
							"one square" => colors[5] = next(&mut seed, 1000),
							_ => scrolled = (scrolled + 7.0) % 2000.0,
						}
						let scene = crowded(&colors, &list, scrolled, None);
						let began = Instant::now();
						assert_eq!(window.draws(&gpu, renderer, &scene), Presented::Shown);
						window.surface.settle();
						gpu.wait_idle();
						began.elapsed().as_secs_f64() * 1e3
					};
					let mut took: Vec<_> = (0..60).map(|_| shows(&mut window, &mut renderer)).collect();
					took.sort_by(f64::total_cmp);
					let from = busy();
					let began = Instant::now();
					for n in 1..=60_u32 {
						shows(&mut window, &mut renderer);
						std::thread::sleep((began + n * Duration::from_millis(33)).saturating_duration_since(Instant::now()));
					}
					let to = busy();
					let per = |i: usize| (to[i] - from[i]) / 60.0;
					let parts = window.surface.inner().shown().last().map(|it| (it.0, it.1.len()));
					write!(said, "  {what}: {:.2} ({:.2} to {:.2}), busy {:.2}, the composer {:.2} {parts:?};", took[30], took[6], took[54], per(0), per(1)).unwrap();
				}
				said.push('\n');
			}
		}
	}
	crate::EMPTIES.store(false, Relaxed);
	crate::TELLS_NOTHING.store(false, Relaxed);
	panic!("{said}");
}
