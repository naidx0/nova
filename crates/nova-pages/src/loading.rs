//! From the press until a page is whole: what the engine tells of it, put together by `times.rs`.

use std::rc::Rc;
use std::time::{Duration, Instant};

use super::both::{Page, Timer};
use crate::shut::is_shut;
use crate::signs::is_door;
use crate::times::{LOOKS, Loading};
use crate::{News, site_of};

/// What this computer did since it was started, and what it could have done.
#[cfg(target_os = "macos")]
#[allow(deprecated, reason = "the other way is one more crate")]
fn could() -> Option<[u64; 2]> {
    let mut all = libc::host_cpu_load_info { cpu_ticks: [0; 4] };
    let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
    // SAFETY: room for as many numbers as it is told.
    let told = unsafe {
        libc::host_statistics64(libc::mach_host_self(), libc::HOST_CPU_LOAD_INFO, (&raw mut all).cast(), &raw mut count)
    };
    let sum: u64 = all.cpu_ticks.iter().map(|it| u64::from(*it)).sum();
    (told == libc::KERN_SUCCESS).then(|| [sum - u64::from(all.cpu_ticks[libc::CPU_STATE_IDLE as usize]), sum])
}

#[cfg(windows)]
fn could() -> Option<[u64; 2]> {
    use windows::Win32::Foundation::FILETIME;
    let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
    let ask = [&raw mut idle, &raw mut kernel, &raw mut user];
    // SAFETY: room for the three times that it writes.
    unsafe { windows::Win32::System::Threading::GetSystemTimes(Some(ask[0]), Some(ask[1]), Some(ask[2])) }.ok()?;
    let [idle, kernel, user] =
        [idle, kernel, user].map(|it| u64::from(it.dwHighDateTime) << 32 | u64::from(it.dwLowDateTime));
    // What it did for itself holds what it did not do at all.
    Some([kernel + user - idle, kernel + user])
}

impl Page {
    /// The person or an agent sends it somewhere: from here on somebody waits.
    pub fn is_sent(&self) {
        let new = Loading::new(!self.has_program(), could(), Instant::now());
        let old = self.shared.note(|board| board.log.load.replace(new));
        self.took(old, None);
    }

    pub fn load_begins(self: &Rc<Self>) {
        let now = Instant::now();
        let old = self.shared.note(|board| {
            let load = &mut board.log.load;
            let old = load.take_if(|it| !it.goes_on(now));
            load.get_or_insert_with(|| Loading::new(false, could(), now)).begins(now);
            old
        });
        self.took(old, None);
        self.work_so_far(|page, it| {
            page.shared.note(|board| board.log.load.iter_mut().for_each(|load| load.works(it, Instant::now())));
        });
    }

    /// `ok`: the page says that it is there. Else it did not come.
    pub fn load_says(self: &Rc<Self>, ok: bool) {
        if !ok {
            // Without a trouble the site only sends one on.
            return self.shared.note(|board| drop(board.log.load.take_if(|_| board.trouble.is_some())));
        }
        let at = self.at();
        // Of a door not even the name stands anywhere, nor of what an agent wrote or what lies on this computer.
        let site = site_of(&at).filter(|_| !is_door(&at) && !is_shut(&at));
        self.work_so_far(move |page, it| {
            page.shared.note(|board| {
                board.log.load.iter_mut().for_each(|load| load.says(site.clone(), it, Instant::now()));
            });
            page.looks_again();
        });
    }

    /// It was given up on the way. Its site and how long that took is all that is kept of it.
    #[cfg(target_os = "macos")]
    pub fn load_cancelled(&self, at: &str) {
        let site = site_of(at).filter(|_| !is_door(at) && !is_shut(at));
        let load = self.shared.note(|board| board.log.load.take());
        if let Some(load) = load.zip(site).map(|(load, site)| load.cancelled(site, Instant::now())) {
            self.tell(News::Took(Box::new(load)));
        }
    }

    pub fn load_asks(&self, on: bool) {
        self.shared.note(|board| board.log.load.iter_mut().for_each(|load| load.asks(on, Instant::now())));
    }

    /// The person does something there.
    pub fn load_touched(&self) {
        self.shared.note(|board| board.log.load.iter_mut().for_each(|load| load.touched = true));
    }

    fn looks_again(&self) {
        self.up.upgrade().into_iter().for_each(|inner| inner.timer(self.id, Timer::Whole, LOOKS));
    }

    pub fn load_looks(self: &Rc<Self>) {
        self.work_so_far(|page, it| {
            let rests = page.shared.note(|board| {
                let load = board.log.load.as_mut().filter(|load| load.said.is_some());
                load.map(|load| load.rests(it, Instant::now()))
            });
            match rests {
                Some(true) => page.first_seen(|page, seen| {
                    let load = page.shared.note(|board| board.log.load.take_if(|it| it.said.is_some()));
                    page.took(load, seen);
                }),
                Some(false) => page.looks_again(),
                None => {}
            }
        });
    }

    fn took(&self, load: Option<Loading>, seen: Option<Duration>) {
        let Some(load) = load else { return };
        let busy = load.could.zip(could()).map(|(then, now)| {
            (now[0].saturating_sub(then[0]) as f64 / now[1].saturating_sub(then[1]).max(1) as f64) as f32
        });
        if let Some(load) = load.whole(seen, busy) {
            self.tell(News::Took(Box::new(load)));
        }
    }
}
