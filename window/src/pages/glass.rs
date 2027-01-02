//! What is glass over a page. The kit's blur sees only the window's own picture, and that has a hole where a page lies. So
//! on a Mac the system blurs the page below the glass (`mac.rs`). On Windows what the page looks like now is drawn into the
//! hole under the glass, and the kit blurs that like everything else. Of a small page in an answer there is a picture at hand,
//! so that one is drawn there on both.

use std::sync::{Arc, Once};

use nova_model::ThingId;
use nova_pages::Glass;
use stencil_ui::css::{FilterFn, Property, Value};
use stencil_ui::extension::{ElementExtension, ExtensionDesc, Interest, register_extension};
use stencil_ui::gfx::{BlendMode, Layer, Paint, Radii, Rect, Sampling};
use stencil_ui::{ComputedStyle, Document, ImageKey, NativeLayer, NativeView, NodeId, PaintCx, Painted};

use super::{pixels, view};

/// Before the first document: from then on whatever blurs what is behind it is known.
pub fn tells() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        register_extension(ExtensionDesc {
            name: "nova-glass",
            properties: vec![Property::BackdropFilter],
            paints: None,
            transforms: None,
            prepare: None,
            finish: None,
            create: |_| Box::new(Blurs),
        });
    });
}

struct Blurs;

impl ElementExtension for Blurs {
    fn style_changed(&mut self, doc: &mut Document, node: NodeId, style: &ComputedStyle) -> Interest {
        if matches!(style.get(Property::BackdropFilter), Value::Filters(all) if !all.is_empty()) {
            doc.native_slot_or_embed(node, || Box::new(Blur));
            return Interest::Track;
        }
        if is_glass(doc, node) {
            doc.unembed_native(node);
        }
        Interest::Ignore
    }
}

/// The kit says of it where it is, as of a page, also while it moves.
struct Blur;

impl NativeView for Blur {
    fn kind(&self) -> &'static str {
        "glass"
    }
}

fn is_glass(doc: &Document, node: NodeId) -> bool {
    doc.native_slot(node).is_some_and(|slot| slot.view.downcast_ref::<Blur>().is_some())
}

/// Its blur is `nova-glass`, the only one that we made known.
fn is_clear(doc: &Document, node: NodeId) -> bool {
    matches!(doc.node(node).style().computed.get(Property::BackdropFilter), Value::Filters(all)
        if all.iter().any(|it| matches!(it, FilterFn::Registered { .. })))
}

/// What is seen of it.
pub fn shown(layer: &NativeLayer) -> Option<Rect> {
    layer.clip.or(layer.rect).filter(|_| layer.alpha > 0.0)
}

