//! What a tool says goes into the agent's memory and stays there. Of a long answer it gets the beginning and the
//! end. All of it lies in Nova's own folder as long as the session is there, and only that session reads it.

use super::{PIECE, cut, refuse};
use nova_model::{NoCode, ThingId, tools::short};
use nova_store::Result;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

/// About ten thousand tokens: all but few answers are shorter, and twenty of these still fit into a small memory.
const MOST: usize = 40 << 10;
/// What matters mostly stands first. At the end stand a sum, an error, or where the next page begins.
const END: usize = 8 << 10;
const FOLDER: &str = "answers";
const NAME: &str = "answer-";

fn place(home: &Path, thing: ThingId) -> PathBuf {
    home.join(FOLDER).join(thing.0.simple().to_string())
}

/// Lines that can be read from any place on: data on one line is set out, and a line that is still too long goes on below.
fn lines(text: &str) -> String {
    let set_out = serde_json::from_str::<Value>(text).ok().filter(|it| it.is_object() || it.is_array());
    let set_out = set_out.and_then(|it| serde_json::to_string_pretty(&it).ok());
    let mut all = String::new();
    for mut line in set_out.as_deref().unwrap_or(text).lines() {
        while line.len() > PIECE {
            let part = cut(line, PIECE);
            all += part;
            all.push('\n');
            line = &line[part.len()..];
        }
        all += line;
        all.push('\n');
    }
    all
}

/// What a tool says as its agent gets it.
pub fn text(home: &Path, thing: ThingId, call: Uuid, said: String) -> String {
    if said.len() <= MOST {
        return said;
    }
    let all = lines(&said);
    let begins = cut(&all, MOST - END);
    let begins = &begins[..begins.rfind('\n').map_or(0, |at| at + 1)];
    let rest = &all[begins.len()..];
    let end = &rest[rest.ceil_char_boundary(rest.len().saturating_sub(END))..];
    let end = end.split_once('\n').map_or(end, |it| it.1);
    let folder = place(home, thing);
    let mut name = format!("{NAME}{}", short(call));
    if folder.join(&name).exists() {
        name = format!("{NAME}{}", call.simple());
    }
    // It is done already. That the disk is full must not say that it is not.
    let kept = fs::create_dir_all(&folder).is_ok() && nova_first::whole(&folder.join(&name), all.as_bytes()).is_ok();
    let way = if kept {
        format!("To see them, read \"{name}\" from {}.", begins.lines().count() + 1)
    } else {
        "Nova could not keep them.".into()
    };
    format!("{begins}[{} KB are left out here. {way}]\n{end}", (rest.len() - end.len()).div_ceil(1 << 10))
}

/// The same of what a connected service says. Its pictures stay as they are.
pub fn answer(home: &Path, thing: ThingId, call: Uuid, mut came: Value) -> Value {
    let data = came["structuredContent"].is_object().then(|| came["structuredContent"].to_string());
    let of = |it: &Value| it["text"].as_str().or(it["resource"]["text"].as_str()).map(str::to_owned);
    let content = came["content"].as_array().cloned().unwrap_or_default();
    let texts: Vec<_> = content.iter().filter_map(of).collect();
    let size = texts.iter().map(String::len).sum::<usize>();
    if size.max(data.as_ref().map_or(0, String::len)) <= MOST {
        return came;
    }
    // A service says the same twice then, once as data: https://modelcontextprotocol.io/specification/2025-06-18/server/tools
    let said = if texts.is_empty() { data.unwrap_or_default() } else { texts.join("\n") };
    let said = json!({"type": "text", "text": text(home, thing, call, said)});
    came["content"] = [said].into_iter().chain(content.into_iter().filter(|it| of(it).is_none())).collect();
    came.as_object_mut().map(|it| it.remove("structuredContent"));
    came
}

/// Where such an answer lies. Nothing: it is no name of one. One of another session is not there.
pub fn named(home: &Path, thing: ThingId, what: &str) -> Option<Result<PathBuf>> {
    let id = what.trim().strip_prefix(NAME).filter(|it| it.len() >= 4 && it.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let file = place(home, thing).join(format!("{NAME}{id}"));
    Some(if file.is_file() { Ok(file) } else { refuse(NoCode::Missing, "This session has no such answer.") })
}

/// Those of sessions that are gone. `there`: whether one still is.
pub fn clear(home: &Path, there: impl Fn(ThingId) -> bool) {
    for it in fs::read_dir(home.join(FOLDER)).into_iter().flatten().flatten() {
        let thing = it.file_name().to_str().and_then(|it| Uuid::try_parse(it).ok()).map(ThingId);
        if thing.is_some_and(|it| !there(it)) {
            _ = fs::remove_dir_all(it.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(it: &Value) -> &str {
        it["content"][0]["text"].as_str().unwrap()
    }

    #[test]
    fn data_on_one_line_can_be_read_from_any_place() {
        let home = tempfile::tempdir().unwrap();
        let (thing, call) = (ThingId(Uuid::from_u128(1)), Uuid::from_u128(0xabcdef));
        let rows: Vec<_> = (0..9_000).map(|n| json!({"order": n})).collect();
        let data = json!({"rows": rows, "sum": "till-9"});
        for given in [
            json!({"content": [], "structuredContent": data}),
            json!({"content": [{"type": "text", "text": data.to_string()}], "structuredContent": data}),
        ] {
            let is = answer(home.path(), thing, call, given);
            assert!(says(&is).len() <= MOST + 200 && says(&is).contains("till-9") && is["structuredContent"].is_null());
        }
        let name = format!("{NAME}{}", short(call));
        let whole = fs::read_to_string(named(home.path(), thing, &name).unwrap().unwrap()).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&whole).unwrap(), data);
        assert!(named(home.path(), ThingId(Uuid::from_u128(2)), &name).unwrap().is_err());
        assert!(
            named(home.path(), thing, "answer-../../nova.db").is_none()
                && named(home.path(), thing, "answers.md").is_none()
        );
    }

    #[test]
    fn a_picture_stays_and_a_line_without_end_is_cut_between_letters() {
        let home = tempfile::tempdir().unwrap();
        let picture = json!({"type": "image", "data": "iVBO", "mimeType": "image/png"});
        let given = json!({"content": [{"type": "text", "text": "ä".repeat(40_000)}, picture], "isError": true});
        let is = answer(home.path(), ThingId(Uuid::from_u128(1)), Uuid::from_u128(7), given);
        assert!(says(&is).len() <= MOST + 200 && says(&is).starts_with('ä'));
        assert_eq!((&is["content"][1], &is["isError"]), (&picture, &json!(true)));
    }

    #[test]
    fn what_is_left_of_a_session_that_is_gone_is_cleared_away() {
        let home = tempfile::tempdir().unwrap();
        let (stays, goes) = (ThingId(Uuid::from_u128(1)), ThingId(Uuid::from_u128(2)));
        for it in [stays, goes] {
            let long = json!({"content": [{"type": "text", "text": "a line\n".repeat(9_000)}]});
            answer(home.path(), it, Uuid::from_u128(7), long);
        }
        clear(home.path(), |it| it == stays);
        assert!(place(home.path(), stays).exists() && !place(home.path(), goes).exists());
    }
}
