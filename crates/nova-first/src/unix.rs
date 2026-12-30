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
