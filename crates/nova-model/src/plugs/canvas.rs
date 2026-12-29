//! What stands on a drawing, in words, from its file. So an agent can read one also where no window is open.

use std::collections::{HashMap, HashSet};

use crate::name::clip;
use serde_json::Value;

/// So many shapes are told one by one.
const MOST: usize = 300;
/// Of the words on one.
const WORDS: usize = 200;
/// So many are named in one line, and so long.
const NAMES: usize = 3;
const LETTERS: usize = 24;
/// The names of the colours, by their place in the file.
pub const COLORS: [&str; 16] = [
    "ink", "red", "orange", "yellow", "green", "emerald", "cyan", "sky", "blue", "violet", "pink", "indigo", "slate",
    "light", "pale", "paper",
];
/// What a shape is called here, and in the file.
pub const FORMS: [(&str, &str); 7] = [
    ("box", "rect"),
    ("round", "ellipse"),
    ("diamond", "diamond"),
    ("triangle", "triangle"),
    ("database", "cylinder"),
    ("pill", "pill"),
    ("note", "note"),
];

/// How much of each id is enough to tell them apart.
pub fn short(all: &[&str]) -> usize {
    (4..16)
        .find(|n| all.iter().filter_map(|it| it.get(..*n)).collect::<std::collections::HashSet<_>>().len() == all.len())
        .unwrap_or(16)
}

/// What several shapes are called in one line: at most three by the words on them or by their kind, and the rest as a number.
/// Each is its kind with its words, if there are any. An arrow is one by its kind also when it says something.
pub fn drew(all: &[(&str, &str)]) -> String {
    let mut parts: Vec<(String, usize)> = vec![];
    let mut kinds: Vec<(&str, usize)> = vec![];
    for (kind, words) in all {
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        if !words.is_empty() && *kind != "arrow" {
            parts.push((clip(&words, LETTERS), 1));
        } else if let Some(it) = kinds.iter_mut().find(|it| it.0 == *kind) {
            it.1 += 1;
        } else {
            kinds.push((kind, 1));
        }
    }
    parts.extend(kinds.into_iter().map(|(kind, n)| match n {
        1 => (format!("{} {kind}", if kind.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" }), 1),
        n => (format!("{n} {kind}{}", if kind.ends_with('x') { "es" } else { "s" }), n),
    }));
    let rest: usize = parts.iter().skip(NAMES).map(|it| it.1).sum();
    let mut names: Vec<_> = parts.into_iter().take(NAMES).map(|it| it.0).collect();
    names.extend((rest > 0).then(|| format!("{rest} more")));
    let last = names.pop().unwrap_or_default();
    if names.is_empty() { last } else { format!("{} and {last}", names.join(", ")) }
}

/// There is no shape on it.
pub fn is_empty(file: &[u8]) -> bool {
    let all = || serde_json::from_slice::<Value>(file).ok()?["snapshot"]["shapes"].as_array().map(Vec::is_empty);
    file.is_empty() || all() == Some(true)
}

/// Nothing when it is no drawing. Without a letter in it: a new one.
pub fn says(file: &[u8]) -> Option<String> {
    let empty = || Some("Nothing is on it yet.".to_owned());
    if file.is_empty() {
        return empty();
    }
    let file: Value = serde_json::from_slice(file).ok()?;
    let mut shapes: Vec<_> = file["snapshot"]["shapes"].as_array()?.iter().collect();
    if shapes.is_empty() {
        return empty();
    }
    shapes.sort_by(|a, b| a["index"].as_str().cmp(&b["index"].as_str()));
    let ids: Vec<_> = shapes.iter().filter_map(|it| it["id"].as_str()).collect();
    let end = short(&ids);
    let id = |it: &Value| it.as_str().unwrap_or_default().chars().take(end).collect();
    let by: HashMap<_, _> = shapes.iter().filter_map(|it| Some((it["id"].as_str()?, *it))).collect();
    let mut inner: HashMap<_, Vec<&Value>> = HashMap::new();
    for it in &shapes {
        if let Some(parent) = it["parent"].as_str() {
            inner.entry(parent).or_default().push(it);
        }
    }
    let frames: Vec<_> = shapes.iter().filter_map(|it| frame(it, inner.get(it["id"].as_str()?)?)).collect();
    // A frame is told as one, and not its parts.
    let parts: HashSet<_> = frames.iter().flat_map(|it| it.names.iter().copied().chain(it.edge)).collect();
    let told: Vec<_> = shapes.iter().filter(|it| it["id"].as_str().is_none_or(|it| !parts.contains(it))).collect();
    let mut out = format!("{} shapes, from behind to in front. Places are x,y with y down, sizes w,h.\n", told.len());
    for it in told.iter().take(MOST) {
        let own = frames.iter().find(|one| it["id"] == one.id);
        out += &match own {
            Some(it) => it.line(&id),
            None => line(it, &by, &frames, &id),
        };
        let at = own.map_or_else(|| place(it, &by), |it| it.lies);
        let home = home(&frames, own.map(|it| it.id), at).filter(|_| it["parent"].is_null() && it["type"] != "arrow");
        if let Some(home) = home {
            out += &format!(" on frame {:?}", home.words);
        }
        out.push('\n');
    }
    if told.len() > MOST {
        out += &format!("And {} more.\n", told.len() - MOST);
    }
    Some(out)
}

/// A group of a line that has no words, which look as nobody else's do, and of its name. The window makes them so.
struct Frame<'a> {
    id: &'a str,
    edge: Option<&'a str>,
    names: Vec<&'a str>,
    words: String,
    lies: [f64; 4],
}

impl Frame<'_> {
    fn line(&self, id: &impl Fn(&Value) -> String) -> String {
        let [x, y, w, h] = self.lies.map(|it| it.round() as i64);
        format!("{} frame at {x},{y} size {w},{h} {:?}", id(&self.id.into()), self.words)
    }
}

