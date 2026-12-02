//! Work products in a thread: a file, sheet, doc, diagram, CSV or artifact an agent makes lands in
//! the chat as a chip anyone can open. Code is not a product: its edits stay step rows. A chip's `open` key says where it
//! opens ([`target`]): the thread's pane for what the pane shows, the system app for the rest.

use std::path::{Path, PathBuf};

use super::data::DocChip;

/// What a file is as a product, by extension: its glyph and the word on its chip. `None` for code and unknown files.
pub fn kind_of(path: &str) -> Option<(&'static str, &'static str)> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    Some(match ext.as_str() {
        "md" | "markdown" | "txt" | "doc" | "docx" | "rtf" | "pages" | "odt" => ("notepad", "Doc"),
        "pdf" => ("file-text", "PDF"),
        "csv" | "tsv" => ("table", "CSV"),
        "xlsx" | "xls" | "numbers" | "ods" => ("table", "Sheet"),
        "svg" | "mmd" | "mermaid" | "drawio" | "excalidraw" => ("layers", "Diagram"),
        "png" | "jpg" | "jpeg" | "gif" | "webp" => ("image", "Image"),
        "pptx" | "key" | "odp" => ("monitor", "Slides"),
        "html" | "htm" => ("globe", "Page"),
        "json" => ("braces", "Data"),
        "mp4" | "mov" | "webm" => ("film", "Video"),
        "glb" | "gltf" => ("layers", "3D"),
        _ => return None,
    })
}

