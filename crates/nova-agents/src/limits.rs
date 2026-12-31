//! What is used of a plan, from the programs that have a command of their own for it. Nothing else of what they print is
//! kept: beside it may stand who is signed in.

use crate::{
    process::find,
    talk::text,
    words::{self, list},
};
use chrono::{DateTime, Months};
use nova_model::health::{Amount, Span, Theirs, Used, Who};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    env,
    path::Path,
    sync::LazyLock,
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub type Reads = fn(&Value) -> Option<Used>;

const DAY: u32 = 24 * 60;

/// What the names of accounts are made into numbers with. Without it nobody can try names out on them.
#[derive(Clone, Copy)]
pub struct Key([Uuid; 2]);

impl Key {
    pub fn new(it: [Uuid; 2]) -> Self {
        Self(it)
    }

    /// For what is compared and gone again with this program.
    pub fn passing() -> Self {
        static KEY: LazyLock<Key> = LazyLock::new(|| Key([Uuid::new_v4(), Uuid::new_v4()]));
        *KEY
    }

    fn number(self, name: &str) -> u64 {
        let all = Sha256::new().chain_update(self.0[0]).chain_update(self.0[1]).chain_update(name).finalize();
        all.iter().take(8).fold(0, |all, byte| all << 8 | u64::from(*byte))
    }
}

/// The names themselves end here.
pub fn who(key: Key, mail: &Value, org: &Value, plan: &Value) -> Option<Who> {
    let number =
        |it: &Value| Some(text(it).trim().to_lowercase()).filter(|it| !it.is_empty()).map(|it| key.number(&it));
    Some(Who { mail: number(mail)?, org: number(org), plan: number(plan) })
}

pub async fn asks(program: &Path, args: &[&str], reads: Reads) -> Option<Used> {
    match find(program)?.quietly().says(args, &env::temp_dir()).await {
        // Some answer in words and call that no mistake: "Usage limits are managed by your team."
        Ok(said) => serde_json::from_str(&said).ok().and_then(|it| reads(&it)).or_else(|| Some(no(&said))),
        Err(why) => Some(no(&why)).filter(|it| !it.no.is_empty()),
    }
}

fn no(said: &str) -> Used {
    let read = serde_json::from_str::<Value>(said).ok();
    // What was meant for a program is no sentence, also when it is cut off: who is signed in stands in it.
    let data = said.trim_start().starts_with(['{', '[']);
    let why = if data && read.as_ref().and_then(message).is_none() { String::new() } else { reason(said) };
    let no = match read {
        _ if !why.is_empty() => why,
        Some(it) if !it.is_string() => "It named no limit.".into(),
        None if data => "Its answer could not be read.".into(),
        _ => String::new(),
    };
    Used { no, ..Used::default() }
}

/// Devin shows its limits only in its own window. Neither a command nor its protocol has them.
pub fn devin() -> Used {
    Used { no: "Devin does not tell its limits. Type /usage in Devin.".into(), ..Used::default() }
}

fn message(said: &Value) -> Option<&str> {
    let all = [&said["error"]["message"], &said["error"], &said["message"], &said["response"]];
    all.into_iter().find_map(Value::as_str)
}

/// The first line of it that says something, without anything that could name a person or an account.
fn reason(why: &str) -> String {
    let said: Value = serde_json::from_str(why).unwrap_or_default();
    let why = message(&said).unwrap_or(why);
    let names = |word: &&str| {
        !word.contains('@') && !word.contains('/') && word.chars().filter(char::is_ascii_digit).count() < 5
    };
    let line = why.lines().map(str::trim).find(|it| it.chars().any(char::is_alphabetic)).unwrap_or_default();
    let line = line.strip_prefix("Error:").or(line.strip_prefix("error:")).unwrap_or(line);
    let line: Vec<_> = line.split_whitespace().filter(names).collect();
    line.join(" ").chars().take(200).collect()
}

/// In thousandths. Some write their numbers as words.
pub fn thousandths(it: &Value) -> Option<u64> {
    let it = it.as_f64().or_else(|| it.as_str()?.trim().parse().ok())?;
    (it.is_finite() && it >= 0.0).then(|| (it * 1e3).round() as u64)
}

fn percent(part: f64) -> u8 {
    (part * 100.0).clamp(0.0, 100.0).round() as u8
}