/// `parts`: what is in it.
fn frame<'a>(it: &'a Value, parts: &[&'a Value]) -> Option<Frame<'a>> {
    if it["type"] != "group" || !it["parent"].is_null() {
        return None;
    }
    let edge = parts.iter().find(|it| {
        let (is, label) = (&it["props"], &it["props"]["label"]);
        let empty = label["text"].as_str().is_none_or(str::is_empty);
        is["form"] == "rect" && empty && label["style"]["underline"] == true && label["style"]["italic"] == true
    })?;
    let names: Vec<_> = parts.iter().filter(|it| it["id"] != edge["id"]).collect();
    if names.iter().any(|it| it["type"] != "text") {
        return None;
    }
    let bare =
        |it: &Value| it["props"]["text"].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    let mut said: Vec<_> = names.iter().map(|it| bare(it)).collect();
    // Two windows may each have given it one. The window takes the other away.
    let at = said.iter().position(|it| !is_unnamed(it)).unwrap_or(0);
    let words = if said.is_empty() { String::new() } else { said.remove(at) };
    if said.iter().any(|it| *it != words && !is_unnamed(it)) {
        return None;
    }
    let of = |it: &Value, key: &str| it[key].as_f64().unwrap_or(0.0);
    let size = &edge["props"];
    Some(Frame {
        id: it["id"].as_str()?,
        edge: edge["id"].as_str(),
        names: names.iter().filter_map(|it| it["id"].as_str()).collect(),
        words: words.chars().take(WORDS).collect(),
        lies: [of(it, "x") + of(edge, "x"), of(it, "y") + of(edge, "y"), of(size, "w"), of(size, "h")],
    })
}

/// Where it stands on the paper: what is in a group is counted from there.
fn place(it: &Value, by: &HashMap<&str, &Value>) -> [f64; 4] {
    let of = |it: &Value, key: &str| it[key].as_f64().unwrap_or(0.0);
    let (mut x, mut y, mut at) = (of(it, "x"), of(it, "y"), it);
    // A file may say that two are in each other.
    for _ in 0..by.len() {
        let Some(up) = at["parent"].as_str().and_then(|it| by.get(it)) else { break };
        (x, y, at) = (x + of(up, "x"), y + of(up, "y"), up);
    }
    [x, y, of(&it["props"], "w"), of(&it["props"], "h")]
}

/// Nobody named it.
pub fn is_unnamed(words: &str) -> bool {
    words.strip_prefix("Frame").is_some_and(|it| it.is_empty() || it.trim_start().parse::<u32>().is_ok())
}

/// The smallest frame that has the middle of it, and all of it when it is a frame. The window has the same rule.
fn home<'a, 'b>(frames: &'a [Frame<'b>], own: Option<&str>, [x, y, w, h]: [f64; 4]) -> Option<&'a Frame<'b>> {
    let has = |it: &Frame, px: f64, py: f64| {
        let [x, y, w, h] = it.lies;
        px >= x && py >= y && px <= x + w && py <= y + h
    };
    let area = |it: &Frame| it.lies[2] * it.lies[3];
    let holds = |it: &&Frame| {
        Some(it.id) != own
            && w * h <= area(it)
            && if own.is_some() { has(it, x, y) && has(it, x + w, y + h) } else { has(it, x + w / 2.0, y + h / 2.0) }
    };
    frames.iter().filter(holds).min_by(|a, b| area(a).total_cmp(&area(b)))
}