pub fn meet(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The glass that lies over a page, whole, from below to above: `layers` has what is painted later behind.
pub fn glass_over_pages(doc: &Document, layers: &[NativeLayer]) -> Vec<Glass> {
    over_pages(doc, layers).into_iter().map(|it| it.0).collect()
}

/// The same, and of each whether it is clear glass.
pub fn over_pages(doc: &Document, layers: &[NativeLayer]) -> Vec<(Glass, bool)> {
    let mut pages = Vec::new();
    let mut all = Vec::new();
    for (layer, room) in layers.iter().filter_map(|it| Some((it, shown(it)?))) {
        if !is_glass(doc, layer.node) {
            pages.push(room);
        } else if pages.iter().any(|page| meet(*page, room)) {
            if is_inner(doc, layer.node) {
                continue;
            }
            all.push((glass(doc, layer, room), is_clear(doc, layer.node)));
        }
    }
    all
}

/// The enclosing sheet already blurs the page. The inner glass still filters the window content drawn over that sheet.
fn is_inner(doc: &Document, node: NodeId) -> bool {
    std::iter::successors(doc.parent(node), |it| doc.parent(*it)).any(|it| is_glass(doc, it))
}

fn glass(doc: &Document, layer: &NativeLayer, room: Rect) -> Glass {
    let dots = |v: f32| f64::from(v * doc.scale);
    Glass {
        room: [room.x, room.y, room.w, room.h].map(dots),
        corner: dots(layer.radius.top_left * layer.zoom),
        there: f64::from(layer.alpha),
    }
}

/// Where clear glass is seen. Each talk has a small one in its corner.
pub fn clear_rooms(doc: &mut Document) -> Vec<Rect> {
    let all = doc.native_slots().iter().map(|it| it.node).filter(|it| is_clear(doc, *it) && doc.visible(*it));
    let all: Vec<_> = all.collect();
    all.into_iter().map(|it| doc.rect(it).raw()).collect()
}

/// The clear glass over this node, which lies in the window's own picture.
pub fn clear_over(doc: &mut Document, node: NodeId, layers: &[NativeLayer]) -> Vec<Glass> {
    let its = doc.rect_now(node).raw();
    let all = layers.iter().filter(|it| is_glass(doc, it.node) && is_clear(doc, it.node) && !is_inner(doc, it.node));
    let all = all.filter_map(|it| Some((it, shown(it).filter(|room| meet(its, *room))?)));
    all.map(|(it, room)| glass(doc, it, room)).collect()
}

/// This glass lies over a small page that is alive in this node, and so it looks. True: it is the first that does.
pub fn lies_over_small(
    doc: &mut Document,
    hole: NodeId,
    all: &[(Glass, bool)],
    still: Option<(ImageKey, f32)>,
) -> bool {
    let (page, scale) = (doc.rect_now(hole).raw(), doc.scale);
    let over = all.iter().filter(|it| meet(page, room_of(&it.0, scale)));
    let clear: Vec<Glass> = over.clone().filter(|it| it.1).map(|it| it.0).collect();
    let now: Vec<Glass> = over.map(|it| it.0).collect();
    let Some((first, other)) = doc.painted::<Hole>(hole).map(|was| {
        (was.glass.is_empty() && !now.is_empty(), was.glass != now || was.clear != clear || was.still != still)
    }) else {
        return false;
    };
    if other {
        doc.update_painted::<Hole, _>(hole, |it| (it.glass, it.clear, it.still) = (now, clear, still));
    }
    first
}

/// In points again.
fn room_of(glass: &Glass, scale: f32) -> Rect {
    let [x, y, w, h] = glass.room.map(|v| v as f32 / scale);
    Rect::new(x, y, w, h)
}

/// So much of a small page is seen below clear glass. That keeps the contrast of what lies below it, so over a white page it was
/// black with a light patch in it. What else is glass dims by itself.
const HINT: f32 = 0.12;

/// Cut out of the window's picture: the page lies below it.
#[derive(Default)]
pub struct Hole {
    /// The glass over it, and what the page looks like below that. Never on a Mac. It is kept from when the page was loaded:
    /// asked for only when something comes over it, it took 60 ms, and so long its letters stood sharp behind the glass.
    glass: Vec<Glass>,
    looks: Option<ImageKey>,
    /// The same of a small page, and how high that is for its width.
    still: Option<(ImageKey, f32)>,
    /// Which of the glass over a small page is clear.
    clear: Vec<Glass>,
    /// The engine sends what it looks like.
    watched: bool,
    /// What one saw of it last, and how high that is for its width: it was put away and has not drawn itself yet.
    before: Option<(ImageKey, f32)>,
}

impl Painted for Hole {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let (room, corners): (Rect, _) = (cx.content.raw(), cx.radii());
        if let Some((before, high)) = self.before.and_then(|(key, high)| Some((cx.image(key)?, high))) {
            // Nothing is cut out: where the room is larger now, the engine shows an empty page or its own words of a failure.
            cx.scene.push_clip(room, corners);
            let whole = Rect::new(room.x, room.y, room.w, room.w * high);
            cx.scene.image(whole, Radii::default(), before, 1.0, Sampling::Linear);
            cx.scene.pop_clip();
            return;
        }
        cx.scene.push_layer(Layer { blend: BlendMode::DestinationOut, ..Layer::new(room) });
        cx.scene.fill(room, corners, &Paint::Solid(stencil_ui::color::Rgba::new(0.0, 0.0, 0.0, 1.0)));
        cx.scene.pop_layer();
        let whole = |high| Rect::new(room.x, room.y, room.w, room.w * high);
        let looks = match self.still {
            Some((key, high)) => cx.image(key).map(|it| (it, whole(high))),
            None => self.looks.and_then(|key| cx.image(key)).map(|it| (it, room)),
        };
        let Some((looks, whole)) = looks else { return };
        cx.scene.push_clip(room, corners);
        for it in &self.glass {
            cx.scene.push_clip(room_of(it, cx.scale), Radii::all(it.corner as f32 / cx.scale));
            // It comes and goes with the glass, so that nobody sees a letter jump.
            cx.scene.image(whole, Radii::default(), looks, it.there as f32, Sampling::Linear);
            cx.scene.pop_clip();
        }
        covers(cx, &self.clear);
        cx.scene.pop_clip();
    }
}

