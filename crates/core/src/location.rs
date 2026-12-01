//! Where a session runs: `local` (this computer, the default and the only one today) or `cloud` (planned). Kept per
//! thread in `threads.location` (schema 10). Asking for cloud is refused with a structured `coming_soon` error, so a UI
//! can show "coming soon" instead of a failure, and nothing is written.
use crate::store::Store;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Location {
    #[default]
    Local,
    Cloud,
}

impl Location {
    pub fn parse(s: &str) -> Option<Location> {
        match s.trim().to_ascii_lowercase().as_str() {
            "local" => Some(Location::Local),
            "cloud" => Some(Location::Cloud),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Location::Local => "local",
            Location::Cloud => "cloud",
        }
    }
}

/// A refusal with a stable `code`: `{"code":"coming_soon","feature":"cloud_sessions","message":...}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LocationError {
    pub code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feature: Option<&'static str>,
    pub message: String,
}

impl LocationError {
    pub fn coming_soon() -> Self {
        LocationError {
            code: "coming_soon",
            feature: Some("cloud_sessions"),
            message: "Cloud sessions are coming soon; this session runs on this computer.".into(),
        }
    }
    fn invalid(s: &str) -> Self {
        LocationError {
            code: "invalid_location",
            feature: None,
            message: format!("{s:?} is not a location: use local or cloud"),
        }
    }
    fn no_thread(id: i64) -> Self {
        LocationError {
            code: "no_such_session",
            feature: None,
            message: format!("there is no session {id}"),
        }
    }
    fn store(e: rusqlite::Error) -> Self {
        LocationError {
            code: "store",
            feature: None,
            message: e.to_string(),
        }
    }
}

impl std::fmt::Display for LocationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for LocationError {}

/// Whether a session may be put at this location now. Cloud: not yet.
pub fn check(loc: Location) -> Result<Location, LocationError> {
    match loc {
        Location::Local => Ok(loc),
        // TODO(cloud): once cloud sessions exist, check the account and the plan here.
        Location::Cloud => Err(LocationError::coming_soon()),
    }
}

impl Store {
    /// Where the session runs; `None` when there is no such thread. A value this build does not know reads as local.
    pub fn session_location(&self, thread_id: i64) -> rusqlite::Result<Option<Location>> {
        let v: Option<String> = self
            .conn
            .query_row(
                "SELECT location FROM threads WHERE id=?1",
                [thread_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(v.map(|s| Location::parse(&s).unwrap_or_default()))
    }

    /// Set where the session runs, by name ("local" or "cloud"). Cloud is a `coming_soon` error and nothing changes.
    pub fn set_session_location(
        &self,
        thread_id: i64,
        loc: &str,
    ) -> Result<Location, LocationError> {
        let l = Location::parse(loc).ok_or_else(|| LocationError::invalid(loc))?;
        let l = check(l)?;
        let n = self
            .conn
            .execute(
                "UPDATE threads SET location=?2 WHERE id=?1",
                params![thread_id, l.as_str()],
            )
            .map_err(LocationError::store)?;
        if n == 0 {
            return Err(LocationError::no_thread(thread_id));
        }
        Ok(l)
    }
}
