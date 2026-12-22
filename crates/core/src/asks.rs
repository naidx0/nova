//! A form: several questions asked one at a time on one card (docs/genui-plan.md, slice 4). A field is one pick, several
//! picks, a short text or a toggle. There is no secret field: a token never passes through a card.

use serde::Serialize;
use serde_json::{json, Map, Number, Value};

pub const FIELD_TYPES: [&str; 4] = ["pick", "picks", "text", "toggle"];
pub const MAX_FIELDS: usize = 8;
pub const MAX_OPTIONS: usize = 8;
pub const MAX_TEXT: usize = 500;
pub const SHAPE: &str =
    "fields: [{id, label, type: pick|picks|text|toggle, options?: string[] (pick and picks, 2 to 8)}], 1 to 8";

fn words(v: &Value, max: usize) -> Option<&str> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= max)
}

fn options(f: &Value) -> Vec<&str> {
    f["options"]
        .as_array()
        .map(|o| o.iter().filter_map(|x| words(x, 80)).collect())
        .unwrap_or_default()
}

/// The tools a vendor CLI asks the person with: Claude's `AskUserQuestion`, Codex's `request_user_input`, an ACP
/// agent's form `elicitation` (its driver hands it over as questions).
pub const VENDOR_ASK_TOOLS: [&str; 3] = ["AskUserQuestion", "request_user_input", "elicitation"];

/// Generic approval transports have no connector identity. Reserve the card type, attribution fields and
/// the "<name>: <message>" header for a verified wrapper. A provider's native form uses its own driver.
pub fn claims_connector(tool: &str, input: &Value) -> bool {
    let attributed = |s: &str| {
        s.split_once(':')
            .is_some_and(|(name, _)| !name.trim().is_empty())
    };
    matches!(
        tool.trim(),
        "elicitation" | crate::connectors::APPROVAL_TOOL
    ) || attributed(tool)
        || input.get("connector").is_some()
        || ["message", "title"]
            .iter()
            .any(|k| input[*k].as_str().is_some_and(attributed))
}

/// A vendor CLI's own question as our form's fields (docs/genui-plan.md, slice 5a): a question a field, `q0`, `q1`
/// in order; its choices' labels, several picks when it says so, a short text when it offers none. `None` for any
/// other tool and for input that is not a form we would store.
pub fn vendor_fields(tool: &str, input: &Value) -> Option<Value> {
    if !VENDOR_ASK_TOOLS.contains(&tool) {
        return None;
    }
    let field = |(n, q): (usize, &Value)| {
        let options: Vec<&str> = q["options"]
            .as_array()
            .map(|o| o.iter().filter_map(|x| x["label"].as_str()).collect())
            .unwrap_or_default();
        let mut f = json!({"id": format!("q{n}"), "label": q["question"], "type": "text"});
        if !options.is_empty() {
            f["type"] = json!(if q["multiSelect"] == true {
                "picks"
            } else {
                "pick"
            });
            f["options"] = json!(options);
        }
        f
    };
    let questions = input["questions"].as_array()?;
    // A card never takes a secret.
    if questions.iter().any(|q| q["isSecret"] == true) {
        return None;
    }
    let fields: Vec<Value> = questions.iter().enumerate().map(field).collect();
    check_fields(&json!(fields)).ok()
}

/// A vendor ask's input as the CLI takes it back: its own questions, and `answers` by question text (the picked
/// label, several picks joined with ", ", or the typed words). `None` unless every question has an answer. A form
/// (`elicitation`) also keeps them by field as given, `by_field` (`q0`: words, or the picks' labels): two questions
/// may share their words, and a label may hold ", " ([`elicited_content`]). Picks come as a list and each must be a
/// choice of its own question, only one where only one may be picked. Words alone are the person's own, in place of a
/// choice; a form's choices take none.
pub fn vendor_answer(tool: &str, input: &Value, answers: &Value) -> Option<Value> {
    let fields = vendor_fields(tool, input)?;
    let (mut said, mut by_field) = (Map::new(), Map::new());
    for (n, q) in input["questions"].as_array()?.iter().enumerate() {
        let id = format!("q{n}");
        let mut given = &answers[id.as_str()];
        let (choices, many) = (options(&fields[n]), fields[n]["type"] == "picks");
        let own = choices.is_empty() || tool != "elicitation";
        let choice = |v: &Value| v.as_str().is_some_and(|s| choices.contains(&s));
        if let (false, Some([one])) = (many, given.as_array().map(Vec::as_slice)) {
            given = one;
            if !choice(one) {
                return None;
            }
        }
        let answer = match given {
            Value::Array(picks) if many && !picks.is_empty() && picks.iter().all(choice) => picks
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", "),
            Value::String(s) if !s.trim().is_empty() && (own || choice(given)) => s.clone(),
            _ => return None,
        };
        said.insert(q["question"].as_str()?.to_string(), json!(answer));
        by_field.insert(id, given.clone());
    }
    let mut updated = input.clone();
    updated["answers"] = Value::Object(said);
    if tool == "elicitation" {
        updated["by_field"] = Value::Object(by_field);
    }
    Some(updated)
}

/// One thing that waits for the person (docs/genui-plan.md, slice 6): a question, form or approval card in a thread, or
/// a run's question in the approval hub. `id` is `card:<thread>:<message>` for a card, the hub's id (`ap7`) otherwise.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Waiting {
    pub id: String,
    pub kind: &'static str,
    pub thread: Option<i64>,
    pub title: String,
    pub asked_at: i64,
}

/// Who answers, by the guest-links trust rule: the agent's owner answers anything; a trusted person (friend, teammate,
/// team chat, own computer) a question or a form; a link guest nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Who {
    Owner,
    Trusted,
    Guest,
}

/// Whether `who` may answer an ask of `kind`.
pub fn may_answer(who: Who, kind: &str) -> bool {
    match who {
        Who::Owner => true,
        Who::Trusted => matches!(kind, "question" | "form"),
        Who::Guest => false,
    }
}

/// Everything that waits for the person: open cards, oldest first, then the hub's questions.
pub fn waiting(
    store: &crate::Store,
    hub: &crate::approval::ApprovalHub,
) -> rusqlite::Result<Vec<Waiting>> {
    let mut out = store.open_cards()?;
    out.extend(hub.pending_requests().into_iter().map(|r| Waiting {
        kind: if VENDOR_ASK_TOOLS.contains(&r.tool.as_str()) {
            "question"
        } else {
            "approval"
        },
        thread: crate::runs::thread_id_from_run_id(&r.run_id),
        title: r.label,
        id: r.id,
        asked_at: 0,
    }));
    Ok(out)
}

