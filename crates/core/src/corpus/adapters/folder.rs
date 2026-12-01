//! A folder of documents: `.md`, `.txt`, `.html`, `.htm` and `.csv`. One document per file, keyed by its relative path.
//! A CSV becomes one line per row, `column: value; column: value`, so a row is a chunk a question can find.
use super::{mtime_ms, rel, walk, FILE_MAX};
use crate::corpus::{Adapter, Document, Pull};
use std::path::PathBuf;

pub struct Folder {
    pub root: PathBuf,
}

const EXT: &[&str] = &[".md", ".markdown", ".txt", ".html", ".htm", ".csv"];

impl Adapter for Folder {
    fn kind(&self) -> &'static str {
        "folder"
    }

    fn pull(&self, _cursor: &str) -> Result<Pull, String> {
        let files = walk(&self.root, &|n| EXT.iter().any(|e| n.ends_with(e)))?;
        let mut docs = vec![];
        for p in files {
            let Ok(meta) = std::fs::metadata(&p) else {
                continue;
            };
            if meta.len() > FILE_MAX {
                continue;
            }
            let Ok(bytes) = std::fs::read(&p) else {
                continue;
            };
            let raw = String::from_utf8_lossy(&bytes).into_owned();
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let text = if name.ends_with(".html") || name.ends_with(".htm") {
                strip_html(&raw)
            } else if name.ends_with(".csv") {
                csv_lines(&raw)
            } else {
                raw
            };
            if text.trim().is_empty() {
                continue;
            }
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let title = text
                .lines()
                .find_map(|l| l.strip_prefix("# "))
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .unwrap_or(stem);
            docs.push(Document {
                ext_id: rel(&self.root, &p),
                title,
                author: String::new(),
                ts: mtime_ms(&p),
                url: String::new(),
                acl: String::new(),
                text,
            });
        }
        Ok(Pull {
            docs,
            cursor: String::new(),
            more: false,
        })
    }
}

/// Visible text of an HTML page: tags dropped, `script` and `style` bodies dropped, block tags become line breaks, the
/// common entities decoded.
pub(crate) fn strip_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    // ASCII lowering keeps every byte offset of `html` valid in `lower`.
    let lower = html.to_ascii_lowercase();
    let b = html.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            let Some(end) = html[i..].find('>') else {
                break;
            };
            let tag = lower[i + 1..i + end].trim_start_matches('/');
            let name: String = tag
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            i += end + 1;
            if (name == "script" || name == "style") && !lower[i - end - 1..i].starts_with("</") {
                let close = format!("</{name}");
                i = lower[i..].find(&close).map_or(b.len(), |p| i + p);
                continue;
            }
            if matches!(
                name.as_str(),
                "p" | "br"
                    | "div"
                    | "li"
                    | "tr"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
                    | "table"
                    | "ul"
                    | "ol"
            ) {
                out.push('\n');
            }
        } else {
            let ch = html[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Rows of a CSV: quotes, doubled quotes and newlines inside quotes handled.
pub(crate) fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = vec![];
    let mut row: Vec<String> = vec![];
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            ('"', true) => quoted = false,
            ('"', false) if cell.is_empty() => quoted = true,
            (',', false) => row.push(std::mem::take(&mut cell)),
            ('\r', false) => {}
            ('\n', false) => {
                row.push(std::mem::take(&mut cell));
                if row.iter().any(|c| !c.is_empty()) {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
            }
            (c, _) => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

fn csv_lines(text: &str) -> String {
    let rows = csv_rows(text);
    let Some((head, body)) = rows.split_first() else {
        return String::new();
    };
    body.iter()
        .map(|r| {
            head.iter()
                .zip(r)
                .filter(|(_, v)| !v.trim().is_empty())
                .map(|(h, v)| format!("{}: {}", h.trim(), v.replace('\n', " ").trim()))
                .collect::<Vec<_>>()
                .join("; ")
        })
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::adapters::temp;
    use crate::corpus::CorpusStore;

    #[test]
    fn markdown_html_and_csv_become_documents_keyed_by_path() {
        let d = temp("folder");
        std::fs::create_dir_all(d.join("wiki/sub")).unwrap();
        std::fs::write(
            d.join("wiki/onboarding.md"),
            "# Onboarding guide\n\nGet a laptop.",
        )
        .unwrap();
        std::fs::write(
            d.join("wiki/sub/page.html"),
            "<html><style>p{}</style><body><h1>Refunds</h1><p>Refunds take 5 &amp; days.</p><script>x()</script></body></html>",
        )
        .unwrap();
        std::fs::write(
            d.join("customers.csv"),
            "name,plan,note\nAcme,Pro,\"likes, commas\"\nGlobex,Free,\n",
        )
        .unwrap();
        std::fs::write(d.join("image.png"), [0u8; 4]).unwrap();
        let pull = Folder { root: d.clone() }.pull("").unwrap();
        let ids: Vec<&str> = pull.docs.iter().map(|x| x.ext_id.as_str()).collect();
        assert_eq!(
            ids,
            ["customers.csv", "wiki/onboarding.md", "wiki/sub/page.html"]
        );
        assert_eq!(pull.docs[1].title, "Onboarding guide");
        assert_eq!(pull.docs[2].text, "Refunds\nRefunds take 5 & days.");
        assert_eq!(
            pull.docs[0].text,
            "name: Acme; plan: Pro; note: likes, commas\nname: Globex; plan: Free"
        );
    }

    #[test]
    fn a_link_out_of_the_folder_is_never_read() {
        let d = temp("folder-link");
        let outside = temp("folder-outside");
        std::fs::write(outside.join("secret.txt"), "top secret").unwrap();
        std::fs::write(d.join("ok.txt"), "fine").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.join("secret.txt"), d.join("link.txt")).unwrap();
            std::os::unix::fs::symlink(&outside, d.join("dir")).unwrap();
        }
        let pull = Folder { root: d }.pull("").unwrap();
        assert_eq!(pull.docs.len(), 1);
        assert_eq!(pull.docs[0].ext_id, "ok.txt");
    }

    #[test]
    fn synced_through_the_store_a_folder_is_searchable_and_idempotent() {
        let d = temp("folder-sync");
        std::fs::write(
            d.join("a.md"),
            "# Vacation policy\nEmployees get twenty days of paid leave.",
        )
        .unwrap();
        let mut s = CorpusStore::memory().unwrap();
        let f = Folder { root: d.clone() };
        let r = s.sync(&f, "wiki", "", "", 1).unwrap();
        assert_eq!(r.new, 1);
        let r = s.sync(&f, "wiki", "", "", 2).unwrap();
        assert_eq!((r.new, r.changed, r.same), (0, 0, 1));
        let found = s
            .search(
                "paid leave days",
                &crate::corpus::Reader::default(),
                None,
                500,
            )
            .unwrap();
        assert_eq!(found.hits.len(), 1);
        assert_eq!(found.hits[0].title, "Vacation policy");
        std::fs::write(d.join("a.md"), "# Vacation policy\nNow thirty days.").unwrap();
        s.sync(&f, "wiki", "", "", 3).unwrap();
        assert!(s
            .search("twenty", &crate::corpus::Reader::default(), None, 500)
            .unwrap()
            .hits
            .is_empty());
        assert_eq!(
            s.search("thirty", &crate::corpus::Reader::default(), None, 500)
                .unwrap()
                .hits
                .len(),
            1
        );
    }
}
