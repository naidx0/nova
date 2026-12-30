//! Nova: what changes on the screen together with a picture of a window, such as signs that the system plays over it. The
//! system has no moment for both, so this comes as near as it gets: the card has drawn the picture, and then come what goes
//! before it, the picture, and what goes after it, right behind each other.

use std::sync::{Mutex, PoisonError};

/// Done on the thread that presents.
pub type Does = Box<dyn FnOnce() + Send>;

/// Which window, and what is done before and after its next picture.
static NEXT: Mutex<Vec<(isize, [Option<Does>; 2])>> = Mutex::new(vec![]);

/// Does the first right before the next picture of `window` (its `HWND`) is presented, and the second right after.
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
