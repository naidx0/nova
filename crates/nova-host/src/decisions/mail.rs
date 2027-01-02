//! Mail out of any server that offers it. Nova has no account and no key for mail: whoever connects a server for their
//! agents has their mail here, too.
//!
//! Nova calls three tools of such a server and no other: one that lists or searches, now and then, one that gives a whole
//! letter, if the server says that it changes nothing, and one that answers, when the person sent the answer. Which they
//! are follows from their names and from what they must be told. One that wants something Nova does not know is not used.

use super::{
    Deed,
    calls::{Calls, body, content_text, given, str_of as text, words},
    letters, lock,
    outside::{Cannot, Found, Out, Seen, Source, There, clean},
    services::Which,
};
use crate::Host;
use nova_mcp::client::Fault;
use nova_model::{Decision, DecisionId, Does, MAIL, Rule, Server, ServerId, Way, servers::Works};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};
use tokio::runtime::Handle;
use uuid::Uuid;

/// The newest of what is not read yet.
const MOST: usize = 20;
/// Letters of a mail in the list.
const FIRST: usize = 240;
const UNREAD: &str = "is:unread in:inbox";

/// To whom an answer goes, and through what.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Letter {
    server: ServerId,
    id: String,
    to: String,
    subject: String,
}

/// Where this letter came from, and the address of who wrote it. Empty: the letter did not say.
pub fn sender_of(letter: &str) -> Option<(ServerId, String)> {
    serde_json::from_str::<Letter>(letter).ok().map(|it| (it.server, it.to))
}

fn is_mail(tool: &Value) -> bool {
    let has = |text: &str| {
        let low = text.to_lowercase();
        ["mail", "inbox", "outlook"].iter().any(|word| low.contains(word))
    };
    has(text(tool, "name")) || has(text(tool, "description"))
}

fn named(tool: &Value, one_of: &str, none_of: &str) -> bool {
    let words = words(text(tool, "name"));
    let has = |all: &str| all.split(' ').any(|it| words.iter().any(|word| word == it));
    has(one_of) && !has(none_of)
}

/// What tools do that do more than show a letter.
const NOT: &str = "\
    send draft drafts delete trash label labels folder folders attachment attachments filter filters reply mark move";

/// The tool that lists, and what it is told.
fn lists(tools: &[Value]) -> Option<(&str, Value)> {
    let told = |tool: &Value| {
        let mut unread = false;
        let given = given(tool, |name, about| {
            let kind = text(about, "type");
            match name {
                "query" | "q" | "search" | "searchquery" if kind != "object" => {
                    unread = true;
                    Some(UNREAD.into())
                }
                "unread" | "unreadonly" | "onlyunread" | "isunread" | "unseen" => {
                    unread = true;
                    (kind == "boolean").then(|| true.into())
                }
                "maxresults" | "limit" | "pagesize" | "count" | "top" | "max" if kind != "string" => Some(MOST.into()),
                "folder" | "mailbox" | "folderid" if kind != "array" => Some("INBOX".into()),
                _ => None,
            }
        });
        // One that says itself that it gives what is not read needs no telling.
        given.filter(|_| unread || words(text(tool, "name")).iter().any(|word| word == "unread"))
    };
    let fits = |tool: &Value| {
        named(tool, "search list find unread fetch query", NOT)
            && tool["annotations"]["readOnlyHint"] != false
            && tool["annotations"]["destructiveHint"] != true
    };
    first(tools, fits, told)
}

/// The first tool for mail that fits and can be told what it must know.
fn first(
    tools: &[Value],
    fits: impl Fn(&Value) -> bool,
    told: impl Fn(&Value) -> Option<Value>,
) -> Option<(&str, Value)> {
    let mut all = tools.iter().filter(|tool| is_mail(tool) && fits(tool));
    all.find_map(|tool| Some((text(tool, "name"), told(tool)?)))
}

