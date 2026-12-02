//! What the surfaces show: a workspace the thread works in (files read from disk), the thread's
//! changes, and fixture view models for what has no back end yet (the thread transcript, the
//! terminal blocks, the browser and desktop frames, the slides, the generated tool).
//!
//! Real data plugs in at [`Workspace`]: today [`DiskWorkspace`] reads the fixture folder
//! `scenes/fixtures/site` (or `SEQUENCE_WORKSPACE`); the seq-shell API (branch `refactor/seq-shell`)
//! replaces it with the thread's worktree when it lands.

use std::path::{Path, PathBuf};

use gpui::SharedString;

use super::parse::{diff_lines, DiffLine};

/// A file or folder in the workspace, relative to its root with forward slashes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: SharedString,
    pub dir: bool,
}

/// The files a thread works on.
pub trait Workspace {
    /// The folder's display name ("site").
    fn name(&self) -> SharedString;
    fn read(&self, rel: &str) -> std::io::Result<Vec<u8>>;
    /// Direct children of `rel` ("" for the root): folders first, then files, each sorted by name.
    fn list(&self, rel: &str) -> Vec<Entry>;
    /// An absolute path for surfaces that hand the file to the platform (webview, open in).
    fn abs(&self, rel: &str) -> Option<PathBuf>;
}

pub struct DiskWorkspace {
    root: PathBuf,
    /// A thread's own folder: everything shows but `.git`, `node_modules` and `target`.
    project: bool,
}

/// What a thread's folder tree leaves out.
pub const IGNORED: [&str; 3] = [".git", "node_modules", "target"];

impl DiskWorkspace {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), project: false }
    }

    /// The folder a thread works in.
    pub fn folder(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), project: true }
    }

    /// `SEQUENCE_WORKSPACE`, else the fixture folder this crate ships with.
    pub fn fixture() -> Self {
        match std::env::var_os("SEQUENCE_WORKSPACE") {
            Some(p) => Self::new(p),
            None => Self::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join("site")),
        }
    }

    fn resolve(&self, rel: &str) -> Option<PathBuf> {
        // A file a run named by its whole path is read where it is; a relative name never leaves the root.
        if let Some(p) = whole(rel) {
            return Some(p);
        }
        if rel.split('/').any(|seg| seg == "..") || Path::new(rel).is_absolute() {
            return None;
        }
        Some(if rel.is_empty() { self.root.clone() } else { self.root.join(rel) })
    }
}

impl Workspace for DiskWorkspace {
    fn name(&self) -> SharedString {
        self.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default().into()
    }

    fn read(&self, rel: &str) -> std::io::Result<Vec<u8>> {
        let p = self.resolve(rel).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "outside the workspace"))?;
        // Frames redraw at up to 120 Hz while something animates: serve repeat reads from memory
        // and look at the disk again after a second.
        cached(&p, || std::fs::read(&p).map_err(|e| e.to_string())).map_err(std::io::Error::other)
    }

    fn list(&self, rel: &str) -> Vec<Entry> {
        let Some(dir) = self.resolve(rel) else { return Vec::new() };
        let key = dir.join("\u{1}list");
        if let Ok(bytes) = cached(&key, || Ok(encode(&self.list_disk(rel, &dir)))) {
            return decode(&bytes);
        }
        Vec::new()
    }

    fn abs(&self, rel: &str) -> Option<PathBuf> {
        self.resolve(rel).filter(|p| p.exists())
    }
}

/// No folder: a thread that has not worked anywhere yet.
pub struct NoFolder;

impl Workspace for NoFolder {
    fn name(&self) -> SharedString {
        SharedString::default()
    }

    fn read(&self, rel: &str) -> std::io::Result<Vec<u8>> {
        match whole(rel) {
            Some(p) => cached(&p, || std::fs::read(&p).map_err(|e| e.to_string())).map_err(std::io::Error::other),
            None => Err(std::io::ErrorKind::NotFound.into()),
        }
    }

    fn list(&self, _: &str) -> Vec<Entry> {
        Vec::new()
    }

    fn abs(&self, rel: &str) -> Option<PathBuf> {
        whole(rel).filter(|p| p.exists())
    }
}

