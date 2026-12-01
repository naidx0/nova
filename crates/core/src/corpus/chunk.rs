//! Splitting a document into chunks a search can rank and a prompt can afford. Boundaries are the document's own lines
//! (a speaker turn, a paragraph, a table row); a line longer than the cap is cut at a space.

/// Target size of one chunk in bytes (about 300 tokens). A chunk may run a little over to finish a line, never mid-word.
pub const CHUNK_MAX: usize = 1200;

/// The chunks of `text`: lines packed in order up to [`CHUNK_MAX`], empty ones dropped.
pub fn split(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut cur = String::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            // A blank line ends a paragraph: close the chunk once it is at least half full.
            if cur.len() >= CHUNK_MAX / 2 {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        for piece in cut(line) {
            if !cur.is_empty() && cur.len() + 1 + piece.len() > CHUNK_MAX {
                out.push(std::mem::take(&mut cur));
            }
            if !cur.is_empty() {
                cur.push('\n');
            }
            cur.push_str(&piece);
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

/// `line` in pieces of at most [`CHUNK_MAX`] bytes, cut at a space where there is one, on a char boundary always.
fn cut(line: &str) -> Vec<String> {
    if line.len() <= CHUNK_MAX {
        return vec![line.to_string()];
    }
    let mut out = vec![];
    let mut rest = line;
    while rest.len() > CHUNK_MAX {
        let mut end = CHUNK_MAX;
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let at = rest[..end]
            .rfind(' ')
            .filter(|i| *i > end / 2)
            .unwrap_or(end);
        out.push(rest[..at].trim_end().to_string());
        rest = rest[at..].trim_start();
    }
    if !rest.is_empty() {
        out.push(rest.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_one_chunk() {
        assert_eq!(split("a\n\nb"), vec!["a\nb".to_string()]);
        assert!(split("  \n\n").is_empty());
    }

    #[test]
    fn lines_pack_to_the_cap_and_never_split_a_line() {
        let line = "word ".repeat(100); // 500 bytes
        let text = [line.trim(); 7].join("\n");
        let chunks = split(&text);
        assert!(chunks.len() >= 3, "{}", chunks.len());
        for c in &chunks {
            assert!(c.len() <= CHUNK_MAX, "{}", c.len());
        }
        let joined: Vec<&str> = chunks.iter().flat_map(|c| c.lines()).collect();
        assert_eq!(joined.len(), 7);
    }

    #[test]
    fn a_huge_line_is_cut_at_spaces_on_char_boundaries() {
        let text = "é".repeat(3000) + " " + &"ab ".repeat(2000);
        let chunks = split(&text);
        assert!(chunks.len() >= 5);
        for c in &chunks {
            assert!(c.len() <= CHUNK_MAX);
        }
        let back: String = chunks.join(" ");
        assert_eq!(back.matches('é').count(), 3000);
        assert_eq!(back.matches("ab").count(), 2000);
    }
}
