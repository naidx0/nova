//! What OpenCode 2.7 may do, put together as packages/core/src/config.ts, config/plugin/agent.ts, permission.ts and
//! managed-policy.ts do it at anomalyco/opencode v2.7.0: the person's file, that of the project, then the environment. The
//! last rule that matches counts, those of one agent come behind those of all, and of the policies the first file wins.
use serde_json::{Value, json};
use std::{env, fs};

/// Its files, and whether the person once said "always" to all.
pub struct Rules(Vec<Value>, bool);

fn list<'a>(of: &'a Value, what: &str) -> impl DoubleEndedIterator<Item = &'a Value> {
    of[what].as_array().into_iter().flatten()
}

fn is_like(text: &str, pattern: &str) -> bool {
    if pattern.strip_suffix(" *") == Some(text) {
        return true;
    }
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap();
    let Some(mut rest) = text.strip_prefix(first) else { return false };
    let all: Vec<_> = parts.collect();
    let Some((last, middle)) = all.split_last() else { return rest.is_empty() };
    for part in middle {
        let Some(at) = rest.find(part) else { return false };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

impl Rules {
    pub fn read() -> Self {
        let beside = |name: &str| env::current_exe().unwrap().with_file_name(name);
        let files = ["person.json", "project.json"].map(|name| fs::read_to_string(beside(name)).ok());
        let given = env::var("OPENCODE_CONFIG_CONTENT").ok().filter(|_| !beside("ignores").is_file());
        let all = files.into_iter().chain([given]).flatten();
        Self(all.filter_map(|text| serde_json::from_str(&text).ok()).collect(), beside("always").is_file())
    }

    /// Those that one can choose, by their names in the files.
    pub fn agents(&self) -> Vec<String> {
        let all = self.0.iter().filter_map(|it| it["agents"].as_object()).flatten();
        all.filter(|(_, it)| it["mode"] == "primary").map(|(name, _)| name.clone()).collect()
    }

    /// "allow", "ask" or "deny".
    pub fn say(&self, agent: &str, action: &str, resource: &str) -> &'static str {
        let mut rules = vec![json!({"action": "*", "resource": "*", "effect": "allow"})];
        if agent == "explore" {
            rules.push(json!({"action": "*", "resource": "*", "effect": "deny"}));
            for action in ["shell", "read", "external_directory"] {
                rules.push(json!({"action": action, "resource": "*", "effect": "allow"}));
            }
        }
        rules.extend(self.0.iter().flat_map(|it| list(it, "permissions")).cloned());
        rules.extend(self.0.iter().flat_map(|it| list(&it["agents"][agent], "permissions")).cloned());
        let is = |it: &&Value| {
            is_like(action, it["action"].as_str().unwrap()) && is_like(resource, it["resource"].as_str().unwrap())
        };
        let effect = rules.iter().rfind(is).map_or("ask", |it| it["effect"].as_str().unwrap());
        // The first file counts most, and in one file the last line.
        let decided = |what: &str| {
            let mut all = self.0.iter().flat_map(|it| list(it, "policies").rev());
            let value = format!("{action}:{resource}");
            let it = all.find(|it| it["action"] == what && is_like(&value, it["resource"].as_str().unwrap()));
            it.is_some_and(|it| it["effect"] == "deny")
        };
        if effect == "deny" || decided("tool.use") {
            "deny"
        } else if effect == "ask" && !self.1 || decided("experimental.tool.auto") {
            "ask"
        } else {
            "allow"
        }
    }
}
