//! The lazy child webview (WebView2 on Windows, WKWebView on macOS) for the surfaces that need a
//! browser engine: a playing video, a PDF in the platform viewer, a live web preview. It is
//! created when such a surface asks for it and dropped when the surface goes away; the spike
//! measured WebView2 at about 326 MB while open and gone within 5 s of closing
//! (docs/redesign/SPIKE-GPUI.md). A native child always draws above GPUI, so nothing may be drawn
//! over its rect.

use std::path::Path;

use gpui::{Bounds, Pixels};
use raw_window_handle::HasWindowHandle;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebView, WebViewBuilder};

/// What a webview shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Url(String),
    File(String),
    /// A page held in memory (an artifact the thread wrote).
    Html(String),
}

impl Source {
    pub fn file(path: &Path) -> Source {
        Source::File(file_url(path))
    }

}

/// `C:\a b\c.pdf` -> `file:///C:/a%20b/c.pdf`
pub fn file_url(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file:///");
    for ch in s.trim_start_matches('/').chars() {
        match ch {
            ' ' => out.push_str("%20"),
            '#' => out.push_str("%23"),
            '%' => out.push_str("%25"),
            '?' => out.push_str("%3F"),
            c => out.push(c),
        }
    }
    out
}

/// The ground a page held in memory was given with the app's tokens (`--seq-bg` in its `seq-tokens` sheet), `None`
/// when it has none.
pub fn html_ground(html: &str) -> Option<(u8, u8, u8, u8)> {
    let sheet = &html[html.find("<style id=\"seq-tokens\">")?..];
    let hex = sheet[..sheet.find("</style>")?].split("--seq-bg:#").nth(1)?.get(..6)?;
    let n = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    Some((n(0)?, n(2)?, n(4)?, 255))
}

/// What the webview shows before and under its page: white for a page (a page without its own background reads
/// black text on it, as in a browser; on black it was a black pane, T87), black under a video or a PDF. A page or SVG
/// file is a page; a page held in memory with the app's tokens stands on their ground.
pub fn background(source: &Source) -> (u8, u8, u8, u8) {
    match source {
        Source::Html(h) => html_ground(h).unwrap_or((255, 255, 255, 255)),
        Source::Url(_) => (255, 255, 255, 255),
        Source::File(u) if is_page(u) => (255, 255, 255, 255),
        Source::File(_) => (0, 0, 0, 255),
    }
}

fn is_page(url: &str) -> bool {
    let ext = url.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "html" | "htm" | "svg")
}

/// A web view is on screen while its surface is the one shown and no overlay is drawn over its place.
fn visible(shown: bool, covered: bool) -> bool {
    shown && !covered
}

fn rect(b: Bounds<Pixels>) -> Rect {
    Rect {
        position: LogicalPosition::new(f32::from(b.origin.x) as f64, f32::from(b.origin.y) as f64).into(),
        size: LogicalSize::new(f32::from(b.size.width).max(1.0) as f64, f32::from(b.size.height).max(1.0) as f64).into(),
    }
}

pub struct Web {
    view: WebView,
    source: Source,
    bounds: Bounds<Pixels>,
    /// Its surface is the one shown.
    shown: bool,
    /// An overlay (a sheet, a menu) is drawn over its place.
    covered: bool,
    visible: bool,
}

impl Web {
    /// Creates the child webview over `bounds` (window logical px) of `parent`.
    pub fn new(parent: &impl HasWindowHandle, source: Source, bounds: Bounds<Pixels>) -> Result<Web, String> {
        let builder = match &source {
            Source::Url(u) | Source::File(u) => WebViewBuilder::new().with_url(u),
            Source::Html(h) => WebViewBuilder::new().with_html(h),
        };
        let view = builder
            .with_bounds(rect(bounds))
            .with_background_color(background(&source))
            .build_as_child(parent)
            .map_err(|e| e.to_string())?;
        Ok(Web { view, source, bounds, shown: true, covered: false, visible: true })
    }

    pub fn source(&self) -> &Source {
        &self.source
    }

    /// Shows `source` from now on, on its ground. `script`, when given, makes the page already shown into it in place
    /// (its place and state kept); otherwise the view loads it anew.
    pub fn show_source(&mut self, source: Source, script: Option<&str>) {
        let _ = self.view.set_background_color(background(&source));
        let _ = match (script, &source) {
            (Some(js), _) => self.view.evaluate_script(js),
            (None, Source::Html(h)) => self.view.load_html(h),
            (None, Source::Url(u) | Source::File(u)) => self.view.load_url(u),
        };
        self.source = source;
    }

    /// Hides it while its surface is not shown, so it does not draw over the pane (a native child sits above GPUI).
    pub fn show(&mut self, on: bool) {
        self.shown = on;
        self.apply();
    }

    /// Hides it while an overlay is drawn over its place, whatever its surface says: a native child sits above GPUI,
    /// so it painted over the Settings sheet opened beside it.
    pub fn cover(&mut self, on: bool) {
        self.covered = on;
        self.apply();
    }

    fn apply(&mut self) {
        let on = visible(self.shown, self.covered);
        if on != self.visible {
            self.visible = on;
            if !on {
                // A hidden page holding the keys left the window itself with them: every key beeped.
                let _ = self.view.focus_parent();
            }
            let _ = self.view.set_visible(on);
        }
    }

    /// Follows the surface's rect as the window lays out, and shows it again if it was hidden.
    pub fn place(&mut self, bounds: Bounds<Pixels>) {
        self.show(true);
        if bounds != self.bounds {
            self.bounds = bounds;
            let _ = self.view.set_bounds(rect(bounds));
        }
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        let _ = self.view.focus_parent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_urls_escape_what_a_url_cannot_hold() {
        assert_eq!(file_url(Path::new(r"C:\a b\c#1.pdf")), "file:///C:/a%20b/c%231.pdf");
        assert_eq!(file_url(Path::new("/tmp/x.mp4")), "file:///tmp/x.mp4");
        assert_eq!(Source::file(Path::new("/v.mp4")), Source::File("file:///v.mp4".into()));
    }

    #[test]
    fn a_web_view_under_an_overlay_stays_hidden_even_when_its_surface_shows_it() {
        assert!(visible(true, false));
        assert!(!visible(true, true), "placed again by its surface, still under the sheet");
        assert!(!visible(false, false));
        assert!(!visible(false, true));
    }

    #[test]
    fn a_page_opens_on_white_and_a_video_on_black() {
        assert_eq!(background(&Source::Html("<p>hi</p>".into())), (255, 255, 255, 255));
        let dark = "<style id=\"seq-tokens\">:root{color-scheme:dark;--seq-bg:#121212;--seq-fill:#ffffff}</style><p>hi</p>";
        assert_eq!(background(&Source::Html(dark.into())), (18, 18, 18, 255), "a page with the app's tokens opens on their ground");
        assert_eq!(background(&Source::Url("http://localhost:3000/".into())), (255, 255, 255, 255));
        assert_eq!(background(&Source::file(Path::new("/v.mp4"))), (0, 0, 0, 255));
        assert_eq!(background(&Source::file(Path::new("/site/index.HTML"))), (255, 255, 255, 255));
        assert_eq!(background(&Source::file(Path::new("/art/logo.svg"))), (255, 255, 255, 255));
    }
}
