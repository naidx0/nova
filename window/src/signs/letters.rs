<<<<<<< the-base
//! The letters that a light goes over, as a picture for the system that plays it: how much of each dot they cover. The kit draws
//! these words once more, alone and as they stand in the window, and the graphics hand that back. The same for the drawing in
//! the sign of a helper, which lies over its light.

use std::rc::Rc;
use std::sync::Once;

use nova_windows::Still;
use stencil_ui::color::{Rgba, Rgba8};
use stencil_ui::extension::{ElementExtension, ExtensionDesc, ExtensionId, register_extension};
use stencil_ui::gfx::{GlyphImage, GlyphKey, GlyphSource, Gpu, Rect, Renderer, Scene};
use stencil_ui::snapshot::Snapshot;
use stencil_ui::{Document, NodeId};

use super::lent::Looks;
use super::still::whole;

pub struct Letters {
    pub still: Still,
    /// Where the picture lies, from the left and from above, in whole dots of the window. That of a drawing: from its sign.
    pub at: [f64; 2],
}

/// At a node: how it looked when its letters were asked for.
struct Asked {
    of: Looks,
    shot: Option<Snapshot>,
    is: Option<Rc<Letters>>,
}

/// At the root: whose are asked for.
struct Waits(Vec<NodeId>);

/// At the root: the drawings of helpers that were read. They are few, and each stands in many places.
struct Drawings(Vec<(Looks, Rc<Letters>)>);
/// So many are kept: all there are, at two sizes.
const KEEPS: usize = 48;

/// Before the first document.
pub fn tells() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        register_extension(ExtensionDesc {
            name: "nova-letters",
            properties: vec![],
            paints: None,
            transforms: None,
            prepare: None,
            finish: Some(reads),
            create: |_| Box::new(Nothing),
        });
    });
}

/// All it needs is the end of a picture.
struct Nothing;
impl ElementExtension for Nothing {}

/// Those of `node`, which looks like this now, or for the light over a helper those of the drawing over it. When nobody has
/// asked for them yet they are there after the next picture.
pub fn of(doc: &mut Document, node: NodeId, looks: Looks) -> Option<Rc<Letters>> {
    let root = doc.root();
    let drawing = looks.drawing();
    if let Some(it) = &drawing
        && let Some(known) = doc.state::<Drawings>(root).and_then(|all| all.0.iter().find(|known| known.0 == *it))
    {
        return Some(known.1.clone());
    }
    let node = if drawing.is_some() { crate::press::drawn_in(doc, doc.parent(node)?, ".gleam ~ .ico")? } else { node };
    let looks = drawing.unwrap_or(looks);
    if let Some(it) = doc.state::<Asked>(node).filter(|it| it.of == looks) {
        return it.is.clone();
    }
    let shot = Some(doc.capture_subtree(node));
    doc.set_state(node, Asked { of: looks, shot, is: None });
    match doc.state_mut::<Waits>(root) {
        Some(waits) => waits.0.push(node),
        None => doc.set_state(root, Waits(vec![node])),
    }
    None
}

fn reads(_: ExtensionId, doc: &mut Document, _: &mut Scene, gpu: &Gpu, renderer: &mut Renderer) {
    let Some(Waits(all)) = doc.take_state::<Waits>(doc.root()) else { return };
    for node in all {
        let Some(shot) = doc.state_mut::<Asked>(node).and_then(|it| it.shot.take()) else { continue };
        let Some(info) = shot.info() else { continue };
        let [wide, high] = info.pixel_size;
        let mut scene = Scene::new(Rgba8::TRANSPARENT);
        shot.draw(&mut scene, Rect::new(0.0, 0.0, wide as f32, high as f32), 1.0);
        let image = renderer.render_to_image(gpu, &scene, &mut NoLetters, wide, high, 1.0, Rgba::TRANSPARENT);
        let still = Still {
            wide: image.width as usize,
            high: image.height as usize,
            dots: image.pixels.iter().flat_map(|it| [it.0[3]; 4]).collect(),
        };
        let mut at = [info.viewport_bounds.x, info.viewport_bounds.y].map(|it| f64::from(it * info.scale).round());
        let sign = doc.rect_now(node).raw();
        let Some(it) = doc.state_mut::<Asked>(node) else { continue };
        let drawing = it.of.drawing();
        if drawing.is_some() {
            // The kit paints it from the nearest dot on, and there the light goes, too.
            at[0] -= whole(f64::from(sign.x * info.scale) + 0.5);
            at[1] -= whole(f64::from(sign.y * info.scale) + 0.5);
        }
        let letters = Rc::new(Letters { still, at });
        it.is = Some(letters.clone());
        if let Some(of) = drawing {
            let root = doc.root();
            let mut all = doc.take_state::<Drawings>(root).map_or(vec![], |it| it.0);
            all.truncate(KEEPS - 1);
            all.insert(0, (of, letters));
            doc.set_state(root, Drawings(all));
        }
    }
}

