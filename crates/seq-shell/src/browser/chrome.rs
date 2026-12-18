//! The browser the `browser_*` tools drive, one tab per run over one CDP connection. By default it is an Edge or Chrome
//! that is already on the machine, started headless with its own throwaway profile under the app's data dir and a
//! DevTools port bound to loopback (port 0: the browser picks it and writes it, with the random path that is the
//! connection's token, to `DevToolsActivePort` in the profile); it is started on the first call, closed when the last
//! tab closes or after it has sat idle, and its profile is deleted with it. With the setting on, it runs on the saved
//! profile instead, which keeps what the person signed in to there (`sign_in`). Or the runs use the person's own running
//! browser, attached with their Allow ([`super::attach`]): the same tools drive it over that one connection, in the
//! agent's own window; nothing is launched and only the agent's windows are ever closed.
use super::attach::{self, AttachError, BrowserSource, Installed};
use super::cdp::Cdp;
use super::page::{self, Refs};
use super::tree::Tree;
use async_trait::async_trait;
use seq_mcp::browser::{BrowserDriver, Element, Page, Step, Target};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Where Edge or Chrome might be, best first. `os` is "windows", "macos" or "linux"; `env` reads an environment variable.
/// `SEQUENCE_BROWSER` names one explicitly. Linux names are searched on `PATH` by [`find`].
pub fn candidates(os: &str, env: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![];
    if let Some(p) = env("SEQUENCE_BROWSER").filter(|p| !p.is_empty()) {
        v.push(p.into());
    }
    match os {
        "windows" => {
            let under = |var: &str, rest: &str| env(var).map(|d| PathBuf::from(d).join(rest));
            v.extend(
                // Chrome first: every Windows has Edge, so an installed Chrome would otherwise never be the one used.
                [
                    under("ProgramFiles", "Google/Chrome/Application/chrome.exe"),
                    under("ProgramFiles(x86)", "Google/Chrome/Application/chrome.exe"),
                    under("LOCALAPPDATA", "Google/Chrome/Application/chrome.exe"),
                    under("ProgramFiles(x86)", "Microsoft/Edge/Application/msedge.exe"),
                    under("ProgramFiles", "Microsoft/Edge/Application/msedge.exe"),
                ]
                .into_iter()
                .flatten(),
            );
        }
        "macos" => v.extend(
            [
                "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
                "/Applications/Chromium.app/Contents/MacOS/Chromium",
            ]
            .map(PathBuf::from),
        ),
        _ => {
            for name in [
                "microsoft-edge",
                "google-chrome",
                "google-chrome-stable",
                "chromium",
                "chromium-browser",
            ] {
                for dir in env("PATH").unwrap_or_default().split(':') {
                    if !dir.is_empty() {
                        v.push(Path::new(dir).join(name));
                    }
                }
            }
        }
    }
    v
}

/// The first candidate that exists.
pub fn find(
    os: &str,
    env: &dyn Fn(&str) -> Option<String>,
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    candidates(os, env).into_iter().find(|p| exists(p))
}

fn os() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// The saved browser's profile: kept between runs and app starts, never deleted with the browser.
pub fn saved_profile(data: &Path) -> PathBuf {
    data.join("browser").join("saved")
}

/// `DevToolsActivePort`: the port on the first line, the browser's websocket path on the second.
pub fn parse_active_port(text: &str) -> Option<(u16, String)> {
    let mut l = text.lines();
    let port = l.next()?.trim().parse().ok()?;
    let path = l.next()?.trim().to_string();
    path.starts_with('/').then_some((port, path))
}

#[derive(Clone)]
struct Tab {
    target: String,
    sid: String,
    refs: Arc<Mutex<Refs>>,
}

struct Browser {
    cdp: Arc<Cdp>,
    /// Started here: it is closed with its last tab. The person's own browser, attached, is never closed by this driver:
    /// only the agent's own windows in it.
    owned: bool,
    /// Every process of the launch: the launcher may have handed the browser to another process and exited.
    tree: Mutex<Option<Tree>>,
    /// The throwaway profile to delete with the browser (never the person's own); taken out to keep it across a
    /// relaunch.
    profile: Mutex<Option<PathBuf>>,
    /// The profile folder it runs on, throwaway or not.
    dir: PathBuf,
    /// A window the person is using (to sign in): never ended for sitting idle.
    visible: bool,
    tabs: Mutex<HashMap<String, Tab>>,
    /// When the last call ended (or the browser started): idle is measured from here.
    last: Mutex<Instant>,
    /// Calls in flight: a browser in use is never idle, however long a page takes to load.
    busy: AtomicUsize,
}

