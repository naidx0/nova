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

    /// Shows `source` from now on (a page given the tokens of a new theme): a web view already open takes it after the
    /// frame that drew it, never by being made again inside a draw.
    pub fn set_source(&mut self, source: Source) {
        if self.source != source {
            self.source = source;
        }
    }
}

/// How the open web view turns from the page it shows into `to`: a page that only changed its token sheet swaps the
/// sheet in place (its scroll and state kept); anything else loads anew (`None`).
fn swap_script(from: &Source, to: &Source) -> Option<String> {
    use super::nova_css::sheet_of;
    let (Source::Html(a), Source::Html(b)) = (from, to) else { return None };
    let (old, new) = (sheet_of(a)?, sheet_of(b)?);
    (a.replacen(old, new, 1) == *b).then(|| {
        let css = nova_data::serde_json::to_string(new).unwrap_or_default();
        format!("(function(){{var s=document.getElementById('seq-tokens');if(s){{s.textContent={css};}}}})()")
    })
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

/// What the area shows under and around the webview.
fn ground(source: &Source, t: &nova_kit::Theme) -> gpui::Hsla {
    // A page held in memory wears Nova's tokens (`nova_css`), the app's or, for a page made for one scheme, that
    // scheme's: it stands on their ground.
    match source {
        Source::Html(h) => match nova_surfaces::webview::html_ground(h) {
            Some((r, g, b, _)) => gpui::Rgba { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a: 1. }.into(),
            None => t.bg,
        },
        source => {
            let (r, g, b, a) = nova_surfaces::webview::background(source);
            gpui::Rgba { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a: a as f32 / 255. }.into()
        }
    }
}

#[cfg(debug_assertions)]
thread_local! {
    /// Each slot key's slot (its address) and source as an area last drew it, for tests that read what a page shows.
    static DRAWN: RefCell<std::collections::HashMap<String, (usize, Source)>> = Default::default();
}

/// The slot (its address) and source an area last drew for the first key starting with `prefix`.
#[cfg(debug_assertions)]
pub fn drawn(prefix: &str) -> Option<(usize, Source)> {
    DRAWN.with(|d| d.borrow().iter().find(|(k, _)| k.starts_with(prefix)).map(|(_, v)| v.clone()))
}

/// Fills its parent; the webview sits over it. While an overlay is drawn over it the webview hides (a native child
/// paints over everything GPUI draws) and the area shows the page's own ground.
pub fn area(slot: Rc<RefCell<Slot>>, _window: &mut Window, cx: &App) -> impl IntoElement {
    let t = cx.theme();
    let error = slot.borrow().error.clone();
    let s2 = slot.clone();
    #[cfg(debug_assertions)]
    DRAWN.with(|d| d.borrow_mut().insert(slot.borrow().key.clone(), (Rc::as_ptr(&slot) as usize, slot.borrow().source.clone())));
    let ground = ground(&slot.borrow().source, t);
    div()
        .size_full()
        .relative()
        .bg(ground)
        .children(error.map(|e| div().size_full().flex().items_center().justify_center().child(label(e, TEXT14, t.text3))))
        .child(
            canvas(
                move |bounds, window, cx| {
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
                    let s = &mut *s;
                    match s.view.as_mut() {
                        Some(v) => {
                            v.place(bounds);
                            if *v.source() != s.source {
                                // Out of the draw: the web view takes its new page once this frame is done.
                                let slot = Rc::downgrade(&s2);
                                cx.defer(move |_| {
                                    let Some(slot) = slot.upgrade() else { return };
                                    let mut s = slot.borrow_mut();
                                    let to = s.source.clone();
                                    if let Some(v) = s.view.as_mut().filter(|v| v.source() != &to) {
                                        let script = swap_script(v.source(), &to);
                                        v.show_source(to, script.as_deref());
                                    }
                                });
                            }
                        }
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

    fn rgb(c: gpui::Hsla) -> (u8, u8, u8) {
        let c = gpui::Rgba::from(c);
        let n = |x: f32| (x * 255.).round() as u8;
        (n(c.r), n(c.g), n(c.b))
    }

    /// A light page in the dark app showed dark edges and a dark flash: the area under its web view
    /// took the app's ground whatever tokens the page got. A page held in memory stands on its own tokens' ground.
    #[test]
    fn a_page_held_in_memory_stands_on_its_own_ground() {
        use super::super::nova_css::with_tokens;
        use nova_kit::Theme;
        let (light, dark) = (Theme::light(), Theme::dark());
        let authored = "<style>body{color:#222}</style><p>x</p>";
        assert_eq!(rgb(ground(&Source::Html(with_tokens(authored, &dark)), &dark)), rgb(light.bg), "a light page in the dark app");
        let dark_only = "<meta name=\"color-scheme\" content=\"dark\"><style>body{color:#eee}</style>";
        assert_eq!(rgb(ground(&Source::Html(with_tokens(dark_only, &light)), &light)), rgb(dark.bg), "a dark page in the light app");
        assert_eq!(rgb(ground(&Source::Html(with_tokens("<p>x</p>", &dark)), &dark)), rgb(dark.bg), "control: a plain page follows the app");
        assert_eq!(rgb(ground(&Source::Html(with_tokens("<p>x</p>", &light)), &light)), rgb(light.bg));
        assert_eq!(rgb(ground(&Source::File("file:///v.mp4".into()), &light)), (0, 0, 0), "control: a video stands on black");
    }

    /// A page given a new theme's tokens swaps its sheet in place; a page whose words changed loads anew.
    #[test]
    fn a_new_theme_swaps_the_token_sheet_in_place() {
        use super::super::nova_css::with_tokens;
        use nova_kit::Theme;
        let page = "<h1>Usage</h1>";
        let (light, dark) = (Source::Html(with_tokens(page, &Theme::light())), Source::Html(with_tokens(page, &Theme::dark())));
        let js = swap_script(&light, &dark).expect("only the sheet changed");
        assert!(js.contains("seq-tokens") && js.contains("color-scheme:dark;"), "{js}");
        assert!(swap_script(&light, &Source::Html(with_tokens("<h1>Spend</h1>", &Theme::dark()))).is_none(), "control: new words load anew");
        assert!(swap_script(&Source::Url("http://a/".into()), &dark).is_none());
    }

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