/// The tool that gives all of this letter. One that may mark it as read would take it out of the list: it is not used.
fn reads<'a>(tools: &'a [Value], id: &str) -> Option<(&'a str, Value)> {
    let told = |tool: &Value| {
        let mut says = false;
        let given = given(tool, |name, _| {
            let is = matches!(name, "id" | "messageid" | "emailid" | "mailid" | "uid");
            says |= is;
            is.then(|| id.into())
        });
        given.filter(|_| says)
    };
    let fits =
        |tool: &Value| named(tool, "read get fetch open view", NOT) && tool["annotations"]["readOnlyHint"] == true;
    first(tools, fits, told)
}

/// The tool that answers this letter, and what it is told.
fn answers<'a>(tools: &'a [Value], letter: &Letter, words: &str) -> Option<(&'a str, Value)> {
    let body = |name: &str| ["body", "text", "content", "message", "reply", "replybody", "comment"].contains(&name);
    let told = |tool: &Value, new: bool| {
        let mut says = false;
        let given = given(tool, |name, about| {
            let list = text(about, "type") == "array";
            let one = |value: &str| if list { json!([value]) } else { value.into() };
            match name {
                name if body(name) && !list => {
                    says = true;
                    Some(words.into())
                }
                "to" | "recipient" | "recipients" if new && !letter.to.is_empty() => Some(one(&letter.to)),
                "subject" if new => Some(letter.subject.as_str().into()),
                "id" | "messageid" | "emailid" | "mailid" | "threadid" | "uid" | "inreplyto" | "replytomessageid"
                    if !new || matches!(name, "inreplyto" | "replytomessageid") =>
                {
                    Some(letter.id.as_str().into())
                }
                _ => None,
            }
        });
        // It goes to the one who wrote, and says what the person said.
        given.filter(|_| says)
    };
    let find = |one_of, none_of, new: bool| first(tools, |tool| named(tool, one_of, none_of), |tool| told(tool, new));
    find("reply respond answer", "draft all forward", false)
        .or_else(|| find("send", "draft all forward reply", true).filter(|_| !letter.to.is_empty()))
}

/// Whether mail can be read there.
pub fn offers_mail(tools: &[Value]) -> bool {
    lists(tools).is_some()
}

struct Mail {
    id: String,
    /// What it is called in its own head. Only the program of Nova says so.
    ext: Option<String>,
    from: String,
    subject: String,
    first: String,
    url: Option<String>,
}

/// Every mail in an answer, however deep it lies: as JSON, or as lines like `Subject: Hello`.
fn mails(answer: &Value) -> Vec<Mail> {
    let mut all = vec![];
    match body(answer) {
        Value::String(text) => all.extend(blocks(&text)),
        value => gather(&value, None, &mut all),
    }
    let mut had = HashSet::new();
    all.retain(|mail| had.insert(mail.id.clone()));
    all.truncate(MOST);
    all
}

fn gather(value: &Value, above: Option<&str>, all: &mut Vec<Mail>) {
    match value {
        Value::Array(list) => list.iter().for_each(|one| gather(one, above, all)),
        Value::Object(map) => {
            let id = one_of(value, &["id", "messageId", "message_id", "uid", "emailId", "threadId", "thread_id"]);
            if let Some(mail) = mail(value, id.as_deref().or(above)) {
                all.push(mail);
                return;
            }
            map.values().for_each(|one| gather(one, id.as_deref().or(above), all));
        }
        _ => {}
    }
}

fn one_of(value: &Value, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| match value.get(*name)? {
        Value::String(text) => Some(text.clone()).filter(|text| !text.trim().is_empty()),
        Value::Number(number) => Some(number.to_string()),
        // `{"name": .., "address": ..}`, as Microsoft has it one deeper.
        Value::Object(who) => {
            let who = who.get("emailAddress").unwrap_or(&value[*name]);
            let (name, at) = (one_of(who, &["name"]), one_of(who, &["address", "email"])?);
            Some(name.map_or_else(|| at.clone(), |name| format!("{name} <{at}>")))
        }
        _ => None,
    })
}