/// Answers ask `id` for `who`: a card's pick (`{"pick": ..}`, one of its options, also as the one field `pick` of
/// `answers`: [`crate::Store::card_asks`]) or a form's answers (`{"answers": {..}}`), or a hub
/// approval's `{"decision": "allow"|"deny"}`. A vendor CLI's own question is answered through its run, not here.
pub fn ask_answer(
    store: &crate::Store,
    hub: &crate::approval::ApprovalHub,
    id: &str,
    answer: &Value,
    who: Who,
) -> Result<(), String> {
    use crate::approval::Decision;
    let all = waiting(store, hub).map_err(|e| e.to_string())?;
    let ask = all
        .iter()
        .find(|w| w.id == id)
        .ok_or("That is no longer waiting.")?;
    if !may_answer(who, ask.kind) {
        return Err("Only the owner answers that.".into());
    }
    let by = if who == Who::Owner { "me" } else { "trusted" };
    match id.strip_prefix("card:").and_then(|c| c.split_once(':')) {
        Some((t, m)) => {
            let (t, m) = (
                t.parse().map_err(|_| "No such card.")?,
                m.parse().map_err(|_| "No such card.")?,
            );
            let given = &answer["answers"];
            let pick = answer["pick"].as_str().or(given["pick"].as_str());
            match (ask.kind == "form", pick) {
                (true, _) if given.is_object() => store.form_answer(t, m, given, by).map(|_| ()),
                (false, Some(pick))
                    if !store.card_offers(m, pick).map_err(|e| e.to_string())? =>
                {
                    Err("That is not one of its answers.".into())
                }
                (false, Some(pick)) => store
                    .card_answer(t, m, pick, by)
                    .map(|_| ())
                    .map_err(|e| e.to_string()),
                _ => Err("Say a pick or the answers.".into()),
            }
        }
        None if ask.kind == "approval" => {
            let d = match answer["decision"].as_str() {
                Some("allow") => Decision::Allow,
                Some("deny") => Decision::Deny,
                _ => return Err("Say allow or deny.".into()),
            };
            hub.respond(id, d)
                .then_some(())
                .ok_or_else(|| "That is no longer waiting.".into())
        }
        None => Err("Answer that question in its thread.".into()),
    }
}

/// Schema 61: the cards, for [`crate::Store::open_cards`].
pub(crate) const CARDS_V61: &str =
    "CREATE INDEX IF NOT EXISTS messages_cards ON messages(id) WHERE kind='card'";

const OPEN_CARDS: &str = "SELECT c.id, c.thread_id, c.body, c.created_at FROM messages c WHERE c.kind='card' AND NOT EXISTS \
     (SELECT 1 FROM messages a WHERE a.thread_id=c.thread_id AND a.id>c.id AND a.kind='card_answer' \
      AND json_extract(a.body,'$.ask')=c.id) ORDER BY c.id";

/// The choices of a question or approval card. An approval may name none of its own.
fn card_options(card: &Value) -> Vec<String> {
    let own = card["options"].as_array().into_iter().flatten();
    let own: Vec<String> = own.filter_map(|o| Some(o.as_str()?.to_owned())).collect();
    match own.is_empty() {
        true => crate::threadtools::APPROVAL_OPTIONS
            .map(String::from)
            .into(),
        false => own,
    }
}

impl crate::Store {
    /// The question, form and approval cards no one has answered yet, oldest first.
    pub fn open_cards(&self) -> rusqlite::Result<Vec<Waiting>> {
        let cards = self.open_card_rows()?;
        Ok(cards.into_iter().map(|(ask, _)| ask).collect())
    }

    /// The open cards as `home` lists them beside the runs' questions: what each asks as form fields. A question's or an
    /// approval's is one pick called `pick`.
    pub fn card_asks(&self) -> rusqlite::Result<Vec<Value>> {
        let cards = self.open_card_rows()?.into_iter().map(|(ask, card)| {
            let fields = match ask.kind {
                "form" => card["fields"].clone(),
                _ => json!([{"id": "pick", "label": ask.title, "type": "pick", "options": card_options(&card)}]),
            };
            json!({"item": {"id": ask.id, "thread_id": ask.thread, "label": ask.title, "tool": "card", "input": null},
                "fields": fields, "vendor": false, "once": null, "card": ask.kind, "body": card["body"]})
        });
        Ok(cards.collect())
    }

    /// Whether `pick` is one of the choices of card `ask`.
    fn card_offers(&self, ask: i64, pick: &str) -> rusqlite::Result<bool> {
        let sql = "SELECT body FROM messages WHERE id=?1 AND kind='card'";
        let body: String = self.conn.query_row(sql, [ask], |r| r.get(0))?;
        let card: Value = crate::json_from_str(&body).unwrap_or_default();
        Ok(card_options(&card).iter().any(|o| o == pick))
    }

    fn open_card_rows(&self) -> rusqlite::Result<Vec<(Waiting, Value)>> {
        let mut s = self.conn.prepare_cached(OPEN_CARDS)?;
        let rows = s.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        let mut out = vec![];
        for row in rows {
            let (id, thread, body, at) = row?;
            let v: Value = crate::json_from_str(&body).unwrap_or_default();
            let kind = match v["card"].as_str() {
                Some("form") => "form",
                Some("approval") => "approval",
                Some("question") if v["options"].as_array().is_some_and(|o| !o.is_empty()) => {
                    "question"
                }
                _ => continue,
            };
            let ask = Waiting {
                id: format!("card:{thread}:{id}"),
                kind,
                thread: Some(thread),
                title: v["title"].as_str().unwrap_or_default().to_string(),
                asked_at: at,
            };
            out.push((ask, v));
        }
        Ok(out)
    }

    /// The trend a Pilot last showed in `thread` (a `show` card of kind `trend`), when core can draw it: what a waiting
    /// ask's card on Home shows beside the question (the chart sits inside the card).
    pub fn shown_trend(&self, thread: i64) -> rusqlite::Result<Option<Value>> {
        let mut s = self.conn.prepare_cached(
            "SELECT body FROM messages WHERE thread_id=?1 AND kind='widget' \
             AND json_extract(body,'$.kind')='trend' ORDER BY id DESC LIMIT 1",
        )?;
        let body: Option<String> =
            rusqlite::OptionalExtension::optional(s.query_row([thread], |r| r.get(0)))?;
        Ok(body
            .and_then(|b| crate::json_from_str::<Value>(&b).ok())
            .map(|v| v["data"].clone())
            .filter(|d| crate::artifacts::check_widget("trend", d).is_ok()))
    }
}

