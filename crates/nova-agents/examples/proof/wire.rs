//! Stands between a driver and the real program: passes every line on, writes it down without anything private, and can
//! swap a word, go mute or kill the program when a proof asks for it.

use serde_json::Value;
use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write, stdin, stdout},
    path::{Path, PathBuf},
    process::{Command, Stdio, exit},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::{sleep, spawn},
    time::Duration,
};

pub const PROGRAM: &str = "NOVA_WIRE_PROGRAM";
pub const LOG: &str = "NOVA_WIRE_LOG";
pub const SWAP: &str = "NOVA_WIRE_SWAP";

/// Finds a program the way a person would type it.
pub fn find(name: &str) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
    let folders: Vec<PathBuf> = env::split_paths(&env::var_os("PATH")?).collect();
    folders
        .iter()
        .find_map(|folder| endings.iter().map(|end| folder.join(format!("{name}{end}"))).find(|path| path.is_file()))
}

pub fn run() -> ! {
    let log = PathBuf::from(env::var_os(LOG).unwrap_or_default());
    let swap = env::var(SWAP).unwrap_or_default();
    let swap = swap.split_once("=>").map(|(from, to)| (from.to_owned(), to.to_owned()));
    let args: Vec<String> = env::args().skip(1).collect();
    let mut child = Command::new(env::var_os(PROGRAM).unwrap_or_default())
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("the real program starts");
    let mute = Arc::new(AtomicBool::new(false));
    let file =
        Arc::new(Mutex::new((File::options().append(true).create(true).open(&log).expect("a log"), Scrub::default())));
    write(&file, &format!("$ {}", args.join(" ")));

    let (mut into, out) = (child.stdin.take().expect("stdin"), child.stdout.take().expect("stdout"));
    let (quiet, notes, swaps) = (mute.clone(), file.clone(), swap.clone());
    spawn(move || {
        pass("> ", stdin(), move |line| into.write_all(line).and_then(|()| into.flush()).is_ok(), &quiet, &notes, swaps)
    });
    let (quiet, notes) = (mute.clone(), file.clone());
    let reader = spawn(move || {
        let send = |line: &[u8]| {
            let mut out = stdout().lock();
            out.write_all(line).and_then(|()| out.flush()).is_ok()
        };
        pass("< ", out, send, &quiet, &notes, swap);
    });
    loop {
        mute.store(log.with_extension("mute").exists(), Relaxed);
        if log.with_extension("kill").exists() {
            write(&file, "$ killed from outside");
            // With all below it: npm starts the real program through others.
            if cfg!(windows) {
                _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).output();
            }
            _ = child.kill();
            _ = fs::remove_file(log.with_extension("kill"));
        }
        if let Ok(Some(status)) = child.try_wait() {
            _ = reader.join();
            exit(status.code().unwrap_or(1));
        }
        sleep(Duration::from_millis(30));
    }
}

type Notes = Arc<Mutex<(File, Scrub)>>;

fn write(notes: &Notes, line: &str) {
    if let Ok(mut notes) = notes.lock() {
        let line = match serde_json::from_str::<Value>(&line[2..]) {
            // Pieces of a long line, in which nothing could be hidden.
            Ok(value) if value["type"] == "rpc_chunk" => format!("{}(a piece)\n", &line[..2]),
            Ok(value) => format!("{}{}\n", &line[..2], notes.1.value("", value)),
            Err(_) => format!("{}\n", notes.1.text(line)),
        };
        _ = notes.0.write_all(line.as_bytes());
    }
}

fn pass(
    mark: &str,
    from: impl Read,
    mut to: impl FnMut(&[u8]) -> bool,
    mute: &AtomicBool,
    notes: &Notes,
    swap: Option<(String, String)>,
) {
    let mut from = BufReader::new(from);
    let mut line = Vec::new();
    while matches!(from.read_until(b'\n', &mut line), Ok(1..)) {
        let mut text = String::from_utf8_lossy(&line).into_owned();
        if let Some((was, now)) = &swap {
            // `<` in front: only what the program says.
            match was.strip_prefix('<') {
                Some(was) if mark == "< " => text = text.replace(was, now),
                Some(_) => {}
                None => text = text.replace(was, now),
            }
        }
        if mute.load(Relaxed) {
            write(notes, &format!("{mark}\"(held back)\""));
        } else {
            write(notes, &format!("{mark}{}", text.trim_end()));
            if !to(if swap.is_some() { text.as_bytes() } else { &line }) {
                return;
            }
        }
        line.clear();
    }
}

/// Takes out whatever tells who and where this is: names, paths, accounts, ids, and what the person has installed.
#[derive(Default)]
pub struct Scrub {
    ids: HashMap<String, usize>,
    private: Option<Vec<(String, String)>>,
}

const HIDDEN: &[&str] = &[
    "account",
    "accountId",
    "account_id",
    "accountUuid",
    "agentId",
    "agentInstanceId",
    "agents",
    "announcements",
    "apiKeySource",
    "authMethods",
    "availableCommands",
    "available_output_styles",
    "balance",
    "codexHome",
    "commands",
    "credits",
    "currentWorkingDirectory",
    "email",
    "encrypted_content",
    "env",
    "gitRoot",
    "hostname",
    "instructionSources",
    "mcp_servers",
    "mcpServers",
    "memory_paths",
    "metadata",
    "organization",
    "orgId",
    "orgName",
    "output_style",
    "planType",
    "plugins",
    "rateLimits",
    "rate_limit_info",
    "serverName",
    "installationId",
    "signature",
    "skills",
    "slash_commands",
    "stored_login_organization_uuid",
    "subscriptionType",
    "systemPrompt",
    // Of OMP: what the person has set up there.
    "commands",
    "dumpTools",
    "sessionFile",
    "tools",
    "toolOverrides",
    "usageScopes",
    "userId",
    "user_output_styles_dir",
    "userAgent",
    "workspaceName",
    "workspaceRouting",
];

