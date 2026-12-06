//! Tool search for a connector with a long tool list (system design slice 9). Every tool's card costs the model tokens
//! in every turn, whether or not the turn uses the connector. A list over [`DEFER_OVER_BYTES`] is replaced by two tools:
//! one finds the cards a task needs, one calls a tool by its name. The call that reaches the connector's gate is the
//! real one ([`real_call`]), so its scope, its approval and its log are what they were.
use serde_json::{json, Value};
use std::collections::HashMap;

/// The tool that finds cards; answered by the wrapper, never sent to the server.
pub const FIND: &str = "find_tools";
/// The tool that calls a found tool by name.
pub const USE: &str = "use_tool";
/// A tools/list over this many bytes (16 KiB, about 4,096 tokens) is deferred, for an agent that does not search on
/// its own. Keeps a single medium-to-large connector (~20 KB+ / ~5k+ tokens) from bloating every turn's prompt while
/// small connectors (<= 16 KiB) stay listed directly.
pub const DEFER_OVER_BYTES: usize = 16_384;

/// Whether `agent`'s CLI already hides a long MCP list behind its own search (Claude Code does): Nova's on top of it
/// only adds turns (measured as above: 139,000 tokens a task with the list, 181,000 with Nova's search).
pub fn searches_itself(agent: &str) -> bool {
    agent == "claude"
}
/// Most cards one search returns.
pub const FOUND_MAX: usize = 8;

fn name(t: &Value) -> &str {
    t.get("name").and_then(Value::as_str).unwrap_or_default()
}

/// The two tools an agent sees in place of `tools`. `None` for a list of `over` bytes or fewer, and for one that has a
/// tool of either name already: nothing of such a server is hidden.
pub fn deferred(connector: &str, tools: &[Value], over: usize) -> Option<Vec<Value>> {
    let bytes: usize = tools.iter().map(|t| t.to_string().len()).sum();
    if bytes <= over || tools.iter().any(|t| [FIND, USE].contains(&name(t))) {
        return None;
    }
    let names: Vec<&str> = tools.iter().map(name).collect();
    Some(cards(connector, &names))
}

/// Most tool names included in [`FIND`]'s description preview, and the byte cap on that preview, so the card stays
/// O(1) even on a connector with hundreds or thousands of tools.
const CARD_SAMPLE_MAX: usize = 8;
const CARD_SAMPLE_BYTES: usize = 200;

fn name_preview(names: &[&str]) -> String {
    let mut shown = Vec::new();
    let mut used = 0usize;
    for &n in names.iter().take(CARD_SAMPLE_MAX) {
        let sep = if shown.is_empty() { 0 } else { 2 };
        if used + sep + n.len() > CARD_SAMPLE_BYTES {
            break;
        }
        used += sep + n.len();
        shown.push(n);
    }
    let more = names.len().saturating_sub(shown.len());
    match (shown.is_empty(), more) {
        (true, _) => String::new(),
        (false, 0) => format!(" Tools: {}.", shown.join(", ")),
        (false, m) => format!(" Sample: {} (+{m} more).", shown.join(", ")),
    }
}

/// The two tools' cards for a connector whose tools have these names: what an agent is sent for a deferred list.
pub fn cards(connector: &str, names: &[&str]) -> Vec<Value> {
    let preview = name_preview(names);
    let find = format!(
        "{connector} has {} tools, too many to list in full. Describe what you need to get matching schemas, then \
         call one with {USE}.{preview}",
        names.len(),
    );
    let call = format!(
        "Call one of {connector}'s tools by the name {FIND} gave, with arguments that fit its input schema."
    );
    let text = |d: &str| json!({ "type": "string", "description": d });
    vec![
        json!({ "name": FIND, "description": find, "annotations": { "readOnlyHint": true },
            "inputSchema": { "type": "object", "required": ["query"],
                "properties": { "query": text("What you want to do, in a few words") } } }),
        json!({ "name": USE, "description": call,
            "inputSchema": { "type": "object", "required": ["name"],
                "properties": { "name": text("The tool's name"), "arguments": { "type": "object" } } } }),
    ]
}

