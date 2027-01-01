//! Nova: a window on Windows draws into the very buffers that it shows
//! (`canvas/onto.rs`), as one on a Mac does (`nova_tests.rs`).

use std::num::NonZeroIsize;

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
	Gpu, Presented, Renderer, Scene, Surface,
	nova_scenes::{NoGlyphs, SIZE, crowded, list, next, squares},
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
	_place:  Place,
	size:    [u32; 2],
	clear:   Rgba,
	/// Nothing behind it comes through, whatever its ground is.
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
		let mut window = Self { surface, _place: place, size: SIZE, clear, closed: false };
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
				assert_eq!(a, 255, "{when}, at {},{}", n % wide, n / wide);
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

/// A window that is not seen through is made opaque before it is shown, which
/// was a draw over all of it for a caret too. Now that is done where the frame
/// changed, and Windows hears that no more is new: it passes that on to another
/// computer. A frame that was drawn and never shown counts with the next.
#[test]
fn nova_no_more_is_sealed_and_told_than_what_changed() {
	let gpu = Gpu::new().unwrap();
	// Its ground is not opaque, so one sees what nobody sealed.
	let Some(mut window) = Window::new(&gpu, GLASS) else { return };
	window.closes(&gpu, true);
	let (mut renderer, mut whole) = (Renderer::new(&gpu), Renderer::new(&gpu));
	let mut colors: Vec<u64> = (0..84).collect();
	for n in 0..20_usize {
		colors[n % 7] = 500 + n as u64;
		let skips = n % 5 == 4;
		if skips {
			let (scene, clear) = (squares(&colors), window.clear);
			assert!(renderer.draw(&gpu, &mut window.surface, &scene, &mut NoGlyphs, 1.0, clear));
			colors[30 + n] = 600;
		}
		let scene = squares(&colors);
		assert_eq!(window.draws(&gpu, &mut renderer, &scene), Presented::Shown, "{n}");
		window.is_whole(&gpu, &mut whole, &scene, &format!("frame {n}"));
		let (one, [sealed, told]) = (40 * 30, window.surface.inner().took());
		if n == 0 {
			assert_eq!((sealed, told), (900 * 640, 0), "the first is new everywhere");
		} else {
			let most = if skips { 3 * one } else { 2 * one };
			assert!((one..most).contains(&told), "frame {n}: told of {told}");
			// Until each of the buffers was sealed as a whole.
			assert!(n < 4 || sealed == told, "frame {n}: {sealed} sealed, told of {told}");
		}
	}
	assert_eq!(gpu.failures(), 0);
}

/// Every buffer that shows holds the same as one that was drawn whole, however
/// far it was behind: after small changes, large ones, none, frames that were
/// drawn and never shown, another size, and what the same canvas draws between.
#[test]
fn nova_a_buffer_brought_up_to_date_shows_the_same_as_a_whole_one() {
	let gpu = Gpu::new().unwrap();
	for (clear, closed) in [(Rgba::WHITE, true), (GLASS, false), (GLASS, true)] {
		let Some(mut window) = Window::new(&gpu, clear) else { return };
		window.closes(&gpu, closed);
		let (mut renderer, mut whole) = (Renderer::new(&gpu), Renderer::new(&gpu));
		let mut colors: Vec<u64> = (0..84).collect();
		let (list, mut scrolled, mut pane) = (list(), 0.0, None);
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
				match next(&mut seed, 6) {
					0 => scrolled = next(&mut seed, 2400) as f32,
					1 => scrolled += 7.0,
					2 => pane = Some(next(&mut seed, 400) as f32),
					3 => pane = None,
					_ => {},
				}
				let scene = crowded(&colors, &list, scrolled, pane);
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
						// Seen through for a moment, in the same buffers.
						for opaque in [false, closed] {
							window.closes(&gpu, opaque);
							if next(&mut seed, 2) == 0 {
								let scene = crowded(&colors, &list, scrolled, pane);
								window.draws(&gpu, &mut renderer, &scene);
							}
						}
					},
					_ => {},
				}
				let scene = crowded(&colors, &list, scrolled, pane);
				let shown = window.draws(&gpu, &mut renderer, &scene);
				assert_eq!(shown, Presented::Shown, "step {step}");
			}
			let scene = crowded(&colors, &list, scrolled, pane);
			let when = format!("step {step}, {clear:?}, closed: {closed}");
			window.is_whole(&gpu, &mut whole, &scene, &when);
		}
	}
	assert_eq!(gpu.failures(), 0);
}

