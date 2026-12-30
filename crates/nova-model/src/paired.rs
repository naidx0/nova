//! Work handed to another of the person's computers. The road supplies the caller's identity.
use crate::{No, Rights, RunId, ThingId, of_account};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

pub const HOPS: u32 = 20;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct By {
    pub id: Uuid,
    pub thread: ThingId,
    #[serde(deserialize_with = "known_rights")]
    pub rights: Rights,
    pub depth: u32,
    pub hops: u32,
}

// The ordinary fallback for a window is Asks. On this line that could give a reader more rights.
fn known_rights<'de, D: Deserializer<'de>>(d: D) -> Result<Rights, D::Error> {
    match String::deserialize(d)?.as_str() {
        "all" => Ok(Rights::All),
        "auto" => Ok(Rights::Auto),
        "asks" => Ok(Rights::Asks),
        "reads" => Ok(Rights::Reads),
        _ => Err(serde::de::Error::custom("Unknown rights.")),
    }
}

/// Only the receiver chooses an account. The project identity never contains a repository address.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub words: String,
    #[serde(deserialize_with = "agent", serialize_with = "send_agent")]
    pub agent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin_id: Option<Uuid>,
}

fn agent<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let name = String::deserialize(d)?;
    if !of_account(&name).1.is_empty() {
        return Err(serde::de::Error::custom("Choose the agent without an account."));
    }
    Ok(name)
}

fn send_agent<S: Serializer>(name: &str, s: S) -> Result<S::Ok, S::Error> {
    if !of_account(name).1.is_empty() {
        return Err(serde::ser::Error::custom("Choose the agent without an account."));
    }
    s.serialize_str(name)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub id: Uuid,
    pub result: Result<Reply, No>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Words(String),
    Started {
        thread: ThingId,
        name: String,
        branch: Option<String>,
        commit: Option<String>,
        waiting: bool,
    },
    Told {
        thread: ThingId,
    },
    Waiting,
    End(End),
    /// The last result for this request has been acknowledged.
    Closed,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct End {
    pub run: RunId,
    pub hops: u32,
    pub thread: ThingId,
    pub words: String,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Done,
    Stopped,
    Failed,
}