/// A `tools/call` of [`USE`] made the call it stands for: `params` then names the real tool and carries its arguments.
/// Whether it was one. A call with no tool name inside is left as it is, and the server answers it has no such tool.
pub fn real_call(params: &mut Value) -> bool {
    let inner = match params.get("name").and_then(Value::as_str) {
        Some(USE) => params.get("arguments").cloned().unwrap_or_default(),
        _ => return false,
    };
    let Some(tool) = inner.get("name").and_then(Value::as_str) else {
        return false;
    };
    let arguments = inner.get("arguments").filter(|a| a.is_object()).cloned();
    params["name"] = json!(tool);
    params["arguments"] = arguments.unwrap_or_else(|| json!({}));
    true
}

/// A text's words: lower case, split at anything that is not a letter or digit and where a lower-case letter meets an
/// upper-case one (`createIssue`), a plural `s` dropped from a word of four letters or more.
fn words(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut was_lower = false;
    for c in text.chars() {
        if !c.is_alphanumeric() || (was_lower && c.is_uppercase()) {
            out.push(String::new());
        }
        if c.is_alphanumeric() {
            out.last_mut().unwrap().extend(c.to_lowercase());
        }
        was_lower = c.is_lowercase();
    }
    let single = |w: String| match w.strip_suffix('s') {
        Some(stem) if w.len() >= 4 && !stem.ends_with('s') => stem.to_string(),
        _ => w,
    };
    out.into_iter()
        .filter(|w| !w.is_empty())
        .map(single)
        .collect()
}

/// A card's words: its name three times over (a name match counts most), its description, its parameters' names.
fn card_words(t: &Value) -> Vec<String> {
    let description = t.get("description").and_then(Value::as_str);
    let params = t
        .pointer("/inputSchema/properties")
        .and_then(Value::as_object);
    let params: Vec<&str> = params
        .map(|p| p.keys().map(String::as_str).collect())
        .unwrap_or_default();
    let name = name(t);
    words(
        &[
            name,
            name,
            name,
            description.unwrap_or_default(),
            &params.join(" "),
        ]
        .join(" "),
    )
}