/// `rel` when it is a whole path (a file a run named outside its folder): read where it is. Never a folder listing.
fn whole(rel: &str) -> Option<PathBuf> {
    let p = Path::new(rel);
    (p.is_absolute() && !p.components().any(|c| c == std::path::Component::ParentDir)).then(|| p.to_path_buf())
}

/// A per-thread cache of file reads and listings that lives one second.
fn cached(key: &Path, load: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};
    type Cached = (Instant, Result<Vec<u8>, String>);

    thread_local! {
        static CACHE: std::cell::RefCell<HashMap<PathBuf, Cached>> = Default::default();
    }
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((at, v)) = c.get(key) {
            if at.elapsed() < Duration::from_secs(1) {
                return v.clone();
            }
        }
        let v = load();
        if c.len() > 512 {
            c.clear();
        }
        c.insert(key.to_path_buf(), (Instant::now(), v.clone()));
        v
    })
}

fn encode(v: &[Entry]) -> Vec<u8> {
    v.iter().map(|e| format!("{}{}\n", if e.dir { 'd' } else { 'f' }, e.path)).collect::<String>().into_bytes()
}

fn decode(b: &[u8]) -> Vec<Entry> {
    String::from_utf8_lossy(b)
        .lines()
        .filter_map(|l| {
            let (k, p) = l.split_at_checked(1)?;
            Some(Entry { path: p.to_string().into(), dir: k == "d" })
        })
        .collect()
}

impl DiskWorkspace {
    fn list_disk(&self, rel: &str, dir: &Path) -> Vec<Entry> {
        let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
        let mut v: Vec<Entry> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                let hidden = if self.project {
                    IGNORED.contains(&name.as_str())
                } else {
                    name.starts_with('.') || name.ends_with(".orig") || name.ends_with(".poster.png")
                };
                if hidden {
                    return None;
                }
                let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
                Some(Entry { path: path.into(), dir: e.file_type().map(|t| t.is_dir()).unwrap_or(false) })
            })
            .collect();
        nova_data::sequence_core::sort::by(&mut v, &|a, b| b.dir.cmp(&a.dir).then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase())));
        v
    }
}

/// The last path segment.
pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// How the Files tab shows a file, by extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Markdown,
    Image,
    Pdf,
    Csv,
    Json,
    Code,
    Media,
    /// A glb or glTF model: drawn shaded and turned by dragging.
    Model,
    Slides,
    /// A web page or an SVG: drawn by the platform's web view, with its source a toggle away.
    Page,
    Text,
}

impl Kind {
    pub fn of(path: &str) -> Kind {
        let ext = file_name(path).rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "md" | "markdown" => Kind::Markdown,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => Kind::Image,
            "pdf" => Kind::Pdf,
            "csv" | "tsv" => Kind::Csv,
            "json" => Kind::Json,
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "rs" | "py" | "go" | "css" | "scss" | "toml" | "yaml" | "yml" | "sh" | "ps1"
            | "c" | "h" | "cc" | "cpp" | "hpp" | "cs" | "java" | "kt" | "swift" | "rb" | "php" | "sql" | "lua" | "vue" | "svelte" => Kind::Code,
            "mp4" | "mov" | "webm" | "m4a" | "mp3" | "wav" => Kind::Media,
            "glb" | "gltf" => Kind::Model,
            "pptx" | "key" => Kind::Slides,
            "html" | "htm" | "svg" => Kind::Page,
            _ => Kind::Text,
        }
    }

    pub fn glyph(self) -> &'static str {
        use super::tokens::glyph;
        match self {
            Kind::Markdown | Kind::Text => glyph::DOC,
            Kind::Image => glyph::IMAGE,
            Kind::Pdf => glyph::PDF,
            Kind::Csv => glyph::SHEET,
            Kind::Json => glyph::JSON,
            Kind::Code => glyph::CODE,
            Kind::Media => glyph::VIDEO,
            Kind::Model => glyph::MODEL,
            Kind::Slides => glyph::SLIDES,
            Kind::Page => glyph::PAGE,
        }
    }
}

