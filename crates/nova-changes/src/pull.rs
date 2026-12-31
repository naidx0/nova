//! The pull request of a branch, as it stands on GitHub: its checks, and what people said in it. Read through the
//! person's own `gh`, which knows who they are. All of it is words of others: nothing here is an instruction.

use crate::{
    Book, Inner,
    git::{Gh, Heard, NO_GH, Result, complaint, no},
    out::goes_out,
};
use nova_model::{
    Ms, NoCode,
    changes::{Check, CheckIs, Next, Pull, PullIs, Remark, Talk, Verdict},
    clip, files,
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError},
};

/// A remark longer than this is read there.
const LONG: usize = 4000;
/// A file larger than this is not searched for a line.
const SEARCHED: u64 = 2 << 20;
/// Of what a job wrote so many lines are read here, and so many bytes.
const LINES: usize = 120;
const LOG: usize = 12 << 10;
/// Of one line so many letters: what a program made can be one line of a whole file.
const WIDE: usize = 400;

const ASK: &str = "query($url: URI!) { resource(url: $url) { ... on PullRequest {
  number title body url state isDraft headRefOid headRefName baseRefName mergeable mergeStateStatus
  viewerCanEnableAutoMerge viewerCanDisableAutoMerge autoMergeRequest { enabledAt } repository { viewerPermission viewerDefaultMergeMethod }
  commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100) { totalCount nodes { __typename
    ... on CheckRun { name status conclusion detailsUrl title checkSuite { workflowRun { workflow { name } } } }
    ... on StatusContext { context state targetUrl description } } } } } } }
  reviewThreads(last: 100) { totalCount nodes {
    id isResolved isOutdated viewerCanReply viewerCanResolve viewerCanUnresolve path line originalLine diffSide
    comments(first: 50) { totalCount nodes { ...said diffHunk } } } }
  reviews(last: 50) { totalCount nodes { state ...said } }
  comments(last: 50) { totalCount nodes { ...said } }
} } }
fragment said on Comment { id body createdAt viewerDidAuthor author { login } ... on PullRequestReviewComment { url } ... on PullRequestReview { url } ... on IssueComment { url } }";
const ANSWER: &str = "mutation($talk: ID!, $words: String!) { addPullRequestReviewThreadReply(input: {pullRequestReviewThreadId: $talk, body: $words}) { comment { id } } }";
const SETTLE: &str = "mutation($talk: ID!) { resolveReviewThread(input: {threadId: $talk}) { thread { id } } }";
const REOPEN: &str = "mutation($talk: ID!) { unresolveReviewThread(input: {threadId: $talk}) { thread { id } } }";
const ODD: &str = "GitHub answered something that Nova cannot read.";
const OLD: &str = "The pull request is another one now than you saw. Look again.";

fn text<'a>(it: &'a Value, name: &str) -> &'a str {
    it[name].as_str().unwrap_or_default()
}

fn nodes(it: &Value) -> &[Value] {
    it["nodes"].as_array().map_or(&[], Vec::as_slice)
}

fn when(words: &str) -> Ms {
    chrono::DateTime::parse_from_rfc3339(words).map_or(0, |it| it.timestamp_millis())
}

/// What a person sees of it: programs hide their own notes in it.
fn readable(body: &str) -> String {
    let (mut out, mut rest) = (String::new(), body);
    while let Some((before, hidden)) = rest.split_once("<!--") {
        out += before;
        rest = hidden.split_once("-->").map_or("", |(_, after)| after);
    }
    out += rest;
    let out = out.replace("\r\n", "\n");
    clip(out.trim(), LONG)
}

pub fn link(url: &str) -> Option<String> {
    let plain = !url.chars().any(|c| c.is_whitespace() || c.is_control());
    (url.starts_with("https://") && plain).then(|| url.to_owned())
}

