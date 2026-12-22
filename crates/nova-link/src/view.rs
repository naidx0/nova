//! The engine's lists as the window's types. Nothing here waits or keeps anything.
use crate::call::{count, title, Call};
use crate::turn::pick;
use nova_model::{
    Ask, AskId, Changes, Computer, Id, Kind as Work, Model, Pick, Project, Reply, Session, Space,
    Status, Want,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

/// The engine names this computer with an empty key.
pub const HERE: &str = "here";

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn filled(value: &Value) -> Option<String> {
    value.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn has(names: &Value, name: &str) -> bool {
    list(names).any(|n| n == name)
}

/// The engine's `home` reply.
#[derive(Default)]
pub struct Home {
    pub spaces: Vec<Space>,
    pub projects: Vec<Project>,
    pub sessions: Vec<Session>,
    pub questions: Vec<Question>,
    /// Where each session works.
    pub folders: HashMap<Id, String>,
}

impl Home {
    pub fn read(home: &Value) -> Home {
        let spaces = &home["spaces"];
        let own = list(spaces)
            .find(|s| s["personal"] == true)
            .or(spaces.get(0))
            .map(|s| text(&s["id"]))
            .unwrap_or_default();
        let space = |list_name: &str, name: &str| {
            list(spaces)
                .find(|s| has(&s[list_name], name))
                .map(|s| text(&s["id"]))
        };
        let mut out = Home {
            spaces: list(spaces)
                .map(|s| Space {
                    id: text(&s["id"]),
                    name: text(&s["name"]),
                })
                .collect(),
            projects: list(&home["projects"])
                .map(|p| Project {
                    id: text(&p["id"]),
                    space: space("projects", &text(&p["id"])).unwrap_or(own.clone()),
                    name: text(&p["name"]),
                    folder: text(&p["path"]),
                    branch: None,
                })
                .collect(),
            questions: (list(&home["pending"]).chain(list(&home["cards"])))
                .map(Question::read)
                .collect(),
            ..Home::default()
        };
        let threads = || list(&home["workbench"]["threads"]);
        // A session in a copy of its repository works in another folder than the project it belongs to.
        let mut projects: HashMap<String, Id> = (out.projects.iter())
            .map(|p| (p.folder.clone(), p.id.clone()))
            .collect();
        for t in threads().filter(|t| t["repo"].is_string()) {
            if let Some(id) = projects.get(&text(&t["folder"])).cloned() {
                projects.entry(text(&t["repo"])).or_insert(id);
            }
        }
        for t in threads() {
            let (folder, repo) = (text(&t["folder"]), text(&t["repo"]));
            let known = projects.get(&folder).or_else(|| projects.get(&repo));
            let project = known.cloned().unwrap_or_else(|| {
                let id = if repo.is_empty() { &folder } else { &repo };
                out.projects.push(Project {
                    id: id.clone(),
                    space: space("repos", &repo).unwrap_or(own.clone()),
                    name: text(&t["workspace"]),
                    folder: folder.clone(),
                    branch: None,
                });
                projects.insert(id.clone(), id.clone());
                id.clone()
            });
            let edits = &t["edits"];
            let id = text(&t["id"]);
            let status = status(t["status"].as_str());
            let mut doing = Doing::default();
            if status == Status::Working {
                doing.read(&t["doing"], &folder);
            }
            out.sessions.push(Session {
                id: id.clone(),
                project,
                title: text(&t["title"]),
                status,
                now: doing.now,
                kind: doing.kind,
                began_ms: t["started_at_ms"].as_i64(),
                settled: t["settled"] == true,
                computer: filled(&t["machine_key"]),
                changes: edits.is_object().then(|| Changes {
                    files: Some(count(&edits["files"])),
                    added: count(&edits["added"]),
                    removed: count(&edits["removed"]),
                }),
                steps: None,
                agents: count(&t["running_subagents"]),
                last_at_ms: t["last_at_ms"].as_i64().unwrap_or(0),
            });
            out.folders.insert(id, folder);
        }
        let listed = |id: &Id| out.sessions.iter().any(|s| s.id == *id);
        for q in &mut out.questions {
            if !listed(&q.session) {
                q.from.clone_from(&q.title);
            }
        }
        out
    }
}

fn status(status: Option<&str>) -> Status {
    match status {
        // Waiting is for its own agents, and it goes on by itself.
        Some("Working" | "Waiting") => Status::Working,
        Some("NeedsYou") => Status::Asks,
        Some("Failed") => Status::Failed,
        Some("Done") => Status::Done,
        Some("Stopped") => Status::Stopped,
        _ => Status::Idle,
    }
}

/// What live events add to a session's row.
#[derive(Default)]
pub struct Doing {
    pub now: String,
    pub kind: Option<Work>,
    pub steps: Option<(u32, u32)>,
    said: String,
}

impl Doing {
    /// The engine's `doing`: an event without the rest of it, or nothing yet.
    fn read(&mut self, doing: &Value, folder: &str) {
        let mut event = doing.clone();
        event["type"] = match doing["kind"].as_str() {
            None => json!("session"),
            Some(said @ ("text" | "thinking")) => json!(said),
            Some(_) => json!("step"),
        };
        self.hear(&event, folder);
    }

    pub fn hear(&mut self, event: &Value, folder: &str) {
        match event["type"].as_str() {
            Some("session") => (self.now, self.kind) = ("Starting".into(), Some(Work::Think)),
            Some("thinking") => (self.now, self.kind) = ("Thinking".into(), Some(Work::Think)),
            Some("step") => {
                let call = Call::read(event, folder, 0);
                (self.now, self.kind) = (call.doing(), Some(call.kind()));
                self.said.clear();
            }
            Some("text") => {
                (self.now, self.kind) = ("Writing".into(), Some(Work::Think));
                // Its first line is all that is shown.
                if self.said.len() < 1000 {
                    self.said += event["delta"].as_str().unwrap_or_default();
                }
            }
            Some("error") => self.now = title(event["message"].as_str().unwrap_or_default()),
            Some("exit") => {
                self.kind = None;
                let said = title(&std::mem::take(&mut self.said));
                if !said.is_empty() {
                    self.now = said;
                } else if ["Starting", "Thinking", "Writing"].contains(&self.now.as_str()) {
                    self.now.clear();
                }
            }
            _ => {}
        }
    }
}

pub const GONE: &str = "That question is no longer waiting.";
const PERMISSION: &str = "This asks for permission. Allow it or refuse it.";
const PICK: &str = "Pick one of its answers.";

/// One waiting question of the engine's. It may have several parts, asked one after another and sent together.
#[derive(Debug, PartialEq)]
pub struct Question {
    /// The engine's own name for it, new for each question of one start of the engine.
    pub id: Id,
    /// The session whose agent asks, and where that is in the list.
    pub asker: Id,
    pub session: Id,
    from: Option<String>,
    /// What the asker is called.
    title: Option<String>,
    kind: Kind,
    /// By part, in order.
    answers: Vec<Value>,
    pub state: State,
}

#[derive(Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Open,
    /// Every part is answered, and the engine has not said so yet.
    Sending,
    /// The engine took the answer. Its next list leaves the question out.
    Taken,
}

#[derive(Debug, PartialEq)]
enum Kind {
    Approval {
        text: String,
        full: String,
        always: bool,
        once: Option<String>,
        /// On another computer, which hears yes or no alone.
        far: bool,
    },
    Form {
        parts: Vec<Part>,
        /// A card in the chat: it has no no of its own.
        card: bool,
        body: String,
    },
    /// The engine could not show this one safely.
    Unreadable,
}

#[derive(Debug, PartialEq)]
struct Part {
    id: String,
    text: String,
    options: Vec<String>,
    many: bool,
    own: bool,
    /// Its answer is true or false.
    toggle: bool,
    card: bool,
}

const YES: &str = "Yes";
const NO: &str = "No";

impl Question {
    fn read(q: &Value) -> Question {
        let item = &q["item"];
        let card = item["tool"] == "card";
        let kind = match q["fields"].as_array().filter(|f| !f.is_empty()) {
            Some(parts) => Kind::Form {
                parts: parts.iter().map(|f| part(f, item, &q["card"])).collect(),
                card,
                body: text(&q["body"]),
            },
            None if q["vendor"] == true || card => Kind::Unreadable,
            None => Kind::Approval {
                text: approval(item, &q["device"]),
                full: whole(&item["input"]),
                always: q["once"].is_null(),
                once: filled(&q["once"]),
                far: item["tool"] == "device",
            },
        };
        let asker: Id = item["thread_id"].to_string().trim_matches('"').into();
        let lead = filled(&q["lead"]);
        Question {
            id: text(&item["id"]),
            from: filled(&q["title"]).filter(|_| lead.is_some()),
            title: filled(&q["title"]),
            session: lead.unwrap_or_else(|| asker.clone()),
            asker,
            kind,
            answers: Vec::new(),
            state: State::Open,
        }
    }

    /// The part to ask now. `engine`: the start of the engine that asks.
    pub fn ask(&self, engine: &str) -> Ask {
        let sending = self.state != State::Open;
        let parts = match &self.kind {
            Kind::Form { parts, .. } => parts.len(),
            _ => 1,
        };
        // While all of it is on its way the last part stays shown.
        let at = self.answers.len().min(parts - 1);
        let ask = Ask {
            id: AskId {
                engine: engine.into(),
                session: self.asker.clone(),
                request: self.id.clone(),
                part: at as u32,
            },
            session: self.session.clone(),
            from: self.from.clone(),
            parts: parts as u32,
            refuse: true,
            reason: true,
            sending,
            ..Ask::default()
        };
        match &self.kind {
            Kind::Approval {
                text,
                full,
                always,
                once,
                far,
            } => Ask {
                text: text.clone(),
                full: full.clone(),
                want: Want::Permission {
                    always: *always,
                    once: once.clone(),
                },
                reason: !far,
                ..ask
            },
            Kind::Unreadable => Ask {
                text: "The agent asked something Nova cannot show. Refuse it, or stop the session."
                    .into(),
                want: Want::Hidden,
                ..ask
            },
            Kind::Form { parts, card, body } => {
                let part = &parts[at];
                Ask {
                    text: part.text.clone(),
                    full: body.clone(),
                    want: Want::Choice {
                        options: part.options.clone(),
                        many: part.many,
                        own: part.own,
                    },
                    refuse: !card,
                    reason: !card,
                    ..ask
                }
            }
        }
    }

    /// The engine's `answer` call, once every part has its answer. An answer that does not fit changes nothing.
    pub fn answer(&mut self, part: u32, reply: &Reply) -> Result<Option<Value>, &'static str> {
        if self.state != State::Open || part as usize != self.answers.len() {
            return Err(GONE);
        }
        let call = |decision: &str| json!({"thread":self.asker,"id":self.id,"decision":decision});
        let refuse = |why: &str| match why.trim() {
            "" => call("deny"),
            why => {
                let mut call = call("decline");
                call["reason"] = json!(why);
                call
            }
        };
        let answer = match (&self.kind, reply) {
            (Kind::Form { card: true, .. }, Reply::Refuse(_)) => return Err(PICK),
            (Kind::Approval { far: true, .. }, Reply::Refuse(why)) if !why.trim().is_empty() => {
                return Err("That computer takes a yes or a no, and no reason with it.")
            }
            (_, Reply::Refuse(why)) => refuse(why),
            (Kind::Approval { .. }, Reply::Allow) => call("allow"),
            (Kind::Approval { always: true, .. }, Reply::AllowAlways) => call("always"),
            (Kind::Approval { .. }, Reply::AllowAlways) => {
                return Err("This can only be allowed one time.")
            }
            (Kind::Approval { .. }, _) => return Err(PERMISSION),
            (Kind::Unreadable, _) => return Err("Nova cannot show this question. Refuse it."),
            (Kind::Form { parts, .. }, reply) => {
                let value = parts[part as usize].value(reply)?;
                self.answers.push(value);
                if self.answers.len() < parts.len() {
                    return Ok(None);
                }
                let ids = parts.iter().map(|p| p.id.clone());
                let answers: serde_json::Map<_, _> = ids.zip(self.answers.clone()).collect();
                let mut call = json!({"thread":self.asker,"id":self.id,"decision":"reply"});
                call["answers"] = Value::Object(answers);
                call
            }
        };
        self.state = State::Sending;
        Ok(Some(answer))
    }

    /// It was not taken: ask it again from the start.
    pub fn again(&mut self) {
        self.state = State::Open;
        self.answers.clear();
    }

    /// Nobody knows whether it was taken: ask its last part again.
    pub fn unsure(&mut self) {
        if std::mem::take(&mut self.state) == State::Sending {
            self.answers.pop();
        }
    }
}

