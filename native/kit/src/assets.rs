//! Embedded SVG assets, served to GPUI's `svg()` by path. The icons and pilot marks are the icon
//! lane's (repo `assets/icons`, `assets/marks`, docs/redesign/ICONS.md); `kit/assets` holds only the
//! stand-ins for glyphs the lane has not drawn yet and the workspace logo glyph. `build.rs` embeds
//! every SVG in those folders, so a new icon from the lane needs no code change.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(embedded(path).map(Cow::Borrowed).or_else(|| twelve(path).map(Cow::Owned)))
    }
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(PATHS.iter().chain(KIT_PATHS).filter(|p| p.starts_with(path)).map(|p| SharedString::from(*p)).collect())
    }
}

pub struct Assets;

/// Walk r2 F9 (owner, Nov 27: 12 px and 16 px icons drew different weights). A line master drawn at 12 with no hand
/// `.12` cut rendered a 0.75 px line (1.25 on a 20 grid, shrunk), where the 16 renders 1 px. `icons/<name>.12.svg`
/// with no file of its own is served as its master with the stroke that renders 1 px at 12; a hand cut still wins.
pub(crate) fn twelve(path: &str) -> Option<Vec<u8>> {
    let master = format!("{}.svg", path.strip_prefix("icons/")?.strip_suffix(".12.svg")?);
    let svg = std::str::from_utf8(embedded(&format!("icons/{master}"))?).ok()?;
    let head = &svg[..svg.find('>')?];
    let grid: f32 = head.split("viewBox=\"").nth(1)?.split_whitespace().nth(2)?.parse().ok()?;
    if !head.contains("fill=\"none\"") || !svg.contains("stroke-width=\"") {
        return None;
    }
    let (mut cut, mut rest) = (String::new(), svg);
    while let Some(i) = rest.find("stroke-width=\"") {
        let (before, after) = rest.split_at(i + "stroke-width=\"".len());
        cut.push_str(before);
        cut.push_str(&format!("{:.4}", grid / 12.0));
        rest = &after[after.find('"')?..];
    }
    cut.push_str(rest);
    Some(cut.into_bytes())
}

pub fn exists(path: &str) -> bool {
    embedded(path).is_some()
}

/// Every path, the lane's first.
pub fn all() -> impl Iterator<Item = &'static str> {
    PATHS.iter().chain(KIT_PATHS).copied()
}