/// A file's name without its folders.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// `%20` and friends back to characters.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%' && i + 2 < b.len())
            .then(|| {
                std::str::from_utf8(&b[i + 1..i + 3])
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
            })
            .flatten();
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The pages and files a reply names that its Markdown cannot open itself ("Open the
/// tree drawing", "Click the link to view it", with nothing to click): a link to a local path (`[tree](tree-drawing.html)`,
/// and `file:` addresses; web addresses open in the browser as they are) and a page's file name in code
/// (`tree-drawing.html`). Each is one chip that opens it in Nova, once, in reading order.
pub fn page_refs(doc: &nova_kit::markdown::Doc) -> Vec<DocChip> {
    use nova_kit::markdown::{Block, Run};
    fn local(dest: &str) -> Option<String> {
        let d = dest.trim();
        let lower = d.to_ascii_lowercase();
        if d.is_empty() || nova_kit::markdown::openable(d) || d.starts_with('#') {
            return None;
        }
        // Never a script, data or other app scheme: only a path or `file:`.
        let path = match lower.split_once(':') {
            Some(("file", _)) => d.split_once(':')?.1.trim_start_matches("//"),
            Some((scheme, _)) if scheme.len() > 1 => return None,
            _ => d,
        };
        let path = percent_decode(path.split(['#', '?']).next()?.trim());
        (!path.is_empty()).then_some(path)
    }
    fn runs(out: &mut Vec<DocChip>, rs: &[Run]) {
        for r in rs {
            let path = match (&r.style.link, r.style.code) {
                (Some(l), _) => local(l),
                // A name in code counts only when it is a page: `src/lib.rs` in code is not a link.
                (None, true) => {
                    let t = r.text.trim();
                    (!t.contains(char::is_whitespace) && matches!(kind_of(t), Some((_, "Page")))).then(|| t.to_string())
                }
                _ => None,
            };
            if let Some(chip) = path.and_then(|p| file_chip(&p)) {
                if !out.iter().any(|c| c.open == chip.open) {
                    out.push(chip);
                }
            }
        }
    }
    fn blocks(out: &mut Vec<DocChip>, bs: &[Block]) {
        for b in bs {
            match b {
                Block::Paragraph(r) | Block::Heading(_, r) => runs(out, r),
                Block::List { items, .. } => items.iter().for_each(|i| blocks(out, i)),
                Block::Quote(i) => blocks(out, i),
                Block::Table { head, rows } => {
                    head.iter().for_each(|c| runs(out, c));
                    rows.iter().flatten().for_each(|c| runs(out, c));
                }
                Block::Code { .. } | Block::Rule => {}
            }
        }
    }
    let mut out = Vec::new();
    blocks(&mut out, &doc.0);
    out
}

/// The names a reply's own products go by, to keep its words from drawing the same page again as a chip
/// (`tree-gallery.html` and `index.html` drawn twice, once as the page the words name and once as the
/// artifact titled `tree-gallery`): each chip's name and the file name of what it opens.
pub fn made_names(products: &[DocChip]) -> Vec<gpui::SharedString> {
    let mut out: Vec<gpui::SharedString> = Vec::new();
    for c in products {
        let target = c.open.split_once('/').map_or("", |(_, rest)| rest);
        for n in [c.name.to_string(), file_name(target).to_string()] {
            if !n.is_empty() && !out.iter().any(|o| o.as_ref() == n) {
                out.push(n.into());
            }
        }
    }
    out
}

/// The page chips a reply's words add under it: [`page_refs`] without what its products already show.
pub fn refs_not_made(doc: &nova_kit::markdown::Doc, made: &[gpui::SharedString]) -> Vec<DocChip> {
    let mut refs = page_refs(doc);
    refs.retain(|c| !made.contains(&c.name) && !made.iter().any(|m| m.as_ref() == file_name(&c.open)));
    refs
}

/// The chip of a file an agent wrote, when it is a product.
pub fn file_chip(path: &str) -> Option<DocChip> {
    let (glyph, kind) = kind_of(path)?;
    // Windows' verbatim prefix (`\\?\`) goes first: with forward slashes it would read as a share named `?`.
    let path = nova_data::seq_clis::strip_verbatim(Path::new(path)).to_string_lossy().replace('\\', "/");
    Some(DocChip {
        glyph,
        name: file_name(&path).to_string().into(),
        kind: kind.into(),
        card: None,
        open: format!("file/{path}").into(),
        sections: vec![],
    })
}

/// The chip of an artifact event (`AgentEvent::Artifact`): a file it wrote opens as that file, a published one (content
/// only, no path) by its key.
pub fn artifact_chip(key: &str, title: &str, path: &str, kind: &str) -> DocChip {
    if !path.is_empty() {
        if let Some(mut c) = file_chip(path) {
            if !title.is_empty() {
                c.name = title.to_string().into();
            }
            return c;
        }
    }
    let (glyph, word) = match kind {
        "html" => ("globe", "Page"),
        "markdown" | "doc" => ("notepad", "Doc"),
        "csv" => ("table", "CSV"),
        "svg" => ("layers", "Diagram"),
        "json" => ("braces", "Data"),
        "page" => ("layout", "Page"),
        _ => kind_of(key).unwrap_or(("file-text", "File")),
    };
    let name = if title.is_empty() {
        file_name(key)
    } else {
        title
    };
    DocChip {
        glyph,
        name: name.to_string().into(),
        kind: word.into(),
        card: None,
        open: format!("artifact/{key}").into(),
        sections: vec![],
    }
}

/// Where a chip's key leads, given the thread's folder.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A pane key on the thread (`surfaces::Open::parse`): a file relative to its folder, "canvas", "changes".
    Pane(String),
    /// A file the pane cannot show (a spreadsheet, a Word file) or one outside the folder: the system app.
    System(PathBuf),
    /// A published artifact, by key: html in the pane's preview, anything else written out and opened by the system.
    Artifact(String),
    /// A page the run wrote into the folder: the pane's Preview, with Open in browser beside it.
    Page(PathBuf),
}

/// Whether the pane's file view shows `path` (Markdown, CSV, JSON, images, PDF, slides, text and code).
fn pane_shows(path: &str) -> bool {
    let ext = file_name(path)
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    !matches!(
        ext.as_str(),
        "xlsx"
            | "xls"
            | "numbers"
            | "ods"
            | "doc"
            | "docx"
            | "rtf"
            | "pages"
            | "odt"
            | "odp"
            | "drawio"
            | "excalidraw"
    )
}