impl Part {
    /// What the engine is told of `reply`, checked against the choices.
    fn value(&self, reply: &Reply) -> Result<Value, &'static str> {
        match reply {
            Reply::Picks(picks) => {
                let known = |p: &String| self.options.contains(p);
                let fits = !picks.is_empty() && picks.iter().all(known);
                if !fits || (picks.len() > 1 && !self.many) {
                    return Err(PICK);
                }
                Ok(match (self.toggle, self.card && !self.many) {
                    (true, _) => json!(picks[0] == YES),
                    (_, true) => json!(picks[0]),
                    // As a list, the engine knows it for a choice and checks it too.
                    _ => json!(picks),
                })
            }
            Reply::Words(words) if self.own => match words.trim() {
                "" => Err("Say something first."),
                words => Ok(json!(words)),
            },
            Reply::Words(_) => Err(PICK),
            _ => Err("This is a question, not a request for permission. Answer it."),
        }
    }
}

/// `card`: what kind of card it is on, when it is on one.
fn part(field: &Value, item: &Value, card: &Value) -> Part {
    let toggle = field["type"] == "toggle";
    let many = field["type"] == "picks";
    let mut options: Vec<String> = list(&field["options"]).map(text).collect();
    if toggle {
        options = vec![YES.into(), NO.into()];
    }
    // A form an agent's tool sent takes only its own choices, and so does a card with one question.
    let own = match (card.as_str(), item["tool"].as_str()) {
        (Some("form"), _) => !many && !toggle,
        (Some(_), _) | (_, Some("elicitation")) => options.is_empty(),
        _ => true,
    };
    Part {
        id: text(&field["id"]),
        text: text(&field["label"]),
        options,
        many,
        own,
        toggle,
        card: card.is_string(),
    }
}

