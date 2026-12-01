//! A Slack workspace export (Admin > Import/Export data): `users.json`, `channels.json` (and `groups.json`, `mpims.json`,
//! `dms.json`) and one folder per channel holding `YYYY-MM-DD.json`. One document per channel and day, so a day's
//! conversation is read in order, threads indented under their parent.
//!
//! Public channels are readable by everyone in the space; a private channel, group or DM carries the tag
//! `slack:<name>`, which only a seat given that tag reads.
use super::days_from_civil;
use crate::corpus::{Adapter, Document, Pull};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub struct SlackExport {
    pub root: PathBuf,
}

fn json(path: &Path) -> Option<Value> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > super::FILE_MAX {
        return None;
    }
    crate::json_from_slice(&std::fs::read(path).ok()?).ok()
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

/// `<@U1>`, `<#C1|name>`, `<https://x|label>`, `<https://x>`, `<!here>` and the three entities, as plain text.
pub(crate) fn unslack(text: &str, users: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('>') else {
            out.push_str(&rest[i..]);
            rest = "";
            break;
        };
        let inner = &rest[i + 1..i + j];
        let (head, label) = inner.split_once('|').map_or((inner, ""), |(a, b)| (a, b));
        if let Some(id) = head.strip_prefix('@') {
            out.push('@');
            out.push_str(
                users
                    .get(id)
                    .map_or(if label.is_empty() { id } else { label }, String::as_str),
            );
        } else if let Some(chan) = head.strip_prefix('#') {
            out.push('#');
            out.push_str(if label.is_empty() { chan } else { label });
        } else if let Some(special) = head.strip_prefix('!') {
            out.push('@');
            out.push_str(if label.is_empty() { special } else { label });
        } else if label.is_empty() {
            out.push_str(head);
        } else {
            out.push_str(&format!("{label} ({head})"));
        }
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn day_start_ms(date: &str) -> i64 {
    let n = |r: std::ops::Range<usize>| date.get(r).and_then(|p| p.parse::<i64>().ok());
    match (n(0..4), n(5..7), n(8..10)) {
        (Some(y), Some(m), Some(d)) => days_from_civil(y, m, d) * 86_400_000,
        _ => 0,
    }
}

impl Adapter for SlackExport {
    fn kind(&self) -> &'static str {
        "slack_export"
    }

    fn pull(&self, _cursor: &str) -> Result<Pull, String> {
        if !self.root.is_dir() {
            return Err(format!("{}: not a folder", self.root.display()));
        }
        let mut users: BTreeMap<String, String> = BTreeMap::new();
        if let Some(Value::Array(list)) = json(&self.root.join("users.json")) {
            for u in &list {
                let name = [
                    s(&u["profile"], "display_name"),
                    s(u, "real_name"),
                    s(u, "name"),
                ]
                .into_iter()
                .find(|n| !n.is_empty())
                .unwrap_or("");
                users.insert(s(u, "id").to_string(), name.to_string());
            }
        }
        // channel folder name -> private?
        let mut private: BTreeMap<String, bool> = BTreeMap::new();
        for (file, is_private) in [
            ("channels.json", false),
            ("groups.json", true),
            ("mpims.json", true),
            ("dms.json", true),
        ] {
            if let Some(Value::Array(list)) = json(&self.root.join(file)) {
                for c in &list {
                    let name = if s(c, "name").is_empty() {
                        s(c, "id")
                    } else {
                        s(c, "name")
                    };
                    let is_private = is_private
                        || c.get("is_private")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                    if !name.is_empty() {
                        private.insert(name.to_string(), is_private);
                    }
                }
            }
        }
        let mut docs = vec![];
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(&self.root)
            .map_err(|e| e.to_string())?
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect();
        dirs.sort();
        for dir in dirs {
            let chan = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            // A folder the channel files do not list is read as private: the safe reading of an unknown.
            let is_private = private.get(&chan).copied().unwrap_or(true);
            let acl = if is_private {
                format!("slack:{chan}")
            } else {
                String::new()
            };
            let mut days: Vec<PathBuf> = std::fs::read_dir(&dir)
                .map_err(|e| e.to_string())?
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect();
            days.sort();
            for day in days {
                let date = day
                    .file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let Some(Value::Array(msgs)) = json(&day) else {
                    continue;
                };
                let mut lines: Vec<String> = vec![];
                let mut who: Vec<String> = vec![];
                for m in &msgs {
                    let sub = s(m, "subtype");
                    if matches!(
                        sub,
                        "channel_join"
                            | "channel_leave"
                            | "channel_topic"
                            | "channel_purpose"
                            | "channel_name"
                    ) {
                        continue;
                    }
                    let text = unslack(s(m, "text"), &users);
                    let files: Vec<&str> = m
                        .get("files")
                        .and_then(Value::as_array)
                        .map(|f| {
                            f.iter()
                                .map(|x| s(x, "name"))
                                .filter(|n| !n.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    if text.trim().is_empty() && files.is_empty() {
                        continue;
                    }
                    let id = s(m, "user");
                    let name = users
                        .get(id)
                        .cloned()
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| {
                            if s(m, "username").is_empty() {
                                id.to_string()
                            } else {
                                s(m, "username").to_string()
                            }
                        });
                    if !name.is_empty() && !who.contains(&name) {
                        who.push(name.clone());
                    }
                    let secs = s(m, "ts")
                        .split('.')
                        .next()
                        .and_then(|t| t.parse::<i64>().ok())
                        .unwrap_or(0);
                    let hm = format!("{:02}:{:02}", secs % 86_400 / 3600, secs % 3600 / 60);
                    let reply = !s(m, "thread_ts").is_empty() && s(m, "thread_ts") != s(m, "ts");
                    let mut line = format!(
                        "{}[{hm}] {name}: {}",
                        if reply { "  > " } else { "" },
                        text.trim()
                    );
                    if !files.is_empty() {
                        line.push_str(&format!(" [file: {}]", files.join(", ")));
                    }
                    lines.push(line);
                }
                if lines.is_empty() {
                    continue;
                }
                docs.push(Document {
                    ext_id: format!("slack:{chan}:{date}"),
                    title: format!("#{chan} {date}"),
                    author: who.join(", "),
                    ts: day_start_ms(&date),
                    url: String::new(),
                    acl: acl.clone(),
                    text: lines.join("\n"),
                });
            }
        }
        Ok(Pull {
            docs,
            cursor: String::new(),
            more: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::adapters::temp;
    use crate::corpus::{CorpusStore, Reader};

    fn export() -> PathBuf {
        let d = temp("slack");
        std::fs::write(
            d.join("users.json"),
            r#"[{"id":"U1","name":"ann","real_name":"Ann Lee","profile":{"display_name":""}},
                {"id":"U2","name":"bob","real_name":"Bob Ray","profile":{"display_name":"bobby"}}]"#,
        )
        .unwrap();
        std::fs::write(
            d.join("channels.json"),
            r#"[{"id":"C1","name":"general"},{"id":"C2","name":"leads","is_private":true}]"#,
        )
        .unwrap();
        std::fs::create_dir_all(d.join("general")).unwrap();
        std::fs::create_dir_all(d.join("leads")).unwrap();
        std::fs::create_dir_all(d.join("ghost")).unwrap();
        std::fs::write(
            d.join("general/2026-11-12.json"),
            r#"[{"user":"U1","text":"Release <@U2> the <https://x.io/notes|notes> &amp; deploy","ts":"1794470400.000100","thread_ts":"1794470400.000100"},
                {"user":"U2","text":"on it","ts":"1794470460.000200","thread_ts":"1794470400.000100"},
                {"user":"U1","subtype":"channel_join","text":"joined","ts":"1794470500.0"}]"#,
        )
        .unwrap();
        std::fs::write(
            d.join("leads/2026-11-12.json"),
            r#"[{"user":"U1","text":"layoffs plan","ts":"1794470400.0"}]"#,
        )
        .unwrap();
        std::fs::write(
            d.join("ghost/2026-11-12.json"),
            r#"[{"user":"U2","text":"orphan chatter","ts":"1794470400.0"}]"#,
        )
        .unwrap();
        d
    }

    #[test]
    fn a_channel_day_reads_in_order_with_names_links_and_threads() {
        let pull = SlackExport { root: export() }.pull("").unwrap();
        let g = pull
            .docs
            .iter()
            .find(|d| d.ext_id == "slack:general:2026-11-12")
            .unwrap();
        assert_eq!(g.title, "#general 2026-11-12");
        assert_eq!(g.author, "Ann Lee, bobby");
        assert_eq!(
            g.text,
            "[08:00] Ann Lee: Release @bobby the notes (https://x.io/notes) & deploy\n  > [08:01] bobby: on it"
        );
        assert_eq!(g.acl, "");
        assert_eq!(g.ts, 1_794_441_600_000);
    }

    #[test]
    fn private_and_unlisted_channels_need_their_tag() {
        let mut s = CorpusStore::memory().unwrap();
        s.sync(&SlackExport { root: export() }, "slack", "", "", 1)
            .unwrap();
        let none = Reader::default();
        assert!(s
            .search("layoffs", &none, None, 500)
            .unwrap()
            .hits
            .is_empty());
        assert!(s
            .search("orphan", &none, None, 500)
            .unwrap()
            .hits
            .is_empty());
        assert_eq!(s.search("deploy", &none, None, 500).unwrap().hits.len(), 1);
        let leads = Reader::new(["slack:leads"]);
        let f = s.search("layoffs", &leads, None, 500).unwrap();
        assert_eq!(f.hits.len(), 1);
        assert!(s
            .search("orphan", &leads, None, 500)
            .unwrap()
            .hits
            .is_empty());
        // The whole document is behind the same door.
        let id = f.hits[0].doc_id;
        assert!(s.read_doc(id, &none).unwrap().is_none());
        assert!(s.read_doc(id, &leads).unwrap().is_some());
    }

    #[test]
    fn a_missing_folder_is_an_error_not_an_empty_success() {
        assert!(SlackExport {
            root: PathBuf::from("/nonexistent/slack")
        }
        .pull("")
        .is_err());
    }
}
