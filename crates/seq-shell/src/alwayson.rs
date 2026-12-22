//! Always-on (543; docs/design/device-to-device.md, "What is wrong" 7). Start at login writes and removes the
//! app's own value under the current user's Run key (macOS: a LaunchAgent, Linux: XDG autostart; 648) with `--persist` (no admin, no service); Keep awake
//! holds the power request only on mains during work or with the explicit always-on choice.
//! The registry and the power call sit behind [`Os`]; tests drive a fake.

use sequence_core::sync::Mutex;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sequence_core::brand::PRODUCT;
use sequence_core::fsx::{read_capped, Capped};
use sequence_core::Store;

use crate::live::Live;
use crate::{e, Api, R};

/// The app_kv key the Keep awake choice keeps.
const KEEP_AWAKE: &str = "alwayson.keep_awake";
/// The app_kv key that says who owns Start at login while this computer is the host: `nova` turned it on, so leaving
/// host turns it off; `person` had it on or switched it, so it stays as they set it. No key: not the host.
const HOST_LOGIN: &str = "alwayson.host_login";
/// Safety check interval while a holder child process is live or a refused hold is retrying; never armed at idle.
const TICK: Duration = Duration::from_secs(5);
const ID: &str = "app.sequence.next";
const ENTRY_MAX: usize = 64 * 1024;
static HOLDER: Mutex<Option<Child>> = Mutex::new(None);

/// What the two switches act on: the Run key for Start at login, the power request for Keep awake.
pub trait Os: Send + Sync {
    /// The command our Run value starts (`None`: no value of ours).
    fn at_login(&self) -> R<Option<String>>;
    /// `Some(exe)` registers `exe --persist` at login, `None` removes our entry; a refusal is one plain line.
    fn set_at_login(&self, exe: Option<&Path>) -> R<()>;
    /// Hold the power request or let it go: system-required only, the display may still sleep.
    fn stay_awake(&self, on: bool) -> R<()>;
    fn mains(&self) -> bool {
        true
    }
}

