//! Pin the two palettes to the approved CSS and ship the same typefaces as the contract.
use super::desktop::{compact, read};
#[test]
fn surfaces_match_the_brand_book_in_both_themes() {
    let book = read("docs/design/v2/brand-book.html").to_ascii_lowercase();
    let css = read("desktop/src/theme.css").to_ascii_lowercase();
    // Changed expectation: the dark obsidian went one step deeper (sidebar, window, first and second steps).
    for value in [
        "#0a0a0a", "#101010", "#1a1a1a", "#222222", "#f7f7f7", "#ffffff", "#f3f3f3", "#eaeaea",
        "#a594ff", "#6e56cf",
    ] {
        assert!(book.contains(value), "{value}");
        assert!(css.replace("#fff;", "#ffffff;").contains(value), "{value}");
    }
}
#[test]
fn the_token_page_says_what_the_code_says() {
    let contract = read("docs/design/v2/GPUI-CONTRACT.md");
    let css = compact(&read("desktop/src/theme.css"));
    for token in ["800px", "304px"] {
        assert!(contract.contains(token) && css.contains(token));
    }
    assert!(!css.contains("#000000"));
}
#[test]
fn the_brand_book_lists_the_text_styles_the_roles_draw() {
    let css = read("desktop/src/theme.css");
    // Changed expectation: the packaged faces ship as WOFF2 (same tables and glyphs, fewer bytes).
    for font in ["Geist", "GeistMono"] {
        assert!(css.contains(&format!("{font}.woff2\") format(\"woff2\")")));
        assert!(seq_guards::repo_root()
            .join(format!("desktop/src/fonts/{font}.woff2"))
            .is_file());
    }
    assert!(css.contains("tabular-nums"));
}
