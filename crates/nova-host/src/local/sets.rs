//! From nothing to a model that works: the programs, the download, how much it keeps in mind, and a try.

use super::{
    FORGETS, NO_TOOLS, TOO_LARGE, Tried,
    asks::{At, Fault, Found, LOADS, bare, is_ours, ours},
    fits, log,
};
use crate::{Host, lock};
use nova_model::local::{Goes, OLLAMA, STUDIO, Step};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};

/// A download that says nothing for so long has broken off.
const SILENT: Duration = Duration::from_secs(60);
/// So often in a row it is taken up again without a byte more.
const TRIES: u32 = 3;
/// A large model reads for minutes before its first word.
const ANSWERS: Duration = Duration::from_secs(600);
const FILE: &str = "plum.txt";
/// Nobody guesses it.
const WORD: &str = "marble-47";

/// What ends it before the tick.
enum Not {
    /// Here it cannot be done, and with the next press neither. It stands in the row of the model.
    Ever,
    /// It stands where it broke, and goes on with the next press.
    Now(String),
}

impl From<String> for Not {
    fn from(words: String) -> Self {
        Self::Now(words)
    }
}

impl Host {
    /// On its own, until it is done, breaks or is stopped. One at a time.
    pub(super) fn sets_up(self: &Arc<Self>, id: &str) {
        let label = {
            let told = lock(&self.local.told);
            let row = told.here.iter().chain(&told.offers).find(|it| it.id == id || bare(&it.id) == bare(id));
            row.map_or_else(|| fits::label(id.split_once('/').map_or(id, |it| it.1)), |it| it.label.clone())
        };
        self.saves_local(|it| it.goes = id.into());
        self.tells_local(|it| it.goes = Some(Goes { id: id.into(), label, ..Goes::default() }));
        let (host, id, mut stops) = (self.clone(), id.to_owned(), self.local.stops.subscribe());
        self.spawn(async move {
            let done = tokio::select! {
                _ = stops.changed() => return,
                done = host.gets_on(&id) => done,
            };
            host.saves_local(|it| it.goes.clear());
            match done {
                Ok(()) | Err(Not::Ever) => {
                    host.looks_local().await;
                    host.tells_local(|it| it.goes = None);
                }
                Err(Not::Now(words)) => host.tells_local(|it| {
                    if let Some(goes) = &mut it.goes {
                        goes.no = words;
                    }
                }),
            }
        });
    }

    fn step(&self, step: Step) {
        self.tells_local(|it| {
            if let Some(goes) = &mut it.goes {
                goes.step = step;
            }
        });
    }

    async fn gets_on(self: &Arc<Self>, id: &str) -> Result<(), Not> {
        let Some(places) = self.limits.local else { return Ok(()) };
        // How the person gets a program is theirs. It goes on as soon as that is there.
        loop {
            self.looks_local().await;
            if lock(&self.local.told).missing.is_empty() {
                break;
            }
            sleep(places.pause).await;
        }
        let find = |id: &str| lock(&self.local.seen).find(id).cloned();
        let found = match find(id) {
            Some(it) => it,
            None => {
                let offer = fits::offers((places.room)()).into_iter().find(|it| it.id == id);
                let (Some(offer), Some((OLLAMA, name))) = (offer, id.split_once('/')) else {
                    return Err(Not::Now("This model is not here any more.".into()));
                };
                self.step(Step::Download);
                self.downloads(&At::new(places.ollama), name, offer.size, places.pause).await?;
                self.looks_local().await;
                find(id).ok_or_else(|| "The download is over, and the model is not there. Try it again.".to_owned())?
            }
        };
        self.step(Step::Context);
        let keeps = match (places.room)().keeps(found.size, found.can) {
            Some(keeps) => keeps,
            None if found.size == 0 || found.holds.is_some() => found.keeps,
            None => return Err(self.never(&found, TOO_LARGE)),
        };
        if found.can > 0 && found.can < fits::LEAST {
            return Err(self.never(&found, FORGETS));
        }
        let found = self.keeps_more(found, keeps).await?;
        self.step(Step::Try);
        self.frees(&found, fits::with(found.size, keeps)).await?;
        if found.id.starts_with(STUDIO) {
            self.loads(&found, keeps).await?;
        }
        self.tries(&found).await
    }

    /// Written down with the model, so that the next look says it too.
    fn never(self: &Arc<Self>, found: &Found, no: &'static str) -> Not {
        let tried = Tried { digest: found.digest.clone(), no: no.into(), ..Tried::default() };
        self.saves_local(|it| _ = it.tried.insert(found.id.clone(), tried));
        Not::Ever
    }

    /// Ollama goes on where it was cut off: https://docs.ollama.com/api/pull.
    async fn downloads(&self, at: &At, name: &str, size: u64, pause: Duration) -> Result<(), String> {
        let (mut best, mut idle) = (0, 0);
        loop {
            let why = match self.streams(at, name, size, &mut best, &mut idle).await {
                Ok(()) => return Ok(()),
                Err(why) => why,
            };
            log("a download broke off", &why);
            let words = why.words.to_lowercase();
            if words.contains("no space") || words.contains("not enough space") || words.contains("disk is full") {
                return Err(no_disk(size));
            }
            if words.contains("does not exist") || words.contains("not found") {
                return Err("Ollama does not have this model any more.".into());
            }
            idle += 1;
            if idle >= TRIES {
                return Err("The download broke off. It goes on from there when you try again.".into());
            }
            sleep(pause * idle).await;
        }
    }