fn mail(value: &Value, id: Option<&str>) -> Option<Mail> {
    let from = one_of(value, &["from", "From", "sender", "Sender"])?;
    let subject = one_of(value, &["subject", "Subject"]);
    let first = ["snippet", "preview", "bodyPreview", "text", "plaintextBody", "body", "content", "summary"];
    let first = one_of(value, &first).unwrap_or_default();
    if subject.is_none() && first.is_empty() {
        return None;
    }
    let url = one_of(value, &["webLink", "url", "link", "permalink"]).filter(|url| url.starts_with("https://"));
    Some(Mail { id: id?.into(), ext: one_of(value, &["ext"]), from, subject: subject.unwrap_or_default(), first, url })
}

fn blocks(text: &str) -> Vec<Mail> {
    let mut all: Vec<Map<String, Value>> = vec![Map::new()];
    for line in text.lines() {
        let line = line.trim_start_matches(['-', '*', ' ']).trim();
        let Some((name, value)) = line.split_once(':') else { continue };
        let name = words(name).concat();
        let name = match name.as_str() {
            "id" | "messageid" | "uid" | "emailid" => "id",
            "from" | "sender" => "from",
            "subject" => "subject",
            "snippet" | "preview" | "body" => "snippet",
            _ => continue,
        };
        // A name that was there begins the next one.
        if all.last().is_some_and(|last| last.contains_key(name)) {
            all.push(Map::new());
        }
        if let Some(last) = all.last_mut() {
            last.insert(name.into(), value.trim().into());
        }
    }
    all.into_iter().map(Value::Object).filter_map(|one| mail(&one, one["id"].as_str())).collect()
}

/// `"Ada L." <ada@example.com>` as a name and an address.
fn who(from: &str) -> (String, String) {
    let (name, at) = from.rsplit_once('<').map_or(("", from), |(name, at)| (name, at.trim_end().trim_end_matches('>')));
    let at = at.trim();
    let is = at.contains('@') && !at.contains(|c: char| c.is_whitespace() || ",;<>\"".contains(c));
    let name = clean(name.trim().trim_matches('"'), 80);
    let name = if name.is_empty() { clean(if is { at } else { from }, 80) } else { name };
    (name, if is { at.into() } else { String::new() })
}

pub struct Mailbox {
    host: Weak<Host>,
    every: Duration,
    calls: Calls,
    /// Answers that a server refused, so they did not leave.
    refused: Mutex<HashSet<String>>,
}

impl Mailbox {
    pub fn new(host: Weak<Host>, every: Duration) -> Self {
        Self { host, every, calls: Calls::default(), refused: Mutex::default() }
    }

    /// Those whose mail the person wants here.
    fn servers(&self, host: &Arc<Host>) -> nova_store::Result<Vec<Server>> {
        self.calls.servers(host, |it| Which::of(it).is_none())
    }

    async fn read(&self, host: &Arc<Host>, it: &Server) -> Result<Vec<Found>, String> {
        let _one = host.at_mailbox_that_works(it).await?;
        let client = self.calls.client(host, it).await?;
        let (name, given) = lists(&client.tools).ok_or("It no longer provides email.")?;
        let came = self.calls.call(it, &client, name, &given).await.map_err(Fault::words)?;
        let found = |mail: Mail| {
            let (from, to) = who(&mail.from);
            let subject = clean(&mail.subject, 200);
            let title = if subject.is_empty() { "No subject".into() } else { subject.clone() };
            let mut card = Decision::new(DecisionId(Uuid::nil()), MAIL, title, clean(&mail.first, FIRST), 0);
            (card.from, card.url) = (from, mail.url);
            // By this it is the same letter as in the talks of the Inbox, and on another computer.
            card.same = mail.ext.filter(|_| it.reach.mailbox().is_some()).unwrap_or_default();
            // Some give all of it at once.
            card.whole = letters::whole(&mail.first);
            if card.whole == card.why {
                card.whole.clear();
            }
            card.choices = vec![Way::new("Done", Does::Back)];
            let again = subject.to_lowercase().starts_with("re:");
            let subject = if again { subject } else { format!("Re: {subject}") };
            let letter = Letter { server: it.id, id: mail.id, to, subject };
            card.replies = answers(&client.tools, &letter, "").is_some();
            let to = card.replies.then(|| serde_json::to_string(&letter).ok()).flatten();
            Found { to, ..Found::new(format!("{} {}", it.id, letter.id), card, vec![Deed::Nothing]) }
        };
        Ok(mails(&came).into_iter().map(found).collect())
    }
}

