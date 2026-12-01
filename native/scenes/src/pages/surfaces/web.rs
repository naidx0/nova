//! Where a surface hosts the lazy webview (feature `webview`): a slot in the pane state names what
//! it shows and owns the webview; an area element creates it on its first layout and keeps it
//! on the element's rect. The pane drops the slot (and with it the webview) as soon as the
//! surface that asked for it is no longer shown.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{canvas, div, App, Entity, IntoElement, ParentElement, Styled, Window};
use nova_kit::typeface::label;
use nova_kit::ActiveTheme;
use nova_surfaces::webview::{Source, Web};

use super::widgets::TEXT14;
use super::PaneState;

pub struct Slot {
    /// Which surface owns it ("video:<path>", "pdf:<path>", "page:<path>", "preview").
    pub key: String,
    pub source: Source,
    pub view: Option<Web>,
    pub error: Option<String>,
    /// Where the area drew it last (window pixels), for the overlays' watch.
    place: Option<gpui::Bounds<gpui::Pixels>>,
    watched: bool,
}

impl Slot {
    pub fn new(key: String, source: Source) -> Self {
        Slot { key, source, view: None, error: None, place: None, watched: false }
    }
}

/// How many webviews a pane keeps alive at once: the one shown and the last one before it, so going back to the
/// preview from a PDF does not reload it. Each costs about 326 MB on WebView2 (docs/redesign/SPIKE-GPUI.md).
pub const LIVE: usize = 2;

/// The pane's webviews, oldest first.
#[derive(Default)]
pub struct Slots(Vec<Rc<RefCell<Slot>>>);

impl Slots {
    /// Opens `source` for `key`: a new slot (replacing that key's own), the oldest dropped past [`LIVE`].
    pub fn open(&mut self, key: String, source: Source) {
        self.0.retain(|s| s.borrow().key != key);
        self.0.push(Rc::new(RefCell::new(Slot::new(key, source))));
        while self.0.len() > LIVE {
            self.0.remove(0);
        }
    }

    pub fn get(&self, key: &str) -> Option<Rc<RefCell<Slot>>> {
        self.0.iter().find(|s| s.borrow().key == key).cloned()
    }

    /// Drops `key`'s webview (Reload, Try again): the next draw opens it afresh.
    pub fn drop_key(&mut self, key: &str) {
        self.0.retain(|s| s.borrow().key != key);
    }

    /// Hides every webview but the shown surface's; the shown one shows itself when it is placed.
    pub fn show_only(&mut self, shown: Option<&str>) {
        for s in &self.0 {
            let mut s = s.borrow_mut();
            if Some(s.key.as_str()) != shown {
                if let Some(v) = s.view.as_mut() {
                    v.show(false);
                }
            }
        }
    }

    pub fn keys(&self) -> Vec<String> {
        self.0.iter().map(|s| s.borrow().key.clone()).collect()
    }
}

/// Opens `source` for the surface `key`.
pub fn open(st: &Entity<PaneState>, key: String, source: Source, cx: &mut App) {
    st.update(cx, |s, cx| {
        s.web.open(key, source);
        cx.notify();
    });
}

/// The slot for `key` if the pane has one.
pub fn slot(st: &Entity<PaneState>, key: &str, cx: &App) -> Option<Rc<RefCell<Slot>>> {
    st.read(cx).web.get(key)
}

/// Drops `key`'s webview so the next draw opens it afresh.
pub fn reopen(st: &Entity<PaneState>, key: &str, cx: &mut App) {
    st.update(cx, |s, cx| {
        s.web.drop_key(key);
        cx.notify();
    });
}

/// Hides every webview but the one of the surface now shown.
pub fn keep_only(st: &Entity<PaneState>, shown: Option<&str>, cx: &mut App) {
    st.update(cx, |s, _| s.web.show_only(shown));
}

/// Fills its parent; the webview sits over it. While an overlay is drawn over it the webview hides (a native child
/// paints over everything GPUI draws) and the area shows the page's own ground.
pub fn area(slot: Rc<RefCell<Slot>>, _window: &mut Window, cx: &App) -> impl IntoElement {
    let t = cx.theme();
    let error = slot.borrow().error.clone();
    let s2 = slot.clone();
    // A page held in memory wears Nova's tokens (`nova_css`): its ground is the app's.
    let ground = match &slot.borrow().source {
        Source::Html(_) => t.bg,
        source => {
            let (r, g, b, a) = nova_surfaces::webview::background(source);
            gpui::Rgba { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a: a as f32 / 255. }.into()
        }
    };
    div()
        .size_full()
        .relative()
        .bg(ground)
        .children(error.map(|e| div().size_full().flex().items_center().justify_center().child(label(e, TEXT14, t.text3))))
        .child(
            canvas(
                move |bounds, window, _| {
                    let mut s = s2.borrow_mut();
                    if s.error.is_some() {
                        return;
                    }
                    s.place = Some(bounds);
                    if !std::mem::replace(&mut s.watched, true) {
                        let (at, told) = (Rc::downgrade(&s2), Rc::downgrade(&s2));
                        nova_kit::overlays::under_overlays(
                            window,
                            move || at.upgrade().and_then(|s| s.borrow().place),
                            move |on| {
                                told.upgrade().is_some_and(|s| {
                                    if let Some(v) = s.borrow_mut().view.as_mut() {
                                        v.cover(on);
                                    }
                                    true
                                })
                            },
                        );
                    }
                    match s.view.as_mut() {
                        Some(v) => v.place(bounds),
                        None => match Web::new(&*window, s.source.clone(), bounds) {
                            Ok(v) => s.view = Some(v),
                            Err(e) => s.error = Some(format!("Cannot open the web view: {e}")),
                        },
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .left_0()
            .top_0()
            .size_full(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pane_keeps_the_shown_webview_and_the_one_before() {
        let mut w = Slots::default();
        w.open("preview".into(), Source::Url("http://localhost:5173/".into()));
        w.open("pdf:a.pdf".into(), Source::File("file:///a.pdf".into()));
        assert_eq!(w.keys(), ["preview", "pdf:a.pdf"], "the preview lives on while the PDF is open");
        assert!(w.get("preview").is_some());
        w.open("page:b.html".into(), Source::File("file:///b.html".into()));
        assert_eq!(w.keys(), ["pdf:a.pdf", "page:b.html"], "the oldest goes past the cap");
        w.open("pdf:a.pdf".into(), Source::File("file:///a.pdf".into()));
        assert_eq!(w.keys(), ["page:b.html", "pdf:a.pdf"], "opening a key again replaces its own slot");
        w.drop_key("pdf:a.pdf");
        assert_eq!(w.keys(), ["page:b.html"]);
        w.show_only(Some("page:b.html"));
        assert_eq!(w.keys(), ["page:b.html"], "hiding keeps the slot");
    }
}
