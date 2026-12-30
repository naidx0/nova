//! When one of these programs ends, said by the system itself. So nobody has to look again and again whether they are still there.

use crate::runs::Proc;

/// Comes when the first of them has ended, and at once when one had before. `None`: of one of them the system does not say it.
/// Nothing is left of the question when nobody waits any longer.
pub fn first(all: &[Proc]) -> Option<impl Future<Output = ()> + Send + use<>> {
    let asked = system::Ends::of(all)?;
    Some(async move { asked.first().await })
}

#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use super::Proc;
    use crate::runs;
    use std::{
        future::poll_fn,
        os::fd::{FromRawFd as _, OwnedFd},
        task::Poll,
    };
    use tokio::io::{Interest, unix::AsyncFd};

    /// One of each program, which can be read when that has ended. None: one had already.
    pub struct Ends(Option<Vec<AsyncFd<OwnedFd>>>);

    impl Ends {
        pub fn of(all: &[Proc]) -> Option<Self> {
            let mut open = vec![];
            for it in all {
                // SAFETY: takes numbers only.
                let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, it.id as i32, 0) } as i32;
                if fd < 0 {
                    let gone = std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
                    return gone.then_some(Self(None));
                }
                // SAFETY: it was just given to us and is nobody else's.
                let fd = unsafe { OwnedFd::from_raw_fd(fd) };
                // Looked at after it was opened: the number may be somebody else's by now.
                if runs::born(it.id) != Some(it.born) {
                    return Some(Self(None));
                }
                // SAFETY: it owns what it watches, and nobody closes that before.
                open.push(unsafe { AsyncFd::register_with_interest(fd, Interest::READABLE) }.ok()?);
            }
            Some(Self(Some(open)))
        }

        pub async fn first(self) {
            let Some(open) = self.0 else { return };
            poll_fn(|cx| {
                let ended = open.iter().any(|it| it.poll_read_ready(cx).is_ready());
                if ended { Poll::Ready(()) } else { Poll::Pending }
            })
            .await;
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::Proc;
    use crate::runs;
    use std::{
        mem::zeroed,
        os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd},
        ptr::{null, null_mut},
    };
    use tokio::io::{Interest, unix::AsyncFd};

    /// A queue that can be read when one of them has ended. None: one had already.
    pub struct Ends(Option<AsyncFd<OwnedFd>>);

    impl Ends {
        pub fn of(all: &[Proc]) -> Option<Self> {
            // SAFETY: takes nothing.
            let queue = Some(unsafe { libc::kqueue() }).filter(|it| *it >= 0)?;
            // SAFETY: it was just given to us and is nobody else's.
            let queue = unsafe { OwnedFd::from_raw_fd(queue) };
            // SAFETY: takes numbers only. No program that is started gets it.
            unsafe { libc::fcntl(queue.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
            for it in all {
                // SAFETY: a record of numbers, and one that is all zero is a valid one.
                let mut wants: libc::kevent = unsafe { zeroed() };
                (wants.ident, wants.filter) = (it.id as usize, libc::EVFILT_PROC);
                (wants.flags, wants.fflags) = (libc::EV_ADD, libc::NOTE_EXIT);
                // SAFETY: one record goes in and none comes out.
                if unsafe { libc::kevent(queue.as_raw_fd(), &raw const wants, 1, null_mut(), 0, null()) } < 0 {
                    let gone = std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
                    return gone.then_some(Self(None));
                }
                // Looked at after it was asked for: the number may be somebody else's by now.
                if runs::born(it.id) != Some(it.born) {
                    return Some(Self(None));
                }
            }
            // SAFETY: it owns what it watches, and nobody closes that before.
            Some(Self(Some(unsafe { AsyncFd::register_with_interest(queue, Interest::READABLE) }.ok()?)))
        }

        pub async fn first(self) {
            if let Some(queue) = self.0 {
                _ = queue.readable().await;
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use super::Proc;
    use crate::runs;
    use std::{
        ffi::c_void,
        os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle},
        ptr::null_mut,
        sync::Arc,
    };
    use tokio::sync::Notify;
    use windows_sys::Win32::{
        Foundation::{ERROR_INVALID_PARAMETER, GetLastError, HANDLE, INVALID_HANDLE_VALUE},
        System::Threading::{
            INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, RegisterWaitForSingleObject, UnregisterWaitEx,
            WT_EXECUTEINWAITTHREAD, WT_EXECUTEONLYONCE,
        },
    };

    /// The system waits for each of them on a thread of its own, up to 63 on one. None: one had ended already.
    pub struct Ends(Option<(Vec<Wait>, Arc<Notify>)>);

    /// The question goes first, then the handle, and what the answer writes to last.
    struct Wait {
        asked: HANDLE,
        _program: OwnedHandle,
        _told: Arc<Notify>,
    }

    // SAFETY: a handle is a number that any thread may give back.
    unsafe impl Send for Wait {}

    impl Drop for Wait {
        fn drop(&mut self) {
            // SAFETY: it was asked for once and is taken back once. It comes back only when no answer runs any more.
            unsafe { UnregisterWaitEx(self.asked, INVALID_HANDLE_VALUE) };
        }
    }

    unsafe extern "system" fn ended(told: *mut c_void, _: bool) {
        // SAFETY: `Wait` keeps it until no answer can come any more.
        unsafe { &*told.cast::<Notify>() }.notify_one();
    }

    impl Ends {
        pub fn of(all: &[Proc]) -> Option<Self> {
            let (mut waits, told) = (vec![], Arc::new(Notify::new()));
            for it in all {
                // SAFETY: the handle is checked, and closed when it goes. The pointer lives as long as the question.
                unsafe {
                    let open = OpenProcess(PROCESS_SYNCHRONIZE, 0, it.id);
                    if open.is_null() {
                        return (GetLastError() == ERROR_INVALID_PARAMETER).then_some(Self(None));
                    }
                    let program = OwnedHandle::from_raw_handle(open);
                    // Looked at after it was opened: the number may be somebody else's by now.
                    if runs::born(it.id) != Some(it.born) {
                        return Some(Self(None));
                    }
                    let (mut asked, how) = (null_mut(), WT_EXECUTEONLYONCE | WT_EXECUTEINWAITTHREAD);
                    let to = Arc::as_ptr(&told).cast();
                    if RegisterWaitForSingleObject(
                        &raw mut asked,
                        program.as_raw_handle(),
                        Some(ended),
                        to,
                        INFINITE,
                        how,
                    ) == 0
                    {
                        return None;
                    }
                    waits.push(Wait { asked, _program: program, _told: told.clone() });
                }
            }
            Some(Self(Some((waits, told))))
        }

        pub async fn first(self) {
            if let Some((_waits, told)) = &self.0 {
                told.notified().await;
            }
        }
    }
}