/// Only a hint of a small page is left below this clear glass.
pub fn covers(cx: &mut PaintCx<'_>, clear: &[Glass]) {
    let page = cx.style.var_color("--page").unwrap_or(stencil_ui::color::Rgba::new(0.0, 0.0, 0.0, 1.0));
    for it in clear {
        let dims = Paint::Solid(page.with_alpha((1.0 - HINT) * it.there as f32));
        cx.scene.fill(room_of(it, cx.scale), Radii::all(it.corner as f32 / cx.scale), &dims);
    }
}

/// Enough below a blur. The engine sends the next one when something in the page changed, and none while it rests.
#[cfg(windows)]
const LOOKS: nova_pages::Watch =
    nova_pages::Watch { wide: 480, high: 480, every: std::time::Duration::from_millis(100) };

/// Before each picture on Windows: which glass lies over which page. A page is looked at while some does, and once when it
/// has loaded.
#[cfg(windows)]
pub fn fit(doc: &mut Document, nova: &crate::nova::Nova) {
    use super::seen;
    let has = |kind| doc.native_slots().iter().any(|it| it.view.kind() == kind);
    let mut all = vec![];
    if has("page") && has("glass") {
        let mut layers = vec![];
        doc.native_layers(&mut layers, &mut vec![]);
        all = glass_over_pages(doc, &layers);
    }
    // Until the engine showed what is there, the glass hides more of it.
    let mut blurs = !all.is_empty();
    for (thing, is) in &seen(nova).open {
        let Some(node) = doc.get_element_by_id(&view::node_id(*thing)) else { continue };
        let (page, scale) = (doc.rect(node).raw(), doc.scale);
        let over = |it: &&Glass| meet(page, room_of(it, scale));
        let now: Vec<Glass> = all.iter().filter(over).copied().collect();
        let Some((same, watched, looks)) = doc.painted::<Hole>(node).map(|it| (it.glass == now, it.watched, it.looks))
        else {
            continue;
        };
        let has = !now.is_empty();
        blurs &= !has || looks.is_some();
        // What it looked like before is not what comes.
        let old = looks.filter(|_| is.loading && !has);
        let watches = has || !is.loading && looks.is_none();
        if same && watches == watched && old.is_none() {
            continue;
        }
        if watches != watched {
            seen(nova).with(*thing, |pages, id| pages.watch(id, watches.then_some(LOOKS)));
        }
        if let Some(key) = old {
            doc.remove_image(key);
        }
        doc.update_painted::<Hole, _>(node, |it| {
            (it.glass, it.watched, it.looks) = (now, watches, it.looks.filter(|_| old.is_none()))
        });
    }
    let body = doc.body();
    doc.toggle_class(body, "web-blurs", blurs);
}

