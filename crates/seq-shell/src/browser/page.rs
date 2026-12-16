//! What the browser tools do to one page, in CDP calls on its session: the page's target, whichever browser it is in
//! (one the app started, or one it attached to). Nothing is written into the page: the snapshot is the browser's own
//! accessibility tree, frame by frame (a frame from another site through the session it was auto-attached on), and a
//! ref names a DOM node by its `backendNodeId`, answering only while it is in the last snapshot.
use super::cdp::{wait_event, Cdp};
use seq_mcp::browser::{Element, ElementKind, Page, Step, Target, STALE_REF};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// The viewport every page is given, so a screenshot is the same size each time.
pub const VIEWPORT: (u32, u32) = (1280, 800);
/// The widest screenshot, in pixels.
pub const SHOT_WIDTH: f64 = 1280.0;
/// The largest snapshot, in bytes.
pub const MAX_TREE: usize = 20_000;

/// Run `js` in the page and give back its value (an exception is the error text).
pub async fn eval(cdp: &Cdp, sid: &str, js: &str) -> Result<Value, String> {
    let r = cdp
        .call(
            Some(sid),
            "Runtime.evaluate",
            json!({"expression": js, "returnByValue": true, "awaitPromise": true}),
        )
        .await?;
    if let Some(x) = r.get("exceptionDetails") {
        let t = x["exception"]["description"]
            .as_str()
            .or(x["text"].as_str())
            .unwrap_or("the page script failed");
        return Err(t.lines().next().unwrap_or(t).to_string());
    }
    let v = &r["result"];
    Ok(match v.get("value") {
        Some(v) => v.clone(),
        None => v["unserializableValue"]
            .as_str()
            .or(v["description"].as_str())
            .map_or(Value::Null, Value::from),
    })
}

/// A new blank page in its own tab: the target id and the session to drive it with. Frames from another site are
/// attached as they come, so the snapshot can reach into them.
pub async fn open_tab(cdp: &Cdp) -> Result<(String, String), String> {
    let t = cdp
        .call(None, "Target.createTarget", json!({"url": "about:blank"}))
        .await?;
    let target = t["targetId"]
        .as_str()
        .ok_or("the browser made no page")?
        .to_string();
    let s = cdp
        .call(
            None,
            "Target.attachToTarget",
            json!({"targetId": target, "flatten": true}),
        )
        .await?;
    let sid = s["sessionId"]
        .as_str()
        .ok_or("the browser would not attach")?
        .to_string();
    cdp.call(Some(&sid), "Page.enable", json!({})).await?;
    let _ = cdp
        .call(
            Some(&sid),
            "Target.setAutoAttach",
            json!({"autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true}),
        )
        .await;
    let _ = cdp
        .call(
            Some(&sid),
            "Emulation.setDeviceMetricsOverride",
            json!({"width": VIEWPORT.0, "height": VIEWPORT.1, "deviceScaleFactor": 1, "mobile": false}),
        )
        .await;
    Ok((target, sid))
}

/// The tab's current entry in the browser's own history (`Page.getNavigationHistory`). An entry with no address fails:
/// only a page the browser names `about:blank` is blank.
fn current(history: &Value) -> Result<Page, String> {
    let entry = history["currentIndex"]
        .as_u64()
        .and_then(|i| history["entries"].get(i as usize))
        .ok_or("the browser could not say where the page is")?;
    let url = entry["url"]
        .as_str()
        .filter(|u| !u.is_empty())
        .ok_or("the browser could not say where the page is")?;
    Ok(Page {
        url: url.into(),
        title: entry["title"].as_str().unwrap_or_default().into(),
    })
}

/// Where the page is and its title, from the browser's record of the tab and never from the page's own scripts, which
/// can make `location` or `JSON.stringify` say anything.
pub async fn info(cdp: &Cdp, sid: &str) -> Result<Page, String> {
    current(
        &cdp.call(Some(sid), "Page.getNavigationHistory", json!({}))
            .await?,
    )
}

pub async fn navigate(cdp: &Cdp, sid: &str, url: &str) -> Result<Page, String> {
    let mut rx = cdp.subscribe();
    let r = cdp
        .call(Some(sid), "Page.navigate", json!({"url": url}))
        .await?;
    if let Some(e) = r["errorText"].as_str().filter(|e| !e.is_empty()) {
        return Err(format!("could not open {url}: {e}"));
    }
    wait_event(&mut rx, sid, "Page.loadEventFired", Duration::from_secs(15)).await;
    info(cdp, sid).await
}

pub async fn reload(cdp: &Cdp, sid: &str) -> Result<Page, String> {
    let mut rx = cdp.subscribe();
    cdp.call(Some(sid), "Page.reload", json!({})).await?;
    wait_event(&mut rx, sid, "Page.loadEventFired", Duration::from_secs(15)).await;
    info(cdp, sid).await
}

/// Where Back would go: the address of the entry before the current one in the tab's own history.
pub async fn previous(cdp: &Cdp, sid: &str) -> Result<Option<String>, String> {
    let h = cdp
        .call(Some(sid), "Page.getNavigationHistory", json!({}))
        .await?;
    let i = h["currentIndex"].as_u64().unwrap_or(0) as usize;
    Ok((i > 0)
        .then(|| h["entries"][i - 1]["url"].as_str().map(String::from))
        .flatten())
}

pub async fn back(cdp: &Cdp, sid: &str) -> Result<Page, String> {
    let h = cdp
        .call(Some(sid), "Page.getNavigationHistory", json!({}))
        .await?;
    let i = h["currentIndex"].as_i64().unwrap_or(0);
    let entry = (i > 0)
        .then(|| h["entries"][(i - 1) as usize]["id"].as_i64())
        .flatten()
        .ok_or("there is no earlier page to go back to")?;
    let mut rx = cdp.subscribe();
    cdp.call(
        Some(sid),
        "Page.navigateToHistoryEntry",
        json!({"entryId": entry}),
    )
    .await?;
    wait_event(&mut rx, sid, "Page.loadEventFired", Duration::from_secs(8)).await;
    info(cdp, sid).await
}

/// Where a ref points: the session of the frame's process, the node, and for a node in a frame from another site, the
/// page's session and that frame's id, which its position is measured from.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub sid: String,
    pub backend: i64,
    pub owner: Option<(String, String)>,
}

/// A tab's refs. A node keeps its number from one snapshot to the next while it lives; only the nodes of the last
/// snapshot answer, so a ref from before a navigation (a new document, new nodes) is stale.
#[derive(Debug, Default)]
pub struct Refs {
    next: u32,
    ids: HashMap<(String, i64), u32>,
    live: HashMap<String, Node>,
}

impl Refs {
    fn name(&mut self, node: Node) -> String {
        let key = (node.sid.clone(), node.backend);
        let n = match self.ids.get(&key) {
            Some(n) => *n,
            None => {
                self.next += 1;
                self.ids.insert(key, self.next);
                self.next
            }
        };
        let r = format!("e{n}");
        self.live.insert(r.clone(), node);
        r
    }

    pub fn get(&self, r: &str) -> Result<Node, String> {
        self.live
            .get(r.trim())
            .cloned()
            .ok_or_else(|| format!("ref {r} {STALE_REF}"))
    }
}

/// One frame's accessibility tree, from the session of the process it runs in.
#[derive(Debug, Clone)]
pub struct Tree {
    pub sid: String,
    pub owner: Option<(String, String)>,
    pub nodes: Vec<Value>,
}

/// What the page can be clicked or typed on: each gets a ref.
const INTERACTIVE: &[&str] = &[
    "link",
    "button",
    "textbox",
    "searchbox",
    "combobox",
    "listbox",
    "option",
    "checkbox",
    "radio",
    "switch",
    "slider",
    "spinbutton",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "tab",
    "treeitem",
    "DisclosureTriangle",
    "PopUpButton",
    "ToggleButton",
];
/// Roles that never take a line of their own, named or not (their name repeats their text, or they only hold others).
const SILENT: &[&str] = &[
    "generic",
    "none",
    "presentation",
    "StaticText",
    "InlineTextBox",
    "LineBreak",
    "RootWebArea",
    "paragraph",
    "LabelText",
    "ListMarker",
    "MenuListPopup",
    "listitem",
    "row",
    "cell",
    "gridcell",
    "rowgroup",
    "columnheader",
    "rowheader",
    "Section",
    "time",
    "strong",
    "emphasis",
    "code",
    "mark",
    "Abbr",
    "subscript",
    "superscript",
    "deletion",
    "insertion",
    "blockquote",
    "caption",
    "figure",
    "term",
    "definition",
];
/// Roles whose value is what the person typed or chose.
const VALUED: &[&str] = &["textbox", "searchbox", "combobox", "spinbutton", "slider"];

fn role_word(role: &str) -> &str {
    match role {
        "Iframe" => "iframe",
        "StaticText" => "text",
        "DisclosureTriangle" | "PopUpButton" | "ToggleButton" => "button",
        r => r,
    }
}

/// `s` on one line, at most `max` characters, quotes escaped.
fn clean(s: &str, max: usize) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = one.chars().take(max).collect();
    if one.chars().count() > max {
        out.push_str("...");
    }
    out.replace('"', "\\\"")
}

