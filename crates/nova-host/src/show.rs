//! The tool `show`: what an agent gives as columns and rows becomes the Markdown it could have written itself, so whatever
//! reads a thread reads this too. What does not fit is told to the agent, and the person sees nothing of it.

use crate::{
    library,
    tools::{refuse, stands},
};
use nova_mcp::words;
use nova_model::{
    Body, ItemId, NoCode, ThingId, Want,
    parts::{self, Form},
    sums,
    tools::{
        PartKind,
        Shape::{self, *},
    },
};
use nova_store::{Result, Write};
use serde_json::Value;

/// What else an answer can hold, for who asks. The list of tools names only what is used most.
const FENCES: &str = include_str!("fences.md");
/// What a page in an answer is made of. Only who draws one reads it.
const PAGE: &str = include_str!("page-kit.md");
/// More than that nobody looks through in a talk.
const ROWS: usize = 200;
/// Nor does anybody answer more lines than that.
const LINES: usize = 40;

pub fn show(w: &mut Write, thing: ThingId, id: ItemId, want: Want) -> Result<String> {
    let (shape, title, columns, rows) = match want {
        Want::Show { shape, title, columns, rows } => (shape, title, columns, rows),
        Want::Part { kind, title, columns, rows } => return part(w, (thing, id), kind, &title, (&columns, &rows)),
        _ => return refuse(NoCode::Invalid, "This shows nothing."),
    };
    if title.is_empty() && columns.is_empty() && rows.is_empty() {
        return Ok(words("fences.md", FENCES).trim_end().into());
    }
    if title.trim().eq_ignore_ascii_case("page") && columns.is_empty() && rows.is_empty() {
        return Ok(words("page-kit.md", PAGE).trim_end().into());
    }
    let text = markdown(shape, &one_line(&title), columns.iter().map(|it| one_line(it)).collect(), &rows)?;
    if puts(w, thing, id, &text)? {
        library::shows(w, thing, id, (shape, &one_line(&title)), &columns.join(", "), &text)?;
    }
    stands(w, thing, SEEN)
}

const SEEN: &str = "The person sees it now, above what you write next. Do not write the same again.";

/// Whether it was not there yet: a call can come twice when its answer was not heard.
fn puts(w: &mut Write, thing: ThingId, id: ItemId, text: &str) -> Result<bool> {
    let new = w.item(id)?.is_none();
    if new {
        let run = w.turn(thing)?.map(|it| it.run);
        w.add(thing, id, run, Body::Words { text: text.into(), done: true })?;
    }
    Ok(new)
}

/// What one takes in at a glance, and what one presses. Nobody looks for that later, so the library does not keep it.
fn part(
    w: &mut Write,
    (thing, id): (ThingId, ItemId),
    kind: PartKind,
    title: &str,
    (columns, rows): (&[String], &[Vec<Value>]),
) -> Result<String> {
    if title.is_empty() && rows.is_empty() {
        return Ok(words("fences.md", FENCES).trim_end().into());
    }
    puts(w, thing, id, &fence(kind, &one_line(title), columns, rows)?)?;
    // They can put it aside and write something else, and nobody tells the agent so.
    let asks = "The person sees it now. End here, without the same in words: what they press comes as their next message. \
                If they write something else first, go on with your guesses as long as nobody answers.";
    stands(w, thing, if matches!(kind, PartKind::Choice | PartKind::Form) { asks } else { SEEN })
}

/// One thing a line, as its agent could have written it into its answer.
fn fence(kind: PartKind, title: &str, columns: &[String], rows: &[Vec<Value>]) -> Result<String> {
    let wrong = |words: String| refuse(NoCode::Invalid, words);
    if !(1..=LINES).contains(&rows.len()) {
        return wrong(format!("Give between 1 and {LINES} rows."));
    }
    if kind == PartKind::Choice && rows.len() < 2 {
        return wrong("A choice has at least two rows, one for each that can be taken.".into());
    }
    let mut text = if title.is_empty() { String::new() } else { format!("title {title}\n") };
    for (n, row) in (1..).zip(rows) {
        match line(kind, columns, row) {
            Ok(it) => text += &format!("{it}\n"),
            Err(why) => return wrong(format!("Row {n} {why}.")),
        }
    }
    let lang = match kind {
        PartKind::Numbers => "numbers",
        PartKind::Steps => "steps",
        PartKind::Choice => "choice",
        PartKind::Form if Form::read(&text, true).is_none() => {
            return wrong("None of the rows asks something.".into());
        }
        PartKind::Form => "ask",
    };
    Ok(format!("```{lang}\n{text}```"))
}

