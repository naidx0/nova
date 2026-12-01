//! Control-plane tasks run by a teammate. An automation or research item can be assigned to `mate:<id>`, a teammate
//! shared in (or through a workspace linked to) the item's project; running it is a normal agent turn: a new thread in the
//! project holds the task as the assigner's message and the teammate's reply under its member id, and the item's
//! `data.last_run` records the thread.
use crate::control::{ControlItem, KINDS};
use crate::groupchat::{mate_member_id, MemberRunner, Reply};
use crate::members::MemberError;
use crate::store::{now, Store};
use crate::teammates::{profile, Teammate};
use crate::AgentSpec;
use serde_json::json;

/// What can go wrong assigning or running a teammate task.
#[derive(Debug)]
pub enum MateTaskError {
    NoSuchItem(String),
    /// Caps are rules, not work: only automations and research run.
    NotRunnable(String),
    NotAssigned(String),
    Access(MemberError),
    Store(String),
    Spawn(String),
}
impl std::fmt::Display for MateTaskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSuchItem(i) => write!(f, "there is no control item {i}"),
            Self::NotRunnable(k) => write!(f, "a {k} is not a task a teammate runs"),
            Self::NotAssigned(i) => write!(f, "{i} is not assigned to a teammate"),
            Self::Access(e) => write!(f, "{e}"),
            Self::Store(e) => write!(f, "{e}"),
            Self::Spawn(e) => write!(f, "{e}"),
        }
    }
}
impl std::error::Error for MateTaskError {}
type R<T> = Result<T, MateTaskError>;
fn st(e: impl std::fmt::Display) -> MateTaskError {
    MateTaskError::Store(e.to_string())
}

/// The prompt a teammate gets for a task: its profile block (with the project's skills it names), then the task.
pub fn task_prompt(t: &Teammate, item: &ControlItem, project: Option<&std::path::Path>) -> String {
    format!("{}\n{}", profile(t, project), task_text(item))
}

/// The task as the assigner's message: its name, then the automation's prompt or the item's detail.
pub fn task_text(item: &ControlItem) -> String {
    let body = item
        .data
        .get("prompt")
        .and_then(|v| v.as_str())
        .unwrap_or(&item.detail)
        .trim();
    if body.is_empty() {
        format!("Task ({}): {}", item.kind, item.name)
    } else {
        format!("Task ({}): {}\n{body}", item.kind, item.name)
    }
}

/// Steps of [`run_mate_task_with`], so a store behind a lock is never held while the agent runs.
pub enum MateStep {
    Ready(Box<(Teammate, ControlItem, i64, String)>),
    Stored(i64),
}

impl Store {
    pub fn control_item(&self, project: &str, id: &str) -> R<ControlItem> {
        for k in KINDS {
            if let Some(i) = self
                .control_items(project, k)
                .map_err(st)?
                .into_iter()
                .find(|i| i.id == id)
            {
                return Ok(i);
            }
        }
        Err(MateTaskError::NoSuchItem(id.into()))
    }

    /// Assign an automation or research item to `mate:<id>`; `by` needs member access and the teammate must be shared in
    /// the project. Returns the updated item.
    pub fn control_assign_mate(
        &self,
        project: &str,
        item_id: &str,
        by: &str,
        mate: &str,
    ) -> R<ControlItem> {
        let mut item = self.control_item(project, item_id)?;
        if item.kind == "cap" {
            return Err(MateTaskError::NotRunnable(item.kind));
        }
        let t = self
            .resolve_mate(project, by, mate)
            .map_err(MateTaskError::Access)?;
        item.agent = mate_member_id(&t.id);
        self.control_put(project, &item).map_err(st)
    }

