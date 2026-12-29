//! Installed with Nova. A server may describe its tools but cannot change the policy or the Inbox recipe.

use serde::Deserialize;
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashSet},
    sync::LazyLock,
};

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub auth: Auth,
    #[serde(default)]
    pub url: String,
    /// Other published regions and earlier addresses. Never move a saved sign-in.
    #[serde(default)]
    pub alternates: BTreeMap<String, String>,
    pub header: Option<String>,
    pub reason: Option<String>,
    #[serde(default)]
    pub site: String,
    pub homepage: Option<String>,
    pub inbox: Option<Inbox>,
    /// No service starts with permission to write.
    #[serde(default)]
    pub agents: Policy,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Auth {
    /// The MCP challenge leads to registration and PKCE. Nova never asks for an account password.
    Oauth,
    None,
    Bearer,
    Header,
    Mailbox,
    Github,
    Slack,
    Unavailable,
}

#[derive(Default, Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    #[default]
    Ask,
    ReadOnly,
}

/// Readers understand the shape of an answer. Names, possible actions and allowed links belong to the service.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Reader {
    Issues,
    Pages,
    Errors,
    Deployments,
    Messages,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Inbox {
    pub reader: Reader,
    pub sites: Vec<String>,
    #[serde(default)]
    pub scoped: bool,
    pub tools: BTreeMap<String, Vec<String>>,
    pub reply_to: Option<String>,
    /// When present the service must support the exact discussion, even if it also accepts page comments.
    pub thread_by: Option<String>,
    #[serde(default)]
    pub reply_fields: Vec<String>,
    pub inspect_by: Option<String>,
}

pub static FEATURED: LazyLock<Vec<Entry>> =
    LazyLock::new(|| serde_json::from_str(include_str!("services.json")).expect("the installed services"));

/// Reviewed remote servers, installed with the app.
pub static REGISTRY: LazyLock<Vec<Entry>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../registry.json")).expect("the installed registry"));

fn locked_hosts(registry: &[Entry]) -> HashSet<&str> {
    FEATURED
        .iter()
        .chain(registry)
        .filter(|s| s.agents == Policy::ReadOnly)
        .flat_map(|s| std::iter::once(&s.url).chain(s.alternates.keys()))
        .filter_map(|url| url.strip_prefix("https://")?.split('/').next())
        .collect()
}

pub(super) static LOCKED: LazyLock<HashSet<&str>> = LazyLock::new(|| locked_hosts(&REGISTRY));

/// Match only a published HTTPS host. Keep the path as written, including case and escapes.
pub fn endpoint_key(url: &str) -> Option<Cow<'_, str>> {
    let base = url.split(['?', '#']).next()?.trim_end_matches('/');
    let rest = base.strip_prefix("https://")?;
    let authority = rest.split('/').next()?;
    let host = authority.strip_suffix(":443").unwrap_or(authority);
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)) {
        return None;
    }
    if host == authority && !host.bytes().any(|b| b.is_ascii_uppercase()) {
        return Some(Cow::Borrowed(base));
    }
    Some(Cow::Owned(format!("https://{}{}", host.to_ascii_lowercase(), &rest[authority.len()..])))
}

impl Entry {
    pub fn key_header(&self) -> Option<&str> {
        match self.auth {
            Auth::Bearer => Some("Authorization"),
            Auth::Header => self.header.as_deref(),
            _ => None,
        }
    }

    /// A service's own web pages may be hosted anywhere below its domain. Only its MCP endpoint gets an Inbox.
    pub fn endpoint(&self, url: &str) -> bool {
        if self.url.is_empty() {
            return false;
        }
        let Some(path) = endpoint_key(url) else { return false };
        let base = self.url.trim_end_matches('/');
        path == base
            || self.alternates.contains_key(path.as_ref())
            || self.inbox.as_ref().is_some_and(|i| i.scoped)
                && path.strip_prefix(base).is_some_and(|tail| {
                    tail.starts_with('/')
                        && tail.split('/').skip(1).all(|s| {
                            !s.is_empty()
                                && s != "."
                                && s != ".."
                                && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
                        })
                })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_installed_descriptions_are_complete_and_unambiguous() {
        let (mut ids, mut urls, mut names) = (HashSet::new(), HashSet::new(), HashSet::new());
        for entry in FEATURED.iter() {
            assert!(ids.insert(&entry.id) && names.insert(entry.name.to_lowercase()), "{}", entry.id);
            assert!(!entry.site.is_empty() && !entry.description.is_empty());
            assert_eq!(entry.auth == Auth::Unavailable, entry.reason.is_some());
            assert_eq!(entry.auth == Auth::Header, entry.header.is_some());
            if matches!(entry.auth, Auth::Unavailable | Auth::Github | Auth::Mailbox) {
                assert!(entry.url.is_empty() && entry.inbox.is_none());
                continue;
            }
            assert!(entry.url.starts_with("https://") && urls.insert(&entry.url));
            assert!(entry.endpoint(&entry.url));
            for (url, name) in &entry.alternates {
                assert!(!name.is_empty() && names.insert(name.to_lowercase()));
                assert!(entry.auth == Auth::Oauth && entry.inbox.is_none());
                assert!(urls.insert(url) && entry.endpoint(url));
                assert_eq!(endpoint_key(url).as_deref(), Some(url.as_str()));
            }
            let Some(feed) = entry.inbox.as_ref() else { continue };
            assert!(!feed.sites.is_empty() && !feed.tools.is_empty());
            assert_eq!(feed.reply_to.is_some(), feed.tools.contains_key("reply"));
            assert_eq!(feed.reply_to.is_some(), !feed.reply_fields.is_empty());
            assert!(feed.thread_by.is_none() || feed.reply_to.is_some());
            assert!(
                feed.reply_fields
                    .iter()
                    .all(|field| matches!(field.as_str(), "body" | "content" | "text" | "markdown" | "richtext"))
            );
            assert_eq!(feed.inspect_by.is_some(), feed.tools.contains_key("change"));
            for names in feed.tools.values() {
                assert!(!names.is_empty());
                for name in names {
                    assert!(!name.is_empty() && name.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
                }
            }
        }
    }

    #[test]
    fn a_read_only_registry_service_stays_read_only() {
        let mut data: serde_json::Value = serde_json::from_str(include_str!("../registry.json")).unwrap();
        let it = data.as_array_mut().unwrap().iter_mut().find(|item| item["id"] == "microsoft-learn").unwrap();
        let entry = |value: &serde_json::Value| serde_json::from_value::<Entry>(value.clone()).unwrap();
        let restricted = |it: &Entry| locked_hosts(std::slice::from_ref(it)).contains("learn.microsoft.com");
        assert!(!restricted(&entry(it)));
        it["agents"] = "read_only".into();
        assert!(restricted(&entry(it)));
        it["alternates"] = serde_json::json!({"https://previous.invalid/mcp": "Earlier address"});
        assert!(locked_hosts(&[entry(it)]).contains("previous.invalid"));
    }

    #[test]
    fn a_typo_cannot_silently_widen_a_permission() {
        let all = include_str!("services.json");
        for changed in [all.replace("read_only", "read"), all.replace("reply_to", "replyto")] {
            assert!(serde_json::from_str::<Vec<Entry>>(&changed).is_err());
        }
    }
}