/// One changed file: its path, line counts and its hunks.
#[derive(Clone, Debug)]
pub struct Change {
    pub path: SharedString,
    pub added: usize,
    pub removed: usize,
    pub hunks: Vec<Hunk>,
    /// Not committed yet (a worktree's file the agent changed and has not committed).
    pub uncommitted: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Hunk {
    /// "@@ -12,8 +12,21 @@ SignupForm"
    pub header: SharedString,
    /// The gutter number of each line.
    pub nums: Vec<usize>,
    pub lines: Vec<DiffLine>,
}

/// A unified diff (`git diff`) as changes: one per file, with every hunk numbered as git counts it (old numbers on
/// removed lines, new numbers on the rest).
pub fn patch_changes(patch: &str) -> Vec<Change> {
    use super::parse::LineKind;
    let mut out: Vec<Change> = Vec::new();
    let (mut old_n, mut new_n) = (0usize, 0usize);
    for line in patch.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let path = rest.rsplit_once(" b/").map(|(_, p)| p).unwrap_or(rest);
            out.push(Change { path: path.to_string().into(), added: 0, removed: 0, hunks: Vec::new(), uncommitted: false });
            continue;
        }
        let Some(c) = out.last_mut() else { continue };
        if line.starts_with("@@ ") {
            let num = |sign: char| -> usize {
                line.split(' ').find_map(|w| w.strip_prefix(sign)).and_then(|w| w.split(',').next()?.parse().ok()).unwrap_or(1)
            };
            (old_n, new_n) = (num('-'), num('+'));
            c.hunks.push(Hunk { header: line.to_string().into(), nums: Vec::new(), lines: Vec::new() });
            continue;
        }
        let Some(h) = c.hunks.last_mut() else {
            if let Some(p) = line.strip_prefix("+++ b/") {
                c.path = p.to_string().into();
            }
            continue;
        };
        let (kind, n) = match line.as_bytes().first() {
            Some(b'+') => {
                c.added += 1;
                new_n += 1;
                (LineKind::Add, new_n - 1)
            }
            Some(b'-') => {
                c.removed += 1;
                old_n += 1;
                (LineKind::Del, old_n - 1)
            }
            Some(b' ') | None => {
                old_n += 1;
                new_n += 1;
                (LineKind::Ctx, new_n - 1)
            }
            _ => continue,
        };
        h.nums.push(n);
        h.lines.push(DiffLine { kind, text: line.get(1..).unwrap_or("").to_string().into() });
    }
    out
}

/// The thread's changes: each changed file diffed against its `.orig` copy (the base commit's
/// content until seq-shell serves real diffs).
pub fn changes(ws: &dyn Workspace) -> Vec<Change> {
    const CHANGED: [&str; 3] = ["src/signup/SignupForm.tsx", "src/signup/useSignup.ts", "docs/launch-plan.md"];
    CHANGED
        .iter()
        .filter_map(|path| {
            let new = String::from_utf8(ws.read(path).ok()?).ok()?;
            let old = ws.read(&format!("{path}.orig")).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
            Some(change(path, &old, &new))
        })
        .collect()
}

/// Diffs `old` against `new` and keeps the hunk from 2 lines before the first change to the end.
pub fn change(path: &str, old: &str, new: &str) -> Change {
    let all = diff_lines(old, new);
    let added = all.iter().filter(|l| l.kind == super::parse::LineKind::Add).count();
    let removed = all.iter().filter(|l| l.kind == super::parse::LineKind::Del).count();
    let first = all.iter().position(|l| l.kind != super::parse::LineKind::Ctx).unwrap_or(0);
    let from = first.saturating_sub(2);
    let lines: Vec<DiffLine> = all[from..].to_vec();
    let start = from + 1;
    let old_n = lines.iter().filter(|l| l.kind != super::parse::LineKind::Add).count();
    let new_n = lines.iter().filter(|l| l.kind != super::parse::LineKind::Del).count();
    let name = function_name(new, start).unwrap_or_default();
    let header = format!("@@ -{start},{old_n} +{start},{new_n} @@ {name}");
    // The reference numbers the hunk's rows one after another.
    let nums = (start..start + lines.len()).collect();
    Change { path: path.to_string().into(), added, removed, hunks: vec![Hunk { header: header.trim_end().to_string().into(), nums, lines }], uncommitted: false }
}

/// The enclosing function's name for a hunk header ("SignupForm"), from the line at `line`.
fn function_name(src: &str, line: usize) -> Option<String> {
    let l = src.lines().nth(line.saturating_sub(1))?;
    let after = l.split("function ").nth(1)?;
    Some(after.split(|c: char| !c.is_alphanumeric() && c != '_').next()?.to_string())
}

