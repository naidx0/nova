//! Nova: what changes on the screen together with a picture of a window, such as signs that the system plays over it. The
//! system has no moment for both, so this comes as near as it gets: the card has drawn the picture, and then comes what goes
//! before it, right before the picture itself. What goes after it waits until the picture is on the screen: the system may
//! take it some refreshes later than what is told to it at the same time.

use std::{
	sync::{Arc, Mutex, PoisonError},
	time::Duration,
};

use windows::Win32::Graphics::Dwm::DwmFlush;

/// Done on the thread that presents, or on one of its own.
pub type Does = Box<dyn FnOnce() + Send>;

/// Which window, and what is done before and after its next picture.
static NEXT: Mutex<Vec<(isize, [Option<Does>; 2])>> = Mutex::new(vec![]);

/// Does the first right before the next picture of `window` (its `HWND`) is presented, and the second as soon as
/// somebody can see that picture.
pub fn with_next_picture(window: isize, does: [Option<Does>; 2]) {
	if does.iter().any(Option::is_some) {
		NEXT
			.lock()
			.unwrap_or_else(PoisonError::into_inner)
			.push((window, does));
	}
}

/// What waits for a picture of `window`, in the order it came.
pub(super) fn take(window: isize) -> Vec<[Option<Does>; 2]> {
	let mut next = NEXT.lock().unwrap_or_else(PoisonError::into_inner);
	next
		.extract_if(.., |it| it.0 == window)
		.map(|it| it.1)
		.collect()
}

/// Does `all` once `shown` says that the picture is on the screen, and lets nobody wait for that. It asks after each refresh.
/// Where the system does not tell it (`None`), a picture is there after three of them, and later than after `MOST` it does
/// not come at all.
pub(super) fn once_shown(all: Vec<Does>, shown: impl Fn() -> Option<bool> + Send + 'static) {
	const MOST: usize = 12;
	if all.is_empty() {
		return;
	}
	let all = Arc::new(Mutex::new(all));
	let does = |all: &Mutex<Vec<Does>>| {
		std::mem::take(&mut *all.lock().unwrap_or_else(PoisonError::into_inner))
			.into_iter()
			.for_each(|does| does());
	};
	let theirs = all.clone();
	let waits = move || {
		for n in 0..MOST {
			// SAFETY: waits for the next refresh. Without a screen it says no at once.
			if unsafe { DwmFlush() }.is_err() {
				std::thread::sleep(Duration::from_millis(16));
			}
			if shown().unwrap_or(n >= 2) {
				break;
			}
		}
		does(&theirs);
	};
	// A system without room refuses a thread. Then it is done at once.
	if std::thread::Builder::new()
		.name("nova-beside".into())
		.spawn(waits)
		.is_err()
	{
		does(&all);
	}
}
