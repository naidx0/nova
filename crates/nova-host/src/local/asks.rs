//! What the programs that run models here say of themselves, each at its own page of this computer and nowhere else.
//! https://docs.ollama.com/api, https://lmstudio.ai/docs/developer/rest and the server of llama.cpp (`/props`).

use super::Places;
use nova_model::local::{LLAMA, OLLAMA, OWN, STUDIO};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Mutex, time::Duration};
use tokio::time::timeout;

/// For a program that is there and has to look into its files. One that is not there says so at once.
const SAYS: Duration = Duration::from_secs(5);
/// Loading many gigabytes from the disk.
pub(super) const LOADS: Duration = Duration::from_secs(300);
/// What Nova makes of a model has this behind its name, so that whoever finds it in their list knows where it came from.
const OURS: &str = "-nova";

/// Why an answer did not come. The words are the program's own, for the log.
#[derive(Debug)]
pub(super) struct Fault {
    /// Nothing: nobody answered.
    pub status: Option<u16>,
    pub words: String,
}

impl Fault {
    fn silent(words: impl ToString) -> Self {
        Self { status: None, words: words.to_string() }
    }

    fn of(status: u16, body: &[u8]) -> Self {
        let words = String::from_utf8_lossy(&body[..body.len().min(2_000)]).into_owned();
        Self { status: Some(status), words }
    }
}

/// A program of this computer.
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct At {
    pub url: String,
    pub key: Option<String>,
}

impl At {
    pub fn new(url: &str) -> Self {
        Self { url: url.into(), key: None }
    }

    /// The answer as it begins to come. Nobody stands between: a proxy for the network knows nothing of this computer.
    pub async fn opens(&self, way: &str, path: &str, body: Option<&Value>) -> Result<reqwest::Response, Fault> {
        let http = nova_mcp::client::http(&self.url).map_err(Fault::silent)?;
        let http = http.no_proxy().connect_timeout(SAYS).build().map_err(Fault::silent)?;
        let way = reqwest::Method::from_bytes(way.as_bytes()).map_err(Fault::silent)?;
        let mut call = http.request(way, format!("{}{path}", self.url));
        if let Some(key) = &self.key {
            call = call.bearer_auth(key);
        }
        if let Some(body) = body {
            call = call.header("content-type", "application/json").body(body.to_string());
        }
        // The address could be in it, and a key in that.
        let came = call.send().await.map_err(|e| Fault::silent(e.without_url()))?;
        if came.status().is_success() {
            return Ok(came);
        }
        let status = came.status().as_u16();
        Err(Fault::of(status, &came.bytes().await.unwrap_or_default()))
    }

    pub async fn asks(&self, way: &str, path: &str, body: Option<Value>, within: Duration) -> Result<Value, Fault> {
        let all = async {
            let came = self.opens(way, path, body.as_ref()).await?;
            let status = came.status().as_u16();
            let said = came.bytes().await.map_err(|e| Fault::silent(e.without_url()))?;
            if said.is_empty() {
                return Ok(Value::Null);
            }
            serde_json::from_slice(&said).map_err(|_| Fault::of(status, &said))
        };
        timeout(within, all).await.unwrap_or_else(|_| Err(Fault::silent("no answer in time")))
    }

    async fn gets(&self, path: &str) -> Option<Value> {
        self.asks("GET", path, None, SAYS).await.ok()
    }
}

/// What it holds in memory now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Holds {
    pub all: u64,
    /// So much of it runs on the processor, where the program says that.
    pub beside: u64,
    pub keeps: u64,
}

/// A model as its program tells of it.
#[derive(Clone, Default)]
pub(super) struct Found {
    pub id: String,
    /// What its program calls it.
    pub name: String,
    pub label: String,
    pub by: String,
    pub at: At,
    pub size: u64,
    /// Another model under the same name has another one.
    pub digest: String,
    /// Tokens that it can keep in mind at most. 0: nobody said.
    pub can: u64,
    /// So many it keeps as it is set up. 0: nobody said.
    pub keeps: u64,
    pub holds: Option<Holds>,
    /// Why it is of no use here, whatever a try would say.
    pub no: String,
}

/// Everything that was found, and who answered.
#[derive(Clone, Default)]
pub(super) struct Seen {
    pub ollama: bool,
    pub all: Vec<Found>,
}

impl Seen {
    /// Also by the name of the one that Nova's own was made from.
    pub fn find(&self, id: &str) -> Option<&Found> {
        self.all.iter().find(|it| it.id == id).or_else(|| self.all.iter().find(|it| bare(&it.id) == id))
    }
}

pub(super) fn is_ours(name: &str) -> bool {
    bare(name) != name
}