/// A page that was put away comes back into this node. Until it has drawn itself one sees what it looked like, and no empty
/// place. False: it cannot be shown.
pub fn was(doc: &mut Document, node: NodeId, picture: &[u8]) -> bool {
    let Some(dots) = pixels(picture).map(|it| Arc::unwrap_or_clone(it.0)).filter(|it| it.width > 0) else {
        return false;
    };
    let high = dots.height as f32 / dots.width as f32;
    let key = doc.add_image_for(node, dots);
    doc.update_painted::<Hole, _>(node, |it| it.before = Some((key, high)));
    true
}

/// Whether one still sees what it looked like.
pub fn shows_before(doc: &Document, node: NodeId) -> bool {
    doc.painted::<Hole>(node).is_some_and(|it| it.before.is_some())
}

/// It is there itself, or something is that one has to see. True: one saw what it looked like until now.
pub fn drawn(doc: &mut Document, thing: ThingId) -> bool {
    let hole =
        doc.get_element_by_id(&view::node_id(thing)).and_then(|node| Some((node, doc.painted::<Hole>(node)?.before?)));
    let Some((node, (key, _))) = hole else { return false };
    doc.update_painted::<Hole, _>(node, |it| it.before = None);
    doc.remove_image(key);
    true
}

#[cfg(test)]
#[test]
fn a_page_that_comes_back_looks_as_it_did_until_it_has_drawn_itself() {
    use nova_pages::{Dialog, News};
    use stencil_ui::color::Rgba8;

    let mut s = crate::tests::Screen::new();
    let thing = super::tests::page(&mut s);
    let node = s.one(".page-lies");
    s.window.ui.set_painted(node, Hole::default());
    let mut picture = vec![];
    stencil_image::encode_png(16, 8, &[Rgba8([200, 0, 0, 255]); 128], &mut picture).unwrap();
    let stands = |s: &crate::tests::Screen| s.window.ui.painted::<Hole>(node).unwrap().before.map(|it| it.1);
    let ends = [
        News::Drawn,
        News::Died { words: "This page stopped.".into(), back: false },
        News::Asks(Some(Dialog { words: "Stay?".into(), choice: true, text: None })),
        News::Hangs(true),
    ];
    for end in ends {
        was(&mut s.window.ui, node, &picture);
        s.run(32.0);
        if end == News::Drawn {
            s.still("page-comes-back");
        }
        for not_yet in [News::Asleep(false), News::Loading, News::Loaded { ok: true }, News::Loaded { ok: false }] {
            super::tests::hears(&mut s, thing, not_yet);
            assert_eq!(stands(&s), Some(0.5), "before {end:?}");
        }
        super::tests::hears(&mut s, thing, end.clone());
        assert_eq!(stands(&s), None, "after {end:?}");
    }
}

/// The page itself lies there then, and takes each press.
#[cfg(test)]
#[test]
fn a_picture_that_cannot_be_read_is_said_to_be_none() {
    use stencil_ui::color::Rgba8;

    let mut s = crate::tests::Screen::new();
    super::tests::page(&mut s);
    let node = s.one(".page-lies");
    s.window.ui.set_painted(node, Hole::default());
    let (mut wide, mut fits) = (vec![], vec![]);
    stencil_image::encode_png(4600, 2, &[Rgba8([200, 0, 0, 255]); 9200], &mut wide).unwrap();
    stencil_image::encode_png(4096, 2, &[Rgba8([200, 0, 0, 255]); 8192], &mut fits).unwrap();
    for (picture, shown, what) in
        [(&b"nothing"[..], false, "no picture"), (&wide, false, "too wide"), (&fits, true, "one")]
    {
        assert_eq!(was(&mut s.window.ui, node, picture), shown, "{what}");
        assert_eq!(shows_before(&s.window.ui, node), shown, "{what}");
    }
}