fn line(it: &Value, by: &HashMap<&str, &Value>, frames: &[Frame], id: &impl Fn(&Value) -> String) -> String {
    let (kind, is) = (it["type"].as_str().unwrap_or("shape"), &it["props"]);
    let number = |it: &Value| it.as_f64().unwrap_or(0.0).round() as i64;
    let [x, y, ..] = place(it, by);
    let (x, y) = (x.round() as i64, y.round() as i64);
    // An arrow at a frame holds on to its line.
    let end_of = |it: &Value| {
        let frame = frames.iter().find(|one| one.edge.is_some() && one.edge == it.as_str());
        frame.map_or_else(|| id(it), |it| id(&it.id.into()))
    };
    // An arrow without a head is a line that stays at its shapes.
    let is_bare = kind == "arrow" && ["start", "end"].iter().all(|it| is["heads"][it].is_null());
    let form = if is_bare { "line" } else { is["form"].as_str().unwrap_or(kind) };
    let form = clip(FORMS.iter().find(|it| it.1 == form).map_or(form, |it| it.0), LETTERS);
    let mut out = format!("{} {form}", id(&it["id"]));
    if let Some(parent) = it.get("parent").filter(|it| !it.is_null()) {
        out += &format!(" in {}", id(parent));
    }
    if kind == "arrow" {
        for (word, end) in [("from", &is["start"]), ("to", &is["end"])] {
            let point = &end["point"];
            let at = |n: usize| number(point.get(n).unwrap_or(&Value::Null));
            out += &match end["bind"]["target"].as_str() {
                Some(_) => format!(" {word} {}", end_of(&end["bind"]["target"])),
                None => format!(" {word} {},{}", x.saturating_add(at(0)), y.saturating_add(at(1))),
            };
        }
    } else {
        out += &format!(" at {x},{y}");
        if is["w"].is_number() {
            out += &format!(" size {},{}", number(&is["w"]), number(&is["h"]));
        }
    }
    let color = |it: &Value| {
        let it = it.as_str()?;
        let named = it.strip_prefix('@').and_then(|it| COLORS.get(usize::from_str_radix(it, 16).ok()?));
        Some(clip(named.map_or(it, |it| *it), LETTERS))
    };
    let own = [&is["stroke"]["color"], &is["color"], &is["style"]["color"]].into_iter().find_map(color);
    match (color(&is["fill"]), own) {
        (Some(fill), _) => out += &format!(" filled {fill}"),
        (None, Some(own)) if own != COLORS[0] => out += &format!(" {own}"),
        _ => {}
    }
    let words = [&is["label"]["text"], &is["label"], &is["text"]].into_iter().find_map(Value::as_str).unwrap_or("");
    let some = |it: &str| it.chars().take(WORDS).collect::<String>();
    // A box says its name in bold, and below it what is about it.
    match words.split_once('\n').filter(|_| is["label"]["style"]["bold"] == true) {
        Some((name, about)) => out += &format!(" {:?} about {:?}", some(name), some(about)),
        None if !words.is_empty() => out += &format!(" {:?}", some(words)),
        None => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_drawing_is_told_shape_by_shape() {
        let file = json!({"stencil": 3, "snapshot": {"format": 1, "shapes": [
            {"id": "aaaa111122223333", "index": "a2", "x": 180.4, "y": 50.0, "type": "arrow", "props": {
                "start": {"point": [0.0, 0.0], "bind": {"target": "bbbb111122223333", "anchor": [0.5, 0.5]}},
                "end": {"point": [100.0, 20.0]}, "stroke": {"color": "@0", "width": 2.0}, "label": "pays",
                "heads": {"end": "open"}}},
            {"id": "bbbb111122223333", "index": "a1", "x": 0.0, "y": 0.0, "type": "geo", "props": {
                "form": "rect", "w": 180.0, "h": 100.0, "stroke": {"color": "#60a5fa", "width": 2.0}, "fill": "@8",
                "label": {"text": "Check\nout"}}},
            {"id": "bbbc111122223333", "index": "a3", "x": 5.0, "y": 9.0, "type": "text", "props": {
                "text": "Later", "w": 40.0, "h": 20.0, "style": {"color": "@1"}}}
        ]}});
        let says = says(file.to_string().as_bytes()).unwrap();
        let lines: Vec<_> = says.lines().skip(1).collect();
        assert_eq!(
            lines,
            [
                r#"bbbb box at 0,0 size 180,100 filled blue "Check\nout""#,
                r#"aaaa arrow from bbbb to 280,70 "pays""#,
                r#"bbbc text at 5,9 size 40,20 red "Later""#,
            ]
        );
    }

    /// Nova writes both into one box, the first line in bold. Whoever reads it hears which is which, and can name either.
    #[test]
    fn a_box_says_its_name_and_what_there_is_about_it() {
        let geo = |id: &str, bold: bool, text: &str| {
            json!({"id": id, "index": id, "x": 0.0, "y": 0.0, "type": "geo", "props": {"form": "rect", "w": 240.0,
                "h": 100.0, "stroke": {"color": "@0", "width": 2.0}, "label": {"text": text, "style": {"bold": bold}}}})
        };
        let long = "it ".repeat(WORDS);
        let shapes = [
            geo("a000", true, "Till\nTakes the card\nand cash"),
            geo("b000", true, "Till"),
            geo("c000", false, "Till\nTakes the card"),
            geo("d000", true, &format!("Till\n{long}")),
        ];
        let says = says(json!({"stencil": 3, "snapshot": {"format": 1, "shapes": shapes}}).to_string().as_bytes());
        let says = says.unwrap();
        let words: Vec<_> = says.lines().skip(1).map(|it| it.split_once(" size 240,100 ").unwrap().1).collect();
        assert_eq!(
            words[..3],
            [r#""Till" about "Takes the card\nand cash""#, r#""Till""#, r#""Till\nTakes the card""#]
        );
        assert_eq!(words[3], format!("\"Till\" about {:?}", &long[..WORDS]));
    }

    /// A frame is one line, and each says on which it lies. What is in a group is told where it stands on the paper.
    #[test]
    fn a_frame_is_told_by_its_name() {
        let geo = |id: &str, parent: Option<&str>, [x, y, w, h]: [f64; 4], label: Value| {
            let mut it = json!({"id": id, "index": id, "x": x, "y": y, "type": "geo", "props": {
                "form": "rect", "w": w, "h": h, "stroke": {"color": "@0", "width": 2.0}, "label": label}});
            if let Some(parent) = parent {
                it["parent"] = parent.into();
            }
            it
        };
        let sign = json!({"style": {"color": "@c", "size": 18.0, "underline": true, "italic": true}});
        let words = |it: &str| json!({"text": it, "style": {}});
        let file = json!({"stencil": 3, "snapshot": {"format": 1, "shapes": [
            {"id": "a000", "index": "a000", "x": 100.0, "y": 70.0, "type": "group"},
            geo("a001", Some("a000"), [0.0, 30.0, 400.0, 300.0], sign),
            {"id": "a002", "index": "a002", "parent": "a000", "x": 0.0, "y": 0.0, "type": "text",
                "props": {"text": "Checkout", "w": 70.0, "h": 24.0, "style": {"color": "@c"}}},
            {"id": "a003", "index": "a003", "parent": "a000", "x": 0.0, "y": 0.0, "type": "text",
                "props": {"text": "Frame", "w": 50.0, "h": 24.0, "style": {"color": "@c"}}},
            geo("b000", None, [140.0, 140.0, 180.0, 100.0], words("Pay")),
            geo("c000", None, [900.0, 140.0, 180.0, 100.0], words("Ship")),
            {"id": "d000", "index": "d000", "x": 1000.0, "y": 500.0, "type": "group"},
            geo("d001", Some("d000"), [20.0, 30.0, 50.0, 50.0], words("Part")),
            {"id": "e000", "index": "e000", "x": 0.0, "y": 0.0, "type": "arrow", "props": {
                "start": {"point": [0.0, 0.0], "bind": {"target": "c000", "anchor": [0.5, 0.5]}},
                "end": {"point": [1.0, 1.0], "bind": {"target": "a001", "anchor": [0.5, 0.5]}},
                "heads": {"end": "open"}}},
            {"id": "f000", "index": "f000", "x": 0.0, "y": 0.0, "type": "arrow", "props": {
                "start": {"point": [0.0, 0.0], "bind": {"target": "b000", "anchor": [0.5, 0.5]}},
                "end": {"point": [1.0, 1.0], "bind": {"target": "c000", "anchor": [0.5, 0.5]}}}}
        ]}});
        let says = says(file.to_string().as_bytes()).unwrap();
        let lines: Vec<_> = says.lines().skip(1).collect();
        assert_eq!(
            lines,
            [
                r#"a000 frame at 100,100 size 400,300 "Checkout""#,
                r#"b000 box at 140,140 size 180,100 "Pay" on frame "Checkout""#,
                r#"c000 box at 900,140 size 180,100 "Ship""#,
                "d000 group at 1000,500",
                r#"d001 box in d000 at 1020,530 size 50,50 "Part""#,
                "e000 arrow from c000 to a000",
                "f000 line from b000 to c000",
            ]
        );
    }

    /// Somebody else made it. Every number and every name in it is only a word of theirs.
    #[test]
    fn no_number_and_no_name_in_a_drawing_is_too_large_to_be_told() {
        let long = "\u{e9}".repeat(100_000);
        let far = 1e308;
        let mut shapes = vec![
            json!({"id": format!("a{long}"), "index": "a0", "x": far, "y": -far, "type": "arrow", "props": {
                "start": {"point": [far, -far]}, "end": {"point": [far, far]}, "stroke": {"color": long}}}),
            json!({"id": "f000", "index": "a1", "x": 0.0, "y": 0.0, "type": "group"}),
            json!({"id": "f001", "index": "a2", "parent": "f000", "x": 0.0, "y": 0.0, "type": "geo", "props": {
                "form": "rect", "w": 9e9, "h": 9e9, "label": {"style": {"underline": true, "italic": true}}}}),
            json!({"id": "f002", "index": "a3", "parent": "f000", "x": 0.0, "y": 0.0, "type": "text", "props": {"text": long}}),
        ];
        shapes.extend((0..200).map(|n| {
            json!({"id": format!("b{n:03}"), "index": "b0", "x": 9.0, "y": 9.0, "type": long, "props": {
                "w": 1.0, "h": 1.0, "form": long, "fill": long, "text": long}})
        }));
        let says = says(json!({"snapshot": {"shapes": shapes}}).to_string().as_bytes()).unwrap();
        assert!(says.contains(&format!(" from {},{}", i64::MAX, i64::MIN)), "{}", clip(&says, 600));
        assert!(says.matches("on frame").count() == 200 && says.len() < 250_000, "{}", says.len());
    }

    /// Each group looked through all shapes.
    #[test]
    fn a_drawing_of_many_groups_is_told_at_once() {
        let of = |n: usize| {
            let at = |it: usize| format!("{it:016}");
            let up = json!({"id": at(2 * n), "index": "a", "type": "group"});
            [
                up,
                json!({"id": at(2 * n + 1), "index": "b", "parent": at(2 * n), "type": "text", "props": {"text": "x"}}),
            ]
        };
        let shapes: Vec<_> = (0..20_000).flat_map(of).collect();
        let file = json!({"snapshot": {"shapes": shapes}}).to_string();
        let began = std::time::Instant::now();
        assert!(says(file.as_bytes()).unwrap().starts_with("40000 shapes"));
        assert!(began.elapsed().as_secs() < 10, "{:?}", began.elapsed());
    }

    #[test]
    fn what_was_drawn_is_one_line() {
        let (a, b) = (("box", "Supplier"), ("note", "Review\nit"));
        let arrow = ("arrow", "");
        for (all, line) in [
            (vec![a], "Supplier"),
            (vec![a, ("arrow", "paid"), b, arrow], "Supplier, Review it and 2 arrows"),
            (vec![arrow], "an arrow"),
            (vec![("box", ""), ("box", " ")], "2 boxes"),
            (vec![a, b, a, arrow, arrow, ("text", "Later"), ("box", "")], "Supplier, Review it, Supplier and 4 more"),
            (vec![("box", "Everything that comes in from outside")], "Everything that comes\u{2026}"),
            (vec![], ""),
        ] {
            assert_eq!(drew(&all), line);
        }
    }

    #[test]
    fn what_is_no_drawing_is_not_told() {
        assert_eq!(says(b"").as_deref(), Some("Nothing is on it yet."));
        assert_eq!(says(b"A letter"), None);
        let none = br#"{"stencil": 3, "snapshot": {"shapes": []}}"#;
        let one = br#"{"stencil": 3, "snapshot": {"shapes": [{}]}}"#;
        assert_eq!([&b""[..], none, one, b"A letter"].map(is_empty), [true, true, false, false]);
        assert_eq!(says(b"{\"stencil\": 9}"), None);
        assert_eq!(short(&["aaaa1", "aaaa2"]), 5);
    }
}
