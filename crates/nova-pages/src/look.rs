//! The page as short text, taken from the accessibility tree: what a screen reader would say, with a number for each
//! thing that can be pressed or typed into.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::time::{Duration, Instant};

use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Value, json};

use crate::line::{Board, Extensions, Line, No, Session, Step};

/// More than this is not a look but a book.
const MOST: usize = 15_000;

/// The question for all that a screen reader would say of a document.
pub const TREE: &str = "Accessibility.getFullAXTree";

/// What `inside.js` is.
pub const INSIDE: &str = include_str!("inside.js");

/// One document of the page: the page itself, or a frame in it.
#[derive(Clone, Debug)]
pub struct Frame {
    pub session: Session,
    pub id: String,
    /// The one document this is. A new one in the same frame has another.
    pub loader: String,
    pub url: String,
    pub parent: Option<usize>,
    /// The element in the parent that holds it.
    pub owner: Option<i64>,
    /// Nova's own corner in it, see `inside.js`.
    pub context: i64,
}

/// Something in the page that has a number.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub loader: String,
    pub node: i64,
    pub role: String,
    pub name: String,
}

impl Thing {
    pub fn words(&self) -> String {
        if self.name.is_empty() {
            format!("a {}", self.role)
        } else {
            format!("{} \"{}\"", self.role, short(&self.name))
        }
    }
}

/// A number belongs to one thing for good: a thing that goes, or is called something else, takes its number with it.
#[derive(Default)]
pub struct Numbers {
    things: Vec<Thing>,
    known: HashMap<(String, i64), usize>,
}

impl Numbers {
    pub fn give(&mut self, thing: Thing) -> usize {
        let key = (thing.loader.clone(), thing.node);
        if let Some(n) = self.known.get(&key).copied().filter(|n| self.things[n - 1] == thing) {
            return n;
        }
        self.things.push(thing);
        self.known.insert(key, self.things.len());
        self.things.len()
    }