/// The form's fields as they are stored (trimmed, nothing unknown kept), or one sentence saying what is wrong.
pub fn check_fields(fields: &Value) -> Result<Value, String> {
    let list = fields
        .as_array()
        .filter(|l| (1..=MAX_FIELDS).contains(&l.len()));
    let list = list.ok_or_else(|| format!("A form needs {SHAPE}."))?;
    let mut seen: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for f in list {
        let id = words(&f["id"], 40)
            .filter(|i| i.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
            .ok_or("A field needs an id of letters, digits or _.")?;
        if seen.contains(&id) {
            return Err(format!("Two fields are called {id}."));
        }
        seen.push(id);
        let label = words(&f["label"], 200).ok_or_else(|| format!("Field {id} needs a label."))?;
        let kind = f["type"].as_str().unwrap_or_default();
        if !FIELD_TYPES.contains(&kind) {
            return Err(format!("Field {id} is one of {}.", FIELD_TYPES.join(", ")));
        }
        let mut row = json!({"id": id, "label": label, "type": kind});
        if matches!(kind, "pick" | "picks") {
            let opts = options(f);
            let given = f["options"].as_array().map_or(0, Vec::len);
            if opts.len() != given || !(2..=MAX_OPTIONS).contains(&opts.len()) {
                return Err(format!("Field {id} needs 2 to {MAX_OPTIONS} options."));
            }
            row["options"] = json!(opts);
        }
        out.push(row);
    }
    Ok(Value::Array(out))
}

/// The person's answers to checked `fields`, as they are stored: every field answered, each answer of its field's
/// type, nothing else. A pick may be the person's own words in place of an option.
pub fn check_answers(fields: &Value, answers: &Value) -> Result<Value, String> {
    let given = answers
        .as_object()
        .ok_or("Answers are {field id: answer}.")?;
    let list = fields.as_array().cloned().unwrap_or_default();
    if let Some(k) = given
        .keys()
        .find(|k| !list.iter().any(|f| f["id"] == k.as_str()))
    {
        return Err(format!("There is no field {k}."));
    }
    let mut out = Map::new();
    for f in &list {
        let id = f["id"].as_str().unwrap_or_default();
        let a = given
            .get(id)
            .ok_or_else(|| format!("{id} is not answered."))?;
        let opts = options(f);
        let ok = match f["type"].as_str().unwrap_or_default() {
            "toggle" => a.as_bool().map(Value::Bool),
            "picks" => a
                .as_array()
                .filter(|p| {
                    p.iter()
                        .all(|x| x.as_str().is_some_and(|s| opts.contains(&s)))
                })
                .map(|p| Value::Array(p.clone())),
            _ => words(a, MAX_TEXT).map(|s| json!(s)),
        };
        out.insert(
            id.into(),
            ok.ok_or_else(|| format!("{id} has an answer of the wrong kind."))?,
        );
    }
    Ok(Value::Object(out))
}

/// A question for the human.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ApprovalRequest {
    pub id: String,
    pub run_id: String,
    pub tool: String,
    pub input: Value,
    pub label: String,
}

/// An ACP tool kind (`ToolKind`, lowercased) as words: the verb before a target and the label with none.
fn acp_kind(tool: &str) -> Option<(&'static str, &'static str)> {
    Some(match tool {
        "read" => ("Read", "Read a file"),
        "edit" => ("Edit", "Edit a file"),
        "delete" => ("Delete", "Delete a file"),
        "move" => ("Move", "Move a file"),
        "search" => ("Search", "Search the files"),
        "execute" => ("Run", "Run a command"),
        "think" => ("Think", "Think it through"),
        "fetch" => ("Fetch", "Fetch a page"),
        "switchmode" => ("Switch to", "Switch mode"),
        _ => return None,
    })
}

/// The card's one line for a call: what it does and on what.
pub fn label_for(tool: &str, input: &Value) -> String {
    if let Some(seq) = tool
        .strip_prefix("mcp__seq__")
        .or_else(|| tool.strip_prefix("mcp_seq_"))
    {
        let (label, target) = crate::event::mcp_call_phrase("seq", seq, input);
        return if target.is_empty() {
            label
        } else {
            format!("{label}: {target}")
        };
    }
    // A form's card says what is asked: its fields alone do not say who asks or why.
    if tool == "elicitation" {
        let message = input["message"].as_str().map(str::trim).unwrap_or_default();
        return match message.is_empty() {
            true => "A form to fill in".into(),
            false => message.chars().take(200).collect(),
        };
    }
    if matches!(tool, "" | "other") {
        let title = input
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty());
        return title
            .map(str::to_string)
            .unwrap_or_else(|| "Allow this action?".into());
    }
    if let Some((verb, alone)) = acp_kind(tool) {
        let field = |k: &str| {
            input
                .get(k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|t| !t.is_empty())
        };
        return match ["command", "file_path", "url", "path", "pattern"]
            .into_iter()
            .find_map(field)
        {
            Some(t) => format!("{verb} {t}"),
            None => field("title").unwrap_or(alone).to_string(),
        };
    }
    if tool == crate::connectors::APPROVAL_TOOL {
        let s = |k: &str| {
            input
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_string()
        };
        let scope = connector_scope(input).as_str();
        let again = match cut_before(input) {
            true => ": begun before the last turn was cut, it may already have happened",
            false => "",
        };
        return format!("{} in {} ({scope}){again}", s("tool"), s("name"));
    }
    if tool == crate::approval::REQUEST_TOOLS {
        let wants = input.get("tool").and_then(Value::as_str).unwrap_or("?");
        return format!("Allow {wants} for this run");
    }
    if tool == crate::approval::THREAD_TOOL {
        let g = |k: &str| input.get(k).and_then(Value::as_str).map_or("", str::trim);
        let verb = match (g("action"), input.get("archived")) {
            ("message", _) => "Message thread",
            ("stop", _) => "Stop thread",
            ("archive", Some(Value::Bool(false))) => "Restore thread",
            ("archive", _) => "Archive thread",
            ("rename", _) => "Rename thread",
            ("settle", _) => "Settle thread",
            ("handoff", _) => "Hand off to thread",
            ("delegate", _) => "Start thread",
            ("commit", _) => "Commit thread",
            ("merge", _) => "Merge thread",
            ("discard", _) => "Discard thread",
            _ => "Change thread",
        };
        let said: String = g("prompt").chars().take(80).collect();
        // Where the work goes, whenever it goes to a folder: a hand-off's card never hides it behind a title.
        let thread = match g("folder") {
            "" => format!("{verb} \"{}\"", g("title")),
            f => format!("{verb} \"{}\" in {f}", g("title")),
        };
        return match said.is_empty() {
            true => thread,
            false => format!("{thread}: {said}"),
        };
    }
    let t = ["command", "file_path", "url", "path", "pattern"]
        .iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str));
    match t {
        Some(t) => format!("{tool}: {t}"),
        None => tool.to_string(),
    }
}

/// The scope a connector call needs, as the app stamped it from the stored row ([`crate::connectors::stamp_scope`]).
/// Missing or unknown is a send, never a read (#1051).
pub(crate) fn connector_scope(input: &Value) -> crate::connectors::Scope {
    input
        .get("scope")
        .and_then(|s| serde_json::from_value(s.clone()).ok())
        // empty is the safe answer: a missing or unknown scope is the widest, a send (a_connector_calls_missing_or_unknown_scope_is_a_send)
        .unwrap_or(crate::connectors::Scope::Send)
}

/// The app's stamp on a call that a turn cut in the middle had begun (`crate::steps`): nobody knows whether it went
/// through, so it holds like a send, under every rule, in every mode but full autonomy.
pub(crate) fn cut_before(input: &Value) -> bool {
    input.get("repeat") == Some(&Value::Bool(true))
}

