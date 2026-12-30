//! What Nova can read by itself at a service, for the Inbox: one sentence for the person, and a few lines to send along when
//! it cannot. There is nothing of theirs in either.

use crate::{Desk, services, words};
use nova_model::{
    Server,
    servers::{Brings, Went},
};

/// So many of its tools are named, for whoever mends it.
const MOST: usize = 60;

/// Those that bring something. The others are only the way there.
const NEWS: [&str; 6] = ["issues", "pages", "comments", "errors", "deployments", "messages"];

/// What goes there by a press of the person, and what that would do.
const GOES: [(&str, &str); 2] = [("answers", "send your answers"), ("states", "change how something stands")];

/// What comes from each, one of it and several.
const BROUGHT: [(&str, &str, &str); 5] = [
    ("linear", "issue", "issues"),
    ("notion", "page", "pages"),
    ("sentry", "error", "errors"),
    ("vercel", "failed build", "failed builds"),
    ("slack", "talk", "talks"),
];

/// What the row of a service of our list says of it, and whether nothing could be loaded there. Nothing: it is none of them.
pub fn row(d: &Desk, it: &Server) -> Option<(String, bool)> {
    let key = services::known(it)?.key;
    let Some((_, one, many)) = BROUGHT.iter().find(|of| of.0 == key).filter(|_| it.mail == Some(true)) else {
        return it.is_open().then(|| ("Your agents can use it".into(), false));
    };
    if changed(it) {
        return Some((
            format!("{} changed its tools. A Nova update brings this back", services::known(it)?.name),
            true,
        ));
    }
    if failed(it).is_some() {
        return Some((format!("Its {many} did not load"), true));
    }
    let came = d.came();
    let wrong = |of: &[&str]| it.brings.iter().find(|one| !reads(one) && of.contains(&&*one.what));
    let lacks = wrong(&NEWS).map(|one| &*one.what).or(wrong(&["people"]).map(|_| "names"));
    // The Inbox counts all that are connected there together, so its number is none of a single row.
    let same = |one: &&&Server| one.mail == Some(true) && services::known(one).is_some_and(|it| it.key == key);
    let alone = d.servers().iter().filter(same).count() < 2;
    Some((
        if it.brings.is_empty() {
            format!("Loading its {many}")
        } else if came.stream().is_none() || !alone {
            lacks.map_or(format!("New {many} come to the Inbox"), |it| format!("Its {it} did not load"))
        } else {
            let open = came.feed(key).map_or(0, |feed| feed.open) as usize;
            match lacks {
                Some(lacks) => format!("{}, {lacks} did not load", words::many(open, one, many)),
                // What was old when one connected is there, too, and is no news.
                None if open == 0 => format!("No new {many}"),
                None => format!("{} in the Inbox", words::many(open, one, many)),
            }
        },
        false,
    ))
}

/// Nothing can come from there: one of its calls went wrong, and no other one brings something. Without the names of people
/// it still does.
fn failed(it: &Server) -> Option<&Brings> {
    let good = it.brings.iter().any(|one| reads(one) && NEWS.contains(&&*one.what));
    it.brings.iter().find(|one| !good && !reads(one) && one.what != "people")
}

/// Nothing can come because its tool must be told what this Nova does not know. Trying again helps nobody.
pub fn changed(it: &Server) -> bool {
    failed(it).is_some_and(|one| matches!(one.went, Went::Wants(_)))
}

/// Nothing before it looked there.
pub fn says(it: &Server) -> Option<String> {
    let good = it.brings.iter().filter(|one| reads(one) && NEWS.contains(&&*one.what));
    let good = words::and(good.map(|one| one.what.clone()).collect());
    let goes = GOES.iter().filter(|(what, _)| it.brings.iter().any(|one| one.what == *what && !reads(one)));
    let goes = words::and(goes.map(|(_, does)| (*does).into()).collect());
    let bad = it.brings.iter().filter(|one| !reads(one) && GOES.iter().all(|(what, _)| one.what != *what));
    let bad = words::and(bad.map(|one| if one.what == "me" { "who you are" } else { &one.what }.into()).collect());
    let but =
        if it.brings.iter().any(|one| matches!(one.went, Went::Lacks(_))) { ", but not all about them" } else { "" };
    let reads = match (good.is_empty(), bad.is_empty()) {
        (true, true) => return None,
        (false, true) => format!("Nova reads {good} there{but}."),
        (true, false) => format!("Nova cannot read {bad} there yet."),
        (false, false) => format!("Nova reads {good} there{but}. It cannot read {bad} yet."),
    };
    Some(if goes.is_empty() { reads } else { format!("{reads} It cannot {goes} yet.") })
}

fn reads(one: &Brings) -> bool {
    matches!(one.went, Went::Well | Went::Lacks(_))
}

/// Something comes from there: the first thing it asks for did not go wrong.
pub fn comes(it: &Server) -> bool {
    it.mail == Some(true) && it.brings.first().is_none_or(reads)
}