/// The tools that fit `query`, best first, as indexes into `tools`: BM25 over [`card_words`], at most [`FOUND_MAX`],
/// none that shares no word with the query. Equal scores keep the list's order.
pub fn rank(tools: &[Value], query: &str) -> Vec<usize> {
    let docs: Vec<Vec<String>> = tools.iter().map(card_words).collect();
    let mean = docs.iter().map(Vec::len).sum::<usize>() as f64 / docs.len().max(1) as f64;
    let mut asked = words(query);
    asked.sort();
    asked.dedup();
    let mut scored: Vec<(f64, usize)> = vec![];
    for (i, doc) in docs.iter().enumerate() {
        let mut counts: HashMap<&str, f64> = HashMap::new();
        for w in doc {
            *counts.entry(w).or_default() += 1.0;
        }
        let score: f64 = asked
            .iter()
            .filter_map(|w| counts.get(w.as_str()).map(|tf| (w, tf)))
            .map(|(w, tf)| {
                let with = docs.iter().filter(|d| d.contains(w)).count() as f64;
                let idf = (1.0 + (docs.len() as f64 - with + 0.5) / (with + 0.5)).ln();
                idf * tf * 2.2 / (tf + 1.2 * (0.25 + 0.75 * doc.len() as f64 / mean))
            })
            .sum();
        if score > 0.0 {
            scored.push((score, i));
        }
    }
    crate::sort::by(&mut scored, &|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(FOUND_MAX).map(|(_, i)| i).collect()
}

/// What [`FIND`] answers, as a `tools/call` result: the cards that fit, whole, or every name when none does.
pub fn find(tools: &[Value], query: &str) -> Value {
    let found: Vec<&Value> = rank(tools, query).into_iter().map(|i| &tools[i]).collect();
    let text = match found.is_empty() {
        true => format!(
            "No tool fits that. Every name: {}",
            tools.iter().map(name).collect::<Vec<_>>().join(", ")
        ),
        false => json!(found).to_string(),
    };
    json!({ "content": [{ "type": "text", "text": text }] })
}

/// One connector's hidden list, kept by its wrapper for the run. The default hides nothing.
#[derive(Default)]
pub struct Deferral {
    over: Option<usize>,
    hidden: Option<Vec<Value>>,
}

impl Deferral {
    /// A wrapper that hides a whole list of more than `over` bytes; `None` hides nothing.
    pub fn over(over: Option<usize>) -> Self {
        Deferral { over, hidden: None }
    }

    /// A message from the agent, while a list is hidden: a [`FIND`] call is answered here (`Some`, the reply), and a
    /// [`USE`] call becomes the real call in place, for the gate to judge.
    pub fn from_agent(&self, v: &mut Value) -> Option<Value> {
        let tools = self
            .hidden
            .as_ref()
            .filter(|_| v["method"] == "tools/call")?;
        if v["params"]["name"] != FIND || v.get("id").is_none() {
            real_call(&mut v["params"]);
            return None;
        }
        let query = v["params"]["arguments"]["query"].as_str();
        Some(
            json!({ "jsonrpc": "2.0", "id": v["id"], "result": find(tools, query.unwrap_or_default()) }),
        )
    }

    /// A message for the agent as the wrapper sends it: a whole tools/list reply over the size is kept here and goes
    /// on as the two tools ([`deferred`]). A list that comes in pages is shown as it is.
    pub fn to_agent(&mut self, out: String, connector: &str) -> String {
        let Some(over) = self.over.filter(|_| out.contains("\"tools\"")) else {
            return out;
        };
        let Ok(mut v) = crate::json_from_str::<Value>(&out) else {
            return out;
        };
        let paged = v["result"].get("nextCursor").is_some_and(|c| !c.is_null());
        let Some(tools) = v.pointer_mut("/result/tools").and_then(Value::as_array_mut) else {
            return out;
        };
        self.hidden = None;
        match deferred(connector, tools, over).filter(|_| !paged) {
            Some(two) => self.hidden = Some(std::mem::replace(tools, two)),
            None => return out,
        }
        v.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A connector's list the size and shape of a real issue tracker's: 8 things, 6 things to do with each.
    fn tracker() -> Vec<Value> {
        let things = [
            "issue",
            "project",
            "comment",
            "label",
            "cycle",
            "document",
            "team",
            "attachment",
        ];
        let does = [
            (
                "list",
                "List the {}s the person can see, newest first, with paging",
            ),
            ("get", "Get one {} by its id, with every field"),
            ("create", "Create a new {} and return it"),
            ("update", "Update the fields of an existing {}"),
            (
                "archive",
                "Archive a {} so it leaves the default views; it can be restored",
            ),
            ("search", "Search {}s by text, state and owner"),
        ];
        let field = |d: &str| json!({ "type": "string", "description": d });
        let mut tools = vec![];
        for thing in things {
            for (verb, what) in does {
                tools.push(json!({
                    "name": format!("{verb}_{thing}"),
                    "description": what.replace("{}", thing),
                    "inputSchema": { "type": "object", "required": ["id"], "properties": {
                        "id": field("The identifier, a UUID or the short key shown in the app"),
                        "teamId": field("The team it belongs to; defaults to the person's first team"),
                        "limit": { "type": "integer", "description": "How many to return, 50 at most" },
                        "includeArchived": { "type": "boolean", "description": "Also return archived ones" },
                    } },
                }));
            }
        }
        tools
    }

    #[test]
    fn a_long_list_becomes_two_tools_at_a_fraction_of_its_size_and_a_short_one_stays() {
        let tools = tracker();
        let before = json!(tools).to_string().len();
        let over = 12_000;
        let two = deferred("Tracker", &tools, over).expect("deferred");
        let after = json!(two).to_string().len();
        println!(
            "tools/list bytes: {before} listed whole, {after} deferred ({} tools)",
            tools.len()
        );
        assert_eq!((tools.len(), two.len()), (48, 2));
        assert!(before > over && after * 8 < before, "{before} {after}");
        assert_eq!([name(&two[0]), name(&two[1])], [FIND, USE]);
        let says = two[0]["description"].as_str().unwrap();
        // Changed contract (perf/mcp-tool-bytes-and-deferral): find_tools keeps a bounded O(1) preview instead of
        // listing every tool name linearly, and DEFER_OVER_BYTES moved from 128 KB to 16 KiB so the 26.6 KB tracker
        // list is now deferred by default.
        assert!(
            says.contains("48 tools") && says.contains("+40 more") && says.len() <= 512,
            "bounded preview: {says}"
        );
        assert_eq!(
            deferred("Tracker", &tools[..6], over),
            None,
            "a short list is shown whole"
        );
        // A server with a tool of either name keeps its whole list: its own tool is never shadowed.
        for taken in [FIND, USE] {
            let mut own = tools.clone();
            own[0]["name"] = json!(taken);
            assert_eq!(deferred("Tracker", &own, over), None, "{taken}");
        }
        assert!(
            deferred("Tracker", &tools, DEFER_OVER_BYTES).is_some(),
            "26.6 KB tracker list is over the 16 KiB deferral threshold"
        );
        let list = json!({"jsonrpc": "2.0", "id": 1, "result": {"tools": tools}}).to_string();
        let off = Deferral::default().to_agent(list.clone(), "Tracker");
        assert_eq!(off, list, "a wrapper told no size sends the list whole");
        let on = Deferral::over(Some(over)).to_agent(list.clone(), "Tracker");
        assert!(
            on.len() * 8 < list.len(),
            "control: the same list with a size is hidden"
        );
        for agent in ["claude", "codex", "gemini", "grok"] {
            assert_eq!(searches_itself(agent), agent == "claude");
        }
    }

    #[test]
    fn every_tool_is_found_first_by_its_own_name_and_a_task_finds_the_tools_that_fit() {
        let tools = tracker();
        for (i, t) in tools.iter().enumerate() {
            for asked in [name(t).replace('_', " "), name(t).to_string()] {
                assert_eq!(rank(&tools, &asked).first(), Some(&i), "{asked}");
            }
        }
        let first = |q: &str| name(&tools[rank(&tools, q)[0]]).to_string();
        assert_eq!(first("make a new issue for this bug"), "create_issue");
        assert_eq!(first("searchIssues by text"), "search_issue");
        assert_eq!(first("restore? archive the old cycle"), "archive_cycle");
        assert_eq!(first("list every label"), "list_label");
        // Words alone are matched: a question that names the thing and not the deed finds the thing's tools.
        let labels = rank(&tools, "what labels are there");
        assert!(labels.len() == 6 && labels.iter().all(|i| name(&tools[*i]).ends_with("label")));
        let found = rank(&tools, "comments");
        assert_eq!(found.len(), 6, "the six comment tools and nothing else");
        assert!(found.iter().all(|i| name(&tools[*i]).ends_with("comment")));
        assert_eq!(rank(&tools, "issue project team").len(), FOUND_MAX);
        assert!(rank(&tools, "weather in Paris").is_empty());
        assert!(rank(&tools, "").is_empty() && rank(&[], "issue").is_empty());
    }

    #[test]
    fn find_answers_whole_cards_or_every_name() {
        let tools = tracker();
        let text = |q: &str| {
            find(&tools, q)["content"][0]["text"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let cards: Vec<Value> = crate::json_from_str(&text("create a document")).unwrap();
        assert_eq!(
            cards[0],
            tools
                .iter()
                .find(|t| name(t) == "create_document")
                .unwrap()
                .clone()
        );
        assert!(cards.len() <= FOUND_MAX);
        let none = text("weather in Paris");
        assert!(
            none.starts_with("No tool fits that.") && none.contains("archive_team"),
            "{none}"
        );
    }

    #[test]
    fn a_use_tool_call_becomes_the_real_call_and_nothing_else_is_touched() {
        let mut p = json!({ "name": USE, "arguments": { "name": "create_issue", "arguments": { "title": "x" } } });
        assert!(real_call(&mut p));
        assert_eq!(
            p,
            json!({ "name": "create_issue", "arguments": { "title": "x" } })
        );
        for arguments in [json!(null), json!("{}"), json!([1])] {
            let mut p = json!({ "name": USE, "arguments": { "name": "list_issue", "arguments": arguments } });
            assert!(real_call(&mut p));
            assert_eq!(p, json!({ "name": "list_issue", "arguments": {} }));
        }
        // One step only: a use_tool inside a use_tool reaches the server under that name, which it does not have.
        let mut twice =
            json!({ "name": USE, "arguments": { "name": USE, "arguments": { "name": "x" } } });
        assert!(real_call(&mut twice));
        assert_eq!(twice["name"], USE);
        for mut other in [
            json!({ "name": "create_issue", "arguments": { "name": "y" } }),
            json!({ "name": USE }),
            json!({ "name": USE, "arguments": { "name": 7 } }),
            json!({ "name": FIND, "arguments": { "query": "q" } }),
        ] {
            let was = other.clone();
            assert!(!real_call(&mut other));
            assert_eq!(other, was);
        }
    }

    #[test]
    fn a_20kb_list_is_deferred_while_a_16kb_list_is_not_and_find_description_stays_bounded() {
        let make_tools = |count: usize, desc_pad: usize| -> Vec<Value> {
            let pad = "x".repeat(desc_pad);
            (0..count)
                .map(|i| {
                    json!({
                        "name": format!("connector_action_{i}"),
                        "description": format!("Action {i} {pad}"),
                        "inputSchema": { "type": "object" }
                    })
                })
                .collect()
        };
        // ~20 KB (~5k tokens) connector list must be deferred under DEFER_OVER_BYTES.
        let medium = make_tools(40, 420);
        let medium_bytes: usize = medium.iter().map(|t| t.to_string().len()).sum();
        assert!(
            (19_000..=22_000).contains(&medium_bytes),
            "medium list size {medium_bytes}"
        );
        assert!(
            deferred("BigSaaS", &medium, DEFER_OVER_BYTES).is_some(),
            "a {medium_bytes}-byte list should be deferred (DEFER_OVER_BYTES={DEFER_OVER_BYTES})"
        );

        // <= 16 KB list (matching the 200-tool ~15.8 KB fake-mcp case) must stay listed whole.
        let small: Vec<Value> = (0..200)
            .map(|i| {
                json!({
                    "name": format!("tool_{i}"),
                    "description": format!("Fake tool {i}"),
                    "inputSchema": { "type": "object" }
                })
            })
            .collect();
        let small_bytes: usize = small.iter().map(|t| t.to_string().len()).sum();
        assert!(small_bytes <= 16_384, "small list size {small_bytes}");
        assert_eq!(
            deferred("SmallSaaS", &small, DEFER_OVER_BYTES),
            None,
            "a {small_bytes}-byte list should not be deferred"
        );

        // find_tools description must stay O(1) bounded even for 500 or 5,000 tools.
        let names_500: Vec<String> = (0..500).map(|i| format!("service_endpoint_{i}")).collect();
        let refs_500: Vec<&str> = names_500.iter().map(String::as_str).collect();
        let desc_500 = cards("Mega", &refs_500)[0]["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            desc_500.len() <= 512,
            "find_tools description grew to {} bytes for 500 tools: {desc_500}",
            desc_500.len()
        );
        assert!(
            desc_500.contains("500 tools"),
            "missing tool count: {desc_500}"
        );

        let names_5000: Vec<String> = (0..5000).map(|i| format!("service_endpoint_{i}")).collect();
        let refs_5000: Vec<&str> = names_5000.iter().map(String::as_str).collect();
        let desc_5000 = cards("Mega", &refs_5000)[0]["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            desc_5000.len() <= 512,
            "find_tools description grew to {} bytes for 5000 tools: {desc_5000}",
            desc_5000.len()
        );
        assert!(
            desc_5000.len().abs_diff(desc_500.len()) <= 16,
            "description should be O(1), not linear: 500={} B, 5000={} B",
            desc_500.len(),
            desc_5000.len()
        );
    }
}