fn remark(it: &Value) -> Remark {
    let who = it["author"]["login"].as_str().unwrap_or("Somebody who left");
    Remark {
        who: who.into(),
        mine: it["viewerDidAuthor"] == true,
        at: when(text(it, "createdAt")),
        words: readable(text(it, "body")),
        url: link(text(it, "url")),
    }
}

pub fn check(it: &Value) -> Check {
    if text(it, "__typename") == "StatusContext" || (!text(it, "context").is_empty() && text(it, "name").is_empty()) {
        let is = match text(it, "state") {
            "SUCCESS" => CheckIs::Passed,
            "FAILURE" | "ERROR" => CheckIs::Failed,
            _ => CheckIs::Runs,
        };
        return Check {
            name: text(it, "context").into(),
            is,
            says: text(it, "description").into(),
            url: link(text(it, "targetUrl")),
            job: None,
        };
    }
    let is = match (text(it, "status"), text(it, "conclusion")) {
        ("COMPLETED" | "", "SUCCESS") => CheckIs::Passed,
        ("COMPLETED" | "", "SKIPPED" | "NEUTRAL") => CheckIs::Skipped,
        ("COMPLETED" | "", "ACTION_REQUIRED") => CheckIs::Waits,
        ("COMPLETED" | "", c) if !c.is_empty() => CheckIs::Failed,
        _ => CheckIs::Runs,
    };
    let of = it["checkSuite"]["workflowRun"]["workflow"]["name"].as_str().filter(|of| !of.is_empty());
    let name = of.map_or_else(|| text(it, "name").to_owned(), |of| format!("{of}, {}", text(it, "name")));
    let url = link(text(it, "detailsUrl"));
    Check { name, is, says: text(it, "title").into(), job: url.as_deref().and_then(job), url }
}

/// The workflow run in `https://github.com/<repo>/actions/runs/<run>`: only what GitHub itself runs.
pub fn run_id<'a>(url: &'a str, repo: &str) -> Option<&'a str> {
    let rest = url.strip_prefix("https://github.com/")?.strip_prefix(repo)?.strip_prefix("/actions/runs/")?;
    rest.split('/').next().filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
}

/// `<repository>/actions/runs/<run>/job/<job>`: only what GitHub itself runs lies there.
fn job(url: &str) -> Option<u64> {
    let (_, job) = url.split_once("/actions/runs/")?.1.split_once("/job/")?;
    job.split(['?', '#', '/']).next()?.parse().ok()
}

/// The end of the step that failed: from where GitHub says what it runs to the last error. What cleans up after it says
/// nothing about it.
fn failed(log: &str) -> String {
    let lines: Vec<String> = log.lines().map(plain).collect();
    let ends = lines.iter().rposition(|it| it.starts_with("##[error]"));
    let ends = ends.map_or(lines.len(), |at| at + usize::from(!lines[at].contains("]Process completed with")));
    let begins = lines[..ends].iter().rposition(|it| it.starts_with("##[group]Run ")).unwrap_or(0);
    let begins = lines[begins..ends].iter().position(|it| it == "##[endgroup]").map_or(begins, |at| begins + at + 1);
    let said = lines[begins..ends].iter().filter(|it| *it != "##[endgroup]");
    let said = said.map(|it| it.strip_prefix("##[").and_then(|it| it.split_once(']')).map_or(&**it, |it| it.1));
    let said: Vec<String> = said.map(|it| clip(it, WIDE)).collect();
    let said = said[said.len().saturating_sub(LINES)..].join("\n");
    said[said.ceil_char_boundary(said.len().saturating_sub(LOG))..].to_owned()
}

/// A line without the time before it and the colours in it.
fn plain(line: &str) -> String {
    let line = line.trim_start_matches('\u{feff}');
    let line = line.split_once("Z ").filter(|it| it.0.len() > 18 && it.0.starts_with("20")).map_or(line, |it| it.1);
    let mut parts = line.split("\u{1b}[");
    let first = parts.next().unwrap_or_default();
    parts.fold(first.to_owned(), |all, it| all + it.split_once(|c: char| c.is_ascii_alphabetic()).map_or("", |it| it.1))
}

