//! Your browser: the person's own running Chrome (or Edge, Brave, Arc, Chromium), driven with their sign-ins and nothing
//! of theirs held here. They turn on remote debugging once at `chrome://inspect/#remote-debugging` (Chrome 144 and
//! later). The browser then listens on a loopback port it writes to `DevToolsActivePort` in its user data folder,
//! answers no `/json` request, and asks the person to Allow each new connection to its browser socket. One connection
//! serves the app session, so one Allow. The agent works in a window it opened and closes only that: never
//! `Browser.close`, never the person's tabs or settings. Nothing is launched with flags, and no cookie, password or
//! token is read.
use super::cdp::Cdp;
use super::chrome::parse_active_port;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// How long Settings waits for the person to turn the switch on once its page is open.
pub const SWITCH_WAIT: Duration = Duration::from_secs(120);

/// How long a local port has to take a connection before nothing is taken to be there.
const PROBE: Duration = Duration::from_millis(1000);

/// A Chromium browser the person has installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub name: &'static str,
    /// The app bundle on macOS, the executable elsewhere.
    pub app: PathBuf,
    /// Its user data folder, where it writes `DevToolsActivePort`.
    pub user_data: PathBuf,
    scheme: &'static str,
}

impl Installed {
    /// The page where the person turns remote debugging on.
    pub fn toggle_url(&self) -> String {
        format!("{}://inspect/#remote-debugging", self.scheme)
    }

    /// Tests: a browser named `name` at `app` with its user data in `user_data`.
    #[cfg(test)]
    pub fn at(name: &'static str, app: PathBuf, user_data: PathBuf) -> Installed {
        Installed {
            name,
            app,
            user_data,
            scheme: "chrome",
        }
    }
}

/// Where one browser lives on each system: its app, its user data folder (under the home folder, or `LOCALAPPDATA` on
/// Windows) and the scheme of its own pages.
struct Known {
    name: &'static str,
    scheme: &'static str,
    mac_app: &'static str,
    mac_data: &'static str,
    /// Under `ProgramFiles`, `ProgramFiles(x86)` or `LOCALAPPDATA`; empty where it has no Windows build to drive.
    win_exe: &'static str,
    win_data: &'static str,
    linux_bins: &'static [&'static str],
    linux_data: &'static str,
}

const KNOWN: [Known; 5] = [
    Known {
        name: "Chrome",
        scheme: "chrome",
        mac_app: "Google Chrome.app",
        mac_data: "Library/Application Support/Google/Chrome",
        win_exe: "Google/Chrome/Application/chrome.exe",
        win_data: "Google/Chrome/User Data",
        linux_bins: &["google-chrome", "google-chrome-stable"],
        linux_data: ".config/google-chrome",
    },
    Known {
        name: "Edge",
        scheme: "edge",
        mac_app: "Microsoft Edge.app",
        mac_data: "Library/Application Support/Microsoft Edge",
        win_exe: "Microsoft/Edge/Application/msedge.exe",
        win_data: "Microsoft/Edge/User Data",
        linux_bins: &["microsoft-edge", "microsoft-edge-stable"],
        linux_data: ".config/microsoft-edge",
    },
    Known {
        name: "Brave",
        scheme: "brave",
        mac_app: "Brave Browser.app",
        mac_data: "Library/Application Support/BraveSoftware/Brave-Browser",
        win_exe: "BraveSoftware/Brave-Browser/Application/brave.exe",
        win_data: "BraveSoftware/Brave-Browser/User Data",
        linux_bins: &["brave-browser", "brave"],
        linux_data: ".config/BraveSoftware/Brave-Browser",
    },
    Known {
        name: "Arc",
        scheme: "chrome",
        mac_app: "Arc.app",
        mac_data: "Library/Application Support/Arc/User Data",
        win_exe: "",
        win_data: "",
        linux_bins: &[],
        linux_data: "",
    },
    Known {
        name: "Chromium",
        scheme: "chrome",
        mac_app: "Chromium.app",
        mac_data: "Library/Application Support/Chromium",
        win_exe: "Chromium/Application/chrome.exe",
        win_data: "Chromium/User Data",
        linux_bins: &["chromium", "chromium-browser"],
        linux_data: ".config/chromium",
    },
];