    fn begin_mate_task(&self, project: &str, item_id: &str, by: &str) -> R<MateStep> {
        let item = self.control_item(project, item_id)?;
        if item.kind == "cap" {
            return Err(MateTaskError::NotRunnable(item.kind));
        }
        if !item.agent.starts_with("mate:") {
            return Err(MateTaskError::NotAssigned(item_id.into()));
        }
        let t = self
            .resolve_mate(project, by, &item.agent)
            .map_err(MateTaskError::Access)?;
        let kind = if item.kind == "automation" {
            "automation"
        } else {
            "chat"
        };
        let thread = self
            .create_thread_as(&item.name, &t.agent, None, kind, Some(project))
            .map_err(st)?;
        let prompt = task_prompt(&t, &item, Some(std::path::Path::new(project)));
        self.add_message_by(thread, "user", "text", &task_text(&item), Some(by))
            .map_err(st)?;
        Ok(MateStep::Ready(Box::new((t, item, thread, prompt))))
    }

    fn fail_mate_task(
        &self,
        project: &str,
        mut item: ControlItem,
        thread: i64,
        error: &str,
    ) -> R<MateStep> {
        if let Some(o) = item.data.as_object_mut() {
            o.insert(
                "last_run".into(),
                json!({ "thread_id": thread, "at": now(), "error": error }),
            );
        }
        self.control_put(project, &item).map_err(st)?;
        Ok(MateStep::Stored(0))
    }

    fn finish_mate_task(
        &self,
        project: &str,
        mut item: ControlItem,
        thread: i64,
        mate: &str,
        body: &str,
    ) -> R<MateStep> {
        let id = self
            .add_message_by(thread, "assistant", "text", body, Some(mate))
            .map_err(st)?;
        if let Some(o) = item.data.as_object_mut() {
            o.insert(
                "last_run".into(),
                json!({ "thread_id": thread, "at": now() }),
            );
        }
        self.control_put(project, &item).map_err(st)?;
        Ok(MateStep::Stored(id))
    }
}

/// Run an assigned control task as the teammate's turn. `with` runs a step on the store (the app's lock); `spec` builds
/// the run from the teammate and prompt (provider resolution in the app, the fake agent in tests).
pub async fn run_mate_task_with<W>(
    with: W,
    project: &str,
    item_id: &str,
    by: &str,
    spec: impl Fn(&Teammate, &str) -> AgentSpec,
) -> R<(i64, Reply)>
where
    W: Fn(&dyn Fn(&Store) -> R<MateStep>) -> R<MateStep>,
{
    run_mate_task_run(with, project, item_id, by, |_| &spec).await
}

/// [`run_mate_task_with`] with each reply run by the [`MemberRunner`] `runner` makes for the task's new thread (the
/// app's Session engine, which must see the thread id before it builds the run; a spec closure in tests).
pub async fn run_mate_task_run<W, R2>(
    with: W,
    project: &str,
    item_id: &str,
    by: &str,
    runner: impl Fn(i64) -> R2,
) -> R<(i64, Reply)>
where
    W: Fn(&dyn Fn(&Store) -> R<MateStep>) -> R<MateStep>,
    R2: MemberRunner,
{
    let MateStep::Ready(ready) = with(&|s| s.begin_mate_task(project, item_id, by))? else {
        unreachable!()
    };
    let (t, item, thread, prompt) = *ready;
    let on = |_: &crate::AgentEvent| {};
    let run = runner(thread);
    let body = match run.run(&t, &prompt, &on).await {
        Ok(b) => b,
        Err(e) => {
            // The item still shows that it ran and why it failed; the thread keeps the task.
            let e = e.to_string();
            let _ = with(&|s| s.fail_mate_task(project, item.clone(), thread, &e));
            return Err(MateTaskError::Spawn(e));
        }
    };
    let member = mate_member_id(&t.id);
    let MateStep::Stored(message_id) =
        with(&|s| s.finish_mate_task(project, item.clone(), thread, &member, &body))?
    else {
        unreachable!()
    };
    Ok((
        thread,
        Reply {
            member_id: member,
            name: t.name.clone(),
            message_id,
            body,
            prompt,
            asked_by: None,
            report: false,
            kind: "text".into(),
        },
    ))
}

/// [`run_mate_task_with`] on a plain store.
pub async fn run_mate_task(
    store: &Store,
    project: &str,
    item_id: &str,
    by: &str,
    spec: impl Fn(&Teammate, &str) -> AgentSpec,
) -> R<(i64, Reply)> {
    run_mate_task_with(|f| f(store), project, item_id, by, spec).await
}
