//! The inputs people can give Nova. A container contributes its leaves, never an extra press.
use syn::{Fields, Item};

pub const INPUTS: &[(&str, &str, &str)] = &[
    ("nova-model/src/link.rs", "Up", "Link"),
    ("nova-model/src/act.rs", "Act", ""),
    ("nova-model/src/accounts.rs", "DoAccount", "Account"),
    ("nova-model/src/batches.rs", "DoBatch", "Batch"),
    ("nova-model/src/door.rs", "DoDoor", "Door"),
    ("nova-model/src/link.rs", "Get", "Get"),
    ("nova-model/src/tools.rs", "Want", "Tool"),
    ("nova-model/src/brain.rs", "AskBrain", "Mail"),
    ("nova-model/src/brain.rs", "DoTalk", "MailTo"),
    ("nova-model/src/brain.rs", "DoFeed", "MailFrom"),
    ("nova-model/src/wrote.rs", "DoLetter", "Letter"),
    ("nova-model/src/changes.rs", "AskChanges", "Look"),
    ("nova-model/src/changes.rs", "DoChanges", "Changes"),
    ("nova-model/src/decisions.rs", "DoControl", "Control"),
    ("nova-model/src/plans.rs", "DoPlan", "Plan"),
    ("nova-model/src/plans.rs", "Set", "Step"),
    ("nova-model/src/servers.rs", "DoServer", "Server"),
    ("nova-model/src/servers.rs", "AskServer", "AskServer"),
    ("nova-model/src/rooms.rs", "DoRoom", "Room"),
    ("nova-model/src/routines.rs", "DoRoutine", "Routine"),
    ("nova-model/src/waiting.rs", "DoWaiting", "Waiting"),
    ("nova-model/src/rooms.rs", "Share", "Share"),
    ("nova-model/src/terminal.rs", "TerminalUp", "Terminal"),
    ("nova-desk/src/keys.rs", "Command", "Key"),
    ("nova-road/src/tab.rs", "Action", "Phone"),
    ("nova-road/src/inbox.rs", "Action", "Inbox"),
];

pub fn variants(source: &str, name: &str) -> Vec<(String, &'static str)> {
    let file = syn::parse_file(source).expect("Rust input");
    let group = file
        .items
        .into_iter()
        .find_map(|item| match item {
            Item::Enum(e) if e.ident == name => Some(e),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing input enum {name}"));
    group
        .variants
        .into_iter()
        .map(|v| {
            let pattern = match v.fields {
                Fields::Unit => "",
                Fields::Named(_) => "{..}",
                Fields::Unnamed(_) => "(..)",
            };
            (v.ident.to_string(), pattern)
        })
        .collect()
}

pub fn branch(kind: &str, leaf: &str) -> Option<(&'static str, &'static str)> {
    Some(match (kind, leaf) {
        ("Up", "Do") => ("(it)", "act(&it.act)"),
        ("Up", "Get") => ("{get,..}", "get(get)"),
        ("Up", "Terminal") => ("{up,..}", "terminalup(up)"),
        ("Act", "Account") => ("(it)", "doaccount(it)"),
        ("Act", "Batch") => ("{does,..}", "dobatch(does)"),
        ("Act", "Door") => ("(it)", "dodoor(it)"),
        ("Act", "Changes") => ("(it)", "dochanges(it)"),
        ("Act", "Control") => ("(it)", "docontrol(it)"),
        ("Act", "Errand") => ("(it)", "doerrand(it)"),
        ("Act", "Routine") => ("(it)", "doroutine(it)"),
        ("Act", "Plan") => ("(it)", "doplan(it)"),
        ("DoPlan", "Step") => ("{set,..}", "set(set)"),
        ("Act", "Server") => ("(it)", "doserver(it)"),
        ("Get", "Server") => ("(it)", "askserver(it)"),
        ("Act", "Waiting") => ("{does,..}", "dowaiting(does)"),
        // The same button, for an engine that counts.
        ("Act", "Halt") => ("{..}", "Stop"),
        ("Act", "Room") => ("(it)", "doroom(it)"),
        ("Get", "Inbox") => ("(it)", "askbrain(it)"),
        ("AskBrain", "Do") => ("{does,..}", "dotalk(does)"),
        ("AskBrain", "Feed") => ("{does,..}", "dofeed(does)"),
        ("AskBrain", "Letter") => ("(it)", "doletter(it)"),
        ("Get", "Changes") => ("(it)", "askchanges(it)"),
        ("Get", "Use") => ("(it)", "want(&it.want)"),
        ("DoRoom", "Share") => ("{what,..}", "share(what)"),
        _ => return None,
    })
}