/// Where chip key `key` leads on a thread working in `folder` (pure, tested).
pub fn target(key: &str, folder: Option<&Path>) -> Target {
    if let Some(k) = key.strip_prefix("artifact/") {
        return Target::Artifact(k.to_string());
    }
    let Some(path) = key.strip_prefix("file/") else {
        return Target::Pane(key.to_string());
    };
    let p = Path::new(path);
    let (inside, abs) = match (p.is_absolute(), folder) {
        // Either side may carry Windows' verbatim prefix (a folder `canonicalize` resolved): compared without it, and a
        // file inside is named under the folder as the thread spells it.
        (true, Some(f)) => match nova_data::seq_clis::strip_verbatim(p).strip_prefix(nova_data::seq_clis::strip_verbatim(f)) {
            Ok(rel) => (
                Some(rel.to_string_lossy().replace('\\', "/")),
                rel.components().fold(f.to_path_buf(), |a, c| a.join(c)),
            ),
            Err(_) => (None, p.to_path_buf()),
        },
        (true, None) => (None, p.to_path_buf()),
        (false, Some(f)) => (Some(path.to_string()), f.join(path)),
        (false, None) => (Some(path.to_string()), p.to_path_buf()),
    };
    let inside = inside.filter(|r| !Path::new(r).components().any(|c| c == std::path::Component::ParentDir));
    match inside {
        Some(_) if folder.is_some() && matches!(kind_of(path), Some((_, "Page"))) => Target::Page(abs),
        Some(rel) if pane_shows(&rel) => Target::Pane(format!("file/{rel}")),
        // A file named by its whole path outside the folder opens in the pane too, by that path; a page outside stays
        // `System` for the caller to show beside the chat.
        None if p.is_absolute() && pane_shows(path) && !matches!(kind_of(path), Some((_, "Page"))) => {
            Target::Pane(format!("file/{}", nova_data::seq_clis::strip_verbatim(p).to_string_lossy().replace('\\', "/")))
        }
        _ => Target::System(abs),
    }
}

/// Whether the pane shows the file at `path` (every kind but office files and drawings).
pub fn shows_in_pane(path: &Path) -> bool {
    pane_shows(&path.to_string_lossy())
}

/// The file a bare or relative name `rel` stands for on a thread working in `folder`, whose runs touched `touched`
/// (whole paths, oldest first) and whose project's threads and side threads wrote `shared` (oldest first). `None` keeps
/// the name as it is.
pub fn resolve(rel: &str, folder: Option<&Path>, touched: &[String], shared: &[String]) -> Option<PathBuf> {
    let r = Path::new(rel);
    if rel.is_empty() || r.is_absolute() || r.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return None;
    }
    if folder.is_some_and(|f| f.join(r).exists()) {
        return None;
    }
    let whole: Vec<&Path> = touched.iter().rev().map(Path::new).filter(|p| p.is_absolute()).collect();
    // A file of that name the run read or wrote, newest first; else that name beside (or under a folder above) one.
    whole.iter().find(|p| p.ends_with(r) && p.is_file()).map(|p| p.to_path_buf()).or_else(|| {
        whole.iter().find_map(|p| p.ancestors().skip(1).filter(|d| d.parent().is_some()).map(|d| d.join(r)).find(|c| c.is_file()))
    })
    // Else a file of that name another thread of the work wrote, the newest write first.
    .or_else(|| shared.iter().rev().map(Path::new).find(|p| p.is_absolute() && p.ends_with(r) && p.is_file()).map(Path::to_path_buf))
}

/// The paths a thread's runs wrote, from its stored rows: each edit step's target and each artifact's path, with the
/// row's id (rows are numbered in the order they were stored, across threads).
pub fn written_paths(rows: &[nova_data::sequence_core::store::Message]) -> Vec<(i64, String)> {
    use nova_data::serde_json::Value;
    let mut out = Vec::new();
    for m in rows.iter().filter(|m| matches!(m.kind.as_str(), "step" | "artifact")) {
        let Ok(v) = crate::json_from_str::<Value>(&m.body) else { continue };
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
        let path = match s("type") {
            "step" if s("kind") == "edit" => s("target"),
            "artifact" => s("path"),
            _ => "",
        };
        if !path.is_empty() {
            out.push((m.id, path.to_string()));
        }
    }
    out
}