/// A terminal command block (215): command, status, duration and output lines.
#[derive(Clone, Debug)]
pub struct Block {
    pub command: SharedString,
    pub ok: bool,
    pub secs: u32,
    pub output: Vec<(Option<bool>, SharedString)>,
}

pub fn terminal_blocks() -> Vec<Block> {
    vec![
        Block { command: "pnpm install".into(), ok: true, secs: 3, output: vec![] },
        Block {
            command: "pnpm test".into(),
            ok: false,
            secs: 4,
            output: vec![
                (Some(true), "useSignup.test.ts".into()),
                (Some(true), "SignupForm.test.tsx".into()),
                (Some(false), "EmailField.test.tsx".into()),
                (None, "expected \"a@b\" to be a valid email".into()),
            ],
        },
    ]
}

/// The terminal's tabs: the first is the real shell (PowerShell on Windows, the login shell on a
/// Mac), then the dev server and the pilot's own session.
pub fn terminal_tabs() -> [&'static str; 3] {
    [shell_label(), "dev server", "Composer 2"]
}

/// The shell the live terminal starts (alacritty's default: PowerShell on Windows, $SHELL elsewhere).
pub fn shell_label() -> &'static str {
    if !nova_kit::keys::is_mac() {
        return "PowerShell";
    }
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        std::env::var("SHELL").ok().and_then(|s| s.rsplit('/').next().map(str::to_string)).filter(|s| !s.is_empty()).unwrap_or_else(|| "zsh".into())
    })
}

/// A slide (211): title in the rail, and for the open one its kicker, headline and columns.
#[derive(Clone, Debug)]
pub struct Slide {
    pub title: SharedString,
    pub kicker: SharedString,
    pub columns: Vec<(SharedString, SharedString, SharedString)>,
    pub notes: SharedString,
}

pub fn slides() -> Vec<Slide> {
    let plain = |t: &str| Slide { title: t.into(), kicker: "Launch".into(), columns: vec![], notes: "".into() };
    vec![
        plain("The new site"),
        plain("Why now"),
        Slide {
            title: "Three milestones, one date".into(),
            kicker: "Plan".into(),
            columns: vec![
                ("Draft".into(), "Nov 4".into(), "Copy and pages".into()),
                ("Signup".into(), "Nov 12".into(), "Email first".into()),
                ("Launch".into(), "Nov 20".into(), "Film and waitlist".into()),
            ],
            notes: "Lead with the date.".into(),
        },
        plain("Rollout"),
        plain("Asks"),
    ]
}

/// The generated tool (214): a signup goal planner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calculator {
    pub visitors: u32,
    /// Share of visitors who sign up, in percent.
    pub rate_pct: u32,
    pub four_weeks: bool,
    /// Launch days count twice (the film and the email bring a second wave).
    pub launch_days: u32,
}

impl Calculator {
    pub const FIXTURE: Calculator = Calculator { visitors: 400, rate_pct: 12, four_weeks: false, launch_days: 2 };

    pub fn days(&self) -> u32 {
        if self.four_weeks {
            28
        } else {
            14
        }
    }

    /// The launch lift as the slider shows it: two launch days in two weeks read 14 %.
    pub fn lift_pct(&self) -> u32 {
        (self.launch_days.min(self.days()) * 100 + self.days() / 2) / self.days()
    }

    /// Signups over the window: visitors a day times the rate, launch days counted twice.
    pub fn signups(&self) -> u32 {
        let days = self.days() + self.launch_days.min(self.days());
        self.visitors * self.rate_pct * days / 100
    }
}