/// All a permission is about, past what its line shows.
fn whole(input: &Value) -> String {
    match filled(&input["command"]) {
        Some(command) => command,
        None if input.as_object().is_some_and(|o| !o.is_empty()) => {
            serde_json::to_string_pretty(input).unwrap_or_default()
        }
        None => String::new(),
    }
}

/// "Run git push?", from the tool and what it was given.
fn approval(item: &Value, device: &Value) -> String {
    let label = text(&item["label"]);
    let input = &item["input"];
    let target = ["command", "file_path", "path", "url", "query"]
        .iter()
        .find_map(|k| filled(&input[*k]))
        .filter(|t| !label.contains(t.as_str()));
    let what = match target {
        Some(target) => format!("{label}: {target}"),
        None => label,
    };
    match filled(&device["name"]) {
        Some(name) => format!("{name} asks: {what}"),
        None => what,
    }
}

pub fn computers(devices: &Value) -> Vec<Computer> {
    list(&devices["devices"])
        .map(|d| {
            let here = d["this"] == true;
            let online = here || d["online"] == true;
            Computer {
                id: if here { HERE.into() } else { text(&d["key"]) },
                name: text(&d["name"]),
                here,
                online,
                why: (!online).then(|| "It is off or not connected.".into()),
            }
        })
        .collect()
}