/// The paths a thread's runs read and wrote, oldest first, from its stored rows: each read or edit step's target and
/// each artifact's path.
pub fn touched_paths(rows: &[nova_data::sequence_core::store::Message]) -> Vec<String> {
    use nova_data::serde_json::Value;
    let mut out = Vec::new();
    for m in rows.iter().filter(|m| matches!(m.kind.as_str(), "step" | "artifact")) {
        let Ok(v) = crate::json_from_str::<Value>(&m.body) else { continue };
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
        let path = match s("type") {
            "step" if matches!(s("kind"), "read" | "edit") => s("target"),
            "artifact" => s("path"),
            _ => "",
        };
        if !path.is_empty() {
            out.push(path.to_string());
        }
    }
    out
}

/// The extension a published artifact of `kind` is written out with.
pub fn artifact_ext(kind: &str, language: &str) -> &'static str {
    match (kind, language) {
        ("html", _) => "html",
        ("markdown", _) | (_, "markdown") => "md",
        (_, "csv") | ("csv", _) => "csv",
        (_, "svg") | ("svg", _) => "svg",
        (_, "json") | ("json", _) => "json",
        _ => "txt",
    }
}

/// Writes a published artifact's content out to open it with the system app: `<temp>/sequence-artifacts/<thread>/`.
/// An artifact as the file it opens from: an html one wears Nova's tokens under its own design, as in the preview.
pub fn artifact_file(
    thread: i64,
    key: &str,
    ext: &str,
    content: &str,
    cx: &gpui::App,
) -> std::io::Result<PathBuf> {
    use nova_kit::ActiveTheme;
    match ext {
        "html" => write_out(
            thread,
            key,
            ext,
            &crate::pages::surfaces::nova_css::with_tokens(content, cx.theme()),
        ),
        _ => write_out(thread, key, ext, content),
    }
}

