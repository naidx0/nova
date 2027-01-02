use super::{NOT_OURS, Pty, Shell, ours};
use nova_model::terminal::Size;
use std::{
    ffi::{CStr, OsStr, OsString},
    fs::File,
    io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{ffi::OsStrExt, process::CommandExt},
    },
    path::PathBuf,
    process::{Child, Command},
    ptr,
    sync::{Arc, Mutex, PoisonError},
};

pub struct Hold {
    master: File,
    program: i32,
    over: Over,
}

/// Whether the shell was waited for. From then on its number can belong to somebody else, so whoever ends it holds this.
type Over = Arc<Mutex<bool>>;

pub struct Wait(Child, Over);

impl Wait {
    pub fn done(mut self) -> Option<i32> {
        // Its number stays its own until it is taken away below.
        // SAFETY: the record is plain numbers, and the call only fills it.
        unsafe {
            let mut it: libc::siginfo_t = std::mem::zeroed();
            while libc::waitid(libc::P_PID, self.0.id(), &raw mut it, libc::WEXITED | libc::WNOWAIT) != 0
                && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
            {}
        }
        let mut over = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        *over = true;
        self.0.wait().ok()?.code()
    }
}

impl Hold {
    /// The number of the shell.
    pub fn program(&self) -> u32 {
        self.program as u32
    }

    pub fn resize(&self, size: Size) {
        let size = window(size);
        // SAFETY: the descriptor is open as long as `self`, and the call only reads `size`.
        unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &raw const size) };
    }

    /// As when a terminal is closed: everybody in it hears that it is gone.
    pub fn hang_up(&self) {
        let over = self.over.lock().unwrap_or_else(PoisonError::into_inner);
        if *over {
            return;
        }
        // SAFETY: takes numbers only. The shell was not waited for, so its number is still its own.
        unsafe {
            let front = libc::tcgetpgrp(self.master.as_raw_fd());
            if front > 1 && front != self.program {
                libc::kill(-front, libc::SIGHUP);
            }
            libc::kill(-self.program, libc::SIGHUP);
            libc::kill(-self.program, libc::SIGCONT);
        }
    }

    /// For one that did not listen.
    pub fn kill(&self) {
        let over = self.over.lock().unwrap_or_else(PoisonError::into_inner);
        if *over {
            return;
        }
        // SAFETY: as above.
        unsafe { libc::kill(-self.program, libc::SIGKILL) };
    }

    /// The number of what has the keyboard, when that is not the shell.
    fn front(&self) -> Option<i32> {
        // SAFETY: the descriptor is open as long as `self`.
        let front = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
        (front > 0 && front != self.program).then_some(front)
    }

    /// Something else than the shell has the keyboard: a command runs.
    pub fn busy(&self) -> bool {
        self.front().is_some()
    }

    /// Only what has the keyboard counts here, so nothing has to be told apart.
    pub fn rests(&self) {}

    /// And what that is called.
    pub fn runs(&self) -> Option<String> {
        called(self.front()?)
    }

    /// What the shell process itself is called now, in case the profile used `exec` to replace it.
    pub fn shell_name(&self) -> Option<String> {
        called(self.program)
    }

    /// Where the shell is.
    pub fn folder(&self) -> Option<PathBuf> {
        folder(self.program as u32)
    }
}

#[cfg(target_os = "macos")]
fn called(program: i32) -> Option<String> {
    let mut name = [0u8; 64];
    // SAFETY: it fills at most the size that it is told, and says how much it filled.
    let long = unsafe { libc::proc_name(program, name.as_mut_ptr().cast(), name.len() as u32) };
    let name = String::from_utf8_lossy(name.get(..usize::try_from(long).ok()?)?).into_owned();
    (!name.is_empty()).then_some(name)
}

#[cfg(not(target_os = "macos"))]
fn called(program: i32) -> Option<String> {
    let name = std::fs::read_to_string(format!("/proc/{program}/comm")).ok()?;
    Some(name.trim_end().to_owned()).filter(|it| !it.is_empty())
}

/// Where the program with this number is.
#[cfg(target_os = "macos")]
pub fn folder(program: u32) -> Option<PathBuf> {
    // SAFETY: the struct is plain numbers and letters, the call fills at most its size and says how much it filled, and the
    // path in it ends with a zero.
    unsafe {
        let mut it: libc::proc_vnodepathinfo = std::mem::zeroed();
        let size = size_of_val(&it) as i32;
        let got = libc::proc_pidinfo(program as i32, libc::PROC_PIDVNODEPATHINFO, 0, (&raw mut it).cast(), size);
        let path = CStr::from_ptr((&raw const it.pvi_cdir.vip_path).cast());
        (got == size && !path.is_empty()).then(|| OsStr::from_bytes(path.to_bytes()).into())
    }
}

#[cfg(not(target_os = "macos"))]
pub fn folder(program: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{program}/cwd")).ok()
}

fn window(size: Size) -> libc::winsize {
    libc::winsize { ws_row: size.rows, ws_col: size.cols, ws_xpixel: 0, ws_ypixel: 0 }
}

