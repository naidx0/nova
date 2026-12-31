//! Only an explicit request reads transcripts. No path supplied by a window or a tool is opened.
use crate::{Host, foreign, lock, tools::refuse, words};
use nova_agents::transcript::{self, Transcript};
use nova_model::{Body, ItemId, Kind, Ms, NoCode, Pick, SessionRow, Sessions, Thing, ThingId, Workspace, WorkspaceId};
use nova_store::{Result, Write};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};
use uuid::Uuid;

fn id(agent: &str, session: &str) -> ThingId {
    ThingId(Uuid::new_v5(&Uuid::NAMESPACE_URL, format!("nova:bring:{agent}:{session}").as_bytes()))
}

// Cap even a single unterminated line. Drain the rest before trying the next record.
const LIMIT: u64 = 4 << 20;
const HEAD: u64 = 64 << 10;
const TAIL: u64 = 16 << 10;

fn stream(file: &mut File, size: u64, zipped: bool) -> io::Result<Box<dyn Read + '_>> {
    file.rewind()?;
    let bytes = file.take(size);
    if zipped {
        Ok(Box::new(ruzstd::decoding::StreamingDecoder::new(BufReader::new(bytes)).map_err(io::Error::other)?))
    } else {
        Ok(Box::new(bytes))
    }
}

// The head gives identity and the first turn. Never parse a record across a gap.
fn preview(mut file: File, path: &Path, agent: &str, size: u64) -> Result<SessionRow> {
    let mut talk = Transcript::new(agent, path);
    let zipped = path.extension().is_some_and(|e| e == "zst");
    let mut buf = Vec::with_capacity(size.min(HEAD) as usize);
    stream(&mut file, size, zipped)?.take(HEAD).read_to_end(&mut buf)?;
    let mut sample = |bytes: &[u8]| {
        for line in bytes.split(|b| *b == b'\n') {
            if let Ok(v) = serde_json::from_slice(line) {
                let _ = talk.record::<()>(&v, &mut |_, _| Ok(()));
            }
        }
    };
    sample(&buf);
    if !zipped && size > HEAD {
        let start = (size - TAIL).max(HEAD);
        // Overlap at the boundary when the two windows touch.
        if start == HEAD {
            let from = buf.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
            buf.drain(..from);
            file.take(size - HEAD).read_to_end(&mut buf)?;
            sample(&buf);
        } else {
            buf.clear();
            file.seek(SeekFrom::Start(start - 1))?;
            file.take(TAIL + 1).read_to_end(&mut buf)?;
            if let Some(i) = buf.iter().position(|b| *b == b'\n') {
                sample(&buf[i + 1..]);
            }
        }
    }
    finish(talk.row, agent)
}

fn records(input: impl Read, mut each: impl FnMut(Option<&serde_json::Value>) -> Result<bool>) -> Result<()> {
    let mut input = BufReader::with_capacity(65536, input);
    let mut line = vec![];
    loop {
        line.clear();
        let n = input.by_ref().take(LIMIT).read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        let value = if n as u64 == LIMIT && !line.ends_with(b"\n") {
            input.skip_until(b'\n')?;
            None
        } else {
            serde_json::from_slice(&line).ok()
        };
        if !each(value.as_ref())? {
            break;
        }
    }
    Ok(())
}

fn read(path: &Path, agent: &str, mut emit: impl FnMut(Ms, Body) -> Result<()>) -> Result<SessionRow> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let zipped = path.extension().is_some_and(|e| e == "zst");
    let mut talk = Transcript::new(agent, path);
    // A rollout may start with injected response items long before its first real user event.
    if talk.needs_events() {
        records(stream(&mut file, size, zipped)?, |value| {
            if let Some(v) = value {
                talk.event(v);
            }
            Ok(talk.needs_events())
        })?;
    }
    records(stream(&mut file, size, zipped)?, |value| {
        if let Some(v) = value
            && talk.record(v, &mut emit)?
        {
            return Ok(true);
        }
        talk.row.unknown += 1;
        Ok(true)
    })?;
    finish(talk.row, agent)
}