/// It says what is left. Its models are in groups, and each group has a week and five hours of its own.
pub fn antigravity(it: &Value) -> Option<Used> {
    // Of a stretch that nobody has begun it says one that would begin now, each time anew.
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |it| it.as_millis() as i64);
    let begun = |until: &i64, left: f64, minutes: Option<u32>| {
        let whole = minutes.map(|it| now + i64::from(it) * 60_000);
        left < 1.0 || whole.is_none_or(|it| (it - until).abs() > 60_000)
    };
    let mut spans = vec![];
    for group in list(&it["command"]["data"]["groups"]) {
        let name = text(&group["name"]);
        let model = name.strip_suffix(" Models").or(name.strip_suffix(" models")).unwrap_or(name);
        let mut its: Vec<_> = list(&group["buckets"])
            .iter()
            .filter_map(|it| {
                let left = it["remaining_fraction"].as_f64()?;
                let minutes = match text(&it["window"]) {
                    "weekly" => Some(7 * DAY),
                    "5h" => Some(5 * 60),
                    _ => None,
                };
                Some(Span {
                    minutes,
                    model: model.into(),
                    percent: percent(1.0 - left),
                    until: words::time(text(&it["reset_time"])).filter(|it| begun(it, left, minutes)),
                })
            })
            .collect();
        its.sort_by_key(|it| it.minutes);
        spans.append(&mut its);
    }
    (!spans.is_empty()).then(|| Used { spans, ..Used::default() })
}

pub fn grok(it: &Value) -> Option<Used> {
    let until = words::time(text(&it["resetsAt"]));
    let span = Span {
        minutes: match text(&it["period"]) {
            "daily" => Some(DAY),
            "weekly" => Some(7 * DAY),
            "monthly" => Some(until.and_then(month).unwrap_or(30 * DAY)),
            _ => None,
        },
        model: String::new(),
        percent: percent(it["usedPercent"].as_f64()? / 100.0),
        until,
    };
    Some(Used { spans: vec![span], plan: text(&it["plan"]).into(), ..Used::default() })
}

/// How long the month is that ends then: from the same day of the one before.
fn month(until: i64) -> Option<u32> {
    let until = DateTime::from_timestamp_millis(until)?;
    u32::try_from((until - until.checked_sub_months(Months::new(1))?).num_minutes()).ok()
}

/// It has no plan of its own, only those of the makers that it is signed in with.
pub fn omp(it: &Value) -> Option<Used> {
    let mut others: Vec<Theirs> = vec![];
    for report in list(&it["reports"]) {
        let (of, agent) = maker(text(&report["provider"]));
        let all: Vec<_> =
            list(&report["limits"]).iter().filter_map(|it| Some((span(it)?, text(&it["label"])))).collect();
        let amounts: Vec<_> = list(&report["limits"]).iter().filter_map(amount).collect();
        if all.is_empty() && amounts.is_empty() {
            continue;
        }
        // Two that nothing else tells apart have their whole names.
        let same = |a: &Span, b: &Span| (a.minutes, &a.model) == (b.minutes, &b.model);
        let named = |(it, label): &(Span, &str)| match all.iter().filter(|(other, _)| same(it, other)).count() {
            1 => it.clone(),
            _ => Span { model: (*label).into(), ..it.clone() },
        };
        let spans = all.iter().map(named).collect();
        let more = others
            .iter()
            .filter(|it| it.of == of || it.of.strip_prefix(&*of).is_some_and(|it| it.starts_with(' ')))
            .count();
        let meta = &report["metadata"];
        let plan = meta["subscriptionPlan"].as_str().or(meta["planType"].as_str()).unwrap_or_default();
        let of = if more > 0 { format!("{of} {}", more + 1) } else { of };
        // At OpenAI it names an organisation where the other side names none, and both name the plan.
        let org = if meta["planType"].is_string() { &Value::Null } else { &meta["orgId"] };
        let who = agent
            .zip(who(Key::passing(), &meta["email"], org, &meta["planType"]))
            .map(|(agent, who)| (agent.into(), who));
        others.push(Theirs { of, plan: plan.into(), spans, amounts, who, ..Theirs::default() });
    }
    (!others.is_empty()).then(|| Used { others, ..Used::default() })
}