/// One row of it. Else what is wrong with it.
fn line(kind: PartKind, columns: &[String], row: &[Value]) -> std::result::Result<String, String> {
    let mut all: Vec<_> = row.iter().map(|it| if it.is_null() { String::new() } else { cell(it) }).collect();
    // One alone is a whole line, as it stands in an answer.
    if let [whole] = &all[..] {
        if kind == PartKind::Numbers && sums::is_sentence(whole) {
            return Ok(whole.replace("```", "'''"));
        }
        all = parts::cells(whole);
    }
    let name = all.first().cloned().unwrap_or_default();
    // A figure is said with what its column is called.
    let says = |(at, it): (usize, &String)| match columns.get(at).map(|it| one_line(it)) {
        Some(head) if !head.is_empty() && !it.is_empty() => format!("{head}: {it}"),
        _ => it.clone(),
    };
    match kind {
        PartKind::Form if name.is_empty() => return Err("asks nothing".into()),
        PartKind::Form => {}
        _ if name.is_empty() => return Err("has no name".into()),
        PartKind::Choice => all = [name].into_iter().chain(all.iter().enumerate().skip(1).map(says)).collect(),
        PartKind::Numbers => {
            let Some(is) = all.get(1).filter(|it| !it.is_empty()) else {
                return Err("has a name and no number".into());
            };
            // Those before it are the small line, and all else that is said of it is one thing.
            let is_way =
                |it: &str| it.split(',').count() > 2 && it.split(',').all(|it| it.trim().parse::<f64>().is_ok());
            let more = || all.iter().enumerate().skip(2).filter(|it| !it.1.is_empty());
            let notes: Vec<_> = more().filter(|it| !is_way(it.1)).map(says).collect();
            let way = more().find(|it| is_way(it.1)).map(|it| it.1.clone());
            all = [name, is.clone(), notes.join(", ")].into_iter().chain(way).filter(|it| !it.is_empty()).collect();
        }
        PartKind::Steps => {
            let (word, rest) = name.split_once(' ').unwrap_or((&name, ""));
            let word = word.trim_end_matches(':').to_lowercase();
            if !["done", "now", "next"].contains(&&*word) {
                return Err(format!("begins with \"{name}\". A step begins with done, now or next, then what it is"));
            }
            all[0] = rest.trim().into();
            all.retain(|it| !it.is_empty());
            let Some(first) = all.first_mut() else { return Err(format!("does not say what is {word}")) };
            *first = format!("{word} {first}");
        }
    }
    while all.last().is_some_and(String::is_empty) {
        all.pop();
    }
    let line = all.iter().map(|it| it.replace('|', "\\|").replace("```", "'''")).collect::<Vec<_>>().join(" | ");
    // Without a bar it would be the title of all of it.
    let is_head = !line.contains('|') && ["title ", "from "].iter().any(|it| line.starts_with(it));
    Ok(if is_head { line + " |" } else { line })
}

fn markdown(shape: Shape, title: &str, columns: Vec<String>, rows: &[Vec<Value>]) -> Result<String> {
    let wrong = |words: String| refuse(NoCode::Invalid, words);
    if title.is_empty() || columns.len() < 2 || !(1..=ROWS).contains(&rows.len()) {
        return wrong(format!(
            "Give a title, at least two columns with the names in the first, and between 1 and {ROWS} rows."
        ));
    }
    // More than four greys nobody tells apart.
    let numbers = match shape {
        Pie => 1,
        Bar | Line => 4,
        Table | Cards => usize::MAX,
    };
    if columns.len() - 1 > numbers {
        return wrong(
            "A pie has one column of numbers, and a bar or line chart at most four columns of numbers.".into(),
        );
    }
    let fits = |it: &str| {
        numbers == usize::MAX || it.parse::<f64>().is_ok_and(|it| it.abs() < 1e15 && (it >= 0.0 || shape != Pie))
    };
    let mut all: Vec<Vec<String>> = vec![];
    for (n, row) in (1..).zip(rows) {
        if row.len() != columns.len() {
            return wrong(format!("Row {n} has {} cells and there are {} columns.", row.len(), columns.len()));
        }
        let row: Vec<_> = row.iter().map(cell).collect();
        if let Some((column, it)) = columns.iter().zip(&row).skip(1).find(|it| !fits(it.1)) {
            let how = "Write it like 1250.5, with the unit in the name of the column.";
            return wrong(format!("Row {n}, \"{column}\": \"{it}\" is no number. {how}"));
        }
        all.push(row);
    }
    let quoted = |it: &str| format!("\"{}\"", it.replace('"', "'"));
    let each = |one: &dyn Fn(&Vec<String>) -> String| all.iter().map(one).collect::<String>();
    let column = |at: usize| {
        all.iter().map(|row| if at == 0 { quoted(&row[0]) } else { row[at].clone() }).collect::<Vec<_>>().join(", ")
    };
    Ok(match shape {
        Table => {
            let line = |row: &Vec<String>| {
                row.iter().map(|it| format!("| {} ", it.replace('|', "\\|"))).collect::<String>() + "|\n"
            };
            format!("**{title}**\n\n{}|{}\n{}", line(&columns), "---|".repeat(columns.len()), each(&line).trim_end())
        }
        Cards => {
            let says = |row: &Vec<String>| {
                columns.iter().zip(row).skip(1).map(|(column, it)| format!("- **{column}** {it}\n")).collect::<String>()
            };
            format!("**{title}**\n\n:::cards\n{}:::", each(&|row| format!(":::card {}\n{}:::\n", row[0], says(row))))
        }
        Pie => format!(
            "```mermaid\npie title {}\n{}```",
            title.replace('"', "'"),
            each(&|row| format!("{} : {}\n", quoted(&row[0]), row[1]))
        ),
        Bar | Line => {
            let word = if shape == Bar { "bar" } else { "line" };
            let row = |at: usize| format!("{word} {} [{}]\n", quoted(&columns[at]), column(at));
            // One alone needs no key: it is what the axis counts.
            let alone = || format!("y-axis {}\n{word} [{}]\n", quoted(&columns[1]), column(1));
            let rows = if columns.len() == 2 { alone() } else { (1..columns.len()).map(row).collect() };
            format!("```mermaid\nxychart-beta\ntitle {}\nx-axis [{}]\n{rows}```", quoted(title), column(0))
        }
    })
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cell(it: &Value) -> String {
    match it {
        Value::String(it) => one_line(it),
        Value::Null => "\u{2013}".into(),
        it => it.to_string(),
    }
}
