//! Models that run on this computer. The engine tells the whole state each time, and a window only draws it.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Whose model it is stands before its name, as in `ollama/one:12b`. These run on this computer.
pub const OLLAMA: &str = "ollama";
pub const STUDIO: &str = "lm-studio";
pub const LLAMA: &str = "llama.cpp";
/// At the address that the person typed.
pub const OWN: &str = "own";
/// Why a download stands still that goes on from there.
pub const BROKE_OFF: &str = "The download broke off. It goes on from there when you try again.";

/// Whether this model runs on this computer. Whoever works with one talks to no other in the same run.
pub fn runs_here(model: &str) -> bool {
    model.split_once('/').is_some_and(|(who, _)| [OLLAMA, STUDIO, LLAMA, OWN].contains(&who))
}

/// Asked for with `Get::Local`, then told with every change, at most twice a second. Only to the owner.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Local {
    /// The first look is not over.
    pub looks: bool,
    /// Bytes, where a model would run here: of the graphics card, or all memory where both are one.
    pub memory: u64,
    /// So much of it one may take.
    pub most: u64,
    /// Bytes that were free on its disk at the last look. Nothing: nobody knows.
    pub free: Option<u64>,
    /// Programs that have to come first, in this order. Empty: all is here.
    pub missing: Vec<Missing>,
    /// What lies on this computer, the usable ones first. None that runs elsewhere.
    pub here: Vec<LocalModel>,
    /// What fits and could be had, the best first, three at most. Empty once a usable one is here.
    pub offers: Vec<LocalModel>,
    /// What is being set up, or stands where it broke.
    pub goes: Option<Goes>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Missing {
    pub name: String,
    /// It is an agent, by its name in Nova, and comes as every agent does.
    pub agent: String,
    /// It is on this computer and does not run: opening it is enough.
    pub there: bool,
    /// Empty: only by hand, and `page` leads there.
    pub command: String,
    pub page: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalModel {
    /// For the acts. Once it is ready it stands in `Pick::model` as well.
    pub id: String,
    pub label: String,
    /// The program that runs it, or the address that the person typed.
    pub by: String,
    /// On the disk, or to download.
    pub size: u64,
    /// In memory with its context: a guess before the try, measured after it. 0: nobody knows.
    pub takes: u64,
    /// So many tokens it keeps in mind here. 0: nobody knows.
    pub keeps: u64,
    /// Memory that it holds now. 0: it is not loaded.
    pub holds: u64,
    /// Part of it runs on the processor.
    pub slow: bool,
    pub is: LocalIs,
    /// One line, only for those of Nova's own list.
    pub words: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalIs {
    Ready,
    #[default]
    Untried,
    /// Why not, in one sentence for the person.
    No(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Goes {
    pub id: String,
    pub label: String,
    pub step: Step,
    /// Bytes of the download, of so many.
    pub done: u64,
    pub of: u64,
    /// Why it stands still, in one sentence for the person. Empty: it goes on.
    pub no: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    #[default]
    Programs,
    Download,
    Context,
    Try,
}

/// Only by the owner's own hand.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoLocal {
    /// One that lies here, from where it is to the tick. It never downloads anything.
    SetUp(String),
    /// One of the offers, with the size that stood on the press: so much may be downloaded for it.
    Get { id: String, size: u64 },
    /// What came of the download stays, and goes on with the next `Get`.
    Stop,
    /// It gives the memory back now.
    LetGo(String),
    /// From the disk, with what Nova made of it.
    Delete(String),
    /// A program of one's own on this computer. Empty: it is taken out.
    Address { url: String, key: Secret },
}

/// Never in a row, a log or an error.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Secret(pub String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_in_no_log() {
        let it = DoLocal::Address { url: "http://127.0.0.1:8000".into(), key: Secret("hush".into()) };
        assert!(!format!("{it:?}").contains("hush"));
    }

    #[test]
    fn an_older_engine_may_say_less() {
        let it: Local = serde_json::from_str(r#"{"looks": true, "here": [{"id": "a"}], "goes": {"id": "b"}}"#).unwrap();
        assert_eq!((it.looks, &it.here[0].is, it.goes.unwrap().step), (true, &LocalIs::Untried, Step::Programs));
    }
}