/// "4,800"
pub fn thousands(v: u32) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_follow_the_extension() {
        assert_eq!(Kind::of("docs/launch-plan.md"), Kind::Markdown);
        assert_eq!(Kind::of("assets/hero.png"), Kind::Image);
        assert_eq!(Kind::of("docs/brand-guide.pdf"), Kind::Pdf);
        assert_eq!(Kind::of("research/checklist.csv"), Kind::Csv);
        assert_eq!(Kind::of("config/site.json"), Kind::Json);
        assert_eq!(Kind::of("src/signup/useSignup.ts"), Kind::Code);
        assert_eq!(Kind::of("media/launch-film-v3.mp4"), Kind::Media);
        assert_eq!(Kind::of("decks/site-launch.pptx"), Kind::Slides);
        assert_eq!(Kind::of("LICENSE"), Kind::Text);
        // A page or a drawing is drawn, not shown as its markup.
        assert_eq!(Kind::of("site/index.html"), Kind::Page);
        assert_eq!(Kind::of("site/old.HTM"), Kind::Page);
        assert_eq!(Kind::of("art/logo.svg"), Kind::Page);
    }

    #[test]
    fn the_fixture_workspace_lists_folders_first_and_hides_base_copies() {
        let ws = DiskWorkspace::fixture();
        assert_eq!(ws.name(), "site");
        let root = ws.list("");
        assert!(root.iter().all(|e| e.dir), "the root holds only folders: {root:?}");
        let signup = ws.list("src/signup");
        let names: Vec<&str> = signup.iter().map(|e| file_name(&e.path)).collect();
        assert_eq!(names, ["EmailField.tsx", "fields.ts", "SignupForm.tsx", "useSignup.ts"]);
        assert!(ws.read("../Cargo.toml").is_err(), "never leaves the root");
    }

    /// A file a run named by its whole path outside the thread's folder (Pointcast 2026-12-02: `model-factory.md` in
    /// another project while the thread's folder was Agent Work) reads in the pane, in a folder or none; a relative
    /// name still never climbs out of the folder.
    #[test]
    fn a_file_named_by_its_whole_path_reads_in_any_workspace() {
        let dir = std::env::temp_dir().join(format!("ws-abs-{}", std::process::id()));
        let (root, other) = (dir.join("Agent Work"), dir.join("Pure3SI").join("docs"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let file = other.join("model-factory.md");
        std::fs::write(&file, "# Model Factory\n").unwrap();
        let whole = file.to_string_lossy().replace('\\', "/");
        let ws = DiskWorkspace::folder(&root);
        assert_eq!(ws.read(&whole).unwrap(), b"# Model Factory\n");
        assert_eq!(ws.abs(&whole).map(|p| p.exists()), Some(true));
        assert_eq!(NoFolder.read(&whole).unwrap(), b"# Model Factory\n", "a thread with no folder reads it too");
        assert!(NoFolder.abs(&whole).is_some());
        assert!(ws.read("../Pure3SI/docs/model-factory.md").is_err(), "control: a relative name never leaves the folder");
        assert!(NoFolder.read("model-factory.md").is_err(), "control: no folder, no relative names");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn changes_are_read_from_disk_with_the_reference_counts() {
        let ws = DiskWorkspace::fixture();
        let c = changes(&ws);
        let paths: Vec<&str> = c.iter().map(|c| c.path.as_ref()).collect();
        assert_eq!(paths, ["src/signup/SignupForm.tsx", "src/signup/useSignup.ts", "docs/launch-plan.md"]);
        let table = &c[0];
        assert_eq!(table.hunks.len(), 1);
        let hunk = &table.hunks[0];
        assert_eq!(hunk.nums[0], 12);
        assert_eq!(hunk.nums.len(), hunk.lines.len());
        assert!(hunk.nums.windows(2).all(|w| w[1] == w[0] + 1), "the reference numbers rows one after another");
        assert_eq!(hunk.header.as_ref(), "@@ -12,12 +12,22 @@ SignupForm");
        assert_eq!((table.added, table.removed), (11, 1));
        let kinds: String = hunk
            .lines
            .iter()
            .map(|l| match l.kind {
                super::super::parse::LineKind::Add => '+',
                super::super::parse::LineKind::Del => '-',
                super::super::parse::LineKind::Ctx => ' ',
            })
            .collect();
        // 201: removed 14; added 15, 19-22, 24-26, 30-32 (rows from 12).
        assert_eq!(&kinds[..21], "  -+   ++++ +++   +++");
    }

    #[test]
    fn the_planner_counts_signups() {
        // 400 visitors a day, 12 % sign up, 14 days with two launch days counted twice.
        assert_eq!(Calculator::FIXTURE.signups(), 768);
        assert_eq!(thousands(4800), "4,800");
        assert_eq!(thousands(480), "480");
        assert_eq!(Calculator { four_weeks: true, ..Calculator::FIXTURE }.signups(), 1440);
        assert_eq!(Calculator::FIXTURE.lift_pct(), 14);
    }
}