/// They are in the picture already.
struct NoLetters;
impl GlyphSource for NoLetters {
    fn rasterize(&mut self, _: GlyphKey) -> Option<GlyphImage> {
        None
    }
}
||||||| 993d694b1b
=======
//! The letters that a light goes over, as a picture for the system of a Mac: how much of each dot they cover. The kit draws
//! these words once more, alone and as they stand in the window, and the graphics hand that back.

use std::rc::Rc;
use std::sync::Once;

use nova_windows::Still;
use stencil_ui::color::{Rgba, Rgba8};
use stencil_ui::extension::{ElementExtension, ExtensionDesc, ExtensionId, register_extension};
use stencil_ui::gfx::{GlyphImage, GlyphKey, GlyphSource, Gpu, Rect, Renderer, Scene};
use stencil_ui::snapshot::Snapshot;
use stencil_ui::{Document, NodeId};

use super::lent::Looks;

pub struct Letters {
    pub still: Still,
    /// Where the picture lies, from the left and from above, in whole dots of the window.
    pub at: [f64; 2],
}

/// At a node: how it looked when its letters were asked for.
struct Asked {
    of: Looks,
    shot: Option<Snapshot>,
    is: Option<Rc<Letters>>,
}

/// At the root: whose are asked for.
struct Waits(Vec<NodeId>);

/// Before the first document.
pub fn tells() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        register_extension(ExtensionDesc {
            name: "nova-letters",
            properties: vec![],
            paints: None,
            transforms: None,
            prepare: None,
            finish: Some(reads),
            create: |_| Box::new(Nothing),
        });
    });
}

/// All it needs is the end of a picture.
struct Nothing;
impl ElementExtension for Nothing {}

/// Those of `node`, which looks like this now. When nobody has asked for them yet they are there after the next picture.
pub fn of(doc: &mut Document, node: NodeId, looks: Looks) -> Option<Rc<Letters>> {
    if let Some(it) = doc.state::<Asked>(node).filter(|it| it.of == looks) {
        return it.is.clone();
    }
    let shot = Some(doc.capture_subtree(node));
    doc.set_state(node, Asked { of: looks, shot, is: None });
    let root = doc.root();
    match doc.state_mut::<Waits>(root) {
        Some(waits) => waits.0.push(node),
        None => doc.set_state(root, Waits(vec![node])),
    }
    None
}

fn reads(_: ExtensionId, doc: &mut Document, _: &mut Scene, gpu: &Gpu, renderer: &mut Renderer) {
    let Some(Waits(all)) = doc.take_state::<Waits>(doc.root()) else { return };
    for node in all {
        let Some(shot) = doc.state_mut::<Asked>(node).and_then(|it| it.shot.take()) else { continue };
        let Some(info) = shot.info() else { continue };
        let [wide, high] = info.pixel_size;
        let mut scene = Scene::new(Rgba8::TRANSPARENT);
        shot.draw(&mut scene, Rect::new(0.0, 0.0, wide as f32, high as f32), 1.0);
        let image = renderer.render_to_image(gpu, &scene, &mut NoLetters, wide, high, 1.0, Rgba::TRANSPARENT);
        let still = Still {
            wide: image.width as usize,
            high: image.height as usize,
            dots: image.pixels.iter().flat_map(|it| [it.0[3]; 4]).collect(),
        };
        let at = [info.viewport_bounds.x, info.viewport_bounds.y].map(|it| f64::from(it * info.scale).round());
        if let Some(it) = doc.state_mut::<Asked>(node) {
            it.is = Some(Rc::new(Letters { still, at }));
        }
    }
}

/// They are in the picture already.
struct NoLetters;
impl GlyphSource for NoLetters {
    fn rasterize(&mut self, _: GlyphKey) -> Option<GlyphImage> {
        None
    }
}
>>>>>>> as-it-was