fn open(size: Size) -> io::Result<(OwnedFd, OwnedFd)> {
    let (mut master, mut slave, mut size) = (-1, -1, window(size));
    // macOS gives two that open at the same time the same number and fails for one of them, with a code that is not for
    // programs. The next try has another number.
    let mut tries = 0;
    // SAFETY: the pointers are to locals that outlive the call; no name and no settings are asked for.
    while unsafe { libc::openpty(&raw mut master, &raw mut slave, ptr::null_mut(), ptr::null_mut(), &raw mut size) }
        != 0
    {
        let why = io::Error::last_os_error();
        tries += 1;
        if tries > 8 || matches!(why.raw_os_error(), Some(libc::EMFILE | libc::ENFILE | libc::EAGAIN)) {
            return Err(why);
        }
    }
    // SAFETY: both are open, new, and nobody else's.
    let both = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    for fd in [&both.0, &both.1] {
        // SAFETY: the descriptor is open. Without this every other program that Nova starts would hold the terminal.
        if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(both)
}

/// Erasing in a line that no program edits takes whole letters, not bytes.
fn letters(slave: &OwnedFd) {
    // SAFETY: `termios` is plain numbers, and both calls only use it and an open descriptor.
    unsafe {
        let mut settings: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(slave.as_raw_fd(), &raw mut settings) == 0 {
            settings.c_iflag |= libc::IUTF8;
            libc::tcsetattr(slave.as_raw_fd(), libc::TCSANOW, &raw const settings);
        }
    }
}

pub fn start(shell: &Shell, size: Size) -> io::Result<Pty> {
    let (master, slave) = nova_first::alone(|| open(size))?;
    letters(&slave);
    let mut command = Command::new(&shell.program);
    command.args(&shell.args).stdin(slave.try_clone()?).stdout(slave.try_clone()?).stderr(slave);
    if shell.login {
        let mut name = OsString::from("-");
        name.push(shell.program.file_name().unwrap_or(OsStr::new("sh")));
        command.arg0(name);
    }
    if let Some(folder) = &shell.folder {
        command.current_dir(folder).env("PWD", folder);
    }
    NOT_OURS.iter().for_each(|name| _ = command.env_remove(name));
    command.envs(ours());
    if ["LC_ALL", "LC_CTYPE", "LANG"].iter().all(|name| std::env::var_os(name).is_none()) {
        // A program that was not started from a terminal has none, and then every letter but English is a question mark.
        command.env("LC_CTYPE", if cfg!(target_os = "macos") { "UTF-8" } else { "C.UTF-8" });
    }
    // SAFETY: only calls that are allowed between fork and exec, on numbers.
    unsafe {
        command.pre_exec(|| {
            for signal in [libc::SIGCHLD, libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM, libc::SIGTSTP] {
                libc::signal(signal, libc::SIG_DFL);
            }
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY.into(), 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            nova_first::goes_behind();
            Ok(())
        });
    }
    let child = nova_first::alone(|| command.spawn())?;
    // The command still holds the program's end, and then nobody would hear when the last program lets go of it.
    drop(command);
    let (master, over) = (File::from(master), Over::default());
    Ok(Pty {
        output: master.try_clone()?,
        input: master.try_clone()?,
        hold: Hold { master, program: child.id() as i32, over: over.clone() },
        wait: super::Wait(Wait(child, over)),
    })
}

/// The shell of the person's account.
pub fn usual() -> PathBuf {
    if let Some(shell) = std::env::var_os("SHELL").filter(|s| !s.is_empty()) {
        return shell.into();
    }
    let mut buffer = [0; 4096];
    let mut found = ptr::null_mut();
    // SAFETY: a `passwd` is plain numbers and pointers; the call fills it with pointers into `buffer`, which lives on
    // until the path is copied out.
    unsafe {
        let mut entry: libc::passwd = std::mem::zeroed();
        let (into, size) = (buffer.as_mut_ptr(), buffer.len());
        libc::getpwuid_r(libc::getuid(), &raw mut entry, into, size, &raw mut found);
        if !found.is_null() && !entry.pw_shell.is_null() && *entry.pw_shell != 0 {
            return OsStr::from_bytes(CStr::from_ptr(entry.pw_shell).to_bytes()).into();
        }
    }
    "/bin/sh".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shell has ended, and before anybody heard of that its number went to a program of the person.
    #[test]
    fn who_has_the_number_of_a_shell_that_is_over_is_not_ended() {
        let mut theirs = Command::new("/bin/sleep").arg("60").process_group(0).spawn().unwrap();
        let over = Over::default();
        assert_eq!(Wait(Command::new("/usr/bin/true").spawn().unwrap(), over.clone()).done(), Some(0));
        let (master, _slave) = open(Size::default()).unwrap();
        let hold = Hold { master: master.into(), program: theirs.id() as i32, over };
        hold.hang_up();
        hold.kill();
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(theirs.try_wait().unwrap().is_none(), "it was ended");
        Hold { over: Over::default(), ..hold }.kill();
        assert_eq!(theirs.wait().unwrap().code(), None);
    }
}