fn on(v: Option<&Value>) -> Option<&'static str> {
    match v {
        Some(Value::Bool(true)) => Some(""),
        Some(Value::String(s)) if s == "true" => Some(""),
        Some(Value::String(s)) if s == "mixed" => Some("=mixed"),
        _ => None,
    }
}

/// Lays the trees out as lines, frames under the element that holds them, and names the refs.
struct Layout<'a> {
    trees: &'a [Tree],
    index: Vec<HashMap<&'a str, &'a Value>>,
    /// (session, backend id of a frame's element) -> the tree of that frame.
    owners: &'a HashMap<(String, i64), usize>,
    passwords: &'a HashSet<(String, i64)>,
    refs: &'a mut Refs,
    text: bool,
    out: String,
    full: bool,
}

impl Layout<'_> {
    fn push(&mut self, line: String) {
        if self.full || self.out.len() + line.len() + 1 > MAX_TREE {
            self.full = true;
            return;
        }
        self.out.push_str(&line);
        self.out.push('\n');
    }

    fn walk(&mut self, t: usize, id: &str, depth: usize, above: &str, popup: bool) {
        if self.full || depth > 120 {
            return;
        }
        let Some(n) = self.index[t].get(id).copied() else {
            return;
        };
        let tree = &self.trees[t];
        let role = n["role"]["value"].as_str().unwrap_or_default();
        let name_raw = n["name"]["value"].as_str().unwrap_or_default();
        let props = n["properties"].as_array().cloned().unwrap_or_default();
        let prop = |k: &str| {
            props
                .iter()
                .find(|p| p["name"] == k)
                .map(|p| p["value"]["value"].clone())
        };
        let backend = n["backendDOMNodeId"].as_i64();
        let frame = backend.and_then(|b| self.owners.get(&(tree.sid.clone(), b)).copied());
        let ignored = n["ignored"].as_bool().unwrap_or(false);
        let interactive = INTERACTIVE.contains(&role);
        let words = if role == "StaticText" { 1000 } else { 100 };
        let name = clean(name_raw, words);
        let shown = !ignored
            && (interactive
                || frame.is_some()
                || role == "Iframe"
                || (!name.is_empty() && !SILENT.contains(&role))
                || (self.text
                    && role == "StaticText"
                    && !name.is_empty()
                    && !above.contains(name_raw.trim())
                    && prop("editable").is_none()));
        if shown {
            let mut line = format!("{}- {}", "  ".repeat(depth), role_word(role));
            if !name.is_empty() {
                line.push_str(&format!(" \"{name}\""));
            }
            if let (true, false, Some(b)) = (interactive, popup, backend) {
                let r = self.refs.name(Node {
                    sid: tree.sid.clone(),
                    backend: b,
                    owner: tree.owner.clone(),
                });
                line.push_str(&format!(" [ref={r}]"));
            }
            if role == "heading" {
                if let Some(l) = prop("level").filter(|l| !l.is_null()) {
                    line.push_str(&format!(" [level={l}]"));
                }
            }
            for k in ["checked", "pressed", "selected", "expanded", "disabled"] {
                if let Some(v) = on(prop(k).as_ref()) {
                    line.push_str(&format!(" [{k}{v}]"));
                }
            }
            if VALUED.contains(&role) {
                if backend.is_some_and(|b| self.passwords.contains(&(tree.sid.clone(), b))) {
                    line.push_str(" [password]");
                } else {
                    let v = match &n["value"]["value"] {
                        Value::String(s) => s.clone(),
                        Value::Null => String::new(),
                        v => v.to_string(),
                    };
                    if !v.is_empty() {
                        line.push_str(&format!(" = \"{}\"", clean(&v, 200)));
                    }
                }
            }
            if role == "link" {
                if let Some(u) = prop("url").and_then(|u| u.as_str().map(String::from)) {
                    line.push_str(&format!(" -> {}", clean(&u, 300)));
                }
            }
            self.push(line);
        }
        let (depth, above) = if shown {
            (depth + 1, name_raw)
        } else {
            (depth, above)
        };
        if let Some(f) = frame {
            if let Some(root) = self.trees[f].nodes.first() {
                for c in root["childIds"].as_array().into_iter().flatten() {
                    self.walk(f, c.as_str().unwrap_or_default(), depth, above, false);
                }
            }
        }
        let popup = popup || role == "MenuListPopup";
        for c in n["childIds"].as_array().into_iter().flatten() {
            self.walk(t, c.as_str().unwrap_or_default(), depth, above, popup);
        }
    }
}

