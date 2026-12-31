//! The tool `show`: what an agent gives as columns and rows becomes the Markdown it could have written itself, so whatever
//! reads a thread reads this too. What does not fit is told to the agent, and the person sees nothing of it.

use crate::{
    library,
    tools::{refuse, stands},
};
use nova_mcp::words;
use nova_model::{
    Body, ItemId, NoCode, ThingId, Want,
    tools::Shape::{self, *},
};
use nova_store::{Result, Write};
use serde_json::Value;

/// What else an answer can hold, for who asks. The list of tools names only what is used most.
const FENCES: &str = include_str!("fences.md");
/// What a page in an answer is made of. Only who draws one reads it.
const PAGE: &str = include_str!("page-kit.md");
/// More than that nobody looks through in a talk.
const ROWS: usize = 200;

pub fn show(w: &mut Write, thing: ThingId, id: ItemId, want: Want) -> Result<String> {
    let Want::Show { shape, title, columns, rows } = want else {
        return refuse(NoCode::Invalid, "This shows nothing.");
    };
    if title.is_empty() && columns.is_empty() && rows.is_empty() {
        return Ok(words("fences.md", FENCES).trim_end().into());
    }
    if title.trim().eq_ignore_ascii_case("page") && columns.is_empty() && rows.is_empty() {
        return Ok(words("page-kit.md", PAGE).trim_end().into());
    }
    let text = markdown(shape, &one_line(&title), columns.iter().map(|it| one_line(it)).collect(), &rows)?;
    if w.item(id)?.is_none() {
        let run = w.turn(thing)?.map(|it| it.run);
        w.add(thing, id, run, Body::Words { text: text.clone(), done: true })?;
        library::shows(w, thing, id, (shape, &one_line(&title)), &columns.join(", "), &text)?;
    }
    stands(w, thing, "The person sees it now, above what you write next. Do not write the same again.")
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