    /// One line, until it is done or breaks. Each layer says of itself how far it is.
    async fn streams(&self, at: &At, name: &str, size: u64, best: &mut u64, idle: &mut u32) -> Result<(), Fault> {
        let mut came = at.opens("POST", "/api/pull", Some(&json!({"model": name, "stream": true}))).await?;
        let fault = |words: String| Fault { status: None, words };
        let mut layers: HashMap<String, (u64, u64)> = HashMap::new();
        let mut rest: Vec<u8> = vec![];
        loop {
            let piece = timeout(SILENT, came.chunk()).await.map_err(|_| fault("nothing came for a minute".into()))?;
            let piece = piece.map_err(|e| fault(e.without_url().to_string()))?;
            let Some(piece) = piece else { return Err(fault("it ended in the middle".into())) };
            rest.extend_from_slice(&piece);
            while let Some(end) = rest.iter().position(|it| *it == b'\n') {
                let line: Vec<u8> = rest.drain(..=end).collect();
                let Ok(line) = serde_json::from_slice::<Value>(&line) else { continue };
                if let Some(error) = line["error"].as_str() {
                    return Err(fault(error.into()));
                }
                if line["status"] == "success" {
                    return Ok(());
                }
                if let (Some(layer), Some(total)) = (line["digest"].as_str(), line["total"].as_u64()) {
                    let done = line["completed"].as_u64().unwrap_or(0);
                    // What came before is there already, so only the rest needs room.
                    let new = layers.insert(layer.into(), (done, total)).is_none();
                    let free = self.limits.local.filter(|_| new).and_then(|it| (it.free)());
                    if free.is_some_and(|free| free < total.saturating_sub(done)) {
                        return Err(fault("no space left for it".into()));
                    }
                }
            }
            let (done, of) = layers.values().fold((0, 0), |all, it| (all.0 + it.0, all.1 + it.1));
            if done > *best {
                (*best, *idle) = (done, 0);
            }
            self.tells_local(|it| {
                if let Some(goes) = &mut it.goes {
                    // The large one is not named first, and nobody wants to see it shrink.
                    (goes.done, goes.of) = (goes.done.max(done), goes.of.max(of).max(size));
                }
            });
        }
    }

    /// Ollama gives a model far less room than it can use, and forgets the beginning without a word. The person's own settings
    /// stay as they are: the model gets a second name with more, which shares its files.
    async fn keeps_more(self: &Arc<Self>, found: Found, keeps: u64) -> Result<Found, String> {
        if !found.id.starts_with(OLLAMA) || found.keeps >= keeps.min(fits::LEAST) {
            return Ok(found);
        }
        let failed = |why: &dyn std::fmt::Debug| {
            log("more room for a model", why);
            "Ollama did not give this model more room. Is it up to date?".to_owned()
        };
        let made = ours(&bare(&found.name));
        let ask = json!({"model": made, "from": bare(&found.name), "parameters": {"num_ctx": keeps}, "stream": false});
        found.at.asks("POST", "/api/create", Some(ask), LOADS).await.map_err(|why| failed(&why))?;
        self.looks_local().await;
        let id = format!("{OLLAMA}/{made}");
        let made = lock(&self.local.seen).all.iter().find(|it| it.id == id).cloned();
        // Its answer alone is no proof: a word that it does not know it takes in silence.
        made.filter(|it| it.keeps == keeps).ok_or_else(|| failed(&"it took it, and says nothing of it"))
    }

    /// One at a time. What Nova began before goes by itself. What the person has open there is theirs.
    pub(super) async fn frees(self: &Arc<Self>, found: &Found, takes: u64) -> Result<(), String> {
        let Some(places) = self.limits.local else { return Ok(()) };
        let all = lock(&self.local.seen).all.clone();
        let tried = self.saved_local().tried;
        let mut theirs: Vec<&Found> = vec![];
        for it in all.iter().filter(|it| it.holds.is_some() && it.id != found.id) {
            if is_ours(&it.name) || it.id.starts_with(STUDIO) && tried.contains_key(&it.id) {
                self.unloads(it).await;
            } else {
                theirs.push(it);
            }
        }
        if found.holds.is_some() || takes == 0 {
            return Ok(());
        }
        let held: u64 = theirs.iter().filter_map(|it| it.holds.as_ref()).map(|it| it.all).sum();
        match theirs.first() {
            Some(it) if !(places.room)().takes(found.size, held + takes) => {
                Err(format!("{} is still in memory. Let go of it first.", it.label))
            }
            _ => Ok(()),
        }
    }