/// One call's hold on the browser ([`ChromeDriver::tab`]): while it lives the browser is not idle, and its end is the
/// browser's last use.
struct InUse(Arc<Browser>);

impl InUse {
    fn new(b: Arc<Browser>) -> Self {
        b.busy.fetch_add(1, Ordering::SeqCst);
        InUse(b)
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        *self.0.last.lock().unwrap() = Instant::now();
        self.0.busy.fetch_sub(1, Ordering::SeqCst);
    }
}

impl std::ops::Deref for InUse {
    type Target = Browser;
    fn deref(&self) -> &Browser {
        &self.0
    }
}

impl Browser {
    /// The person's own browser, connected over `cdp` (its profile `dir`): no process or profile of ours, and no idle end
    /// (another Allow would be asked).
    fn attached(cdp: Arc<Cdp>, dir: PathBuf) -> Arc<Browser> {
        Arc::new(Browser {
            cdp,
            owned: false,
            tree: Mutex::new(None),
            profile: Mutex::new(None),
            dir,
            visible: true,
            tabs: Mutex::default(),
            last: Mutex::new(Instant::now()),
            busy: AtomicUsize::new(0),
        })
    }

    async fn shutdown(&self) {
        if !self.owned {
            let tabs: Vec<Tab> = self.tabs.lock().unwrap().drain().map(|(_, t)| t).collect();
            for t in tabs {
                let _ = tokio::time::timeout(
                    Duration::from_secs(3),
                    self.cdp
                        .call(None, "Target.closeTarget", json!({"targetId": t.target})),
                )
                .await;
            }
            self.cdp.disconnect().await;
            return;
        }
        let _ = tokio::time::timeout(
            Duration::from_secs(3),
            self.cdp.call(None, "Browser.close", json!({})),
        )
        .await;
        let tree = self.tree.lock().unwrap().take();
        if let Some(mut t) = tree {
            t.end(Duration::from_secs(3)).await;
        }
        let p = self.profile.lock().unwrap().take();
        if let Some(p) = p {
            remove_profile(&p).await;
        }
    }
}

