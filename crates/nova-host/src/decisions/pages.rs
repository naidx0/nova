//! A page that changed: a rule with an address in it. "Tell me when https://example.com/stock says "back in stock"."
//! With words in quotes it waits for those; without, for any other words than at the first look.

use super::{
    Deed,
    letters::unmarked,
    outside::{Cannot, Found, Seen, Source, clean},
};
use nova_changes::Program;
use nova_model::{Decision, DecisionId, Does, Kind, Profile, Rule, Way};
use serde_json::{Value, json};
use std::time::Duration;
use uuid::Uuid;

const MOST: &str = "4000000";
const AWAY: Duration = Duration::from_secs(25);

pub struct Pages {
    pub every: Duration,
}

impl Default for Pages {
    fn default() -> Self {
        Self { every: Duration::from_secs(600) }
    }
}

/// The address in a rule, if there is one.
pub fn address(rule: &str) -> Option<&str> {
    let word = rule.split_whitespace().find(|w| w.starts_with("https://") || w.starts_with("http://"))?;
    Some(word.trim_end_matches(['.', ',', ';', ')', '"']))
}

fn quoted(rule: &str) -> Option<&str> {
    let mut parts = rule.split(['"', '\u{201c}', '\u{201d}']);
    parts.nth(1).map(str::trim).filter(|words| !words.is_empty())
}

/// The words that a person reads on a page.
fn words(html: &str) -> Vec<String> {
    let lines = unmarked(html);
    let lines = lines.lines().map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "));
    lines.filter(|line| !line.is_empty()).collect()
}

fn mark(lines: &[String]) -> String {
    Uuid::new_v5(&Uuid::NAMESPACE_OID, lines.join("\n").as_bytes()).to_string()
}

impl Pages {
    fn fetch(url: &str) -> Option<Vec<String>> {
        let program = nova_changes::find("curl")?;
        let args = [
            "-q",
            "-sSfL",
            "--max-time",
            "20",
            "--max-redirs",
            "5",
            "--max-filesize",
            MOST,
            "--proto",
            "=http,https",
            "-A",
            "Mozilla/5.0 (compatible; Nova)",
            "--",
            url,
        ];
        let said = Program::new(program, &std::env::temp_dir()).say(&args, b"", AWAY).ok()?;
        said.status.success().then(|| words(&String::from_utf8_lossy(&said.out)))
    }
}

impl Source for Pages {
    fn name(&self) -> &'static str {
        "page"
    }

    fn every(&self) -> (Duration, Duration) {
        (self.every, self.every)
    }

    /// `memory` has for each rule its words and what the page said at the first look, line by line in short.
    fn watch(&self, rules: &[Rule], memory: &mut Value) -> Result<Seen, Cannot> {
        let mut seen = Seen { whole: true, ..Seen::default() };
        let mut known = json!({});
        for rule in rules {
            let Some(url) = address(&rule.text) else { continue };
            let key = rule.id.to_string();
            let old = memory[&key].take();
            let old = if old["rule"] == rule.text.as_str() { old } else { Value::Null };
            let Some(lines) = Self::fetch(url) else {
                // Away for now. What was found before still stands.
                seen.whole = false;
                known[&key] = old;
                continue;
            };
            let hash = |line: &String| mark(std::slice::from_ref(line));
            let now: Vec<String> = lines.iter().map(hash).collect();
            let first: Vec<String> = old["lines"]
                .as_array()
                .map_or_else(|| now.clone(), |all| all.iter().filter_map(|l| l.as_str().map(Into::into)).collect());
            let new = lines.iter().zip(&now).find(|(_, h)| !first.contains(h)).map(|(line, _)| line);
            let (found, key_mark) = match quoted(&rule.text) {
                Some(words) => {
                    let has = |line: &&String| line.to_lowercase().contains(&words.to_lowercase());
                    (lines.iter().find(has).map(|line| format!("It now says: \"{}\"", clean(line, 160))), String::new())
                }
                None => {
                    let what = match new {
                        Some(line) => format!("New on it: \"{}\"", clean(line, 160)),
                        None => "Some text was removed.".into(),
                    };
                    ((now != first).then_some(what), mark(&now))
                }
            };
            known[&key] = json!({"rule": rule.text, "lines": first});
            if let Some(why) = found {
                let site = url.split('/').nth(2).unwrap_or(url);
                let title =
                    if quoted(&rule.text).is_some() { "Found your text on the page" } else { "The page has changed" };
                let mut card = Decision::new(DecisionId(Uuid::nil()), "page", title, why, 0);
                card.from = clean(site, 60);
                card.url = Some(url.into());
                let page = Does::Open(Kind::Page { url: url.into(), profile: Profile::Mine });
                card.choices = vec![Way::new("Look at it", page), Way::new("All right", Does::Back)];
                seen.all.push(Found {
                    mark: key_mark,
                    ..Found::new(format!("{key} {}", rule.text), card, vec![Deed::Nothing, Deed::Nothing])
                });
            }
        }
        *memory = known;
        Ok(seen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_read_as_a_person_reads_it() {
        let html = "<!-- no --><head><style>a{}</style><SCRIPT>if (1 < 2) x()</SCRIPT></head>\
                    <h1>Oat  <b>milk</b></h1><p>Back &amp; in stock</p>";
        assert_eq!(words(html), ["Oat milk", "Back & in stock"]);
        assert_eq!(words("<p>In stock\nfrom <a>Monday</a> on <"), ["In stock from Monday on"]);
        assert_eq!(words("<script>forever"), Vec::<String>::new());
    }

    #[test]
    fn a_rule_with_an_address_is_a_page_to_watch() {
        let rule = "Tell me when https://example.com/milk says \"back in stock\".";
        assert_eq!((address(rule), quoted(rule)), (Some("https://example.com/milk"), Some("back in stock")));
        assert_eq!(address("Thursdays are fine for deliveries."), None);
    }
}