impl Source for Mailbox {
    fn name(&self) -> &'static str {
        MAIL
    }

    fn every(&self) -> (Duration, Duration) {
        (self.every, self.every * 5)
    }

    fn watch(&self, _: &[Rule], _: &mut Value) -> Result<Seen, Cannot> {
        let host = self.host.upgrade().ok_or(Cannot::NotHere)?;
        let all = self.servers(&host).map_err(|_| Cannot::Look)?;
        let mut seen = Seen { whole: true, ..Seen::default() };
        // One that does not work now is looked at again when it does.
        for it in all {
            match (it.works == Works::Yes).then(|| Handle::current().block_on(self.read(&host, &it))) {
                Some(Ok(found)) => seen.all.extend(found),
                Some(Err(_)) => {
                    seen.whole = false;
                    host.look_at_server(it.id);
                }
                None => seen.whole = false,
            }
        }
        Ok(seen)
    }

    fn whole(&self, to: &str) -> Option<String> {
        let letter: Letter = serde_json::from_str(to).ok()?;
        let host = self.host.upgrade()?;
        Handle::current().block_on(async {
            let it = self.servers(&host).ok()?.into_iter().find(|it| it.id == letter.server)?;
            let client = self.calls.client(&host, &it).await.ok()?;
            let (name, given) = reads(&client.tools, &letter.id)?;
            let came = self.calls.call(&it, &client, name, &given).await.ok()?;
            let all = mails(&came);
            let one = all.iter().find(|mail| mail.id == letter.id).or(all.last()).map(|mail| mail.first.clone());
            // Not as a list has it: only the words.
            Some(letters::whole(&one.unwrap_or_else(|| content_text(&came)))).filter(|words| !words.is_empty())
        })
    }

    fn answer(&self, out: &Out) -> Result<(), String> {
        let Out::Say { url, text } = out else { return Err("You can't do this with an email.".into()) };
        let go = async {
            let letter: Letter = serde_json::from_str(url).map_err(|_| Fault::Says("This isn't an email.".into()))?;
            let host = self.host.upgrade().ok_or_else(|| Fault::Says("Nova is closing.".into()))?;
            let it = self
                .servers(&host)
                .ok()
                .into_iter()
                .flatten()
                .find(|it| it.id == letter.server)
                .ok_or_else(|| Fault::Says("Its server is turned off or was removed.".into()))?;
            let client = self.calls.client(&host, &it).await.map_err(Fault::Says)?;
            let (name, given) = answers(&client.tools, &letter, text)
                .ok_or_else(|| Fault::Says("Its server can no longer send replies.".into()))?;
            self.calls.call(&it, &client, name, &given).await.map(drop)
        };
        Handle::current().block_on(go).map_err(|fault| {
            if !matches!(fault, Fault::Lost(_)) {
                lock(&self.refused).insert(format!("{url} {text}"));
            }
            fault.words()
        })
    }

    fn happened(&self, out: &Out, _: usize) -> Result<There, String> {
        let Out::Say { url, text } = out else { return Ok(There::No) };
        let refused = lock(&self.refused).remove(&format!("{url} {text}"));
        // To look into what was sent would need one more tool, and the person has their mailbox.
        Ok(if refused { There::No } else { There::Unknown })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn tool(name: &str, about: &str, args: &[(&str, &str)], must: &[&str]) -> Value {
        let all: Map<String, Value> =
            args.iter().map(|(name, kind)| ((*name).to_owned(), json!({"type": kind}))).collect();
        json!({"name": name, "description": about, "inputSchema": {"properties": all, "required": must}})
    }

    fn letter() -> Letter {
        Letter { server: ServerId::new(), id: "m1".into(), to: "ada@example.com".into(), subject: "Re: Paper".into() }
    }

    /// As servers that people use name their tools.
    #[test]
    fn the_tools_for_mail_are_found_by_what_they_say() {
        let gmail = [
            tool(
                "send_email",
                "Sends a new email",
                &[
                    ("to", "array"),
                    ("subject", "string"),
                    ("body", "string"),
                    ("inReplyTo", "string"),
                    ("threadId", "string"),
                ],
                &["to", "subject", "body"],
            ),
            tool("search_emails", "Searches for emails", &[("query", "string"), ("maxResults", "number")], &["query"]),
            tool("delete_email", "Deletes an email", &[("messageId", "string")], &["messageId"]),
        ];
        assert_eq!(lists(&gmail), Some(("search_emails", json!({"query": UNREAD, "maxResults": MOST}))));
        let to = json!({"to": ["ada@example.com"], "subject": "Re: Paper", "body": "Yes.", "inReplyTo": "m1"});
        assert_eq!(answers(&gmail, &letter(), "Yes."), Some(("send_email", to)));
        let outlook = [
            tool("listUnreadMessages", "Unread messages of an Outlook inbox", &[("top", "integer")], &[]),
            tool("draftReply", "Drafts a reply to an email", &[("id", "string"), ("body", "string")], &["id", "body"]),
            tool("replyAll", "Replies to all in an email", &[("id", "string"), ("body", "string")], &["id", "body"]),
            tool("replyToMail", "", &[("id", "string"), ("comment", "string")], &["id", "comment"]),
        ];
        assert_eq!(lists(&outlook), Some(("listUnreadMessages", json!({"top": MOST}))));
        let to = json!({"id": "m1", "comment": "Yes."});
        assert_eq!(answers(&outlook, &letter(), "Yes."), Some(("replyToMail", to)));
    }

    #[test]
    fn what_is_no_mail_or_wants_more_is_not_used() {
        for other in [
            tool("search_messages", "Searches a chat", &[("query", "string")], &["query"]),
            tool("search_emails", "", &[("query", "string"), ("account", "string")], &["query", "account"]),
            tool("list_email_labels", "", &[("query", "string")], &[]),
            tool("list_emails", "All of them, read or not", &[], &[]),
            json!({"name": "search_emails", "annotations": {"readOnlyHint": false},
                "inputSchema": {"properties": {"query": {"type": "string"}}}}),
        ] {
            assert_eq!(lists(&[other]), None);
        }
        let nobody = Letter { to: String::new(), ..letter() };
        let send = tool("send_email", "", &[("to", "string"), ("body", "string")], &["body"]);
        assert_eq!(answers(&[send], &nobody, "Yes."), None, "to nobody");
    }

    #[test]
    fn mails_are_read_however_they_come() {
        let as_text = |text: &str| json!({"content": [{"type": "text", "text": text}]});
        let line = "ID: m1\nSubject: Paper: 300 g?\nFrom: \"Ada L.\" <ada@example.com>\nDate: Mon\n\nID: m2\nSubject: Two\nFrom: b@example.com\n";
        let google = json!({"threads": [{"id": "t1", "messages": [
            {"id": "m1", "subject": "Paper: 300 g?", "sender": "\"Ada L.\" <ada@example.com>", "snippet": "Or 350?"},
            {"id": "m2", "subject": "Two", "sender": "b@example.com", "snippet": ""}]}]});
        let outlook = json!({"value": [
            {"id": "m1", "subject": "Paper: 300 g?", "from": {"emailAddress": {"name": "Ada L.", "address": "ada@example.com"}}},
            {"id": "m2", "subject": "Two", "from": {"emailAddress": {"address": "b@example.com"}}}]});
        let whole = json!({"structuredContent": outlook, "content": [{"type": "text", "text": "two mails"}]});
        for answer in [as_text(line), as_text(&google.to_string()), as_text(&outlook.to_string()), whole] {
            let all: Vec<_> = mails(&answer).into_iter().map(|mail| (mail.id, who(&mail.from), mail.subject)).collect();
            let who = |name: &str, at: &str| (name.to_owned(), at.to_owned());
            assert_eq!(
                all,
                [
                    ("m1".into(), who("Ada L.", "ada@example.com"), "Paper: 300 g?".into()),
                    ("m2".into(), who("b@example.com", "b@example.com"), "Two".into()),
                ]
            );
        }
        assert!(mails(&as_text("No messages found")).is_empty());
        assert_eq!(who("Ada <a@example.com, b@example.com>").1, "", "one address and nothing else");
    }
}