/// While a server is silent one could take the picture for the page, and wonder why it takes no press.
#[cfg(test)]
#[test]
fn what_one_saw_before_says_that_it_is_not_the_page() {
    use nova_pages::News;
    use stencil_ui::color::Rgba8;

    let mut s = crate::tests::Screen::new();
    let thing = super::tests::page(&mut s);
    let node = s.one(".page-lies");
    s.window.ui.set_painted(node, Hole::default());
    assert!(s.all(".page-was").is_empty());
    let mut picture = vec![];
    stencil_image::encode_png(16, 8, &[Rgba8([40, 90, 160, 255]); 128], &mut picture).unwrap();
    was(&mut s.window.ui, node, &picture);
    super::tests::hears(&mut s, thing, News::Loading);
    s.run(100.0);
    let there = |s: &crate::tests::Screen| {
        s.window.ui.node(s.one(".page-was")).style().computed.number(Property::Opacity).unwrap_or(1.0)
    };
    assert_eq!(there(&s), 0.0, "most pages are there before one could read it");
    s.run(2000.0);
    s.still("page-says-that-it-is-a-picture");
    assert_eq!(there(&s), 1.0);
    assert_eq!(s.says(".page-was"), "Showing the last version while the page loads");
    super::tests::hears(&mut s, thing, News::Failed("Couldn't load the page: this computer is offline.".into()));
    s.run(100.0);
    assert!(s.all(".page-was").is_empty(), "the line above says it");
    super::tests::hears(&mut s, thing, News::Loading);
    s.run(100.0);
    assert_eq!(s.all(".page-was").len(), 1);
    super::tests::hears(&mut s, thing, News::Drawn);
    s.run(100.0);
    assert!(s.all(".page-was").is_empty(), "the page is there");
}

/// On a flight one still reads what stood there, and the line says why nothing comes.
#[cfg(test)]
#[test]
fn a_page_that_finds_no_connection_keeps_what_one_saw_under_the_line() {
    use nova_pages::News;
    use stencil_ui::color::Rgba8;

    let mut s = crate::tests::Screen::new();
    let thing = super::tests::page(&mut s);
    let node = s.one(".page-lies");
    s.window.ui.set_painted(node, Hole::default());
    let mut picture = vec![];
    stencil_image::encode_png(16, 8, &[Rgba8([40, 90, 160, 255]); 128], &mut picture).unwrap();
    was(&mut s.window.ui, node, &picture);
    let why = "Couldn't load the page: this computer is offline.";
    super::tests::hears(&mut s, thing, News::Failed(why.into()));
    super::tests::hears(&mut s, thing, News::Loaded { ok: false });
    s.run(300.0);
    s.still("page-without-a-connection");
    assert!(s.window.ui.painted::<Hole>(node).unwrap().before.is_some(), "the picture is gone");
    assert!(s.says(".page-trouble").contains(why) && s.all(".page-gone").is_empty(), "{}", s.says(".page-trouble"));
    let ([_, top, _, high], [_, from, _, all]) = (s.rect(s.one(".page-trouble")), s.rect(node));
    assert!((top - from).abs() < 2.0 && high < all / 4.0, "the line is {high} high of {all}, at {top}");
    s.press(".page-way:first-child");
    assert!(s.all(".page-trouble").is_empty(), "it is tried again");
    assert!(s.window.ui.painted::<Hole>(node).unwrap().before.is_some(), "until the page itself is there");
    // One that nobody saw before has the whole room for its words, as ever.
    super::tests::hears(&mut s, thing, News::Drawn);
    super::tests::hears(&mut s, thing, News::Failed(why.into()));
    s.run(300.0);
    assert_eq!(s.all(".page-gone").len(), 1);
}