/// `gemma4-nova:12b` was made of `gemma4:12b`.
pub(super) fn bare(name: &str) -> String {
    let (before, tag) = name.rsplit_once(':').unwrap_or((name, ""));
    let before = before.strip_suffix(OURS).unwrap_or(before);
    if tag.is_empty() { before.into() } else { format!("{before}:{tag}") }
}

pub(super) fn ours(name: &str) -> String {
    let (before, tag) = name.rsplit_once(':').unwrap_or((name, "latest"));
    format!("{before}{OURS}:{tag}")
}

/// What `/api/show` said of a model. It stays as long as the model is the same, and it is long.
#[derive(Clone, Default)]
struct Shown {
    talks: bool,
    can: u64,
    keeps: u64,
}

#[derive(Default)]
pub(super) struct Known(Mutex<HashMap<String, Shown>>);

fn text(it: &Value) -> &str {
    it.as_str().unwrap_or_default()
}

fn list(it: &Value) -> &[Value] {
    it.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn number(it: &Value) -> u64 {
    it.as_u64().unwrap_or(0)
}

impl Known {
    /// Looks at all places at once. One that is not there takes a moment to say so on Windows.
    pub async fn look(&self, places: &Places, own: Option<At>) -> Seen {
        let own = async {
            match own {
                Some(at) => at_an_address(at).await,
                None => vec![],
            }
        };
        let runs = llamas(places.llama);
        let (ollama, studio, llama, own) =
            tokio::join!(self.ollama(At::new(places.ollama)), studio(At::new(places.studio)), runs, own);
        let answers = ollama.is_some();
        let mut all: Vec<Found> = ollama.unwrap_or_default().into_iter().chain(studio).chain(llama).collect();
        // The address can be that of one of these, and there it is known better.
        let new = |it: &Found| !all.iter().any(|one| one.at.url == it.at.url);
        let own: Vec<Found> = own.into_iter().filter(new).collect();
        all.extend(own);
        Seen { ollama: answers, all }
    }

    /// Those of its cloud stand in the same list, and are told apart by where they run.
    async fn ollama(&self, at: At) -> Option<Vec<Found>> {
        let all = at.gets("/api/tags").await.filter(|it| it["models"].is_array())?;
        let loaded = at.gets("/api/ps").await.unwrap_or_default();
        let mut found = vec![];
        for it in list(&all["models"]) {
            if !text(&it["remote_host"]).is_empty() || !text(&it["remote_model"]).is_empty() {
                continue;
            }
            let (name, digest) = (text(&it["name"]), text(&it["digest"]));
            let Some(shown) = self.shown(&at, name, digest).await.filter(|it| it.talks) else { continue };
            let now = list(&loaded["models"]).iter().find(|it| it["name"] == name);
            found.push(Found {
                id: format!("{OLLAMA}/{name}"),
                name: name.into(),
                label: super::fits::label(&bare(name)),
                by: "Ollama".into(),
                at: at.clone(),
                size: number(&it["size"]),
                digest: digest.into(),
                can: shown.can,
                keeps: shown.keeps,
                holds: now.map(|it| Holds {
                    all: number(&it["size"]),
                    beside: number(&it["size"]).saturating_sub(number(&it["size_vram"])),
                    keeps: number(&it["context_length"]),
                }),
                no: String::new(),
            });
        }
        Some(found)
    }

    async fn shown(&self, at: &At, name: &str, digest: &str) -> Option<Shown> {
        if let Some(it) = crate::lock(&self.0).get(digest) {
            return Some(it.clone());
        }
        let it = at.asks("POST", "/api/show", Some(json!({"model": name})), SAYS).await.ok()?;
        let does = |what: &str| list(&it["capabilities"]).iter().any(|it| it == what);
        // An older one does not say what a model is for.
        let talks = does("completion") || !it["capabilities"].is_array();
        let says = it["model_info"].as_object();
        let can = says.and_then(|all| all.iter().find(|(key, _)| key.ends_with(".context_length")));
        let keeps = text(&it["parameters"]).lines().filter_map(|it| it.trim().strip_prefix("num_ctx"));
        let keeps = keeps.filter_map(|it| it.trim().parse().ok()).next_back().unwrap_or(0);
        let shown = Shown { talks, can: can.map_or(0, |it| number(it.1)), keeps };
        crate::lock(&self.0).insert(digest.into(), shown.clone());
        Some(shown)
    }
}

async fn studio(at: At) -> Vec<Found> {
    let Some(all) = at.gets("/api/v1/models").await else { return vec![] };
    let talks = list(&all["models"]).iter().filter(|it| it["type"] == "llm");
    let one = |it: &Value| {
        let (name, size) = (text(&it["key"]), number(&it["size_bytes"]));
        let keeps = list(&it["loaded_instances"]).iter().map(|it| number(&it["config"]["context_length"])).max();
        Found {
            id: format!("{STUDIO}/{name}"),
            name: name.into(),
            label: text(&it["display_name"]).into(),
            by: "LM Studio".into(),
            at: at.clone(),
            size,
            digest: text(&it["selected_variant"]).into(),
            can: number(&it["max_context_length"]),
            keeps: 0,
            // It says that it is loaded, and not how much that takes.
            holds: keeps.map(|keeps| Holds { all: size, beside: 0, keeps }),
            no: if it["capabilities"]["trained_for_tool_use"] == false {
                super::NO_TOOLS.into()
            } else {
                String::new()
            },
        }
    };
    talks.map(one).collect()
}

/// The port says nothing: others answer there as well. What it says of itself does.
async fn llama(at: At) -> Vec<Found> {
    let Some(it) = at.gets("/props").await else { return vec![] };
    let keeps = number(&it["default_generation_settings"]["n_ctx"]);
    if keeps == 0 {
        return vec![];
    }
    let all = at.gets("/v1/models").await.unwrap_or_default();
    let one = |it: &Value| {
        let (name, size) = (text(&it["id"]), number(&it["meta"]["size"]));
        Found {
            id: format!("{LLAMA}/{name}"),
            name: name.into(),
            // It names a model by its file.
            label: name.rsplit(['/', '\\']).next().unwrap_or(name).trim_end_matches(".gguf").into(),
            by: "llama.cpp".into(),
            at: at.clone(),
            size,
            digest: format!("{name} {size}"),
            can: keeps,
            keeps,
            holds: Some(Holds { all: size, beside: 0, keeps }),
            no: String::new(),
        }
    };
    list(&all["data"]).iter().take(1).map(one).collect()
}

async fn llamas(all: &'static [&'static str]) -> Vec<Found> {
    let mut looks = tokio::task::JoinSet::new();
    all.iter().for_each(|url| _ = looks.spawn(llama(At::new(url))));
    let mut found = vec![];
    while let Some(it) = looks.join_next().await {
        found.extend(it.unwrap_or_default());
    }
    found
}

