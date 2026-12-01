//! Coding-surface colours from TOKENS 1.1 and 1.4 (the rows marked 201-216) and the terminal
//! palette from COMPONENTS G "Terminal surface". They live here until the kit grows them (only the
//! chat lane edits existing kit files); every value is the rendered one, light and dark.

use gpui::{rgb, Hsla};
use nova_kit::Mode;

fn hex(v: u32) -> Hsla {
    rgb(v).into()
}

#[derive(Clone, Debug)]
pub struct SurfaceTokens {
    /// The pane and its sub-toolbar, the file tree: the page ground, as the Details panel (Nov 27 walk, 19 to 21: a grey
    /// of its own sat off against the chat column).
    pub pane: Hsla,
    /// Behind previews, images and pages (`--well`).
    pub well: Hsla,
    /// Behind the slide on the slides stage (211; lighter than the well in dark).
    pub stage: Hsla,
    /// Selected pane tab and selected file row (`--pane-tab-selected`).
    pub tab_selected: Hsla,
    pub row_selected: Hsla,
    pub code_inline: Hsla,
    pub hunk: Hsla,
    pub table_head: Hsla,
    pub add_row: Hsla,
    pub add_bar: Hsla,
    pub del_row: Hsla,
    pub del_bar: Hsla,
    pub ok_diff: Hsla,
    pub bad_diff: Hsla,
    pub highlight: Hsla,
    pub selection: Hsla,
    /// The terminal is dark in both themes.
    pub term_bg: Hsla,
    pub term_block: Hsla,
    pub term_text: Hsla,
    /// Command output lines: regular grey (text-2 on the terminal), quieter than the command.
    pub term_out: Hsla,
    pub term_dim: Hsla,
    pub term_tab: Hsla,
    pub term_line: Hsla,
}

impl SurfaceTokens {
    /// The surface colours on theme `t`: the pane on its ground.
    pub fn for_theme(t: &nova_kit::Theme) -> Self {
        Self { pane: t.bg, ..Self::for_mode(t.mode) }
    }

    fn for_mode(mode: Mode) -> Self {
        let pane = nova_kit::Theme::for_mode(mode).bg;
        match mode {
            Mode::Light => Self {
                pane,
                well: hex(0xf2f2f3),
                stage: hex(0xf2f2f3),
                tab_selected: hex(0xefefef),
                row_selected: hex(0xf1f1f1),
                code_inline: hex(0xefefef),
                hunk: hex(0xf6f6f6),
                table_head: hex(0xefefef),
                add_row: hex(0xeef6f0),
                add_bar: hex(0x9ad3a9),
                del_row: hex(0xfaf1f2),
                del_bar: hex(0xf2adb0),
                ok_diff: hex(0x4f9a64),
                bad_diff: hex(0xc96b6e),
                highlight: hex(0xffeda6),
                selection: hex(0xdceeff),
                term_bg: hex(0x0e0e10),
                term_block: hex(0x141417),
                term_text: hex(0xe8e8ec),
                term_out: hex(0xa8a8b0),
                term_dim: hex(0x7a7a82),
                term_tab: hex(0x1c1c20),
                term_line: hex(0x232327),
            },
            Mode::Dark => Self {
                pane,
                well: hex(0x262629),
                stage: hex(0x232326),
                tab_selected: hex(0x1f1f20),
                row_selected: hex(0x212123),
                code_inline: hex(0x1f1f20),
                hunk: hex(0x18181a),
                table_head: hex(0x1f1f20),
                add_row: hex(0x14221a),
                add_bar: hex(0x225e33),
                del_row: hex(0x2a1719),
                del_bar: hex(0x752a2e),
                ok_diff: hex(0x4f9a64),
                bad_diff: hex(0xc96b6e),
                highlight: hex(0xffeda6),
                selection: hex(0x112336),
                term_bg: hex(0x0b0b0d),
                term_block: hex(0x131316),
                term_text: hex(0xe8e8ec),
                term_out: hex(0xa8a8b0),
                term_dim: hex(0x7a7a82),
                term_tab: hex(0x1c1c20),
                term_line: hex(0x202024),
            },
        }
    }
}

/// Icon names for file kinds and surface tools. Stand-ins (TODO icon lane): `image`, `film`,
/// `eye`, `audio-lines` and `notepad` are on `redesign/icons` but not in the kit yet; braces,
/// phone, reload and link are not drawn anywhere yet.
pub mod glyph {
    pub const CODE: &str = "code";
    pub const DOC: &str = "notepad";
    pub const IMAGE: &str = "image";
    pub const PDF: &str = "file-text";
    pub const SHEET: &str = "table";
    pub const JSON: &str = "braces";
    pub const VIDEO: &str = "film";
    /// A 3D model (the cube glyph is retired, T346).
    pub const MODEL: &str = "layers";
    pub const SLIDES: &str = "monitor";
    pub const PAGE: &str = "globe";
    pub const RELOAD: &str = "refresh-cw";
    pub const PHONE: &str = "smartphone";
    pub const EYE: &str = "eye";
    pub const WAVE: &str = "audio-lines";
    pub const LINK: &str = "link";
}

#[cfg(test)]
mod tests {
    use super::*;

    /// W3 (Nov 27 walk, 19 to 21): the work panel sits on the page ground as the Details panel does, in both themes; a
    /// grey of its own must not come back.
    #[test]
    fn the_pane_is_the_page_ground_in_both_themes() {
        for mode in [Mode::Light, Mode::Dark] {
            let t = nova_kit::Theme::for_mode(mode);
            assert_eq!(SurfaceTokens::for_theme(&t).pane, t.bg, "{mode:?}");
        }
        let src = include_str!("frame.rs");
        assert!(!src.contains(".border_l(u(1.))"), "the panel's edge is the kit hairline, as beside Details");
    }
}