/// What the line said that somebody spoke about: the last one of what GitHub shows above their words.
fn quote(hunk: &str) -> String {
    let last = hunk.lines().last().unwrap_or_default();
    if last.starts_with("@@") { String::new() } else { last.get(1..).unwrap_or_default().to_owned() }
}

fn talk(it: &Value) -> Option<Talk> {
    let said: Vec<Remark> = nodes(&it["comments"]).iter().map(remark).collect();
    let quote = quote(text(nodes(&it["comments"]).first()?, "diffHunk"));
    let line = it["line"].as_u64().or_else(|| it["originalLine"].as_u64());
    let settled = it["isResolved"] == true;
    Some(Talk {
        id: Some(text(it, "id").to_owned()),
        path: Some(text(it, "path").to_owned()),
        line: line.map(|n| n as u32),
        before: text(it, "diffSide") == "LEFT",
        quote,
        settled,
        can_answer: it["viewerCanReply"] == true,
        can_settle: it[if settled { "viewerCanUnresolve" } else { "viewerCanResolve" }] == true,
        verdict: None,
        said,
    })
}

pub fn may_write(it: &Value) -> bool {
    matches!(text(&it["repository"], "viewerPermission"), "WRITE" | "MAINTAIN" | "ADMIN")
}

pub fn merge_flag(it: &Value) -> &'static str {
    match text(&it["repository"], "viewerDefaultMergeMethod") {
        "SQUASH" => "--squash",
        "REBASE" => "--rebase",
        _ => "--merge",
    }
}

/// What GitHub would do for this person now.
fn next(it: &Value) -> Option<Next> {
    match text(it, "mergeStateStatus") {
        _ if text(it, "state") != "OPEN" || !may_write(it) => None,
        _ if it["isDraft"] == true => Some(Next::Ready),
        "CLEAN" | "HAS_HOOKS" => Some(Next::Merge),
        _ if it["viewerCanDisableAutoMerge"] == true && !it["autoMergeRequest"].is_null() => Some(Next::NotLater),
        _ if it["viewerCanEnableAutoMerge"] == true => Some(Next::Later),
        _ => None,
    }
}

/// Those that go into the branch of another right after that one.
fn stacked(mut all: Vec<Pull>) -> Vec<Pull> {
    fn take(all: &mut Vec<Pull>, at: usize, out: &mut Vec<Pull>) {
        let it = all.remove(at);
        let from = it.from.clone();
        out.push(it);
        while let Some(at) = all.iter().position(|it| it.into == from) {
            take(all, at, out);
        }
    }
    let mut out = vec![];
    while !all.is_empty() {
        // In a ring there is no first one.
        let first = all.iter().position(|it| all.iter().all(|under| under.from != it.into));
        take(&mut all, first.unwrap_or(0), &mut out);
    }
    out
}