/// What is counted in a unit of its own, or of which nobody says how much there is in all. The rest is a `span`.
fn amount(limit: &Value) -> Option<Amount> {
    let (it, window) = (&limit["amount"], &limit["window"]);
    let unit = Some(text(&it["unit"])).filter(|it| !matches!(*it, "percent" | "unknown")).unwrap_or_default();
    let [used, of, left] = ["used", "limit", "remaining"].map(|name| thousandths(&it[name]));
    let part = it["usedFraction"].is_number() || it["remainingFraction"].is_number() || of.is_some_and(|it| it > 0);
    if used.or(left).is_none() || it["unit"] == "percent" || (unit.is_empty() && part) {
        return None;
    }
    Some(Amount {
        name: text(&limit["label"]).into(),
        unit: unit.into(),
        used,
        of,
        left,
        minutes: minutes(window),
        until: window["resetsAt"].as_i64(),
    })
}

fn minutes(window: &Value) -> Option<u32> {
    window["durationMs"].as_u64().and_then(|it| u32::try_from(it / 60_000).ok())
}

fn span(limit: &Value) -> Option<Span> {
    if amount(limit).is_some() {
        return None;
    }
    let (amount, window) = (&limit["amount"], &limit["window"]);
    let part = amount["usedFraction"]
        .as_f64()
        .or_else(|| Some(1.0 - amount["remainingFraction"].as_f64()?))
        .or_else(|| Some(amount["used"].as_f64()? / amount["limit"].as_f64().filter(|it| *it > 0.0)?))?;
    // "Claude 7 Day (Fable)" counts only that model.
    let one = [&limit["scope"]["tier"], &limit["scope"]["modelId"]].iter().any(|it| it.is_string());
    let model = text(&limit["label"]).rsplit_once('(').filter(|_| one).map_or("", |(_, it)| it.trim_end_matches(')'));
    Some(Span {
        minutes: minutes(window),
        model: model.into(),
        percent: percent(part),
        until: window["resetsAt"].as_i64(),
    })
}