#[cfg(windows)]
mod win {
    use super::R;
    use sequence_core::brand::PRODUCT;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
    use windows::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ,
    };

    /// The Run key the login reads (the current user's: never admin, never a service).
    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// The value the app writes there.
    const RUN_VALUE: &str = PRODUCT;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn line(e: WIN32_ERROR) -> String {
        windows::core::Error::from(e).message()
    }

    /// Our own value under the login's Run key (`None`: absent).
    pub fn at_login() -> R<Option<String>> {
        let (sub, name) = (wide(RUN_KEY), wide(RUN_VALUE));
        let get = |buf: Option<*mut core::ffi::c_void>, len: &mut u32| unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(sub.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                buf,
                Some(len),
            )
        };
        let mut len = 0u32;
        match get(None, &mut len) {
            ERROR_SUCCESS => {}
            ERROR_FILE_NOT_FOUND => return Ok(None),
            e => return Err(line(e)),
        }
        let mut buf = vec![0u16; len.div_ceil(2) as usize + 1];
        get(Some(buf.as_mut_ptr() as _), &mut len)
            .ok()
            .map_err(|e| e.message())?;
        Ok(Some(
            String::from_utf16_lossy(&buf)
                .trim_end_matches('\0')
                .to_string(),
        ))
    }

    /// `Some` writes our Run value, `None` removes it.
    pub fn set_at_login(command: Option<&str>) -> R<()> {
        let (sub, name) = (wide(RUN_KEY), wide(RUN_VALUE));
        unsafe {
            let mut key = HKEY::default();
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub.as_ptr()),
                None,
                KEY_SET_VALUE,
                &mut key,
            )
            .ok()
            .map_err(|e| e.message())?;
            let r = match command {
                Some(c) => {
                    let data: Vec<u8> = wide(c).iter().flat_map(|w| w.to_le_bytes()).collect();
                    RegSetValueExW(key, PCWSTR(name.as_ptr()), None, REG_SZ, Some(&data))
                        .ok()
                        .map_err(|e| e.message())
                }
                None => match RegDeleteValueW(key, PCWSTR(name.as_ptr())) {
                    ERROR_FILE_NOT_FOUND => Ok(()),
                    e => e.ok().map_err(|e| e.message()),
                },
            };
            let _ = RegCloseKey(key);
            r
        }
    }

    /// ES_SYSTEM_REQUIRED, never ES_DISPLAY_REQUIRED: the display may sleep while the system stays up.
    pub fn mains() -> bool {
        use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut power = SYSTEM_POWER_STATUS::default();
        unsafe { GetSystemPowerStatus(&mut power).is_ok() && power.ACLineStatus == 1 }
    }
    // Windows ties the request to the calling thread. A Tokio task may resume on a different one.
    pub fn stay_awake(on: bool) -> R<()> {
        use std::sync::mpsc;
        static ACTIVE: sequence_core::sync::Mutex<Option<mpsc::Sender<()>>> =
            sequence_core::sync::Mutex::new(None);
        let mut held = ACTIVE.lock().unwrap_or_else(|p| p.into_inner());
        if !on {
            held.take();
            return Ok(());
        }
        let (release, wait) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        std::thread::Builder::new()
            .spawn(move || {
                let state = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
                if ready.send(state.0 != 0).is_ok() && state.0 != 0 {
                    let _ = wait.recv();
                    unsafe {
                        let _ = SetThreadExecutionState(ES_CONTINUOUS);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        if !started.recv().unwrap_or(false) {
            return Err("Windows refused the power request.".into());
        }
        *held = Some(release);
        Ok(())
    }
}

/// This computer's hooks: the real calls on Windows; elsewhere a login entry file and a holder process. A test or a
/// debug profile (`SEQUENCE_DEBUG_PROFILE`) gets [`Throwaway`]: no such run writes this computer's login.
pub fn system() -> Box<dyn Os> {
    let profile = std::env::var_os("SEQUENCE_DEBUG_PROFILE").filter(|v| !v.is_empty());
    match profile {
        Some(p) => Box::new(Throwaway(Some(PathBuf::from(p).join(LOGIN_FILE)))),
        None if cfg!(test) || std::env::current_exe().is_ok_and(|exe| test_binary(&exe)) => {
            Box::new(Throwaway(None))
        }
        None => Box::new(Platform),
    }
}

/// A test binary of any crate: cargo builds it into a `deps` folder, where the app never runs from.
fn test_binary(exe: &Path) -> bool {
    exe.parent()
        .and_then(Path::file_name)
        .is_some_and(|d| d == "deps")
}

/// The file a debug profile keeps its Start at login entry in.
const LOGIN_FILE: &str = "start-at-login";

/// A test's or a debug profile's login: the entry is a file in the profile (`None`: a test without one, which has
/// nowhere to keep it). Keep awake is the platform's.
pub struct Throwaway(Option<PathBuf>);

impl Os for Throwaway {
    fn mains(&self) -> bool {
        Platform.mains()
    }
    fn at_login(&self) -> R<Option<String>> {
        match self.0.as_deref().map(std::fs::read_to_string) {
            None => Ok(None),
            Some(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Some(read) => read.map(Some).map_err(e),
        }
    }
    fn set_at_login(&self, exe: Option<&Path>) -> R<()> {
        let file = self
            .0
            .as_deref()
            .ok_or("A test never writes this computer's login.")?;
        match exe {
            Some(exe) => std::fs::write(file, run_value(exe)).map_err(e),
            None => match std::fs::remove_file(file) {
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                r => r.map_err(e),
            },
        }
    }
    fn stay_awake(&self, on: bool) -> R<()> {
        Platform.stay_awake(on)
    }
}

struct Platform;

impl Os for Platform {
    #[cfg(windows)]
    fn mains(&self) -> bool {
        win::mains()
    }
    #[cfg(target_os = "macos")]
    fn mains(&self) -> bool {
        let mut command = Command::new("/usr/bin/pmset");
        sequence_core::process::hide_console(&mut command);
        command.args(["-g", "batt"]).output().is_ok_and(|o| {
            o.status.success()
                && String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .next()
                    .is_some_and(|line| line.contains("AC Power"))
        })
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    fn mains(&self) -> bool {
        let Ok(supplies) = std::fs::read_dir("/sys/class/power_supply") else {
            return false;
        };
        let mut battery = false;
        for supply in supplies.flatten() {
            let read =
                |name: &str| std::fs::read_to_string(supply.path().join(name)).unwrap_or_default();
            match read("type").trim() {
                "Battery" => battery = true,
                "Mains" | "USB" | "USB_C" | "USB_PD" if read("online").trim() == "1" => {
                    return true
                }
                _ => {}
            }
        }
        !battery
    }
    #[cfg(windows)]
    fn at_login(&self) -> R<Option<String>> {
        win::at_login()
    }
    #[cfg(not(windows))]
    fn at_login(&self) -> R<Option<String>> {
        login_entry().and_then(|(entry, dir)| entry.read(&dir))
    }
    #[cfg(windows)]
    fn set_at_login(&self, exe: Option<&Path>) -> R<()> {
        win::set_at_login(exe.map(run_value).as_deref())
    }
    #[cfg(not(windows))]
    fn set_at_login(&self, exe: Option<&Path>) -> R<()> {
        login_entry().and_then(|(entry, dir)| entry.write(&dir, exe))
    }
    #[cfg(windows)]
    fn stay_awake(&self, on: bool) -> R<()> {
        win::stay_awake(on)
    }
    #[cfg(not(windows))]
    fn stay_awake(&self, on: bool) -> R<()> {
        const REFUSED_WITHIN: Duration = Duration::from_millis(200);
        let bin = |name: &str| system_bin(&[Path::new("/usr/bin"), Path::new("/bin")], name);
        let (program, args) = if cfg!(target_os = "macos") {
            (bin("caffeinate"), caffeinate(std::process::id()))
        } else {
            (bin("systemd-inhibit"), inhibit(&bin("cat")))
        };
        awake(&HOLDER, on, &program, &args, REFUSED_WITHIN)
    }
}

pub fn login_entry() -> R<(Entry, PathBuf)> {
    let var = |k: &str| {
        std::env::var_os(k)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let home = || var("HOME").ok_or("There is no home folder to keep a login entry in.");
    if cfg!(target_os = "macos") {
        return Ok((Entry::LaunchAgent, home()?.join("Library/LaunchAgents")));
    }
    let config = match var("XDG_CONFIG_HOME") {
        Some(c) => c,
        None => home()?.join(".config"),
    };
    Ok((Entry::Autostart, config.join("autostart")))
}

pub fn system_bin(dirs: &[&Path], name: &str) -> PathBuf {
    let found = dirs.iter().map(|d| d.join(name)).find(|p| p.is_file());
    found.unwrap_or_else(|| dirs[0].join(name))
}

pub fn names(found: &str, exe: &Path) -> bool {
    found == run_value(exe) || Some(found) == exe.to_str()
}

pub fn run_value(exe: &Path) -> String {
    format!("\"{}\" --persist", exe.display())
}

/// A LaunchAgent, not SMAppService: the app supports macOS 12, SMAppService needs 13 and a signed bundle.
#[derive(Clone, Copy, Debug)]
pub enum Entry {
    LaunchAgent,
    Autostart,
}

impl Entry {
    fn file(self, dir: &Path) -> PathBuf {
        dir.join(match self {
            Entry::LaunchAgent => format!("{ID}.plist"),
            Entry::Autostart => format!("{ID}.desktop"),
        })
    }

    fn frame(self) -> (String, &'static str) {
        match self {
            Entry::LaunchAgent => (
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n\t<key>Label</key>\n\t\
                     <string>{ID}</string>\n\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>"
                ),
                "</string>\n\t\t<string>--persist</string>\n\t</array>\n\t<key>RunAtLoad</key>\n\t<true/>\n</dict>\n</plist>\n",
            ),
            Entry::Autostart => (
                format!("[Desktop Entry]\nType=Application\nName={PRODUCT}\nExec=\""),
                "\" --persist\nX-GNOME-Autostart-enabled=true\n",
            ),
        }
    }

    // Desktop Entry Exec: a quoted argument's escapes, each backslash doubled again by the string escape.
    fn quote(self, s: &str) -> String {
        s.chars()
            .map(|c| match (self, c) {
                (Entry::LaunchAgent, '&') => "&amp;".into(),
                (Entry::LaunchAgent, '<') => "&lt;".into(),
                (Entry::LaunchAgent, '>') => "&gt;".into(),
                (Entry::Autostart, '"' | '`' | '$') => format!("\\\\{c}"),
                _ => c.to_string(),
            })
            .collect()
    }

    fn unquote(self, s: &str) -> String {
        match self {
            Entry::LaunchAgent => s
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&"),
            Entry::Autostart => {
                let s = s.replace("\\\\", "\\");
                let mut it = s.chars();
                let mut out = String::new();
                while let Some(c) = it.next() {
                    out.push(if c == '\\' { it.next().unwrap_or(c) } else { c });
                }
                out
            }
        }
    }

    pub fn render(self, exe: &Path) -> R<String> {
        let refused =
            |c: char| c.is_control() || matches!((self, c), (Entry::Autostart, '%' | '\\'));
        let exe = exe
            .to_str()
            .filter(|s| s.starts_with('/') && !s.chars().any(refused))
            .ok_or("This app's path cannot go in a login entry.")?;
        let (head, tail) = self.frame();
        Ok(format!("{head}{}{tail}", self.quote(exe)))
    }

    pub fn read(self, dir: &Path) -> R<Option<String>> {
        let file = self.file(dir);
        let text = match std::fs::symlink_metadata(&file) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Ok(m) if m.is_file() => match read_capped(&file, ENTRY_MAX) {
                Capped::Bytes(b) => String::from_utf8(b).ok(),
                _ => None,
            },
            _ => None,
        };
        let (head, tail) = self.frame();
        text.as_deref()
            .and_then(|t| t.strip_prefix(head.as_str())?.strip_suffix(tail))
            .map(|q| self.unquote(q))
            .filter(|exe| self.render(Path::new(exe)).ok() == text)
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "{} was changed outside {PRODUCT}, so it is left as it is.",
                    file.display()
                )
            })
    }

    pub fn write(self, dir: &Path, exe: Option<&Path>) -> R<()> {
        use std::io::Write;
        let file = self.file(dir);
        let had = self.read(dir)?;
        let Some(exe) = exe else {
            return match had {
                Some(_) => std::fs::remove_file(&file).map_err(e),
                None => Ok(()),
            };
        };
        let text = self.render(exe)?;
        if had.as_deref() == exe.to_str() {
            return Ok(());
        }
        std::fs::create_dir_all(dir).map_err(e)?;
        let tmp = dir.join(format!(".{ID}.{}", std::process::id()));
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o644);
        let mut f = o
            .open(&tmp)
            .map_err(|err| format!("{}: {err}", tmp.display()))?;
        let put = f
            .write_all(text.as_bytes())
            .and_then(|()| f.sync_all())
            .and_then(|()| std::fs::rename(&tmp, &file));
        if put.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        put.map_err(e)
    }
}

