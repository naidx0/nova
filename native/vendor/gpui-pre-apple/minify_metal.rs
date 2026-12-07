/// The Metal source the app embeds with `runtime_shaders`, without what the compiler ignores: comments, indentation,
/// runs of spaces and blank lines. It takes the C preprocessor's own first steps in its order, so each directive keeps
/// its meaning: `\` continuations are joined first (a continuation before a blank line ends there, a `//` comment
/// ending in `\` takes the next line with it), then each comment becomes one space (so one across lines inside a
/// directive keeps the directive whole), then each line left is squeezed and blank ones dropped. The shaders hold no
/// string or character literals (a `//` or `/*` is always a comment).
pub fn minify(src: &str) -> String {
    let spliced = src.replace("\r\n", "\n").replace("\\\n", "");
    let mut code = String::with_capacity(spliced.len());
    let mut rest = spliced.as_str();
    loop {
        match (rest.find("//"), rest.find("/*")) {
            (Some(l), b) if b.is_none_or(|b| l < b) => {
                code.push_str(&rest[..l]);
                // The line's end stays: it ends a directive.
                rest = rest[l..].find('\n').map_or("", |n| &rest[l + n..]);
            }
            (_, Some(b)) => {
                code.push_str(&rest[..b]);
                code.push(' ');
                rest = rest[b + 2..].find("*/").map_or("", |e| &rest[b + 2 + e + 2..]);
            }
            _ => {
                code.push_str(rest);
                break;
            }
        }
    }
    let mut out = String::with_capacity(code.len());
    for line in code.lines() {
        let squeezed = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !squeezed.is_empty() {
            out.push_str(&squeezed);
            out.push('\n');
        }
    }
    out
}

// Run from native/kit/tests/metal_shaders.rs, which includes this file (a build script's own tests never run).
#[cfg(test)]
mod tests {
    use super::minify;

    #[test]
    fn a_continuation_before_a_blank_line_ends_its_directive_there() {
        // Kept as `#define A 1 \` over `#define B 2`, the preprocessor would read one directive defining A as
        // `1 #define B 2`.
        assert_eq!(minify("#define A 1 \\\n\n#define B 2\nint x = A + B;\n"), "#define A 1\n#define B 2\nint x = A + B;\n");
    }

    #[test]
    fn a_block_comment_across_lines_inside_a_directive_keeps_it_whole() {
        let out = minify("#define A 1 /* one\n   two */ + 2\nint x = A;\n");
        assert_eq!(out, "#define A 1 + 2\nint x = A;\n");
    }

    #[test]
    fn a_line_comment_ending_in_a_backslash_takes_the_next_line_with_it() {
        assert_eq!(minify("int x; // note \\\nint y;\nint z;\n"), "int x;\nint z;\n");
    }
}
