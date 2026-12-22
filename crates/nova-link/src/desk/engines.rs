//! A person's first minutes: the engines on this computer, signing in to one, and a first folder.
use super::{Desk, Read, Then, NOW};
use nova_model::SignInWay;
use nova_model::{Act, Engine, EngineState, Event, Id, Install, Installing, Opened, SignIn};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

/// Folders worth offering to choose from.
const BEFORE: usize = 12;

#[derive(Default)]
pub struct Engines {
    rows: Vec<Row>,
    /// Which look for engines the checks that are out belong to.
    look: u64,
    /// The sign-ins that run, each with the name this window gave it.
    signing: HashMap<Id, String>,
}

struct Row {
    engine: Engine,
    /// Its sign-in is the engine's other kind, which ends on a pasted code and makes no account of its own.
    code: bool,
}

/// What a call was for.
pub enum For {
    Look(u64),
    /// One engine's check, and the ones to check after it.
    Check(u64, Vec<Id>),
    On(Vec<Id>),
    SignIn(Id),
    /// The sign-in worked, and its account is to be kept.
    Keep(Id, Option<String>),
    Code,
    Install(Id),
    Before,
    /// A clone or a new folder, to be made a project.
    Made(Id),
    Project {
        id: Id,
        folder: String,
        note: Option<String>,
    },
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

/// An engine's own check, as a state.
fn state(check: &Value) -> EngineState {
    let auth = &check["auth"];
    match auth["status"].as_str() {
        _ if check["installed"] == false => EngineState::Missing,
        Some("authenticated") => EngineState::SignedIn {
            how: text(&auth["label"]),
        },
        Some("unauthenticated") => EngineState::SignedOut,
        _ => EngineState::Unsure(
            text(&check["message"]).unwrap_or_else(|| "Its sign-in could not be checked.".into()),
        ),
    }
}

fn step(progress: &Value) -> Option<SignIn> {
    let url = || text(&progress["url"]).unwrap_or_default();
    Some(match progress["step"].as_str()? {
        "starting" => SignIn::Starting,
        "browser" => SignIn::Browser { url: url() },
        "code" => SignIn::Code {
            url: url(),
            code: text(&progress["code"])?,
        },
        "awaiting_code" => SignIn::Paste { url: url() },
        "code_sent" => SignIn::Checking,
        "already" => SignIn::Already {
            name: text(&progress["name"])?,
        },
        "connected" => SignIn::Done {
            plan: text(&progress["plan"]),
        },
        "failed" => SignIn::Failed(text(&progress["reason"]).unwrap_or_default()),
        _ => return None,
    })
}

fn installing(state: &Value) -> Option<Installing> {
    Some(match state["phase"].as_str()? {
        "downloading" => Installing::Loading {
            bytes: state["downloadedBytes"].as_u64().unwrap_or(0),
            total: state["totalBytes"].as_u64(),
        },
        "extracting" | "verifying" => Installing::Unpacking,
        "succeeded" => Installing::Done,
        "failed" | "cancelled" => Installing::Failed(text(&state["message"]).unwrap_or_default()),
        _ => return None,
    })
}

/// The folders of old work, the newest first and each once. `known`: the ones that are projects already.
fn before(history: &Value, known: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in history["items"].as_array().into_iter().flatten() {
        let Some(folder) = item["path"].as_str().filter(|_| item["sensitive"] != true) else {
            continue;
        };
        if out.len() < BEFORE && !known.contains(&folder) && !out.iter().any(|f| f == folder) {
            out.push(folder.into());
        }
    }
    out
}

impl Desk {
    pub(super) fn first(&mut self, act: Act) {
        match act {
            Act::Engines { again } => self.look(again),
            Act::EnginesOn(ids) => {
                let params = json!({"providers":ids});
                self.call("engines_add", params, Then::For(For::On(ids)));
            }
            Act::SignIn { engine, other } => {
                let request = format!("{}-{}", self.prefix, self.last_call);
                let params = json!({"provider":engine,"request":request});
                self.engines.signing.insert(engine.clone(), request);
                let method = match (self.takes_code(&engine), other) {
                    (true, _) => "provider_code_login",
                    (_, true) => "accounts_connect_own",
                    _ => "accounts_connect",
                };
                self.call(method, params, Then::For(For::SignIn(engine)));
            }
            Act::SignInCode { engine, code } => {
                let method = match self.takes_code(&engine) {
                    true => "provider_code_submit",
                    false => "accounts_submit_code",
                };
                let params = json!({"provider":engine,"code":code});
                self.call(method, params, Then::For(For::Code));
            }
            Act::SignInStop { engine } => {
                if self.engines.signing.remove(&engine).is_some() {
                    let method = match self.takes_code(&engine) {
                        true => "provider_code_cancel",
                        false => "accounts_connect_cancel",
                    };
                    self.call(method, json!({"provider":engine}), Then::Nothing);
                }
            }
            Act::Install { engine } => {
                let params = json!({"provider":engine});
                self.call(
                    "provider_install_start",
                    params,
                    Then::For(For::Install(engine)),
                );
            }
            Act::FoldersBefore => self.call("history.list", json!({}), Then::For(For::Before)),
            Act::Open { id, folder } => self.project(id, folder, None),
            Act::Clone { id, from, into } => {
                let params = json!({"source":from,"parent":into});
                self.call("clone_repo", params, Then::For(For::Made(id)));
            }
            Act::NewProject { id, name, into } => {
                let params = json!({"name":name,"parent":into});
                self.call("new_local_project", params, Then::For(For::Made(id)));
            }
            _ => {}
        }
    }

