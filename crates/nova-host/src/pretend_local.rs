//! Programs that only pretend to run models, each at a port of its own: one that speaks as Ollama, one as LM Studio, one as
//! the server of llama.cpp and one that only speaks as OpenAI does. Their words are those of the makers' pages.

use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaks {
    Ollama,
    Studio,
    Llama,
    OpenAi,
}

/// A model that lies there, or that could be had.
#[derive(Clone, Debug)]
pub struct Model {
    pub name: String,
    pub size: u64,
    pub can: u64,
    /// As it was set up. 0: nothing is set.
    pub keeps: u64,
    pub tools: bool,
    /// It runs elsewhere and only stands in the list.
    pub cloud: bool,
    /// It makes numbers of words and does not talk.
    pub embeds: bool,
}

impl Model {
    pub fn new(name: &str, size: u64) -> Self {
        Self { name: name.into(), size, can: 262_144, keeps: 0, tools: true, cloud: false, embeds: false }
    }
}

#[derive(Default)]
pub struct State {
    /// It is on the computer and not open: whoever calls is cut off.
    pub closed: bool,
    pub here: Vec<Model>,
    /// What somebody can download.
    pub shop: Vec<Model>,
    /// In memory, with how much each keeps in mind.
    pub loaded: Vec<(String, u64)>,
    /// So much of a model lies beside the graphics card, in hundredths.
    pub beside: u64,
    /// Whatever it is asked for, it keeps only so much in mind.
    pub stubborn: Option<u64>,
    /// The next downloads break off after so many hundredths.
    pub cuts: Vec<u64>,
    /// With these words it calls the tool. Nothing: as it was asked to.
    pub calls: Option<String>,
    /// It answers with nothing in it.
    pub empty: bool,
    /// As long as this stands here, whoever asks at this path waits.
    pub holds: String,
    /// The next one ends with these words.
    pub fails: Option<String>,
    /// Between two hundredths of a download.
    pub pace: Duration,
    /// What came of each download, in bytes.
    pub parts: HashMap<String, u64>,
    /// Each question: its way, its path and what was in it.
    pub asked: Vec<(String, Value)>,
    pub keys: Vec<String>,
}

#[derive(Clone)]
pub struct Town {
    pub url: &'static str,
    pub state: Arc<Mutex<State>>,
}

impl Town {
    pub fn new(speaks: Speaks) -> Self {
        let door = TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("http://{}", door.local_addr().expect("its address")).leak();
        let state = Arc::new(Mutex::new(State { pace: Duration::from_millis(1), ..State::default() }));
        let has = state.clone();
        std::thread::spawn(move || {
            for line in door.incoming().flatten() {
                let has = has.clone();
                if !crate::lock(&has).closed {
                    std::thread::spawn(move || _ = answers(line, speaks, &has));
                }
            }
        });
        Self { url, state }
    }

    pub fn now<T>(&self, does: impl FnOnce(&mut State) -> T) -> T {
        does(&mut crate::lock(&self.state))
    }

    /// Everything that was asked at one of these paths.
    pub fn asked(&self, path: &str) -> Vec<Value> {
        self.now(|it| it.asked.iter().filter(|(at, _)| at == path).map(|(_, body)| body.clone()).collect())
    }
}

/// Ollama with these models on a Mac with 24 GB. A download takes some four seconds, and four times that on a busy machine is still less than a test waits.
pub(crate) fn places(here: &Value) -> crate::Places {
    let town = Town::new(Speaks::Ollama);
    town.now(|it| {
        it.pace = Duration::from_millis(40);
        it.shop = vec![Model::new("mimo-v2.6:9b", 7_000_000_000), Model::new("gemma4:12b", 7_800_000_000)];
        for one in here.as_array().into_iter().flatten() {
            let model =
                Model::new(one["name"].as_str().unwrap_or("one:9b"), one["size"].as_u64().unwrap_or(5_000_000_000));
            it.here.push(Model { tools: one["tools"] != false, keeps: one["keeps"].as_u64().unwrap_or(0), ..model });
        }
    });
    crate::Places {
        ollama: town.url,
        studio: "http://127.0.0.1:9",
        llama: &[],
        room: || crate::Room { card: None, all: 24 << 30 },
        free: || None,
        has_ollama: || false,
        ..crate::Places::default()
    }
}