/// A frame is drawn and waits to be shown, and in that moment the window gets
/// larger. The frame holds buffers of the chain, so nobody can resize that one,
/// and a window with a chain of its own gets no second one while the first
/// lives. The next frame is there all the same, and nothing failed.
#[test]
fn nova_a_window_that_grows_while_a_frame_waits_shows_the_next_one() {
	let gpu = Gpu::new().unwrap();
	for alone in [false, true] {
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
		assert_eq!(gpu.failures(), 0, "alone: {alone}");
	}
}

/// Trial: a part is emptied with a program, as before.
pub static PROGRAM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Trial: all of each frame is sealed, as before.
pub static ALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Trial: a window with a chain of its own asks for a second one while the first lives, as before.
pub static NO_MEND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Trial, red on purpose so that one can read it: the window that grows, without its mend.
#[test]
fn zz_trial_the_window_that_grows_without_its_mend() {
	NO_MEND.store(true, std::sync::atomic::Ordering::Relaxed);
	let said = std::panic::catch_unwind(nova_a_window_that_grows_while_a_frame_waits_shows_the_next_one);
	let said = said.map_err(|it| it.downcast::<String>().map_or_else(|_| "something else".into(), |it| *it));
	panic!("without the mend: {said:?}");
}

/// Trial: how long the composer of Windows was busy so far, ms.
fn composer() -> f64 {
	let asks = "(Get-Process dwm | Measure-Object -Property CPU -Sum).Sum";
	let said = std::process::Command::new("powershell").args(["-NoProfile", "-Command", asks]).output().unwrap();
	let said = String::from_utf8_lossy(&said.stdout).trim().replace(',', ".");
	said.parse::<f64>().map_or(f64::NAN, |it| it * 1e3)
}

/// Trial: how long this program was busy so far, all of its threads, ms.
fn ours() -> f64 {
	let asks = format!("(Get-Process -Id {}).CPU", std::process::id());
	let said = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &asks]).output().unwrap();
	let said = String::from_utf8_lossy(&said.stdout).trim().replace(',', ".");
	said.parse::<f64>().map_or(f64::NAN, |it| it * 1e3)
}