impl Scrub {
    pub fn value(&mut self, name: &str, value: Value) -> Value {
        // In a run against a local server the limits are made up, and the point of the proof.
        let limits = matches!(name, "rateLimits" | "rate_limit_info") && env::var_os("NOVA_WIRE_LIMITS").is_some();
        if HIDDEN.contains(&name) && !value.is_null() && !limits {
            return "(hidden)".into();
        }
        match value {
            Value::Object(fields) => {
                let mut all: Vec<_> = fields.into_iter().collect();
                if name == "options" {
                    all.truncate(8);
                }
                Value::Object(
                    all.into_iter().map(|(name, value)| (self.text(&name), self.value(&name, value))).collect(),
                )
            }
            Value::Array(mut all) => {
                let more = all.len().saturating_sub(6);
                all.truncate(6);
                let mut all: Vec<Value> = all.into_iter().map(|value| self.value("", value)).collect();
                if more > 0 {
                    all.push(format!("(and {more} more)").into());
                }
                all.into()
            }
            Value::String(text) => self.text(&text).into(),
            other => other,
        }
    }

    pub fn lines(&mut self, text: &str) -> String {
        text.lines().map(|line| self.text(line) + "\n").collect()
    }

    pub fn text(&mut self, text: &str) -> String {
        let mut text = text.to_owned();
        for (private, public) in self.private.get_or_insert_with(private) {
            text = replace(&text, private, public);
        }
        let word = |char: char| char.is_ascii_alphanumeric() || "_-".contains(char);
        let mut out = String::new();
        for piece in text.split_inclusive(|char: char| !word(char)) {
            let (body, end) = match piece.char_indices().next_back() {
                Some((at, last)) if !word(last) => piece.split_at(at),
                _ => (piece, ""),
            };
            let digits = body.chars().filter(char::is_ascii_digit).count();
            let model = ["claude-", "gpt-", "gemini-"].iter().any(|start| body.starts_with(start));
            if body.len() >= 16 && digits >= 4 && !model {
                let next = self.ids.len() + 1;
                out.push_str(&format!("id-{}", self.ids.entry(body.into()).or_insert(next)));
            } else {
                out.push_str(body);
            }
            out.push_str(end);
        }
        let words: Vec<&str> = out
            .split(' ')
            .map(|word| if word.contains('@') && word.contains('.') { "(address)" } else { word })
            .collect();
        let out = words.join(" ");
        match out.char_indices().nth(600) {
            Some((cut, _)) => format!("{}(cut)", &out[..cut]),
            None => out,
        }
    }
}

/// What to take out, from this computer itself, so that nothing private stands in this file.
fn private() -> Vec<(String, String)> {
    let home = env::home_dir().unwrap_or_default().display().to_string();
    let user = home.rsplit(['/', '\\']).next().unwrap_or_default().to_owned();
    let host = Command::new("hostname").output().map(|out| String::from_utf8_lossy(&out.stdout).into_owned());
    let host = host.unwrap_or_default();
    let mut all = vec![
        (home.replace('\\', "\\\\"), "HOME".into()),
        (home.replace('\\', "/"), "HOME".into()),
        (home, "HOME".into()),
        (user, "someone".into()),
        (host.trim().into(), "computer".into()),
    ];
    // More words to hide, one per line, kept outside the repository.
    if let Some(more) = env::var_os("NOVA_PROOF_PRIVATE").and_then(|file| fs::read_to_string(Path::new(&file)).ok()) {
        all.extend(more.lines().map(|word| (word.trim().to_owned(), "someone".into())));
    }
    all.retain(|(private, _): &(String, String)| private.len() > 2);
    all
}

/// Every line that still says who or where this is, by file and number only.
pub fn check(folders: &[PathBuf]) -> Vec<String> {
    let (words, mut found) = (private(), vec![]);
    let files = folders.iter().filter_map(|folder| fs::read_dir(folder).ok()).flatten().flatten();
    for path in files.map(|file| file.path()) {
        let text = fs::read_to_string(&path).unwrap_or_default();
        for (at, line) in text.lines().enumerate() {
            let low = line.to_ascii_lowercase();
            let key = |start: &str| low.contains(start);
            let named = words.iter().any(|(word, _)| low.contains(&word.to_ascii_lowercase()));
            let address = low.split(|char: char| char.is_whitespace() || "\"',<>()".contains(char)).any(|word| {
                word.split_once('@')
                    .is_some_and(|(who, host)| !who.is_empty() && host.contains('.') && !who.contains('/'))
            });
            if named || address || key("sk-ant-") || key("eyjh") || key("bearer ") {
                found.push(format!("{}:{}", path.display(), at + 1));
            }
        }
    }
    found
}

/// Whatever the case.
fn replace(text: &str, from: &str, to: &str) -> String {
    let (low, from) = (text.to_ascii_lowercase(), from.to_ascii_lowercase());
    let (mut out, mut at) = (String::new(), 0);
    while let Some(found) = low[at..].find(&from) {
        out.push_str(&text[at..at + found]);
        out.push_str(to);
        at += found + from.len();
    }
    out + &text[at..]
}