/// Every model of the agents the person added, and the one new work starts on.
pub fn models(models: &Value, settings: &Value) -> (Vec<Model>, Option<Pick>) {
    let hidden = |id: String| has(&settings["hidden"], &id);
    let mut first = None;
    let mut out = Vec::new();
    for p in list(&models["providers"]) {
        let provider = text(&p["id"]);
        let added = has(&models["configured"], &provider) || has(&settings["added"], &provider);
        if !added || hidden(format!("removed:{provider}")) {
            continue;
        }
        for m in list(&p["models"]) {
            let id = text(&m["id"]);
            if hidden(format!("{provider}/{id}")) {
                continue;
            }
            let name = filled(&m["label"]).unwrap_or_else(|| text(&m["name"]));
            first.get_or_insert_with(|| Pick {
                provider: provider.clone(),
                model: id.clone(),
                effort: filled(&m["recommended"]),
            });
            let (smart, cost) = gauge(&id, &name);
            out.push(Model {
                provider: provider.clone(),
                id,
                name,
                efforts: list(&m["efforts"]).map(text).collect(),
                smart,
                cost,
            });
        }
    }
    (
        out,
        pick(&models["defaults"]["default"], "provider").or(first),
    )
}

/// Whether an agent runs on the person's own sign-in alone. The engine lists the accounts billed by the token, but not
/// which one a session uses, so one of those among them means no.
pub fn on_plan(models: &Value, provider: &str) -> bool {
    let mut accounts = list(&models["accounts"]).filter(|a| a["provider"] == provider);
    accounts.all(|a| a["kind"] == "cli")
}

