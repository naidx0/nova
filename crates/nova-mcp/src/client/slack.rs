//! Slack as a server like any other. Its own is only for programs in its shop, so the few tools that Nova has for it are
//! here, over the calls that Slack describes for everybody (docs.slack.dev). What it answers comes in one shape, with names
//! in place of numbers. A `place` is a talk: a channel, or a channel and the first message of a thread in it.

use super::{Address, Answer, Fault, MOST as LONGEST, plain, redact, sent, silent, unzipped};
use reqwest::{StatusCode, header::CONTENT_TYPE};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, PoisonError},
    time::Duration,
};
use tokio::time::{sleep, timeout};
use url::form_urlencoded;

pub(super) use nova_model::servers::is_slack as is;

/// Slack gives so many at once.
const MOST: u64 = 100;
/// So many people one answer asks the names of.
const NAMES: usize = 60;
/// Longer than this nobody waits when it was asked too often.
const PATIENCE: u64 = 5;
const DAY: i64 = 24 * 60 * 60;

/// Who the person is there, and the names that were asked for.
#[derive(Default)]
pub(super) struct Known {
    me: Mutex<Option<String>>,
    names: Mutex<HashMap<String, Name>>,
}

#[derive(Clone, Default)]
struct Name {
    name: String,
    robot: bool,
}

pub(super) fn tools() -> Value {
    let tool = |name: &str, about: &str, reads: bool, must: &[&str], given: Value| {
        json!({"name": name, "description": about, "annotations": {"readOnlyHint": reads, "destructiveHint": false},
            "inputSchema": {"type": "object", "properties": given, "required": must}})
    };
    let limit = json!({"type": "integer", "description": "How many at most, up to 100."});
    let place =
        json!({"type": "string", "description": "The `place` of a message or a channel, as the other tools give it."});
    json!([
        tool(
            "slack_search",
            "Finds messages in Slack, the newest first. Slack's own words work: from:, in:, after:2026-12-01, has:link.",
            true,
            &["query"],
            json!({"query": {"type": "string"}, "limit": limit})
        ),
        tool(
            "slack_for_me",
            "What was said to the person in Slack since a moment: direct messages, where somebody named them, and answers below what they wrote.",
            true,
            &["since"],
            json!({"since": {"type": "integer", "description": "Milliseconds since 1970."}})
        ),
        tool(
            "slack_read",
            "Reads a channel, a direct message or a message with all its answers in Slack, the newest last.",
            true,
            &["place"],
            json!({"place": place, "limit": limit,
                "since": {"type": "integer", "description": "Only what is newer than this, in milliseconds since 1970."}})
        ),
        tool(
            "slack_channels",
            "The channels and direct messages in Slack that the person is in.",
            true,
            &[],
            json!({})
        ),
        tool(
            "slack_say",
            "Says something in Slack in the name of the person: in a channel, a direct message, or below a message as an answer.",
            false,
            &["place", "text"],
            json!({"place": place, "text": {"type": "string"}})
        ),
    ])
}

fn says(words: impl Into<String>) -> Fault {
    Fault::Says(words.into())
}

fn text<'a>(of: &'a Value, name: &str) -> &'a str {
    of[name].as_str().unwrap_or_default()
}

/// `1508284197.000015` is a moment, and what the message is called.
fn at(ts: &str) -> i64 {
    let (secs, rest) = ts.split_once('.').unwrap_or((ts, ""));
    let part = rest.get(..3).and_then(|it| it.parse::<i64>().ok()).unwrap_or(0);
    secs.parse::<i64>().unwrap_or(0) * 1000 + part
}

/// The day before this moment as Slack wants it, for `after:` leaves its own day out.
fn day_before(ms: i64) -> String {
    // Days since 1970 as a date (Howard Hinnant's `civil_from_days`).
    let z = (ms / 1000).div_euclid(DAY) - 1 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{month:02}-{day:02}", yoe + era * 400 + i64::from(month <= 2))
}

/// Everybody who is named in what somebody wrote.
fn named(words: &str) -> impl Iterator<Item = &str> {
    words.split("<@").skip(1).filter_map(|it| it.split(['>', '|']).next())
}