fn pull(it: &Value) -> Option<Pull> {
    let checks = &nodes(&it["commits"]).first().map_or(&Value::Null, |c| &c["commit"]["statusCheckRollup"]["contexts"]);
    let review = |it: &Value| {
        // A review that the person has not sent yet is in nobody's way.
        if text(it, "state") == "PENDING" {
            return None;
        }
        let verdict = match text(it, "state") {
            "APPROVED" => Some(Verdict::Yes),
            "CHANGES_REQUESTED" => Some(Verdict::Changes),
            _ => None,
        };
        let said = remark(it);
        // Without words of its own it only holds the ones on lines.
        (verdict.is_some() || !said.words.is_empty()).then(|| Talk { verdict, said: vec![said], ..Talk::default() })
    };
    let comment = |it: &Value| Talk { said: vec![remark(it)], ..Talk::default() };
    let mut open: Vec<Talk> = nodes(&it["reviews"]).iter().filter_map(review).collect();
    open.extend(nodes(&it["comments"]).iter().map(comment));
    open.sort_by_key(|it| it.said[0].at);
    open.extend(nodes(&it["reviewThreads"]).iter().filter_map(talk));
    let short = |of: &Value| of["totalCount"].as_u64().unwrap_or_default() > nodes(of).len() as u64;
    Some(Pull {
        url: link(text(it, "url"))?,
        number: it["number"].as_u64()? as u32,
        title: text(it, "title").into(),
        text: readable(text(it, "body")),
        is: match (text(it, "state"), it["isDraft"] == true) {
            ("MERGED", _) => PullIs::Merged,
            ("CLOSED", _) => PullIs::Closed,
            (_, true) => PullIs::Draft,
            _ => PullIs::Open,
        },
        head: text(it, "headRefOid").into(),
        from: text(it, "headRefName").into(),
        into: text(it, "baseRefName").into(),
        clashes: text(it, "mergeable") == "CONFLICTING",
        next: next(it),
        how: merge_flag(it).trim_start_matches("--").into(),
        thing: None,
        checks: nodes(checks).iter().map(check).collect(),
        talks: open,
        more: ["reviewThreads", "reviews", "comments"].iter().any(|name| short(&it[*name])) || short(checks),
    })
}

/// `github.com` or the one of a company.
fn host(url: &str) -> &str {
    url.trim_start_matches("https://").split('/').next().unwrap_or_default()
}

pub fn not_so(said: &Heard) -> String {
    if said.signed_out() {
        return "The program gh is not signed in. Run `gh auth login` in a terminal, then look again.".into();
    }
    format!("GitHub says: {}", complaint(&said.err))
}

/// Runs `gh` and gives its output, or its complaint in plain words.
pub fn says(gh: &dyn Gh, folder: &Path, args: &[&str], input: &str) -> Result<String> {
    let said = gh.say(folder, args, input)?;
    if said.well() { Ok(said.out) } else { no(NoCode::Failed, not_so(&said)) }
}

pub fn json(gh: &dyn Gh, folder: &Path, args: &[&str], input: &str) -> Result<Value> {
    serde_json::from_str(&says(gh, folder, args, input)?).or_else(|_| no(NoCode::Failed, ODD))
}

pub fn graphql(
    gh: &dyn Gh,
    folder: &Path,
    host: Option<&str>,
    query: &str,
    more: &[&str],
    input: &str,
) -> Result<Value> {
    let query = format!("query={query}");
    let head: &[&str] = match host {
        Some(host) => &["api", "graphql", "--hostname", host, "-f", &query],
        None => &["api", "graphql", "-f", &query],
    };
    json(gh, folder, &[head, more].concat(), input)
}

/// Where the pull request of this branch is, or of the one in the folder.
pub fn address(gh: &dyn Gh, folder: &Path, branch: Option<&str>) -> Result<Option<String>> {
    let ask = [&["pr", "view"], branch.as_slice(), &["--json", "url", "--jq", ".url"]].concat();
    let said = gh.say(folder, &ask, "")?;
    let none = ["no pull requests found", "none of the git remotes"].iter().any(|it| said.err.contains(it));
    if said.well() || none { Ok(link(said.out.trim())) } else { no(NoCode::Failed, not_so(&said)) }
}

impl Book {
    /// The pull request of this branch, if there is one. `fresh`: GitHub is asked now, else it is what it said last, with
    /// the places in the files as they lie here now.
    pub fn pull(&self, fresh: bool) -> Result<Option<Pull>> {
        if fresh {
            let pull = self.read_pull()?;
            *self.pull.lock().unwrap_or_else(PoisonError::into_inner) = pull;
        }
        let mut it = self.seen_pull();
        if let Some(it) = &mut it {
            let inner = self.inner();
            it.talks.iter_mut().for_each(|talk| inner.place(talk));
        }
        Ok(it)
    }

