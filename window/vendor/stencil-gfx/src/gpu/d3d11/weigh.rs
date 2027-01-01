//! Nova: what each drawing program takes of the memory of this process, as the driver translates it for its first draw.
//! Only where somebody asks: `NOVA_PROGRAMS` names the file that it writes, a line for each.

use std::{
	fs::File,
	io::Write,
	sync::LazyLock,
	time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use parking_lot::Mutex;
use stencil_hash::HashSet;
use windows::Win32::System::Memory::{
	MEM_COMMIT, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, VirtualQuery,
};

pub(super) struct Weigh {
	to:   File,
	seen: HashSet<String>,
}

static WEIGH: LazyLock<Option<Mutex<Weigh>>> = LazyLock::new(|| {
	let to = File::options().create(true).append(true).open(std::env::var_os("NOVA_PROGRAMS")?).ok()?;
	Some(Mutex::new(Weigh { to, seen: HashSet::default() }))
});

pub(super) fn asked() -> bool {
	WEIGH.is_some()
}

/// Pieces of 64 KB that the program asked for one by one, and all bytes that are its own.
pub fn pieces() -> (usize, usize) {
	let (mut at, mut pieces, mut bytes) = (0_usize, 0, 0);
	let mut last = (0_usize, 0_usize);
	let mut it = MEMORY_BASIC_INFORMATION::default();
	// SAFETY: it only asks, and writes no more than the one record.
	while unsafe { VirtualQuery(Some(at as *const _), &raw mut it, size_of_val(&it)) } != 0 {
		if it.State == MEM_COMMIT && it.Type == MEM_PRIVATE {
			bytes += it.RegionSize;
			let whole = it.AllocationBase as usize;
			if it.Protect == PAGE_READWRITE && it.RegionSize == 1 << 16 && it.BaseAddress as usize == whole {
				pieces += 1;
				last = (whole, pieces);
			} else if last.0 == whole && whole != 0 {
				// It goes on behind the first part, so it is no piece of its own.
				pieces -= 1;
				last.0 = 0;
			}
		}
		at = it.BaseAddress as usize + it.RegionSize;
	}
	(pieces, bytes)
}

/// The same once nobody translates any more.
pub fn settled() -> (usize, usize) {
	let (mut was, until) = (pieces(), Instant::now() + Duration::from_millis(400));
	loop {
		std::thread::sleep(Duration::from_millis(12));
		let is = pieces();
		if is == was || Instant::now() > until {
			return is;
		}
		was = is;
	}
}

pub(super) fn now() -> u128 {
	SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()
}

/// Draws, and weighs what that brought when nothing was drawn in this way before.
pub(super) fn draws(what: impl FnOnce() -> String, flush: impl Fn(), draw: impl FnOnce()) {
	let Some(weigh) = &*WEIGH else { return draw() };
	let what = what();
	let mut weigh = weigh.lock();
	if weigh.seen.contains(&what) {
		return draw();
	}
	flush();
	let before = settled();
	let begun = Instant::now();
	draw();
	let took = begun.elapsed();
	flush();
	let after = settled();
	let line = format!(
		"DRAW {} {:+} pieces {:+} KB {:.2} ms {what}",
		now(),
		after.0 as i64 - before.0 as i64,
		(after.1 as i64 - before.1 as i64) / 1000,
		took.as_secs_f64() * 1000.0,
	);
	let _ = writeln!(weigh.to, "{line}");
	weigh.seen.insert(what);
}

/// Makes one, and weighs it. One after the other, so that each has its own.
pub(super) fn makes<T>(what: impl FnOnce() -> String, make: impl FnOnce() -> T) -> T {
	let Some(weigh) = &*WEIGH else { return make() };
	let mut weigh = weigh.lock();
	let before = pieces();
	let begun = Instant::now();
	let made = make();
	let took = begun.elapsed();
	let after = pieces();
	let line = format!(
		"MAKE {} {:+} pieces {:+} KB {:.2} ms {}",
		now(),
		after.0 as i64 - before.0 as i64,
		(after.1 as i64 - before.1 as i64) / 1000,
		took.as_secs_f64() * 1000.0,
		what(),
	);
	let _ = writeln!(weigh.to, "{line}");
	made
}
