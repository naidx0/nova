//! Artifacts: things an agent produced (file writes, HTML outputs) that the pane shows.
//! Versions are kept per key (path or title); each version stores its full content and
//! a line diff count against the previous version.
use crate::event::AgentEvent;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

pub const MAX_BYTES: usize = 512 * 1024;
/// Metadata identity/labels stay small so a bounded page also stays bounded in IPC.
pub const MAX_KEY_BYTES: usize = 4 * 1024;
pub const MAX_PATH_BYTES: usize = 4 * 1024;
pub const MAX_TITLE_BYTES: usize = 1024;
pub const MAX_KIND_BYTES: usize = 128;
pub const MAX_LANGUAGE_BYTES: usize = 128;
pub const MAX_SHA256_BYTES: usize = 64;
pub const META_PAGE_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Artifact {
    pub id: i64,
    pub thread_id: i64,
    pub key: String,
    pub version: i64,
    pub title: String,
    pub path: String,
    pub kind: String,
    pub language: String,
    pub content: String,
    pub added: i64,
    pub removed: i64,
    /// Bytes the agent wrote (the stored `content` is cut to [`MAX_BYTES`]), the SHA-256 of what was written, and
    /// whether `content` is the cut copy. Rows from before these existed read as 0, empty and false.
    #[serde(default)]
    pub size: i64,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub truncated: bool,
}

/// An artifact's identity and version details for a list view. Content is fetched separately when selected.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ArtifactMeta {
    pub id: i64,
    pub thread_id: i64,
    pub key: String,
    pub version: i64,
    pub title: String,
    pub path: String,
    pub kind: String,
    pub language: String,
    pub added: i64,
    pub removed: i64,
    pub size: i64,
    pub sha256: String,
    pub truncated: bool,
}

/// One thing a thread produced, for the pane's Files tab (T52): its latest version, which thread, who made it and when.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ThreadOutput {
    pub artifact_id: i64,
    pub thread_id: i64,
    pub thread_title: String,
    pub key: String,
    pub title: String,
    pub path: String,
    pub kind: String,
    /// The member that posted last before it was made (a Pilot's name), else the thread's agent.
    pub by: String,
    pub at: i64,
}

/// A thread's outputs newest first, and its project's other threads' (`earlier`), newest first.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ThreadOutputs {
    pub here: Vec<ThreadOutput>,
    pub earlier: Vec<ThreadOutput>,
}

/// How much of an artifact's text, in characters, the library keeps for its card's preview.
pub const OUTPUT_PEEK: usize = 600;

/// One artifact in the library (every thread's): its newest version, its thread, who made it and when, and the start
/// of its text ([`OUTPUT_PEEK`] characters) for its card.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Output {
    pub artifact_id: i64,
    pub thread_id: i64,
    pub thread_title: String,
    pub key: String,
    pub title: String,
    pub kind: String,
    pub language: String,
    pub version: i64,
    /// As [`ThreadOutput::by`].
    pub by: String,
    pub at: i64,
    pub peek: String,
}

/// One bounded page of artifact metadata, newest first. `next_before_id` is absent at the end.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ArtifactMetaPage {
    pub items: Vec<ArtifactMeta>,
    pub next_before_id: Option<i64>,
}

/// `text` cut to at most `max` bytes on a character boundary.
pub fn cut_to(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Language from a path or explicit kind.
pub fn language_of(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "tsx" => "tsx",
        "ts" | "mts" => "ts",
        "jsx" => "jsx",
        "js" | "mjs" | "cjs" => "js",
        "rs" => "rust",
        "py" => "python",
        "go" => "go",
        "html" | "htm" => "html",
        "css" => "css",
        "json" => "json",
        "md" => "markdown",
        "toml" => "toml",
        "yml" | "yaml" => "yaml",
        "sh" => "sh",
        "swift" => "swift",
        "sql" => "sql",
        _ => "text",
    }
}

/// `html` renders in Preview; everything else is code (Preview shows the code).
pub fn kind_of(language: &str) -> &'static str {
    match language {
        "html" => "html",
        "markdown" => "markdown",
        "page" => "page",
        _ => "code",
    }
}

/// Build an artifact event for a file the agent wrote.
pub fn artifact_event(path: &str, content: &str) -> AgentEvent {
    let lang = language_of(path);
    let title = Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string();
    AgentEvent::Artifact {
        artifact_id: None,
        version: None,
        key: path.into(),
        title,
        path: path.into(),
        kind: kind_of(lang).into(),
        language: lang.into(),
        content: content.into(),
    }
}

/// Kinds the harness `artifact` tool publishes (docs/CORE-API.md "Harness tools").
/// `page` is Nova's own document (docs/plans/pages-plan.md): `{title, blocks: [{kind, data}]}` JSON the app draws natively.
pub const PUBLISH_KINDS: [&str; 6] = ["html", "markdown", "svg", "csv", "json", "page"];

/// An artifact an agent published with the harness `artifact` tool, checked and ready to store. It is content, not a
/// file: `path` stays empty, so the pane never reads the agent's filesystem for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Publish {
    /// The artifact's id: what the agent passes back to update it, and the store key its versions share.
    pub key: String,
    pub title: String,
    /// How the store and the pane keep it (`kind_of(language)`).
    pub kind: String,
    pub language: String,
    pub content: String,
}

impl Publish {
    /// The event the chat and the pane read (a chip in the chat, the newest version in the pane).
    pub fn event(&self) -> AgentEvent {
        AgentEvent::Artifact {
            artifact_id: None,
            version: None,
            key: self.key.clone(),
            title: self.title.clone(),
            path: String::new(),
            kind: self.kind.clone(),
            language: self.language.clone(),
            content: self.content.clone(),
        }
    }
}