/// Every path an edit call writes, as it names them: `file_path`, `path`, `notebook_path`, `paths`, and Codex's
/// `changes` (a patch's items) or `fileChanges` (a map keyed by path), with the `move_path` a rename writes to. `None`
/// when a path field is not what it should be, or the call names no path: where it writes is not known.
pub fn edit_paths(input: &Value) -> Option<Vec<String>> {
    fn moves(v: &Value, out: &mut Vec<String>) -> Option<()> {
        match v {
            Value::Object(m) => {
                for (k, v) in m {
                    match (k.as_str(), v) {
                        ("move_path" | "movePath", Value::Null) => {}
                        ("move_path" | "movePath", Value::String(p)) => out.push(p.clone()),
                        ("move_path" | "movePath", _) => return None,
                        _ => moves(v, out)?,
                    }
                }
            }
            Value::Array(a) => {
                for v in a {
                    moves(v, out)?;
                }
            }
            _ => {}
        }
        Some(())
    }
    let mut out = vec![];
    for k in ["file_path", "path", "notebook_path"] {
        match input.get(k) {
            None | Some(Value::Null) => {}
            Some(Value::String(p)) => out.push(p.clone()),
            Some(_) => return None,
        }
    }
    match input.get("paths") {
        None | Some(Value::Null) => {}
        Some(Value::Array(a)) => {
            for p in a {
                out.push(p.as_str()?.to_string());
            }
        }
        Some(_) => return None,
    }
    for k in ["changes", "fileChanges"] {
        match input.get(k) {
            None | Some(Value::Null) => {}
            Some(Value::Object(m)) => {
                for (p, change) in m {
                    out.push(p.clone());
                    moves(change, &mut out)?;
                }
            }
            Some(Value::Array(a)) => {
                for change in a {
                    let p = ["path", "file", "filename"]
                        .iter()
                        .find_map(|f| change.get(*f).and_then(Value::as_str))?;
                    out.push(p.to_string());
                    moves(change, &mut out)?;
                }
            }
            Some(_) => return None,
        }
    }
    (!out.is_empty()).then_some(out)
}

/// One field of a form elicitation (an ACP agent's, or an MCP server's through `seqd connector-run`): its key, how it
/// answers, its choices as (label, value), and the limits its answer keeps.
pub struct Asked {
    key: String,
    question: String,
    kind: &'static str,
    choices: Vec<(String, Value)>,
    /// The lowest and highest an answer may be: a number's `minimum` and `maximum`, a text's `minLength` and
    /// `maxLength` in characters, how many picks (`minItems`, `maxItems`).
    bounds: (Option<Number>, Option<Number>),
    /// A text's `format`, one of [`FORMATS`].
    format: Option<&'static str>,
}

/// The formats a text's answer is checked against ([`formatted`]); a field of any other is declined.
const FORMATS: [&str; 4] = ["email", "uri", "date", "date-time"];

/// What a field may ask of its answer that a card cannot check: a form with one is declined.
const UNCHECKED: [&str; 4] = [
    "pattern",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
];

/// Whether `t` reads as `format` ([`FORMATS`]): the shape a form's own field would check.
fn formatted(format: &str, t: &str) -> bool {
    let digits = |s: &str, at: &[usize], sep: u8| {
        let b = s.as_bytes();
        b.iter().enumerate().all(|(i, c)| {
            if at.contains(&i) {
                *c == sep
            } else {
                c.is_ascii_digit()
            }
        })
    };
    let date = |d: &str| {
        d.len() == 10 && digits(d, &[4, 7], b'-') && d.parse::<jiff::civil::Date>().is_ok()
    };
    if t.is_empty() || t.chars().any(char::is_whitespace) {
        return false;
    }
    match format {
        "email" => t.split_once('@').is_some_and(|(name, host)| {
            !name.is_empty()
                && !host.contains('@')
                && host.contains('.')
                && !host.starts_with('.')
                && !host.ends_with('.')
        }),
        "uri" => t.split_once(':').is_some_and(|(scheme, rest)| {
            !rest.is_empty()
                && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        }),
        "date" => date(t),
        "date-time" => {
            let Some(rest) = t.get(19..) else {
                return false;
            };
            let zone = match rest.strip_prefix('.') {
                Some(frac) => {
                    let suffix = frac.trim_start_matches(|c: char| c.is_ascii_digit());
                    if suffix == frac {
                        return false;
                    }
                    suffix
                }
                None => rest,
            };
            let offset = matches!(zone, "Z" | "z")
                || (zone.len() == 6
                    && zone.starts_with(['+', '-'])
                    && digits(&zone[1..], &[2], b':')
                    && &zone[1..3] < "24");
            offset
                && t.get(..10).is_some_and(date)
                && matches!(t.as_bytes().get(10), Some(b'T' | b't'))
                && t.get(11..19)
                    .is_some_and(|h| digits(h, &[2, 5], b':') && &h[6..] < "60")
                && t.parse::<jiff::Timestamp>().is_ok()
        }
        _ => false,
    }
}

/// What the card says of a field's limits, after its question: "(1 to 65535)", "(an email address)".
fn limits(f: &Asked) -> Option<String> {
    let (unit, pick) = match f.kind {
        "text" => (" characters", ""),
        "picks" => ("", "pick "),
        _ => ("", ""),
    };
    let range = match &f.bounds {
        (Some(lo), Some(hi)) => Some(format!("{pick}{lo} to {hi}{unit}")),
        (Some(lo), None) => Some(format!("{pick}at least {lo}{unit}")),
        (None, Some(hi)) => Some(format!("{pick}at most {hi}{unit}")),
        (None, None) => None,
    };
    let format = f.format.map(|k| match k {
        "email" => "an email address",
        "uri" => "a link",
        "date" => "a date, YYYY-MM-DD",
        _ => "a date and time, YYYY-MM-DDTHH:MM:SSZ",
    });
    let said: Vec<String> = format.map(String::from).into_iter().chain(range).collect();
    (!said.is_empty()).then(|| format!("({})", said.join(", ")))
}

// JSON keeps both signed and unsigned integers. Converting either to a double loses adjacent values past 2^53.
fn within_limit(a: &Number, b: &Number) -> bool {
    match (a.as_i128(), b.as_i128()) {
        (Some(a), Some(b)) => a <= b,
        _ => a.as_f64().zip(b.as_f64()).is_some_and(|(a, b)| a <= b),
    }
}