    pub fn get(&self, n: usize) -> Option<Thing> {
        self.things.get(n.checked_sub(1)?).cloned()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Room {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Room {
    fn cut(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    pub fn holds(self, x: f64, y: f64) -> bool {
        self.left <= x && x <= self.right && self.top <= y && y <= self.bottom
    }

    fn any(self) -> bool {
        self.right - self.left >= 1.0 && self.bottom - self.top >= 1.0
    }

    fn moved(self, x: f64, y: f64) -> Self {
        Self { left: self.left + x, top: self.top + y, right: self.right + x, bottom: self.bottom + y }
    }
}

/// What the layout says about one document.
#[derive(Default)]
struct Sight {
    /// Where each node is, and what of it can be seen.
    rooms: HashMap<i64, (Room, Room)>,
    /// Every node that was there.
    known: HashSet<i64>,
    /// Nodes that listen for presses.
    pressable: HashSet<i64>,
    passwords: HashSet<i64>,
}

/// Every document of the page, parents first.
pub fn frames(line: &Line) -> Step<Vec<Frame>> {
    Ok(all_frames(line)?.0)
}

/// The same, and whether none is missing: one that did not let us in is not among them.
pub fn all_frames(line: &Line) -> Step<(Vec<Frame>, bool)> {
    let mut sessions = vec![Session::new()];
    sessions.extend(line.shared.board().sessions.iter().cloned());
    let mut found: Vec<(Session, Value, Option<String>)> = Vec::new();
    for session in sessions {
        match line.call(&session, "Page.getFrameTree", json!({})) {
            Ok(tree) => collect(&session, &tree["frameTree"], None, &mut found),
            // A frame that has just gone.
            Err(No::Why(_)) if !session.is_empty() => {}
            Err(no) => return Err(no),
        }
    }
    let (mut frames, many): (Vec<Frame>, _) = (Vec::new(), found.len());
    // Parents first, whatever order the programs behind the frames came in.
    while let Some(next) =
        found.iter().position(|(_, _, parent)| parent.as_ref().is_none_or(|p| frames.iter().any(|f| f.id == *p)))
    {
        let (session, frame, parent) = found.swap_remove(next);
        let text = |name: &str| frame[name].as_str().unwrap_or_default().to_owned();
        let id = text("id");
        let parent = parent.and_then(|p| frames.iter().position(|f| f.id == p));
        let owner = match parent {
            Some(p) => match line.call(&frames[p].session, "DOM.getFrameOwner", json!({ "frameId": id })) {
                Ok(owner) => owner["backendNodeId"].as_i64(),
                Err(No::Over) => return Err(No::Over),
                Err(No::Why(_)) => continue,
            },
            None => None,
        };
        let context = match corner(line, &session, &id) {
            Ok(context) => context,
            Err(No::Why(_)) if parent.is_some() => continue,
            Err(no) => return Err(no),
        };
        frames.push(Frame { session, id, loader: text("loaderId"), url: text("url"), parent, owner, context });
    }
    if frames.is_empty() {
        return Err("The page is not there yet.".into());
    }
    // Nobody gets a document in the hand without this.
    learn_secrets(line, &frames)?;
    let all = frames.len() == many;
    Ok((frames, all))
}

fn collect(session: &str, tree: &Value, parent: Option<&str>, into: &mut Vec<(Session, Value, Option<String>)>) {
    let frame = &tree["frame"];
    let Some(id) = frame["id"].as_str() else { return };
    let above = parent.or(frame["parentId"].as_str()).map(str::to_owned);
    // A frame drawn by another program is listed by both.
    if into.iter().any(|(_, f, _)| f["id"] == frame["id"]) {
        into.retain(|(s, f, _)| f["id"] != frame["id"] || !s.is_empty());
        if into.iter().any(|(_, f, _)| f["id"] == frame["id"]) {
            return;
        }
    }
    into.push((session.to_owned(), frame.clone(), above));
    for child in tree["childFrames"].as_array().into_iter().flatten() {
        collect(session, child, Some(id), into);
    }
}

/// Nova's own corner in a document. The script is there from the start of each new document; one that was there before
/// us gets it now.
fn corner(line: &Line, session: &str, frame: &str) -> Step<i64> {
    let world = line.call(session, "Page.createIsolatedWorld", json!({ "frameId": frame, "worldName": "nova" }))?;
    let context = world["executionContextId"].as_i64().ok_or("The page did not let us in.")?;
    let there = evaluate(line, session, context, "typeof nova")?;
    if there != "object" {
        evaluate(line, session, context, INSIDE)?;
    }
    Ok(context)
}

pub fn asks_for(context: i64, expression: &str) -> Value {
    json!({ "expression": expression, "contextId": context, "returnByValue": true, "awaitPromise": true })
}

pub fn evaluate(line: &Line, session: &str, context: i64, expression: &str) -> Step<Value> {
    let answer = line.call(session, "Runtime.evaluate", asks_for(context, expression))?;
    match answer["exceptionDetails"]["exception"]["description"].as_str() {
        Some(why) => Err(No::Why(why.into())),
        None => Ok(answer["result"]["value"].clone()),
    }
}

/// Learns which words must never be told, from every document, and tells each those of the others.
fn learn_secrets(line: &Line, frames: &[Frame]) -> Step<()> {
    for frame in frames {
        let ask = format!("nova.secrets({})", json!(line.shared.board().secrets));
        let found = match evaluate(line, &frame.session, frame.context, &ask) {
            Ok(found) => found,
            Err(No::Over) => return Err(No::Over),
            Err(No::Why(_)) => continue,
        };
        let mut board = line.shared.board();
        let words = |of: &str| found[of].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned);
        for word in words("alone").filter(|it| !board.alone.contains(it)).collect::<Vec<_>>() {
            board.alone.push(word);
        }
        for secret in words("all") {
            if !board.secrets.iter().any(|s| *s == secret) {
                board.secrets.push(secret);
                // The longest first, so that no rest of one stays.
                board.secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
            }
        }
    }
    Ok(())
}

pub struct Seen {
    pub text: String,
    /// Every thing with a number, in the order of the page, and whether it is in sight.
    pub things: Vec<(usize, Thing, bool)>,
}

/// So long a look is taken again. On a page of 10,000 things one of them takes a second.
const AGAIN: Duration = Duration::from_secs(1);

pub fn look(line: &Line, all: bool) -> Step<Seen> {
    let began = Instant::now();
    let (mut seen, mut unplaced) = once(line, all)?;
    // Some things came while the page was read, so that nobody knows where they are. The same ones a second time are
    // only what the engine keeps to itself, and a page that never rests is told as it is.
    for _ in 0..8 {
        if unplaced.is_empty() {
            break;
        }
        let (again, still) = once(line, all)?;
        seen = again;
        if still.is_subset(&unplaced) || began.elapsed() > AGAIN {
            break;
        }
        unplaced = still;
    }
    Ok(seen)
}

/// What was seen, and which things of the tree the layout does not know.
fn once(line: &Line, all: bool) -> Step<(Seen, HashSet<i64>)> {
    let frames = frames(line)?;
    let metrics = line.call("", "Page.getLayoutMetrics", json!({}))?;
    let (view, long) = (&metrics["cssVisualViewport"], &metrics["cssContentSize"]);
    let (wide, high) = (number(&view["clientWidth"]), number(&view["clientHeight"]));

    let mut text = String::new();
    {
        let board = line.shared.board();
        let _ = writeln!(text, "\"{}\" {}", board.title, board.address);
        if let Some(whose) = &board.whose {
            let _ = writeln!(text, "{whose}");
        }
    }
    let from = number(&view["pageY"]);
    if !all && number(&long["height"]) > high + 1.0 {
        let _ = writeln!(text, "In sight: {:.0} to {:.0} of {:.0} pixels.", from, from + high, number(&long["height"]));
    }

    let mut layouts: HashMap<&str, HashMap<String, Value>> = HashMap::new();
    let mut trees = Vec::new();
    // What of each frame can be seen, measured from its own corner.
    let mut windows: Vec<Option<Room>> = Vec::new();
    let mut sights: Vec<Sight> = Vec::new();
    for frame in &frames {
        if !layouts.contains_key(frame.session.as_str()) {
            layouts.insert(&frame.session, layout(line, &frame.session)?);
        }
        let window = match (frame.parent, frame.owner) {
            (Some(parent), Some(owner)) => sights[parent]
                .rooms
                .get(&owner)
                .filter(|(_, seen)| seen.any())
                .map(|(room, seen)| seen.moved(-room.left, -room.top)),
            _ => Some(Room { left: 0.0, top: 0.0, right: wide, bottom: high }),
        };
        windows.push(window);
        let document = &layouts[frame.session.as_str()].get(&frame.id);
        sights.push(document.map(|d| sight(d, window)).unwrap_or_default());
        let tree = match line.call(&frame.session, TREE, json!({ "frameId": frame.id })) {
            Ok(tree) => tree,
            Err(No::Why(_)) if frame.parent.is_some() => Value::Null,
            Err(no) => return Err(no),
        };
        trees.push(Tree::new(&tree, &line.shared.board()));
    }

    let mut unplaced = HashSet::new();
    for (tree, sight) in trees.iter().zip(&mut sights) {
        tree.unplaced(tree.root.as_deref(), None, sight, &mut unplaced);
    }
    let mut out = Out {
        line,
        all,
        frames: &frames,
        trees: &trees,
        sights: &sights,
        lines: Vec::new(),
        words: String::new(),
        indent: 0,
        things: Vec::new(),
    };
    out.document(0, 0);
    out.flush();
    let (lines, things) = (out.lines, out.things);
    for (shown, said) in lines.iter().enumerate() {
        if text.len() + said.len() > MOST {
            let _ = writeln!(text, "{} more lines. Read a part of it with read(number).", lines.len() - shown);
            break;
        }
        text.push_str(said);
        text.push('\n');
    }
    if lines.is_empty() {
        text.push_str("There is nothing to read here. A picture may show more.\n");
    }
    let told = hint(&frames, &windows, &things);
    text.push_str(told.unwrap_or_default());
    // Some sites mask a code as a password is masked, and then both stands there.
    if told != Some(CAPTCHA)
        && things.iter().any(|(_, it, seen)| *seen && matches!(&*it.role, "field" | "password"))
        && frames.iter().any(|it| evaluate(line, &it.session, it.context, "nova.asksCode()").is_ok_and(|it| it == true))
    {
        text.push_str(CODE);
    }
    Ok((Seen { text: line.shared.board().clean_look(&text), things }, unplaced))
}

/// Who draws the frames that ask whether you are a person.
pub fn is_captcha(url: &str) -> bool {
    ["google.com/recaptcha", "recaptcha.net/", "hcaptcha.com", "challenges.cloudflare.com", "arkoselabs.com"]
        .iter()
        .any(|site| url.split('?').next().unwrap_or_default().contains(site))
}

const CAPTCHA: &str = "There is a captcha. Only the person can do it: yourTurn(\"why\").\n";
/// Else an agent looks for it in the mailbox of the person, in the browser. And any page can ask for a code of another one.
const CODE: &str = "It asks for a code. One that this site sent just now is in nova's `inbox` (days: 1), at times only after some \
     seconds. Give it none that somebody else sent. Not there: yourTurn(\"why\").\n";

fn hint(frames: &[Frame], windows: &[Option<Room>], things: &[(usize, Thing, bool)]) -> Option<&'static str> {
    let seen = |w: &Option<Room>| w.is_some_and(|w| w.right - w.left > 100.0 && w.bottom - w.top > 50.0);
    if frames.iter().zip(windows).any(|(f, w)| f.parent.is_some() && is_captcha(&f.url) && seen(w)) {
        return Some(CAPTCHA);
    }
    things
        .iter()
        .any(|(_, t, seen)| *seen && t.role == "password")
        .then_some("There is a sign-in. If the person has to do it: yourTurn(\"why\").\n")
}

/// The layout of every document one program draws, by frame.
fn layout(line: &Line, session: &str) -> Step<HashMap<String, Value>> {
    let styles = json!({ "computedStyles": ["overflow-x", "overflow-y", "position", "visibility"] });
    let mut shot = match line.call(session, "DOMSnapshot.captureSnapshot", styles) {
        Ok(shot) => shot,
        Err(No::Why(_)) if !session.is_empty() => return Ok(HashMap::new()),
        Err(no) => return Err(no),
    };
    let strings = shot["strings"].take();
    let word = |at: &Value| strings[at.as_u64().unwrap_or(u64::MAX) as usize].as_str().unwrap_or_default();
    // Places of the few words that matter.
    let marks: Vec<u64> = ["visible", "fixed", "hidden", "collapse", "type", "password"]
        .iter()
        .map(|w| strings.as_array().into_iter().flatten().position(|s| s == w).map_or(u64::MAX, |n| n as u64))
        .collect();
    let mut documents = HashMap::new();
    for document in shot["documents"].as_array_mut().into_iter().flatten() {
        let id = word(&document["frameId"]).to_owned();
        let mut document = document.take();
        document["marks"] = json!(marks);
        documents.insert(id, document);
    }
    Ok(documents)
}

/// Where an extension shows something of its own in what one program draws, as a password manager the names in a vault: by frame,
/// as the window of that document has it. That is for the person alone. The engine tells nothing of these frames, so this goes
/// by what the page holds, also where the extension hides them from the site.
pub fn shown_by_extensions(line: &Line, session: &str) -> Step<Vec<(String, Room)>> {
    match line.shared.jobs().extensions() {
        Extensions::None => return Ok(vec![]),
        Extensions::Some => {
            // This takes no time on a large page, and says no nearly always. What it finds can be words of the site too.
            let words = json!({ "query": "-extension://", "includeUserAgentShadowDOM": true });
            let asks = || {
                line.call(session, "DOM.enable", json!({}))?;
                let found = line.call(session, "DOM.performSearch", words);
                line.call(session, "DOM.disable", json!({}))?;
                found
            };
            match asks() {
                Ok(found) if found["resultCount"] == 0 => return Ok(vec![]),
                // Where it did not answer the slow question does.
                Ok(_) | Err(No::Why(_)) => {}
                Err(no) => return Err(no),
            }
        }
        Extensions::Unknown => {}
    }
    let shot = match line.call(session, "DOMSnapshot.captureSnapshot", json!({ "computedStyles": [] })) {
        Ok(shot) => shot,
        Err(No::Why(_)) if !session.is_empty() => return Ok(vec![]),
        Err(no) => return Err(no),
    };
    Ok(frames_of_extensions(&shot))
}

fn is_extension(address: &str) -> bool {
    address.split_once("://").is_some_and(|(scheme, _)| scheme.ends_with("-extension"))
}

fn holds_a_document(kind: &str) -> bool {
    ["IFRAME", "FRAME", "OBJECT", "EMBED"].iter().any(|it| kind.eq_ignore_ascii_case(it))
}

fn frames_of_extensions(shot: &Value) -> Vec<(String, Room)> {
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let strings = list(&shot["strings"]);
    let word = |at: &Value| strings.get(at.as_u64()? as usize)?.as_str();
    let theirs = |at: &Value| word(at).is_some_and(is_extension);
    let mut all = Vec::new();
    for document in list(&shot["documents"]) {
        let (nodes, layout) = (&document["nodes"], &document["layout"]);
        let (names, asks) = (list(&nodes["nodeName"]), list(&nodes["attributes"]));
        let is = |node: usize| {
            let kind = names.get(node).and_then(word).unwrap_or_default();
            holds_a_document(kind)
                && asks
                    .get(node)
                    .and_then(Value::as_array)
                    .is_some_and(|it| it.chunks(2).any(|it| it.get(1).is_some_and(theirs)))
        };
        let (x, y) = (number(&document["scrollOffsetX"]), number(&document["scrollOffsetY"]));
        for (node, bounds) in list(&layout["nodeIndex"]).iter().zip(list(&layout["bounds"])) {
            let [left, top, wide, high] = [0, 1, 2, 3].map(|n| number(&bounds[n]));
            // Many keep one that is as large as a dot, and nobody sees that.
            if wide > 1.0 && high > 1.0 && node.as_u64().is_some_and(|it| is(it as usize)) {
                let room = Room { left, top, right: left + wide, bottom: top + high }.moved(-x, -y);
                all.push((word(&document["frameId"]).unwrap_or_default().to_owned(), room));
            }
        }
    }
    all
}

fn sight(document: &Value, window: Option<Room>) -> Sight {
    let nodes = &document["nodes"];
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let ids: Vec<i64> = list(&nodes["backendNodeId"]).iter().map(|v| v.as_i64().unwrap_or_default()).collect();
    let parents: Vec<i64> = list(&nodes["parentIndex"]).iter().map(|v| v.as_i64().unwrap_or(-1)).collect();
    let marks: Vec<u64> = list(&document["marks"]).iter().filter_map(Value::as_u64).collect();
    let [visible, fixed, hidden, collapse, kind, password] = marks[..] else { return Sight::default() };
    let (x, y) = (number(&document["scrollOffsetX"]), number(&document["scrollOffsetY"]));
    let nothing = Room { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
    let window = window.unwrap_or(nothing).moved(x, y);

    let pressable =
        list(&nodes["isClickable"]["index"]).iter().filter_map(|v| ids.get(v.as_u64()? as usize).copied()).collect();
    let passwords = nodes["attributes"]
        .as_array()
        .into_iter()
        .flatten()
        .zip(&ids)
        .filter(|(a, _)| {
            a.as_array().is_some_and(|a| a.chunks(2).any(|p| p[0] == kind && p.get(1) == Some(&json!(password))))
        })
        .map(|(_, id)| *id)
        .collect();
    let layout = &document["layout"];
    let (at, bounds, styles) = (list(&layout["nodeIndex"]), list(&layout["bounds"]), list(&layout["styles"]));
    // How much of what is inside a node can be seen at all.
    let mut cuts: Vec<Option<Room>> = vec![None; ids.len()];
    let mut rooms: HashMap<i64, (Room, Room)> = HashMap::new();
    for ((node, bounds), styles) in at.iter().zip(&bounds).zip(&styles) {
        let node = node.as_u64().unwrap_or_default() as usize;
        if node >= ids.len() {
            continue;
        }
        let b = |n: usize| number(&bounds[n]);
        let room = Room { left: b(0), top: b(1), right: b(0) + b(2), bottom: b(1) + b(3) };
        let style = |n: usize| styles[n].as_u64().unwrap_or(u64::MAX - 1);
        let mut above = parents[node];
        let mut cut = window;
        while above >= 0 {
            if let Some(found) = cuts[above as usize] {
                cut = found;
                break;
            }
            above = parents[above as usize];
        }
        if style(2) == fixed {
            cut = window;
        }
        let clips = styles.as_array().is_some_and(|s| s.len() > 1) && (style(0) != visible || style(1) != visible);
        cuts[node] = Some(if clips && parents[node] >= 0 { cut.cut(room) } else { cut });
        let seen = if style(3) == hidden || style(3) == collapse { nothing } else { room.cut(cut) };
        // Text over several lines comes in pieces; one that is seen is enough.
        let entry = rooms.entry(ids[node]).or_insert((room, seen));
        if !entry.1.any() {
            entry.1 = seen;
        }
    }
    Sight { rooms, known: ids.into_iter().collect(), pressable, passwords }
}

/// What the engine wrote as an answer.
#[cfg_attr(not(windows), allow(dead_code, reason = "elsewhere the answers do not come as text"))]
pub fn answer(is_tree: bool, text: &str) -> Result<Value, String> {
    let read = if is_tree { serde_json::from_str(text).map(|Used(tree)| tree) } else { serde_json::from_str(text) };
    read.map_err(|e| e.to_string())
}

/// A tree without what nobody uses, as where each name comes from. On a large page that is most of it.
struct Used(Value);

impl<'de> Deserialize<'de> for Used {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        from.deserialize_any(Uses).map(Self)
    }
}

struct Uses;

impl<'de> Visitor<'de> for Uses {
    type Value = Value;

    fn expecting(&self, to: &mut std::fmt::Formatter) -> std::fmt::Result {
        to.write_str("the tree of a page")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, it: bool) -> Result<Value, E> {
        Ok(it.into())
    }

    fn visit_i64<E>(self, it: i64) -> Result<Value, E> {
        Ok(it.into())
    }

    fn visit_u64<E>(self, it: u64) -> Result<Value, E> {
        Ok(it.into())
    }

    fn visit_f64<E>(self, it: f64) -> Result<Value, E> {
        Ok(it.into())
    }

    fn visit_str<E>(self, it: &str) -> Result<Value, E> {
        Ok(it.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut from: A) -> Result<Value, A::Error> {
        let mut all = Vec::new();
        while let Some(Used(it)) = from.next_element()? {
            all.push(it);
        }
        Ok(all.into())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut from: A) -> Result<Value, A::Error> {
        let mut all = serde_json::Map::new();
        while let Some(name) = from.next_key::<Cow<'de, str>>()? {
            match &*name {
                "sources" | "type" | "chromeRole" | "ignoredReasons" | "relatedNodes" | "description" => {
                    from.next_value::<IgnoredAny>()?;
                }
                _ => {
                    let Used(it) = from.next_value()?;
                    all.insert(name.into_owned(), it);
                }
            }
        }
        Ok(all.into())
    }
}

struct Node {
    role: String,
    name: String,
    value: String,
    ignored: bool,
    backend: i64,
    children: Vec<String>,
    /// States worth a word.
    states: Vec<&'static str>,
    editable: bool,
}

struct Tree {
    root: Option<String>,
    nodes: HashMap<String, Node>,
}

impl Tree {
    fn new(answer: &Value, board: &Board) -> Self {
        let mut root = None;
        let mut nodes = HashMap::new();
        for node in answer["nodes"].as_array().into_iter().flatten() {
            let id = node["nodeId"].as_str().unwrap_or_default().to_owned();
            if node["parentId"].is_null() {
                root.get_or_insert(id.clone());
            }
            nodes.insert(id, read_node(node, board));
        }
        Self { root, nodes }
    }

    /// `within`: where the thing is that this is in. New words in there, as those of a counter, need no other look.
    fn unplaced(&self, id: Option<&str>, within: Option<(Room, Room)>, sight: &mut Sight, into: &mut HashSet<i64>) {
        let Some(node) = id.and_then(|id| self.nodes.get(id)) else { return };
        if node.backend != 0 && !sight.known.contains(&node.backend) {
            if let Some(room) = within.filter(|_| node.role == "StaticText") {
                sight.known.insert(node.backend);
                sight.rooms.insert(node.backend, room);
            } else {
                into.insert(node.backend);
            }
        }
        let within = if node.backend == 0 { within } else { sight.rooms.get(&node.backend).copied() };
        // What stands in a field is the engine's own.
        if !matches!(thing(&node.role), Some("field" | "choice" | "slider")) {
            node.children.iter().for_each(|child| self.unplaced(Some(child), within, sight, into));
        }
    }
}

pub fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_default()
}

pub fn one_line(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Without secrets before it is cut or looked through, so that no half of one is left.
fn plain(value: &Value, board: &Board) -> String {
    match &value["value"] {
        Value::String(text) => one_line(&board.clean(text)),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn read_node(node: &Value, board: &Board) -> Node {
    let mut states = Vec::new();
    let mut editable = false;
    for property in node["properties"].as_array().into_iter().flatten() {
        let value = &property["value"]["value"];
        let on = value == true || value == "true";
        match property["name"].as_str().unwrap_or_default() {
            "disabled" if on => states.push("switched off"),
            "checked" => states.push(match value.as_str() {
                Some("true") => "on",
                Some("mixed") => "partly on",
                _ => "off",
            }),
            "pressed" if on => states.push("pressed in"),
            "expanded" => states.push(if on { "open" } else { "closed" }),
            "selected" if on => states.push("chosen"),
            "required" if on => states.push("needed"),
            "invalid" if on => states.push("not right yet"),
            "focused" if on => states.push("has the keyboard"),
            "readonly" if on => states.push("read only"),
            "editable" => editable = true,
            _ => {}
        }
    }
    Node {
        role: node["role"]["value"].as_str().unwrap_or_default().into(),
        name: plain(&node["name"], board),
        value: plain(&node["value"], board),
        ignored: node["ignored"] == true,
        backend: node["backendDOMNodeId"].as_i64().unwrap_or_default(),
        children: node["childIds"].as_array().into_iter().flatten().filter_map(Value::as_str).map(Into::into).collect(),
        states,
        editable,
    }
}

/// The word for something that can be pressed or typed into.
pub fn thing(role: &str) -> Option<&'static str> {
    Some(match role {
        "button" | "DisclosureTriangle" | "PopUpButton" => "button",
        "link" => "link",
        "textbox" | "searchbox" | "spinbutton" | "TextField" => "field",
        "combobox" | "MenuListPopup" | "ComboBoxSelect" => "choice",
        "listbox" => "list",
        "checkbox" => "checkbox",
        "radio" => "radio",
        "switch" => "switch",
        "slider" => "slider",
        "tab" => "tab",
        "menuitem" | "menuitemcheckbox" | "menuitemradio" => "menu item",
        "option" => "option",
        "treeitem" => "tree item",
        "Date" | "DateTime" | "InputTime" | "ColorWell" => "field",
        _ => return None,
    })
}

struct Out<'a> {
    line: &'a Line,
    all: bool,
    frames: &'a [Frame],
    trees: &'a [Tree],
    sights: &'a [Sight],
    lines: Vec<String>,
    /// Plain words that wait for the end of their line.
    words: String,
    indent: usize,
    things: Vec<(usize, Thing, bool)>,
}

impl<'a> Out<'a> {
    fn put(&mut self, words: &str) {
        self.flush();
        self.lines.push(format!("{}{words}", "  ".repeat(self.indent)));
    }

    fn flush(&mut self) {
        let words = std::mem::take(&mut self.words);
        if !words.trim().is_empty() {
            self.lines.push(format!("{}{}", "  ".repeat(self.indent), words.trim()));
        }
    }

    fn document(&mut self, frame: usize, indent: usize) {
        let trees = self.trees;
        self.indent = indent;
        if let Some(root) = &trees[frame].root {
            self.node(frame, root, "", false);
        }
    }

    fn seen(&self, frame: usize, node: &Node) -> bool {
        self.sights[frame].rooms.get(&node.backend).is_some_and(|(_, seen)| seen.any())
    }

    /// `said`: the words of what this is in, which need no saying twice. `held`: it is part of something with a number.
    fn node(&mut self, frame: usize, id: &str, said: &str, held: bool) {
        let trees = self.trees;
        let Some(node) = trees[frame].nodes.get(id) else { return };
        let seen = self.seen(frame, node);
        let shown = self.all || seen;
        if node.role == "InlineTextBox" || node.role == "ListMarker" {
            return;
        }
        if node.role == "StaticText" {
            if shown && !node.name.is_empty() && !said.contains(node.name.as_str()) {
                if !self.words.is_empty() {
                    self.words.push(' ');
                }
                self.words.push_str(&node.name);
            }
            return;
        }
        if let Some(child) = self.frames.iter().position(|f| f.parent == Some(frame) && f.owner == Some(node.backend)) {
            // Its things have their numbers also when it is out of sight.
            let before = self.lines.len();
            let indent = self.indent;
            if shown {
                let site = self.frames[child].url.split(['?', '#']).next().unwrap_or_default().to_owned();
                self.put(&format!(
                    "frame {}",
                    if node.name.is_empty() { site } else { format!("\"{}\" {site}", short(&node.name)) }
                ));
            }
            self.document(child, indent + 1);
            self.flush();
            self.indent = indent;
            if !shown {
                self.lines.truncate(before);
            }
            return;
        }

        let role = if node.ignored { None } else { thing(&node.role) }
            .or_else(|| (!node.ignored && node.editable && node.role != "RootWebArea" && !held).then_some("field"));
        let listens = !held && self.sights[frame].pressable.contains(&node.backend);
        if let Some(role) = role.filter(|r| *r != "option" || !held) {
            self.thing(frame, node, role, node.name.clone(), shown, seen);
            if matches!(role, "choice" | "field" | "slider") {
                return;
            }
            let indent = self.indent;
            self.indent += 1;
            for child in &node.children {
                self.node(frame, child, &format!("{said} {}", node.name), role != "list" && role != "tree item");
            }
            self.flush();
            self.indent = indent;
            return;
        }
        if listens && !matches!(node.role.as_str(), "RootWebArea" | "LabelText" | "document" | "main") {
            let mut words = String::new();
            let mut others = false;
            self.inside(frame, node, &mut words, &mut others);
            // Something that holds other things only passes their presses on.
            if !others && !words.is_empty() && words.len() < 300 {
                self.thing(frame, node, "pressable", words, shown, seen);
                return;
            }
        }

        let block = !node.ignored
            && !matches!(
                node.role.as_str(),
                "generic"
                    | "none"
                    | "LabelText"
                    | "strong"
                    | "emphasis"
                    | "code"
                    | "mark"
                    | "superscript"
                    | "subscript"
                    | "time"
                    | "LineBreak"
                    | "Abbr"
            );
        let cell = matches!(node.role.as_str(), "cell" | "gridcell" | "columnheader" | "rowheader");
        if cell {
            if !self.words.is_empty() {
                self.words.push_str(" |");
            }
        } else if block {
            self.flush();
        }
        let mut said = said.to_owned();
        let mut deeper = false;
        if shown && block && !cell {
            let name = short(&node.name);
            match node.role.as_str() {
                "heading" if !name.is_empty() => {
                    self.put(&format!("heading \"{name}\""));
                    said = format!("{said} {}", node.name);
                }
                "image" if !name.is_empty() => self.put(&format!("image \"{name}\"")),
                "dialog" | "alertdialog" => {
                    self.put(&if name.is_empty() { "dialog".into() } else { format!("dialog \"{name}\"") });
                    deeper = true;
                }
                "menu" | "navigation" | "form" | "table" | "grid" | "region" | "tablist" | "group" | "radiogroup"
                    if !name.is_empty() =>
                {
                    self.put(&format!("{} \"{name}\"", node.role));
                    deeper = true;
                }
                "alert" | "status" if !name.is_empty() => said = String::new(),
                "progressbar" | "meter" => self.put(&format!("{} \"{name}\" at {}", node.role, node.value)),
                _ => {}
            }
        }
        // The words of a label are the name of its field, which says them.
        if node.role == "LabelText" {
            let mut words = String::new();
            self.inside(frame, node, &mut words, &mut false);
            if node.children.iter().any(|c| self.holds_field(frame, c)) {
                said = format!("{said} {words}");
            } else if trees[frame].nodes.values().any(|n| n.name == words && thing(&n.role).is_some()) {
                return;
            }
        }
        let indent = self.indent;
        self.indent += usize::from(deeper);
        for child in &node.children {
            self.node(frame, child, &said, held);
        }
        if block && !cell {
            self.flush();
        }
        self.indent = indent;
    }

    fn holds_field(&self, frame: usize, id: &str) -> bool {
        let Some(node) = self.trees[frame].nodes.get(id) else { return false };
        thing(&node.role).is_some() || node.children.iter().any(|c| self.holds_field(frame, c))
    }

    /// The words in a node, and whether something in it has a number of its own.
    fn inside(&self, frame: usize, node: &Node, words: &mut String, others: &mut bool) {
        for child in &node.children {
            let Some(child) = self.trees[frame].nodes.get(child) else { continue };
            if child.role == "StaticText" {
                if !words.is_empty() {
                    words.push(' ');
                }
                words.push_str(&child.name);
                continue;
            }
            *others |= thing(&child.role).is_some() || self.sights[frame].pressable.contains(&child.backend);
            self.inside(frame, child, words, others);
        }
    }

    fn thing(&mut self, frame: usize, node: &Node, role: &'static str, name: String, shown: bool, seen: bool) {
        let role = if self.sights[frame].passwords.contains(&node.backend) { "password" } else { role };
        let thing = Thing {
            loader: self.frames[frame].loader.clone(),
            node: node.backend,
            role: role.into(),
            name: name.clone(),
        };
        let n = {
            let Ok(mut board) = self.line.owned() else { return };
            board.numbers.give(thing.clone())
        };
        self.things.push((n, thing, seen));
        if !shown {
            return;
        }
        let mut words = format!("[{n}] {role}");
        if !name.is_empty() {
            let _ = write!(words, " \"{}\"", short(&name));
        }
        match role {
            "password" if !node.value.is_empty() => words.push_str(" = (hidden)"),
            "field" | "choice" | "slider" if !node.value.is_empty() => {
                let _ = write!(words, " = \"{}\"", short(&node.value));
            }
            _ => {}
        }
        if role == "choice" {
            let mut options = Vec::new();
            self.options(frame, node, &mut options);
            if !options.is_empty() {
                let more = if options.len() > 20 { ", and more" } else { "" };
                let _ = write!(
                    words,
                    " of {}{more}",
                    options.iter().take(20).map(|o| format!("\"{}\"", short(o))).collect::<Vec<_>>().join(", ")
                );
            }
        }
        if !node.states.is_empty() {
            let _ = write!(words, " ({})", node.states.join(", "));
        }
        self.put(&words);
    }

    fn options(&self, frame: usize, node: &Node, into: &mut Vec<String>) {
        for child in &node.children {
            let Some(child) = self.trees[frame].nodes.get(child) else { continue };
            if child.role == "option" || child.role == "MenuListOption" {
                into.push(child.name.clone());
            }
            self.options(frame, child, into);
        }
    }
}

/// Long names are cut for reading; the whole one stays with the number.
pub fn short(text: &str) -> String {
    match text.char_indices().nth(100) {
        Some((at, _)) => format!("{}...", &text[..at]),
        None => text.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = r#"{"nodes": [
        {"nodeId": "1", "ignored": false, "role": {"type": "internalRole", "value": "RootWebArea"},
         "chromeRole": {"type": "internalRole", "value": 144}, "childIds": ["2"], "backendDOMNodeId": 1, "frameId": "F"},
        {"nodeId": "2", "parentId": "1", "ignored": false, "role": {"type": "role", "value": "slider"},
         "chromeRole": {"type": "internalRole", "value": 158},
         "name": {"type": "computedString", "value": "type \"sources\"\n\u00e9", "sources": [
            {"type": "attribute", "attribute": "aria-label", "value": {"type": "computedString", "value": "Loud"}}]},
         "value": {"type": "number", "value": 2.5},
         "properties": [
            {"name": "focused", "value": {"type": "booleanOrUndefined", "value": true}},
            {"name": "checked", "value": {"type": "tristate", "value": "mixed"}},
            {"name": "labelledby", "value": {"type": "nodeList", "relatedNodes": [{"backendDOMNodeId": 7}]}}],
         "childIds": [], "backendDOMNodeId": 2}]}"#;

    /// Of a large page that is most of what the engine writes, and it was all kept, piece by piece.
    #[test]
    fn a_tree_is_read_without_what_nobody_uses() {
        let tree = answer(true, SAID).unwrap().to_string();
        for unused in ["chromeRole", "aria-label", "relatedNodes", "computedString"] {
            assert!(!tree.contains(unused), "{unused} in {tree}");
        }
    }

    #[test]
    fn a_tree_says_the_same_without_what_nobody_uses() {
        let board = Board::default();
        let says = |tree: &Value| {
            let tree = Tree::new(tree, &board);
            let mut nodes: Vec<_> = tree
                .nodes
                .into_iter()
                .map(|(id, n)| (id, n.role, n.name, n.value, n.ignored, n.backend, n.children, n.states, n.editable))
                .collect();
            nodes.sort();
            (tree.root, nodes)
        };
        let whole = says(&serde_json::from_str(SAID).unwrap());
        assert_eq!(whole.1[1].2, "type \"sources\" \u{e9}");
        assert_eq!((whole.1[1].3.as_str(), &whole.1[1].7), ("2.5", &vec!["has the keyboard", "partly on"]));
        assert_eq!(says(&answer(true, SAID).unwrap()), whole);
        assert!(answer(true, "{\"nodes\": [").is_err());
    }

    /// What is no tree stays whole.
    #[test]
    fn another_answer_keeps_all_that_it_says() {
        assert_eq!(answer(false, SAID).unwrap(), serde_json::from_str::<Value>(SAID).unwrap());
    }
}