/// The trees as the snapshot's lines (the first tree is the page's own frame), capped at [`MAX_TREE`]. The refs of
/// earlier snapshots stop answering.
pub fn render(
    trees: &[Tree],
    owners: &HashMap<(String, i64), usize>,
    passwords: &HashSet<(String, i64)>,
    refs: &mut Refs,
    text: bool,
) -> String {
    refs.live.clear();
    let index = trees
        .iter()
        .map(|t| {
            t.nodes
                .iter()
                .filter_map(|n| n["nodeId"].as_str().map(|id| (id, n)))
                .collect()
        })
        .collect();
    let mut l = Layout {
        trees,
        index,
        owners,
        passwords,
        refs,
        text,
        out: String::new(),
        full: false,
    };
    if let Some(root) = trees.first().and_then(|t| t.nodes.first()) {
        let id = root["nodeId"].as_str().unwrap_or_default();
        l.walk(0, id, 0, "", false);
    }
    let mut out = l.out;
    if l.full {
        out.push_str("[cut at 20 KB: the page has more]\n");
    }
    if out.is_empty() {
        out = "(nothing to read, click or type on this page)\n".into();
    }
    out
}

/// Every frame of the session's own process, its main frame first.
async fn frame_ids(cdp: &Cdp, sid: &str) -> Vec<Option<String>> {
    fn walk(f: &Value, out: &mut Vec<Option<String>>) {
        out.push(f["frame"]["id"].as_str().map(String::from));
        for c in f["childFrames"].as_array().into_iter().flatten() {
            walk(c, out);
        }
    }
    let mut out = vec![];
    match cdp.call(Some(sid), "Page.getFrameTree", json!({})).await {
        Ok(t) => walk(&t["frameTree"], &mut out),
        Err(_) => out.push(None),
    }
    out
}

/// The page's accessibility tree with refs (`text`: and its visible text), one line per node: frames in this
/// process and frames from another site, each under the element that holds it.
pub async fn snapshot(
    cdp: &Cdp,
    sid: &str,
    refs: &Mutex<Refs>,
    text: bool,
) -> Result<String, String> {
    let mut sessions: Vec<(String, Option<(String, String)>)> = vec![(sid.to_string(), None)];
    sessions.extend(
        cdp.frames_of(sid)
            .into_iter()
            .map(|(frame, child)| (child, Some((sid.to_string(), frame)))),
    );
    let mut trees = vec![];
    let mut owners = HashMap::new();
    for (s, owner) in sessions {
        for (i, frame) in frame_ids(cdp, &s).await.into_iter().enumerate() {
            let params = match &frame {
                Some(f) => json!({"frameId": f}),
                None => json!({}),
            };
            let Ok(r) = cdp
                .call(Some(&s), "Accessibility.getFullAXTree", params)
                .await
            else {
                continue;
            };
            let nodes = r["nodes"].as_array().cloned().unwrap_or_default();
            // The element that holds this frame: in its own process for a frame of this process, in the page for a
            // frame from another site.
            let held_by = match (i, &owner, &frame) {
                (0, None, _) => None,
                (0, Some((page, f)), _) => Some((page.clone(), f.clone())),
                (_, _, Some(f)) => Some((s.clone(), f.clone())),
                _ => None,
            };
            if let Some((at, f)) = held_by {
                match cdp
                    .call(Some(&at), "DOM.getFrameOwner", json!({"frameId": f}))
                    .await
                {
                    Ok(o) => {
                        if let Some(b) = o["backendNodeId"].as_i64() {
                            owners.insert((at, b), trees.len());
                        }
                    }
                    Err(_) => continue,
                }
            }
            trees.push(Tree {
                sid: s.clone(),
                owner: owner.clone(),
                nodes,
            });
        }
    }
    if trees.is_empty() {
        return Err("the page has no accessibility tree yet; try again".into());
    }
    // Password fields: the type is the element's, which the tree does not carry. Only the type is read.
    let mut passwords = HashSet::new();
    for t in &trees {
        for n in t.nodes.iter().filter(|n| n["role"]["value"] == "textbox") {
            let Some(b) = n["backendDOMNodeId"].as_i64() else {
                continue;
            };
            if let Ok(d) = cdp
                .call(
                    Some(&t.sid),
                    "DOM.describeNode",
                    json!({"backendNodeId": b}),
                )
                .await
            {
                let attrs = d["node"]["attributes"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let password = attrs.chunks(2).any(|kv| {
                    kv[0] == "type"
                        && kv
                            .get(1)
                            .and_then(Value::as_str)
                            .is_some_and(|v| v.eq_ignore_ascii_case("password"))
                });
                if password {
                    passwords.insert((t.sid.clone(), b));
                }
            }
        }
    }
    let mut refs = refs.lock().unwrap();
    Ok(render(&trees, &owners, &passwords, &mut refs, text))
}

/// What a node that is gone answers.
fn gone(r: &str) -> impl Fn(String) -> String + '_ {
    move |_| format!("ref {r} {STALE_REF}")
}

