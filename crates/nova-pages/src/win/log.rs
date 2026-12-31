//! What the engine tells of a page's requests. It says so to its own tools and to nobody else, so no site can notice it.

use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

use serde_json::{Value, json};

use super::both::Page;
use crate::log::Sort;

pub const TOLD: [&str; 4] =
    ["Network.requestWillBeSent", "Network.responseReceived", "Network.loadingFinished", "Network.loadingFailed"];

/// An error of a script is heard only where the script runs, so on a page of this computer Nova listens there too.
const THROWN: &str = r#"(() => {
  if (location.protocol !== "file:" && !/^(localhost|.+\.localhost|127\.\d+\.\d+\.\d+|\[::1\])$/.test(location.hostname)) return;
  let left = 20;
  const says = (words, at) => {
    if (left === 20) setTimeout(() => left = 20, 1000);
    if (left-- > 0) dispatchEvent(new CustomEvent("nova-console", { detail: `uncaught: ${words} @ ${at}`.slice(0, 500) }));
  };
  addEventListener("error", (e) => { if (e instanceof ErrorEvent) says(e.message, e.filename ? `${e.filename}:${e.lineno}` : ""); }, true);
  addEventListener("unhandledrejection", (e) => { try { says(e.reason?.message ?? e.reason, ""); } catch {} });
})();"#;

fn sort(kind: &str) -> Sort {
    match kind {
        "Document" => Sort::Frame,
        "Stylesheet" => Sort::Style,
        "Image" => Sort::Picture,
        "Media" => Sort::Media,
        "Font" => Sort::Font,
        "Script" => Sort::Script,
        "XHR" | "Fetch" | "EventSource" => Sort::Fetch,
        "Ping" | "CSPViolationReport" => Sort::Beacon,
        _ => Sort::Other,
    }
}

fn trouble(why: &str) -> &str {
    match why.trim_start_matches("net::") {
        "ERR_NAME_NOT_RESOLVED" => "there is no site by that name",
        "ERR_CONNECTION_REFUSED" | "ERR_CONNECTION_TIMED_OUT" | "ERR_TIMED_OUT" => "the site does not answer",
        "ERR_INTERNET_DISCONNECTED" => "this computer is not on the internet",
        why => why,
    }
}

impl Page {
    /// From now on, in this conversation with the engine. Nothing that a page is sent is kept for us.
    pub fn hears_loads(&self, session: &str) {
        let none = json!({ "maxTotalBufferSize": 0, "maxResourceBufferSize": 0, "maxPostDataSize": 0 });
        self.fire(session, "Network.enable", &none);
        for (source, world) in
            [(include_str!("../log.js"), Some("nova")), (include_str!("../console.js"), None), (THROWN, None)]
        {
            let mut script = json!({ "source": source, "runImmediately": true });
            if let Some(world) = world {
                script["worldName"] = world.into();
            }
            self.fire(session, "Page.addScriptToEvaluateOnNewDocument", &script);
        }
        self.shared.board().log.hears = true;
    }

    pub fn loads(&self, name: &str, what: &Value) {
        let words = |it: &Value| it.as_str().unwrap_or_default().to_owned();
        let id = BuildHasherDefault::<DefaultHasher>::default().hash_one(words(&what["requestId"]));
        // A site that only sends one on can keep something too, and no page ever stands there.
        let from = &what["redirectResponse"]["url"];
        if from.is_string() && what["type"] == "Document" {
            let mut ways = self.ways.borrow_mut();
            ways.push(words(from));
            let most = ways.len().saturating_sub(20);
            ways.drain(..most);
        }
        let mut board = self.shared.board();
        match name {
            "Network.requestWillBeSent" => {
                let to = words(&what["request"]["url"]);
                if what["redirectResponse"].is_object() {
                    return board.log.moves(id, &to);
                }
                let mut kind = sort(what["type"].as_str().unwrap_or_default());
                // The first document of all is the page's own, and its frame stays the same.
                if kind == Sort::Frame {
                    let mut main = self.main.borrow_mut();
                    if main.is_empty() {
                        *main = words(&what["frameId"]);
                    }
                    if *main == words(&what["frameId"]) {
                        kind = Sort::Page;
                    }
                }
                board.log.sends(id, kind, &words(&what["request"]["method"]), &to);
            }
            "Network.responseReceived" => {
                let it = &what["response"];
                let status = it["status"].as_u64().and_then(|it| u16::try_from(it).ok());
                let size = it["headers"].as_object().and_then(|all| {
                    let of = all.iter().find(|it| it.0.eq_ignore_ascii_case("content-length"))?;
                    of.1.as_str()?.parse().ok()
                });
                board.log.answers(id, status, size, it["fromDiskCache"] == true);
            }
            "Network.loadingFinished" => board.log.ends(id, None),
            _ => {
                // Whoever leaves a page gives up what was on its way.
                let why = what["errorText"].as_str().filter(|_| what["canceled"] != true);
                let why = match what["blockedReason"].as_str() {
                    Some("csp") => Some("the page's own rule"),
                    Some("mixed-content") => Some("it is not encrypted"),
                    Some(_) => Some("the engine did not let it through"),
                    None => why.map(trouble),
                };
                board.log.ends(id, why);
            }
        }
    }
}