    fn takes_code(&self, engine: &Id) -> bool {
        let mut rows = self.engines.rows.iter();
        rows.any(|r| r.engine.id == *engine && r.code)
    }

    fn look(&mut self, again: bool) {
        self.engines.look += 1;
        let look = Then::For(For::Look(self.engines.look));
        self.call("engines", json!({"again":again}), look);
    }

    fn project(&mut self, id: Id, folder: String, note: Option<String>) {
        let name = Path::new(&folder).file_name();
        let name = name.map_or(folder.as_str().into(), |n| n.to_string_lossy());
        let params = json!({"path":folder,"name":name});
        self.call(
            "project",
            params,
            Then::For(For::Project { id, folder, note }),
        );
    }

    /// The next check of those left. One at a time: each starts the engine's own program.
    fn check(&mut self, look: u64, left: Vec<Id>) {
        if let Some(next) = left.first() {
            let params = json!({"kind":next});
            self.call(
                "provider_status_check_one",
                params,
                Then::For(For::Check(look, left)),
            );
        }
    }

    /// The window hears of engines once it has asked for them.
    fn say_engines(&self) {
        if self.engines.look == 0 {
            return;
        }
        let rows = self.engines.rows.iter();
        self.say(Event::Engines(rows.map(|r| r.engine.clone()).collect()));
    }

    fn checked(&mut self, look: u64, mut left: Vec<Id>, state: EngineState, version: &Value) {
        if look != self.engines.look || left.is_empty() {
            return;
        }
        let id = left.remove(0);
        if let Some(row) = self.engines.rows.iter_mut().find(|r| r.engine.id == id) {
            row.engine.state = state;
            row.engine.version = text(version).or(row.engine.version.take());
        }
        self.say_engines();
        self.check(look, left);
    }

    pub(super) fn first_answered(&mut self, what: For, value: Value) {
        match what {
            For::Look(look) if look == self.engines.look => {
                let list = value.as_array().into_iter().flatten();
                let rows = list.filter_map(|v| {
                    let missing = v["installed"] == false;
                    let engine = Engine {
                        id: text(&v["provider"])?,
                        name: text(&v["name"])?,
                        version: None,
                        state: match missing {
                            true => EngineState::Missing,
                            false => EngineState::Checking,
                        },
                        on: v["added"] == true,
                        sign_in: match v["sign_in"].as_str() {
                            Some("here" | "code") => SignInWay::Here,
                            _ => SignInWay::Terminal,
                        },
                        install: match (v["managed"] == true, text(&v["command"])) {
                            (true, _) => Install::Here,
                            (_, Some(command)) => Install::Command(command),
                            _ => Install::Own,
                        },
                    };
                    let code = v["sign_in"] == "code";
                    Some(Row { engine, code })
                });
                self.engines.rows = rows.collect();
                self.say_engines();
                let here = self.engines.rows.iter().map(|r| &r.engine);
                let here = here.filter(|e| e.state == EngineState::Checking);
                let here = here.map(|e| e.id.clone()).collect();
                self.check(look, here);
            }
            For::Look(_) | For::Code => {}
            For::Check(look, left) => self.checked(look, left, state(&value), &value["version"]),
            For::On(ids) => {
                for row in &mut self.engines.rows {
                    row.engine.on |= ids.contains(&row.engine.id);
                }
                self.say_engines();
                self.want(Read::Models, NOW);
                self.want(Read::Settings, NOW);
            }
            For::SignIn(_) | For::Install(_) => {}
            For::Keep(engine, plan) => self.signed_in(engine, plan),
            For::Before => {
                let known = self.home.projects.iter().map(|p| p.folder.as_str());
                let folders = before(&value, &known.collect::<Vec<_>>());
                self.say(Event::FoldersBefore(folders));
            }
            For::Made(id) => match text(&value["path"]) {
                Some(folder) => self.project(id, folder, text(&value["note"])),
                None => self.unopened(id, "Nova's engine did not say where the folder is."),
            },
            For::Project { id, folder, note } => {
                self.want(Read::Home, NOW);
                let what = Opened::Ready {
                    project: folder,
                    note,
                };
                self.say(Event::Opened { id, what });
            }
        }
    }

