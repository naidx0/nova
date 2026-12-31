//! From nothing to a model that works: the programs, the download, how much it keeps in mind, and a try.

use super::{
    Busy, FORGETS, Job, Made, NO_TOOLS, TOO_LARGE, Tried,
    asks::{At, Fault, Found, LOADS, ours},
    fits, log,
};
use crate::{Host, lock};
use nova_model::local::{BROKE_OFF, Goes, OLLAMA, STUDIO, Step};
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

const ANOTHER: &str = "It is another model by now. Try it again.";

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
    /// On its own, until it is done, breaks or is stopped. One at a time: false when another one is on its way. `gets`: so
    /// much the press said there is to download, or 0.
    pub(super) fn sets_up(self: &Arc<Self>, id: &str, gets: u64) -> bool {
        let label = {
            let told = lock(&self.local.told);
            let row = told.here.iter().chain(&told.offers).find(|it| it.id == id);
            row.map_or_else(|| fits::label(id.split_once('/').map_or(id, |it| it.1)), |it| it.label.clone())
        };
        let mut n = 0;
        // In one go, so that of two presses in the same moment one is first.
        self.tells_local(|it| {
            if it.goes.as_ref().is_none_or(|it| !it.no.is_empty()) {
                it.goes = Some(Goes { id: id.into(), label, ..Goes::default() });
                self.local.job.send_modify(|job| {
                    *job += 1;
                    n = *job;
                });
            }
        });
        if n == 0 {
            return false;
        }
        self.saves_local(|it| {
            if *self.local.job.borrow() == n {
                it.goes = Some(Job { id: id.into(), gets, n });
            }
        });
        let (host, id, mut job) = (self.clone(), id.to_owned(), self.local.job.subscribe());
        self.spawn(async move {
            let done = tokio::select! {
                () = async { _ = job.wait_for(|it| *it != n).await } => return,
                done = host.gets_on(&id, gets, n) => done,
            };
            host.saves_local(|it| it.goes = it.goes.take().filter(|job| job.n != n));
            match done {
                Ok(()) | Err(Not::Ever) => {
                    host.looks_local().await;
                    host.tells_job(n, |it| *it = None);
                }
                Err(Not::Now(words)) => host.goes_on_with(n, |goes| goes.no = words),
            }
        });
        true
    }

    /// Only as long as it is still this one that is being set up.
    fn tells_job(&self, n: u64, change: impl FnOnce(&mut Option<Goes>)) {
        self.tells_local(|it| {
            if *self.local.job.borrow() == n {
                change(&mut it.goes);
            }
        });
    }

    fn goes_on_with(&self, n: u64, change: impl FnOnce(&mut Goes)) {
        self.tells_job(n, |it| {
            if let Some(goes) = it {
                change(goes);
            }
        });
    }

    async fn gets_on(self: &Arc<Self>, id: &str, gets: u64, n: u64) -> Result<(), Not> {
        let step = |step| self.goes_on_with(n, |goes| goes.step = step);
        let Some(places) = self.limits.local else { return Ok(()) };
        // How the person gets a program is theirs. It goes on as soon as that is there.
        loop {
            self.looks_local().await;
            if lock(&self.local.told).missing.is_empty() {
                break;
            }
            sleep(places.pause).await;
        }
        let find = |id: &str| {
            let seen = lock(&self.local.seen);
            seen.made_of(id).or_else(|| seen.find(id)).cloned()
        };
        let found = match find(id) {
            Some(it) => it,
            // Nobody was told how much there is to download.
            None if gets == 0 => return Err(Not::Now("This model does not answer. Try it again.".into())),
            None => {
                let offer = fits::offers((places.room)()).into_iter().find(|it| it.id == id && it.size == gets);
                let (Some(offer), Some((OLLAMA, name))) = (offer, id.split_once('/')) else {
                    return Err(Not::Now("This model is not here any more.".into()));
                };
                step(Step::Download);
                self.downloads(&At::new(places.ollama), name, offer.size, places.pause, n).await?;
                self.looks_local().await;
                find(id).ok_or_else(|| "The download is over, and the model is not there. Try it again.".to_owned())?
            }
        };
        step(Step::Context);
        let keeps = match (places.room)().keeps(found.size, found.can) {
            Some(keeps) => keeps,
            None if found.size == 0 || found.holds.is_some() => found.keeps,
            None => return Err(self.never(&found, TOO_LARGE)),
        };
        if found.can > 0 && found.can < fits::LEAST {
            return Err(self.never(&found, FORGETS));
        }
        let found = self.keeps_more(found, keeps).await?;
        step(Step::Try);
        let found = {
            let _one = self.local.loads.lock().await;
            self.looks_local().await;
            let now = lock(&self.local.seen).all.iter().find(|it| it.id == found.id).cloned();
            let now = now.filter(|it| (&it.at.url, &it.digest) == (&found.at.url, &found.digest));
            let found = now.ok_or_else(|| ANOTHER.to_owned())?;
            self.frees(&found, keeps).await?;
            if found.id.starts_with(STUDIO) {
                self.loads(&found, keeps).await?;
            }
            found
        };
        let _works = self.works_with(Busy { thing: None, model: found.id.clone(), begun: true });
        self.tries(&found).await
    }

    /// Written down with the model, so that the next look says it too.
    fn never(self: &Arc<Self>, found: &Found, no: &'static str) -> Not {
        let tried = Tried { digest: found.digest.clone(), no: no.into(), ..Tried::default() };
        self.saves_local(|it| _ = it.tried.insert(found.id.clone(), tried));
        Not::Ever
    }

    /// Ollama goes on where it was cut off: https://docs.ollama.com/api/pull.
    async fn downloads(&self, at: &At, name: &str, size: u64, pause: Duration, n: u64) -> Result<(), String> {
        let (mut best, mut idle) = (0, 0);
        loop {
            let why = match self.streams(at, name, (size, n), &mut best, &mut idle).await {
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
                return Err(BROKE_OFF.into());
            }
            sleep(pause * idle).await;
        }
    }

    /// One line, until it is done or breaks. Each layer says of itself how far it is.
    async fn streams(
        &self,
        at: &At,
        name: &str,
        (size, n): (u64, u64),
        best: &mut u64,
        idle: &mut u32,
    ) -> Result<(), Fault> {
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
            // The large one is not named first, and nobody wants to see it shrink.
            self.goes_on_with(n, |goes| (goes.done, goes.of) = (goes.done.max(done), goes.of.max(of).max(size)));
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
        let of = found.of.split_once('/').map(|it| it.1.to_owned());
        let (from, made) = match of {
            Some(from) => (from, found.name.clone()),
            // What the person made themselves stays, whatever it is called.
            None => (found.name.clone(), ours(&found.name, &lock(&self.local.seen).names)),
        };
        let source = lock(&self.local.seen).names.get(&from).cloned().unwrap_or_default();
        let is = |digest: &str| Made { from: from.clone(), digest: digest.into(), source: source.clone() };
        // Before it is there: else it would be nobody's when this breaks in the middle.
        self.saves_local(|it| _ = it.made.insert(made.clone(), is("")));
        let ask = json!({"model": made, "from": from, "parameters": {"num_ctx": keeps}, "stream": false});
        if let Err(why) = found.at.asks("POST", "/api/create", Some(ask), LOADS).await {
            self.saves_local(|it| _ = it.made.remove(&made));
            return Err(failed(&why));
        }
        self.looks_local().await;
        let id = format!("{OLLAMA}/{made}");
        let found = lock(&self.local.seen).all.iter().find(|it| it.id == id).cloned();
        let Some(found) = found else { return Err(failed(&"it is not in its list")) };
        self.saves_local(|it| _ = it.made.insert(made, is(&found.digest)));
        // Its answer alone is no proof: a word that it does not know it takes in silence.
        if found.keeps == keeps { Ok(found) } else { Err(failed(&"it took it, and says nothing of it")) }
    }

    /// One at a time. What Nova began before goes by itself, but not under the hands of another session. What the person has
    /// open there is theirs.
    /// `keeps`: so much it is to keep in mind.
    pub(super) async fn frees(self: &Arc<Self>, found: &Found, keeps: u64) -> Result<(), String> {
        let Some(places) = self.limits.local else { return Ok(()) };
        let all = lock(&self.local.seen).all.clone();
        let tried = self.saved_local().tried;
        let busy: Vec<(String, bool)> =
            lock(&self.local.busy).values().map(|it| (it.model.clone(), it.begun)).collect();
        let works = |it: &Found| busy.iter().any(|(id, _)| *id == it.id || *id == it.of);
        // Its program loads it with the first word.
        let comes = |it: &Found| busy.iter().any(|(id, begun)| *begun && *id == it.id);
        let mut theirs: Vec<&Found> = vec![];
        for it in all.iter().filter(|it| it.id != found.id && (it.holds.is_some() || comes(it))) {
            let began = !it.of.is_empty() || it.id.starts_with(STUDIO) && tried.contains_key(&it.id);
            if began && !works(it) {
                self.unloads(it).await;
            } else {
                theirs.push(it);
            }
        }
        let takes = |it: &Found, keeps: u64| match (&it.holds, tried.get(&it.id)) {
            (Some(holds), _) => holds.all,
            (None, Some(tried)) if tried.takes > 0 => tried.takes,
            _ if it.size == 0 => 0,
            (None, tried) => fits::with(it.size, keeps.max(it.keeps).max(tried.map_or(0, |it| it.keeps))),
        };
        let needs = takes(found, keeps);
        if found.holds.is_some() || needs == 0 {
            return Ok(());
        }
        let held: u64 = theirs.iter().map(|it| takes(it, 0)).sum();
        match theirs.first() {
            Some(it) if !(places.room)().takes(found.size, held + needs) => Err(if works(it) {
                format!("{} is at work in another session. Send it again when that is done.", it.label)
            } else {
                format!("{} is still in memory. Let go of it first.", it.label)
            }),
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
        let first = if found.of.is_empty() { found.id.clone() } else { found.of.clone() };
        let made: Vec<Found> = lock(&self.local.seen).all.iter().filter(|it| it.of == first).cloned().collect();
        let name = first.split_once('/').map_or(&*first, |it| it.1);
        for name in made.iter().map(|it| &*it.name).chain([name]) {
            let done = found.at.asks("DELETE", "/api/delete", Some(json!({"model": name})), SILENT).await;
            if let Err(why) = done.as_ref()
                && why.status != Some(404)
            {
                log("deleting a model", why);
                continue;
            }
            self.saves_local(|it| {
                it.made.remove(name);
                it.tried.remove(&format!("{OLLAMA}/{name}"));
            });
        }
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
        // Another one can answer under the same name by now, and that one was not tried.
        let now = now.filter(|it| (&it.at.url, &it.digest) == (&found.at.url, &found.digest));
        let now = now.ok_or_else(|| ANOTHER.to_owned())?;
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
        let says = &it["choices"][0]["message"];
        let calls = says["tool_calls"].as_array().is_some_and(|all| !all.is_empty());
        // An answer without either says nothing of the model.
        if !calls && !says["content"].is_string() {
            return Err(Fault { status: None, words: "an answer without words".into() });
        }
        Ok(says.clone())
    };
    let first = says(&talk).await?;
    let call = first["tool_calls"][0].clone();
    // Most give them as text, and some as they are.
    let given = &call["function"]["arguments"];
    let given = given.as_str().map_or_else(|| Some(given.clone()), |it| serde_json::from_str(it).ok());
    let path = given.as_ref().and_then(|it| it["path"].as_str()).unwrap_or_default();
    if call["function"]["name"] != "read_file" || path.trim_start_matches("./") != FILE {
        return Ok(false);
    }
    talk.push(first);
    talk.push(json!({"role": "tool", "tool_call_id": call["id"], "content": WORD}));
    let last = says(&talk).await?;
    Ok(last["content"].as_str().is_some_and(|it| it.contains(WORD)))
}