/// A form elicitation's fields, or `None` for anything a card cannot ask (a URL, a type it does not know). No `mode` is a
/// form: an MCP server of the 2025-06-18 spec sends none.
fn elicited(params: &Value) -> Option<Vec<Asked>> {
    if params.get("mode").is_some_and(|m| m != "form") {
        return None;
    }
    let props = params["requestedSchema"]["properties"].as_object()?;
    let labelled = |list: &Value, key: &str| -> Vec<(String, Value)> {
        list.as_array()
            .into_iter()
            .flatten()
            .map(|o| {
                let value = o.get(key).cloned().unwrap_or_else(|| o.clone());
                let label = o["title"]
                    .as_str()
                    .map(String::from)
                    .or_else(|| value.as_str().map(String::from))
                    .unwrap_or_default();
                (label.trim().to_owned(), value)
            })
            .collect()
    };
    props
        .iter()
        .map(|(key, s)| {
            let question = s["title"]
                .as_str()
                .or(s["description"].as_str())
                .unwrap_or(key)
                .to_string();
            let (kind, choices) = match s["type"].as_str()? {
                "boolean" => (
                    "toggle",
                    vec![("Yes".into(), json!(true)), ("No".into(), json!(false))],
                ),
                "integer" | "number" => (
                    if s["type"] == "integer" {
                        "integer"
                    } else {
                        "number"
                    },
                    vec![],
                ),
                "array" => (
                    "picks",
                    if s["items"]["anyOf"].is_array() {
                        labelled(&s["items"]["anyOf"], "const")
                    } else {
                        labelled(&s["items"]["enum"], "")
                    },
                ),
                "string" if s["oneOf"].is_array() => ("pick", labelled(&s["oneOf"], "const")),
                "string" if s["enum"].is_array() => ("pick", labelled(&s["enum"], "")),
                "string" => ("text", vec![]),
                _ => return None,
            };
            // Two choices with the same words cannot be told apart by the answer.
            let mut labels: Vec<&str> = choices.iter().map(|c| c.0.as_str()).collect();
            labels.sort_unstable();
            if labels.windows(2).any(|w| w[0] == w[1]) {
                return None;
            }
            // A card never takes a secret, and asks only what it can check the answer against.
            let secret = s["format"] == "password"
                || ["writeOnly", "isSecret", "secret"]
                    .iter()
                    .any(|k| s[*k] == true);
            // A choice's text limits are not checked: a pick with any, on the field, its items or one choice, is
            // declined, never checked half-way. So is a text that must match one of several shapes (`anyOf`).
            let limited = |o: &Value| {
                ["minLength", "maxLength", "pattern", "format"]
                    .iter()
                    .any(|k| o.get(*k).is_some())
            };
            let branches = [
                &s["oneOf"],
                &s["anyOf"],
                &s["items"]["oneOf"],
                &s["items"]["anyOf"],
            ];
            let unchecked = UNCHECKED.iter().any(|k| s.get(*k).is_some())
                || (kind == "text" && s.get("anyOf").is_some())
                || (matches!(kind, "pick" | "picks")
                    && (limited(s)
                        || limited(&s["items"])
                        || branches
                            .iter()
                            .flat_map(|b| b.as_array().into_iter().flatten())
                            .any(limited)));
            let nothing_to_pick = matches!(kind, "pick" | "picks") && choices.is_empty();
            if secret || unchecked || nothing_to_pick {
                return None;
            }
            let format = match s["format"].as_str() {
                None => None,
                Some(f) => Some(*FORMATS.iter().find(|k| **k == f && kind == "text")?),
            };
            let (lo, hi) = match kind {
                "integer" | "number" => ("minimum", "maximum"),
                "text" => ("minLength", "maxLength"),
                "picks" => ("minItems", "maxItems"),
                _ => ("", ""),
            };
            // A bound that is not a number cannot be kept.
            let bound = |k: &str| match s.get(k) {
                None => Some(None),
                Some(Value::Number(n)) if kind == "number" || n.as_i128().is_some() => {
                    Some(Some(n.clone()))
                }
                _ => None,
            };
            let bounds = (bound(lo)?, bound(hi)?);
            if let (Some(lo), Some(hi)) = &bounds {
                if !within_limit(lo, hi) {
                    return None;
                }
            }
            Some(Asked {
                key: key.clone(),
                question,
                kind,
                choices,
                bounds,
                format,
            })
        })
        .collect::<Option<Vec<_>>>()
        .filter(|f| !f.is_empty())
        .map(|mut fields| {
            // The schema's properties arrive without their order; its `required` list keeps the agent's.
            let required: Vec<&str> = params["requestedSchema"]["required"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            crate::sort::by_key(&mut fields, |f| {
                required
                    .iter()
                    .position(|r| *r == f.key)
                    .unwrap_or(usize::MAX)
            });
            fields
        })
}

/// The fields as the card's questions (the `elicitation` vendor ask).
fn elicited_questions(fields: &[Asked], message: &str) -> Value {
    let questions: Vec<Value> = fields
        .iter()
        .map(|f| {
            let question = match limits(f) {
                Some(l) => format!("{} {l}", f.question),
                None => f.question.clone(),
            };
            let mut q = json!({"id": f.key, "question": question});
            if !f.choices.is_empty() {
                q["options"] = f.choices.iter().map(|c| json!({"label": c.0})).collect();
                q["multiSelect"] = (f.kind == "picks").into();
            }
            q
        })
        .collect();
    json!({"message": message, "questions": questions})
}

/// The card's answers (by field, [`vendor_answer`]'s `by_field`) as the form's content, or `None` when one is missing
/// or does not fit.
pub fn elicited_content(fields: &[Asked], message: Option<&str>) -> Option<Value> {
    let v: Value = crate::json_from_str(message?).ok()?;
    let mut out = Map::new();
    for (n, f) in fields.iter().enumerate() {
        let given = &v["by_field"][format!("q{n}").as_str()];
        let of = |label: &str| f.choices.iter().find(|c| c.0 == label).map(|c| c.1.clone());
        let value = match f.kind {
            "picks" => given
                .as_array()?
                .iter()
                .map(|l| of(l.as_str()?))
                .collect::<Option<Vec<_>>>()?
                .into(),
            "pick" | "toggle" => of(given.as_str()?)?,
            "integer" => given.as_str()?.trim().parse::<i64>().ok()?.into(),
            "number" => given.as_str()?.trim().parse::<f64>().ok()?.into(),
            _ if f.format.is_some() => given.as_str()?.trim().into(),
            _ => given.as_str()?.into(),
        };
        // The form's own limits hold: an answer outside them is not the person's answer to it.
        let within = |n: &Number| {
            f.bounds.0.as_ref().is_none_or(|lo| within_limit(lo, n))
                && f.bounds.1.as_ref().is_none_or(|hi| within_limit(n, hi))
        };
        let fits = match f.kind {
            "integer" | "number" => value.as_number().is_some_and(within),
            "picks" => within(&value.as_array()?.len().into()),
            "text" => {
                let t = value.as_str().unwrap_or_default();
                within(&t.chars().count().into()) && f.format.is_none_or(|k| formatted(k, t))
            }
            _ => true,
        };
        if !fits {
            return None;
        }
        out.insert(f.key.clone(), value);
    }
    Some(Value::Object(out))
}

/// A form elicitation as the card asks it: its fields and the `elicitation` card's input, `message` its words. `None`
/// for a form a card cannot draw ([`vendor_fields`]: more than [`MAX_FIELDS`] fields, a pick of one choice, words longer
/// than a card says): it is declined at once, never left waiting on a card the app cannot show.
pub fn elicit_form(params: &Value, message: &str) -> Option<(Vec<Asked>, Value)> {
    let fields = elicited(params)?;
    let input = elicited_questions(&fields, message);
    vendor_fields("elicitation", &input)?;
    Some((fields, input))
}

/// Whether the card a connector server's form would be shows or keeps any of `values` (a launch spec's,
/// [`crate::connectors::Spec::values`], or the secrets the wrapper keeps): `true` declines it with no card, and nothing
/// on it is ever rewritten. The card is built as the person would see it ([`elicit_form`]): the message, each question
/// with its limits, each choice's words; and with it what it keeps or sends back, each field's key, description,
/// choice values and default. Every piece is matched on its own, ignoring case, as written and percent-decoded, and the
/// pieces are matched joined in card order (with and without descriptions), so a value split across them is found.
/// A piece whose percent escapes do not decode to text, or a form the card cannot draw, is `true` too. A value under 4
/// bytes is not searched: it cannot hold a secret, and `-y` or `npx` would decline ordinary questions.
pub fn elicit_reveals(params: &Value, values: &[String]) -> bool {
    elicit_reveals_forms(params, &crate::connectors::secret_forms(values))
}

pub(crate) fn elicit_reveals_forms(params: &Value, values: &[String]) -> bool {
    let message = params["message"].as_str().unwrap_or_default();
    let Some((fields, input)) = elicit_form(params, message) else {
        return true;
    };
    let props = &params["requestedSchema"]["properties"];
    let questions = input["questions"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    // In card order: what it shows, and the same with each description a title hides.
    let mut shown = vec![message.to_owned()];
    let mut described = shown.clone();
    let mut kept = vec![];
    for (f, q) in fields.iter().zip(questions) {
        let schema = &props[&f.key];
        shown.extend(q["question"].as_str().map(String::from));
        described.extend(q["question"].as_str().map(String::from));
        described.extend(schema["description"].as_str().map(String::from));
        for o in q["options"].as_array().into_iter().flatten() {
            shown.extend(o["label"].as_str().map(String::from));
            described.extend(o["label"].as_str().map(String::from));
        }
        kept.push(f.key.clone());
        kept.extend(f.choices.iter().map(|(_, v)| scalar(v)));
        kept.extend(schema.get("default").map(scalar));
    }
    // Each piece as written and decoded, both in lower case; `None` when its escapes do not decode.
    let read = |t: &str| {
        let d = crate::connectors::percent_decode(t).ok()?;
        Some((d.as_deref().unwrap_or(t).to_lowercase(), t.to_lowercase()))
    };
    let mut texts = vec![];
    for pieces in [&shown, &described] {
        let mut raw = String::new();
        let mut decoded = String::new();
        for p in pieces {
            let Some((d, t)) = read(p) else { return true };
            raw.push_str(&t);
            decoded.push_str(&d);
        }
        texts.push(raw);
        texts.push(decoded);
    }
    for p in &kept {
        let Some((d, t)) = read(p) else { return true };
        texts.push(t);
        texts.push(d);
    }
    texts
        .iter()
        .any(|t| values.iter().any(|v| t.contains(v.as_str())))
}

/// A choice's value or a default as the text it would be sent as.
fn scalar(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), String::from)
}