/// Trial, red on purpose so that one can read it: a window on the screen with a caret that blinks, a square that changes and a list that
/// rolls. How busy this program and the composer are for one picture, each way by turns. ms.
#[test]
fn zz_trial_what_the_composer_takes() {
	use std::{fmt::Write as _, sync::atomic::Ordering::Relaxed};
	use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindow};
	let gpu = Gpu::new().unwrap();
	let ground = Rgba([0.1, 0.1, 0.1, 0.997]);
	let Some(mut window) = Window::new(&gpu, ground) else { panic!("no window here") };
	window.closes(&gpu, true);
	// SAFETY: its own window.
	_ = unsafe { ShowWindow(window._place.0, SW_SHOWNOACTIVATE) };
	let mut said = format!("{:?}\n", gpu.device.info());
	for size in [SIZE, [1440, 900]] {
		window.becomes(&gpu, size);
		// SAFETY: its own window.
		unsafe {
			windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
				window._place.0,
				None,
				0,
				0,
				size[0] as i32,
				size[1] as i32,
				windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
			)
		}
		.unwrap();
		let mut renderer = Renderer::new(&gpu);
		let (list, mut scrolled, mut seed) = (list(), 0.0, 7);
		let mut colors: Vec<u64> = (0..84).collect();
		for round in 0..3 {
			for (program, all) in [(true, true), (false, true), (true, false), (false, false)] {
				PROGRAM.store(program, Relaxed);
				ALL.store(all, Relaxed);
				write!(said, "{size:?} round {round}, emptied by {}, sealed and told {}:", if program { "a program" } else { "Windows" }, if all { "all" } else { "in part" }).unwrap();
				for (what, pictures) in [("nothing", 0), ("one square", 120), ("the list", 120)] {
					let (from, began) = ([ours(), composer()], std::time::Instant::now());
					for _ in 0..pictures {
						match what {
							"one square" => colors[5] = next(&mut seed, 1000),
							_ => scrolled = (scrolled + 7.0) % 2000.0,
						}
						let scene = crowded(&colors, &list, scrolled, None);
						assert_eq!(window.draws(&gpu, &mut renderer, &scene), Presented::Shown);
					}
					if pictures == 0 {
						std::thread::sleep(std::time::Duration::from_secs(2));
					}
					window.surface.settle();
					gpu.wait_idle();
					let took = began.elapsed().as_secs_f64() * 1e3;
					let to = [ours(), composer()];
					let n = f64::from(pictures.max(1));
					let [sealed, told] = window.surface.inner().took();
					write!(said, "  {what}: ours {:.2}, the composer {:.2}, {:.1} apart ({sealed} sealed, {told} told)", (to[0] - from[0]) / n, (to[1] - from[1]) / n, took / n).unwrap();
				}
				said.push('\n');
			}
		}
	}
	panic!("{said}");
}

/// Trial, red on purpose so that one can read it: what a picture takes, each way by turns. ms, the middle of 60.
#[test]
fn zz_trial_what_a_part_takes() {
	use std::{fmt::Write as _, sync::atomic::Ordering::Relaxed, time::Instant};
	let gpu = Gpu::new().unwrap();
	let ground = Rgba([0.1, 0.1, 0.1, 0.997]);
	let Some(mut window) = Window::new(&gpu, ground) else { panic!("no window here") };
	window.closes(&gpu, true);
	let mut said = format!("{:?}\n", gpu.device.info());
	for size in [SIZE, [1440, 900], [2560, 1440]] {
		window.becomes(&gpu, size);
		let mut renderer = Renderer::new(&gpu);
		let (list, mut scrolled, mut seed) = (list(), 0.0, 7);
		let mut colors: Vec<u64> = (0..84).collect();
		for round in 0..3 {
			for (program, all) in [(true, true), (false, true), (true, false), (false, false)] {
				PROGRAM.store(program, Relaxed);
				ALL.store(all, Relaxed);
				write!(said, "{size:?} round {round}, emptied by {}, sealed {}:", if program { "a program" } else { "Windows" }, if all { "all" } else { "in part" }).unwrap();
				for what in ["one square", "the list", "every square"] {
					let mut took = vec![];
					for _ in 0..60 {
						match what {
							"one square" => colors[5] = next(&mut seed, 1000),
							"the list" => scrolled = (scrolled + 7.0) % 2000.0,
							_ => colors.iter_mut().for_each(|it| *it = next(&mut seed, 1000)),
						}
						let scene = crowded(&colors, &list, scrolled, None);
						let began = Instant::now();
						assert_eq!(window.draws(&gpu, &mut renderer, &scene), Presented::Shown);
						window.surface.settle();
						gpu.wait_idle();
						took.push(began.elapsed().as_secs_f64() * 1e3);
					}
					took.sort_by(f64::total_cmp);
					let [sealed, told] = window.surface.inner().took();
					write!(said, "  {what} {:.2} ({:.2} to {:.2}; {sealed} sealed, {told} told)", took[30], took[6], took[54]).unwrap();
				}
				said.push('\n');
			}
		}
	}
	panic!("{said}");
}