/// What somebody wrote, as people read it: `<@U1>` is a name, `<https://a.b|here>` a link with its words.
fn read(words: &str, name: impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(words.len());
    let mut rest = words;
    while let Some((before, more)) = rest.split_once('<') {
        out += before;
        let Some((mark, after)) = more.split_once('>') else {
            out.push('<');
            rest = more;
            continue;
        };
        let (what, label) = mark.split_once('|').map_or((mark, ""), |it| it);
        match (what.chars().next(), label) {
            (Some('@'), _) => out += &format!("@{}", name(&what[1..])),
            (Some('#'), "") => out += what,
            (Some('#'), label) => out += &format!("#{label}"),
            (Some('!'), "") => out += &format!("@{}", what[1..].split('^').next().unwrap_or_default()),
            (Some('!'), label) => out += label,
            (_, "") => out += what,
            (_, label) if what.ends_with(label) => out += what,
            (_, label) => out += &format!("{label} ({what})"),
        }
        rest = after;
    }
    out += rest;
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// The words of a message, or what else is in it.
fn words(it: &Value) -> String {
    let all = |name: &str, of: &[&str]| -> Vec<String> {
        let first = |one: &Value| of.iter().map(|key| text(one, key)).find(|it| !it.is_empty()).map(str::to_owned);
        it[name].as_array().into_iter().flatten().filter_map(first).collect()
    };
    let own = text(it, "text");
    if !own.trim().is_empty() {
        return own.into();
    }
    let rest = [all("attachments", &["text", "fallback", "title"]), all("files", &["title", "name"])].concat();
    rest.join("\n")
}

/// The channel and the thread of a place.
fn split(place: &str) -> Result<(&str, Option<&str>), Fault> {
    let (channel, thread) = place.split_once(':').map_or((place, None), |(a, b)| (a, Some(b)));
    let good = |it: &str| !it.is_empty() && it.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
    if good(channel) && thread.is_none_or(good) {
        Ok((channel, thread))
    } else {
        Err(says("There is no such place in Slack."))
    }
}

/// The thread that stands in the address of a message.
fn thread_of(link: &str) -> Option<&str> {
    link.split(['?', '&']).find_map(|it| it.strip_prefix("thread_ts=")).filter(|it| !it.is_empty())
}

impl Address {
    /// What an agent or the Inbox asks of it, as the protocol has it.
    pub(super) async fn slack(&self, line: &Value, silence: Duration) -> Answer {
        let params = &line["params"];
        let does = async {
            match line["method"].as_str().unwrap_or_default() {
                "initialize" => {
                    self.who().await?;
                    Ok(json!({"protocolVersion": params["protocolVersion"], "capabilities": {"tools": {}}}))
                }
                "tools/list" => Ok(json!({"tools": tools()})),
                "tools/call" => {
                    let came = self.does(text(params, "name"), &params["arguments"]).await?;
                    let words = came.as_str().map_or_else(|| came.to_string(), str::to_owned);
                    Ok(json!({"content": [{"type": "text", "text": words}]}))
                }
                _ => Err(says("Nova does not do this.")),
            }
        };
        timeout(silence, does).await.map_err(|_| silent(silence))?
    }

    async fn does(&self, name: &str, given: &Value) -> Answer {
        let limit = given["limit"].as_u64().unwrap_or(30).clamp(1, MOST);
        match name {
            "slack_search" => {
                let (all, more) = self.finds(text(given, "query"), limit).await?;
                Ok(json!({"messages": self.shown(all).await?, "more": more}))
            }
            "slack_for_me" => self.for_me(given["since"].as_i64().unwrap_or(0)).await,
            "slack_read" => {
                let place = text(given, "place");
                let (channel, thread) = split(place)?;
                let (method, limit) = match thread {
                    // A thread comes from its beginning, and the newest is what one wants.
                    Some(_) => ("conversations.replies", 2 * MOST),
                    None => ("conversations.history", limit),
                };
                let mut asks = vec![("channel", channel.to_owned()), ("limit", limit.to_string())];
                asks.extend(thread.map(|it| ("ts", it.to_owned())));
                let since = given["since"].as_i64().filter(|it| *it > 0);
                asks.extend(since.map(|it| ("oldest", format!("{}.{:03}000", it / 1000, it % 1000))));
                let mut came = self.calls(method, &asks).await?;
                let mut all: Vec<Value> = came["messages"].as_array_mut().map(std::mem::take).unwrap_or_default();
                all.sort_by_key(|it| at(text(it, "ts")));
                let all = all.split_off(all.len().saturating_sub(given["limit"].as_u64().unwrap_or(MOST) as usize));
                let whole = |mut it: Value| {
                    it["channel"] = json!({"id": channel});
                    (it, place.to_owned())
                };
                Ok(json!({"messages": self.shown(all.into_iter().map(whole).collect()).await?}))
            }
            "slack_channels" => {
                let asks = [
                    ("types", "public_channel,private_channel,mpim,im".to_owned()),
                    ("exclude_archived", "true".into()),
                    ("limit", (2 * MOST).to_string()),
                ];
                let came = self.calls("users.conversations", &asks).await?;
                let all: Vec<&Value> = came["channels"].as_array().into_iter().flatten().collect();
                self.learn(all.iter().map(|it| text(it, "user"))).await?;
                let one = |it: &&Value| {
                    let (name, _) = self.place_name(it);
                    json!({"place": it["id"], "name": name, "about": it["purpose"]["value"]})
                };
                Ok(json!({"channels": all.iter().map(one).collect::<Vec<_>>()}))
            }
            "slack_say" => {
                let words = text(given, "text");
                if words.trim().is_empty() {
                    return Err(says("There is nothing to say."));
                }
                let (channel, thread) = split(text(given, "place"))?;
                let words = words.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                let mut asks = vec![("channel", channel.to_owned()), ("text", words)];
                asks.extend(thread.map(|it| ("thread_ts", it.to_owned())));
                self.calls("chat.postMessage", &asks).await?;
                Ok("It is there.".into())
            }
            _ => Err(says("There is no such tool.")),
        }
    }

    /// Four questions, because Slack has no one for all of it. Each message once.
    async fn for_me(&self, since: i64) -> Answer {
        let (me, day) = (self.who().await?, day_before(since));
        let (mut all, mut more) = (HashMap::new(), false);
        // Last what the person said: in one of these talks it is an answer, and anywhere else it is no news.
        for what in [format!("with:<@{me}>"), "to:me".into(), format!("<@{me}>"), "from:me".into()] {
            let (found, rest) = self.finds(&format!("{what} after:{day}"), MOST).await?;
            let own = what == "from:me";
            more |= rest && !own;
            let places: HashSet<String> = all.keys().map(|(place, _): &(String, String)| place.clone()).collect();
            let new = |(it, place): &(Value, String)| {
                at(text(it, "ts")) >= since && (!own || !is_channel(it) || places.contains(place))
            };
            let news = found.into_iter().filter(new);
            all.extend(news.map(|it| ((it.1.clone(), text(&it.0, "ts").to_owned()), it)));
        }
        let mut all: Vec<_> = all.into_values().collect();
        all.sort_by_key(|it| at(text(&it.0, "ts")));
        Ok(json!({"messages": self.shown(all).await?, "more": more}))
    }

    /// What fits these words, each with its place, and whether there is more.
    async fn finds(&self, query: &str, limit: u64) -> Result<(Vec<(Value, String)>, bool), Fault> {
        let asks = [
            ("query", query.to_owned()),
            ("sort", "timestamp".into()),
            ("sort_dir", "desc".into()),
            ("count", limit.to_string()),
        ];
        let mut came = self.calls("search.messages", &asks).await?;
        let found = &mut came["messages"];
        let all: Vec<Value> = found["matches"].as_array_mut().map(std::mem::take).unwrap_or_default();
        let more = found["total"].as_u64().is_some_and(|total| total > all.len() as u64);
        let place = |it: Value| {
            let channel = text(&it["channel"], "id");
            let own = !is_channel(&it);
            let place = match thread_of(text(&it, "permalink")) {
                Some(thread) => format!("{channel}:{thread}"),
                None if own => channel.to_owned(),
                // An answer to it goes below it.
                None => format!("{channel}:{}", text(&it, "ts")),
            };
            (it, place)
        };
        Ok((all.into_iter().filter(|it| !text(&it["channel"], "id").is_empty()).map(place).collect(), more))
    }

    /// Messages as Nova and agents read them.
    async fn shown(&self, all: Vec<(Value, String)>) -> Result<Vec<Value>, Fault> {
        let me = self.who().await?;
        let texts: Vec<String> = all.iter().map(|it| words(&it.0)).collect();
        // First those who wrote, then who is only named.
        let wrote = all.iter().flat_map(|(it, _)| [text(it, "user"), text(&it["channel"], "name")]);
        self.learn(wrote.chain(texts.iter().flat_map(|it| named(it)))).await?;
        let one = |((it, place), words): ((Value, String), String)| {
            let user = text(&it, "user");
            let known = self.name(user);
            let robot = known.robot || user.is_empty() || !it["bot_id"].is_null();
            let own = [known.name.as_str(), text(&it, "username"), user, "Somebody"];
            let who = own.into_iter().find(|it| !it.is_empty()).unwrap_or_default();
            let (name, kind) = self.place_name(&it["channel"]);
            let ts = text(&it, "ts");
            json!({
                "id": format!("{}:{ts}", text(&it["channel"], "id")), "place": place, "placeName": name, "kind": kind,
                "author": who, "authorId": if user.is_empty() { who } else { user }, "robot": robot, "mine": user == me,
                "createdAt": at(ts), "body": read(&words, |id| self.shown_name(id)), "url": it["permalink"],
            })
        };
        Ok(all.into_iter().zip(texts).map(one).filter(|it| !text(it, "body").trim().is_empty()).collect())
    }

    /// What people call a channel, and what kind it is.
    fn place_name(&self, it: &Value) -> (String, &'static str) {
        let name = text(it, "name");
        if text(it, "id").starts_with('D') || it["is_im"] == true {
            let user = [text(it, "user"), name].into_iter().find(|it| !it.is_empty()).unwrap_or_default();
            return (if user.is_empty() { String::new() } else { self.shown_name(user) }, "direct");
        }
        if let Some(all) = name.strip_prefix("mpdm-") {
            let all = all.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('-');
            return (all.replace("--", ", "), "group");
        }
        (if name.is_empty() { String::new() } else { format!("#{name}") }, "channel")
    }

    fn name(&self, id: &str) -> Name {
        let names = self.slack.as_ref().map(|it| it.names.lock().unwrap_or_else(PoisonError::into_inner));
        names.and_then(|all| all.get(id).cloned()).unwrap_or_default()
    }

    fn shown_name(&self, id: &str) -> String {
        Some(self.name(id).name).filter(|it| !it.is_empty()).unwrap_or_else(|| id.to_owned())
    }

    /// Asks who these are, those that nobody asked for yet. One that Slack does not know keeps its number.
    async fn learn(&self, all: impl Iterator<Item = &str>) -> Result<(), Fault> {
        let is_person =
            |it: &str| it.len() > 6 && it.starts_with(['U', 'W']) && it.chars().all(|c| c.is_ascii_alphanumeric());
        let mut new: Vec<&str> = vec![];
        for id in all.filter(|it| is_person(it)) {
            if new.len() < NAMES && !new.contains(&id) && self.name(id).name.is_empty() {
                new.push(id);
            }
        }
        for id in new {
            let came = match self.calls("users.info", &[("user", id.to_owned())]).await {
                Ok(came) => came,
                Err(Fault::Says(_)) => continue,
                Err(why) => return Err(why),
            };
            let (it, profile) = (&came["user"], &came["user"]["profile"]);
            let all =
                [text(profile, "display_name"), text(profile, "real_name"), text(it, "real_name"), text(it, "name")];
            let Some(name) = all.into_iter().find(|it| !it.trim().is_empty()) else { continue };
            let name = Name { name: name.trim().into(), robot: it["is_bot"] == true || id == "USLACKBOT" };
            if let Some(slack) = &self.slack {
                slack.names.lock().unwrap_or_else(PoisonError::into_inner).insert(id.into(), name);
            }
        }
        Ok(())
    }

    async fn who(&self) -> Result<String, Fault> {
        let Some(slack) = &self.slack else { return Err(says("This is not Slack.")) };
        let had = slack.me.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(me) = had {
            return Ok(me);
        }
        let came = self.calls("auth.test", &[]).await?;
        let me = text(&came, "user_id").to_owned();
        if me.is_empty() {
            return Err(says("Slack did not say who you are."));
        }
        *slack.me.lock().unwrap_or_else(PoisonError::into_inner) = Some(me.clone());
        Ok(me)
    }

    /// One call. It says in its answer whether it went well, and never with a status.
    async fn calls(&self, method: &str, asks: &[(&str, String)]) -> Answer {
        let (mut renewed, mut waited) = (false, false);
        loop {
            let access = self.access().clone().ok_or(Fault::SignIn)?;
            let form = form_urlencoded::Serializer::new(String::new()).extend_pairs(asks).finish();
            let call = self.http.post(format!("{}/{method}", self.url)).bearer_auth(&access.bearer);
            let call = call.header(CONTENT_TYPE, "application/x-www-form-urlencoded; charset=utf-8").body(form);
            // The Inbox asks for the same hundreds of messages at every look, and zipped they are less than a quarter.
            let mut came = sent(call.header("Accept-Encoding", "gzip")).await.map_err(|e| Fault::Lost(plain(&e)))?;
            if came.status() == StatusCode::TOO_MANY_REQUESTS {
                let wait =
                    came.headers().get("Retry-After").and_then(|it| it.to_str().ok()?.parse().ok()).unwrap_or(60);
                if waited || wait > PATIENCE {
                    return Err(says("Slack was asked too often. Try again in a minute."));
                }
                waited = true;
                sleep(Duration::from_secs(wait)).await;
                continue;
            }
            if !came.status().is_success() {
                return Err(Fault::Lost(format!("Slack answers with the error {}.", came.status().as_u16())));
            }
            let mut bytes = Vec::new();
            while let Some(more) = came.chunk().await.map_err(|e| Fault::Lost(plain(&e)))? {
                bytes.extend_from_slice(&more);
                if bytes.len() > LONGEST {
                    return Err(says("The answer was too long."));
                }
            }
            let mut came: Value = serde_json::from_reader(unzipped(&bytes, LONGEST as u64)).unwrap_or_default();
            redact(&mut came, &access.bearer);
            if came["ok"] == true {
                return Ok(came);
            }
            return Err(match text(&came, "error") {
                // The engine asks for the next key. When there is none it says in the row of Slack that one has to sign in.
                "token_expired" | "token_revoked" | "invalid_auth" | "not_authed" | "account_inactive" => {
                    let Some(renew) = self.renew.as_ref().filter(|_| !renewed) else { return Err(Fault::SignIn) };
                    renewed = true;
                    self.renewed(&access, renew).await?;
                    continue;
                }
                "missing_scope" => says("Slack has not allowed this yet. Sign in again."),
                "not_in_channel" => says("You are not in this channel."),
                "channel_not_found" | "thread_not_found" => says("There is no such place in Slack."),
                "is_archived" => says("This channel is closed."),
                "" => Fault::Lost("Slack gave no answer that Nova can read.".into()),
                why => says(format!("Slack says no: {}.", why.replace('_', " "))),
            });
        }
    }
}

/// Of what is found: everybody in the channel reads it, and not only who is in this talk.
fn is_channel(it: &Value) -> bool {
    let channel = &it["channel"];
    text(it, "type") != "im"
        && !text(channel, "id").starts_with('D')
        && channel["is_im"] != true
        && channel["is_mpim"] != true
        && !text(channel, "name").starts_with("mpdm-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_somebody_wrote_reads_as_people_read_it() {
        let name = |id: &str| if id == "U0000ADA" { "Ada Byron".into() } else { id.into() };
        for (from, to) in [
            ("Can <@U0000ADA> look?", "Can @Ada Byron look?"),
            ("<!here> see <#C1|design> and <#C2>", "@here see #design and #C2"),
            (
                "<https://a.example/x|the plan> or <https://b.example>",
                "the plan (https://a.example/x) or https://b.example",
            ),
            ("<http://a.example|a.example>", "http://a.example"),
            ("a &lt; b &amp;&amp; c &gt; d", "a < b && c > d"),
            ("<!subteam^S1|@crew> 1 < 2", "@crew 1 < 2"),
            ("&amp;lt;", "&lt;"),
        ] {
            assert_eq!(read(from, name), to);
        }
        assert_eq!(named("<@U1> and <@U2|bob>").collect::<Vec<_>>(), ["U1", "U2"]);
    }

    #[test]
    fn a_moment_and_the_day_before_it() {
        assert_eq!(at("1508284197.000015"), 1_508_284_197_000);
        assert_eq!(at("1508284197.250015"), 1_508_284_197_250);
        for (ms, day) in [(0, "1969-12-31"), (1_709_251_200_000, "2024-02-29"), (1_798_675_200_000, "2026-12-30")] {
            assert_eq!(day_before(ms), day);
        }
    }

    #[test]
    fn a_place_is_a_channel_or_a_thread_in_it() {
        assert_eq!(split("C1").unwrap(), ("C1", None));
        assert_eq!(split("C1:17.5").unwrap(), ("C1", Some("17.5")));
        for no in ["", ":1", "C1:", "C1&x=1", "../x"] {
            assert!(split(no).is_err(), "{no}");
        }
        assert_eq!(thread_of("https://a.slack.com/archives/C1/p17?thread_ts=17.5&cid=C1"), Some("17.5"));
        assert_eq!(thread_of("https://a.slack.com/archives/C1/p17"), None);
    }
}