/// The person's Chromium browsers this machine has, most likely first. `os` is "windows", "macos" or "linux"; `env`
/// reads an environment variable; `exists` looks on disk.
pub fn installed(
    os: &str,
    env: &dyn Fn(&str) -> Option<String>,
    exists: &dyn Fn(&Path) -> bool,
) -> Vec<Installed> {
    let home = env("HOME")
        .or_else(|| env("USERPROFILE"))
        .map(PathBuf::from);
    let path = env("PATH").unwrap_or_default();
    let mut out = vec![];
    for k in &KNOWN {
        let found = match os {
            "macos" => home.as_ref().and_then(|h| {
                [PathBuf::from("/Applications"), h.join("Applications")]
                    .into_iter()
                    .map(|d| d.join(k.mac_app))
                    .find(|p| exists(p))
                    .map(|app| (app, h.join(k.mac_data)))
            }),
            "windows" => env("LOCALAPPDATA")
                .filter(|_| !k.win_exe.is_empty())
                .and_then(|local| {
                    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
                        .into_iter()
                        .filter_map(env)
                        .map(|d| PathBuf::from(d).join(k.win_exe))
                        .find(|p| exists(p))
                        .map(|app| (app, PathBuf::from(local).join(k.win_data)))
                }),
            _ => home.as_ref().and_then(|h| {
                k.linux_bins
                    .iter()
                    .flat_map(|b| {
                        path.split(':')
                            .filter(|d| !d.is_empty())
                            .map(move |d| Path::new(d).join(b))
                    })
                    .find(|p| exists(p))
                    .map(|app| (app, h.join(k.linux_data)))
            }),
        };
        if let Some((app, user_data)) = found {
            out.push(Installed {
                name: k.name,
                app,
                user_data,
                scheme: k.scheme,
            });
        }
    }
    out
}

/// The DevTools endpoint (port, path) the browser at `user_data` has open: its `DevToolsActivePort` and something
/// answering on that port. The file outlives the browser and the switch, so on its own it is only a hint.
pub fn listening(user_data: &Path) -> Option<(u16, String)> {
    let text = std::fs::read_to_string(user_data.join("DevToolsActivePort")).ok()?;
    let (port, path) = parse_active_port(&text)?;
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(300)).ok()?;
    Some((port, path))
}

/// The DevTools endpoint the browser at `user_data` opens once the person turns its remote debugging on, waited for up
/// to `wait`. Their switch tells nothing else, so a watch on the folder hears `DevToolsActivePort` written, and its
/// port must answer (the file outlives the switch). Where the folder is not there yet (the browser never ran), the
/// nearest folder above it is watched. `None` when it never listens in time.
pub async fn switched_on(user_data: &Path, wait: Duration) -> Option<(u16, String)> {
    use notify::{RecursiveMode, Watcher};
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let port = res.is_ok_and(|e| {
            e.paths
                .iter()
                .any(|p| p.file_name().is_some_and(|n| n == "DevToolsActivePort"))
        });
        if port {
            let _ = tx.send(());
        }
    })
    .ok()?;
    let at = user_data.ancestors().find(|d| d.is_dir())?;
    let mode = if at == user_data {
        RecursiveMode::NonRecursive
    } else {
        RecursiveMode::Recursive
    };
    // macOS reports a change under its real path (`/private/var` for `/var`), and a watch on a linked path hears none.
    watcher
        .watch(&at.canonicalize().unwrap_or_else(|_| at.into()), mode)
        .ok()?;
    let end = tokio::time::Instant::now() + wait;
    loop {
        if let Some(found) = listening(user_data) {
            return Some(found);
        }
        let now = tokio::time::Instant::now();
        if now >= end {
            return None;
        }
        // wait: the person pressed connect, so this wait is bounded and never idle. A file event can be lost (a busy
        // machine coalesces them) or come before the port answers, so the file is looked at again at least once a
        // second until `end`.
        if let Ok(None) =
            tokio::time::timeout_at((now + Duration::from_secs(1)).min(end), rx.recv()).await
        {
            return None;
        }
    }
}

/// Attach the person's own browser `b` once its remote debugging is on. Where it is off, `open` opens its switch page
/// and [`switched_on`] waits up to `wait` for the person to turn it on; `on` is told once it listens, as the browser
/// asks them to Allow; then `driver` attaches. The error is the one line for the person.
pub async fn attach_once_on(
    b: &Installed,
    driver: Option<&super::chrome::ChromeDriver>,
    wait: Duration,
    open: impl FnOnce(&Installed) -> Result<bool, String>,
    on: impl FnOnce(),
) -> Result<(), String> {
    if listening(&b.user_data).is_none() {
        open(b)?;
        switched_on(&b.user_data, wait)
            .await
            .ok_or_else(|| AttachError::Off.line(b.name))?;
    }
    on();
    if let Some(d) = driver {
        d.attach_now(b).await.map_err(|e| e.line(b.name))?;
    }
    Ok(())
}