/// What a person calls it, and the agent that spends such a plan by itself.
fn maker(id: &str) -> (String, Option<&'static str>) {
<<<<<<< the-base
    let agent = match id {
        "anthropic" => "claude",
        "openai-codex" => "codex",
        // What Google gives to other programs is an allowance of its own.
        "antigravity-cli" => "antigravity",
        "github-copilot" => "copilot",
        "xai-oauth" => "grok",
        _ => return (nova_model::service(id), None),
||||||| 993d694b1b
    let known = match id {
        "anthropic" => ("Claude", "claude"),
        "openai-codex" => ("ChatGPT", "codex"),
        "google-antigravity" | "google-ai-ultra" => ("Antigravity", "antigravity"),
        "google-gemini-cli" => ("Gemini", "gemini"),
        "github-copilot" => ("GitHub Copilot", "copilot"),
        "xai-oauth" => ("Grok", "grok"),
        _ => ("", ""),
=======
    let known = match id {
        "anthropic" => ("Claude", "claude"),
        "openai-codex" => ("ChatGPT", "codex"),
        "google-antigravity" | "google-ai-ultra" => ("Antigravity", "antigravity"),
        "google-gemini-cli" => ("Gemini", "gemini"),
        "github-copilot" => ("GitHub Copilot", "copilot"),
        "xai-oauth" => ("Grok", "grok"),
        _ => return (called(id), None),
>>>>>>> as-it-was
    };
<<<<<<< the-base
    (nova_model::service(id), Some(agent))
||||||| 993d694b1b
    if !known.0.is_empty() {
        return (known.0.into(), Some(known.1));
    }
    let capital = |it: &str| it[..1].to_uppercase() + &it[1..];
    let words: Vec<_> = id.split('-').filter(|it| it.is_ascii() && !it.is_empty()).map(capital).collect();
    (words.join(" "), None)
=======
    (known.0.into(), Some(known.1))
}

/// A maker as it writes itself, by the id that OMP has for it.
pub(crate) fn called(id: &str) -> String {
    let known = match id {
        "aimlapi" => "AI/ML API",
        "cloudflare-ai-gateway" => "Cloudflare",
        "coreweave" => "CoreWeave",
        "deepinfra" => "DeepInfra",
        "deepseek" => "DeepSeek",
        "google-vertex" => "Google Vertex AI",
        "huggingface" => "Hugging Face",
        "litellm" => "LiteLLM",
        "llama.cpp" => "llama.cpp",
        "lm-studio" => "LM Studio",
        "minimax" | "minimax-cn" | "minimax-code" | "minimax-code-cn" => "MiniMax",
        "nanogpt" => "NanoGPT",
        "nvidia" => "NVIDIA",
        "openai" => "OpenAI",
        "openrouter" => "OpenRouter",
        "sambanova" => "SambaNova",
        "siliconflow" | "siliconflow-cn" => "SiliconFlow",
        "together" => "Together AI",
        "vercel-ai-gateway" => "Vercel",
        "vllm" => "vLLM",
        "xai" => "xAI",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    let capital = |it: &str| it[..1].to_uppercase() + &it[1..];
    let words: Vec<_> = id.split('-').filter(|it| it.is_ascii() && !it.is_empty()).map(capital).collect();
    words.join(" ")
>>>>>>> as-it-was
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn why_it_says_nothing_is_said_without_a_name() {
        assert_eq!(reason("\n\nError: Not signed in. Run `grok login`.\nmore"), "Not signed in. Run `grok login`.");
        assert_eq!(reason("Signed out: someone@example.com, account 81273645 in /a/home"), "Signed out: account in");
        assert_eq!(reason(r#"{"status": "ERROR", "error": "Too old."}"#), "Too old.");
        assert_eq!(reason(" \n---\n"), "");
    }

    #[test]
    fn what_is_left_is_said_as_what_is_used() {
        let bucket = |window: &str, left: f64| json!({"window": window, "remaining_fraction": left, "reset_time": "2026-12-27T10:00:00Z"});
        let group =
            |name: &str, week, five| json!({"name": name, "buckets": [bucket("weekly", week), bucket("5h", five)]});
        let all = json!([group("Gemini Models", 0.2, 1.0), group("Claude and GPT models", 1.0, 0.0)]);
        let said = antigravity(&json!({"command": {"data": {"groups": all}}})).unwrap();
        let said: Vec<_> = said.spans.iter().map(|it| (&*it.model, it.minutes.unwrap(), it.percent)).collect();
        let (one, two) = ("Gemini", "Claude and GPT");
        assert_eq!(said, [(one, 300, 0), (one, 10_080, 80), (two, 300, 100), (two, 10_080, 0)]);
        assert_eq!(antigravity(&json!({"status": "ERROR"})), None);
    }

    #[test]
    fn a_stretch_that_nobody_began_does_not_say_when_it_begins_anew() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64;
        let when = chrono::DateTime::from_timestamp_millis(now + 300 * 60_000).unwrap().to_rfc3339();
        let until = |left: f64| {
            let bucket = json!({"window": "5h", "remaining_fraction": left, "reset_time": when});
            let said = json!({"command": {"data": {"groups": [{"name": "Gemini Models", "buckets": [bucket]}]}}});
            antigravity(&said).unwrap().spans[0].until
        };
        assert_eq!((until(1.0), until(0.9).is_some()), (None, true));
    }

    #[test]
    fn who_answers_without_a_limit_says_so_in_its_words_or_in_ours() {
        let said = |it: &str| no(it).no;
        assert_eq!(said("Usage limits are managed by your team.\n"), "Usage limits are managed by your team.");
        assert_eq!(said(r#"{"reports": []}"#), "It named no limit.");
        assert_eq!(said(r#"{"error": {"message": "Too old."}}"#), "Too old.");
        assert_eq!(said(""), "");
        // As one that was cut off in the middle, in one line and in many.
        let house = r#"{"email":"someone@example.com","orgName":"The house of Someone"}"#;
        assert_eq!(said(house), "It named no limit.");
        let cut = r#"{"reports": [{"email": "someone@example.com", "orgName": "The house of Someone", "pl"#;
        assert_eq!(said(cut), "Its answer could not be read.");
        assert_eq!(said(&cut.replace(", ", ",\n  ").replace('{', "{\n")), "Its answer could not be read.");
    }

    #[test]
    fn a_month_is_as_long_as_the_one_that_ends_then() {
        let days = |until: &str| {
            grok(&json!({"period": "monthly", "usedPercent": 1, "resetsAt": until})).unwrap().spans[0].minutes.unwrap()
                / DAY
        };
        assert_eq!(["2027-01-01T00:00:00Z", "2027-03-09T10:00:00Z", "2026-12-01T00:00:00Z"].map(days), [31, 28, 30]);
    }

    /// Two with the same numbers can be two people, and one address can have two plans.
    #[test]
    fn only_names_that_both_say_prove_that_a_plan_is_the_same() {
        let is =
            |mail: &str, org: &str, plan: &str| who(Key::passing(), &json!(mail), &json!(org), &json!(plan)).unwrap();
        let mine = is("a@example.com", "one", "");
        assert_eq!(mine.same(is("A@example.com ", "one", "")), Some(true));
        assert_eq!(mine.same(is("a@example.com", "two", "")), Some(false));
        assert_eq!(mine.same(is("b@example.com", "one", "")), Some(false));
        assert_eq!(mine.same(is("a@example.com", "", "pro")), None);
        let plan = is("a@example.com", "", "pro");
        assert_eq!((plan.same(plan), plan.same(is("a@example.com", "", "team"))), (Some(true), None));
        assert_eq!(who(Key::passing(), &Value::Null, &json!("one"), &json!("pro")), None);
    }

    #[test]
    fn two_sign_ins_at_one_maker_and_two_limits_of_one_length_are_told_apart() {
        let limit = |label: &str, used: f64| json!({"label": label, "window": {"durationMs": 2_592_000_000_u64}, "amount": {"used": used, "limit": 50}});
        let report = |who: &str, limits: Value| json!({"provider": who, "limits": limits, "metadata": {"email": "a…"}});
        let twice = json!([limit("Cursor Models", 5.0), limit("Other Models", 25.0)]);
        let one = json!([limit("Monthly", 50.0)]);
        let none = json!([{"label": "Balance", "amount": {"unit": "usd"}}]);
        let all =
            [report("cursor", twice), report("cursor", one.clone()), report("some-plan", one), report("kimi", none)];
        let said = omp(&json!({"reports": all})).unwrap().others;
        let said: Vec<_> =
            said.iter().flat_map(|of| of.spans.iter().map(|it| (&*of.of, &*it.model, it.percent))).collect();
        let all = [
            ("Cursor", "Cursor Models", 10),
            ("Cursor", "Other Models", 50),
            ("Cursor 2", "", 100),
            ("Some Plan", "", 100),
        ];
        assert_eq!(said, all);
    }

    #[test]
    fn a_plan_that_counts_credits_or_requests_says_them_and_no_part_of_a_week() {
        let limit = |label: &str, amount: Value| json!({"label": label, "amount": amount, "window": {"durationMs": 2_592_000_000_u64, "resetsAt": 7}});
        let limits = json!([
            limit("Premium Requests", json!({"unit": "requests", "used": 120, "limit": 300, "usedFraction": 0.4})),
            limit("Balance", json!({"unit": "credits", "remaining": 42.5})),
            limit("Flex Credits", json!({"unit": "unknown", "used": 3, "remaining": 0})),
            limit("Weekly", json!({"unit": "percent", "used": 20, "limit": 100, "usedFraction": 0.2})),
            limit("Prompt Credits", json!({"unit": "unknown", "used": 5, "limit": 10, "usedFraction": 0.5})),
            limit("Nothing", json!({"unit": "credits"})),
        ]);
        let said =
            omp(&json!({"reports": [{"provider": "github-copilot", "limits": limits}]})).unwrap().others.remove(0);
        let amounts: Vec<_> = said.amounts.iter().map(|it| (&*it.name, &*it.unit, it.used, it.of, it.left)).collect();
        let all = [
            ("Premium Requests", "requests", Some(120_000), Some(300_000), None),
            ("Balance", "credits", None, None, Some(42_500)),
            ("Flex Credits", "", Some(3_000), None, Some(0)),
        ];
        assert_eq!(amounts, all);
        assert_eq!((said.amounts[0].minutes, said.amounts[0].until), (Some(30 * DAY), Some(7)));
        assert_eq!(said.spans.iter().map(|it| it.percent).collect::<Vec<_>>(), [20, 50]);
    }
}
