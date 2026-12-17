//! The starting points the Routines editor offers ([`all`]): each one a whole routine the store accepts as it is, which
//! [`expand`] gives a folder and the store's stamps. The editor fills its form from `routine`; the person may change
//! anything before saving.
use crate::teammates::{check_routine_at, Access, At, Missed, Routine};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Template {
    pub id: &'static str,
    /// The routine's name, and the card's title.
    pub name: &'static str,
    /// One line under the name on what it does.
    pub blurb: &'static str,
    pub routine: Routine,
}

fn template(
    id: &'static str,
    name: &'static str,
    blurb: &'static str,
    when: Routine,
    access: Access,
    missed: Missed,
    prompt: &str,
) -> Template {
    Template {
        id,
        name,
        blurb,
        routine: Routine {
            name: Some(name.into()),
            prompt: prompt.into(),
            access: Some(access),
            missed: Some(missed),
            enabled: true,
            ..when
        },
    }
}

fn at(time: &str, weekdays: &[u8]) -> Routine {
    Routine {
        at: Some(At {
            time: time.into(),
            weekdays: weekdays.to_vec(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

const WEEKDAYS: [u8; 5] = [1, 2, 3, 4, 5];

/// Every template, in the order the editor shows them.
pub fn all() -> Vec<Template> {
    vec![
        template(
            "inbox",
            "Triage my inbox",
            "Sorts new email into needs me, can wait and noise, with a reply to send for each that needs you.",
            at("08:00", &[]),
            Access::Read,
            Missed::Run,
            "Go through the email that arrived since your last run (the last 24 hours on the first run) with the email \
             connector. Sort it into three groups: needs me today, can wait, and noise. For each message that needs me, \
             give the sender, the subject, one line on what it asks, and a short reply I could send. Do not send, \
             archive, label or delete anything.",
        ),
        template(
            "prs",
            "Summarise yesterday's pull requests",
            "What opened, merged and was reviewed yesterday, and what waits on your review.",
            at("09:00", &WEEKDAYS),
            Access::Read,
            Missed::Run,
            "List the pull requests in this repository that were opened, merged or reviewed yesterday (since Friday on a \
             Monday). For each, give the title, the author, its state and one line on what it changes. End with the ones \
             waiting on my review, oldest first. Use the gh CLI and change nothing.",
        ),
        template(
            "ci",
            "Fix failing checks on my pull requests",
            "When checks fail, reads the logs and pushes a fix to the pull request's branch.",
            Routine {
                on: Some("ci_failed".into()),
                ..Default::default()
            },
            Access::Work,
            Missed::Run,
            "A pull request's checks just failed. Find my open pull requests in this repository whose checks are failing, \
             read the failed logs, and fix the cause on each pull request's own branch. Run the failing check locally \
             before you push the fix. If a failure is flaky or its cause is outside this repository, say so and change \
             nothing for it.",
        ),
        template(
            "deps",
            "Update dependencies",
            "Once a week, updates to the newest compatible versions and opens a pull request.",
            at("10:00", &[1]),
            Access::Work,
            Missed::Run,
            "Update this project's dependencies to their newest compatible versions on a new branch. Run the build and \
             the tests, fix what the update breaks, and open a pull request that lists each update. Leave major version \
             bumps out and list them in the pull request instead.",
        ),
        template(
            "standup",
            "Write standup notes",
            "What you did yesterday, what is next and what is blocked, ready before standup.",
            at("09:30", &WEEKDAYS),
            Access::Read,
            Missed::Skip,
            "Write my standup notes from yesterday's work in this repository (since Friday on a Monday): what I did \
             (commits, merged pull requests, finished threads), what I plan today (open pull requests and branches in \
             progress), and anything blocked. Three short sections of plain bullets.",
        ),
    ]
}

/// Template `id` as a routine to save in `project`, checked and stamped as a save at `now_ms` would be.
pub fn expand(id: &str, project: Option<&str>, now_ms: i64) -> Result<Routine, String> {
    let t = all()
        .into_iter()
        .find(|t| t.id == id)
        .ok_or_else(|| format!("There is no routine template {id}."))?;
    check_routine_at(
        None,
        &Routine {
            project: project.map(String::from),
            ..t.routine
        },
        now_ms,
    )
}