impl Drop for Browser {
    /// Dropped without [`Browser::shutdown`] (the app is closing, or a new browser replaced one whose connection broke):
    /// what is left of its launch ends, and the throwaway profile goes with it.
    fn drop(&mut self) {
        let Some(mut t) = self.tree.get_mut().ok().and_then(Option::take) else {
            return;
        };
        t.end_now(Duration::from_secs(2));
        if let Some(p) = self.profile.get_mut().ok().and_then(|p| p.as_ref()) {
            for _ in 0..5 {
                if std::fs::remove_dir_all(p).is_ok() || !p.exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

/// How long deleting a throwaway profile keeps trying. The browser, and on Windows a scanner or the indexer, can hold its
/// files after it exits; on a busy machine that outlasted the 2 s this once allowed and the profile was left behind.
const PROFILE_REMOVE_WAIT: Duration = Duration::from_secs(10);

/// Delete a throwaway profile, trying again while its files are still held.
async fn remove_profile(p: &Path) {
    let until = tokio::time::Instant::now() + PROFILE_REMOVE_WAIT;
    while std::fs::remove_dir_all(p).is_err() && p.exists() && tokio::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Unix, at app start: end the browsers an earlier app left on its throwaway profiles under `root` (it died before it
/// could end them, and a browser left running can take the person's link opens) and remove those profiles. A profile
/// `profile-<pid>-<n>` belongs to the app with process id `pid`; only a process whose user data folder is such a profile,
/// and whose app is gone, is signalled, so the person's own browser and the browsers of an app still running are not.
/// Windows needs none of this: a launch's job ends with the app that holds it.
#[cfg(unix)]
pub fn reap_orphans(root: &Path) {
    let me = std::process::id();
    // The app named by a profile folder `profile-<pid>-<n>` is gone (never this one; a pid now someone else's counts as live).
    let gone = |name: &str| {
        let app = name
            .strip_prefix("profile-")
            .and_then(|r| r.split_once('-'))
            .filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|(p, _)| p.parse::<u32>().ok());
        app.is_some_and(|p| {
            p != me
                && unsafe { libc::kill(p as i32, 0) } == -1
                && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        })
    };
    let flag = format!("--user-data-dir={}", root.join("profile-").display());
    let mut ps = std::process::Command::new("ps");
    ps.args(["-A", "-ww", "-o", "pid=,command="]);
    sequence_core::process::hide_console(&mut ps);
    // Without the process list nothing is touched: a profile may still be in use.
    let Some(listed) = ps.output().ok().filter(|o| o.status.success()) else {
        return;
    };
    let mut ended = vec![];
    for line in String::from_utf8_lossy(&listed.stdout).lines() {
        let Some((pid, cmd)) = line.trim_start().split_once(' ') else {
            continue;
        };
        let (Ok(pid), Some(at)) = (pid.parse::<i32>(), cmd.find(&flag)) else {
            continue;
        };
        let rest = &cmd[at + flag.len()..];
        let id = &rest[..rest.find(' ').unwrap_or(rest.len())];
        if gone(&format!("profile-{id}")) {
            unsafe { libc::kill(pid, libc::SIGTERM) };
            ended.push(pid);
        }
    }
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until && ended.iter().any(|&p| unsafe { libc::kill(p, 0) } == 0) {
        std::thread::sleep(Duration::from_millis(50));
    }
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        if gone(&e.file_name().to_string_lossy()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

pub struct ChromeDriver {
    data: PathBuf,
    exe: Option<PathBuf>,
    source: Box<dyn Fn() -> BrowserSource + Send + Sync>,
    /// How long attaching waits on the person's Allow.
    allow_wait: Duration,
    /// Why the runs use Nova's browser when the person's own was the choice: one line, cleared once attached.
    note: Mutex<Option<String>>,
    /// Tests: the person's own profile folder, instead of this machine's Edge or Chrome one.
    own_dir: Option<PathBuf>,
    idle: Duration,
    inner: tokio::sync::Mutex<Option<Arc<Browser>>>,
    stopped: Mutex<HashSet<String>>,
    /// Where each run's page was when it was shown to the person.
    shown: Mutex<HashMap<String, String>>,
    /// Whether a window is ever drawn (tests keep it headless).
    windows: bool,
    seq: AtomicU64,
}

impl ChromeDriver {
    /// A driver whose browser profile lives under `data/browser`. `source` is the setting read at each start.
    pub fn new(
        data: PathBuf,
        source: impl Fn() -> BrowserSource + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(ChromeDriver {
            data,
            exe: None,
            source: Box::new(source),
            allow_wait: Duration::from_secs(60),
            note: Mutex::default(),
            own_dir: None,
            idle: Duration::from_secs(600),
            inner: Default::default(),
            stopped: Mutex::default(),
            shown: Mutex::default(),
            windows: true,
            seq: AtomicU64::new(1),
        })
    }

    /// Tests: a named executable and a short idle time.
    #[cfg(test)]
    pub fn with(data: PathBuf, exe: PathBuf, idle: Duration) -> Arc<Self> {
        Arc::new(ChromeDriver {
            data,
            exe: Some(exe),
            source: Box::new(|| BrowserSource::Nova { saved: false }),
            allow_wait: Duration::from_secs(60),
            note: Mutex::default(),
            own_dir: None,
            idle,
            inner: Default::default(),
            stopped: Mutex::default(),
            shown: Mutex::default(),
            windows: false,
            seq: AtomicU64::new(1),
        })
    }

    /// Tests: a named executable with the setting on the person's own profile, which is `dir`.
    #[cfg(test)]
    pub fn with_own_profile(data: PathBuf, exe: PathBuf, dir: PathBuf) -> Arc<Self> {
        Arc::new(ChromeDriver {
            data,
            exe: Some(exe),
            source: Box::new(|| BrowserSource::Nova { saved: true }),
            allow_wait: Duration::from_secs(60),
            note: Mutex::default(),
            own_dir: Some(dir),
            idle: Duration::from_secs(600),
            inner: Default::default(),
            stopped: Mutex::default(),
            shown: Mutex::default(),
            windows: false,
            seq: AtomicU64::new(1),
        })
    }

    /// Tests: a named executable for Nova's browser, the runs' pages from `source`, and how long an attach waits.
    #[cfg(test)]
    pub fn with_source(
        data: PathBuf,
        exe: PathBuf,
        source: BrowserSource,
        allow_wait: Duration,
    ) -> Arc<Self> {
        Arc::new(ChromeDriver {
            data,
            exe: Some(exe),
            source: Box::new(move || source.clone()),
            allow_wait,
            note: Mutex::default(),
            own_dir: None,
            idle: Duration::from_secs(600),
            inner: Default::default(),
            stopped: Mutex::default(),
            shown: Mutex::default(),
            windows: false,
            seq: AtomicU64::new(1),
        })
    }

    fn env(k: &str) -> Option<String> {
        std::env::var(k).ok()
    }

    /// The Edge or Chrome Sequence would start, when the machine has one.
    pub fn find_exe() -> Option<PathBuf> {
        find(os(), &Self::env, &|p| p.is_file())
    }

    /// Whether a browser Sequence can drive is installed.
    pub fn available() -> bool {
        Self::find_exe().is_some()
    }

    /// Whether Nova's browser starts on its saved profile: every source but the tests' throwaway one.
    fn saved(&self) -> bool {
        !matches!((self.source)(), BrowserSource::Nova { saved: false })
    }

    /// A browser for the runs, from where the setting points: the person's own, attached (they Allow it), or Nova's,
    /// launched. When theirs cannot be reached, Nova's starts on its saved profile and [`ChromeDriver::note`] says why.
    async fn start(&self) -> Result<Arc<Browser>, String> {
        let saved = match (self.source)() {
            BrowserSource::Nova { saved } => saved,
            BrowserSource::Yours(b) => match attach::attach(&b.user_data, self.allow_wait).await {
                Ok(cdp) => {
                    *self.note.lock().unwrap() = None;
                    return Ok(Browser::attached(cdp, b.user_data));
                }
                Err(e) => {
                    *self.note.lock().unwrap() = Some(e.line(b.name));
                    true
                }
            },
        };
        self.launch(None, false, saved).await
    }

    /// Attach the person's own browser `b` now (Settings: "Use your Chrome"), in place of whatever runs; kept for the app
    /// session, so the runs after it ask nothing more. An attached browser that is still connected is kept as it is.
    pub async fn attach_now(&self, b: &Installed) -> Result<(), AttachError> {
        if self.attached().await {
            return Ok(());
        }
        let cdp = attach::attach(&b.user_data, self.allow_wait).await?;
        let old = self
            .inner
            .lock()
            .await
            .replace(Browser::attached(cdp, b.user_data.clone()));
        *self.note.lock().unwrap() = None;
        if let Some(o) = old {
            o.shutdown().await;
        }
        Ok(())
    }

    /// Whether the runs are on the person's own browser now.
    pub async fn attached(&self) -> bool {
        self.inner
            .lock()
            .await
            .as_ref()
            .is_some_and(|b| !b.owned && !b.cdp.closed())
    }

    /// Why the runs use Nova's browser although the person's own was chosen, in one line.
    pub fn note(&self) -> Option<String> {
        self.note.lock().unwrap().clone()
    }

    /// `run`'s page as a tool would drive it, from whichever source the setting picks (made when `create`).
    pub async fn target(&self, run: &str, create: bool) -> Result<attach::Target, String> {
        let (b, t) = self.tab(run, create).await?;
        Ok(attach::Target {
            cdp: b.cdp.clone(),
            target: t.target,
            session: t.sid,
        })
    }

    /// Start Nova's browser: on `keep` (a profile folder and whether it is throwaway) when relaunching, else on the
    /// saved profile when `saved` or a throwaway one; in a window when `visible`.
    async fn launch(
        &self,
        keep: Option<(PathBuf, bool)>,
        visible: bool,
        saved: bool,
    ) -> Result<Arc<Browser>, String> {
        let exe = self
            .exe
            .clone()
            .or_else(Self::find_exe)
            .ok_or("No Edge or Chrome was found on this machine. Install one, or set SEQUENCE_BROWSER to its path.")?;
        let own = match &keep {
            Some((_, throwaway)) => !throwaway,
            None => saved,
        };
        let (profile, throwaway) = if let Some(k) = keep {
            k
        } else if own {
            // The saved browser: Nova's own profile that keeps what the person signed in to. The person's
            // Chrome profile itself cannot be driven since Chrome 136 (no debugging port on the default profile).
            (
                self.own_dir
                    .clone()
                    .unwrap_or_else(|| saved_profile(&self.data)),
                false,
            )
        } else {
            let root = self.data.join("browser");
            // Profiles of earlier sessions that crashed: anything a day old is stale.
            if let Ok(rd) = std::fs::read_dir(&root) {
                for e in rd.flatten() {
                    let old = e
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok());
                    if e.file_name().to_string_lossy().starts_with("profile-")
                        && old.is_some_and(|a| a > Duration::from_secs(86_400))
                    {
                        let _ = std::fs::remove_dir_all(e.path());
                    }
                }
            }
            (
                root.join(format!(
                    "profile-{}-{}",
                    std::process::id(),
                    self.seq.fetch_add(1, Ordering::Relaxed)
                )),
                true,
            )
        };
        std::fs::create_dir_all(&profile)
            .map_err(|e| format!("could not make the browser profile folder: {e}"))?;
        let port_file = profile.join("DevToolsActivePort");
        let _ = std::fs::remove_file(&port_file);
        let mut cmd = tokio::process::Command::new(&exe);
        cmd.arg(format!("--user-data-dir={}", profile.display()))
            .args((!(visible && self.windows)).then_some("--headless=new"))
            // Over ssh on macOS the login keychain refuses interaction, so headless Chrome in tests needs the mock keychain to persist cookies.
            .args(cfg!(all(test, target_os = "macos")).then_some("--use-mock-keychain"))
            .args([
                "--remote-debugging-port=0",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--disable-sync",
                "--mute-audio",
                "about:blank",
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        let mut tree =
            Tree::spawn(&mut cmd).map_err(|e| format!("could not start {}: {e}", exe.display()))?;
        let end = Instant::now() + Duration::from_secs(20);
        let found = loop {
            if let Some(found) = std::fs::read_to_string(&port_file)
                .ok()
                .and_then(|t| parse_active_port(&t))
            {
                break Some(found);
            }
            // The launcher may hand the browser to a new process and exit (Edge 156 on Windows does): only the deadline,
            // or nothing of the launch still running, is a failed start.
            if !tree.alive() || Instant::now() > end {
                break None;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        let cdp = match found {
            Some((port, path)) => Cdp::connect(port, &path)
                .await
                .map_err(|e| format!("could not connect to the browser: {e}")),
            None if own => Err(
                "The saved browser is already open in another window; close it, then try again"
                    .to_string(),
            ),
            None => Err("The browser did not start in time".to_string()),
        };
        let cdp = match cdp {
            Ok(cdp) => cdp,
            Err(e) => {
                // Nothing of a failed start is left: every process it started, and its throwaway profile.
                tree.end(Duration::ZERO).await;
                if throwaway {
                    remove_profile(&profile).await;
                }
                return Err(e);
            }
        };
        // Downloads stay off: a page cannot put a file on this machine.
        let _ = cdp
            .call(
                None,
                "Browser.setDownloadBehavior",
                json!({"behavior": "deny"}),
            )
            .await;
        let b = Arc::new(Browser {
            cdp,
            owned: true,
            tree: Mutex::new(Some(tree)),
            profile: Mutex::new(throwaway.then(|| profile.clone())),
            dir: profile,
            visible,
            tabs: Mutex::default(),
            last: Mutex::new(Instant::now()),
            busy: AtomicUsize::new(0),
        });
        let (watch, idle) = (b.clone(), self.idle);
        tokio::spawn(async move {
            let tick = (idle / 4).clamp(Duration::from_millis(10), Duration::from_secs(15));
            loop {
                tokio::time::sleep(tick).await;
                if watch.cdp.closed() {
                    return;
                }
                let in_use = watch.busy.load(Ordering::SeqCst) > 0;
                if !watch.visible && !in_use && watch.last.lock().unwrap().elapsed() > idle {
                    watch.shutdown().await;
                    return;
                }
            }
        });
        Ok(b)
    }

    /// The browser (started or attached when there is none, as the setting points) and `run`'s tab; the tab is made
    /// when `create`, in the agent's own window when the browser is the person's.
    async fn tab(&self, run: &str, create: bool) -> Result<(InUse, Tab), String> {
        if self.stopped.lock().unwrap().contains(run) {
            return Err("The person stopped the browser for this run. Do not use it again; tell them what you still need.".into());
        }
        let b = {
            let mut g = self.inner.lock().await;
            match g.as_ref().filter(|b| !b.cdp.closed()) {
                Some(b) => b.clone(),
                None => {
                    if !create {
                        return Err("no page is open; use browser_open first".into());
                    }
                    let b = self.start().await?;
                    *g = Some(b.clone());
                    b
                }
            }
        };
        let b = InUse::new(b);
        let have = b.tabs.lock().unwrap().get(run).cloned();
        if let Some(t) = have {
            return Ok((b, t));
        }
        if !create {
            return Err("no page is open; use browser_open first".into());
        }
        let (target, sid) = if b.owned {
            page::open_tab(&b.cdp).await?
        } else {
            attach::open_window(&b.cdp).await?
        };
        let tab = Tab {
            target,
            sid,
            refs: Arc::default(),
        };
        b.tabs.lock().unwrap().insert(run.into(), tab.clone());
        Ok((b, tab))
    }

    /// The person pressed Stop: these runs lose their tab and cannot open another.
    pub async fn stop_runs(&self, runs: &[String]) {
        for r in runs {
            let had = self
                .inner
                .lock()
                .await
                .as_ref()
                .is_some_and(|b| b.tabs.lock().unwrap().contains_key(r));
            if had {
                self.stopped.lock().unwrap().insert(r.clone());
                self.close(r).await;
            }
        }
    }

    /// End the browser now (before its saved profile's cookies change); the next call starts it again.
    pub async fn end(&self) {
        let b = self.inner.lock().await.take();
        if let Some(b) = b {
            b.shutdown().await;
        }
    }

    /// Whether a browser process is running now (tests, status).
    pub async fn running(&self) -> bool {
        self.inner
            .lock()
            .await
            .as_ref()
            .is_some_and(|b| !b.cdp.closed())
    }
}

#[async_trait]
impl BrowserDriver for ChromeDriver {
    async fn navigate(&self, run: &str, url: &str) -> Result<Page, String> {
        let (b, t) = self.tab(run, true).await?;
        page::navigate(&b.cdp, &t.sid, url).await
    }
    async fn back(&self, run: &str) -> Result<Page, String> {
        let (b, t) = self.tab(run, false).await?;
        page::back(&b.cdp, &t.sid).await
    }
    async fn reload(&self, run: &str) -> Result<Page, String> {
        let (b, t) = self.tab(run, false).await?;
        page::reload(&b.cdp, &t.sid).await
    }
    async fn previous(&self, run: &str) -> Result<Option<String>, String> {
        let (b, t) = self.tab(run, false).await?;
        page::previous(&b.cdp, &t.sid).await
    }
    async fn page(&self, run: &str) -> Result<Page, String> {
        let (b, t) = self.tab(run, false).await?;
        page::info(&b.cdp, &t.sid).await
    }
    async fn snapshot(&self, run: &str, text: bool) -> Result<String, String> {
        let (b, t) = self.tab(run, false).await?;
        page::snapshot(&b.cdp, &t.sid, &t.refs, text).await
    }
    async fn inspect(&self, run: &str, at: &Target) -> Result<Element, String> {
        let (b, t) = self.tab(run, false).await?;
        page::inspect(&b.cdp, &t.sid, &t.refs, at).await
    }
    async fn act(&self, run: &str, step: &Step) -> Result<Page, String> {
        let (b, t) = self.tab(run, false).await?;
        page::act(&b.cdp, &t.sid, &t.refs, step).await
    }
    async fn screenshot(&self, run: &str, at: Option<&str>) -> Result<String, String> {
        let (b, t) = self.tab(run, false).await?;
        page::screenshot(&b.cdp, &t.sid, &t.refs, at).await
    }
    async fn evaluate(&self, run: &str, expression: &str) -> Result<Value, String> {
        let (b, t) = self.tab(run, false).await?;
        page::eval(&b.cdp, &t.sid, expression).await
    }
    /// The browser is started again on the same profile, in a window or out of sight, so what the person signed in to
    /// stays; the run's page reopens where it was. Other runs lose their tab and open it again.
    async fn window(&self, run: &str, visible: bool) -> Result<Page, String> {
        if self.stopped.lock().unwrap().contains(run) {
            return Err("The person stopped the browser for this run. Do not use it again; tell them what you still need.".into());
        }
        // The person's own browser is already on screen: the run's window is brought forward, nothing restarts.
        let cur = self.inner.lock().await.clone();
        if let Some(b) = cur.filter(|b| !b.owned && !b.cdp.closed()) {
            let tab = b.tabs.lock().unwrap().get(run).cloned();
            let t = tab.ok_or("no page is open; use browser_open first")?;
            if visible {
                let _ = b
                    .cdp
                    .call(None, "Target.activateTarget", json!({"targetId": t.target}))
                    .await;
            }
            return page::info(&b.cdp, &t.sid).await;
        }
        let url = match self.page(run).await {
            Ok(p) => p.url,
            // The person closed the window they signed in with: the page reopens where it was.
            Err(e) => self.shown.lock().unwrap().get(run).cloned().ok_or(e)?,
        };
        if visible {
            self.shown.lock().unwrap().insert(run.into(), url.clone());
        } else {
            self.shown.lock().unwrap().remove(run);
        }
        {
            let mut g = self.inner.lock().await;
            let old = g.take();
            let keep = old.as_ref().filter(|b| !b.cdp.closed()).map(|b| {
                let tmp = b.profile.lock().unwrap().take();
                (b.dir.clone(), tmp.is_some())
            });
            if let Some(o) = old {
                o.shutdown().await;
            }
            *g = Some(self.launch(keep, visible, self.saved()).await?);
        }
        self.navigate(run, &url).await
    }
    async fn close(&self, run: &str) {
        let b = self.inner.lock().await.clone();
        let Some(b) = b else { return };
        let tab = b.tabs.lock().unwrap().remove(run);
        if let Some(t) = tab {
            let _ = b
                .cdp
                .call(None, "Target.closeTarget", json!({"targetId": t.target}))
                .await;
        }
        // The person's own browser stays connected for the next run: one Allow for the session.
        if b.tabs.lock().unwrap().is_empty() && b.owned {
            let mut g = self.inner.lock().await;
            if g.as_ref().is_some_and(|x| Arc::ptr_eq(x, &b)) {
                *g = None;
            }
            drop(g);
            b.shutdown().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| m.get(k).cloned()
    }

    #[test]
    fn candidates_are_ordered_per_os_and_an_explicit_path_comes_first() {
        let e = env(&[
            ("ProgramFiles(x86)", "C:/pf86"),
            ("ProgramFiles", "C:/pf"),
            ("LOCALAPPDATA", "C:/lad"),
            ("SEQUENCE_BROWSER", "D:/mine/browser.exe"),
        ]);
        let w = candidates("windows", &e);
        assert_eq!(w[0], PathBuf::from("D:/mine/browser.exe"));
        // Contract change (an installed Chrome could not be added at all): every Windows has
        // Edge, so Edge first meant an installed Chrome was never the one used. Chrome first, Edge when it is the only one.
        assert_eq!(
            w[1],
            PathBuf::from("C:/pf/Google/Chrome/Application/chrome.exe")
        );
        let edge = w
            .iter()
            .position(|p| p.ends_with("Microsoft/Edge/Application/msedge.exe"))
            .unwrap();
        assert!(
            w.iter()
                .rposition(|p| p.ends_with("Google/Chrome/Application/chrome.exe"))
                .unwrap()
                < edge,
            "every Chrome comes before Edge: {w:?}"
        );
        assert_eq!(w.len(), 6);
        assert!(candidates("macos", &env(&[]))[0]
            .to_string_lossy()
            .contains("Microsoft Edge"));
        let l = candidates("linux", &env(&[("PATH", "/usr/bin:/opt/bin")]));
        assert!(l.contains(&PathBuf::from("/opt/bin/chromium")));
        // find: the first that exists wins, none is None.
        let hit = find("windows", &e, &|p| p.ends_with("chrome.exe"));
        assert!(hit
            .unwrap()
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/")
            .contains("pf/Google"));
        assert!(find("windows", &e, &|_| false).is_none());
    }

    /// A profile whose files are still held 3 s after the browser exits (a busy Windows machine) is still deleted: the
    /// 2 s of tries ran out first and the close left it behind.
    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn a_profile_held_after_the_browser_exits_is_still_removed() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let p = root.path().join("profile-1-1");
        let held = p.join("Default");
        std::fs::create_dir_all(&held).unwrap();
        std::fs::write(held.join("Cookies"), b"x").unwrap();
        // Nothing in `Default` can be deleted until it is released.
        let mode = |m| std::fs::Permissions::from_mode(m);
        std::fs::set_permissions(&held, mode(0o500)).unwrap();
        let release = held.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(3)).await;
            std::fs::set_permissions(&release, mode(0o700)).unwrap();
        });
        remove_profile(&p).await;
        let left = p.exists();
        let _ = std::fs::set_permissions(&held, mode(0o700));
        assert!(!left, "the profile was left behind");
    }

    /// A browser left on a throwaway profile by an app that is gone is ended and its profile removed; one whose app still
    /// runs, and the person's own browser, are left alone.
    #[cfg(unix)]
    #[test]
    fn a_browser_whose_app_died_is_ended_and_no_other() {
        use std::os::unix::process::CommandExt;
        use std::process::{Child, Command};
        struct Kill(Vec<Child>);
        impl Drop for Kill {
            fn drop(&mut self) {
                for c in &mut self.0 {
                    unsafe { libc::killpg(c.id() as i32, libc::SIGKILL) };
                    let _ = c.wait();
                }
            }
        }
        // Stands in for a browser: a process with `dir` as its user data folder.
        let browser = |dir: &Path| {
            std::fs::create_dir_all(dir).unwrap();
            let mut c = Command::new("/bin/sh");
            c.arg("-c")
                .arg("while :; do sleep 1; done")
                .arg("fake-chrome")
                .arg("--headless=new")
                .arg(format!("--user-data-dir={}", dir.display()))
                .process_group(0);
            sequence_core::process::hide_console(&mut c);
            c.spawn().unwrap()
        };
        let data = tempfile::tempdir().unwrap();
        let root = data.path().join("browser");
        let mut gone = Command::new("true");
        sequence_core::process::hide_console(&mut gone);
        let mut gone = gone.spawn().unwrap();
        gone.wait().unwrap();
        let mut app = Command::new("sleep");
        app.arg("30").process_group(0);
        sequence_core::process::hide_console(&mut app);
        let app = app.spawn().unwrap();
        let orphan_dir = root.join(format!("profile-{}-1", gone.id()));
        let kept_dir = root.join(format!("profile-{}-1", app.id()));
        let theirs_dir = data.path().join("home").join("Chrome");
        let mut procs = Kill(vec![
            browser(&orphan_dir),
            browser(&kept_dir),
            browser(&theirs_dir),
            app,
        ]);

        let r = root.clone();
        let reaper = std::thread::spawn(move || reap_orphans(&r));
        let until = Instant::now() + Duration::from_secs(5);
        let mut ended = false;
        while !ended && Instant::now() < until {
            ended = procs.0[0].try_wait().unwrap().is_some();
            std::thread::sleep(Duration::from_millis(20));
        }
        reaper.join().unwrap();

        assert!(ended, "the browser of an app that is gone still runs");
        assert!(!orphan_dir.exists(), "its profile was left behind");
        assert!(
            procs.0[1].try_wait().unwrap().is_none(),
            "a browser whose app still runs was ended"
        );
        assert!(kept_dir.exists(), "a running app's profile was removed");
        assert!(
            procs.0[2].try_wait().unwrap().is_none(),
            "the person's own browser was ended"
        );
        assert!(theirs_dir.exists());
    }

    #[test]
    fn the_active_port_file_gives_the_port_and_the_token_path() {
        assert_eq!(
            parse_active_port("9222\n/devtools/browser/0a1b-2c\n"),
            Some((9222, "/devtools/browser/0a1b-2c".into()))
        );
        for bad in ["", "9222", "x\n/p", "9222\nnot-a-path", "70000\n/p"] {
            assert_eq!(parse_active_port(bad), None, "{bad:?}");
        }
    }
}