/// What the published score and list price say of each model, both from 0 to 1.
struct Chart {
    /// By price id.
    places: HashMap<String, (Option<f32>, Option<f32>)>,
    /// The score sheet's own names, "Claude Opus 5.5", to price ids.
    names: HashMap<String, String>,
}

fn chart() -> &'static Chart {
    static CHART: OnceLock<Chart> = OnceLock::new();
    CHART.get_or_init(|| {
        let read = |text: &str| serde_json::from_str::<Value>(text).unwrap_or_default();
        let scores = read(include_str!("../../../desktop/src/model_scores.json"));
        let prices = read(include_str!("../../seq-usage/src/pricing.json"));
        let (scores, prices) = (&scores["datasets"][0]["scores"], &prices["models"]);
        let score = |id: &str| scores[id]["score"].as_f64();
        // A session reads about three times what it writes. Prices span a hundredfold, so they are placed by ratio.
        let price = |id: &str| {
            let price = &prices[id];
            let mean = (3.0 * price["input"].as_f64()? + price["output"].as_f64()?) / 4.0;
            (mean > 0.0).then(|| mean.ln())
        };
        let ids = || scores.as_object().into_iter().flatten().map(|(id, _)| id);
        let range = |values: Vec<f64>| {
            let least = values.iter().copied().fold(f64::INFINITY, f64::min);
            let most = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            move |v: f64| (((v - least) / (most - least)) as f32).clamp(0.0, 1.0)
        };
        let smart = range(ids().filter_map(|id| score(id)).collect());
        let cost = range(ids().filter_map(|id| price(id)).collect());
        let priced = prices.as_object().into_iter().flatten().map(|(id, _)| id);
        Chart {
            places: ids()
                .chain(priced)
                .map(|id| (id.clone(), (score(id).map(&smart), price(id).map(&cost))))
                .collect(),
            names: ids()
                .map(|id| (text(&scores[id]["name"]).to_lowercase(), id.clone()))
                .collect(),
        }
    })
}

/// By the rule the engine prices with, never a guess: an unknown model has no place.
fn gauge(id: &str, name: &str) -> (Option<f32>, Option<f32>) {
    let chart = chart();
    let mut key = id.rsplit('/').next().unwrap_or(id);
    key = key.strip_suffix("[1m]").unwrap_or(key);
    if let Some((rest, date)) = key.rsplit_once('-') {
        if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) {
            key = rest;
        }
    }
    key = key.strip_suffix("-latest").unwrap_or(key);
    let name = name.split(" (").next().unwrap_or(name).to_lowercase();
    let named = || (chart.names.get(&name)).or_else(|| chart.names.get(&format!("claude {name}")));
    (chart.places.get(key))
        .or_else(|| chart.places.get(named()?))
        .copied()
        .unwrap_or_default()
}