/// What attaching to the person's browser can do now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Yours {
    /// No Chromium browser here.
    None,
    /// Installed, but remote debugging is off or it is not running.
    Off(Installed),
    /// Its DevTools port answers: attaching asks the person to Allow.
    Ready(Installed),
}

/// The best of `list`: the first whose port answers, else the first installed.
pub fn pick(list: Vec<Installed>, answers: &dyn Fn(&Path) -> bool) -> Yours {
    if let Some(b) = list.iter().find(|b| answers(&b.user_data)) {
        return Yours::Ready(b.clone());
    }
    list.into_iter().next().map_or(Yours::None, Yours::Off)
}

/// [`pick`] on this machine. A test, or a run on a debug profile (`SEQUENCE_DEBUG_PROFILE`), never reaches the person's
/// own browser: it sees none.
pub fn detect() -> Yours {
    if cfg!(test) || std::env::var_os("SEQUENCE_DEBUG_PROFILE").is_some() {
        return Yours::None;
    }
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    pick(
        installed(os, &|k| std::env::var(k).ok(), &|p| p.exists()),
        &|d| listening(d).is_some(),
    )
}

/// Why the person's browser could not be attached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachError {
    /// Remote debugging is off, or the browser is not running.
    Off,
    /// The person said no to the browser's prompt.
    Declined,
    /// Nobody answered the prompt in time.
    NoAnswer,
    Failed(String),
}

impl AttachError {
    /// One line for the person, naming their browser and saying what agents use instead.
    pub fn line(&self, name: &str) -> String {
        match self {
            AttachError::Off => {
                format!("Remote debugging is off in {name}, so agents use Nova's browser")
            }
            AttachError::Declined => format!("{name} said no, so agents use Nova's browser"),
            AttachError::NoAnswer => format!("{name} did not answer, so agents use Nova's browser"),
            AttachError::Failed(e) => {
                format!("Could not reach {name} ({e}), so agents use Nova's browser")
            }
        }
    }
}

/// Connect to the browser whose user data folder is `user_data`. The browser asks the person; this waits up to `wait`
/// for their answer.
pub async fn attach(user_data: &Path, wait: Duration) -> Result<Arc<Cdp>, AttachError> {
    let text = match std::fs::read_to_string(user_data.join("DevToolsActivePort")) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(AttachError::Off),
        Err(e) => return Err(AttachError::Failed(e.to_string())),
    };
    let (port, path) = parse_active_port(&text).ok_or(AttachError::Off)?;
    // Nothing on the port (the browser quit, or the switch is off and the file is stale) is the switch being off, not a
    // question waiting on the person: only a browser that took the socket can be waiting for their Allow.
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    match tokio::time::timeout(PROBE, tokio::net::TcpStream::connect(addr)).await {
        Ok(Ok(_)) => {}
        _ => return Err(AttachError::Off),
    }
    match tokio::time::timeout(wait, Cdp::connect(port, &path)).await {
        Err(_) => Err(AttachError::NoAnswer),
        Ok(Ok(cdp)) => Ok(cdp),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => Err(AttachError::Off),
        // The browser's answer to a no: "HTTP/1.1 403 Connection rejected".
        Ok(Err(e)) if e.to_string().contains(" 403") => Err(AttachError::Declined),
        Ok(Err(e)) => Err(AttachError::Failed(e.to_string())),
    }
}