pub fn write_out(thread: i64, key: &str, ext: &str, content: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir()
        .join("sequence-artifacts")
        .join(thread.to_string());
    std::fs::create_dir_all(&dir)?;
    let stem: String = key
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let path = dir.join(format!("{}.{ext}", stem.trim_matches('-')));
    std::fs::write(&path, content)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    /// Rewritten for the one renderer (was the answer card's output chips): a link to a local
    /// page decodes its address and opens as its chip; a web link stays a link and a file that is not a page is no chip.
    #[test]
    fn an_html_file_and_a_web_link_chip_open_the_rest_copy() {
        let doc = crate::chat::markdown::doc("See [index.html](/Users/m/My%20Site/index.html), [the page](out/page.HTM), [docs](https://a.dev/x) and `report.csv`.");
        let refs = page_refs(&doc);
        let got: Vec<(&str, &str, &str)> = refs.iter().map(|c| (c.name.as_ref(), c.kind.as_ref(), c.open.as_ref())).collect();
        assert_eq!(got, [("index.html", "Page", "file//Users/m/My Site/index.html"), ("page.HTM", "Page", "file/out/page.HTM")]);
    }

    use super::*;

    /// An answer naming `tree-gallery.html` and `index.html` in code, whose run also
    /// wrote both as artifacts (titled by stem), drew four chips. Each page is one chip: the product's.
    #[test]
    fn a_page_the_reply_made_is_one_chip_not_a_file_chip_and_a_page_chip() {
        let doc = crate::chat::markdown::doc(
            "I made `tree-gallery.html` and left `index.html` alone.\n\n- `/Users/m/site/tree-gallery.html`\n- see [the other](notes.html)",
        );
        let made = vec![
            artifact_chip("/Users/m/site/tree-gallery.html", "tree-gallery", "/Users/m/site/tree-gallery.html", "html"),
            artifact_chip("/Users/m/site/index.html", "index", "/Users/m/site/index.html", "html"),
        ];
        let left: Vec<String> = refs_not_made(&doc, &made_names(&made)).iter().map(|c| c.name.to_string()).collect();
        assert_eq!(left, ["notes.html"], "only the page no product shows keeps its chip");
        let published = vec![artifact_chip("gallery", "Gallery", "", "html")];
        assert_eq!(refs_not_made(&doc, &made_names(&published)).len(), 4, "a published page of another name hides none");
    }

    #[test]
    fn products_are_docs_sheets_diagrams_and_data_never_code() {
        assert_eq!(
            file_chip("docs/plan.md").map(|c| (c.kind.to_string(), c.open.to_string())),
            Some(("Doc".into(), "file/docs/plan.md".into()))
        );
        assert_eq!(
            file_chip("out\\pages.csv").map(|c| (c.name.to_string(), c.open.to_string())),
            Some(("pages.csv".into(), "file/out/pages.csv".into()))
        );
        assert_eq!(
            file_chip("report.xlsx").map(|c| c.kind.to_string()),
            Some("Sheet".into())
        );
        assert_eq!(
            file_chip("flow.svg").map(|c| c.kind.to_string()),
            Some("Diagram".into())
        );
        for code in ["src/main.rs", "app.tsx", "Makefile", "build.ps1"] {
            assert_eq!(
                file_chip(code),
                None,
                "{code} is code: its edit stays a step row"
            );
        }
        let a = artifact_chip("tiers", "Tiers", "", "html");
        assert_eq!(
            (a.kind.as_ref(), a.name.as_ref(), a.open.as_ref()),
            ("Page", "Tiers", "artifact/tiers")
        );
        let w = artifact_chip("C:/w/sheet.csv", "sheet", "C:/w/sheet.csv", "code");
        assert_eq!(
            (w.kind.as_ref(), w.open.as_ref()),
            ("CSV", "file/C:/w/sheet.csv"),
            "a written file opens as the file"
        );
    }

    #[test]
    fn a_chip_opens_in_the_pane_or_the_system_app() {
        let folder = std::env::temp_dir().join("w");
        let f = Some(folder.as_path());
        assert_eq!(
            target("file/docs/plan.md", f),
            Target::Pane("file/docs/plan.md".into())
        );
        assert_eq!(
            target("file/report.xlsx", f),
            Target::System(folder.join("report.xlsx")),
            "the pane cannot show a spreadsheet"
        );
        let inside = folder.join("out").join("pages.csv");
        assert_eq!(
            target(&format!("file/{}", inside.display()), f),
            Target::Pane("file/out/pages.csv".into()),
            "an absolute path in the folder opens in the pane"
        );
        // Was `Target::System`: a file the pane can show opened in another app when it sat outside the folder.
        // Every file Nova can show opens in its own pane,
        // by its whole path; only what it cannot show (a spreadsheet, a Word file) goes to the system app.
        let outside = std::env::temp_dir().join("elsewhere.md");
        let whole = outside.to_string_lossy().replace('\\', "/");
        assert_eq!(
            target(&format!("file/{}", outside.display()), f),
            Target::Pane(format!("file/{whole}"))
        );
        assert_eq!(
            target(&format!("file/{whole}"), None),
            Target::Pane(format!("file/{whole}")),
            "with no folder too"
        );
        let sheet = std::env::temp_dir().join("elsewhere.xlsx");
        assert_eq!(target(&format!("file/{}", sheet.display()), f), Target::System(sheet), "control: a spreadsheet outside still goes to its app");
        assert_eq!(
            target("artifact/tiers", f),
            Target::Artifact("tiers".into())
        );
        assert_eq!(target("canvas", f), Target::Pane("canvas".into()));
    }

    /// "Source `launch-brief.md`" opened the pane on "Cannot read launch-brief.md":
    /// the name was read against the thread's folder (Agent Work) while the run had worked on
    /// `Studio/docs/launch-brief.html` by its whole path. A bare or relative name resolves against where the run that
    /// said it worked: the folder when the file is there, else a file of that name the run read or wrote, else that
    /// name beside a file the run touched. Never a guessed root: nowhere known leaves the name as it was.
    #[test]
    fn a_bare_file_name_resolves_against_where_the_run_worked() {
        let dir = std::env::temp_dir().join(format!("resolve-{}", std::process::id()));
        let (folder, docs) = (dir.join("Agent Work"), dir.join("Studio").join("docs"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::write(docs.join("launch-brief.md"), "# brief").unwrap();
        std::fs::write(docs.join("launch-brief.html"), "<h1>page</h1>").unwrap();
        std::fs::write(docs.join("notes.md"), "n").unwrap();
        std::fs::write(folder.join("here.md"), "h").unwrap();
        let f = Some(folder.as_path());
        let page = docs.join("launch-brief.html").to_string_lossy().into_owned();
        let notes = docs.join("notes.md").to_string_lossy().into_owned();

        assert_eq!(resolve("launch-brief.md", f, std::slice::from_ref(&page), &[]), Some(docs.join("launch-brief.md")), "beside the page the run wrote");
        assert_eq!(resolve("docs/launch-brief.md", f, std::slice::from_ref(&page), &[]), Some(docs.join("launch-brief.md")), "a relative path under a folder the run touched");
        assert_eq!(resolve("notes.md", f, &[notes.clone(), page.clone()], &[]), Some(docs.join("notes.md")), "a file of that name the run read");
        assert_eq!(resolve("here.md", f, std::slice::from_ref(&page), &[]), None, "control: in the folder, the folder's (kept as it is)");
        assert_eq!(resolve("missing.md", f, std::slice::from_ref(&page), &[]), None, "control: nowhere known, never guessed");
        assert_eq!(resolve("launch-brief.md", f, &[], &[]), None, "control: nothing touched, nothing guessed");
        assert_eq!(resolve(&page, f, &[], &[]), None, "control: a whole path is kept");
        assert_eq!(resolve("../Studio/docs/notes.md", f, &[page], &[]), None, "control: never climbs");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The paths a thread's runs read and wrote, oldest first, from its stored rows: each read or edit step's target
    /// and each artifact's path; words, commands and searches are not paths.
    #[test]
    fn the_paths_a_run_touched_come_from_its_step_rows() {
        use nova_data::sequence_core::store::Message;
        let row = |id: i64, kind: &str, body: &str| Message { id, thread_id: 1, role: "assistant".into(), kind: kind.into(), body: body.into(), created_at: id, run_id: None };
        let rows = [
            row(1, "text", "Here it is"),
            row(2, "step", r#"{"type":"step","kind":"read","label":"Read","target":"C:\\w\\Studio\\docs\\launch-brief.md","status":"done"}"#),
            row(3, "step", r#"{"type":"step","kind":"term","label":"Ran","target":"cargo test","status":"done"}"#),
            row(4, "step", r#"{"type":"step","kind":"search","label":"Searched","target":"model factory","status":"done"}"#),
            row(5, "step", r#"{"type":"step","kind":"edit","label":"Wrote","target":"C:\\w\\Studio\\docs\\launch-brief.html","status":"done"}"#),
            row(6, "artifact", r#"{"type":"artifact","key":"k","title":"t","path":"C:\\w\\out\\plan.md","kind":"markdown"}"#),
            row(7, "step", r#"{"type":"step","kind":"read","label":"Read","target":"","status":"done"}"#),
        ];
        assert_eq!(
            touched_paths(&rows),
            [r"C:\w\Studio\docs\launch-brief.md", r"C:\w\Studio\docs\launch-brief.html", r"C:\w\out\plan.md"]
        );
    }

    /// Only a page inside the thread's folder is a Preview target. One outside is marked `System` here so a caller can
    /// tell it is not folder content; `open_product` intercepts that target for a Page and snapshots it beside the chat.
    #[test]
    fn a_page_chip_is_a_preview_target_only_inside_the_folder() {
        let folder = std::env::temp_dir().join("w");
        let f = Some(folder.as_path());
        assert_eq!(target("file/site/index.html", f), Target::Page(folder.join("site/index.html")));
        let abs = folder.join("out.html");
        assert_eq!(target(&format!("file/{}", abs.display()), f), Target::Page(abs));
        let outside = std::env::temp_dir().join("elsewhere.html");
        assert_eq!(target(&format!("file/{}", outside.display()), f), Target::System(outside));
        assert_eq!(target("file/../elsewhere.html", f), Target::System(folder.join("../elsewhere.html")));
        let walk = folder.join("..").join("elsewhere.html");
        assert_eq!(target(&format!("file/{}", walk.display()), f), Target::System(walk));
        assert_eq!(target("file/index.html", None), Target::Pane("file/index.html".into()), "no folder: never read into Preview");
    }

    /// A page published again in a later reply had no chip there. Each reply that publishes
    /// carries the chip; one reply still shows a page once.
    /// Windows CI (Dec 1): a run in a folder spelled with the verbatim prefix (`\\?\C:\...`, as `canonicalize` gives it)
    /// wrote a page whose card opened in the system app: the prefix's back slashes became `//?/`, which names a share.
    #[test]
    fn a_page_in_a_verbatim_folder_is_still_its_preview() {
        let chip = file_chip(r"\\?\C:\work\site\index.html").expect("a page chip");
        assert_eq!(chip.open.as_ref(), "file/C:/work/site/index.html", "no `//?/` share in the key");
        if cfg!(windows) {
            let verbatim = Path::new(r"\\?\C:\work\site");
            assert_eq!(target(&chip.open, Some(verbatim)), Target::Page(verbatim.join("index.html")), "in the folder: Preview");
            let plain = Path::new(r"C:\work\site");
            assert_eq!(target(r"file/\\?\C:\work\site\out\a.html", Some(plain)), Target::Page(plain.join("out").join("a.html")));
            assert_eq!(target(r"file/C:\elsewhere\a.html", Some(verbatim)), Target::System(r"C:\elsewhere\a.html".into()), "outside: the system app");
        }
    }

    #[test]
    fn a_reply_that_publishes_a_page_again_carries_its_chip() {
        use crate::chat::data::{Item, Who};
        use crate::chat::real::Builder;
        use nova_data::serde_json::json;
        use nova_kit::icons::Mark;
        let mut b = Builder::new(false, Mark::Lead);
        let mut items = vec![];
        let page = json!({"type": "artifact", "key": "flow", "title": "Signup flow", "path": "", "kind": "html"});
        b.event(&mut items, &json!({"type": "text", "delta": "Published."}), 1);
        b.event(&mut items, &page, 2);
        b.event(&mut items, &page, 3);
        b.person(&mut items, "publish it again", 4);
        b.event(&mut items, &json!({"type": "text", "delta": "Published again."}), 5);
        b.event(&mut items, &page, 6);
        let chips: Vec<usize> = items.iter().filter_map(|i| match i { Item::Message { who: Who::Pilot(_), products, .. } => Some(products.len()), _ => None }).collect();
        assert_eq!(chips, [1, 1], "{items:?}");
    }

    /// Out comes a sheet, a diagram, a CSV: the builder reads them off the turn's events.
    #[test]
    fn the_builder_turns_written_products_and_artifacts_into_chips() {
        use crate::chat::data::{Item, Span, Who};
        use crate::chat::real::Builder;
        use nova_data::serde_json::json;
        use nova_kit::icons::Mark;
        let mut b = Builder::new(false, Mark::Lead);
        let mut items = vec![];
        b.event(&mut items, &json!({"type": "text", "delta": "On it."}), 1);
        b.event(&mut items, &json!({"type": "step", "kind": "edit", "label": "Edited", "target": "src/app.rs", "status": "done", "added": 3}), 2);
        b.event(&mut items, &json!({"type": "step", "kind": "edit", "label": "Wrote", "target": "out/pages.csv", "status": "running", "id": "c1"}), 3);
        b.event(&mut items, &json!({"type": "step", "kind": "edit", "label": "Wrote", "target": "out/pages.csv", "status": "done", "id": "c1"}), 4);
        b.event(&mut items, &json!({"type": "step", "kind": "edit", "label": "Wrote", "target": "out/pages.csv", "status": "done", "id": "c2"}), 5);
        b.event(&mut items, &json!({"type": "artifact", "key": "flow", "title": "Signup flow", "path": "", "kind": "svg"}), 6);
        b.event(
            &mut items,
            &json!({"type": "text", "delta": "Both are ready."}),
            7,
        );
        // One message from the Pilot: its words, its own work row and its products, never split.
        let [Item::Message {
            who: Who::Pilot(Mark::Lead),
            body,
            work: Some(work),
            products,
            ..
        }] = &items[..]
        else {
            panic!("one reply: {items:?}")
        };
        let text: String = body
            .iter()
            .map(|s| {
                if let Span::Text(t) = s {
                    t.to_string()
                } else {
                    String::new()
                }
            })
            .collect();
        // Contract change (as T3 Code): the words said before the work are the work's own thought,
        // so the reply shows only its answer and the opened work shows "On it." before its steps.
        assert_eq!(
            text, "Both are ready.",
            "the reply shows only its answer"
        );
        // Contract change (a call is kept by the agent's id for it, not its words): the second call that writes the
        // same file is a step of its own, drawn with the first as one row that says it ran twice
        // (`items::work_steps`); it was folded into the first call's row by its words. Each call's result still
        // replaces its own row: c1 once, done.
        assert_eq!(
            work.steps
                .iter()
                .map(|s| (s.text.to_string(), s.call.as_ref().map(|c| c.id.to_string()), s.running))
                .collect::<Vec<_>>(),
            [
                ("On it.".to_string(), None, false),
                ("Edited src/app.rs".into(), None, false),
                ("Wrote out/pages.csv".into(), Some("c1".into()), false),
                ("Wrote out/pages.csv".into(), Some("c2".into()), false),
            ],
            "a step's result replaces its call's row"
        );
        assert!(
            work.collapsed,
            "the work row is folded until someone opens it"
        );
        let chips: Vec<(&str, &str)> = products
            .iter()
            .map(|c| (c.kind.as_ref(), c.open.as_ref()))
            .collect();
        assert_eq!(
            chips,
            [("CSV", "file/out/pages.csv"), ("Diagram", "artifact/flow")],
            "a code edit is no product, a file written twice shows once"
        );
    }

    #[test]
    fn an_artifact_is_written_out_under_its_key() {
        let p = write_out(-7, "my tiers/v1", "md", "# Tiers").unwrap();
        assert_eq!(p.file_name().unwrap().to_string_lossy(), "my-tiers-v1.md");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "# Tiers");
        let _ = std::fs::remove_file(p);
        assert_eq!(artifact_ext("markdown", "markdown"), "md");
        assert_eq!(artifact_ext("code", "csv"), "csv");
    }

    /// An answer that said "Open the tree drawing. Click the link to view it" had
    /// nothing to click: Markdown drops a link that is not a web address. A local link and a page's name in code are
    /// chips that open it; a web link, a script link and a source file in code are not.
    #[test]
    fn a_page_a_reply_names_is_a_chip_that_opens_it() {
        let doc = |t: &str| crate::chat::markdown::doc(t);
        let opens = |t: &str| page_refs(&doc(t)).into_iter().map(|c| c.open.to_string()).collect::<Vec<_>>();
        assert_eq!(opens("Open [the tree drawing](tree-drawing.html) to view it."), ["file/tree-drawing.html"]);
        assert_eq!(opens("It is `tree-drawing.html`, in the Pages view."), ["file/tree-drawing.html"]);
        assert_eq!(opens("See [it](file:///Users/me/site/index.html) and `index.html`, [again](a/b.html)."), ["file//Users/me/site/index.html", "file/index.html", "file/a/b.html"]);
        assert_eq!(opens("A [spec](docs/plan.md) and a [sheet](out/pages.csv)."), ["file/docs/plan.md", "file/out/pages.csv"]);
        for none in [
            "Read [the docs](https://example.com/a.html).",
            "Click [here](javascript:alert(1)) or [there](data:text/html,x) or [app](slack://open).",
            "Edit `src/lib.rs` and run `cargo test`.",
            "A [section](#intro) and [mail](mailto:a@b.co).",
            "Plain tree-drawing.html words, no code.",
        ] {
            assert!(opens(none).is_empty(), "{none}: {:?}", opens(none));
        }
    }
}