fn finish(mut row: SessionRow, agent: &str) -> Result<SessionRow> {
    if row.session.is_empty()
        || row.session.len() > 160
        || row.session.starts_with('-')
        || !row.session.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return refuse(NoCode::Invalid, "The log has no usable session id.");
    }
    if row.name.is_empty() {
        row.name = row.session.clone();
    }
    row.id = id(agent, &row.session);
    Ok(row)
}

#[derive(Default)]
pub(crate) struct Catalog {
    files: HashMap<PathBuf, (u64, SystemTime, SessionRow)>,
}

#[cfg(windows)]
fn link(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn link(meta: &fs::Metadata) -> bool {
    meta.is_symlink()
}

fn plain(root: &Path, relative: &Path) -> bool {
    let mut at = root.to_owned();
    for part in relative.components() {
        at.push(part);
        if !at.symlink_metadata().is_ok_and(|m| !link(&m)) {
            return false;
        }
    }
    true
}

fn local(folder: &str) -> bool {
    let path = Path::new(folder);
    path.is_absolute()
        && !folder.starts_with(['\\'])
        && !folder.starts_with("//")
        && !path.components().any(|p| matches!(p, std::path::Component::ParentDir))
}

fn reason(row: &SessionRow) -> Option<String> {
    if !local(&row.folder) || !Path::new(&row.folder).is_dir() {
        Some("Its folder is gone. You can read it here.".into())
    } else if !transcript::can_fork(&row.agent) {
        Some(format!("{} sessions can only be read here.", transcript::label(&row.agent)))
    } else {
        None
    }
}

impl Catalog {
    fn scan(&mut self, home: &Path, known: &HashMap<String, Uuid>) -> (Sessions, HashMap<ThingId, PathBuf>) {
        let mut list = Sessions::default();
        list.issues.push(
            "Antigravity and Devin have no supported local transcript import or independent fork in Nova.".into(),
        );
        let mut next = HashMap::new();
        for (agent, root, depth) in transcript::ROOTS {
            if !plain(home, Path::new(root)) {
                continue;
            }
            let mut todo = vec![(home.join(root), depth)];
            while let Some((dir, left)) = todo.pop() {
                let Ok(entries) = fs::read_dir(&dir) else {
                    list.issues.push(format!("Cannot list {}", dir.display()));
                    continue;
                };
                for entry in entries {
                    let Ok(entry) = entry else {
                        list.issues.push(format!("Unreadable entry in {}", dir.display()));
                        continue;
                    };
                    let path = entry.path();
                    let Ok(meta) = entry.metadata() else {
                        list.issues.push(format!("Cannot inspect {}", path.display()));
                        continue;
                    };
                    if link(&meta) {
                        continue;
                    }
                    if meta.is_dir() && left > 0 {
                        todo.push((path, left - 1));
                        continue;
                    }
                    if !meta.is_file() {
                        continue;
                    }
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if !transcript::accepts(agent, &name) {
                        continue;
                    }
                    let Ok(file) = File::open(&path) else {
                        list.issues.push(format!("Cannot open {}", path.display()));
                        continue;
                    };
                    // Windows can keep the directory entry at the old size until the writer closes its handle.
                    #[cfg(windows)]
                    let Ok(meta) = file.metadata() else {
                        list.issues.push(format!("Cannot inspect {}", path.display()));
                        continue;
                    };
                    let stamp = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    if let Some(old) = self.files.remove(&path)
                        && (old.0, old.1) == (meta.len(), stamp)
                    {
                        next.insert(path, old);
                        continue;
                    }
                    match preview(file, &path, agent, meta.len()) {
                        Ok(row) => {
                            next.insert(path, (meta.len(), stamp, row));
                        }
                        Err(_) => list.issues.push(format!("Cannot read a session from {}", path.display())),
                    }
                }
            }
        }
        self.files = next;
        let mut titles = HashMap::new();
        for (file, v2) in [(".t3/userdata/state.sqlite", false), (".t3/userdata/statev2.sqlite", true)] {
            if !plain(home, Path::new(file)) {
                continue;
            }
            if nova_store::logs::t3(&home.join(file), v2, |agent, session, name, folder| {
                let Some(agent) = transcript::provider(&agent) else { return };
                titles.insert(id(agent, &session), (name, folder));
            })
            .is_err()
            {
                list.issues.push(format!("Cannot read T3 Code titles from {file}"));
            }
        }
        let mut paths = HashMap::new();
        let mut rows = HashMap::<ThingId, SessionRow>::new();
        for (path, (_, _, row)) in &self.files {
            if known.contains_key(&row.session) {
                continue;
            }
            if rows.get(&row.id).is_some_and(|old| {
                old.end > row.end || old.end == row.end && paths.get(&row.id).is_some_and(|p| p <= path)
            }) {
                continue;
            }
            let mut row = row.clone();
            if let Some((name, folder)) = titles.get(&row.id) {
                row.t3 = true;
                if !name.trim().is_empty() {
                    row.name = words::clip(&words::line(name), 200);
                }
                if !folder.is_empty() {
                    row.folder = folder.clone();
                }
            }
            row.reason = reason(&row);
            paths.insert(row.id, path.clone());
            rows.insert(row.id, row);
        }
        list.rows = rows.into_values().collect();
        list.rows.sort_by(|a, b| b.end.cmp(&a.end).then(a.id.0.cmp(&b.id.0)));
        (list, paths)
    }
}

impl Host {
    pub fn sessions(&self) -> Sessions {
        let Some(home) = self.home.as_deref() else {
            return Sessions { rows: vec![], issues: vec!["No home folder is available.".into()] };
        };
        let Ok(known) = self.core().store.finder().and_then(|finder| finder.sessions()) else {
            return Sessions { rows: vec![], issues: vec!["Nova could not check its own sessions.".into()] };
        };
        lock(&self.catalog).scan(home, &known).0
    }

    pub fn import_source(&self, agent: &str, session: &str) -> Option<(SessionRow, PathBuf)> {
        let known = self.core().store.finder().and_then(|finder| finder.sessions()).ok()?;
        let (list, mut paths) = lock(&self.catalog).scan(self.home.as_deref()?, &known);
        let row = list.rows.into_iter().find(|r| r.agent == agent && r.session == session)?;
        let path = paths.remove(&row.id)?;
        Some((row, path))
    }
}

pub fn bring(w: &mut Write, agent: &str, session: &str, source: Option<(SessionRow, PathBuf)>) -> Result<()> {
    let thing = id(agent, session);
    if w.thing(thing)?.is_some() {
        return Ok(());
    }
    let Some((row, path)) = source else { return refuse(NoCode::Missing, "This session is no longer available.") };
    let folder = local(&row.folder).then(|| row.folder.clone());
    let space = w
        .workspaces()?
        .into_iter()
        .find(|s| folder.as_ref().zip(s.folder.as_ref()).is_some_and(|(a, b)| nova_model::files::same(a, b)));
    let workspace = if let Some(mut old) = space {
        if old.closed {
            old.closed = false;
            w.put_workspace(old.clone())?;
        }
        old.id
    } else {
        let key = WorkspaceId::new();
        let name = Path::new(&row.folder).file_name().and_then(|s| s.to_str()).unwrap_or("Imported sessions");
        w.put_workspace(Workspace::new(key, words::clip(name, 160), folder, w.now))?;
        key
    };
    let pick = Pick { agent: agent.into(), model: None, effort: None };
    let mut thread = Thing::new(thing, workspace, Kind::Thread { pick: Some(pick) }, row.name.clone(), w.now);
    if row.start > 0 {
        thread.made = row.start;
    }
    if row.end > 0 {
        thread.touched = row.end;
    }
    w.put_thing(thread)?;
    w.set_renamed(thing)?;
    if crate::rooms::shared_project(w, workspace)? {
        return refuse(
            NoCode::Forbidden,
            "This project is shared. Stop sharing before bringing private sessions into it.",
        );
    }
    // Even a call that we do not recognise may have put outside words in the agent's context.
    foreign::comes(w, thing, "Imported session")?;
    w.keep::<String>("read only import", thing.0, None)?;
    let mut n = 0;
    let actual = read(&path, agent, |at, body| {
        n += 1;
        w.history(thing, n, if at > 0 { at } else { w.now }, body)
    })?;
    if actual.session != session {
        return refuse(NoCode::Invalid, "The source session changed. List sessions again.");
    }
    if actual.unknown != 0 {
        let unit = if actual.unknown == 1 { "record" } else { "records" };
        w.add(thing, ItemId::new(), None, Body::Note(format!("Nova could not read {} {unit}.", actual.unknown)))?;
    }
    if let Some(reason) = row.reason {
        w.add(thing, ItemId::new(), None, Body::Note(reason.clone()))?;
        w.keep("read only import", thing.0, Some(&reason))?;
    } else {
        w.set_talk(thing, agent, Some(&format!("fork:{session}")), n)?;
    }
    Ok(())
}

impl Host {
    pub async fn request_import(
        self: &std::sync::Arc<Self>,
        thing: ThingId,
        call: Uuid,
        find: String,
    ) -> Result<String> {
        use nova_model::{AskKind, Choice, Wants};
        let query = find.trim().to_lowercase();
        if query.is_empty() {
            return refuse(NoCode::Invalid, "Give a session title or project name.");
        }
        let host = self.clone();
        let found = tokio::task::spawn_blocking(move || {
            host.sessions()
                .rows
                .into_iter()
                .filter(|row| {
                    let plain = format!(
                        "{} {} {} {}",
                        row.name,
                        row.folder,
                        transcript::label(&row.agent),
                        if row.t3 { "T3 Code" } else { "" }
                    )
                    .to_lowercase();
                    query.split_whitespace().all(|word| plain.contains(word))
                })
                .take(2)
                .collect::<Vec<_>>()
        })
        .await
        .map_err(io::Error::other)?;
        let [row] = found.as_slice() else {
            return refuse(
                NoCode::Invalid,
                "Give a more specific session title or project. No single session matched.",
            );
        };
        let options = ["Yes", "No"].map(|label| Choice { label: label.into(), note: String::new() }).into();
        let kind = AskKind::Choice { options, many: false, free: false };
        let question = format!("Bring “{}” from {} into Nova?", row.name, transcript::label(&row.agent));
        let why = format!(
            "Project folder: {}. {}",
            row.folder,
            row.reason.as_deref().unwrap_or("Your next message starts a separate copy.")
        );
        let answer = self.question(thing, call, kind, question, why, None, Wants::Leave).await?;
        if !matches!(answer,crate::tools::Held::Came(ref s) if s=="The person answers: Yes") {
            return refuse(NoCode::Forbidden, "The session was not brought over.");
        }
        let host = self.clone();
        let row = row.clone();
        tokio::task::spawn_blocking(move || {
            let source = host.import_source(&row.agent, &row.session);
            if !source.as_ref().is_some_and(|(current, _)| current.id == row.id && current.folder == row.folder) {
                return refuse(NoCode::Invalid, "The session changed. Ask again.");
            }
            host.write(nova_store::Keep::Disk, |w| bring(w, &row.agent, &row.session, source))?;
            Ok(format!("Brought the session into Nova as {}.", row.id))
        })
        .await
        .map_err(io::Error::other)?
    }
}
