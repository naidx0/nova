//! The memory back ends for the Pilots redesign as JSON commands (102 and 108 "From your brain", 613 Settings >
//! Memory, a Pilot's session search): one name and one argument object in, one JSON value or `{ code, message }`
//! out. `seqd memory` and a shell call [`call`]; the names and shapes are docs/CORE-API.md "Memory back ends for the
//! Pilots redesign", and a test keeps [`COMMANDS`] and that table the same set. After a command [`writes`], a shell
//! emits [`EVENT`].
use crate::memlayers::{Layer, MemOpts, NoteFilter, Origin, Place, Who};
use crate::memreader::Seat;
use crate::store::Store;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApiError {
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

fn invalid(message: impl std::fmt::Display) -> ApiError {
    ApiError {
        code: "invalid",
        message: message.to_string(),
    }
}

/// The event a shell emits after a command that changed the notes.
pub const EVENT: &str = "memory://changed";

pub const COMMANDS: &[&str] = &[
    "memory_brain",
    "memory_cited",
    "memory_remember",
    "memory_edit",
    "memory_forget",
    "memory_restore",
    "memory_move",
    "memory_review",
    "memory_dream",
    "memory_dreams",
    "memory_dream_undo",
    "memory_dream_settings",
    "memory_dream_set",
    "memory_notes",
    "memory_graph",
    "memory_timeline",
    "memory_chain",
    "memory_grants",
    "memory_access",
    "memory_access_set",
    "memory_grant",
    "memory_revoke",
    "memory_export",
    "memory_import",
    "memory_requests",
    "memory_request_notes",
    "memory_opened",
    "memory_status",
    "memory_sources",
    "memory_source_set",
    "memory_temporary",
    "session_search",
    "session_continue",
    "session_sharing",
    "memory_teammate_import",
    "memory_notes_import",
];

/// Whether `cmd` changes the notes (the shell then emits [`EVENT`]).
pub fn writes(cmd: &str) -> bool {
    matches!(
        cmd,
        "memory_remember"
            | "memory_edit"
            | "memory_forget"
            | "memory_grant"
            | "memory_revoke"
            | "memory_import"
            | "memory_restore"
            | "memory_move"
            | "memory_review"
            | "memory_dream"
            | "memory_dream_undo"
            | "memory_dream_set"
            | "memory_teammate_import"
            | "memory_notes_import"
            | "memory_source_set"
    )
}

fn arg<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T, ApiError> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null))
        .map_err(|e| invalid(format!("{key}: {e}")))
}

fn out(v: impl Serialize) -> Result<Value, ApiError> {
    serde_json::to_value(v).map_err(invalid)
}

fn done<T>(r: Result<T, String>) -> Result<T, ApiError> {
    r.map_err(invalid)
}

/// What `memory_remember` takes besides who and where.
#[derive(Debug, Deserialize)]
struct Write {
    text: String,
    layer: Layer,
    #[serde(default)]
    topic: String,
    #[serde(default)]
    aliases: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    origin: Origin,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    local_only: bool,
}

