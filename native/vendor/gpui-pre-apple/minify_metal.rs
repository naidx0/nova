/// The Metal source the app embeds with `runtime_shaders`, without what the compiler ignores: comments, indentation,
/// runs of spaces and blank lines. Each kept line stays a line, so preprocessor directives and `\` continuations keep
/// working. The shaders hold no string or character literals (a `//` or `/*` is always a comment).
pub fn minify(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut in_block = false;
    for line in src.lines() {
        let mut code = String::new();
        let mut rest = line;
        loop {
            if in_block {
                match rest.find("*/") {
                    Some(end) => {
                        rest = &rest[end + 2..];
                        in_block = false;
                        code.push(' ');
                    }
                    None => break,
                }
            }
            let line_comment = rest.find("//");
            let block_comment = rest.find("/*");
            match (line_comment, block_comment) {
                (Some(l), Some(b)) if b < l => {
                    code.push_str(&rest[..b]);
                    rest = &rest[b + 2..];
                    in_block = true;
                }
                (None, Some(b)) => {
                    code.push_str(&rest[..b]);
                    rest = &rest[b + 2..];
                    in_block = true;
                }
                (Some(l), _) => {
                    code.push_str(&rest[..l]);
                    break;
                }
                (None, None) => {
                    code.push_str(rest);
                    break;
                }
            }
        }
        let squeezed = code.split_whitespace().collect::<Vec<_>>().join(" ");
        if !squeezed.is_empty() {
            out.push_str(&squeezed);
            out.push('\n');
        }
    }
    out
}