/// What is in `folder`, folders first, from every path the session's own has.
pub fn folder(files: &Value, folder: &str) -> Vec<(String, bool)> {
    let under = match folder.trim_matches('/') {
        "" => String::new(),
        folder => format!("{folder}/"),
    };
    let mut out: Vec<(String, bool)> = list(files)
        .filter_map(|path| {
            let rest = path.as_str()?.strip_prefix(&under)?;
            Some(match rest.split_once('/') {
                Some((name, _)) => (name.to_owned(), true),
                None => (rest.to_owned(), false),
            })
        })
        .collect();
    out.sort_by_cached_key(|(name, is_folder)| (!is_folder, name.to_lowercase(), name.clone()));
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> Value {
        let thread = |id: &str, folder: &str, repo: &str| json!({"id":id,"folder":folder,"repo":repo,"workspace":"Work","title":"T","status":"Done"});
        json!({
            "spaces":[
                {"id":"team","name":"Team","projects":["/a"],"repos":["git:c"],"personal":false},
                {"id":"me","name":"Personal","projects":[],"repos":[],"personal":true}],
            "projects":[{"id":"/a","name":"A","path":"/a"},{"id":"/b","name":"B","path":"/b"}],
            "workbench":{"threads":[
                thread("1", "/a", "git:a"), thread("2", "/copies/a1", "git:a"),
                thread("3", "/far/c", "git:c"), thread("4", "/other/c", "git:c"), thread("5", "", "")]},
            "pending":[]
        })
    }

    #[test]
    fn every_session_has_a_project_and_every_project_a_space() {
        let home = Home::read(&home());
        let of: Vec<_> = home.sessions.iter().map(|s| s.project.as_str()).collect();
        assert_eq!(of, ["/a", "/a", "git:c", "git:c", ""]);
        let spaces: Vec<_> = (home.projects.iter())
            .map(|p| (p.id.as_str(), p.space.as_str()))
            .collect();
        assert_eq!(
            spaces,
            [("/a", "team"), ("/b", "me"), ("git:c", "team"), ("", "me")]
        );
    }

    fn question(fields: Value, vendor: bool, once: Value) -> Question {
        Question::read(&json!({
            "item":{"id":"ap1","thread_id":4,"label":"Bash","tool":"Bash","input":{"command":"git push"}},
            "fields":fields,"vendor":vendor,"once":once}))
    }

    fn picks(list: &[&str]) -> Reply {
        Reply::Picks(list.iter().map(|p| p.to_string()).collect())
    }

    #[test]
    fn only_a_yes_is_permission() {
        let ask = |once| question(Value::Null, false, once);
        let once = || ask(json!("This call only."));
        let any = || ask(Value::Null);
        let shown = once().ask("e1");
        assert_eq!(
            (shown.text.as_str(), shown.full.as_str()),
            ("Bash: git push", "git push")
        );
        assert_eq!(
            (shown.id.engine.as_str(), shown.id.request.as_str()),
            ("e1", "ap1")
        );
        let want = Want::Permission {
            always: false,
            once: Some("This call only.".into()),
        };
        assert_eq!((shown.session.as_str(), shown.want), ("4", want));
        let says = |mut q: Question, reply: Reply| {
            let call = q.answer(0, &reply);
            call.map(|c| c.unwrap()["decision"].as_str().unwrap().to_owned())
        };
        let ok = |s: &str| Ok(s.to_owned());
        assert_eq!(says(once(), Reply::Allow), ok("allow"));
        assert_eq!(says(any(), Reply::AllowAlways), ok("always"));
        assert!(says(once(), Reply::AllowAlways).is_err());
        assert_eq!(says(any(), Reply::Refuse(" ".into())), ok("deny"));
        assert_eq!(
            says(any(), Reply::Refuse("Use a branch".into())),
            ok("decline")
        );
        // Words are never permission, whatever they say.
        for reply in [Reply::Words("Allow".into()), picks(&["Always allow"])] {
            let mut q = any();
            assert_eq!(q.answer(0, &reply), Err(PERMISSION));
            assert_eq!(q.state, State::Open, "it still waits");
        }
        let hidden = || question(Value::Null, true, Value::Null);
        assert_eq!(hidden().ask("e1").want, Want::Hidden);
        assert!(says(hidden(), Reply::Allow).is_err());
        assert_eq!(says(hidden(), Reply::Refuse(String::new())), ok("deny"));
    }

    #[test]
    fn a_question_in_parts_takes_an_answer_to_the_part_it_shows() {
        let fields = json!([
            {"id":"q0","label":"Which?","type":"pick","options":["A","B"]},
            {"id":"q1","label":"What else?","type":"picks","options":["X","Y"]}]);
        let mut q = question(fields, true, Value::Null);
        let first = q.ask("e1");
        assert_eq!(
            (first.text.as_str(), first.parts, first.id.part),
            ("Which?", 2, 0)
        );
        for wrong in [picks(&["X"]), picks(&["A", "B"]), picks(&[]), Reply::Allow] {
            assert!(q.answer(0, &wrong).is_err(), "{wrong:?}");
        }
        assert_eq!(q.answer(0, &picks(&["B"])), Ok(None));
        assert_eq!(q.answer(0, &picks(&["A"])), Err(GONE), "answered already");
        let second = q.ask("e1");
        assert_eq!((second.text.as_str(), second.id.part), ("What else?", 1));
        let answers = json!({"q0":["B"],"q1":["X","Y"]});
        let call = json!({"thread":"4","id":"ap1","decision":"reply","answers":answers});
        assert_eq!(q.answer(1, &picks(&["X", "Y"])), Ok(Some(call)));
        assert!(q.ask("e1").sending);
        assert_eq!(q.answer(1, &picks(&["X"])), Err(GONE), "it is on its way");
        // The connection dropped: what was said before the last part is kept.
        q.unsure();
        assert_eq!((q.ask("e1").id.part, q.ask("e1").sending), (1, false));
        let own = q.answer(1, &Reply::Words("Neither".into())).unwrap();
        assert_eq!(own.unwrap()["answers"]["q1"], "Neither");
    }

    #[test]
    fn a_card_takes_its_own_choices_and_a_side_agents_question_names_it() {
        let card = |kind: &str, fields: Value| {
            Question::read(&json!({
                "item":{"id":"card:9:7","thread_id":9,"label":"Ship?","tool":"card","input":null},
                "fields":fields,"vendor":false,"once":null,"card":kind,"body":"All green.",
                "title":"Release notes","lead":"4"}))
        };
        let pick = json!([{"id":"pick","label":"Ship?","type":"pick","options":["Ship","Hold"]}]);
        let mut q = card("question", pick);
        let ask = q.ask("e1");
        assert_eq!((ask.session.as_str(), ask.id.session.as_str()), ("4", "9"));
        assert_eq!(ask.from.as_deref(), Some("Release notes"));
        assert_eq!((ask.full.as_str(), ask.refuse), ("All green.", false));
        for wrong in [Reply::Words("Ship".into()), Reply::Refuse(String::new())] {
            assert_eq!(q.answer(0, &wrong), Err(PICK));
        }
        let call = q.answer(0, &picks(&["Ship"])).unwrap().unwrap();
        assert_eq!(
            (&call["thread"], &call["answers"]),
            (&json!("9"), &json!({"pick":"Ship"}))
        );
        let toggle = json!([{"id":"now","label":"Today?","type":"toggle"}]);
        let call = card("form", toggle).answer(0, &picks(&["No"])).unwrap();
        assert_eq!(call.unwrap()["answers"], json!({"now":false}));
    }

    #[test]
    fn only_added_agents_offer_models_and_known_ones_have_a_place() {
        let list = json!({
            "providers":[
                {"id":"claude","models":[
                    {"id":"opus","label":"Opus 5.5","efforts":["low"],"recommended":"low"},
                    {"id":"claude-haiku-5-5","name":"Haiku 5.5"},
                    {"id":"mystery","name":"Mystery"},
                    {"id":"old","name":"Old"}]},
                {"id":"codex","models":[{"id":"x"}]},
                {"id":"kimi","models":[{"id":"k"}]}],
            "configured":["claude","kimi"],"defaults":{"default":null}});
        let settings = json!({"added":[],"hidden":["removed:kimi","claude/old"]});
        let (found, pick) = models(&list, &settings);
        let ids: Vec<_> = found.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["opus", "claude-haiku-5-5", "mystery"]);
        assert_eq!(pick.unwrap().model, "opus");
        let place = |i: usize| (found[i].smart, found[i].cost);
        let ((Some(big), Some(dear)), (Some(small), Some(cheap))) = (place(0), place(1)) else {
            panic!("no place for a scored model");
        };
        assert!(big > small && dear > cheap);
        assert_eq!(place(2), (None, None));
    }

    #[test]
    fn a_plan_is_any_sign_in_that_is_not_billed_by_the_token() {
        let models = |kinds: &[&str]| {
            let row = |kind: &&str| json!({"provider":"claude","kind":kind});
            let other = json!({"provider":"codex","kind":"key"});
            let rows: Vec<_> = kinds.iter().map(row).chain([other]).collect();
            json!({"accounts":rows})
        };
        for (kinds, want) in [
            (&[][..], true),
            (&["cli"], true),
            (&["key"], false),
            (&["cli", "endpoint"], false),
        ] {
            assert_eq!(on_plan(&models(kinds), "claude"), want, "{kinds:?}");
        }
    }

    #[test]
    fn a_folder_lists_what_is_in_it_folders_first() {
        let files = json!([
            "b.txt",
            "src/lib.rs",
            "src/ui/a.rs",
            "src/ui/b.rs",
            "A.md",
            "srcs/x"
        ]);
        let names = |under: &str| -> Vec<String> {
            let found = folder(&files, under).into_iter();
            found
                .map(|(n, dir)| if dir { n + "/" } else { n })
                .collect()
        };
        assert_eq!(names(""), ["src/", "srcs/", "A.md", "b.txt"]);
        assert_eq!(names("src"), ["ui/", "lib.rs"]);
        assert_eq!(names("src/ui"), ["a.rs", "b.rs"]);
        assert!(names("none").is_empty());
    }
}