/// Any program that speaks as OpenAI does. Few say how much a model keeps in mind.
async fn at_an_address(at: At) -> Vec<Found> {
    let all = at.gets("/v1/models").await.unwrap_or_default();
    let one = |it: &Value| {
        let name = text(&it["id"]);
        let keeps = number(&it["max_model_len"]).max(number(&it["context_length"]));
        Found {
            id: format!("{OWN}/{name}"),
            name: name.into(),
            label: name.rsplit('/').next().unwrap_or(name).into(),
            by: at.url.split_once("://").map_or(&*at.url, |it| it.1).into(),
            at: at.clone(),
            digest: format!("{} {name}", at.url),
            can: keeps,
            keeps,
            ..Found::default()
        }
    };
    list(&all["data"]).iter().filter(|it| !text(&it["id"]).is_empty()).map(one).collect()
}

/// An address of this computer without path, key or name in it. Nothing for all others: what a person says to a model that
/// runs here does not leave the computer by a typing error.
pub(super) fn address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let whole = if typed.contains("://") { typed.into() } else { format!("http://{typed}") };
    let it = reqwest::Url::parse(&whole).ok()?;
    let host = it.host_str()?;
    let ip = host.trim_matches(['[', ']']).parse::<std::net::IpAddr>();
    let here = host == "localhost" || ip.is_ok_and(|it| it.is_loopback());
    let plain = ["http", "https"].contains(&it.scheme()) && it.username().is_empty() && it.password().is_none();
    let port = it.port().map(|it| format!(":{it}")).unwrap_or_default();
    (here && plain).then(|| format!("{}://{host}{port}", it.scheme()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_nova_made_says_so_in_its_name() {
        for (name, made) in [
            ("gemma4:12b", "gemma4-nova:12b"),
            ("someone/gemma4:12b", "someone/gemma4-nova:12b"),
            ("gemma4", "gemma4-nova:latest"),
        ] {
            assert_eq!(ours(name), made);
            assert!(is_ours(made) && !is_ours(name));
        }
        assert_eq!(bare("ollama/gemma4-nova:12b"), "ollama/gemma4:12b");
    }

    #[test]
    fn only_an_address_of_this_computer_counts() {
        for (typed, is) in [
            ("http://127.0.0.1:8000/v1", "http://127.0.0.1:8000"),
            (" localhost:8000 ", "http://localhost:8000"),
            ("https://[::1]:8443", "https://[::1]:8443"),
            ("127.0.0.9", "http://127.0.0.9"),
        ] {
            assert_eq!(address(typed).as_deref(), Some(is));
        }
        for typed in [
            "https://models.example.com",
            "http://192.168.1.20:8000",
            "http://localhost.example.com:8000",
            "http://127.0.0.1.example.com",
            "http://0.0.0.0:8000",
            "http://me:hush@127.0.0.1:8000",
            "file:///etc/hosts",
            "",
        ] {
            assert_eq!(address(typed), None, "{typed}");
        }
    }
}
