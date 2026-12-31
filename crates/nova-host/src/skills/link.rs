//! Only the public GitHub API. The choice names a tree, never a moving branch or a download URL.
use super::{Host, Package, component, heading};
use nova_model::{No, NoCode, SkillLink, WorkspaceId};
use nova_store::no;
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::time::timeout;

const READ: Duration = Duration::from_secs(40);
const BYTES: usize = 8 << 20;
const CHOICES: usize = 32;
const FILES: usize = 128;

fn invalid() -> No {
    no(NoCode::Invalid, "Paste a public GitHub repository link or the link to a skill folder.")
}

fn failed() -> No {
    no(NoCode::Failed, "Nova could not read this public repository. Check its link and try again.")
}

fn smaller() -> No {
    no(NoCode::Invalid, "There is too much here. Open one skill folder and paste its link.")
}

fn unsafe_file() -> No {
    no(NoCode::Invalid, "Choose a skill with ordinary files. Nova cannot add links or files outside its folder.")
}

fn simple(part: &str) -> bool {
    component(part) && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn object(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

fn parse(text: &str) -> Result<(String, String, String), No> {
    let text = text.trim().trim_end_matches('/');
    let path = text.strip_prefix("https://github.com/").ok_or_else(invalid)?;
    if path.len() > 1536 || path.contains(['?', '#', '\\']) {
        return Err(invalid());
    }
    let path = percent_encoding::percent_decode_str(path).decode_utf8().map_err(|_| invalid())?;
    let all: Vec<_> = path.split('/').collect();
    let [owner, repo, rest @ ..] = &all[..] else { return Err(invalid()) };
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let (at, folder) = match rest {
        [] => ("HEAD", &[][..]),
        ["tree", at, folder @ ..] => (*at, folder),
        ["blob", at, folder @ .., "SKILL.md"] => (*at, folder),
        _ => return Err(invalid()),
    };
    if !simple(owner) || !simple(repo) || !simple(at) || !folder.iter().all(|p| component(p) || *p == ".agents") {
        return Err(invalid());
    }
    Ok((format!("{owner}/{repo}"), at.into(), folder.join("/")))
}

#[derive(Deserialize)]
struct Tree {
    sha: String,
    truncated: bool,
    tree: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    mode: String,
    sha: String,
    size: Option<usize>,
}

impl Tree {
    /// A nested example inside a skill is not another choice. The heading and the files come from one tree.
    fn choices(&self, folder: &str) -> Result<BTreeMap<String, String>, No> {
        let inside =
            |p: &str| folder.is_empty() || p == folder || p.strip_prefix(folder).is_some_and(|s| s.starts_with('/'));
        let mut candidates = std::collections::BTreeSet::new();
        for entry in &self.tree {
            let path = match entry.path.as_str() {
                "SKILL.md" => "",
                path => match path.strip_suffix("/SKILL.md") {
                    Some(p) => p,
                    None => continue,
                },
            };
            if inside(path) {
                candidates.insert(path);
            }
        }
        let mut dirs = BTreeMap::<String, String>::new();
        for path in candidates {
            if dirs.keys().any(|p| p.is_empty() || path.strip_prefix(p).is_some_and(|rest| rest.starts_with('/'))) {
                continue;
            }
            let sha = if path.is_empty() {
                &self.sha
            } else {
                &self.tree.iter().find(|e| e.path == path && e.mode == "040000").ok_or_else(failed)?.sha
            };
            if !object(sha) {
                return Err(failed());
            }
            dirs.insert(path.to_owned(), sha.clone());
            if dirs.len() > CHOICES {
                return Err(smaller());
            }
        }
        if dirs.is_empty() {
            return Err(no(NoCode::Missing, "There is no SKILL.md here. Choose a folder that has one."));
        }
        Ok(dirs)
    }

    fn files(&self, folder: &str) -> Result<BTreeMap<&str, &Entry>, No> {
        let mut all = BTreeMap::new();
        let mut left = BYTES;
        let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
        for entry in &self.tree {
            let Some(path) = entry.path.strip_prefix(&prefix) else { continue };
            if entry.mode == "040000" {
                continue;
            }
            if path.split('/').any(|p| matches!(p, "." | "..")) {
                return Err(unsafe_file());
            }
            // A repository can be a skill itself. Its hidden settings are not part of the skill.
            if path.split('/').any(|p| p.starts_with('.')) {
                continue;
            }
            if !matches!(&*entry.mode, "100644" | "100755")
                || !object(&entry.sha)
                || path.len() > 512
                || !path.split('/').all(component)
                || all.insert(path, entry).is_some()
            {
                return Err(unsafe_file());
            }
            left = left.checked_sub(entry.size.ok_or_else(failed)?).ok_or_else(smaller)?;
            if all.len() > FILES {
                return Err(smaller());
            }
        }
        Ok(all)
    }
}

struct Repo {
    site: String,
    raw: reqwest::Url,
    client: reqwest::Client,
}

fn wait_for_site(headers: &reqwest::header::HeaderMap) -> No {
    let header = |name: &str| headers.get(name).and_then(|s| s.to_str().ok());
    let retry = header("retry-after");
    let after = retry
        .and_then(|s| chrono::DateTime::parse_from_rfc2822(s).ok())
        .map(|t| t.to_utc())
        .or_else(|| chrono::DateTime::from_timestamp(header("x-ratelimit-reset")?.parse().ok()?, 0));
    let next = if let Some(seconds) = retry.and_then(|s| s.parse::<u64>().ok()) {
        let unit = if seconds == 1 { "second" } else { "seconds" };
        format!("Try again in {seconds} {unit}.")
    } else if let Some(at) = after {
        format!("Try again after {}.", at.format("%-d %b %Y at %H:%M UTC"))
    } else {
        "Try again later.".into()
    };
    no(NoCode::Failed, format!("GitHub asks us to wait. {next}"))
}

fn changed() -> No {
    no(NoCode::Late, "This skill changed. Look at it again before adding it.")
}

impl Repo {
    fn open(host: &Host, repo: &str) -> Result<Self, No> {
        if repo.split('/').count() != 2 || !repo.split('/').all(simple) {
            return Err(invalid());
        }
        let base = host.skill_site.as_deref().ok_or_else(failed)?;
        let raw = if base == "https://api.github.com" {
            format!("https://raw.githubusercontent.com/{repo}")
        } else {
            format!("{base}/raw/{repo}")
        };
        let http = nova_mcp::client::http(&raw).map_err(|why| no(NoCode::Failed, why))?;
        let raw = reqwest::Url::parse(&raw).map_err(|_| invalid())?;
        let client = http.user_agent("Nova").timeout(READ).build().map_err(|_| failed())?;
        Ok(Self { site: format!("{base}/repos/{repo}"), raw, client })
    }

    async fn read(request: reqwest::RequestBuilder, limit: usize) -> Result<Vec<u8>, No> {
        let mut response = request.send().await.map_err(|_| failed())?;
        if matches!(response.status().as_u16(), 403 | 429) {
            return Err(wait_for_site(response.headers()));
        }
        if !response.status().is_success() {
            return Err(failed());
        }
        let mut out = vec![];
        while let Some(chunk) = response.chunk().await.map_err(|_| failed())? {
            if out.len() + chunk.len() > limit {
                return Err(smaller());
            }
            out.extend_from_slice(&chunk);
        }
        Ok(out)
    }

    async fn commit(&self, at: &str) -> Result<String, No> {
        if object(at) {
            return Ok(at.to_owned());
        }
        let request =
            self.client.get(format!("{}/commits/{at}", self.site)).header("Accept", "application/vnd.github.sha");
        let bytes = Self::read(request, 128).await?;
        let id = std::str::from_utf8(&bytes).map_err(|_| failed())?.trim();
        if !object(id) {
            return Err(failed());
        }
        Ok(id.to_owned())
    }

    async fn tree(&self, at: &str) -> Result<Tree, No> {
        let request = self
            .client
            .get(format!("{}/git/trees/{at}?recursive=1", self.site))
            .header("Accept", "application/vnd.github+json");
        let bytes = Self::read(request, BYTES).await?;
        let tree: Tree = serde_json::from_slice(&bytes).map_err(|_| failed())?;
        if tree.truncated {
            return Err(smaller());
        }
        Ok(tree)
    }

    // Only the commit and tree consume API calls. The tree, not the download server, identifies the file.
    async fn blob(&self, commit: &str, folder: &str, path: &str, file: &Entry) -> Result<Vec<u8>, No> {
        let size = file.size.ok_or_else(failed)?;
        let mut url = self.raw.clone();
        {
            let mut parts = url.path_segments_mut().map_err(|_| invalid())?;
            parts.push(commit);
            if !folder.is_empty() {
                if folder.len() > 1536 || !folder.split('/').all(|p| p == ".agents" || component(p)) {
                    return Err(invalid());
                }
                parts.extend(folder.split('/'));
            }
            parts.extend(path.split('/'));
        }
        let bytes = Self::read(self.client.get(url), size).await?;
        let mut hash = sha1_smol::Sha1::from(format!("blob {size}\0"));
        hash.update(&bytes);
        if bytes.len() != size || hash.digest().to_string() != file.sha {
            return Err(changed());
        }
        Ok(bytes)
    }
}

impl Host {
    pub async fn skill_links(self: &Arc<Self>, workspace: WorkspaceId, link: &str) -> Result<Vec<SkillLink>, No> {
        let (repo, at, folder) = parse(link)?;
        self.skill_project(workspace)?;
        let source = Repo::open(self, &repo)?;
        timeout(READ, async {
            let commit = source.commit(&at).await?;
            let tree = source.tree(&commit).await?;
            let mut offers = vec![];
            for (folder, sha) in tree.choices(&folder)? {
                let files = tree.files(&folder)?;
                let body = source.blob(&commit, &folder, "SKILL.md", files.get("SKILL.md").ok_or_else(failed)?).await?;
                let (name, description) = heading(&body[..])
                    .ok()
                    .flatten()
                    .ok_or_else(|| no(NoCode::Invalid, "SKILL.md needs a name and a description at the top."))?;
                offers.push(SkillLink {
                    repo: repo.clone(),
                    commit: commit.clone(),
                    folder,
                    tree: sha,
                    name,
                    description,
                    files: files.len() as u32,
                });
            }
            Ok(offers)
        })
        .await
        .map_err(|_| failed())?
    }

    pub(super) async fn fetch_skill(&self, offer: &SkillLink) -> Result<Package, No> {
        if !object(&offer.tree) || !object(&offer.commit) {
            return Err(invalid());
        }
        let source = Repo::open(self, &offer.repo)?;
        timeout(READ, async {
            let tree = source.tree(&offer.tree).await?;
            let entries = tree.files("")?;
            if tree.sha != offer.tree || entries.len() != offer.files as usize || !entries.contains_key("SKILL.md") {
                return Err(changed());
            }
            let mut files = vec![];
            for (path, file) in entries {
                let bytes = source.blob(&offer.commit, &offer.folder, path, file).await?;
                if path == "SKILL.md"
                    && heading(&bytes[..]).ok().flatten() != Some((offer.name.clone(), offer.description.clone()))
                {
                    return Err(changed());
                }
                files.push((path.to_owned(), bytes, file.mode == "100755"));
            }
            Ok(Package { name: offer.name.clone(), files, at: None })
        })
        .await
        .map_err(|_| failed())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_skill_at_the_top_keeps_its_example_without_installing_repository_settings() {
        let sha = "a".repeat(40);
        let file = |path: &str| json!({"path":path,"sha":sha,"size":1,"mode":"100644"});
        let mut tree: Tree = serde_json::from_value(json!({
            "sha":sha,"truncated":false,
            "tree":[file("SKILL.md"),file(".gitignore"),file(".github/notes"),
            {"path":"examples/tiny","sha":sha,"mode":"040000"},file("examples/tiny/SKILL.md")]
        }))
        .expect("a public repository");
        let choices = tree.choices("").expect("the top folder");
        assert_eq!(choices.len(), 1, "a worked example must not become a choice");
        assert_eq!(choices.get(""), Some(&sha));
        let files = tree.files("").expect("two ordinary files");
        assert_eq!(files.keys().copied().collect::<Vec<_>>(), ["SKILL.md", "examples/tiny/SKILL.md"]);
        for path in ["../outside", "guide/../outside", "/top", "file.txt:notes", "script/CLOCK$/../elsewhere"] {
            tree.tree.push(serde_json::from_value(file(path)).expect("entry"));
            assert!(tree.files("").is_err(), "{path}");
            tree.tree.pop();
        }
    }
}