/// Which of the fixed calls found their tool, and which did not.
pub fn report(it: &Server) -> String {
    let name = services::known(it).map_or("a service", |it| it.name);
    let mut all = vec![format!("What came in at {name}")];
    all.extend(it.brings.iter().map(|one| {
        let how = match &one.went {
            Went::Well => "well".into(),
            Went::NoTool => "no tool with that name".into(),
            Went::Changes => "does not say that it only reads".into(),
            Went::Wants(what) => format!("wants to be told {}", what.join(", ")),
            Went::Refused => "the service said no, or nothing".into(),
            Went::Strange(what) => format!("not read, its answer has no {}", what.join(", ")),
            Went::Lacks(what) => format!("read, but its answer has no {}", what.join(", ")),
        };
        let tool = one.tool.as_ref().map(|tool| format!("{tool}, ")).unwrap_or_default();
        format!("{}: {tool}{how}", one.what)
    }));
    if it.brings.iter().any(|one| one.went != Went::Well) {
        let reads: Vec<_> = it.tools.iter().filter(|tool| tool.reads).take(MOST).map(|tool| &*tool.name).collect();
        all.push(format!("Its tools that read: {}", if reads.is_empty() { "none".into() } else { reads.join(", ") }));
    }
    all.join("\n")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use nova_model::{
        ServerId,
        servers::{Reach, Tool, Works},
    };

    fn linear(brings: Vec<Brings>) -> Server {
        let tool = |name: &str, reads| Tool { name: name.into(), about: "Of Ada".into(), reads };
        Server {
            id: ServerId::new(),
            rev: 1,
            name: "adas-linear".into(),
            reach: Reach::Address("https://mcp.linear.app/mcp?key=ada".into()),
            keys: vec!["ADAS_KEY".into()],
            login: None,
            on: true,
            not_in: vec![],
            works: Works::Yes,
            tools: vec![tool("list_issues", true), tool("list_remarks", true), tool("save_issue", false)],
            mail: Some(true),
            agents: false,
            inbox: false,
            thinks: false,
            writes: false,
            presses: false,
            apart: false,
            brings,
            trying: None,
            loading: false,
            made: 0,
        }
    }

    fn one(what: &str, tool: Option<&str>, went: Went) -> Brings {
        Brings { what: what.into(), tool: tool.map(Into::into), went }
    }

    #[test]
    fn it_says_what_it_can_read_there_and_what_not() {
        let says = |all| says(&linear(all));
        assert_eq!(says(vec![]), None, "before it looked nobody knows");
        let issues = || one("issues", Some("list_issues"), Went::Well);
        let comments = |went| one("comments", None, went);
        assert_eq!(says(vec![issues(), comments(Went::Well)]).unwrap(), "Nova reads issues and comments there.");
        assert_eq!(
            says(vec![issues(), comments(Went::NoTool)]).unwrap(),
            "Nova reads issues there. It cannot read comments yet."
        );
        let teams = one("teams", None, Went::Refused);
        assert_eq!(says(vec![teams.clone()]).unwrap(), "Nova cannot read teams there yet.");
        assert_eq!(says(vec![one("teams", None, Went::Well)]), None, "that alone brings nothing");
        // They stand in the Inbox. Who reads that Nova cannot read them believes neither.
        let some = one("issues", Some("list_issues"), Went::Lacks(vec!["state".into()]));
        assert_eq!(says(vec![some.clone()]).unwrap(), "Nova reads issues there, but not all about them.");
        assert_eq!(
            says(vec![some.clone(), comments(Went::Strange(vec!["assignee of an issue".into()]))]).unwrap(),
            "Nova reads issues there, but not all about them. It cannot read comments yet."
        );
        // It reads all of it, and what the person would do there does not go.
        let wants = |what| one(what, Some("post"), Went::Wants(vec!["audience".into()]));
        assert_eq!(
            says(vec![issues(), wants("answers")]).unwrap(),
            "Nova reads issues there. It cannot send your answers yet."
        );
        assert_eq!(
            says(vec![issues(), comments(Went::NoTool), wants("answers"), wants("states")]).unwrap(),
            "Nova reads issues there. It cannot read comments yet. It cannot send your answers and change how something stands yet."
        );
        assert!(comes(&linear(vec![])) && comes(&linear(vec![issues()])) && comes(&linear(vec![some])));
        assert!(!comes(&linear(vec![teams])));
    }

    #[test]
    fn what_is_sent_along_names_tools_and_nothing_of_the_person() {
        let all = linear(vec![
            one("issues", Some("list_issues"), Went::Lacks(vec!["state".into(), "url".into()])),
            one("comments", None, Went::NoTool),
        ]);
        let said = report(&all);
        assert_eq!(
            said,
            "What came in at Linear\nissues: list_issues, read, but its answer has no state, url\ncomments: no tool with that name\n\
             Its tools that read: list_issues, list_remarks"
        );
        assert!(!said.to_lowercase().contains("ada"));
        assert!(!report(&linear(vec![one("issues", Some("list_issues"), Went::Well)])).contains("tools that read"));
    }
}
