//! A `gh` that knows only what a file says, for tests. `<folder>/gh.json` is GitHub: what the one question gives
//! (`data`), `involves` all that concerns the person, and beside it `comments` and `diffs` by address, and `runs` by number (`run_attempt`, `status`). `gh.log` has a line for each thing that was done there.
//!
//! `does` in that file says how it goes: `out` (nobody is signed in), `no` (it refuses), `lost` (it is done and the answer
//! gets lost), `slow` (it takes a second before and after it is done, time enough to die in between). Who changes the file
//! holds `gh.lock` meanwhile. `refuses` is a run that does not start again. For `gh auth status` there are also `away` (no network), `mixed` (one of two accounts ran out), `old` (the same, and that one is in use) and `hangs`.
//!
//! For the changes of a folder: `pulls` are pull requests as the long question gives them, `open` is what `gh pr list` says,
//! `logs` what each job wrote, by its number.

use super::github::GitHub;
use nova_changes::{Gh, Heard, NO_GH, Result};
use nova_model::{No, NoCode};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    thread::sleep,
    time::Duration,
};

pub struct PretendGh {
    folder: PathBuf,
}

impl PretendGh {
    pub fn source(folder: &Path, every: Duration) -> GitHub<Self> {
        let gh = Self { folder: folder.into() };
        GitHub {
            gh,
            folder: folder.into(),
            every: (every, every),
            lasts: Duration::from_millis(100),
            sign_in: "echo Welcome",
            had: Default::default(),
            last: Default::default(),
        }
    }

    /// The same for the changes of a folder, when there is a file.
    pub fn program(folder: &Path) -> Option<Arc<dyn Gh>> {
        folder.join("gh.json").is_file().then(|| Arc::new(Self { folder: folder.into() }) as _)
    }

    fn read(&self) -> Option<Value> {
        serde_json::from_slice(&fs::read(self.folder.join("gh.json")).ok()?).ok()
    }

    fn write(&self, all: &Value, line: &str) {
        let part = self.folder.join("gh.json.part");
        let _ = fs::write(&part, all.to_string());
        let _ = fs::rename(part, self.folder.join("gh.json"));
        if let Ok(mut log) = OpenOptions::new().create(true).append(true).open(self.folder.join("gh.log")) {
            let _ = log.write_all(format!("{line}\n").as_bytes());
        }
    }
}

fn said(code: i32, out: &str, err: &str) -> Result<Heard> {
    Ok(Heard { code, out: out.into(), err: err.into() })
}