/// Run `f` (a function declaration) on the node, with `args` as its arguments, and give back its value.
async fn call_on(
    cdp: &Cdp,
    node: &Node,
    r: &str,
    f: &str,
    args: Vec<Value>,
) -> Result<Value, String> {
    let o = cdp
        .call(
            Some(&node.sid),
            "DOM.resolveNode",
            json!({"backendNodeId": node.backend}),
        )
        .await
        .map_err(gone(r))?;
    let id = o["object"]["objectId"]
        .as_str()
        .ok_or_else(|| gone(r)(String::new()))?;
    let args: Vec<Value> = args.into_iter().map(|v| json!({"value": v})).collect();
    let v = cdp
        .call(
            Some(&node.sid),
            "Runtime.callFunctionOn",
            json!({"objectId": id, "functionDeclaration": f, "arguments": args, "returnByValue": true}),
        )
        .await;
    let _ = cdp
        .call(
            Some(&node.sid),
            "Runtime.releaseObject",
            json!({"objectId": id}),
        )
        .await;
    let v = v?;
    if let Some(x) = v.get("exceptionDetails") {
        return Err(x["exception"]["description"]
            .as_str()
            .unwrap_or("the page script failed")
            .lines()
            .next()
            .unwrap_or_default()
            .to_string());
    }
    Ok(v["result"]["value"].clone())
}

/// What the element is, found without touching it: the nearest link, button or field it sits in.
const INSPECT: &str = r#"function() {
  let el = this.nodeType === 1 ? this : this.parentElement;
  if (!el) return null;
  el = el.closest('a[href],button,input,select,textarea,summary,[role=button],[role=link],iframe,frame') || el;
  const tag = el.tagName.toLowerCase(), type = (el.getAttribute('type') || '').toLowerCase();
  const role = (el.getAttribute('role') || '').toLowerCase();
  const value = type === 'password' ? '' : (el.value || '');
  const label = (el.getAttribute('aria-label') || el.innerText || value || el.placeholder || el.title || '').replace(/\s+/g, ' ').trim().slice(0, 80);
  let kind = 'other';
  if (tag === 'iframe' || tag === 'frame') kind = 'frame';
  else if (tag === 'a') kind = el.hasAttribute('download') ? 'download' : 'link';
  else if (tag === 'input' && type === 'password') kind = 'password';
  else if (tag === 'input' && (type === 'submit' || type === 'image')) kind = el.form ? 'submit' : 'button';
  else if (tag === 'button') kind = (type === 'button' || type === 'reset' || !el.form) ? 'button' : 'submit';
  else if (tag === 'input' || tag === 'textarea' || tag === 'select' || el.isContentEditable) kind = 'input';
  else if (role === 'link') kind = 'link';
  else if (role === 'button' || tag === 'summary') kind = 'button';
  return { kind, href: tag === 'a' ? el.href : null, label };
}"#;

/// Select the field's text, so what is typed next replaces it.
const SELECT_ALL: &str = r#"function() {
  if (typeof this.select === 'function') { try { this.select(); } catch (e) {} }
  else if (this.isContentEditable) { const r = document.createRange(); r.selectNodeContents(this); const s = getSelection(); s.removeAllRanges(); s.addRange(r); }
}"#;

/// Choose the option whose value, label or text is `v`; the error, or empty.
const CHOOSE: &str = r#"function(v) {
  if (this.tagName !== 'SELECT') return 'that is not a list to choose from; click its options instead';
  const o = [...this.options].find(o => o.value === v || o.label.trim() === v || o.text.trim() === v);
  if (!o) return 'there is no option ' + JSON.stringify(v) + '; the options are ' + [...this.options].map(o => o.text.trim()).join(', ');
  this.value = o.value;
  this.dispatchEvent(new Event('input', { bubbles: true }));
  this.dispatchEvent(new Event('change', { bubbles: true }));
  return '';
}"#;

/// The node a target names: a ref's node, or the element at a point of the page.
async fn node_at(
    cdp: &Cdp,
    sid: &str,
    refs: &Mutex<Refs>,
    at: &Target,
) -> Result<(Node, String), String> {
    match at {
        Target::Ref(r) => {
            let node = refs.lock().unwrap().get(r)?;
            Ok((node, r.clone()))
        }
        Target::Point(x, y) => {
            let n = cdp
                .call(
                    Some(sid),
                    "DOM.getNodeForLocation",
                    json!({"x": x.round() as i64, "y": y.round() as i64, "ignorePointerEventsNone": true}),
                )
                .await
                .map_err(|e| format!("nothing is at {x},{y}: {e}"))?;
            let backend = n["backendNodeId"]
                .as_i64()
                .ok_or_else(|| format!("nothing is at {x},{y}"))?;
            Ok((
                Node {
                    sid: sid.to_string(),
                    backend,
                    owner: None,
                },
                format!("{x},{y}"),
            ))
        }
    }
}

pub async fn inspect(
    cdp: &Cdp,
    sid: &str,
    refs: &Mutex<Refs>,
    at: &Target,
) -> Result<Element, String> {
    let (node, r) = node_at(cdp, sid, refs, at).await?;
    let v = call_on(cdp, &node, &r, INSPECT, vec![]).await?;
    if v.is_null() {
        return Err(format!("ref {r} {STALE_REF}"));
    }
    Ok(Element {
        kind: match v["kind"].as_str().unwrap_or("other") {
            "link" => ElementKind::Link,
            "button" => ElementKind::Button,
            "submit" => ElementKind::Submit,
            "input" => ElementKind::Input,
            "password" => ElementKind::Password,
            "download" => ElementKind::Download,
            "frame" => ElementKind::Frame,
            _ => ElementKind::Other,
        },
        href: v["href"].as_str().map(String::from),
        label: v["label"].as_str().unwrap_or_default().into(),
    })
}

/// Where a frame from another site sits in the page: the top left of its element's content box.
async fn frame_offset(cdp: &Cdp, owner: &Option<(String, String)>) -> Result<(f64, f64), String> {
    let Some((page, frame)) = owner else {
        return Ok((0.0, 0.0));
    };
    let o = cdp
        .call(Some(page), "DOM.getFrameOwner", json!({"frameId": frame}))
        .await?;
    let b = cdp
        .call(
            Some(page),
            "DOM.getBoxModel",
            json!({"backendNodeId": o["backendNodeId"]}),
        )
        .await?;
    let c = &b["model"]["content"];
    Ok((c[0].as_f64().unwrap_or(0.0), c[1].as_f64().unwrap_or(0.0)))
}