pub fn caffeinate(pid: u32) -> Vec<String> {
    vec!["-i".into(), "-w".into(), pid.to_string()]
}

pub fn inhibit(cat: &Path) -> Vec<String> {
    let (who, cat) = (format!("--who={PRODUCT}"), cat.display().to_string());
    let why = "--why=Nova is keeping the computer awake on mains power";
    ["--what=sleep", &who, why, "--mode=block", &cat]
        .map(String::from)
        .into()
}

pub fn awake(
    held: &Mutex<Option<Child>>,
    on: bool,
    program: &Path,
    args: &[String],
    refused_within: Duration,
) -> R<()> {
    let mut held = held.lock().unwrap();
    if let Some(child) = held.as_mut() {
        child.kill().map_err(e)?;
        child.wait().map_err(e)?;
    }
    held.take();
    if !on {
        return Ok(());
    }
    let name = program.file_name().unwrap_or_default().to_string_lossy();
    let mut c = Command::new(program);
    // stdout stays piped so a test can read the holder's first lines as the event that it started; the real holders
    // print nothing.
    c.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    sequence_core::process::hide_console(&mut c);
    let mut child = c.spawn().map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => {
            format!("Keep awake needs {name}, which this computer does not have.")
        }
        _ => format!("{name}: {err}"),
    })?;
    let until = Instant::now() + refused_within;
    // The exit check runs once more after the window: a holder that stopped during the last sleep is still a
    // refusal, never a hold of a dead child.
    loop {
        if let Some(status) = child.try_wait().map_err(e)? {
            return Err(format!(
                "{name} stopped ({status}), so Keep awake is not held."
            ));
        }
        if Instant::now() >= until {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    held.replace(child);
    Ok(())
}

pub fn lapsed(holder: &Mutex<Option<Child>>) -> Option<String> {
    let mut holder = holder.lock().unwrap();
    let ended = holder.as_mut()?.try_wait().transpose()?;
    let status = ended.map_or_else(|err| err.to_string(), |status| status.to_string());
    holder.take();
    Some(format!(
        "The keep-awake holder stopped ({status}), so Keep awake is not held."
    ))
}

pub fn tick(os: &dyn Os, holder: &Mutex<Option<Child>>, held: &mut bool, want: bool) -> R<()> {
    match lapsed(holder) {
        Some(line) => hold(os, held, false).and(Err(line)),
        None => hold(os, held, want),
    }
}

/// Start at login on or off over `os`: on writes `"<exe>" --persist`, off removes the value.
pub fn set_login(os: &dyn Os, exe: &Path, on: bool) -> R<()> {
    os.set_at_login(on.then_some(exe))
}

/// Start at login follows this computer being the host (always on): becoming the host turns it on, unless it already
/// was, and leaving host turns off only an entry the host made that still names `exe`. The mark in `store` keeps a
/// restart from counting as a change; a refusal leaves no mark, so the next change tries again.
pub fn follow_host(os: &dyn Os, store: &Store, exe: &Path, host: bool) -> R<()> {
    let mark = store.kv(HOST_LOGIN).map_err(e)?;
    let ours = || R::Ok(os.at_login()?.is_some_and(|found| names(&found, exe)));
    match (host, mark.as_deref()) {
        (true, None) if ours()? => store.set_kv(HOST_LOGIN, "person").map_err(e),
        (true, None) => {
            set_login(os, exe, true)?;
            store.set_kv(HOST_LOGIN, "nova").map_err(e)
        }
        (false, Some(mark)) => {
            if mark == "nova" && ours()? {
                set_login(os, exe, false)?;
            }
            store.delete_kv(HOST_LOGIN).map_err(e)
        }
        _ => Ok(()),
    }
}

/// The person switched Start at login: while this computer is the host, the switch is theirs from now on.
pub fn chose(store: &Store) -> R<()> {
    match store.kv(HOST_LOGIN).map_err(e)? {
        Some(_) => store.set_kv(HOST_LOGIN, "person").map_err(e),
        None => Ok(()),
    }
}

/// A connection alone never justifies keeping the computer awake.
pub fn needed(mains: bool, always: bool, run: bool, question: bool) -> bool {
    mains && (always || run || question)
}

/// Applies `want` to the power request, calling the OS only on a change. `held` is what the OS has.
pub fn hold(os: &dyn Os, held: &mut bool, want: bool) -> R<()> {
    if *held != want {
        os.stay_awake(want)?;
        *held = want;
    }
    Ok(())
}

/// Host status controls login only. The watcher samples power only while a hold is wanted.
fn want(live: &Live) -> (bool, Option<bool>) {
    let host = live
        .peers
        .get()
        .and_then(|p| p.with_quiet(|m| Ok(m.is_host())).ok());
    let run = !live.runs.lock().unwrap().is_empty();
    let question = !live.hub.pending_ids().is_empty();
    (needed(true, pref(&live.store), run, question), host)
}

/// The Keep awake choice (`Api::keep_awake` reads the same store the same way).
fn pref(store: &Mutex<Store>) -> bool {
    store
        .lock()
        .unwrap()
        .kv(KEEP_AWAKE)
        .ok()
        .flatten()
        .as_deref()
        == Some("true")
}

/// The services' watcher: reacts to run, peer-presence, host, and keep-awake preference changes so the power request
/// is held exactly while needed with no timer wakeups at idle; a refusal is one line once, not a stream. When this
/// computer becomes or stops being the host, Start at login follows it.
pub fn start(live: Arc<Live>) {
    crate::rt::spawn(async move {
        let os = system();
        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let notify = live.alwayson.clone();
        drive(
            || want(&live),
            |now| {
                let exe = std::env::current_exe().map_err(e);
                exe.and_then(|exe| {
                    follow_host(
                        &*os,
                        &live.store.lock().unwrap_or_else(|e| e.into_inner()),
                        &exe,
                        now,
                    )
                })
            },
            &*os,
            &HOLDER,
            notify,
            stop_rx,
        )
        .await;
        drop(stop_tx);
    });
}

async fn drive(
    mut state: impl FnMut() -> (bool, Option<bool>),
    mut on_host: impl FnMut(bool) -> R<()>,
    os: &dyn Os,
    holder: &Mutex<Option<Child>>,
    notify: Arc<tokio::sync::Notify>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    let (mut held, mut warned, mut was_host) = (false, false, None);
    loop {
        // Register before reading state so a change signaled during evaluation is never missed.
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

        let (want, host) = state();
        if let Some(now) = host.filter(|_| host != was_host) {
            was_host = host;
            if let Err(e) = on_host(now) {
                eprintln!("start at login: {e}");
            }
        }
        let before = held;
        match tick(os, holder, &mut held, want && os.mains()) {
            Ok(()) => warned &= held != before,
            Err(e) => {
                if !warned {
                    eprintln!("keep awake: {e}");
                }
                warned = true;
            }
        }

        if *stop.borrow() {
            let _ = hold(os, &mut held, false);
            return;
        }

        let holder_live = holder.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        let needs_poll = holder_live || want || held;
        if needs_poll {
            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep(TICK) => {}
                changed = stop.changed() => {
                    if changed.is_err() || *stop.borrow() {
                        let _ = hold(os, &mut held, false);
                        return;
                    }
                }
            }
        } else {
            tokio::select! {
                _ = &mut notified => {}
                changed = stop.changed() => {
                    if changed.is_err() || *stop.borrow() {
                        let _ = hold(os, &mut held, false);
                        return;
                    }
                }
            }
        }
    }
}

impl Api {
    /// Settings, Start at login: whether the login's Run value starts this app in the background.
    pub fn start_at_login(&self) -> bool {
        let found = system().at_login().ok().flatten();
        found
            .zip(std::env::current_exe().ok())
            .is_some_and(|(found, exe)| names(&found, &exe))
    }

    /// On registers this exe with `--persist` for the current user's login; off removes the entry. Either way the
    /// person's choice wins over the host's.
    pub fn start_at_login_set(&self, on: bool) -> R<()> {
        set_login(&*system(), &std::env::current_exe().map_err(e)?, on)?;
        chose(&*self.store.lock().map_err(e)?)
    }

    /// Settings, Keep awake: the person's choice (the request itself is held only while the computer is needed).
    pub fn keep_awake(&self) -> bool {
        pref(&self.store)
    }

    pub fn keep_awake_set(&self, on: bool) -> R<()> {
        self.store
            .lock()
            .unwrap()
            .set_kv(KEEP_AWAKE, if on { "true" } else { "false" })
            .map_err(e)?;
        if let Some(live) = self.live.get() {
            live.notify_alwayson();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