fn says(line: &mut TcpStream, status: u16, body: &Value) -> std::io::Result<()> {
    let body = body.to_string();
    write!(line, "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len())
}

fn answers(mut line: TcpStream, speaks: Speaks, state: &Mutex<State>) -> std::io::Result<()> {
    let mut reads = BufReader::new(line.try_clone()?);
    let mut first = String::new();
    reads.read_line(&mut first)?;
    let mut words = first.split(' ').map(str::to_owned);
    let (way, path) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    let (mut long, mut key) = (0, String::new());
    loop {
        let mut head = String::new();
        if reads.read_line(&mut head)? == 0 || head.trim().is_empty() {
            break;
        }
        let (name, value) = head.split_once(':').unwrap_or_default();
        match &*name.to_lowercase() {
            "content-length" => long = value.trim().parse().unwrap_or(0),
            "authorization" => key = value.trim().trim_start_matches("Bearer ").into(),
            _ => {}
        }
    }
    let mut body = vec![0; long];
    reads.read_exact(&mut body)?;
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    {
        let state = &mut *crate::lock(state);
        state.asked.push((path.clone(), body.clone()));
        state.keys.push(key);
    }
    while crate::lock(state).holds == path {
        std::thread::sleep(Duration::from_millis(10));
    }
    let name = body["model"].as_str().unwrap_or_default().to_owned();
    if speaks == Speaks::Ollama && path == "/api/pull" {
        return pulls(&mut line, &name, state);
    }
    let (status, said) = {
        let state = &mut *crate::lock(state);
        match (speaks, &*way, &*path) {
            (Speaks::Ollama, ..) => ollama(&path, &name, &body, state),
            (Speaks::Studio, "GET", "/api/v1/models") => (200, studio(state)),
            (Speaks::Studio, "POST", "/api/v1/models/load") => {
                let keeps = body["context_length"].as_u64().unwrap_or(4_096);
                state.loaded.push((name.clone(), state.stubborn.unwrap_or(keeps)));
                (200, json!({"type": "llm", "instance_id": name, "status": "loaded"}))
            }
            (Speaks::Studio, "POST", "/api/v1/models/unload") => {
                state.loaded.retain(|it| body["instance_id"] != *it.0);
                (200, json!({"instance_id": body["instance_id"]}))
            }
            (Speaks::Llama, "GET", "/props") => {
                let keeps = state.here.first().map_or(0, |it| it.keeps);
                (200, json!({"default_generation_settings": {"n_ctx": keeps}, "model_path": "/models/one.gguf"}))
            }
            (Speaks::Llama | Speaks::OpenAi, "GET", "/v1/models") => {
                let one = |it: &Model| {
                    let mut says = json!({"id": it.name, "object": "model"});
                    if speaks == Speaks::Llama {
                        says["meta"] = json!({"size": it.size, "n_ctx_train": it.can});
                    } else if it.keeps > 0 {
                        says["max_model_len"] = it.keeps.into();
                    }
                    says
                };
                (200, json!({"object": "list", "data": state.here.iter().map(one).collect::<Vec<_>>()}))
            }
            (_, "POST", "/v1/chat/completions") => talks(&name, &body, state),
            _ => (404, json!({"error": "404 page not found"})),
        }
    };
    says(&mut line, status, &said)
}

fn ollama(path: &str, name: &str, body: &Value, state: &mut State) -> (u16, Value) {
    let known = state.here.iter().position(|it| it.name == name);
    let unknown = || (404, json!({"error": format!("model '{name}' not found")}));
    match path {
        "/api/tags" => {
            let one = |it: &Model| {
                let mut says = json!({"name": it.name, "model": it.name, "size": it.size, "digest": digest(it),
                    "details": {"format": "gguf", "parameter_size": "9B"}});
                if it.cloud {
                    (says["remote_host"], says["remote_model"]) = ("https://ollama.com:443".into(), "huge".into());
                }
                says
            };
            (200, json!({"models": state.here.iter().map(one).collect::<Vec<_>>()}))
        }
        "/api/ps" => {
            let one = |(name, keeps): &(String, u64)| {
                let size = state.here.iter().find(|it| it.name == *name).map_or(0, |it| it.size) + keeps * 1_000;
                json!({"name": name, "model": name, "size": size, "size_vram": size - size / 100 * state.beside,
                    "context_length": keeps})
            };
            (200, json!({"models": state.loaded.iter().map(one).collect::<Vec<_>>()}))
        }
        "/api/show" => {
            let Some(it) = known.map(|at| &state.here[at]) else { return unknown() };
            let does = if it.embeds { json!(["embedding"]) } else { json!(["completion"]) };
            let set =
                if it.keeps > 0 { format!("temperature    0.7\nnum_ctx        {}", it.keeps) } else { String::new() };
            (
                200,
                json!({"capabilities": does, "parameters": set,
                "model_info": {"general.architecture": "one", "one.block_count": 42, "one.context_length": it.can}}),
            )
        }
        "/api/create" => {
            let Some(from) = state.here.iter().find(|it| body["from"] == *it.name).cloned() else { return unknown() };
            let keeps = body["parameters"]["num_ctx"].as_u64().unwrap_or(0);
            state.here.retain(|it| it.name != name);
            state.here.push(Model { name: name.into(), keeps, ..from });
            (200, json!({"status": "success"}))
        }
        "/api/delete" => {
            let Some(at) = known else { return unknown() };
            state.here.remove(at);
            state.loaded.retain(|it| it.0 != name);
            (200, Value::Null)
        }
        "/api/generate" => {
            if body["keep_alive"] == 0 {
                state.loaded.retain(|it| it.0 != name);
            }
            (200, json!({"model": name, "done": true}))
        }
        "/v1/chat/completions" => talks(name, body, state),
        // It names those of its cloud here, too, and does not say so.
        "/v1/models" => {
            let all: Vec<_> = state.here.iter().map(|it| json!({"id": it.name, "object": "model"})).collect();
            (200, json!({"object": "list", "data": all}))
        }
        _ => (404, json!({"error": "404 page not found"})),
    }
}

fn digest(it: &Model) -> String {
    format!("{} {} {}", it.name, it.size, it.keeps)
}

fn studio(state: &State) -> Value {
    let one = |it: &Model| {
        let loaded = state.loaded.iter().filter(|(name, _)| *name == it.name);
        let loaded: Vec<_> =
            loaded.map(|(name, keeps)| json!({"id": name, "config": {"context_length": keeps}})).collect();
        json!({"type": if it.embeds { "embedding" } else { "llm" }, "key": it.name, "display_name": it.name.to_uppercase(),
            "size_bytes": it.size, "max_context_length": it.can, "loaded_instances": loaded,
            "capabilities": {"vision": false, "trained_for_tool_use": it.tools}})
    };
    json!({"models": state.here.iter().map(one).collect::<Vec<_>>()})
}

/// It loads the model for it, as they all do, and uses a tool if it can.
fn talks(name: &str, body: &Value, state: &mut State) -> (u16, Value) {
    let Some(it) = state.here.iter().find(|it| it.name == name).cloned() else {
        return (404, json!({"error": {"message": format!("model '{name}' not found")}}));
    };
    if state.empty {
        return (200, json!({"choices": []}));
    }
    if !it.tools {
        let words = format!("registry.ollama.ai/library/{name} does not support tools");
        return (400, json!({"error": {"message": words, "type": "api_error"}}));
    }
    if !state.loaded.iter().any(|it| it.0 == name) {
        let keeps = state.stubborn.unwrap_or(if it.keeps > 0 { it.keeps } else { 4_096 });
        state.loaded.push((name.into(), keeps));
    }
    let calls = state.calls.clone().unwrap_or_else(|| r#"{"path": "plum.txt"}"#.into());
    let last = body["messages"].as_array().and_then(|all| all.last()).cloned().unwrap_or_default();
    let says = if last["role"] == "tool" {
        json!({"role": "assistant", "content": format!("It says: {}", last["content"].as_str().unwrap_or_default())})
    } else {
        let call = json!({"name": "read_file", "arguments": calls});
        json!({"role": "assistant", "content": "", "tool_calls": [{"id": "call_1", "type": "function", "function": call}]})
    };
    (200, json!({"choices": [{"index": 0, "message": says}]}))
}

/// In hundred steps, from where it was cut off before. Whoever hangs up keeps what came.
fn pulls(line: &mut TcpStream, name: &str, state: &Mutex<State>) -> std::io::Result<()> {
    line.write_all(b"HTTP/1.1 200 X\r\ncontent-type: application/x-ndjson\r\nconnection: close\r\n\r\n")?;
    let mut tells = |it: Value| line.write_all(format!("{it}\n").as_bytes());
    let (offer, fails, cut, pace) = {
        let state = &mut *crate::lock(state);
        let offer = state.shop.iter().find(|it| it.name == name).cloned();
        let cut = if state.cuts.is_empty() { 100 } else { state.cuts.remove(0) };
        (offer, state.fails.take(), cut, state.pace)
    };
    tells(json!({"status": "pulling manifest"}))?;
    let Some(offer) = offer else {
        return tells(json!({"error": "pull model manifest: file does not exist"}));
    };
    if let Some(error) = fails {
        return tells(json!({ "error": error }));
    }
    tells(json!({"status": "pulling small", "digest": "sha256:small", "total": 500, "completed": 500}))?;
    let step = offer.size / 100;
    for hundredth in 1..=100 {
        let done = step * hundredth;
        if crate::lock(state).parts.get(name).is_some_and(|it| *it >= done) {
            continue;
        }
        if hundredth > cut {
            return Ok(());
        }
        std::thread::sleep(pace);
        tells(json!({"status": "pulling large", "digest": "sha256:large", "total": offer.size, "completed": done}))?;
        crate::lock(state).parts.insert(name.into(), done);
    }
    crate::lock(state).here.push(offer);
    tells(json!({"status": "success"}))
}