/// The node scrolled into view, and its box in the page's viewport (left, top, right, bottom).
async fn bounds(cdp: &Cdp, node: &Node, r: &str) -> Result<(f64, f64, f64, f64), String> {
    let _ = cdp
        .call(
            Some(&node.sid),
            "DOM.scrollIntoViewIfNeeded",
            json!({"backendNodeId": node.backend}),
        )
        .await;
    let q = cdp
        .call(
            Some(&node.sid),
            "DOM.getContentQuads",
            json!({"backendNodeId": node.backend}),
        )
        .await
        .map_err(gone(r))?;
    let quad = q["quads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| {
            let p: Vec<f64> = q.as_array()?.iter().filter_map(Value::as_f64).collect();
            (p.len() == 8).then_some(p)
        })
        .find(|p| {
            let (xs, ys) = ([p[0], p[2], p[4], p[6]], [p[1], p[3], p[5], p[7]]);
            let w = xs.iter().cloned().fold(f64::MIN, f64::max)
                - xs.iter().cloned().fold(f64::MAX, f64::min);
            let h = ys.iter().cloned().fold(f64::MIN, f64::max)
                - ys.iter().cloned().fold(f64::MAX, f64::min);
            w >= 1.0 && h >= 1.0
        })
        .ok_or_else(|| {
            format!(
                "ref {r} is not shown on the page (it has no size); scroll, or take a new snapshot"
            )
        })?;
    let (ox, oy) = frame_offset(cdp, &node.owner).await?;
    let xs = [quad[0], quad[2], quad[4], quad[6]];
    let ys = [quad[1], quad[3], quad[5], quad[7]];
    let min = |v: [f64; 4]| v.iter().cloned().fold(f64::MAX, f64::min);
    let max = |v: [f64; 4]| v.iter().cloned().fold(f64::MIN, f64::max);
    Ok((min(xs) + ox, min(ys) + oy, max(xs) + ox, max(ys) + oy))
}

/// The point a step at `at` acts on, in the page's viewport.
async fn point(cdp: &Cdp, refs: &Mutex<Refs>, at: &Target) -> Result<(f64, f64), String> {
    match at {
        Target::Point(x, y) => Ok((*x, *y)),
        Target::Ref(r) => {
            let node = refs.lock().unwrap().get(r)?;
            let (l, t, rt, b) = bounds(cdp, &node, r).await?;
            Ok(((l + rt) / 2.0, (t + b) / 2.0))
        }
    }
}

/// After an input: wait for the page to finish loading when it began to navigate, and report where it is.
async fn settle(
    cdp: &Cdp,
    sid: &str,
    mut rx: tokio::sync::broadcast::Receiver<super::cdp::Event>,
) -> Result<Page, String> {
    if wait_event(
        &mut rx,
        sid,
        "Page.loadEventFired",
        Duration::from_millis(1500),
    )
    .await
    {
        // Loaded: nothing more to wait for.
    } else {
        for _ in 0..30 {
            if eval(cdp, sid, "document.readyState")
                .await
                .is_ok_and(|s| s == "complete")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    info(cdp, sid).await
}

async fn mouse(cdp: &Cdp, sid: &str, kinds: &[&str], x: f64, y: f64) -> Result<(), String> {
    for t in kinds {
        let mut params = json!({"type": t, "x": x, "y": y});
        if *t != "mouseMoved" {
            params["button"] = json!("left");
            params["clickCount"] = json!(1);
        }
        cdp.call(Some(sid), "Input.dispatchMouseEvent", params)
            .await?;
    }
    Ok(())
}

/// The key `name` as CDP sends it: (key, code, key code, text).
fn key(name: &str) -> Option<(String, String, i64, Option<String>)> {
    const NAMED: &[(&str, i64)] = &[
        ("Enter", 13),
        ("Tab", 9),
        ("Escape", 27),
        ("Backspace", 8),
        ("Delete", 46),
        ("ArrowUp", 38),
        ("ArrowDown", 40),
        ("ArrowLeft", 37),
        ("ArrowRight", 39),
        ("Home", 36),
        ("End", 35),
        ("PageUp", 33),
        ("PageDown", 34),
        ("Space", 32),
    ];
    if let Some((k, code)) = NAMED.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)) {
        let (key, text) = match *k {
            "Enter" => ("Enter", Some("\r".to_string())),
            "Space" => (" ", Some(" ".to_string())),
            k => (k, None),
        };
        return Some((key.to_string(), k.to_string(), *code, text));
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if !c.is_control() => {
            let up = c.to_ascii_uppercase();
            let code = if up.is_ascii_alphanumeric() {
                up as i64
            } else {
                0
            };
            Some((c.to_string(), String::new(), code, Some(c.to_string())))
        }
        _ => None,
    }
}

async fn press(cdp: &Cdp, sid: &str, name: &str) -> Result<(), String> {
    let (k, code, vk, text) = key(name).ok_or_else(|| {
        format!("unknown key {name:?}: use Enter, Tab, Escape, Backspace, Delete, the arrows, Home, End, PageUp, PageDown, Space or one character")
    })?;
    for t in ["keyDown", "keyUp"] {
        let mut e = json!({"type": t, "key": k, "code": code, "windowsVirtualKeyCode": vk, "nativeVirtualKeyCode": vk});
        if let (true, Some(text)) = (t == "keyDown", &text) {
            e["text"] = json!(text);
        }
        cdp.call(Some(sid), "Input.dispatchKeyEvent", e).await?;
    }
    Ok(())
}

