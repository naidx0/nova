//! The `browser_*` harness tools in the app: a [`chrome::ChromeDriver`] (the person's own Chrome attached with their
//! Allow, or Nova's Edge or Chrome over DevTools on its own profile) behind `seq_mcp::browser::BrowserTool` (the approval
//! policy), asked through the approval hub, so the run's mode decides what asks. The daemon has no browser: this is the
//! app crate only. The workbench Browser tab and the chat card draw the `browser` widget events [`frame`] makes from each
//! result.
pub mod attach;
pub mod cdp;
pub mod chrome;
pub mod page;
mod tree;
pub mod window;
pub mod ws;

#[cfg(all(windows, any(test, feature = "testing")))]
pub(crate) use tree::win::contain_test_children;

use attach::{BrowserSource, Yours};
use chrome::ChromeDriver;
use seq_mcp::browser::{BrowserAsk, BrowserOut, BrowserTool};
use sequence_core::approval::ApprovalHub;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use window::{ChatOf, Placed};

/// The app's browser: the one it starts or attaches to (for the settings), where each run's page is (for Stop and for the
/// windows that show pages), and the policy in front of both.
pub struct BrowserHub {
    pub driver: Arc<ChromeDriver>,
    pub placed: Arc<Placed>,
    pub tool: Arc<BrowserTool>,
}

impl BrowserHub {
    /// A browser whose questions go to `hub` as tool `browser` ([`asked_by`]); `chat_of` says whose chat a run's page
    /// belongs beside.
    pub fn new(data: PathBuf, hub: Arc<ApprovalHub>, chat_of: ChatOf) -> BrowserHub {
        sweep_imported_cookies(&data);
        #[cfg(unix)]
        {
            let root = data.join("browser");
            std::thread::spawn(move || chrome::reap_orphans(&root));
        }
        let d = data.clone();
        let driver = ChromeDriver::new(data.clone(), move || source(&d));
        let theirs = move || matches!(source(&data), BrowserSource::Yours(_));
        let placed = Placed::new(Arc::default(), driver.clone(), chat_of, theirs);
        BrowserHub {
            tool: BrowserTool::new(placed.clone(), asked_by(hub)),
            placed,
            driver,
        }
    }

    /// Whether an agent has somewhere to open a page: a browser on this machine, or a window that shows pages.
    pub fn available(&self) -> bool {
        ChromeDriver::available() || self.placed.pages.open()
    }
}

/// The browser's questions, put to `hub` as tool `browser` and judged by the run's mode like any call: a new domain is a
/// network call and a submit or script is destructive, so Full access asks nothing and Auto asks both. Signing in is the
/// person's own step and waits on them in every mode.
pub fn asked_by(hub: Arc<ApprovalHub>) -> BrowserAsk {
    Arc::new(move |run: String, input: Value| {
        let hub = hub.clone();
        Box::pin(async move {
            if input["action"] == "sign_in" {
                hub.ask_person(&run, "browser", input).await
            } else {
                hub.request(&run, "browser", input).await
            }
        })
    })
}

fn settings_file(data: &Path) -> PathBuf {
    data.join("browser.json")
}

/// Which browser agents use: the person's own, signed in as them, or Nova's. Whether runs are listed the browser at all
/// is its one switch ([`enabled`]), and approvals follow each run's access mode (there is no "Ask each time").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserChoice {
    /// The person's own running Chrome (or Edge, Brave, Arc), attached with their Allow: their sign-ins, none held here.
    Yours,
    /// Nova's browser on its saved profile, where the person signs in once ("we just add our own, and log in on ours").
    Nova,
}

impl BrowserChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            BrowserChoice::Yours => "yours",
            BrowserChoice::Nova => "nova",
        }
    }

    /// A choice's word; the older words (`profile`, `separate`) were Nova's own browser, kept or throwaway.
    pub fn parse(s: &str) -> Option<BrowserChoice> {
        match s {
            "yours" => Some(BrowserChoice::Yours),
            "nova" | "profile" | "separate" => Some(BrowserChoice::Nova),
            _ => None,
        }
    }
}

/// The choice kept in `browser.json`, if any. "Ask each time" (gone), a damaged file or a word this version does not
/// know is none. A file from before the setting with the tool switch on had Nova's browser.
pub fn saved_choice(data: &Path) -> Option<BrowserChoice> {
    if let Ok(text) = std::fs::read_to_string(settings_file(data)) {
        let v: Value = crate::json_from_str(&text).ok()?;
        if let Some(word) = v.get("choice") {
            return word.as_str().and_then(BrowserChoice::parse);
        }
    }
    seq_mcp::ToolSwitches::load(&data.join(seq_mcp::TOOL_SWITCHES_FILE))
        .browser
        .then_some(BrowserChoice::Nova)
}

/// The choice when none is kept: the person's own browser when attaching to it works (it listens), else Nova's.
pub fn default_for(yours: &Yours) -> BrowserChoice {
    match yours {
        Yours::Ready(_) => BrowserChoice::Yours,
        Yours::Off(_) | Yours::None => BrowserChoice::Nova,
    }
}