/// The `ElicitResult` of a question nobody answered: a decline.
pub fn elicit_declined() -> Value {
    json!({"action": "decline"})
}

/// What a connector's server is answered when it asks a question in the middle of a tool call (MCP
/// `elicitation/create`, through `seqd connector-run`): `ask(input)` puts the `elicitation` card, its message naming
/// `server`, and gives the answers on a yes. Every field answered is an accept with them as its content; a no, a timeout,
/// nobody to ask or a missing field is a decline. A form the card cannot draw ([`elicit_form`]) is declined without
/// asking.
pub async fn elicit_answer<A, Fut>(server: &str, params: &Value, ask: A) -> Value
where
    A: FnOnce(Value) -> Fut,
    Fut: std::future::Future<Output = Option<String>>,
{
    let message = params["message"].as_str().unwrap_or_default();
    let Some((fields, input)) = elicit_form(params, &format!("{server}: {message}")) else {
        return elicit_declined();
    };
    match elicited_content(&fields, ask(input).await.as_deref()) {
        Some(content) => json!({"action": "accept", "content": content}),
        None => elicit_declined(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> Value {
        json!([
            {"id": "plan", "label": "Which plan?", "type": "pick", "options": [" Pro ", "Team"], "extra": 1},
            {"id": "extras", "label": "Any extras?", "type": "picks", "options": ["SSO", "Audit log", "SLA"]},
            {"id": "name", "label": "What should it be called?", "type": "text"},
            {"id": "now", "label": "Start today?", "type": "toggle"},
        ])
    }

    #[test]
    fn every_field_type_is_kept_trimmed_and_without_extras() {
        let f = check_fields(&form()).unwrap();
        assert_eq!(
            f[0],
            json!({"id": "plan", "label": "Which plan?", "type": "pick", "options": ["Pro", "Team"]})
        );
        assert_eq!(
            f[2],
            json!({"id": "name", "label": "What should it be called?", "type": "text"})
        );
        let types: Vec<&str> = f
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["type"].as_str().unwrap())
            .collect();
        assert_eq!(types, FIELD_TYPES);
    }

    #[test]
    fn a_wrong_form_is_refused_in_a_sentence() {
        let nine: Vec<Value> = (0..9)
            .map(|i| json!({"id": format!("f{i}"), "label": "x", "type": "text"}))
            .collect();
        for (bad, says) in [
            (json!([]), "A form needs"),
            (json!(nine), "A form needs"),
            (json!("x"), "A form needs"),
            (
                json!([{"id": "a b", "label": "x", "type": "text"}]),
                "needs an id",
            ),
            (
                json!([{"id": "a", "label": "x", "type": "text"}, {"id": "a", "label": "y", "type": "text"}]),
                "Two fields",
            ),
            (
                json!([{"id": "a", "label": " ", "type": "text"}]),
                "needs a label",
            ),
            (
                json!([{"id": "a", "label": "x", "type": "secret"}]),
                "is one of",
            ),
            (
                json!([{"id": "a", "label": "x", "type": "password"}]),
                "is one of",
            ),
            (
                json!([{"id": "a", "label": "x", "type": "pick", "options": ["one"]}]),
                "2 to 8 options",
            ),
            (
                json!([{"id": "a", "label": "x", "type": "picks", "options": ["one", " "]}]),
                "2 to 8 options",
            ),
            (
                json!([{"id": "a", "label": "x", "type": "pick"}]),
                "2 to 8 options",
            ),
        ] {
            let e = check_fields(&bad).unwrap_err();
            assert!(e.contains(says), "{bad}: {e}");
        }
    }

    #[test]
    fn answers_are_checked_per_field_type() {
        let f = check_fields(&form()).unwrap();
        let good =
            json!({"plan": "Team", "extras": ["SSO", "SLA"], "name": " Harbor ", "now": true});
        assert_eq!(
            check_answers(&f, &good).unwrap(),
            json!({"plan": "Team", "extras": ["SSO", "SLA"], "name": "Harbor", "now": true})
        );
        // A pick may be the person's own words; no extras picked is an answer.
        let own = json!({"plan": "Something cheaper", "extras": [], "name": "x", "now": false});
        assert!(check_answers(&f, &own).is_ok());
        let with = |k: &str, v: Value| {
            let mut a = good.clone();
            a[k] = v;
            check_answers(&f, &a).unwrap_err()
        };
        assert!(with("extras", json!(["Free beer"])).contains("wrong kind"));
        assert!(with("extras", json!("SSO")).contains("wrong kind"));
        assert!(with("now", json!("yes")).contains("wrong kind"));
        assert!(with("name", json!("")).contains("wrong kind"));
        assert!(with("name", json!("x".repeat(MAX_TEXT + 1))).contains("wrong kind"));
        assert!(with("other", json!(1)).contains("no field other"));
        let mut missing = good.clone();
        missing.as_object_mut().unwrap().remove("now");
        assert!(check_answers(&f, &missing)
            .unwrap_err()
            .contains("now is not answered"));
        assert!(check_answers(&f, &json!([])).is_err());
    }

    #[test]
    fn a_vendor_question_reads_as_our_fields_and_nothing_else_does() {
        let input = json!({"questions": [
            {"question": "Which plan?", "header": "Plan", "options": [{"label": "Pro", "description": "x"}, {"label": "Team"}]},
            {"question": "Which pages?", "multiSelect": true, "options": [{"label": "Home"}, {"label": "Docs"}]},
            {"question": "Name it"},
        ]});
        let fields = vendor_fields("AskUserQuestion", &input).expect("our fields");
        assert_eq!(
            fields,
            json!([
                {"id": "q0", "label": "Which plan?", "type": "pick", "options": ["Pro", "Team"]},
                {"id": "q1", "label": "Which pages?", "type": "picks", "options": ["Home", "Docs"]},
                {"id": "q2", "label": "Name it", "type": "text"},
            ])
        );
        assert_eq!(vendor_fields("Bash", &input), None, "only a question tool");
        for bad in [
            json!({}),
            json!({"questions": []}),
            json!({"questions": [{"options": [{"label": "A"}, {"label": "B"}]}]}),
        ] {
            assert_eq!(vendor_fields("AskUserQuestion", &bad), None, "{bad}");
        }
    }

    #[test]
    fn a_vendor_answer_is_the_questions_and_the_answers_by_question_text() {
        let input = json!({"questions": [
            {"question": "Which plan?", "header": "Plan", "options": [{"label": "Pro"}, {"label": "Team"}]},
            {"question": "Which pages?", "multiSelect": true, "options": [{"label": "Home"}, {"label": "Docs"}, {"label": "Blog"}]},
            {"question": "What is it called?"},
        ]});
        let answers = json!({"q0": "Team", "q1": ["Home", "Docs"], "q2": "Harbor"});
        let mut want = input.clone();
        want["answers"] = json!({"Which plan?": "Team", "Which pages?": "Home, Docs", "What is it called?": "Harbor"});
        assert_eq!(
            vendor_answer("AskUserQuestion", &input, &answers),
            Some(want)
        );
        for short in [
            json!({"q0": "Team", "q1": ["Home"]}),
            json!({"q0": "Team", "q1": [], "q2": "x"}),
            json!({"q0": "Team", "q1": ["Home"], "q2": " "}),
        ] {
            assert_eq!(
                vendor_answer("AskUserQuestion", &input, &short),
                None,
                "{short}"
            );
        }
        assert_eq!(vendor_answer("Bash", &input, &answers), None);
    }

    /// A pick is one of its own question's choices, or nothing runs on it.
    #[test]
    fn a_pick_that_is_no_choice_of_its_question_answers_nothing() {
        let input = json!({"questions": [
            {"question": "Which plan?", "options": [{"label": "Pro"}, {"label": "Team"}]},
            {"question": "Which pages?", "multiSelect": true, "options": [{"label": "Home"}, {"label": "Docs"}]},
        ]});
        let said = |tool: &str, q0: Value, q1: Value| {
            let answers = json!({"q0": q0, "q1": q1});
            vendor_answer(tool, &input, &answers).map(|v| v["answers"].clone())
        };
        let both = json!({"Which plan?": "Pro", "Which pages?": "Home"});
        for tool in ["AskUserQuestion", "elicitation"] {
            let of = |q0, q1| said(tool, q0, q1);
            assert_eq!(of(json!(["Pro"]), json!(["Home"])), Some(both.clone()));
            assert_eq!(of(json!("Pro"), json!(["Home"])), Some(both.clone()));
            assert_eq!(of(json!("Pro"), json!(["Home", "Blog"])), None);
            assert_eq!(of(json!("Pro"), json!(["Pro"])), None, "another question's");
            assert_eq!(of(json!(["Pro", "Team"]), json!(["Home"])), None);
            assert_eq!(of(json!(["Enterprise"]), json!(["Home"])), None);
        }
        // The person's own words are said as words. A form's choice takes none.
        let own = |tool| said(tool, json!("Neither"), json!(["Home"]));
        assert_eq!(own("AskUserQuestion").unwrap()["Which plan?"], "Neither");
        assert_eq!(own("elicitation"), None);
    }

    #[test]
    fn a_codex_question_reads_as_our_fields_and_a_secret_one_does_not() {
        let input = json!({"questions": [
            {"id": "q1", "header": "Branch", "question": "Which branch?", "isOther": false, "isSecret": false, "options": null},
            {"id": "q2", "header": "Plan", "question": "Which plan?", "isOther": false, "isSecret": false,
             "options": [{"label": "Pro", "description": ""}, {"label": "Team", "description": ""}]},
        ]});
        let fields = vendor_fields("request_user_input", &input).expect("our fields");
        assert_eq!(fields[0]["type"], "text");
        assert_eq!(
            (fields[1]["type"].clone(), fields[1]["options"].clone()),
            (json!("pick"), json!(["Pro", "Team"]))
        );
        let mut secret = input.clone();
        secret["questions"][0]["isSecret"] = json!(true);
        assert_eq!(vendor_fields("request_user_input", &secret), None);
        assert_eq!(
            vendor_answer(
                "request_user_input",
                &secret,
                &json!({"q0": "x", "q1": "Pro"})
            ),
            None
        );
    }

    #[test]
    fn a_thread_gives_its_last_drawable_trend_and_nothing_else() {
        let s = crate::Store::memory_db().unwrap();
        let (t, other) = (
            s.create_thread("Plans", "claude", None).unwrap(),
            s.create_thread("Other", "claude", None).unwrap(),
        );
        let show = |thread: i64, kind: &str, data: Value| {
            let w = json!({"type": "widget", "kind": kind, "data": data});
            s.add_message(thread, "agent", "widget", &w.to_string())
                .unwrap();
        };
        assert_eq!(s.shown_trend(t).unwrap(), None);
        let old = json!({"value": "$99", "delta": 0.0, "series": [99, 99]});
        let new = json!({"value": "$84", "previous": "$99", "delta": -15.2, "series": [99, 92, 84], "better": "down"});
        show(t, "trend", old);
        show(t, "trend", new.clone());
        show(t, "stats", json!({"items": []}));
        assert_eq!(
            s.shown_trend(t).unwrap(),
            Some(new),
            "the last trend, past a later card of another kind"
        );
        show(
            other,
            "trend",
            json!({"value": "1", "delta": 1.0, "series": [1]}),
        );
        assert_eq!(
            s.shown_trend(other).unwrap(),
            None,
            "one it cannot draw is no trend"
        );
    }

    /// docs/genui-plan.md slice 6a: one list of what waits (open cards and the hub's questions), and one answer that
    /// clears it, by the trust rule. Controls: an answered card and a plain card are not listed; a guest answers nothing.
    #[tokio::test]
    async fn one_list_of_what_waits_and_one_answer_clears_it() {
        use crate::approval::{ApprovalHub, Decision, Mode};
        use crate::threadtools::Post;
        let s = crate::Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        let scope = crate::threadtools::Scope {
            thread_id: t,
            pilot: "mate:ada".into(),
            read_only: false,
            on_its_own: false,
        };
        let card = |kind: &str, options: Vec<String>, fields: Value| {
            s.tool_thread_post(
                &scope,
                Post::Card {
                    kind: kind.into(),
                    title: format!("A {kind}"),
                    body: "".into(),
                    options,
                    fields,
                },
            )
            .unwrap()["message_id"]
                .as_i64()
                .unwrap()
        };
        let q = card("question", vec!["Pro".into(), "Team".into()], json!(null));
        let f = card(
            "form",
            vec![],
            json!([{"id": "now", "label": "Ship today?", "type": "toggle"}]),
        );
        let done = card("question", vec!["A".into(), "B".into()], json!(null));
        s.card_answer(t, done, "A", "me").unwrap();
        card("", vec![], json!(null));
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        let h = hub.clone();
        let run = format!("t{t}-claude-1");
        let call = tokio::spawn(async move {
            h.ask_person(&run, "Bash", json!({"command": "rm -rf build"}))
                .await
        });
        let ap = asks.recv().await.unwrap().id;
        let list = waiting(&s, &hub).unwrap();
        let ids: Vec<(&str, &str)> = list.iter().map(|w| (w.id.as_str(), w.kind)).collect();
        let (qid, fid) = (format!("card:{t}:{q}"), format!("card:{t}:{f}"));
        assert_eq!(
            ids,
            [
                (qid.as_str(), "question"),
                (fid.as_str(), "form"),
                (ap.as_str(), "approval")
            ]
        );
        assert_eq!(list[2].thread, Some(t));
        // The trust rule: a guest answers nothing, a trusted person no approval.
        assert!(ask_answer(&s, &hub, &qid, &json!({"pick": "Team"}), Who::Guest).is_err());
        assert!(ask_answer(&s, &hub, &ap, &json!({"decision": "allow"}), Who::Trusted).is_err());
        assert_eq!(
            waiting(&s, &hub).unwrap().len(),
            3,
            "a refusal answers nothing"
        );
        // What a window is told of the two cards, and a pick that is not on one.
        let cards = s.card_asks().unwrap();
        let of = |n: usize| {
            (
                cards[n]["item"]["id"].clone(),
                cards[n]["fields"][0].clone(),
            )
        };
        let pick = json!({"id": "pick", "label": "A question", "type": "pick", "options": ["Pro", "Team"]});
        let toggle = json!({"id": "now", "label": "Ship today?", "type": "toggle"});
        assert_eq!([of(0), of(1)], [(json!(qid), pick), (json!(fid), toggle)]);
        for wrong in [
            json!({"pick": "Enterprise"}),
            json!({"answers": {"pick": "Enterprise"}}),
        ] {
            assert!(ask_answer(&s, &hub, &qid, &wrong, Who::Owner).is_err());
        }
        assert!(ask_answer(&s, &hub, &fid, &json!({"pick": "x"}), Who::Owner).is_err());
        assert_eq!(waiting(&s, &hub).unwrap().len(), 3);
        ask_answer(
            &s,
            &hub,
            &qid,
            &json!({"answers": {"pick": "Team"}}),
            Who::Trusted,
        )
        .unwrap();
        ask_answer(
            &s,
            &hub,
            &fid,
            &json!({"answers": {"now": true}}),
            Who::Owner,
        )
        .unwrap();
        ask_answer(&s, &hub, &ap, &json!({"decision": "deny"}), Who::Owner).unwrap();
        assert_eq!(call.await.unwrap(), Decision::Deny);
        assert_eq!(s.card_answer_of(t, q).unwrap().as_deref(), Some("Team"));
        assert!(waiting(&s, &hub).unwrap().is_empty(), "everything answered");
        assert!(
            ask_answer(&s, &hub, &qid, &json!({"pick": "Pro"}), Who::Owner).is_err(),
            "answered once"
        );
    }

    /// `home` reads them each time: no message that is not a card is looked at.
    #[test]
    fn open_cards_are_found_by_their_index() {
        let s = crate::Store::memory_db().unwrap();
        let mut plan = (s.conn.prepare(&format!("EXPLAIN QUERY PLAN {OPEN_CARDS}"))).unwrap();
        let plan = plan.query_map([], |r| r.get::<_, String>(3)).unwrap();
        let plan: Vec<String> = plan.map(Result::unwrap).collect();
        assert!(plan[0].contains("messages_cards"), "{plan:?}");
        assert!(
            plan.iter()
                .any(|p| p.contains("messages_thread_card_answer")),
            "{plan:?}"
        );
    }

    #[test]
    fn the_trust_rule() {
        for (who, kinds) in [
            (Who::Owner, [true, true, true]),
            (Who::Trusted, [true, true, false]),
            (Who::Guest, [false, false, false]),
        ] {
            let got: Vec<bool> = ["question", "form", "approval"]
                .iter()
                .map(|k| may_answer(who, k))
                .collect();
            assert_eq!(got, kinds, "{who:?}");
        }
    }

    /// #1051: a connector call's scope reads as the app stamped it; one that is missing or not one of ours is a send,
    /// never a read.
    #[test]
    fn a_connector_calls_missing_or_unknown_scope_is_a_send() {
        use crate::connectors::Scope;
        assert_eq!(connector_scope(&json!({ "scope": "read" })), Scope::Read);
        assert_eq!(connector_scope(&json!({ "scope": "draft" })), Scope::Draft);
        for odd in [
            json!({}),
            json!({ "scope": "everything" }),
            json!({ "scope": 1 }),
        ] {
            assert_eq!(connector_scope(&odd), Scope::Send, "{odd}");
        }
    }
}
