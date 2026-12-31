use std::sync::atomic::{AtomicI32, Ordering};

/// This much behind whoever starts it. Not the class for the background: that would lock a build to the small cores.
const BEHIND: libc::c_int = 5;

pub fn behind(pid: u32) {
    let Ok(group @ 2..) = libc::id_t::try_from(pid) else { return };
    // SAFETY: both take numbers only.
    unsafe { libc::setpriority(libc::PRIO_PGRP, group, libc::getpriority(libc::PRIO_PROCESS, 0) + BEHIND) };
}

pub fn goes_behind() {
    // SAFETY: both take numbers only.
    unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, libc::getpriority(libc::PRIO_PROCESS, 0) + BEHIND) };
}

/// The end that hears of the signal, for its handler, which may do nothing but write.
static SAYS: AtomicI32 = AtomicI32::new(-1);

extern "C" fn told(_: libc::c_int) {
    // SAFETY: one byte of a word that is always there, into a pipe that is never closed. A handler may write.
    unsafe { libc::write(SAYS.load(Ordering::Relaxed), b"!".as_ptr().cast(), 1) };
}

/// Who shuts the computer down tells every program to end. It still does, right after the goodbye. What this program
/// starts has the usual end again, as no handler goes through an exec. A program with an end of its own keeps that one, as a
/// server does: it says goodbye by itself.
pub fn ends() {
    // SAFETY: the system fills in what stands there now, and changes nothing.
    let own = unsafe {
        let mut is: libc::sigaction = std::mem::zeroed();
        libc::sigaction(libc::SIGTERM, std::ptr::null(), &mut is);
        is.sa_sigaction != libc::SIG_DFL
    };
    if own {
        return;
    }
    let mut pipe = [0; 2];
    // SAFETY: the system fills in two numbers, and they are marked so that no other program gets them.
    let made = unsafe {
        libc::pipe(pipe.as_mut_ptr()) == 0
            && pipe.iter().all(|it| libc::fcntl(*it, libc::F_SETFD, libc::FD_CLOEXEC) == 0)
    };
    if !made {
        return;
    }
    SAYS.store(pipe[1], Ordering::Relaxed);
    let waits = move || {
        let mut byte = 0u8;
        // SAFETY: at most one byte into one that lives until the call returns.
        while unsafe { libc::read(pipe[0], (&raw mut byte).cast(), 1) } != 1 {}
        crate::turned(crate::Turn::Goes);
        // SAFETY: both take numbers only.
        unsafe {
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            libc::kill(libc::getpid(), libc::SIGTERM);
        }
    };
    if std::thread::Builder::new().name("the end".into()).spawn(waits).is_ok() {
        // SAFETY: the handler only writes, and calls that it cuts off go on.
        unsafe {
            let mut does: libc::sigaction = std::mem::zeroed();
            does.sa_sigaction = told as extern "C" fn(libc::c_int) as usize;
            does.sa_flags = libc::SA_RESTART;
            libc::sigaction(libc::SIGTERM, &does, std::ptr::null_mut());
        }
    }
}