/// What a page looks like now. False when nobody wants to know: it is out of sight, or loads anew.
pub fn looks(doc: &mut Document, thing: ThingId, picture: &[u8]) -> bool {
    let hole = doc.get_element_by_id(&view::node_id(thing)).and_then(|node| Some((node, doc.painted::<Hole>(node)?)));
    let Some((node, had)) = hole.filter(|it| it.1.watched).map(|(node, it)| (node, it.looks)) else { return false };
    let Some(dots) = pixels(picture).map(|it| Arc::unwrap_or_clone(it.0)) else { return true };
    let key = match had {
        Some(had) => doc.replace_image_for(node, had, dots),
        None => doc.add_image_for(node, dots),
    };
    doc.update_painted::<Hole, _>(node, |it| it.looks = Some(key));
    true
}

#[cfg(all(test, windows))]
#[test]
fn glass_over_a_page_has_what_the_page_looks_like_to_blur() {
    use stencil_ui::color::Rgba8;
    use stencil_ui::{Key, Modifiers};

    struct Page;
    impl NativeView for Page {
        fn kind(&self) -> &'static str {
            "page"
        }
    }

    let mut s = crate::tests::Screen::new();
    let thing = super::tests::page(&mut s);
    let node = s.one(".page-lies");
    s.window.ui.set_painted(node, Hole::default());
    s.window.ui.native_slot_or_embed(node, || Box::new(Page));
    let mut picture = vec![];
    stencil_image::encode_png(8, 8, &[Rgba8([200, 0, 0, 255]); 64], &mut picture).unwrap();
    let shows = |s: &mut crate::tests::Screen| {
        looks(&mut s.window.ui, thing, &picture);
        s.run(32.0);
    };
    let loads = |s: &mut crate::tests::Screen, loading| {
        super::web(&mut s.window.nova).open.get_mut(&thing).unwrap().loading = loading;
        s.run(32.0);
    };
    let is = |s: &crate::tests::Screen| {
        let hole = s.window.ui.painted::<Hole>(node).expect("the hole of the page");
        (hole.glass.len(), hole.looks.is_some(), !s.all(".web-blurs").is_empty())
    };
    shows(&mut s);
    assert_eq!(is(&s), (0, false, false), "while it loads nobody wants to know");
    s.key(Key::Char('f'), Modifiers { primary: true, ..Default::default() });
    s.run(320.0);
    assert_eq!(is(&s), (1, false, false), "until the engine showed the page the glass hides more of it");
    shows(&mut s);
    assert_eq!(is(&s), (1, true, true));
    let find = s.one(".page-finds");
    let find = s.rect(find);
    let glass = room_of(&s.window.ui.painted::<Hole>(node).unwrap().glass[0], s.window.ui.scale);
    assert!((glass.x - find[0]).abs() < 1.0 && (glass.w - find[2]).abs() < 1.0, "{glass:?} is not {find:?}");
    s.key(Key::Escape, Modifiers::default());
    s.run(600.0);
    assert_eq!(is(&s), (0, false, false), "it goes with the glass, because the page still loads");
    // Until 26 December nothing was kept without glass, and for 60 ms the letters of a page stood sharp behind Settings.
    loads(&mut s, false);
    let watched = |s: &crate::tests::Screen| s.window.ui.painted::<Hole>(node).unwrap().watched;
    assert!(watched(&s), "once it has loaded it is looked at");
    shows(&mut s);
    assert_eq!((is(&s), watched(&s)), ((0, true, false), false), "and one look is enough");
    s.key(Key::Char('f'), Modifiers { primary: true, ..Default::default() });
    s.frame();
    assert_eq!(is(&s), (1, true, true), "the first picture of the glass has it");
    s.key(Key::Escape, Modifiers::default());
    s.run(600.0);
    assert_eq!((is(&s), watched(&s)), ((0, true, false), false), "it stays for the next one");
    loads(&mut s, true);
    assert_eq!(is(&s), (0, false, false), "what comes looks different");
}