/// A title as an id: lower-case letters and digits, other runs of characters one `-`, at most 64 characters.
pub fn slug(title: &str) -> String {
    let mut s = String::new();
    for c in title.chars() {
        if c.is_alphanumeric() {
            s.extend(c.to_lowercase());
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
        if s.chars().count() >= 64 {
            break;
        }
    }
    let s = s.trim_end_matches('-').to_string();
    if s.is_empty() {
        "artifact".into()
    } else {
        s
    }
}

/// Check one `artifact` tool call. `kind` is one of [`PUBLISH_KINDS`]; `content` is not empty and at most [`MAX_BYTES`];
/// the artifact is named by `id` (an update of that artifact) or by `title` (whose [`slug`] becomes the id, so
/// publishing the same title again is a new version of it). The error says what to fix, for the agent to read.
pub fn publish(
    id: Option<&str>,
    title: Option<&str>,
    kind: &str,
    content: &str,
) -> Result<Publish, String> {
    let kind = kind.trim().to_ascii_lowercase();
    let language = match kind.as_str() {
        "html" | "markdown" | "svg" | "csv" | "json" | "page" => kind.clone(),
        "md" => "markdown".into(),
        other => {
            return Err(format!(
                "unknown artifact kind {other:?}: use one of {}",
                PUBLISH_KINDS.join(", ")
            ));
        }
    };
    if content.trim().is_empty() {
        return Err("the artifact has no content".into());
    }
    if content.len() > MAX_BYTES {
        return Err(format!(
            "the artifact is {} bytes; the limit is {MAX_BYTES}",
            content.len()
        ));
    }
    if language == "json" {
        crate::json_from_str::<serde_json::Value>(content)
            .map_err(|e| format!("the json artifact does not parse: {e}"))?;
    }
    // A page names itself: its own title when the call gave none.
    let page_title = match language.as_str() {
        "page" => {
            let v = crate::json_from_str::<serde_json::Value>(content)
                .map_err(|e| format!("the page does not parse: {e}"))?;
            check_page(&v)?;
            v["title"].as_str().map(str::to_string)
        }
        _ => None,
    };
    let id = id.map(str::trim).filter(|s| !s.is_empty());
    let title = title
        .or(page_title.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(id) = id {
        if id.chars().count() > 128 || id.chars().any(char::is_control) {
            return Err(
                "an artifact id is at most 128 characters, with no control characters".into(),
            );
        }
    }
    let key = match (id, title) {
        (Some(id), _) => id.to_string(),
        (None, Some(t)) => slug(t),
        (None, None) => {
            return Err("an artifact needs a title (or the id of the one to update)".into());
        }
    };
    Ok(Publish {
        title: title.unwrap_or(&key).chars().take(120).collect(),
        kind: kind_of(language_name(&language)).into(),
        language,
        key,
        content: content.into(),
    })
}

fn language_name(l: &str) -> &str {
    match l {
        "html" => "html",
        "markdown" => "markdown",
        "page" => "page",
        _ => "text",
    }
}

/// Kinds accepted by the harness `show` tool. A page is a versioned document made of [`PAGE_BLOCKS`].
pub const SHOW_KINDS: [&str; 16] = [
    "file",
    "artifact",
    "stats",
    "table",
    "explorer",
    "chart",
    "checklist",
    "links",
    "sources",
    // One number moving: a sparkline, the value, the value before, the change.
    "trend",
    // One measure across a few things: a labelled bar each, its value at the bar's end.
    "compare",
    // A small table as BRAND's list: up to 5 columns and 8 rows, a hairline between rows.
    "rows",
    "page",
    // A question card: "Start recording and showcase?" with Yes and No; the app starts
    // Record (or Ask) only on Yes, so an agent can offer a mic or screen session but never open one.
    "voice_start",
    // An interactive setting card or quote in the chat: renders live toggles/pickers bound to Settings.
    "setting",
    // A small visual inside the reply (`{v: 1, title, html, height?}`): the app compiles the markup to its HTML and SVG
    // subset and draws it in a sandboxed frame; a fence written `nova-ui` in the reply is the same card.
    "inline",
];

/// Fixed setting keys a `show {kind: "setting"}` card may reference, alongside `tool.<slug>` connector switches.
pub const SETTING_CARD_KEYS: [&str; 29] = [
    "theme",
    "accent",
    "text_size",
    "compact_sidebar",
    "show_marks",
    "restore_last",
    "language",
    "default_pilot",
    "default_model",
    "sandbox",
    "permission",
    "daily_spend_limit",
    "spend_limit",
    "browser",
    "computer",
    "notify_waiting",
    "notify_mentions",
    "notify_finished",
    "notify_failed",
    "notify_digest",
    "quiet_hours",
    "urgent_through",
    "delete_after",
    "touch_id",
    "crash_reports",
    "usage_stats",
    "parallel_runs",
    "run_timeout",
    "internet",
];

/// System-level switches also allowed on a `setting` card.
const SYSTEM_SETTING_KEYS: [&str; 2] = ["start_at_login", "keep_awake"];

/// Whether `key` is a valid setting key for a `show {kind: "setting"}` card (fail closed).
pub fn is_valid_setting_key(key: &str) -> bool {
    if SETTING_CARD_KEYS.contains(&key) || SYSTEM_SETTING_KEYS.contains(&key) {
        return true;
    }
    key.strip_prefix("tool.").is_some_and(|slug| {
        !slug.is_empty()
            && slug.len() <= 64
            && slug
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
    })
}

/// Blocks a page may hold (app/ui/src/pages.ts `PAGE_BLOCKS`): a closed list, so a page is data the app draws, never code.
/// Pages (docs/plans/pages-plan.md) add media and writing: `image`, `video`, `pdf` and `file` name a file in the chat's
/// folder (`path`); `web` a page (`url`, http or https); `code`, `quote`, `divider`; `drawing` pen strokes.
/// The icons an HTML artifact may draw (`<i class="seq-icon" data-icon="NAME"></i>`): the app's own line set, which
/// the preview fills in. The app draws exactly these; `show` help lists them for Pilots.
pub const ARTIFACT_ICONS: [&str; 30] = [
    "check",
    "x",
    "alert-triangle",
    "alert-circle",
    "clock",
    "calendar",
    "file",
    "folder",
    "globe",
    "link",
    "search",
    "bar-chart",
    "table",
    "mail",
    "message",
    "sparkle",
    "bot",
    "plug",
    "lock",
    "key",
    "play",
    "arrow-up-right",
    "refresh",
    "code",
    "terminal",
    "git-branch",
    "layers",
    "bell",
    "pencil",
    "hand",
];

/// How an HTML artifact looks when the person asked for no design and has no project design: what `show` help tells
/// a Pilot. The variables and classes are the ones the preview puts first in every HTML artifact.
pub fn artifact_style_help() -> String {
    format!(
        "Design order: what the person asked for, else their project's design system, else the app's own look, which every html artifact already has: write plain semantic html and set no fonts, colours, backgrounds or page widths of your own. \
Variables: --seq-bg, --seq-text, --seq-text-2, --seq-text-3, --seq-fill (the one grey), --seq-hairline, --seq-border, --seq-accent (links only), --seq-ok, --seq-warn, --seq-bad, --seq-radius, --seq-radius-card, --seq-font, --seq-display, --seq-mono. \
Pieces: <div class=\"seq-notice\"><i class=\"seq-icon\" data-icon=\"alert-triangle\"></i>One sentence.</div>; <span class=\"seq-dot ok\"></span> (ok, warn, bad); <span class=\"seq-mark\">A few words</span>; <div class=\"seq-stats\"><div class=\"seq-stat\"><span class=\"label\">Tasks</span><span class=\"value\">41</span><span class=\"delta\">+12</span></div></div>; <i class=\"seq-icon\" data-icon=\"NAME\"></i>, NAME one of {}. \
Rules: no emoji, no coloured side stripes, no tinted boxes, sentence case, one h1. Anything about this app itself (the person's usage, Pilots, runs, costs) is a native page: show kind page, not html.",
        ARTIFACT_ICONS.join(", ")
    )
}

pub const PAGE_BLOCKS: [&str; 22] = [
    "heading",
    "text",
    "controls",
    "stats",
    "trend",
    "compare",
    "rows",
    "table",
    "explorer",
    "chart",
    "checklist",
    "links",
    "sources",
    "image",
    "video",
    "pdf",
    "file",
    "web",
    "code",
    "quote",
    "divider",
    "drawing",
];

/// Most strokes one drawing holds, and most points one stroke holds.
pub const DRAWING_MAX_STROKES: usize = 400;
pub const DRAWING_MAX_POINTS: usize = 2000;

/// The media, writing and drawing blocks a page adds to the card kinds: `None` for a kind that is not one of them.
fn check_page_block(kind: &str, d: &serde_json::Value) -> Option<Result<(), String>> {
    use serde_json::Value;
    let s = |k: &str| {
        d.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|x| !x.is_empty())
    };
    let path_ok = s("path").is_some_and(|p| !p.contains('\0'));
    Some(match kind {
        "image" | "video" | "pdf" | "file" => {
            if path_ok {
                Ok(())
            } else {
                Err(format!(
                    "a {kind} block needs data: {{path, caption?}} (a file in the chat's folder)"
                ))
            }
        }
        "web" => match s("url") {
            Some(u) if u.starts_with("https://") || u.starts_with("http://") => Ok(()),
            _ => Err("a web block needs data: {url: http or https, caption?}".into()),
        },
        "code" => s("text")
            .map(|_| ())
            .ok_or_else(|| "a code block needs data: {text, language?}".into()),
        "quote" => s("text")
            .map(|_| ())
            .ok_or_else(|| "a quote block needs data: {text, by?}".into()),
        "divider" => Ok(()),
        "drawing" => {
            let strokes = d.get("strokes").and_then(Value::as_array);
            let ok = strokes.is_some_and(|st| {
                st.len() <= DRAWING_MAX_STROKES
                    && st.iter().all(|k| {
                        k.get("points").and_then(Value::as_array).is_some_and(|p| {
                            !p.is_empty()
                                && p.len() <= DRAWING_MAX_POINTS
                                && p.iter().all(|xy| {
                                    xy.as_array().is_some_and(|a| {
                                        a.len() == 2 && a.iter().all(Value::is_number)
                                    })
                                })
                        })
                    })
            });
            if ok {
                Ok(())
            } else {
                Err(format!(
                    "a drawing block needs data: {{strokes: [{{points: [[x, y], ...], color?, width?}}], width?, height?}} (at most {DRAWING_MAX_STROKES} strokes of {DRAWING_MAX_POINTS} points)"
                ))
            }
        }
        _ => return None,
    })
}

/// Most blocks one page holds (pages.ts `CAPS.blocks`).
pub const PAGE_MAX_BLOCKS: usize = 50;

/// One `show` call of kind `page`: a title and 1 to [`PAGE_MAX_BLOCKS`] blocks, each a known block kind with the data its card
/// reads. The first bad block is named in the error, so the agent can fix it.
pub fn check_page(data: &serde_json::Value) -> Result<(), String> {
    check_page_in(data, None)
}

/// [`check_page`] for a page shown in `thread`: its links may name a ticket, a Page or a file (slice 7c).
pub fn check_page_in(data: &serde_json::Value, thread: Option<i64>) -> Result<(), String> {
    use serde_json::Value;
    let title = data
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if title.is_empty() {
        return Err("a page widget needs title: a non-empty string".into());
    }
    let blocks = data
        .get("blocks")
        .and_then(Value::as_array)
        .filter(|b| !b.is_empty())
        .ok_or("a page widget needs blocks: [{kind, data}] (at least one)")?;
    if blocks.len() > PAGE_MAX_BLOCKS {
        return Err(format!("a page holds at most {PAGE_MAX_BLOCKS} blocks"));
    }
    for (i, b) in blocks.iter().enumerate() {
        let kind = b.get("kind").and_then(Value::as_str).unwrap_or("");
        let d = b.get("data").unwrap_or(&Value::Null);
        let text = d.get("text").and_then(Value::as_str);
        let r = match kind {
            "heading" => {
                let level_ok = d
                    .get("level")
                    .is_none_or(|l| matches!(l.as_u64(), Some(1..=3)));
                if text.is_some_and(|t| !t.trim().is_empty()) && level_ok {
                    Ok(())
                } else {
                    Err("a heading block needs data: {text, level?: 1, 2 or 3}".to_string())
                }
            }
            "text" => text
                .map(|_| ())
                .ok_or("a text block needs data: {text}".to_string()),
            "controls" => {
                let options = d
                    .get("options")
                    .and_then(Value::as_array)
                    .is_some_and(|o| !o.is_empty() && o.iter().all(Value::is_string));
                let column = d.get("column").is_none_or(|c| c.as_u64().is_some());
                if d.get("label").is_some_and(Value::is_string) && options && column {
                    Ok(())
                } else {
                    Err(
                        "a controls block needs data: {label, options: string[], column?}"
                            .to_string(),
                    )
                }
            }
            k if check_page_block(k, d).is_some() => check_page_block(k, d).unwrap(),
            k if PAGE_BLOCKS.contains(&k) => check_widget_in(k, d, thread),
            _ => Err(format!(
                "unknown block kind {kind:?}: use one of {}",
                PAGE_BLOCKS.join(", ")
            )),
        };
        r.map_err(|e| format!("page block {}: {e}", i + 1))?;
    }
    Ok(())
}

/// A shown card's one button (genui slice 8): `{label, href}` opens a place (an http(s) URL, or an in-app address as a
/// links card takes it), or `{label, say}` sends its words as the person's message. Nothing else runs from a card.
pub fn check_action(a: &serde_json::Value, thread: Option<i64>) -> Result<(), String> {
    let text = |k: &str, max: usize| {
        a[k].as_str()
            .is_some_and(|s| (1..=max).contains(&s.trim().chars().count()))
    };
    let href = a["href"].as_str().is_some_and(|h| {
        h.starts_with("https://")
            || h.starts_with("http://")
            || crate::applink::parse_in(h, thread).is_some()
    });
    let ok = a.is_object()
        && text("label", 32)
        && match (a.get("href"), a.get("say")) {
            (Some(_), None) => href,
            (None, Some(_)) => text("say", 200),
            _ => false,
        };
    if ok {
        Ok(())
    } else {
        Err("a card's action is {label, href} (an http(s) URL or a place in this app) or {label, say} (words the person sends); label 1 to 32 characters, say 1 to 200".into())
    }
}

/// The most points a trend's sparkline takes.
pub const TREND_MAX: usize = 120;

/// The most bars one compare card draws.
pub const COMPARE_MAX: usize = 8;

/// An `inline` card (`{v: 1, title, html, height?}`): its title and markup in UTF-8 bytes, and its height hint in CSS
/// pixels. The app compiles the markup to its visual subset and shows anything outside it as source.
pub const INLINE_TITLE_MAX: usize = 120;
pub const INLINE_HTML_MAX: usize = 32 * 1024;
pub const INLINE_HEIGHT: std::ops::RangeInclusive<u64> = 80..=2000;

/// The most columns and rows one rows card draws.
pub const ROWS_COLS: usize = 5;
pub const ROWS_MAX: usize = 8;

/// An `inline` card's envelope: exactly `v: 1`, `title`, `html` and an optional `height`, within their limits. It takes
/// no action, URL or anything else; what the markup may hold is the app's compiler's to say.
fn check_inline(data: &serde_json::Value) -> Result<(), String> {
    let shape = "an inline widget needs exactly {v: 1, title: string (1 to 120 bytes), html: string (at most 32 KiB), height?: integer 80 to 2000}";
    let obj = data.as_object().ok_or(shape)?;
    let title = data["title"].as_str().map(str::trim).unwrap_or_default();
    let html = data["html"].as_str().unwrap_or_default();
    let ok = obj
        .keys()
        .all(|k| matches!(k.as_str(), "v" | "title" | "html" | "height"))
        && data["v"].as_u64() == Some(1)
        && !title.is_empty()
        && title.len() <= INLINE_TITLE_MAX
        && !html.trim().is_empty()
        && html.len() <= INLINE_HTML_MAX
        && (data["height"].is_null()
            || data["height"]
                .as_u64()
                .is_some_and(|h| INLINE_HEIGHT.contains(&h)));
    if ok {
        Ok(())
    } else {
        Err(shape.into())
    }
}

/// Check one `show` tool call against the shape its card reads (the same checks as genui.ts `widgetValid`), so a
/// card that could not be drawn is refused with a reason the agent can fix instead of reaching the chat.
pub fn check_widget(kind: &str, data: &serde_json::Value) -> Result<(), String> {
    check_widget_in(kind, data, None)
}

/// [`check_widget`] for a card shown in `thread` (the run's chat): a link there may also name a ticket, a Page or a file,
/// which open beside that thread (docs/genui-plan.md slice 7c). With no thread they are no place.
pub fn check_widget_in(
    kind: &str,
    data: &serde_json::Value,
    thread: Option<i64>,
) -> Result<(), String> {
    use serde_json::Value;
    let arr = |v: &Value, k: &str| v.get(k).and_then(Value::as_array).cloned();
    let need = |ok: bool, what: &str| {
        if ok {
            Ok(())
        } else {
            Err(format!("a {kind} widget needs {what}"))
        }
    };
    if !SHOW_KINDS.contains(&kind) {
        return Err(format!(
            "unknown widget kind {kind:?}: use one of {}",
            SHOW_KINDS.join(", ")
        ));
    }
    let Some(fields) = data.as_object() else {
        return Err("widget data must be a JSON object".into());
    };
    if kind == "file" {
        return need(
            thread.is_some()
                && fields.keys().all(|k| matches!(k.as_str(), "path" | "title"))
                && data["path"].as_str().is_some_and(|p| p.trim() == p && crate::applink::rel_path(p))
                && data.get("title").is_none_or(|v| {
                    v.as_str().is_some_and(|t| {
                        !t.trim().is_empty() && t.len() <= INLINE_TITLE_MAX && !t.chars().any(char::is_control)
                    })
                }),
            "a chat, path relative to its project (forward slashes, no ..), title? (up to 120 bytes)",
        );
    }
    if kind == "artifact" {
        return need(
            thread.is_some()
                && fields.len() == 1
                && data["id"].as_str().is_some_and(|id| {
                    !id.trim().is_empty()
                        && id.chars().count() <= 128
                        && !id.chars().any(char::is_control)
                }),
            "a chat and the id returned by artifact in that chat",
        );
    }
    if kind == "inline" {
        return check_inline(data);
    }
    if !matches!(kind, "page" | "voice_start" | "setting") && !data["action"].is_null() {
        check_action(&data["action"], thread)?;
    }
    match kind {
        "page" => check_page_in(data, thread),
        "voice_start" => need(
            matches!(data["mode"].as_str(), Some("record" | "ask"))
                && (data["title"].is_null()
                    || data["title"]
                        .as_str()
                        .is_some_and(|t| t.chars().count() <= 80)),
            "mode: record|ask, title?: string (80 characters at most)",
        ),
        "stats" => need(
            arr(data, "items")
                .is_some_and(|i| i.iter().all(|s| s["k"].is_string() && s["v"].is_string())),
            "items: [{k, v, d?, bars: number[]}]",
        ),
        "trend" => need(
            arr(data, "series").is_some_and(|s| {
                (2..=TREND_MAX).contains(&s.len()) && s.iter().all(|v| v.as_f64().is_some_and(f64::is_finite))
            }) && data["value"].as_str().is_some_and(|v| (1..=24).contains(&v.trim().chars().count()))
                && data["delta"].as_f64().is_some_and(f64::is_finite)
                && (data["previous"].is_null() || data["previous"].is_string())
                && matches!(data["better"].as_str(), None | Some("up" | "down")),
            "label?, value: string, previous?: string, delta: number (percent), series: number[] (2 to 120), better?: up|down",
        ),
        "compare" => need(
            arr(data, "items").is_some_and(|i| {
                (2..=COMPARE_MAX).contains(&i.len())
                    && i.iter().all(|x| {
                        x["label"].as_str().is_some_and(|l| !l.trim().is_empty())
                            && x["value"].as_f64().is_some_and(|v| v.is_finite() && v >= 0.0)
                            && (x["shown"].is_null() || x["shown"].is_string())
                    })
                    && i.iter().any(|x| x["value"].as_f64().is_some_and(|v| v > 0.0))
            }) && (data["label"].is_null() || data["label"].is_string()),
            "label?, items: [{label, value: number (0 or more), shown?: string}] (2 to 8, one above 0)",
        ),
        "rows" => need(
            arr(data, "cols").is_some_and(|c| (1..=ROWS_COLS).contains(&c.len()) && c.iter().all(Value::is_string))
                && arr(data, "rows").is_some_and(|r| {
                    (1..=ROWS_MAX).contains(&r.len())
                        && r.iter().all(|r| {
                            r.as_array().is_some_and(|r| {
                                r.len() == data["cols"].as_array().map_or(0, Vec::len) && r.iter().all(Value::is_string)
                            })
                        })
                }),
            "cols: string[] (1 to 5), rows: string[][] (1 to 8, each as long as cols)",
        ),
        "table" => need(
            arr(data, "cols").is_some()
                && arr(data, "rows").is_some_and(|r| r.iter().all(Value::is_array)),
            "cols: string[] and rows: string[][]",
        ),
        "explorer" => need(
            arr(data, "tables").is_some_and(|t| {
                !t.is_empty()
                    && t.iter()
                        .all(|t| t["cols"].is_array() && t["sample"].is_array())
            }),
            "tables: [{name, rows, cols: [name, type][], sample: string[][]}] (at least one)",
        ),
        "chart" => need(
            arr(data, "labels").is_some()
                && arr(data, "series").is_some_and(|s| s.iter().all(|s| s["values"].is_array())),
            "labels: string[] and series: [{name, color, values: number[]}]",
        ),
        "checklist" => need(
            arr(data, "items").is_some_and(|i| {
                i.iter().all(|x| {
                    x["label"].is_string()
                        && matches!(x["state"].as_str(), Some("done" | "running" | "todo"))
                })
            }),
            "items: [{label, state: done|running|todo, note?}]",
        ),
        "links" => need(
            arr(data, "items").is_some_and(|i| {
                i.iter().all(|x| {
                    x["label"].is_string()
                        && x["href"]
                            .as_str()
                            .is_some_and(|h| {
                                h.starts_with("https://")
                                    || h.starts_with("http://")
                                    || crate::applink::parse_in(h, thread).is_some()
                            })
                })
            }),
            "items: [{label, href: http or https URL, sequence://settings/<page>, sequence://setting/<key>, sequence://thread/<id>, or in a chat sequence://ticket/<id>, sequence://page/<key> or sequence://file/<path in its project>, note?}]",
        ),
        "setting" => {
            let title_ok = data["title"].is_null()
                || data["title"]
                    .as_str()
                    .is_some_and(|t| t.chars().count() <= 80);
            let ws_ok = data["workspace"].is_null()
                || data["workspace"].as_str().is_some_and(|w| {
                    !w.is_empty()
                        && w.len() <= 64
                        && w.chars().all(|c| {
                            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')
                        })
                });
            let items_ok = arr(data, "items").is_some_and(|i| {
                !i.is_empty()
                    && i.len() <= 8
                    && i.iter().all(|x| {
                        x["key"].as_str().is_some_and(is_valid_setting_key)
                            && (x["label"].is_null()
                                || x["label"].as_str().is_some_and(|s| s.chars().count() <= 80))
                            && (x["note"].is_null()
                                || x["note"].as_str().is_some_and(|s| s.chars().count() <= 160))
                            && (x["quote"].is_null() || x["quote"].is_boolean())
                    })
            });
            need(
                title_ok && ws_ok && items_ok,
                "title?: string, workspace?: string, items: [{key, label?, note?, proposed?, quote?}] (1 to 8 known setting keys)",
            )
        }
        _ => need(
            arr(data, "items").is_some_and(|i| i.iter().all(|x| x["label"].is_string())),
            "items: [{n, label}]",
        ),
    }
}

/// A `show {kind: "page"}` call as a page artifact: named by its `key` (else its title), so showing it again is its next
/// version, and kept like any artifact (versions, the chat's chip, Docs, the pane).
pub fn page_from_show(data: &serde_json::Value) -> Result<Publish, String> {
    let key = data["key"].as_str();
    let title = data["title"].as_str();
    publish(key, title, "page", &data.to_string())
}

/// Load an on-disk artifact (bounded) when the event did not carry content.
pub fn load(path: &str, cwd: &Path) -> Option<String> {
    let p = if Path::new(path).is_absolute() {
        Path::new(path).to_path_buf()
    } else {
        cwd.join(path)
    };
    match crate::fsx::read_capped(&p, MAX_BYTES) {
        crate::fsx::Capped::Bytes(b) => String::from_utf8(b).ok(),
        _ => None,
    }
}

/// Lines added and removed between two versions (multiset line diff: cheap, order-insensitive,
/// exact for pure additions and deletions, close enough for a badge).
pub fn line_diff(old: &str, new: &str) -> (i64, i64) {
    let mut counts: HashMap<&str, i64> = HashMap::new();
    for l in old.lines() {
        *counts.entry(l).or_default() += 1;
    }
    let mut added = 0;
    for l in new.lines() {
        match counts.get_mut(l) {
            Some(c) if *c > 0 => *c -= 1,
            _ => added += 1,
        }
    }
    let removed = counts.values().filter(|c| **c > 0).sum();
    (added, removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_voice_start_card_names_a_mode_and_nothing_starts_without_one() {
        use serde_json::json;
        assert!(check_widget("voice_start", &json!({"mode": "record"})).is_ok());
        assert!(check_widget(
            "voice_start",
            &json!({"mode": "ask", "title": "Show me the bug?"})
        )
        .is_ok());
        for bad in [
            json!({}),
            json!({"mode": "talk"}),
            json!({"mode": "record", "title": 3}),
            json!({"mode": "record", "title": "x".repeat(81)}),
        ] {
            assert!(check_widget("voice_start", &bad).is_err(), "{bad}");
        }
        // It is a chat card, never a page block (a page cannot start a recording).
        assert!(!PAGE_BLOCKS.contains(&"voice_start"));
    }

    #[test]
    fn inline_references_need_a_chat_and_only_take_a_path_or_published_key() {
        use serde_json::json;
        for (kind, data) in [
            ("file", json!({"path":"specs/v1.md","title":"Draft"})),
            ("artifact", json!({"id":"report"})),
        ] {
            assert_eq!(check_widget_in(kind, &data, Some(7)), Ok(()));
            assert!(check_widget(kind, &data).is_err());
        }
        for path in [
            "", "../a", "x/../a", "x\\..\\a", "/a", "D:/a", " ../a", "a\0b",
        ] {
            assert!(
                check_widget_in("file", &json!({"path":path}), Some(7)).is_err(),
                "{path}"
            );
        }
        for (kind, data) in [
            ("file", json!({"path":"a","title":42})),
            ("file", json!({"path":"a","thread":"9"})),
            ("artifact", json!({"id":12})),
            ("artifact", json!({"id":"  "})),
            ("artifact", json!({"id":"report","artifact_id":1})),
        ] {
            assert!(check_widget_in(kind, &data, Some(7)).is_err(), "{data}");
        }
    }

    #[test]
    fn diff_and_language() {
        assert_eq!(line_diff("a\nb\nc", "a\nB\nc\nd"), (2, 1));
        assert_eq!(line_diff("", "x\ny"), (2, 0));
        assert_eq!(language_of("src/Pricing.tsx"), "tsx");
        assert_eq!(kind_of(language_of("index.html")), "html");
    }

    #[test]
    fn a_published_artifact_is_named_by_its_id_or_its_title() {
        let p = publish(None, Some("Sequence landing page"), "html", "<h1>Hi</h1>").unwrap();
        assert_eq!(
            (
                p.key.as_str(),
                p.title.as_str(),
                p.kind.as_str(),
                p.language.as_str()
            ),
            (
                "sequence-landing-page",
                "Sequence landing page",
                "html",
                "html"
            )
        );
        assert!(matches!(p.event(), AgentEvent::Artifact { ref path, .. } if path.is_empty()));
        // The id it was given back updates that artifact, whatever the title says now.
        let u = publish(
            Some("sequence-landing-page"),
            Some("Landing v2"),
            "html",
            "<h1>2</h1>",
        )
        .unwrap();
        assert_eq!(
            (u.key.as_str(), u.title.as_str()),
            ("sequence-landing-page", "Landing v2")
        );
        for (kind, lang, store) in [
            ("markdown", "markdown", "markdown"),
            ("md", "markdown", "markdown"),
            ("svg", "svg", "code"),
            ("csv", "csv", "code"),
            ("json", "json", "code"),
        ] {
            let p = publish(None, Some("x"), kind, "{\"a\":1}").unwrap();
            assert_eq!(
                (p.language.as_str(), p.kind.as_str()),
                (lang, store),
                "{kind}"
            );
        }
        assert_eq!(slug("  Q3: Revenue / Plan!  "), "q3-revenue-plan");
        assert_eq!(slug("!!!"), "artifact");
    }

    #[test]
    fn a_bad_publish_says_what_to_fix() {
        let e = |r: Result<Publish, String>| r.unwrap_err();
        assert!(e(publish(None, Some("t"), "pdf", "x")).contains("html, markdown, svg, csv, json"));
        assert!(e(publish(None, Some("t"), "html", "  ")).contains("no content"));
        // A page is checked block by block, names itself, and is kept as kind `page`.
        let page = r#"{"title":"Launch report","blocks":[{"kind":"heading","data":{"text":"Week 1"}},{"kind":"text","data":{"text":"On track."}}]}"#;
        let p = publish(None, None, "page", page).unwrap();
        assert_eq!(
            (
                p.key.as_str(),
                p.title.as_str(),
                p.kind.as_str(),
                p.language.as_str()
            ),
            ("launch-report", "Launch report", "page", "page")
        );
        assert!(e(publish(None, None, "page", "{")).contains("does not parse"));
        assert!(e(publish(
            None,
            None,
            "page",
            r#"{"title":"t","blocks":[{"kind":"marquee","data":{}}]}"#
        ))
        .contains("unknown block kind"));
        // Media, writing and drawing blocks.
        let ok = |b: serde_json::Value| {
            publish(
                None,
                Some("t"),
                "page",
                &serde_json::json!({"title": "t", "blocks": [b]}).to_string(),
            )
        };
        for b in [
            serde_json::json!({"kind": "image", "data": {"path": "shots/hero.png", "caption": "Hero"}}),
            serde_json::json!({"kind": "video", "data": {"path": "media/film.mp4"}}),
            serde_json::json!({"kind": "pdf", "data": {"path": "docs/brief.pdf"}}),
            serde_json::json!({"kind": "file", "data": {"path": "decks/launch.pptx"}}),
            serde_json::json!({"kind": "web", "data": {"url": "http://localhost:3000/"}}),
            serde_json::json!({"kind": "code", "data": {"text": "fn main() {}", "language": "rust"}}),
            serde_json::json!({"kind": "quote", "data": {"text": "Ship it.", "by": "Lead"}}),
            serde_json::json!({"kind": "divider", "data": {}}),
            serde_json::json!({"kind": "drawing", "data": {"strokes": [{"points": [[0, 0], [10, 12]], "color": "#2f6bff"}]}}),
        ] {
            assert!(ok(b.clone()).is_ok(), "{b}");
        }
        assert!(e(ok(serde_json::json!({"kind": "image", "data": {}})))
            .contains("a image block needs data: {path"));
        assert!(e(ok(
            serde_json::json!({"kind": "web", "data": {"url": "file:///etc/passwd"}})
        ))
        .contains("http or https"));
        assert!(e(ok(
            serde_json::json!({"kind": "drawing", "data": {"strokes": [{"points": [[1]]}]}})
        ))
        .contains("drawing block needs"));
        let shown = serde_json::json!({"title": "Launch report", "key": "launch", "blocks": [{"kind": "text", "data": {"text": "x"}}]});
        let p = page_from_show(&shown).unwrap();
        assert_eq!(
            (p.key.as_str(), p.kind.as_str()),
            ("launch", "page"),
            "a shown page keeps its key, so showing it again is a new version"
        );
        assert!(e(publish(None, None, "html", "x")).contains("needs a title"));
        assert!(e(publish(None, Some("t"), "json", "{nope")).contains("does not parse"));
        let big = "x".repeat(MAX_BYTES + 1);
        assert!(e(publish(None, Some("t"), "html", &big)).contains("limit"));
        assert!(
            publish(None, Some("t"), "html", &big[1..]).is_ok(),
            "the limit itself is allowed"
        );
    }

    #[test]
    fn widgets_are_checked_against_the_shape_their_card_reads() {
        use serde_json::json;
        let ok = [
            (
                "stats",
                json!({"items":[{"k":"Users","v":"1,204","bars":[1,2]}]}),
            ),
            ("table", json!({"cols":["a"],"rows":[["1"]]})),
            (
                "explorer",
                json!({"name":"db","sub":"","tables":[{"name":"t","rows":1,"cols":[["id","int"]],"sample":[["1"]]}]}),
            ),
            (
                "chart",
                json!({"title":"t","labels":["Mon"],"series":[{"name":"a","color":"#f00","values":[1]}],"source":"log"}),
            ),
            (
                "checklist",
                json!({"title":"t","items":[{"label":"a","state":"done"}]}),
            ),
            (
                "links",
                json!({"items":[{"label":"Docs","href":"https://example.com"}]}),
            ),
            (
                "links",
                json!({"items":[{"label":"Theme","href":"sequence://setting/theme"},{"label":"Tools","href":"sequence://settings/tools"},{"label":"Launch","href":"sequence://thread/42"}]}),
            ),
            ("sources", json!({"items":[{"n":1,"label":"README"}]})),
        ];
        for (k, d) in &ok {
            assert_eq!(check_widget(k, d), Ok(()), "{k}");
        }
        let bad = [
            ("pie", json!({})),
            ("table", json!({"cols":["a"]})),
            ("chart", json!({"labels":[],"series":[{"name":"a"}]})),
            (
                "checklist",
                json!({"items":[{"label":"a","state":"maybe"}]}),
            ),
            (
                "links",
                json!({"items":[{"label":"x","href":"javascript:alert(1)"}]}),
            ),
            (
                "links",
                json!({"items":[{"label":"x","href":"sequence://setting/not_a_key"}]}),
            ),
            (
                "links",
                json!({"items":[{"label":"x","href":"sequence://ticket/4"}]}),
            ),
            ("explorer", json!({"tables":[]})),
            ("stats", json!("not an object")),
        ];
        for (k, d) in &bad {
            assert!(check_widget(k, d).is_err(), "{k} {d}");
        }
    }

    #[test]
    fn an_inline_card_is_checked_by_its_envelope_and_carries_no_action() {
        use serde_json::json;
        let ok = json!({"v": 1, "title": "Latency", "html": "<section><strong>84 ms</strong></section>", "height": 112});
        assert_eq!(check_widget("inline", &ok), Ok(()));
        assert_eq!(
            check_widget(
                "inline",
                &json!({"v": 1, "title": "Latency", "html": "<p>x</p>"})
            ),
            Ok(())
        );
        assert!(
            !PAGE_BLOCKS.contains(&"inline"),
            "a visual is a reply's, never a page block"
        );
        let title = "\u{e9}".repeat(INLINE_TITLE_MAX / 2);
        assert_eq!(
            check_widget(
                "inline",
                &json!({"v": 1, "title": title, "html": "<p>x</p>"})
            ),
            Ok(()),
            "the title limit counts bytes, and the limit itself is allowed"
        );
        let html = "x".repeat(INLINE_HTML_MAX);
        assert_eq!(
            check_widget("inline", &json!({"v": 1, "title": "t", "html": html})),
            Ok(())
        );
        let bad = [
            json!({"v": 1, "title": "t", "html": "<p>x</p>", "action": {"label": "Go", "say": "go"}}),
            json!({"v": 1, "title": "t", "html": "<p>x</p>", "url": "https://example.com"}),
            json!({"v": 2, "title": "t", "html": "<p>x</p>"}),
            json!({"title": "t", "html": "<p>x</p>"}),
            json!({"v": 1, "title": "  ", "html": "<p>x</p>"}),
            json!({"v": 1, "title": "\u{e9}".repeat(INLINE_TITLE_MAX / 2 + 1), "html": "<p>x</p>"}),
            json!({"v": 1, "title": "t", "html": "x".repeat(INLINE_HTML_MAX + 1)}),
            json!({"v": 1, "title": "t", "html": " "}),
            json!({"v": 1, "title": "t", "html": "<p>x</p>", "height": 79}),
            json!({"v": 1, "title": "t", "html": "<p>x</p>", "height": 2001}),
            json!({"v": 1, "title": "t", "html": "<p>x</p>", "height": 120.5}),
            json!([1]),
        ];
        for d in &bad {
            assert!(check_widget("inline", d).is_err(), "{d}");
        }
    }

    #[test]
    fn a_page_is_checked_block_by_block_and_names_the_bad_one() {
        use serde_json::json;
        let page = json!({"title": "Weekly summary", "type": "Report", "blocks": [
            {"kind": "heading", "data": {"text": "This week", "level": 2}},
            {"kind": "text", "data": {"text": "Agents shipped **14 changes**."}},
            {"kind": "controls", "data": {"label": "Agent", "options": ["All", "Codex"], "column": 1}},
            {"kind": "table", "data": {"cols": ["Change", "Agent"], "rows": [["Cache", "Codex"]]}},
            {"kind": "checklist", "data": {"title": "Next", "items": [{"label": "Ship", "state": "todo"}]}}
        ]});
        assert_eq!(check_widget("page", &page), Ok(()));
        let bad = [
            (
                json!({"blocks": [{"kind": "text", "data": {"text": "x"}}]}),
                "title",
            ),
            (json!({"title": "t", "blocks": []}), "blocks"),
            (
                json!({"title": "t", "blocks": [{"kind": "script", "data": {}}]}),
                "page block 1: unknown block kind",
            ),
            (
                json!({"title": "t", "blocks": [{"kind": "text", "data": {"text": "ok"}}, {"kind": "table", "data": {"cols": ["a"]}}]}),
                "page block 2: a table widget needs",
            ),
            (
                json!({"title": "t", "blocks": [{"kind": "heading", "data": {"text": "x", "level": 4}}]}),
                "heading",
            ),
            (
                json!({"title": "t", "blocks": [{"kind": "controls", "data": {"label": "x", "options": []}}]}),
                "controls",
            ),
            (
                json!({"title": "t", "blocks": [{"kind": "page", "data": {"title": "nested", "blocks": []}}]}),
                "unknown block kind",
            ),
        ];
        for (d, why) in &bad {
            let e = check_widget("page", d).unwrap_err();
            assert!(e.contains(why), "{d}: {e}");
        }
        let many: Vec<_> = (0..=PAGE_MAX_BLOCKS)
            .map(|i| json!({"kind": "text", "data": {"text": format!("b{i}")}}))
            .collect();
        assert!(check_widget("page", &json!({"title": "t", "blocks": many}))
            .unwrap_err()
            .contains("at most 50"));
    }

    #[test]
    fn a_setting_card_accepts_known_keys_and_refuses_unknown_ones() {
        use serde_json::json;
        let ok = json!({
            "title": "Appearance & tools",
            "items": [
                {"key": "theme", "proposed": "dark", "quote": true},
                {"key": "browser", "note": "Allow browsing in this thread"},
                {"key": "tool.github", "label": "GitHub connector"},
                {"key": "permission", "proposed": "ask_first"}
            ]
        });
        assert_eq!(check_widget("setting", &ok), Ok(()));
        for bad in [
            json!({"items": []}),
            json!({"items": [{"key": "not_a_real_setting"}]}),
            json!({"items": [{"key": "tool.bad key"}]}),
            json!({"items": [{"key": "theme", "quote": "yes"}]}),
            json!({"workspace": "bad workspace", "items": [{"key": "theme"}]}),
            json!({"items": (0..9).map(|_| json!({"key": "theme"})).collect::<Vec<_>>()}),
        ] {
            assert!(check_widget("setting", &bad).is_err(), "{bad}");
        }
    }

    /// Slice 7c: a ticket, a Page and a file open beside the card's chat, so a links card (or a page holding one) names
    /// them only when it is shown in one.
    #[test]
    fn a_links_card_names_a_ticket_a_page_or_a_file_only_in_a_chat() {
        use serde_json::json;
        let card = json!({"items": [
            {"label": "Ticket", "href": "sequence://ticket/7"},
            {"label": "Report", "href": "sequence://page/weekly-report"},
            {"label": "Form", "href": "sequence://file/src/form.tsx"}
        ]});
        assert!(
            check_widget("links", &card).is_err(),
            "no chat, no place beside it"
        );
        assert_eq!(check_widget_in("links", &card, Some(3)), Ok(()));
        let page = json!({"title": "Plan", "blocks": [{"kind": "links", "data": card}]});
        assert!(check_widget("page", &page).is_err());
        assert_eq!(check_widget_in("page", &page, Some(3)), Ok(()));
        let out = json!({"items": [{"label": "x", "href": "sequence://file/../secret"}]});
        assert!(
            check_widget_in("links", &out, Some(3)).is_err(),
            "a path out of the project is no place"
        );
    }

    /// docs/genui-plan.md, Show blocks: a trend draws one moving number, so it refuses what it cannot draw (an empty or
    /// one-point series, a point that is not a finite number, no value or change) and takes the price-drop card.
    #[test]
    fn a_trend_refuses_what_it_cannot_draw() {
        let good = serde_json::json!({"label": "Price", "value": "$84", "previous": "$99", "delta": -15.2, "series": [99, 97, 92, 84], "better": "down"});
        assert_eq!(check_widget("trend", &good), Ok(()));
        let without = |k: &str, v: serde_json::Value| {
            let mut d = good.clone();
            d[k] = v;
            check_widget("trend", &d)
        };
        for (k, v) in [
            ("series", serde_json::json!([])),
            ("series", serde_json::json!([3])),
            ("series", serde_json::json!([1, "NaN"])),
            ("series", serde_json::json!([1, null])),
            (
                "series",
                serde_json::json!((0..=TREND_MAX).collect::<Vec<_>>()),
            ),
            ("value", serde_json::json!("")),
            ("value", serde_json::Value::Null),
            ("delta", serde_json::json!("NaN")),
            ("delta", serde_json::Value::Null),
            ("better", serde_json::json!("sideways")),
        ] {
            assert!(without(k, v.clone()).is_err(), "{k} = {v}");
        }
    }

    /// A compare card draws 2 to 8 bars for one measure, so it needs that many labelled, non-negative values and one above 0.
    #[test]
    fn a_compare_refuses_what_it_cannot_draw() {
        let bar = |l: &str, v: f64| serde_json::json!({"label": l, "value": v});
        let good =
            serde_json::json!({"label": "Hours", "items": [bar("North", 12.0), bar("South", 8.0)]});
        assert_eq!(check_widget("compare", &good), Ok(()));
        let shown = serde_json::json!({"items": [{"label": "A", "value": 1, "shown": "1 h"}, bar("B", 0.0)]});
        assert_eq!(check_widget("compare", &shown), Ok(()));
        for items in [
            serde_json::json!([]),
            serde_json::json!([bar("A", 1.0)]),
            serde_json::json!((0..=COMPARE_MAX)
                .map(|i| bar("A", i as f64))
                .collect::<Vec<_>>()),
            serde_json::json!([bar("A", 0.0), bar("B", 0.0)]),
            serde_json::json!([bar("A", -1.0), bar("B", 2.0)]),
            serde_json::json!([bar(" ", 1.0), bar("B", 2.0)]),
            serde_json::json!([{"label": "A", "value": "3"}, bar("B", 2.0)]),
            serde_json::json!([{"label": "A", "value": 3, "shown": 3}, bar("B", 2.0)]),
        ] {
            assert!(
                check_widget("compare", &serde_json::json!({"items": items})).is_err(),
                "{items}"
            );
        }
        assert!(check_widget(
            "compare",
            &serde_json::json!({"label": 3, "items": good["items"]})
        )
        .is_err());
    }

    /// A rows card is a short list: 1 to 5 columns of words, 1 to 8 rows, each row a cell per column.
    #[test]
    fn a_rows_card_refuses_what_it_cannot_draw() {
        let good = serde_json::json!({"cols": ["Plan", "Seats", "Price"], "rows": [["Studio", "5", "$84"], ["Team", "20", "$240"]]});
        assert_eq!(check_widget("rows", &good), Ok(()));
        let cols = |n: usize| (0..n).map(|i| format!("c{i}")).collect::<Vec<_>>();
        for (c, r) in [
            (serde_json::json!([]), serde_json::json!([[]])),
            (
                serde_json::json!(cols(ROWS_COLS + 1)),
                serde_json::json!([cols(ROWS_COLS + 1)]),
            ),
            (serde_json::json!(["A", "B"]), serde_json::json!([])),
            (serde_json::json!(["A", "B"]), serde_json::json!([["1"]])),
            (
                serde_json::json!(["A", "B"]),
                serde_json::json!([["1", "2", "3"]]),
            ),
            (serde_json::json!(["A", "B"]), serde_json::json!([["1", 2]])),
            (serde_json::json!(["A", 3]), serde_json::json!([["1", "2"]])),
            (
                serde_json::json!(["A"]),
                serde_json::json!((0..=ROWS_MAX).map(|_| ["x"]).collect::<Vec<_>>()),
            ),
        ] {
            assert!(
                check_widget("rows", &serde_json::json!({"cols": c, "rows": r})).is_err(),
                "{c} {r}"
            );
        }
    }

    /// A shown card's action opens a place or says the person's words, nothing else: a command, a script or both at once
    /// is refused, and a place beside a thread only from a run in one.
    #[test]
    fn a_cards_action_is_an_address_or_the_persons_words() {
        use serde_json::json;
        let card = |a: serde_json::Value| json!({"title": "Launch", "items": [{"label": "Copy", "state": "done"}], "action": a});
        for a in [
            json!({"label": "Open the brand book", "href": "https://example.com/brand"}),
            json!({"label": "Theme", "href": "sequence://settings/appearance"}),
            json!({"label": "Ship it", "say": "Ship the launch page."}),
        ] {
            assert_eq!(check_widget("checklist", &card(a.clone())), Ok(()), "{a}");
        }
        for a in [
            json!("Ship it"),
            json!({"label": "Run", "command": "rm -rf ."}),
            json!({"label": "Run", "href": "javascript:alert(1)"}),
            json!({"label": "Both", "href": "https://example.com", "say": "hi"}),
            json!({"label": "", "say": "hi"}),
            json!({"label": "Long", "say": "x".repeat(201)}),
            json!({"label": "x".repeat(33), "say": "hi"}),
            json!({"label": "Ticket", "href": "sequence://ticket/7"}),
        ] {
            assert!(check_widget("checklist", &card(a.clone())).is_err(), "{a}");
        }
        assert_eq!(
            check_widget_in(
                "checklist",
                &card(json!({"label": "Ticket", "href": "sequence://ticket/7"})),
                Some(3)
            ),
            Ok(())
        );
    }
}