/// Run one command on `store`.
pub fn call(store: &Store, cmd: &str, args: &Value) -> Result<Value, ApiError> {
    let (cmd, args) = (&*crate::legacy::cmd(cmd), &*crate::legacy::args(args));
    let by = || arg::<String>(args, "by");
    let uid = || -> Result<_, ApiError> {
        let uid: String = arg(args, "uid")?;
        let e = store
            .mem_by_uid(&uid)
            .map_err(invalid)?
            .ok_or_else(|| ApiError {
                code: "not_found",
                message: format!("No memory {uid}."),
            })?;
        Ok((e.id, store.mem_place_of(&e)))
    };
    let filter = || -> Result<NoteFilter, ApiError> {
        serde_json::from_value(args.clone()).map_err(invalid)
    };
    match cmd {
        "memory_brain" => {
            let seat = Seat {
                who: arg(args, "who")?,
                place: arg::<Option<Place>>(args, "place")?.unwrap_or_default(),
            };
            let b = done(crate::memreader::brain_for_turn(
                store,
                &seat,
                &arg::<Option<String>>(args, "prompt")?.unwrap_or_default(),
            ))?;
            let turn_at = match arg::<Option<i64>>(args, "thread_id")? {
                Some(t) => Some(done(store.brain_record(t, &b.cards))?),
                None => None,
            };
            out(serde_json::json!({ "block": b.block, "cards": b.cards, "turn_at": turn_at }))
        }
        "memory_cited" => out(done(store.brain_cards(
            arg(args, "thread_id")?,
            arg(args, "turn_at")?,
            &arg::<String>(args, "reply")?,
        ))?),
        "memory_remember" => {
            let w: Write = serde_json::from_value(args.clone()).map_err(invalid)?;
            let opts = MemOpts {
                kind: w.kind,
                source: "manual".into(),
                pinned: w.pinned,
                topic: w.topic,
                aliases: w.aliases,
                origin: w.origin,
                local_only: w.local_only,
                ..MemOpts::default()
            };
            let place = arg::<Option<Place>>(args, "place")?.unwrap_or_default();
            out(store.mem_note(done(store.mem_remember(
                &Who::Person(by()?),
                &place,
                w.layer,
                &w.text,
                &opts,
            ))?))
        }
        "memory_edit" => {
            let (id, place) = uid()?;
            let text: String = arg(args, "text")?;
            out(store.mem_note(done(store.mem_edit(
                &Who::Person(by()?),
                &place,
                id,
                &text,
            ))?))
        }
        "memory_forget" => {
            let (id, place) = uid()?;
            out(store.mem_note(done(store.mem_forget(&Who::Person(by()?), &place, id))?))
        }
        "memory_restore" => {
            let (id, place) = uid()?;
            out(store.mem_note(done(store.mem_restore(&Who::Person(by()?), &place, id))?))
        }
        "memory_move" => {
            let (id, place) = uid()?;
            let to = match arg::<String>(args, "to")?.as_str() {
                "personal" => None,
                "workspace" => Some(arg::<String>(args, "workspace")?),
                t => {
                    return Err(invalid(format!(
                        "to: {t} is neither personal nor workspace"
                    )))
                }
            };
            out(store.mem_note(done(store.mem_move(
                &Who::Person(by()?),
                &place,
                id,
                to.as_deref(),
            ))?))
        }
        "memory_review" => {
            let (id, place) = uid()?;
            let accept: bool = arg(args, "accept")?;
            out(store.mem_note(done(store.mem_review(
                &Who::Person(by()?),
                &place,
                id,
                accept,
            ))?))
        }
        "memory_dream" => out(done(store.mem_dream(
            &by()?,
            crate::store::now(),
            arg::<Option<bool>>(args, "dry_run")?.unwrap_or(false),
        ))?),
        "memory_dreams" => out(done(
            store.mem_dreams(&by()?, arg::<Option<usize>>(args, "limit")?.unwrap_or(20)),
        )?),
        "memory_dream_undo" => out(done(store.mem_dream_undo(&by()?, arg(args, "id")?))?),
        "memory_dream_settings" => {
            by()?;
            out(done(store.mem_dream_settings())?)
        }
        "memory_dream_set" => {
            by()?;
            out(done(store.mem_dream_set(
                arg(args, "enabled")?,
                arg(args, "every_days")?,
            ))?)
        }
        "memory_chain" => {
            let (id, _) = uid()?;
            out(done(store.mem_chain(&by()?, id))?)
        }
        "memory_grants" => out(done(store.mem_grants(&by()?))?),
        "memory_access" => {
            by()?;
            out(done(store.mem_access_all())?)
        }
        "memory_access_set" => {
            by()?;
            let ws = arg::<Option<String>>(args, "workspace")?;
            let a = crate::memlayers::Access {
                read: arg(args, "read")?,
                write: arg(args, "write")?,
            };
            done(store.mem_access_set(ws.as_deref(), &arg::<String>(args, "pilot")?, a))?;
            out(serde_json::json!(a))
        }
        "memory_grant" | "memory_revoke" => {
            let bot: String = arg(args, "bot")?;
            let layer: Layer = arg(args, "layer")?;
            let place = arg::<Option<Place>>(args, "place")?.unwrap_or_default();
            if cmd == "memory_grant" {
                done(store.mem_grant(&by()?, &bot, &place, layer))?;
                out(serde_json::json!({ "granted": true }))
            } else if let Some(key) = arg::<Option<String>>(args, "layer_key")? {
                out(
                    serde_json::json!({ "revoked": done(store.mem_revoke_granted(&by()?, &bot, layer, &key))? }),
                )
            } else {
                out(
                    serde_json::json!({ "revoked": done(store.mem_revoke(&by()?, &bot, &place, layer))? }),
                )
            }
        }
        "memory_export" => {
            by()?;
            out(done(store.mem_export())?)
        }
        "memory_import" => {
            by()?;
            out(done(store.mem_import(&arg(args, "export")?))?)
        }
        "memory_requests" => {
            by()?;
            out(done(store.mem_requests(
                arg::<Option<usize>>(args, "limit")?.unwrap_or(50),
            ))?)
        }
        "memory_request_notes" => out(done(store.mem_request_notes(&by()?, arg(args, "id")?))?),
        "memory_opened" => {
            by()?;
            let (id, _) = uid()?;
            done(store.mem_note_opened(id))?;
            let uses = done(store.mem_entry(id))?.map_or(0, |e| e.uses);
            out(serde_json::json!({ "uses": uses }))
        }
        "memory_status" => {
            by()?;
            out(serde_json::json!({ "vectors": store.mem_vectors_on() }))
        }
        "memory_sources" => {
            by()?;
            let all = done(store.memory_sources())?;
            out(all
                .iter()
                .map(|s| serde_json::json!({ "id": s.id(), "name": s.name(), "save": s.decl.save, "saves": s.decl.save_tool.is_some() }))
                .collect::<Vec<_>>())
        }
        "memory_source_set" => {
            by()?;
            out(done(store.memory_source_save(
                &arg::<String>(args, "id")?,
                arg(args, "save")?,
            ))?)
        }
        "memory_notes" => out(done(store.mem_notes(&by()?, &filter()?))?),
        "memory_graph" => out(done(store.memory_graph(&by()?, &filter()?))?),
        "memory_timeline" => out(done(store.memory_timeline(
            &by()?,
            arg(args, "cursor")?,
            arg::<Option<usize>>(args, "limit")?.unwrap_or(50),
        ))?),
        "memory_temporary" => {
            let chat: i64 = arg(args, "chat")?;
            if let Some(on) = arg::<Option<bool>>(args, "on")? {
                done(store.mem_set_temporary(chat, on))?;
            }
            out(serde_json::json!({ "chat": chat, "on": done(store.mem_is_temporary(chat))? }))
        }
        "session_search" => out(done(store.session_search(
            &arg::<String>(args, "pilot")?,
            &arg::<String>(args, "query")?,
            arg(args, "thread_id")?,
            &arg::<Option<Vec<crate::runlog::Kind>>>(args, "kinds")?.unwrap_or_default(),
            arg::<Option<usize>>(args, "limit")?.unwrap_or(20),
        ))?),
        "session_continue" => out(serde_json::json!({ "header": done(store.session_continue(
            &arg::<String>(args, "pilot")?,
            arg(args, "thread_id")?,
        ))? })),
        "memory_teammate_import" => out(done(
            store.import_teammate_memory(arg::<Option<bool>>(args, "dry_run")?.unwrap_or(false)),
        )?),
        "memory_notes_import" => out(done(
            store.import_memory(arg::<Option<bool>>(args, "dry_run")?.unwrap_or(false)),
        )?),
        "session_sharing" => {
            if let Some(on) = arg::<Option<bool>>(args, "on")? {
                store.set_sessions_shared(on).map_err(invalid)?;
            }
            out(serde_json::json!({ "on": store.sessions_shared().map_err(invalid)? }))
        }
        _ => Err(ApiError {
            code: "unknown_command",
            message: format!("There is no command {cmd}."),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The command names the CORE-API section's table lists, read from the doc itself.
    fn documented() -> Vec<String> {
        let doc = include_str!("../../../docs/CORE-API.md").replace('\r', "");
        let start = doc
            .find("\n## Memory back ends for the Pilots redesign")
            .expect("the section exists");
        let rest = &doc[start + 1..];
        let section = &rest[..rest[3..].find("\n## ").map_or(rest.len(), |i| i + 3)];
        section
            .lines()
            .filter_map(|l| l.strip_prefix("| `"))
            .filter_map(|l| l.split('`').next())
            .map(String::from)
            .collect()
    }

    #[test]
    fn every_command_is_documented_and_every_documented_command_runs() {
        let mut doc = documented();
        doc.sort();
        let mut ours: Vec<String> = COMMANDS.iter().map(|c| c.to_string()).collect();
        ours.sort();
        assert_eq!(doc, ours);
        let s = Store::memory_db().unwrap();
        for c in COMMANDS {
            let r = call(&s, c, &json!({}));
            assert!(
                r.as_ref()
                    .map_or_else(|e| e.code != "unknown_command", |_| true),
                "{c}: {r:?}"
            );
        }
        assert_eq!(
            call(&s, "no_such", &json!({})).unwrap_err().code,
            "unknown_command"
        );
    }

    #[test]
    fn a_note_round_trips_from_remember_to_a_card_and_the_page() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Acme", "ann").unwrap().id;
        let place = json!({ "workspace": ws });
        let n = call(
            &s,
            "memory_remember",
            &json!({ "by": "ann", "place": place, "layer": "workspace",
            "text": "Keep a free tier, cap it at 3 seats", "topic": "Pricing", "kind": "decision",
            "origin": { "kind": "channel", "ref": "m1", "label": "# nova-pricing" } }),
        )
        .unwrap();
        assert_eq!(n["stale"], false);
        let uid = n["uid"].as_str().unwrap().to_string();
        assert_eq!(
            (
                n["source_label"].as_str(),
                n["topic"].as_str(),
                n["pilot"].clone()
            ),
            (Some("# nova-pricing"), Some("Pricing"), json!(null))
        );
        assert!(writes("memory_remember") && !writes("memory_notes"));
        // The turn's block and its cards; a reply draws only what it cites from them.
        let thread = s.create_thread("nova-pricing", "claude", None).unwrap();
        let b = call(
            &s,
            "memory_brain",
            &json!({ "who": { "kind": "person", "id": "ann" }, "place": place,
            "prompt": "what did we decide on pricing", "thread_id": thread }),
        )
        .unwrap();
        assert!(
            b["block"]
                .as_str()
                .unwrap()
                .contains("[1] Keep a free tier"),
            "{b}"
        );
        assert_eq!(b["cards"][0]["uid"], json!(uid));
        let cards = call(
            &s,
            "memory_cited",
            &json!({ "thread_id": thread, "turn_at": b["turn_at"],
            "reply": "We keep a free tier [1], not [4]." }),
        )
        .unwrap();
        assert_eq!(cards.as_array().unwrap().len(), 1);
        assert_eq!(cards[0]["origin"]["ref"], "m1");
        // Edit, forget and restore act on the uid.
        let e = call(
            &s,
            "memory_edit",
            &json!({ "by": "ann", "uid": uid, "text": "Cap the free tier at 5 seats" }),
        )
        .unwrap();
        assert_eq!(e["version"], 2);
        assert!(
            call(&s, "memory_forget", &json!({ "by": "ann", "uid": uid })).unwrap()["deleted_at"]
                .is_i64()
        );
        assert_eq!(
            call(&s, "memory_notes", &json!({ "by": "ann" })).unwrap(),
            json!([])
        );
        call(&s, "memory_restore", &json!({ "by": "ann", "uid": uid })).unwrap();
        let notes = call(
            &s,
            "memory_notes",
            &json!({ "by": "ann", "query": "free tier" }),
        )
        .unwrap();
        assert_eq!(notes[0]["text"], "Cap the free tier at 5 seats");
        // Bob is not in the workspace: he can neither change it nor see it.
        assert_eq!(
            call(&s, "memory_forget", &json!({ "by": "bob", "uid": uid }))
                .unwrap_err()
                .code,
            "invalid"
        );
        assert_eq!(
            call(&s, "memory_notes", &json!({ "by": "bob" })).unwrap(),
            json!([])
        );
        assert_eq!(
            call(
                &s,
                "memory_edit",
                &json!({ "by": "ann", "uid": "nope", "text": "x" })
            )
            .unwrap_err()
            .code,
            "not_found"
        );
        let g = call(&s, "memory_graph", &json!({ "by": "ann" })).unwrap();
        assert_eq!(g["nodes"].as_array().unwrap().len(), 2, "{g}");
        let t = call(&s, "memory_timeline", &json!({ "by": "ann", "limit": 2 })).unwrap();
        assert_eq!(
            t["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m["op"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["restore", "delete"]
        );
        let t2 = call(
            &s,
            "memory_timeline",
            &json!({ "by": "ann", "cursor": t["next"] }),
        )
        .unwrap();
        assert_eq!(t2["items"].as_array().unwrap().len(), 2);
        // A temporary chat: reported, then nothing is kept in it.
        assert_eq!(
            call(&s, "memory_temporary", &json!({ "chat": 9, "on": true })).unwrap(),
            json!({ "chat": 9, "on": true })
        );
        assert_eq!(
            call(
                &s,
                "memory_remember",
                &json!({ "by": "ann", "place": { "workspace": ws, "chat": 9 },
                "layer": "chat", "text": "x" })
            )
            .unwrap_err()
            .code,
            "invalid"
        );
        assert_eq!(
            call(&s, "memory_temporary", &json!({ "chat": 9 })).unwrap()["on"],
            true
        );
    }

    /// The Memory page's Move: a note goes to a team workspace and back to Personal; the result names its scope.
    #[test]
    fn memory_move_takes_a_note_to_a_workspace_and_back() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Acme", "ann").unwrap().id;
        let n = call(
            &s,
            "memory_remember",
            &json!({ "by": "ann", "layer": "person", "text": "Invoices go out on the 1st" }),
        )
        .unwrap();
        let uid = n["uid"].as_str().unwrap();
        assert_eq!(
            (&n["scope"], &n["added_by"]["id"]),
            (&json!("personal"), &json!("ann"))
        );
        let to = |to: &str, w: Option<&str>| {
            call(
                &s,
                "memory_move",
                &json!({ "by": "ann", "uid": uid, "to": to, "workspace": w }),
            )
        };
        let m = to("workspace", Some(&ws)).unwrap();
        assert_eq!(
            (&m["scope"], &m["workspace"], &m["layer"]),
            (&json!("workspace"), &json!(ws), &json!("workspace"))
        );
        let b = to("personal", None).unwrap();
        assert_eq!(
            (&b["scope"], &b["layer"]),
            (&json!("personal"), &json!("person"))
        );
        assert_eq!(to("elsewhere", None).unwrap_err().code, "invalid");
        assert_eq!(to("workspace", None).unwrap_err().code, "invalid");
        assert!(writes("memory_move"));
    }

    #[test]
    fn a_person_accepts_a_note_a_run_wrote_and_it_is_then_given_as_trusted() {
        let s = Store::memory_db().unwrap();
        let bot = Who::Bot("pr-watch".into());
        s.mem_set_home(&bot, None).unwrap();
        let o = MemOpts {
            kind: "note".into(),
            source: "run:r1".into(),
            ..MemOpts::default()
        };
        let n = s
            .mem_remember(
                &bot,
                &Place::default(),
                Layer::Bot,
                "the staging deploy needs the vpn",
                &o,
            )
            .unwrap();
        let brain = || {
            call(
                &s,
                "memory_brain",
                &json!({ "who": { "kind": "bot", "id": "pr-watch" }, "prompt": "staging deploy" }),
            )
            .unwrap()["block"]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert!(
            brain().contains("[unverified] the staging deploy"),
            "{}",
            brain()
        );
        let r = call(
            &s,
            "memory_review",
            &json!({ "by": "ann", "uid": n.uid, "accept": true }),
        )
        .unwrap();
        assert_eq!(r["reviewed"], true);
        assert!(writes("memory_review"));
        let b = brain();
        assert!(
            b.contains("the staging deploy") && !b.contains("[unverified]"),
            "{b}"
        );
        // Declining forgets it.
        let m = s
            .mem_remember(
                &bot,
                &Place::default(),
                Layer::Bot,
                "the canary is flaky",
                &o,
            )
            .unwrap();
        let gone = call(
            &s,
            "memory_review",
            &json!({ "by": "ann", "uid": m.uid, "accept": false }),
        )
        .unwrap();
        assert!(gone["deleted_at"].is_i64());
        // Bob cannot accept Ann's own note; a uid nobody has is not found.
        let own = call(
            &s,
            "memory_remember",
            &json!({ "by": "ann", "layer": "person", "text": "Ann is vegetarian" }),
        )
        .unwrap();
        assert_eq!(
            call(
                &s,
                "memory_review",
                &json!({ "by": "bob", "uid": own["uid"], "accept": true })
            )
            .unwrap_err()
            .code,
            "invalid"
        );
        assert_eq!(
            call(
                &s,
                "memory_review",
                &json!({ "by": "ann", "uid": "nope", "accept": true })
            )
            .unwrap_err()
            .code,
            "not_found"
        );
    }

    #[test]
    fn a_dream_round_trips_as_json() {
        let s = Store::memory_db().unwrap();
        for text in ["Deploys go through staging", "deploys go through staging!"] {
            call(
                &s,
                "memory_remember",
                &json!({ "by": "ann", "layer": "person", "text": text }),
            )
            .unwrap();
        }
        let dry = call(&s, "memory_dream", &json!({ "by": "ann", "dry_run": true })).unwrap();
        assert_eq!(
            (dry["id"].as_i64(), dry["duplicates"].as_i64()),
            (Some(0), Some(1))
        );
        let notes = || call(&s, "memory_notes", &json!({ "by": "ann" })).unwrap();
        assert_eq!(notes().as_array().unwrap().len(), 2);
        let d = call(&s, "memory_dream", &json!({ "by": "ann" })).unwrap();
        assert_eq!(d["items"][0]["why"], "duplicate");
        assert_eq!(notes().as_array().unwrap().len(), 1);
        assert!(writes("memory_dream") && writes("memory_dream_undo") && !writes("memory_dreams"));
        assert_eq!(
            call(&s, "memory_dreams", &json!({ "by": "ann" })).unwrap()[0]["id"],
            d["id"]
        );
        let u = call(
            &s,
            "memory_dream_undo",
            &json!({ "by": "ann", "id": d["id"] }),
        )
        .unwrap();
        assert!(u["undone_at"].is_i64());
        assert_eq!(notes().as_array().unwrap().len(), 2);
        let set = call(&s, "memory_dream_settings", &json!({ "by": "ann" })).unwrap();
        assert_eq!(
            (set["enabled"].as_bool(), set["every_days"].as_i64()),
            (Some(true), Some(1))
        );
        let off = call(
            &s,
            "memory_dream_set",
            &json!({ "by": "ann", "enabled": false }),
        )
        .unwrap();
        assert_eq!(
            (off["enabled"].as_bool(), off["next_at"].is_null()),
            (Some(false), true)
        );
        assert!(writes("memory_dream_set") && !writes("memory_dream_settings"));
    }

    #[test]
    fn a_pilot_s_sessions_round_trip_as_json() {
        let root = std::env::temp_dir().join(format!("seq-memapi-sessions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let s = Store::memory_db().unwrap().with_runlog(&root);
        let t = s.create_thread("pricing", "claude", None).unwrap();
        let marker = json!({ "type": "teammate", "id": "scout" }).to_string();
        s.add_message(t, "agent", "teammate", &marker).unwrap();
        crate::runlog::RunLog::open(&root)
            .unwrap()
            .append(
                t,
                crate::runlog::user_record("claude", "three seats on the free tier"),
            )
            .unwrap();
        let hits = call(
            &s,
            "session_search",
            &json!({ "pilot": "scout", "query": "seats" }),
        )
        .unwrap();
        assert_eq!(hits[0]["thread_id"], t);
        let other = call(
            &s,
            "session_search",
            &json!({ "pilot": "atlas", "query": "seats" }),
        )
        .unwrap();
        assert_eq!(other, json!([]));
        let h = call(
            &s,
            "session_continue",
            &json!({ "pilot": "scout", "thread_id": t }),
        )
        .unwrap();
        assert!(
            h["header"]
                .as_str()
                .unwrap()
                .starts_with("<continue>You are scout"),
            "{h}"
        );
        assert_eq!(
            call(&s, "session_sharing", &json!({})).unwrap(),
            json!({ "on": false })
        );
        let on = call(&s, "session_sharing", &json!({ "on": true })).unwrap();
        assert_eq!(on, json!({ "on": true }));
        let shared = call(
            &s,
            "session_search",
            &json!({ "pilot": "atlas", "query": "seats" }),
        )
        .unwrap();
        assert_eq!(shared[0]["thread_id"], t);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn grants_chains_and_export_round_trip() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Acme", "ann").unwrap().id;
        let place = json!({ "workspace": ws });
        // Ann lets helper read her workspace layer; Bob has no grants of his own.
        assert_eq!(
            call(
                &s,
                "memory_grant",
                &json!({ "by": "ann", "bot": "helper", "layer": "workspace", "place": place }),
            )
            .unwrap(),
            json!({ "granted": true })
        );
        let gs = call(&s, "memory_grants", &json!({ "by": "ann" })).unwrap();
        assert_eq!(gs.as_array().unwrap().len(), 1, "{gs}");
        assert_eq!(gs[0]["bot"], "helper");
        assert_eq!(gs[0]["layer"], "workspace");
        let key = gs[0]["layer_key"].as_str().unwrap().to_string();
        assert_eq!(
            call(&s, "memory_grants", &json!({ "by": "bob" })).unwrap(),
            json!([]),
            "grant lists are scoped to the granting person"
        );
        // The exact row key takes back only that grant, and only if `by` gave it.
        assert_eq!(
            call(
                &s,
                "memory_revoke",
                &json!({ "by": "bob", "bot": "helper", "layer": "workspace", "layer_key": key }),
            )
            .unwrap(),
            json!({ "revoked": false }),
            "Bob cannot revoke Ann's grant"
        );
        assert_eq!(
            call(
                &s,
                "memory_revoke",
                &json!({ "by": "ann", "bot": "helper", "layer": "workspace", "layer_key": key }),
            )
            .unwrap(),
            json!({ "revoked": true })
        );
        assert_eq!(
            call(
                &s,
                "memory_revoke",
                &json!({ "by": "ann", "bot": "helper", "layer": "workspace", "layer_key": key }),
            )
            .unwrap(),
            json!({ "revoked": false })
        );
        // Granting the person's own notes names no place: this is what the page's reader toggle does.
        assert_eq!(
            call(
                &s,
                "memory_grant",
                &json!({ "by": "ann", "bot": "helper", "layer": "person" }),
            )
            .unwrap(),
            json!({ "granted": true })
        );
        let gs = call(&s, "memory_grants", &json!({ "by": "ann" })).unwrap();
        assert_eq!(
            (
                gs[0]["bot"].as_str(),
                gs[0]["layer"].as_str(),
                gs[0]["layer_key"].as_str(),
            ),
            (Some("helper"), Some("person"), Some("ann")),
            "{gs}"
        );
        // Correcting a note keeps every version; the chain lists them oldest first.
        let n = call(
            &s,
            "memory_remember",
            &json!({ "by": "ann", "place": place, "layer": "workspace", "text": "v1" }),
        )
        .unwrap();
        let uid = n["uid"].as_str().unwrap().to_string();
        let id = s.mem_by_uid(&uid).unwrap().unwrap().id;
        s.mem_supersede(
            &Who::Person("ann".into()),
            &serde_json::from_value::<Place>(place.clone()).unwrap(),
            id,
            "v2",
        )
        .unwrap();
        let chain = call(&s, "memory_chain", &json!({ "by": "ann", "uid": uid })).unwrap();
        assert_eq!(
            chain
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["text"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["v1", "v2"]
        );
        // Bob is not in the workspace: the chain refuses him instead of leaking the notes.
        assert_eq!(
            call(&s, "memory_chain", &json!({ "by": "bob", "uid": uid }))
                .unwrap_err()
                .code,
            "invalid"
        );
        // The export carries entries, history and grants; importing into an empty store adds,
        // reimporting skips the same rows (idempotent).
        let x = call(&s, "memory_export", &json!({ "by": "ann" })).unwrap();
        assert!(x["entries"].as_array().unwrap().len() >= 2, "{x}");
        assert!(x["grants"].as_array().unwrap().len() == 1, "{x}");
        let s2 = Store::memory_db().unwrap();
        let r = call(&s2, "memory_import", &json!({ "by": "ann", "export": x })).unwrap();
        assert!(r["added"].as_i64().unwrap() >= 2, "{r}");
        let x2 = call(&s, "memory_export", &json!({ "by": "ann" })).unwrap();
        let r2 = call(&s2, "memory_import", &json!({ "by": "ann", "export": x2 })).unwrap();
        assert_eq!(r2["added"], 0);
    }
}
