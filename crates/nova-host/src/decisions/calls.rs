//! How the engine itself calls a server that the person connected: which tool, what that is told, and the line to it.

use crate::Host;
use nova_mcp::client::{Client, Fault};
use nova_model::{Server, ServerId};
use serde_json::{Map, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use super::{lock, outside::clean};

/// The words of a name, however it is written: `searchEmails`, `search_emails`, `search-emails`.
pub fn words(name: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut small = false;
    for c in name.chars() {
        if !c.is_alphanumeric() || c.is_uppercase() && small {
            all.push(String::new());
        }
        small = c.is_lowercase() || c.is_ascii_digit();
        if c.is_alphanumeric()
            && let Some(last) = all.last_mut()
        {
            last.extend(c.to_lowercase());
        }
    }
    all.retain(|word| !word.is_empty());
    all
}

/// A string field, or empty.
pub fn str_of<'a>(of: &'a Value, name: &str) -> &'a str {
    of[name].as_str().unwrap_or_default()
}

/// First non-empty string or number among these field names.
pub fn text(of: &Value, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| match &of[*name] {
        Value::String(text) => Some(text.trim().to_owned()).filter(|text| !text.is_empty()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    })
}

pub fn link(of: &Value, names: &[&str]) -> Option<String> {
    let url = text(of, names)?;
    let url = if url.contains("://") { url } else { format!("https://{url}") };
    (url.starts_with("https://") && !url.contains(char::is_whitespace)).then_some(url)
}

/// Text parts of a tool result, joined by newlines.
pub fn content_text(came: &Value) -> String {
    came["content"].as_array().into_iter().flatten().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n")
}

/// What a tool said: structured data, else its text parsed as JSON, else its text.
pub fn body(came: &Value) -> Value {
    if came["structuredContent"].is_object() {
        return came["structuredContent"].clone();
    }
    let all = content_text(came);
    serde_json::from_str(&all).unwrap_or(Value::String(all))
}

/// What a tool is told, by what each of its arguments is called. Nothing when it must know something that Nova does not.
pub fn given(tool: &Value, mut knows: impl FnMut(&str, &Value) -> Option<Value>) -> Option<Value> {
    let schema = &tool["inputSchema"];
    let mut all = Map::new();
    for (name, about) in schema["properties"].as_object().into_iter().flatten() {
        let plain: String = words(name).concat();
        all.extend(knows(&plain, about).map(|value| (name.clone(), value)));
    }
    let must = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str);
    must.into_iter().all(|name| all.contains_key(name)).then_some(Value::Object(all))
}

/// Servers that run, and what they were started from.
#[derive(Default)]
pub struct Calls {
    open: Mutex<HashMap<ServerId, (Server, Arc<Client>)>>,
}

impl Calls {
    /// Active mail/service servers matching `fits`, dropping clients for any others.
    pub fn servers(&self, host: &Arc<Host>, fits: impl Fn(&Server) -> bool) -> nova_store::Result<Vec<Server>> {
        let mut all = host.write(nova_store::Keep::Soon, |w| w.servers())?;
        all.retain(|it| it.on && it.mail == Some(true) && fits(it));
        lock(&self.open).retain(|id, _| all.iter().any(|it| it.id == *id));
        Ok(all)
    }

    pub async fn client(&self, host: &Arc<Host>, it: &Server) -> Result<Arc<Client>, String> {
        // Connected anew it may have other tools. What Nova itself wrote there changes nothing, see `still`.
        if let Some((_, client)) = lock(&self.open).get(&it.id).filter(|(had, _)| had.rev == it.rev) {
            return Ok(client.clone());
        }
        let client = Arc::new(host.open_server(it).await.map_err(Fault::words)?);
        lock(&self.open).insert(it.id, (it.clone(), client.clone()));
        Ok(client)
    }

    /// Nova itself wrote something about this server and nothing else changed: what runs goes on, with all that it knows.
    pub fn still(&self, was: &Server, now: Server) {
        if let Some((had, _)) = lock(&self.open).get_mut(&was.id).filter(|(had, _)| had.rev == was.rev) {
            *had = now;
        }
    }

    pub async fn call(&self, it: &Server, client: &Client, name: &str, given: &Value) -> Result<Value, Fault> {
        self.answer(it, client, name, given).await.and_then(well)
    }

    /// Whatever the tool itself says, also when that is a no.
    pub async fn answer(&self, it: &Server, client: &Client, name: &str, given: &Value) -> Result<Value, Fault> {
        let came = client.call(name, given).await;
        if matches!(came, Err(Fault::Lost(_))) {
            lock(&self.open).remove(&it.id);
        }
        came
    }
}

/// What a tool said, unless that is a no.
pub fn well(came: Value) -> Result<Value, Fault> {
    if came["isError"] == true {
        let words = came["content"][0]["text"].as_str().unwrap_or("The server refused the request.");
        return Err(Fault::Says(clean(words, 200)));
    }
    Ok(came)
}