impl Gh for PretendGh {
    fn say(&self, _: &Path, args: &[&str], input: &str) -> Result<Heard> {
        // Each is a program that starts, with the real one. `gh.asked` counts them where somebody put it.
        if let Ok(mut asked) = OpenOptions::new().append(true).open(self.folder.join("gh.asked")) {
            let _ = asked.write_all(b"gh\n");
        }
        let mut all = self.read().ok_or_else(|| No { code: NoCode::Missing, words: NO_GH.into() })?;
        let does = all["does"].as_str().unwrap_or("").to_owned();
        if args[..] == ["auth", "status"] {
            // As the real one says it, with the name of an account that nobody may see.
            return match &*does {
                "out" => said(1, "", "You are not logged into any GitHub hosts. To log in, run: gh auth login"),
                // One of its two accounts ran out, and that is an error of all of it.
                "mixed" | "old" => said(
                    1,
                    "github.com\n  \u{2713} Logged in to github.com account someone (keyring)\n  - Active account: true",
                    "  X Failed to log in to github.com account an-other (keyring)\n  - The token in keyring is invalid.",
                ),
                "away" => said(1, "", "X Timeout trying to log in to github.com account someone (keyring)"),
                "hangs" => {
                    sleep(Duration::from_secs(5));
                    said(0, "", "")
                }
                _ => said(0, "Logged in to github.com account someone (keyring)", ""),
            };
        }
        if args[..2] == ["auth", "logout"] {
            all["does"] = "out".into();
            self.write(&all, &args.join(" "));
            return said(0, "", "Logged out of github.com account someone");
        }
        if does == "out" {
            return said(4, "", "To get started with GitHub CLI, please run: gh auth login");
        }
        if does == "old" {
            return said(1, "", "gh: Bad credentials (HTTP 401)");
        }
        let after = |name: &str| args.iter().find_map(|a| a.strip_prefix(name)).unwrap_or_default().to_owned();
        let flag = |name: &str| args.iter().skip_while(|a| **a != name).nth(1).copied().unwrap_or_default();
        let (query, id, url_arg, talk_arg) = (after("query="), after("id="), after("url="), after("talk="));
        if args[0] == "api" {
            if let Some(job) = args[1].strip_suffix("/logs") {
                let log = all["logs"][job.rsplit('/').next().unwrap_or_default()].as_str();
                return log.map_or_else(|| said(1, "", "HTTP 410: Gone"), |log| said(0, log, ""));
            }
            if let Some(job) = args[1].strip_suffix("/rerun").and_then(|it| it.rsplit('/').next()) {
                if does == "no" {
                    return said(1, "", "GraphQL: Resource not accessible");
                }
                let checks = all["pulls"].as_array_mut().into_iter().flatten().filter_map(|it| {
                    it.pointer_mut("/commits/nodes/0/commit/statusCheckRollup/contexts/nodes")?.as_array_mut()
                });
                let is = |it: &&mut Value| {
                    it["detailsUrl"].as_str().is_some_and(|url| url.ends_with(&format!("/job/{job}")))
                };
                checks.flatten().filter(is).for_each(|it| it["status"] = "IN_PROGRESS".into());
                self.write(&all, &format!("rerun {job}"));
                return said(0, "{}", "");
            }
            if let Some(run) = args[1].strip_prefix("repos/") {
                return said(0, &all["runs"][run.rsplit('/').next().unwrap_or_default()].to_string(), "");
            }
            if !url_arg.is_empty() {
                let it = all["pulls"].as_array().into_iter().flatten().find(|it| it["url"] == url_arg);
                return said(0, &json!({"data": {"resource": it}}).to_string(), "");
            }
            if !talk_arg.is_empty() {
                if does == "no" {
                    return said(1, "", "GraphQL: Resource not accessible");
                }
                let settles = !query.contains("addPull");
                let mine = json!({"author": {"login": "kim"}, "body": input, "createdAt": "2026-12-23T12:00:00Z", "viewerDidAuthor": true});
                let talks = all["pulls"]
                    .as_array_mut()
                    .into_iter()
                    .flatten()
                    .filter_map(|it| it["reviewThreads"]["nodes"].as_array_mut())
                    .flatten();
                for it in talks.filter(|it| it["id"] == talk_arg.as_str()) {
                    if settles {
                        it["isResolved"] = (!query.contains("unresolve")).into();
                    } else if let Some(nodes) = it["comments"]["nodes"].as_array_mut() {
                        nodes.push(mine.clone());
                    }
                }
                self.write(
                    &all,
                    &format!("{} {talk_arg} {}", if settles { "settle" } else { "answer" }, input.replace('\n', " / ")),
                );
                return said(0, "{}", "");
            }
            let by_id = query.contains("nodes(ids:");
            // The cards and the Inbox in one question.
            let both = query.contains("review-requested:@me");
            if by_id || query.contains("involves:@me") {
                if does == "no" && both {
                    let no = json!({"path": ["search"], "type": "RATE_LIMITED", "message": "API rate limit exceeded"});
                    return said(
                        1,
                        &json!({"data": all["data"], "errors": [no]}).to_string(),
                        "gh: API rate limit exceeded",
                    );
                }
                if does == "no" {
                    let no = json!({"errors": [{"type": "RATE_LIMITED", "message": "API rate limit exceeded"}]});
                    return said(1, &no.to_string(), "gh: API rate limit exceeded");
                }
                let mut it = all["involves"].take();
                if let Some(it) = it.as_array_mut() {
                    it.retain(|it| !by_id || query.contains(&it["id"].to_string()));
                    // As there, another one with each change.
                    it.iter_mut().for_each(|it| it["updatedAt"] = it.to_string().into());
                }
                let mut data = if by_id { json!({"nodes": it}) } else { json!({"search": {"nodes": it}}) };
                if let (true, Some(data), Some(more)) = (both, data.as_object_mut(), all["data"].as_object()) {
                    data.extend(more.clone());
                }
                return said(0, &json!({"data": data}).to_string(), "");
            }
            if !query.starts_with("mutation") {
                if !id.is_empty() {
                    let of = |name: &str| all["data"][name]["nodes"].as_array().cloned().unwrap_or_default();
                    let mut it =
                        of("asked").into_iter().find(|it| it["id"] == id).unwrap_or(json!({"state": "CLOSED"}));
                    it["latestOpinionatedReviews"] = json!({"nodes": [all["approved"][&id]]});
                    return said(0, &json!({"data": {"node": it}}).to_string(), "");
                }
                return said(0, &json!({"data": all["data"]}).to_string(), "");
            }
        }
        if args[..2] == ["pr", "list"] {
            return said(0, &if all["open"].is_array() { all["open"].to_string() } else { "[]".into() }, "");
        }
        if args[..2] == ["pr", "view"] {
            if args.contains(&"--jq") {
                let url = all["pulls"].as_array().into_iter().flatten().next().and_then(|it| it["url"].as_str());
                return url.map_or_else(|| said(1, "", "no pull requests found for branch"), |url| said(0, url, ""));
            }
            let url = args[2];
            let state = all["states"][url].as_str().unwrap_or("OPEN");
            let comments = if all["comments"][url].is_array() { all["comments"][url].clone() } else { json!([]) };
            let mut it = json!({"state": state, "comments": comments, "title": "", "body": ""});
            // More of it, for whoever shows it whole.
            if let (Some(it), Some(more)) = (it.as_object_mut(), all["views"][url].as_object()) {
                it.extend(more.clone());
            }
            return said(0, &it.to_string(), "");
        }
        if args[..2] == ["pr", "diff"] {
            return all["diffs"][args[2]].as_str().map_or_else(|| said(1, "", "no diff"), |lines| said(0, lines, ""));
        }
        let in_pulls = args[..2] == ["pr", "create"]
            || args[..2] == ["pr", "ready"]
            || (matches!(args[..2], ["pr", "comment" | "merge"])
                && all["pulls"].as_array().is_some_and(|p| p.iter().any(|it| it["url"] == args[2])));
        if in_pulls {
            if does == "no" {
                return said(1, "", "GraphQL: Resource not accessible");
            }
            if !all["pulls"].is_array() {
                all["pulls"] = json!([]);
            }
            let Some(pulls) = all["pulls"].as_array_mut() else { return said(1, "", "nothing") };
            let (mut out, mut line) = (String::new(), format!("{} {}", args[1], input.replace('\n', " / ")));
            if args[..2] == ["pr", "create"] {
                out = format!("https://example.com/shop/pull/{}", pulls.len() + 7);
                pulls.push(json!({"url": out, "number": pulls.len() + 7, "title": flag("--title"), "body": input, "state": "OPEN",
                    "headRefName": flag("--head"), "baseRefName": flag("--base")}));
            } else if args[..2] == ["pr", "comment"] {
                let mine = json!({"author": {"login": "kim"}, "body": input, "createdAt": "2026-12-23T12:00:00Z", "viewerDidAuthor": true});
                if let Some(it) = pulls.iter_mut().find(|it| it["url"] == args[2])
                    && let Some(nodes) = it["comments"]["nodes"].as_array_mut()
                {
                    nodes.push(mine);
                }
            } else {
                line = args[1..].join(" ");
                let now = match (args[1], args[3..].first()) {
                    ("ready", _) => json!({"isDraft": false}),
                    (_, Some(&"--auto")) => json!({"autoMergeRequest": {}, "viewerCanDisableAutoMerge": true}),
                    (_, Some(&"--disable-auto")) => json!({"autoMergeRequest": null}),
                    _ => json!({"state": "MERGED"}),
                };
                let it = pulls.iter_mut().find(|it| it["url"] == args[2]).and_then(Value::as_object_mut);
                it.into_iter().for_each(|it| it.extend(now.as_object().cloned().unwrap_or_default()));
            }
            self.write(&all, &line);
            return said(0, &if out.is_empty() { "{}".to_owned() } else { out }, "");
        }
        let approves = query.starts_with("mutation");
        let (what, url) = if approves { ("approve", id.as_str()) } else { (args[1], args[2]) };
        if does == "no" {
            return said(1, "", "GraphQL: Not mergeable");
        }
        if what == "rerun" && all["refuses"] == url {
            return said(1, "", "This run cannot be started again.");
        }
        let slow = || {
            if does == "slow" {
                sleep(Duration::from_secs(1))
            }
        };
        slow();
        let lock =
            File::create(self.folder.join("gh.lock")).map_err(|e| No { code: NoCode::Failed, words: e.to_string() })?;
        lock.lock().map_err(|e| No { code: NoCode::Failed, words: e.to_string() })?;
        all = self.read().ok_or_else(|| No { code: NoCode::Missing, words: NO_GH.into() })?;
        if what == "merge" {
            if all["states"][url] == "MERGED" {
                return said(1, "", "already merged");
            }
            let same = |it: &Value| it["url"] == url && args.get(5).is_some_and(|sha| it["headRefOid"] == *sha);
            let mine = all["data"]["mine"]["nodes"]
                .as_array_mut()
                .ok_or_else(|| No { code: NoCode::Missing, words: NO_GH.into() })?;
            if !mine.iter().any(same) {
                return said(1, "", "Head branch was modified. Review and try the merge again.");
            }
            mine.retain(|it| !same(it));
            all["states"][url] = "MERGED".into();
        } else if what == "approve" {
            // Nobody is asked any more after that.
            let asked = all["data"]["asked"]["nodes"]
                .as_array_mut()
                .ok_or_else(|| No { code: NoCode::Missing, words: NO_GH.into() })?;
            asked.retain(|it| it["id"] != id);
            all["approved"][&id] =
                json!({"viewerDidAuthor": true, "state": "APPROVED", "commit": {"oid": after("sha=")}});
        } else if what == "rerun" {
            let time = all["runs"][url]["run_attempt"].as_u64().unwrap_or(0);
            all["runs"][url] = json!({"run_attempt": time + 1, "status": "queued"});
        } else {
            if !all["comments"][url].is_array() {
                all["comments"][url] = json!([]);
            }
            if let Some(comments) = all["comments"][url].as_array_mut() {
                comments.push(json!({"body": input, "viewerDidAuthor": true}));
            }
        }
        self.write(&all, &format!("{what} {url} {}", input.replace('\n', " / ")));
        drop(lock);
        slow();
        if does == "lost" {
            return said(1, "", "connection reset");
        }
        said(0, "", "")
    }
}