    fn seen_pull(&self) -> Option<Pull> {
        self.pull.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// This branch is the one of this pull request, so nobody has to look for it.
    pub fn is_pull(&self, branch: &str, url: &str) -> Result<()> {
        let mut it = self.inner();
        it.state.urls.insert(branch.into(), url.into());
        it.decided()
    }

    fn read_pull(&self) -> Result<Option<Pull>> {
        let (goes, gh, here) = {
            let mut it = self.inner();
            let it = &mut *it;
            let Some(gh) = &it.gh else { return Ok(None) };
            let here = it.repo.here(true);
            let Some(goes) = goes_out(&mut it.repo, true, &it.state.urls) else { return Ok(None) };
            (goes, gh.clone(), here.branch.clone())
        };
        let url = match goes.url {
            Some(url) => url,
            // One that somebody opened somewhere else. From the branch that all start from there is none.
            None if goes.remote.is_empty() || here.as_deref() == Some(&goes.into) => return Ok(None),
            None => {
                let Some(url) = address(&*gh, &self.root, None)? else { return Ok(None) };
                let mut it = self.inner();
                it.state.urls.insert(goes.to, url.clone());
                it.decided()?;
                url
            }
        };
        let said = graphql(&*gh, &self.root, Some(host(&url)), ASK, &["-f", &format!("url={url}")], "")?;
        Ok(pull(&said["data"]["resource"]))
    }

    /// Says something in the pull request: to `talk`, else to everybody there.
    pub fn answer(&self, url: &str, talk: Option<&str>, words: &str) -> Result<()> {
        let words = words.trim();
        if words.is_empty() {
            return no(NoCode::Invalid, "An answer needs words.");
        }
        let gh = self.talks_in(url, talk)?;
        let Some(talk) = talk else {
            return says(&*gh, &self.root, &["pr", "comment", url, "--body-file", "-"], words).map(drop);
        };
        graphql(&*gh, &self.root, Some(host(url)), ANSWER, &["-f", &format!("talk={talk}"), "-F", "words=@-"], words)
            .map(drop)
    }

    /// Nothing more has to be said about it, or it has after all.
    pub fn settle(&self, url: &str, talk: &str, settled: bool) -> Result<()> {
        let gh = self.talks_in(url, Some(talk))?;
        graphql(
            &*gh,
            &self.root,
            Some(host(url)),
            if settled { SETTLE } else { REOPEN },
            &["-f", &format!("talk={talk}")],
            "",
        )
        .map(drop)
    }

    /// All that are open here, the newest first.
    pub fn pulls(&self) -> Result<Vec<Pull>> {
        let Some(gh) = self.inner().gh.clone() else { return Ok(vec![]) };
        let what = "number,title,url,state,isDraft,headRefName,baseRefName,mergeable,isCrossRepository,headRepositoryOwner,statusCheckRollup";
        let all = says(&*gh, &self.root, &["pr", "list", "--limit", "50", "--json", what], "")?;
        let all: Vec<Value> = serde_json::from_str(&all).or_else(|_| no(NoCode::Failed, ODD))?;
        let one = |it: &Value| {
            let mut one = pull(it)?;
            one.checks = it["statusCheckRollup"].as_array().into_iter().flatten().map(check).collect();
            // The branch of a guest can have the name of one here.
            if it["isCrossRepository"] == true {
                one.from = format!("{}:{}", text(&it["headRepositoryOwner"], "login"), one.from);
            }
            Some(one)
        };
        Ok(stacked(all.iter().filter_map(one).collect()))
    }

    /// The branch that lies in each of these folders, if it is one of this repository: git can have several side by side.
    pub fn branches(&self, folders: &[String]) -> Vec<Option<String>> {
        let real = |at: &str| files::real(at).ok();
        let all = self.inner().repo.git.word(&["worktree", "list", "--porcelain"]).unwrap_or_default();
        let one = |it: &str| {
            Some((
                real(it.lines().next()?.strip_prefix("worktree ")?)?,
                it.split_once("\nbranch refs/heads/")?.1.trim().to_owned(),
            ))
        };
        let all: Vec<(PathBuf, String)> = all.split("\n\n").filter_map(one).collect();
        let of = |folder: &String| {
            let folder = real(folder)?;
            // One may lie within another.
            let near = all.iter().filter(|it| folder.starts_with(&it.0)).max_by_key(|it| it.0.as_os_str().len());
            near.map(|it| it.1.clone())
        };
        folders.iter().map(of).collect()
    }

    /// Why this job failed.
    pub fn log(&self, job: u64) -> Result<String> {
        self.job(job, "logs", &[]).map(|it| failed(&it))
    }

    /// It runs once more.
    pub fn again(&self, job: u64) -> Result<()> {
        self.job(job, "rerun", &["--method", "POST"]).map(drop)
    }

    fn job(&self, job: u64, what: &str, more: &[&str]) -> Result<String> {
        let seen = self.seen_pull().filter(|it| it.checks.iter().any(|it| it.job == Some(job)));
        let Some(it) = seen else { return no(NoCode::Late, OLD) };
        let host = host(&it.url);
        let repo = it.url.split_once(host).and_then(|it| it.1.rsplit_once("/pull/")).map_or("", |it| it.0);
        let path = format!("repos{repo}/actions/jobs/{job}/{what}");
        says(&*self.talks_in(&it.url, None)?, &self.root, &[&["api", &path, "--hostname", host][..], more].concat(), "")
    }

    /// Does the next step, when it is still the one that the person saw.
    pub fn next(&self, head: &str, next: Next) -> Result<()> {
        let seen = self.seen_pull().filter(|it| it.head == head && it.next == Some(next));
        let Some(it) = seen else { return no(NoCode::Late, OLD) };
        let how = format!("--{}", it.how);
        let does: &[&str] = match next {
            Next::Ready => &["ready", &it.url],
            Next::Merge => &["merge", &it.url, &how, "--match-head-commit", head],
            Next::Later => &["merge", &it.url, "--auto", &how, "--match-head-commit", head],
            Next::NotLater => &["merge", &it.url, "--disable-auto"],
        };
        says(&*self.talks_in(&it.url, None)?, &self.root, &[&["pr"][..], does].concat(), "").map(drop)
    }

    /// Only what the person saw is spoken to.
    fn talks_in(&self, url: &str, talk: Option<&str>) -> Result<Arc<dyn Gh>> {
        let seen = self.seen_pull().filter(|it| it.url == url);
        if seen.is_none_or(|it| talk.is_some_and(|id| it.talks.iter().all(|t| t.id.as_deref() != Some(id)))) {
            return no(NoCode::Late, OLD);
        }
        self.inner().gh.clone().map_or_else(|| no(NoCode::Invalid, NO_GH), Ok)
    }
}

impl Inner {
    /// The line may have moved since, by commits that are not there yet, or be gone.
    fn place(&self, talk: &mut Talk) {
        let (Some(path), Some(line), false) = (&talk.path, talk.line, talk.before) else {
            talk.line = None;
            return;
        };
        let file = self.below(path.as_ref()).map(|path| self.repo.root.join(path));
        let file = file.filter(|it| fs::symlink_metadata(it).is_ok_and(|m| m.is_file() && m.len() <= SEARCHED));
        let all = file.and_then(|it| fs::read(it).ok()).unwrap_or_default();
        let all = String::from_utf8_lossy(&all);
        let same = all.lines().zip(1u32..).filter(|(text, _)| *text == talk.quote).map(|(_, n)| n);
        talk.line = same.min_by_key(|n| n.abs_diff(line));
    }
}