/// Whether agents may use the browser in workspace `ws` (Main for `None`): the `tools_enabled.browser` setting, the
/// workspace's over Main's. It is the one switch every run is listed by and that the Tools row, the chat's setting card
/// and Settings > Browser read and write. On with nothing set; a person who had chosen to be asked on each run (an `ask`
/// kept in `browser.json` with the old `tools.json` switch off) keeps it off.
pub fn enabled(store: &sequence_core::Store, data: &Path, ws: Option<&str>) -> bool {
    match store
        .app_settings_tools_enabled(ws)
        .get("browser")
        .and_then(Value::as_bool)
    {
        Some(on) => on,
        None => !asked_each_time(data),
    }
}

/// Whether `browser.json` keeps the retired "Ask each time" while the old `tools.json` switch is off: such a person was
/// never listed the browser until they said yes, so it stays off until they turn it on.
fn asked_each_time(data: &Path) -> bool {
    let kept = std::fs::read_to_string(settings_file(data))
        .ok()
        .and_then(|t| crate::json_from_str::<Value>(&t).ok());
    kept.is_some_and(|v| v["choice"] == "ask")
        && !seq_mcp::ToolSwitches::load(&data.join(seq_mcp::TOOL_SWITCHES_FILE)).browser
}

/// Turn the browser on or off for Main (`ws` `None`) or one workspace.
pub fn set_enabled(store: &sequence_core::Store, ws: Option<&str>, on: bool) -> Result<(), String> {
    store
        .app_settings_set(ws, &json!({"tools_enabled": {"browser": on}}))
        .map(drop)
        .map_err(|e| e.message)
}

/// The mark that the retired import's cookies were swept, under the data folder.
const COOKIES_SWEPT: &str = "browser/cookies-swept";

/// Delete, once, the cookies the retired Bring from Chrome copied into Nova's saved browser: Nova holds none of the
/// person's sign-ins. Imported cookies carried no mark, so the saved browser's cookie files go whole; the rest of its
/// profile stays, and a later sign-in the person makes there is theirs (the sweep is marked done and never runs again).
pub fn sweep_imported_cookies(data: &Path) {
    let mark = data.join(COOKIES_SWEPT);
    if mark.exists() {
        return;
    }
    let profile = chrome::saved_profile(data).join("Default");
    for f in [
        "Network/Cookies",
        "Network/Cookies-journal",
        "Cookies",
        "Cookies-journal",
    ] {
        let _ = std::fs::remove_file(profile.join(f));
    }
    if let Some(dir) = mark.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&mark, b"");
}

/// The choice in force: the kept one, else the default on this machine.
pub fn choice(data: &Path) -> BrowserChoice {
    saved_choice(data).unwrap_or_else(|| default_for(&attach::detect()))
}

/// Remember `c` in `browser.json`. Which browser is not whether: the browser's switch ([`enabled`]) stays as it was.
pub fn set_choice(data: &Path, c: BrowserChoice) -> Result<(), String> {
    std::fs::create_dir_all(data).map_err(|e| e.to_string())?;
    std::fs::write(
        settings_file(data),
        json!({"choice": c.as_str()}).to_string(),
    )
    .map_err(|e| e.to_string())
}

/// Where the runs' pages come from for choice `c` with `yours` on this machine: the person's own browser when chosen
/// and installed (attaching may still fall back, saying why), else Nova's on its saved profile.
pub fn source_for(c: BrowserChoice, yours: Yours) -> BrowserSource {
    match (c, yours) {
        (BrowserChoice::Yours, Yours::Ready(b) | Yours::Off(b)) => BrowserSource::Yours(b),
        _ => BrowserSource::Nova { saved: true },
    }
}

/// [`source_for`] as kept in `data`, on this machine: read at each start of a browser.
pub fn source(data: &Path) -> BrowserSource {
    let yours = attach::detect();
    let c = saved_choice(data).unwrap_or_else(|| default_for(&yours));
    source_for(c, yours)
}

/// The `browser` widget event data for one result of run `run`: what the workbench tab and the chat card show. The page
/// text it carries is data, drawn as text; a screenshot rides as a data URL. The run names its page: the driver keeps one
/// page per run, so the Browser panel gives each run's page its own tab.
pub fn frame(out: &BrowserOut, run: &str) -> Value {
    let mut d = json!({"action": out.action, "url": out.url, "title": out.title, "run": run});
    if out.action == "read" {
        // The fence's first and last lines are for the model; the card shows the page.
        let body: Vec<&str> = out.text.lines().collect();
        let inner = if body.len() > 2 {
            &body[1..body.len() - 1]
        } else {
            &[][..]
        };
        d["text"] = json!(inner.join("\n").chars().take(2000).collect::<String>());
    }
    if let Some(img) = &out.image {
        d["src"] = json!(format!("data:image/jpeg;base64,{img}"));
    }
    if let Some(label) = &out.label {
        d["label"] = json!(label);
    }
    d
}

#[cfg(test)]
mod tests;