    pub(super) fn first_refused(&mut self, what: For, why: &str) {
        match what {
            For::Check(look, left) => {
                self.checked(look, left, EngineState::Unsure(why.into()), &Value::Null);
            }
            For::Look(_) | For::On(_) | For::Code | For::Before => self.failed(None, why, None),
            For::SignIn(engine) | For::Keep(engine, _) => self.unsigned(engine, why),
            For::Install(engine) => {
                let step = Installing::Failed(why.into());
                self.say(Event::Install { engine, step });
            }
            For::Made(id) | For::Project { id, .. } => self.unopened(id, why),
        }
    }

    /// An act with no engine to do it.
    pub(super) fn first_away(&mut self, act: Act, why: &str) {
        match act {
            Act::SignIn { engine, .. } => self.unsigned(engine, why),
            Act::SignInStop { .. } => {}
            Act::Install { engine } => self.first_refused(For::Install(engine), why),
            Act::Open { id, .. } | Act::Clone { id, .. } | Act::NewProject { id, .. } => {
                self.unopened(id, why)
            }
            _ => self.failed(None, why, None),
        }
    }

    /// What a sign-in says from here on is not heard, so it is over for this window.
    pub(super) fn first_lost(&mut self) {
        let signing: Vec<Id> = self.engines.signing.keys().cloned().collect();
        for engine in signing {
            self.unsigned(engine, "The connection to Nova's engine dropped.");
        }
    }

    pub(super) fn sign_in_event(&mut self, payload: &Value) {
        let Some(engine) = text(&payload["id"]) else {
            return;
        };
        let request = &payload["request"];
        let ours = self.engines.signing.get(&engine).is_some_and(|own| {
            request == own.as_str() || request.is_null() && self.takes_code(&engine)
        });
        let Some(step) = step(&payload["progress"]).filter(|_| ours) else {
            return;
        };
        match step {
            SignIn::Done { plan } => {
                let Some(account) = text(&payload["progress"]["account_id"]) else {
                    return self.signed_in(engine, plan);
                };
                let params = json!({"account_id":account,"request":request});
                let keep = Then::For(For::Keep(engine, plan));
                self.call("accounts_confirm_login", params, keep);
            }
            SignIn::Failed(why) => self.unsigned(engine, &why),
            step => {
                if matches!(step, SignIn::Already { .. }) {
                    self.engines.signing.remove(&engine);
                }
                self.say(Event::SignIn { engine, step });
            }
        }
    }

    fn signed_in(&mut self, engine: Id, plan: Option<String>) {
        if self.engines.signing.remove(&engine).is_none() {
            return;
        }
        let step = SignIn::Done { plan };
        self.say(Event::SignIn {
            engine: engine.clone(),
            step,
        });
        // Signing in to it here is the person's yes to using it.
        self.check(self.engines.look, vec![engine.clone()]);
        self.first(Act::EnginesOn(vec![engine]));
    }

    fn unsigned(&mut self, engine: Id, why: &str) {
        self.engines.signing.remove(&engine);
        let step = SignIn::Failed(why.into());
        self.say(Event::SignIn { engine, step });
    }

    pub(super) fn install_event(&mut self, payload: &Value) {
        let (Some(engine), Some(step)) = (text(&payload["provider"]), installing(payload)) else {
            return;
        };
        let done = step == Installing::Done;
        self.say(Event::Install { engine, step });
        if done {
            self.look(true);
        }
    }

    fn unopened(&self, id: Id, why: &str) {
        let what = Opened::Failed(why.into());
        self.say(Event::Opened { id, what });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_that_cannot_tell_is_not_a_yes_or_a_no() {
        let check = |auth: Value, message: Value| {
            state(&json!({"installed":true,"status":"warning","auth":auth,"message":message}))
        };
        let max = json!({"status":"authenticated","label":"Max plan"});
        let how = Some("Max plan".to_owned());
        assert_eq!(check(max, Value::Null), EngineState::SignedIn { how });
        let out = json!({"status":"unauthenticated"});
        assert_eq!(check(out, json!("Run x")), EngineState::SignedOut);
        let slow = check(
            json!({"status":"unknown"}),
            json!("It did not answer in 4 s"),
        );
        assert_eq!(slow, EngineState::Unsure("It did not answer in 4 s".into()));
        let gone = json!({"installed":false,"auth":{"status":"unknown"}});
        assert_eq!(state(&gone), EngineState::Missing);
    }

    #[test]
    fn folders_of_old_work_are_offered_once_and_never_a_sensitive_or_known_one() {
        let item = |path: &str, sensitive: bool| json!({"path":path,"sensitive":sensitive});
        let items = [
            item("/w/new", false),
            item("/w/old", false),
            item("/home", true),
            item("/w/new", false),
            item("/w/here", false),
        ];
        let folders = before(&json!({"items":items}), &["/w/here"]);
        assert_eq!(folders, ["/w/new", "/w/old"]);
    }
}