/// The agent's own window in the person's browser and its flat session: a new window, never one of their tabs.
pub async fn open_window(cdp: &Cdp) -> Result<(String, String), String> {
    let (w, h) = super::page::VIEWPORT;
    let t = cdp
        .call(
            None,
            "Target.createTarget",
            json!({"url": "about:blank", "newWindow": true, "width": w, "height": h}),
        )
        .await?;
    let target = t["targetId"]
        .as_str()
        .ok_or("the browser made no page")?
        .to_string();
    let s = cdp
        .call(
            None,
            "Target.attachToTarget",
            json!({"targetId": target, "flatten": true}),
        )
        .await?;
    let sid = s["sessionId"]
        .as_str()
        .ok_or("the browser would not attach")?
        .to_string();
    cdp.call(Some(&sid), "Page.enable", json!({})).await?;
    // Frames from another site are attached as they come, as in Nova's tabs (`page::open_tab`), so the tools' snapshot
    // reaches into them here too.
    let _ = cdp
        .call(
            Some(&sid),
            "Target.setAutoAttach",
            json!({"autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true}),
        )
        .await;
    Ok((target, sid))
}

/// Open the page where the person turns remote debugging on, in their browser. True when it opened; false where the
/// browser refuses that page from outside (it accepts chrome:// addresses only from macOS's open), so the person
/// pastes the address.
pub fn open_toggle(b: &Installed) -> Result<bool, String> {
    if !cfg!(target_os = "macos") {
        return Ok(false);
    }
    let mut cmd = std::process::Command::new("open");
    cmd.arg("-a").arg(&b.app).arg(b.toggle_url());
    sequence_core::process::hide_console(&mut cmd);
    match cmd.status() {
        Ok(s) if s.success() => Ok(true),
        Ok(s) => Err(format!("{} would not open its settings ({s})", b.name)),
        Err(e) => Err(format!("could not open {}: {e}", b.name)),
    }
}

/// Where agents' pages come from. The tool layer takes a [`Target`] from either.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserSource {
    /// The person's own running browser, attached with their Allow.
    Yours(Installed),
    /// Nova's browser, launched headless: on its saved profile, where the person signs in once, or (tests) a
    /// throwaway one.
    Nova { saved: bool },
}

/// A run's page as the tool layer drives it: the DevTools connection, the target (tab) id and its flat session.
#[derive(Clone)]
pub struct Target {
    pub cdp: Arc<Cdp>,
    pub target: String,
    pub session: String,
}

#[cfg(test)]
mod tests {
    use super::super::chrome::ChromeDriver;
    use super::super::tree::Tree;
    use super::*;
    use seq_mcp::browser::BrowserDriver;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| m.get(k).cloned()
    }

    fn port_file(dir: &Path, port: u16) {
        std::fs::write(
            dir.join("DevToolsActivePort"),
            format!("{port}\n/devtools/browser/abc\n"),
        )
        .unwrap();
    }

    /// A port this test holds with nothing listening on it, so no other test can take it while it is checked: a freed
    /// port can be bound again by a test running alongside.
    fn closed_port() -> (tokio::net::TcpSocket, u16) {
        let s = tokio::net::TcpSocket::new_v4().unwrap();
        s.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let port = s.local_addr().unwrap().port();
        (s, port)
    }

    #[test]
    fn the_port_file_is_a_hint_until_something_answers() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(listening(dir.path()), None, "no file: off");
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        port_file(dir.path(), port);
        assert_eq!(
            listening(dir.path()),
            Some((port, "/devtools/browser/abc".to_string()))
        );
        drop(l);
        let (_held, port) = closed_port();
        port_file(dir.path(), port);
        assert_eq!(listening(dir.path()), None, "a stale file: nothing answers");
        std::fs::write(dir.path().join("DevToolsActivePort"), "not a port").unwrap();
        assert_eq!(listening(dir.path()), None, "a damaged file");
    }

    /// The person flips remote debugging on in their browser, which tells nothing else: a watch on its user data folder
    /// hears the browser write `DevToolsActivePort`, and only a port that answers counts (the file outlives the switch).
    /// No poll: with nothing written, nothing is looked at until the wait runs out.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_switch_is_heard_the_moment_the_port_file_appears() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            switched_on(dir.path(), Duration::from_millis(300)).await,
            None,
            "control: nothing written, nothing heard"
        );
        let (_held, stale) = closed_port();
        port_file(dir.path(), stale);
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let live = l.local_addr().unwrap().port();
        let user_data = dir.path().to_path_buf();
        let wait =
            tokio::spawn(async move { switched_on(&user_data, Duration::from_secs(20)).await });
        let (tx, rx) = std::sync::mpsc::channel();
        let path = dir.path().to_path_buf();
        // The stale file written again: heard, looked at, and it does not answer, so the wait goes on.
        port_file(&path, stale);
        std::thread::spawn(move || {
            // wait: a real file watcher reports from its own thread; the write must come after the stale one was heard
            std::thread::sleep(Duration::from_millis(400));
            port_file(&path, live);
            tx.send(()).unwrap();
        });
        let heard = tokio::time::timeout(Duration::from_secs(15), wait)
            .await
            .expect("heard within the wait")
            .unwrap();
        rx.recv().unwrap();
        assert_eq!(heard, Some((live, "/devtools/browser/abc".to_string())));
        drop(l);
        let missing = dir.path().join("never-ran").join("User Data");
        assert_eq!(
            switched_on(&missing, Duration::from_millis(300)).await,
            None,
            "a folder the browser has not made yet: its parent is watched, and nothing came"
        );
    }

    /// Train 56 (Nov 30): the wait above hung for its whole 15 s on a machine at load 29, because it looked at the file
    /// only when a file event came. A port that starts answering after its file was written makes no event at all, and
    /// it is still heard.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_port_that_answers_after_its_file_was_written_is_still_heard() {
        let dir = tempfile::tempdir().unwrap();
        let (sock, port) = closed_port();
        port_file(dir.path(), port);
        let user_data = dir.path().to_path_buf();
        let wait =
            tokio::spawn(async move { switched_on(&user_data, Duration::from_secs(10)).await });
        // wait: the watch is set and has looked once while nothing answers; no file is written after this
        tokio::time::sleep(Duration::from_millis(500)).await;
        let _live = sock.listen(1).unwrap();
        let heard = tokio::time::timeout(Duration::from_secs(15), wait)
            .await
            .expect("heard within the wait")
            .unwrap();
        assert_eq!(heard, Some((port, "/devtools/browser/abc".to_string())));
    }

    /// Your Chrome in one press (the first run's computer step, Settings > Browser): with remote debugging off, its switch
    /// page opens once and the attach waits on the watch, a stale port file left from before not counting. The moment
    /// the browser writes a live `DevToolsActivePort` in its user data folder, the person is told to Allow, and the
    /// driver attaches in the background (the fake browser taking the connection is their Allow).
    #[tokio::test(flavor = "multi_thread")]
    async fn your_chrome_attaches_the_moment_its_port_file_appears() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (port, seen) =
            super::super::cdp::fake_browser(Box::new(|_, _, _| (json!({}), vec![]))).await;
        let home = tempfile::tempdir().unwrap();
        let (_held, stale) = closed_port();
        port_file(home.path(), stale);
        let data = tempfile::tempdir().unwrap();
        let theirs = Installed::at("Chrome", "/nowhere/chrome".into(), home.path().into());
        let driver = ChromeDriver::with_source(
            data.path().into(),
            "/nowhere/chrome".into(),
            BrowserSource::Yours(theirs.clone()),
            Duration::from_secs(5),
        );
        let opened = Arc::new(AtomicUsize::new(0));
        let (open_tx, open_rx) = std::sync::mpsc::channel();
        let (told_tx, told_rx) = std::sync::mpsc::channel();
        let job = {
            let (b, d, opened) = (theirs.clone(), driver.clone(), opened.clone());
            tokio::spawn(async move {
                let open = |b: &Installed| {
                    opened.fetch_add(1, Ordering::SeqCst);
                    open_tx.send(b.toggle_url()).unwrap();
                    Ok(false)
                };
                attach_once_on(&b, Some(&d), Duration::from_secs(20), open, move || {
                    told_tx.send(()).unwrap()
                })
                .await
            })
        };
        let page = open_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the switch page is opened");
        assert_eq!(page, "chrome://inspect/#remote-debugging");
        assert!(
            told_rx.try_recv().is_err(),
            "nothing listens yet: no Allow to ask for"
        );
        assert!(
            !driver.attached().await,
            "control: not attached before the switch"
        );
        port_file(home.path(), port);
        let r = tokio::time::timeout(Duration::from_secs(15), job)
            .await
            .expect("attached within the wait")
            .unwrap();
        assert_eq!(r, Ok(()));
        assert!(told_rx.try_recv().is_ok(), "told to Allow once it listened");
        assert_eq!(
            opened.load(Ordering::SeqCst),
            1,
            "the switch page opened once"
        );
        assert!(driver.attached().await, "attached in the background");
        assert!(
            seen.lock().unwrap().is_empty(),
            "nothing was driven: only attached"
        );
        driver.end().await;

        // Already on: no switch page, straight to the Allow.
        let (port2, _) =
            super::super::cdp::fake_browser(Box::new(|_, _, _| (json!({}), vec![]))).await;
        port_file(home.path(), port2);
        let again = ChromeDriver::with_source(
            data.path().into(),
            "/nowhere/chrome".into(),
            BrowserSource::Yours(theirs.clone()),
            Duration::from_secs(5),
        );
        let mut told = false;
        let r = attach_once_on(
            &theirs,
            Some(&again),
            Duration::from_secs(5),
            |_| panic!("no switch page when it listens"),
            || told = true,
        )
        .await;
        assert_eq!((r, told), (Ok(()), true));
        again.end().await;
    }

    #[test]
    fn the_persons_browsers_are_found_per_os_with_their_user_data_and_switch_page() {
        let e = env(&[
            ("HOME", "/Users/p"),
            ("LOCALAPPDATA", "C:/Users/p/AppData/Local"),
            ("ProgramFiles", "C:/pf"),
            ("ProgramFiles(x86)", "C:/pf86"),
            ("PATH", "/usr/bin:/opt/bin"),
        ]);
        let mac = installed("macos", &e, &|p| {
            p == Path::new("/Applications/Google Chrome.app")
                || p == Path::new("/Users/p/Applications/Brave Browser.app")
        });
        let names: Vec<&str> = mac.iter().map(|b| b.name).collect();
        assert_eq!(names, ["Chrome", "Brave"]);
        assert_eq!(mac[0].app, PathBuf::from("/Applications/Google Chrome.app"));
        assert!(mac[0]
            .user_data
            .ends_with("Library/Application Support/Google/Chrome"));
        assert_eq!(mac[0].toggle_url(), "chrome://inspect/#remote-debugging");
        assert!(mac[1]
            .user_data
            .ends_with("Library/Application Support/BraveSoftware/Brave-Browser"));
        assert_eq!(mac[1].toggle_url(), "brave://inspect/#remote-debugging");

        let win = installed("windows", &e, &|p| p.ends_with("msedge.exe"));
        assert_eq!(win.len(), 1, "{win:?}");
        assert_eq!(win[0].name, "Edge");
        assert!(win[0].user_data.ends_with("Microsoft/Edge/User Data"));
        assert!(win[0].user_data.starts_with("C:/Users/p/AppData/Local"));
        assert_eq!(win[0].toggle_url(), "edge://inspect/#remote-debugging");

        let lin = installed("linux", &e, &|p| p == Path::new("/opt/bin/google-chrome"));
        assert_eq!(lin.len(), 1, "{lin:?}");
        assert_eq!(lin[0].app, PathBuf::from("/opt/bin/google-chrome"));
        assert!(lin[0].user_data.ends_with(".config/google-chrome"));

        assert!(installed("macos", &e, &|_| false).is_empty());
        assert!(
            installed("windows", &env(&[]), &|_| true).is_empty(),
            "no folders known: none"
        );
    }

    #[test]
    fn a_browser_whose_port_answers_wins_and_none_installed_is_none() {
        let chrome = Installed::at("Chrome", "/a/chrome".into(), "/u/chrome".into());
        let edge = Installed::at("Edge", "/a/edge".into(), "/u/edge".into());
        assert_eq!(pick(vec![], &|_| true), Yours::None);
        assert_eq!(
            pick(vec![chrome.clone(), edge.clone()], &|_| false),
            Yours::Off(chrome.clone())
        );
        assert_eq!(
            pick(vec![chrome.clone(), edge.clone()], &|p| p
                == Path::new("/u/edge")),
            Yours::Ready(edge)
        );
        assert_eq!(pick(vec![chrome.clone()], &|_| true), Yours::Ready(chrome));
    }

    /// The browser's answer to the connection, as the person gave it: refused (403) is a no, a socket that stays quiet is
    /// no answer yet, and no file or nothing on the port is the switch being off.
    #[tokio::test]
    async fn the_browsers_answer_says_whether_the_person_allowed() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = tempfile::tempdir().unwrap();
        let wait = Duration::from_millis(400);
        assert_eq!(attach(dir.path(), wait).await.err(), Some(AttachError::Off));

        let no = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        port_file(dir.path(), no.local_addr().unwrap().port());
        tokio::spawn(async move {
            while let Ok((mut s, _)) = no.accept().await {
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf).await;
                let _ = s
                    .write_all(b"HTTP/1.1 403 Connection rejected\r\n\r\n")
                    .await;
            }
        });
        assert_eq!(
            attach(dir.path(), wait).await.err(),
            Some(AttachError::Declined)
        );

        let quiet = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        port_file(dir.path(), quiet.local_addr().unwrap().port());
        let held = tokio::spawn(async move {
            let mut kept = vec![];
            while let Ok((s, _)) = quiet.accept().await {
                kept.push(s);
            }
        });
        assert_eq!(
            attach(dir.path(), wait).await.err(),
            Some(AttachError::NoAnswer)
        );
        drop(held);

        let (_held, port) = closed_port();
        port_file(dir.path(), port);
        assert_eq!(attach(dir.path(), wait).await.err(), Some(AttachError::Off));
    }

    /// Leaving the person's browser closes only the agent's own window: the driver opens a new window (never one of
    /// their tabs), closing the run closes that window and keeps the connection (no second Allow), and ending closes
    /// what is left of the agent's and lets go. It never sends `Browser.close` and never changes their downloads.
    /// Contract change (the coordinator: "BR1's tools run on the attached own-Chrome session you built"): the window
    /// auto-attaches its frames as Nova's tabs do, so the tools' snapshot reaches into them.
    #[tokio::test]
    async fn leaving_the_persons_browser_closes_only_the_agents_window_and_never_the_browser() {
        let (port, seen) = super::super::cdp::fake_browser(Box::new(|_, m, _| match m {
            "Target.createTarget" => (json!({"targetId": "T-agent"}), vec![]),
            "Target.attachToTarget" => (json!({"sessionId": "S-agent"}), vec![]),
            _ => (json!({}), vec![]),
        }))
        .await;
        let home = tempfile::tempdir().unwrap();
        port_file(home.path(), port);
        let data = tempfile::tempdir().unwrap();
        let theirs = Installed::at("Chrome", "/nowhere/chrome".into(), home.path().into());
        let driver = ChromeDriver::with_source(
            data.path().into(),
            "/nowhere/chrome".into(),
            BrowserSource::Yours(theirs),
            Duration::from_secs(5),
        );
        let t = driver.target("run", true).await.unwrap();
        assert_eq!(
            (t.target.as_str(), t.session.as_str()),
            ("T-agent", "S-agent")
        );
        assert!(driver.attached().await);
        assert_eq!(driver.note(), None, "attached: nothing to say");
        driver.close("run").await;
        assert!(
            driver.attached().await,
            "the connection stays for the next run: one Allow"
        );
        driver.target("run2", true).await.unwrap();
        driver.end().await;
        assert!(!driver.running().await);
        let calls: Vec<String> = seen
            .lock()
            .unwrap()
            .iter()
            .map(|c| c.split(' ').next().unwrap().to_string())
            .collect();
        assert_eq!(
            calls,
            [
                "Target.createTarget",
                "Target.attachToTarget",
                "Page.enable@S-agent",
                "Target.setAutoAttach@S-agent",
                "Target.closeTarget",
                "Target.createTarget",
                "Target.attachToTarget",
                "Page.enable@S-agent",
                "Target.setAutoAttach@S-agent",
                "Target.closeTarget",
            ],
            "only the agent's own windows, opened and closed"
        );
        let all = seen.lock().unwrap().join("\n");
        assert!(all.contains(r#""newWindow":true"#), "{all}");
        assert!(
            !all.contains("Browser.close") && !all.contains("setDownloadBehavior"),
            "{all}"
        );
    }

    /// No browser of theirs to attach (remote debugging off): Nova's browser runs the page instead and the driver says
    /// so in one line.
    #[tokio::test(flavor = "multi_thread")]
    async fn with_remote_debugging_off_the_run_falls_back_to_novas_browser_and_says_so() {
        let Some(exe) = ChromeDriver::find_exe() else {
            eprintln!("skipped: no Edge or Chrome on this machine");
            return;
        };
        let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let theirs = Installed::at("Chrome", exe.clone(), home.path().into());
        let driver = ChromeDriver::with_source(
            data.path().into(),
            exe,
            BrowserSource::Yours(theirs),
            Duration::from_secs(5),
        );
        let page = local_page(data.path());
        let p = driver.navigate("run", &page).await.unwrap();
        assert_eq!(p.title, "Local page");
        assert!(!driver.attached().await, "nothing of theirs was attached");
        assert_eq!(
            driver.note().as_deref(),
            Some("Remote debugging is off in Chrome, so agents use Nova's browser")
        );
        driver.close("run").await;
    }

    fn local_page(dir: &Path) -> String {
        let f = dir.join("page.html");
        std::fs::write(
            &f,
            "<!doctype html><html><head><title>Local page</title></head><body><h1>Hello</h1></body></html>",
        )
        .unwrap();
        let p = f.to_string_lossy().replace('\\', "/");
        format!("file:///{}", p.trim_start_matches('/'))
    }

    /// A throwaway Chrome standing in for the person's: its own temporary user data folder, never theirs. `toggle` turns
    /// remote debugging on the way chrome://inspect does (the Local State switch, no flag); otherwise it is opened the
    /// supported way for a folder that is not the default one (`--remote-debugging-port=0`).
    fn spawn_chrome(exe: &Path, dir: &Path, toggle: bool) -> Tree {
        if toggle {
            std::fs::write(
                dir.join("Local State"),
                r#"{"devtools":{"remote_debugging":{"user-enabled":true}}}"#,
            )
            .unwrap();
        }
        let mut cmd = tokio::process::Command::new(exe);
        cmd.arg(format!("--user-data-dir={}", dir.display()))
            .args([
                "--headless=new",
                "--no-first-run",
                "--no-default-browser-check",
            ])
            .args(cfg!(target_os = "macos").then_some("--use-mock-keychain"))
            .args((!toggle).then_some("--remote-debugging-port=0"))
            .arg("about:blank")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        Tree::spawn(&mut cmd).unwrap()
    }

    /// Waits up to 20 s for the browser at `dir` to listen.
    async fn listens(dir: &Path) -> Option<(u16, String)> {
        for _ in 0..200 {
            if let Some(found) = listening(dir) {
                return Some(found);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        None
    }

    async fn page_targets(cdp: &Cdp) -> Vec<(String, String)> {
        let t = cdp
            .call(None, "Target.getTargets", json!({}))
            .await
            .unwrap();
        t["targetInfos"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["type"] == "page")
            .map(|i| {
                (
                    i["targetId"].as_str().unwrap().to_string(),
                    i["url"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }

    /// The page targets once they come to `want`, or as they are after five seconds: a closed target leaves the list a
    /// moment after `Target.closeTarget` answers.
    async fn page_targets_settle(cdp: &Cdp, want: &[(String, String)]) -> Vec<(String, String)> {
        for _ in 0..50 {
            let now = page_targets(cdp).await;
            if now == want {
                return now;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        page_targets(cdp).await
    }

    /// Through the app's own path on a real Chrome: attach, open the agent's own window, read a local page's title,
    /// close only that window. The browser's own tab is still there after, and so is the browser.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_agent_attaches_to_a_running_chrome_and_closes_only_what_it_opened() {
        let Some(exe) = ChromeDriver::find_exe() else {
            eprintln!("skipped: no Edge or Chrome on this machine");
            return;
        };
        let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut chrome = spawn_chrome(&exe, home.path(), false);
        let (port, path) = listens(home.path()).await.expect("the browser listens");
        let watcher = Cdp::connect(port, &path).await.unwrap();
        let before = page_targets(&watcher).await;
        assert_eq!(before.len(), 1, "the browser's own tab: {before:?}");

        let theirs = Installed::at("Chrome", exe.clone(), home.path().into());
        let driver = ChromeDriver::with_source(
            data.path().into(),
            exe,
            BrowserSource::Yours(theirs),
            Duration::from_secs(10),
        );
        let page = local_page(data.path());
        let p = driver.navigate("run", &page).await.unwrap();
        assert_eq!(p.title, "Local page");
        assert!(driver.attached().await);
        let during = page_targets(&watcher).await;
        assert_eq!(during.len(), 2, "{during:?}");
        assert!(
            during.contains(&before[0]),
            "their tab is untouched: {during:?}"
        );
        assert!(
            during.iter().any(|(_, u)| u.ends_with("page.html")),
            "{during:?}"
        );

        driver.close("run").await;
        assert_eq!(
            page_targets_settle(&watcher, &before).await,
            before,
            "only the agent's window closed"
        );
        driver.end().await;
        assert_eq!(
            page_targets_settle(&watcher, &before).await,
            before,
            "the person's browser is still running"
        );
        chrome.end(Duration::from_secs(3)).await;
    }

    /// A real Chrome with remote debugging turned on the way chrome://inspect does it: it listens with no flag, answers
    /// no `/json` request, and holds the connection until the person answers. Headless has no one to click Allow, so
    /// the attach ends as no answer and nothing is opened.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_chrome_with_remote_debugging_on_waits_for_the_persons_allow() {
        let Some(exe) = ChromeDriver::find_exe() else {
            eprintln!("skipped: no Edge or Chrome on this machine");
            return;
        };
        let home = tempfile::tempdir().unwrap();
        let mut chrome = spawn_chrome(&exe, home.path(), true);
        let Some((port, _)) = listens(home.path()).await else {
            chrome.end(Duration::from_secs(3)).await;
            eprintln!("skipped: this browser has no remote debugging switch (before Chrome 144)");
            return;
        };
        let theirs = Installed::at("Chrome", exe, home.path().into());
        assert_eq!(
            pick(vec![theirs.clone()], &|d| listening(d).is_some()),
            Yours::Ready(theirs)
        );
        let status = {
            use std::io::{Read, Write};
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.write_all(
                format!("GET /json/version HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes(),
            )
            .unwrap();
            let mut buf = [0u8; 64];
            let n = s.read(&mut buf).unwrap();
            String::from_utf8_lossy(&buf[..n]).to_string()
        };
        assert!(
            status.starts_with("HTTP/1.1 404"),
            "approval mode serves no /json: {status}"
        );
        assert_eq!(
            attach(home.path(), Duration::from_millis(1500)).await.err(),
            Some(AttachError::NoAnswer)
        );
        chrome.end(Duration::from_secs(3)).await;
    }
}