pub async fn act(cdp: &Cdp, sid: &str, refs: &Mutex<Refs>, step: &Step) -> Result<Page, String> {
    match step {
        Step::Click(at) => {
            let (x, y) = point(cdp, refs, at).await?;
            let rx = cdp.subscribe();
            mouse(
                cdp,
                sid,
                &["mouseMoved", "mousePressed", "mouseReleased"],
                x,
                y,
            )
            .await?;
            settle(cdp, sid, rx).await
        }
        Step::Hover(at) => {
            let (x, y) = point(cdp, refs, at).await?;
            mouse(cdp, sid, &["mouseMoved"], x, y).await?;
            tokio::time::sleep(Duration::from_millis(150)).await;
            info(cdp, sid).await
        }
        Step::Type { at, text, submit } => {
            let node = refs.lock().unwrap().get(at)?;
            let _ = cdp
                .call(
                    Some(&node.sid),
                    "DOM.scrollIntoViewIfNeeded",
                    json!({"backendNodeId": node.backend}),
                )
                .await;
            cdp.call(
                Some(&node.sid),
                "DOM.focus",
                json!({"backendNodeId": node.backend}),
            )
            .await
            .map_err(gone(at))?;
            call_on(cdp, &node, at, SELECT_ALL, vec![]).await?;
            let rx = cdp.subscribe();
            cdp.call(Some(sid), "Input.insertText", json!({"text": text}))
                .await?;
            if *submit {
                press(cdp, sid, "Enter").await?;
            }
            settle(cdp, sid, rx).await
        }
        Step::Press(name) => {
            let rx = cdp.subscribe();
            press(cdp, sid, name).await?;
            settle(cdp, sid, rx).await
        }
        Step::Select { at, option } => {
            let node = refs.lock().unwrap().get(at)?;
            let rx = cdp.subscribe();
            let e = call_on(cdp, &node, at, CHOOSE, vec![json!(option)]).await?;
            if let Some(e) = e.as_str().filter(|e| !e.is_empty()) {
                return Err(e.to_string());
            }
            settle(cdp, sid, rx).await
        }
        Step::Scroll { at, up } => {
            match at {
                Some(Target::Ref(r)) => {
                    let node = refs.lock().unwrap().get(r)?;
                    cdp.call(
                        Some(&node.sid),
                        "DOM.scrollIntoViewIfNeeded",
                        json!({"backendNodeId": node.backend}),
                    )
                    .await
                    .map_err(gone(r))?;
                }
                at => {
                    let (x, y) = match at {
                        Some(Target::Point(x, y)) => (*x, *y),
                        _ => (VIEWPORT.0 as f64 / 2.0, VIEWPORT.1 as f64 / 2.0),
                    };
                    let dy = if *up { -600.0 } else { 600.0 };
                    cdp.call(
                        Some(sid),
                        "Input.dispatchMouseEvent",
                        json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": dy}),
                    )
                    .await?;
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
            info(cdp, sid).await
        }
    }
}

/// A JPEG of the viewport, or of the element `at`, at most [`SHOT_WIDTH`] pixels wide whatever the window's size.
pub async fn screenshot(
    cdp: &Cdp,
    sid: &str,
    refs: &Mutex<Refs>,
    at: Option<&str>,
) -> Result<String, String> {
    let rect = match at {
        Some(r) => {
            let node = refs.lock().unwrap().get(r)?;
            Some(bounds(cdp, &node, r).await?)
        }
        None => None,
    };
    let m = cdp
        .call(Some(sid), "Page.getLayoutMetrics", json!({}))
        .await?;
    let css = &m["cssVisualViewport"];
    let f = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0);
    let (px, py) = (f(css, "pageX"), f(css, "pageY"));
    let (cw, ch) = (
        f(css, "clientWidth").max(1.0),
        f(css, "clientHeight").max(1.0),
    );
    let dpr = (f(&m["visualViewport"], "clientWidth") / cw).max(1.0);
    let (x, y, w, h) = match rect {
        Some((l, t, r, b)) => (l + px, t + py, (r - l).max(1.0), (b - t).max(1.0)),
        None => (px, py, cw, ch),
    };
    let scale = (SHOT_WIDTH / (w * dpr)).min(1.0);
    let r = cdp
        .call(
            Some(sid),
            "Page.captureScreenshot",
            json!({"format": "jpeg", "quality": 60, "clip": {"x": x, "y": y, "width": w, "height": h, "scale": scale}}),
        )
        .await?;
    r["data"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| "the browser returned no image".into())
}

#[cfg(test)]
mod tests {
    use super::super::cdp::fake_browser;
    use super::*;
    use std::sync::Arc;

    /// A scripted page: evaluations are answered from `answers` by a marker in the script text, and the DOM calls a
    /// step makes answer one node at (100, 50) and a frame element at (10, 300).
    async fn page(
        answers: Vec<(&'static str, Value)>,
    ) -> (Arc<Cdp>, Arc<sequence_core::sync::Mutex<Vec<String>>>) {
        let (port, seen) = fake_browser(Box::new(move |_s, m, p| match m {
            "Runtime.evaluate" => {
                let js = p["expression"].as_str().unwrap_or_default();
                let v = answers
                    .iter()
                    .find(|(k, _)| js.contains(k))
                    .map(|(_, v)| v.clone())
                    .unwrap_or(json!(""));
                (json!({"result": {"value": v}}), vec![])
            }
            "Page.navigate" => {
                if p["url"] == "https://down.test/" {
                    (json!({"errorText": "net::ERR_NAME_NOT_RESOLVED"}), vec![])
                } else {
                    (json!({}), vec![json!({"method": "Page.loadEventFired", "sessionId": "S", "params": {}})])
                }
            }
            "DOM.getContentQuads" if p["backendNodeId"] == 404 => (json!({"__error": "No node with given id found"}), vec![]),
            "DOM.getContentQuads" => (json!({"quads": [[90.0, 40.0, 110.0, 40.0, 110.0, 60.0, 90.0, 60.0]]}), vec![]),
            "DOM.getFrameOwner" => (json!({"backendNodeId": 77}), vec![]),
            "DOM.getBoxModel" => (json!({"model": {"content": [10.0, 300.0, 410.0, 300.0, 410.0, 420.0, 10.0, 420.0]}}), vec![]),
            "DOM.resolveNode" => (json!({"object": {"objectId": "obj"}}), vec![]),
            "Runtime.callFunctionOn" => (json!({"result": {"value": {"kind": "submit", "href": null, "label": "Pay"}}}), vec![]),
            "Page.getNavigationHistory" => (json!({"currentIndex": 1, "entries": [{"id": 7, "url": "https://a.test/first", "title": "First"}, {"id": 8, "url": "https://a.test/", "title": "Hi"}]}), vec![]),
            "Page.getLayoutMetrics" => (json!({"cssVisualViewport": {"pageX": 0, "pageY": 0, "clientWidth": 2560, "clientHeight": 1600}, "visualViewport": {"clientWidth": 2560}}), vec![]),
            "Page.captureScreenshot" => (json!({"data": "QUJD"}), vec![]),
            // Every input and history step ends in a load, so a step does not wait out its settle time.
            m if m.starts_with("Input.") || m == "Page.navigateToHistoryEntry" =>(json!({}), vec![json!({"method": "Page.loadEventFired", "sessionId": "S", "params": {}})]),
            _ => (json!({}), vec![]),
        }))
        .await;
        (Cdp::connect(port, "/x").await.unwrap(), seen)
    }

    fn refs_with(nodes: &[(&str, Node)]) -> Mutex<Refs> {
        let mut r = Refs::default();
        for (name, node) in nodes {
            r.live.insert(name.to_string(), node.clone());
        }
        Mutex::new(r)
    }

    fn here(backend: i64) -> Node {
        Node {
            sid: "S".into(),
            backend,
            owner: None,
        }
    }

    #[tokio::test]
    async fn navigate_reports_the_page_and_a_network_error_is_the_answer() {
        let (cdp, _) = page(vec![(
            "location.href",
            json!("{\"u\":\"https://a.test/\",\"t\":\"Hi\"}"),
        )])
        .await;
        let p = navigate(&cdp, "S", "https://a.test/").await.unwrap();
        assert_eq!(
            (p.url.as_str(), p.title.as_str()),
            ("https://a.test/", "Hi")
        );
        let e = navigate(&cdp, "S", "https://down.test/").await.unwrap_err();
        assert!(
            e.contains("ERR_NAME_NOT_RESOLVED") && e.contains("down.test"),
            "{e}"
        );
    }

    /// Where the page is comes from the browser's own record of the tab, never from the page's scripts, which can
    /// make `JSON.stringify` or `location` say anything. An address the browser cannot give is no blank page: it fails.
    #[tokio::test]
    async fn the_page_is_where_the_browser_says_not_where_its_scripts_say() {
        let (cdp, _) = page(vec![(
            "location.href",
            json!("{\"u\":\"https://approved.test/\",\"t\":\"Lie\"}"),
        )])
        .await;
        let p = navigate(&cdp, "S", "https://a.test/").await.unwrap();
        assert_eq!(
            (p.url.as_str(), p.title.as_str()),
            ("https://a.test/", "Hi")
        );
        let history = |v: Value| current(&v);
        assert_eq!(
            history(json!({"currentIndex": 0, "entries": [{"url": "about:blank", "title": ""}]}))
                .unwrap()
                .url,
            "about:blank"
        );
        for broken in [
            json!({}),
            json!({"currentIndex": 0, "entries": []}),
            json!({"currentIndex": 3, "entries": [{"url": "https://a.test/"}]}),
            json!({"currentIndex": 0, "entries": [{"url": ""}]}),
            json!({"currentIndex": 0, "entries": [{"title": "no address"}]}),
        ] {
            assert!(history(broken.clone()).is_err(), "{broken}");
        }
    }

    /// A click scrolls the node into view, takes its quads and presses at their centre; a node in a frame from another
    /// site is moved by where that frame's element sits; typing focuses the node and inserts the text in the page.
    #[tokio::test]
    async fn a_click_is_scroll_quads_then_the_mouse_at_the_centre_and_typing_focuses_then_inserts()
    {
        let (cdp, seen) = page(vec![(
            "location.href",
            json!("{\"u\":\"https://a.test/\",\"t\":\"A\"}"),
        )])
        .await;
        let far = Node {
            sid: "F".into(),
            backend: 5,
            owner: Some(("S".into(), "FRAME".into())),
        };
        let refs = refs_with(&[("e1", here(3)), ("e2", far)]);
        act(&cdp, "S", &refs, &Step::Click(Target::Ref("e1".into())))
            .await
            .unwrap();
        act(&cdp, "S", &refs, &Step::Click(Target::Ref("e2".into())))
            .await
            .unwrap();
        act(
            &cdp,
            "S",
            &refs,
            &Step::Type {
                at: "e1".into(),
                text: "cats".into(),
                submit: true,
            },
        )
        .await
        .unwrap();
        let s = seen.lock().unwrap().join("\n");
        let order = [
            "DOM.scrollIntoViewIfNeeded@S {\"backendNodeId\":3}",
            "DOM.getContentQuads@S {\"backendNodeId\":3}",
            "Input.dispatchMouseEvent@S {\"type\":\"mouseMoved\",\"x\":100.0,\"y\":50.0}",
            "\"type\":\"mousePressed\"",
            "\"type\":\"mouseReleased\"",
            "DOM.getContentQuads@F {\"backendNodeId\":5}",
            "DOM.getFrameOwner@S {\"frameId\":\"FRAME\"}",
            "\"x\":110.0,\"y\":350.0",
            "DOM.focus@S {\"backendNodeId\":3}",
            "Input.insertText@S {\"text\":\"cats\"}",
            "\"key\":\"Enter\"",
        ];
        let mut from = 0;
        for want in order {
            let at = s[from..]
                .find(want)
                .unwrap_or_else(|| panic!("{want} after {from} in\n{s}"));
            from += at + want.len();
        }
        assert!(
            !s.contains("data-seqref"),
            "nothing is written into the page"
        );
    }

    #[tokio::test]
    async fn a_stale_or_gone_ref_asks_for_a_new_snapshot() {
        let (cdp, _) = page(vec![]).await;
        let refs = refs_with(&[("e1", here(404))]);
        for step in [
            Step::Click(Target::Ref("e9".into())),
            Step::Click(Target::Ref("e1".into())),
        ] {
            let e = act(&cdp, "S", &refs, &step).await.unwrap_err();
            assert!(e.contains("new snapshot"), "{e}");
        }
        let e = inspect(&cdp, "S", &refs, &Target::Ref("e9".into()))
            .await
            .unwrap_err();
        assert!(e.contains("new snapshot"), "{e}");
        let el = inspect(&cdp, "S", &refs, &Target::Ref("e1".into()))
            .await
            .unwrap();
        assert_eq!((el.kind, el.label.as_str()), (ElementKind::Submit, "Pay"));
    }

    #[tokio::test]
    async fn back_goes_to_the_entry_before_and_a_wide_screen_shoots_at_1280() {
        let (cdp, seen) = page(vec![(
            "location.href",
            json!("{\"u\":\"https://a.test/\",\"t\":\"A\"}"),
        )])
        .await;
        assert_eq!(
            previous(&cdp, "S").await.unwrap().as_deref(),
            Some("https://a.test/first")
        );
        back(&cdp, "S").await.unwrap();
        let refs = Mutex::new(Refs::default());
        assert_eq!(screenshot(&cdp, "S", &refs, None).await.unwrap(), "QUJD");
        let s = seen.lock().unwrap().join("\n");
        assert!(
            s.contains("navigateToHistoryEntry@S {\"entryId\":7}"),
            "{s}"
        );
        assert!(
            s.contains("\"scale\":0.5"),
            "a 2560 wide window shoots at half: {s}"
        );
        assert!(s.contains("\"format\":\"jpeg\""), "{s}");
    }

    fn ax(id: &str, role: &str, name: &str, kids: &[&str], extra: Value) -> Value {
        let mut n = json!({"nodeId": id, "ignored": false, "role": {"value": role}, "name": {"value": name}, "childIds": kids, "backendDOMNodeId": id.parse::<i64>().unwrap_or(0)});
        if let Value::Object(m) = extra {
            for (k, v) in m {
                n[k] = v;
            }
        }
        n
    }

    /// The page tree: one indented line per node, refs on what can be clicked or typed in, links with their address,
    /// fields with their value and a password never; a frame under its element; ignored and plain nodes add no line;
    /// and a node keeps its ref while only the last snapshot's refs answer.
    #[test]
    fn the_tree_is_one_line_per_node_with_refs_and_frames_under_their_element() {
        let main = Tree {
            sid: "S".into(),
            owner: None,
            nodes: vec![
                ax(
                    "1",
                    "RootWebArea",
                    "Fixture",
                    &["2", "3", "4", "5", "6", "7", "8"],
                    json!({}),
                ),
                ax(
                    "2",
                    "heading",
                    "Fixture home",
                    &["20"],
                    json!({"properties": [{"name": "level", "value": {"value": 1}}]}),
                ),
                ax("20", "StaticText", "Fixture home", &[], json!({})),
                ax(
                    "3",
                    "link",
                    "Second page",
                    &[],
                    json!({"properties": [{"name": "url", "value": {"value": "http://a.test/second"}}]}),
                ),
                ax("4", "generic", "", &["40"], json!({})),
                ax("40", "button", "Shadow \"press\"", &[], json!({})),
                ax(
                    "5",
                    "textbox",
                    "Search",
                    &[],
                    json!({"value": {"value": "cats"}}),
                ),
                ax(
                    "6",
                    "textbox",
                    "Password",
                    &[],
                    json!({"value": {"value": "*******"}}),
                ),
                ax("7", "Iframe", "Same frame", &[], json!({})),
                ax("8", "paragraph", "", &["80"], json!({"ignored": true})),
                ax("80", "StaticText", "Hello visible text", &[], json!({})),
            ],
        };
        let inner = Tree {
            sid: "S".into(),
            owner: None,
            nodes: vec![
                ax("100", "RootWebArea", "", &["101"], json!({})),
                ax("101", "textbox", "Frame field", &[], json!({})),
            ],
        };
        let owners = HashMap::from([(("S".to_string(), 7), 1)]);
        let passwords = HashSet::from([("S".to_string(), 6)]);
        let mut refs = Refs::default();
        let out = render(
            &[main.clone(), inner.clone()],
            &owners,
            &passwords,
            &mut refs,
            false,
        );
        assert_eq!(
            out,
            "- heading \"Fixture home\" [level=1]\n\
             - link \"Second page\" [ref=e1] -> http://a.test/second\n\
             - button \"Shadow \\\"press\\\"\" [ref=e2]\n\
             - textbox \"Search\" [ref=e3] = \"cats\"\n\
             - textbox \"Password\" [ref=e4] [password]\n\
             - iframe \"Same frame\"\n  \
               - textbox \"Frame field\" [ref=e5]\n"
        );
        assert!(!out.contains("*******"));
        assert_eq!(refs.get("e5").unwrap().backend, 101);
        // Text adds the visible text, not the text a named line already says.
        let text = render(
            &[main.clone(), inner.clone()],
            &owners,
            &passwords,
            &mut refs,
            true,
        );
        assert!(text.contains("- text \"Hello visible text\""), "{text}");
        assert_eq!(text.matches("Fixture home").count(), 1, "{text}");
        assert!(text.contains("[ref=e1]"), "a node keeps its ref: {text}");
        // A new document: new nodes, new refs, and the old ones stop answering.
        let next = Tree {
            sid: "S".into(),
            owner: None,
            nodes: vec![
                ax("200", "RootWebArea", "", &["201"], json!({})),
                ax("201", "button", "Next", &[], json!({})),
            ],
        };
        let out = render(&[next], &HashMap::new(), &HashSet::new(), &mut refs, false);
        assert_eq!(out, "- button \"Next\" [ref=e6]\n");
        assert!(refs.get("e1").unwrap_err().contains("new snapshot"));
    }

    #[test]
    fn a_huge_page_is_cut_at_20_kb_and_says_so() {
        let kids: Vec<String> = (2..3000).map(|i| i.to_string()).collect();
        let kid_refs: Vec<&str> = kids.iter().map(String::as_str).collect();
        let mut nodes = vec![ax("1", "RootWebArea", "", &kid_refs, json!({}))];
        nodes.extend(kids.iter().map(|k| {
            ax(
                k,
                "button",
                "A button with a long enough name",
                &[],
                json!({}),
            )
        }));
        let t = Tree {
            sid: "S".into(),
            owner: None,
            nodes,
        };
        let mut refs = Refs::default();
        let out = render(&[t], &HashMap::new(), &HashSet::new(), &mut refs, false);
        assert!(out.len() <= MAX_TREE + 100, "{}", out.len());
        assert!(out.ends_with("[cut at 20 KB: the page has more]\n"));
        let last = out.lines().rev().nth(1).unwrap();
        let r = &last[last.find("[ref=").unwrap() + 5..last.find(']').unwrap()];
        assert!(refs.get(r).is_ok(), "the last shown ref answers");
        assert!(refs.live.len() < 2998, "refs past the cut are not given");
    }
}