    pub(super) async fn unloads(&self, found: &Found) {
        let (path, bodies) = if found.id.starts_with(OLLAMA) {
            ("/api/generate", vec![json!({"model": found.name, "keep_alive": 0})])
        } else if found.id.starts_with(STUDIO) {
            let all = found.at.asks("GET", "/api/v1/models", None, SILENT).await.unwrap_or_default();
            let it = all["models"].as_array().into_iter().flatten().find(|it| it["key"] == found.name).cloned();
            let loaded = it.unwrap_or_default()["loaded_instances"].as_array().cloned().unwrap_or_default();
            ("/api/v1/models/unload", loaded.iter().map(|it| json!({"instance_id": it["id"]})).collect())
        } else {
            return;
        };
        for body in bodies {
            if let Err(why) = found.at.asks("POST", path, Some(body), SILENT).await {
                log("letting go of a model", &why);
            }
        }
    }

    /// Where the program sets that when it loads one.
    pub(super) async fn loads(&self, found: &Found, keeps: u64) -> Result<(), String> {
        self.unloads(found).await;
        let mut ask = json!({"model": found.name});
        if keeps > 0 {
            ask["context_length"] = keeps.into();
        }
        found.at.asks("POST", "/api/v1/models/load", Some(ask), LOADS).await.map(drop).map_err(|why| {
            log("loading a model", &why);
            format!("{} could not load this model.", found.by)
        })
    }

    /// What Nova made of it first: as long as that is there, the files of the model stay.
    pub(super) async fn deletes(self: &Arc<Self>, found: &Found) {
        for name in [ours(&bare(&found.name)), bare(&found.name)] {
            let done = found.at.asks("DELETE", "/api/delete", Some(json!({"model": name})), SILENT).await;
            if let Err(why) = done.as_ref()
                && why.status != Some(404)
            {
                log("deleting a model", why);
            }
        }
        let name = bare(&found.id);
        self.saves_local(|it| it.tried.retain(|id, _| bare(id) != name));
    }

    /// It reads a made-up file with a tool and says what stands in it. That is all an agent does, only more often.
    async fn tries(self: &Arc<Self>, found: &Found) -> Result<(), Not> {
        let mut can = false;
        for _ in 0..2 {
            let began = Instant::now();
            match reads_a_file(&found.at, &found.name).await {
                Ok(true) => {
                    can = true;
                    break;
                }
                Ok(false) => {}
                Err(why) if why.words.contains("not support tools") => return Err(self.never(found, NO_TOOLS)),
                Err(why) => {
                    log("a try", &why);
                    let words = if began.elapsed() >= ANSWERS {
                        "It did not answer in ten minutes. It is too slow here."
                    } else {
                        "It broke off in the middle of the try. Try it again."
                    };
                    return Err(Not::Now(words.into()));
                }
            }
        }
        if !can {
            return Err(self.never(found, NO_TOOLS));
        }
        // Loaded now, so its program says how it really runs.
        self.looks_local().await;
        let now = lock(&self.local.seen).all.iter().find(|it| it.id == found.id).cloned();
        let now = now.ok_or_else(|| "The model is not there any more.".to_owned())?;
        let holds = now.holds.clone().unwrap_or_default();
        let keeps = if holds.keeps > 0 { holds.keeps } else { now.keeps };
        if keeps > 0 && keeps < fits::LEAST {
            return Err(self.never(&now, FORGETS));
        }
        let tried = Tried {
            digest: now.digest.clone(),
            no: String::new(),
            takes: if now.id.starts_with(OLLAMA) { holds.all } else { 0 },
            keeps,
            slow: holds.beside > 0,
        };
        self.saves_local(|it| _ = it.tried.insert(now.id.clone(), tried));
        Ok(())
    }
}

fn no_disk(size: u64) -> String {
    format!("The disk is too full. It takes {} GB.", size.div_ceil(1_000_000_000))
}

/// All of them speak this as OpenAI does.
async fn reads_a_file(at: &At, model: &str) -> Result<bool, Fault> {
    let path = json!({"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]});
    let tool = json!({"type": "function", "function": {
        "name": "read_file", "description": "Reads a file and gives its text.", "parameters": path}});
    let ask = format!("Read the file {FILE} with your tool. Then answer with the word in it and nothing else.");
    let mut talk = vec![json!({"role": "user", "content": ask})];
    let says = async |talk: &[Value]| {
        let body = json!({"model": model, "messages": talk, "tools": [tool.clone()], "stream": false});
        let it = at.asks("POST", "/v1/chat/completions", Some(body), ANSWERS).await?;
        Ok::<Value, Fault>(it["choices"][0]["message"].clone())
    };
    let first = says(&talk).await?;
    let call = first["tool_calls"][0].clone();
    // Most give them as text, and some as they are.
    let given =
        call["function"]["arguments"].as_str().map_or_else(|| call["function"]["arguments"].to_string(), Into::into);
    if call["function"]["name"] != "read_file" || !given.contains(FILE) {
        return Ok(false);
    }
    talk.push(first);
    talk.push(json!({"role": "tool", "tool_call_id": call["id"], "content": WORD}));
    let last = says(&talk).await?;
    Ok(last["content"].as_str().is_some_and(|it| it.contains(WORD)))
}
