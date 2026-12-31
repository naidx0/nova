<<<<<<< the-base
//! While nothing about them changes the system plays the signs itself, and the lights over what an agent does now and over
//! the signs of helpers, and Nova draws none of the pictures for that. They are ours again in the same picture in which
//! anything about them changes: where they lie, what lies over them, what they show. Whatever is not known here means that we
//! draw them.
//!
//! What plays them on a Mac and on Windows is in `nova-windows`. On Linux nothing does, and there only tests lend any.
||||||| 993d694b1b
//! While nothing else goes on the system of a Mac plays the signs itself, and Nova draws none of the pictures for that. They
//! are ours again in the same picture in which anything about them changes: where they lie, what lies over them, what they
//! show. Whatever is not known here means that we draw them.
=======
//! While nothing about them changes the system of a Mac plays the signs itself, and the light over what an agent does now, and
//! Nova draws none of the pictures for that. They are ours again in the same picture in which anything about them changes:
//! where they lie, what lies over them, what they show. Whatever is not known here means that we draw them.
>>>>>>> as-it-was

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use nova_windows::{Plays as Player, Room, Still};
use stencil_ui::color::Rgba;
use stencil_ui::gfx::Rect;
use stencil_ui::{Document, NativeHole, NativeLayer, NativeView, NodeId, PaintCx};
use stencil_window::{Extension, Host};

use super::cells::{Cells, EARLY, Ring};
use super::gleam::{self, Gleam};
use super::letters::{self, Letters};
use super::players::Players;
use super::small::Dots;
use super::still::{Covers, LIGHT, Plays, light, lights, lit, over_title, whole};
use super::{WHO, under};
use crate::clock;
use crate::pages::{meet, shown};

/// At a node: the system plays it, and nothing is painted there.
pub struct Lent;

/// At the root: whether the system may play any now. Without it none is ever offered.
pub struct May(pub bool);

/// Whether the system plays this one, for whoever paints it. `ink`: its colour, which is kept for that.
pub fn is(cx: &mut PaintCx<'_>, ink: &mut Rgba) -> bool {
    let now = cx.style.color(stencil_ui::css::Property::Color);
    let other = std::mem::replace(ink, now) != now;
    let lent = cx.doc.state::<Lent>(cx.node).is_some();
    if lent && other {
        // With the next picture it is ours again.
        cx.request_frame();
    }
    lent
}

<<<<<<< the-base
/// Nothing about them changes for so long before the system has them.
const CALM: f64 = 250.0;
/// More than these at once are drawn as before: each one costs the system something, too. That is a list of all that work
/// over the whole height of a large screen, with their tabs.
const FEW: usize = 64;
/// Where a list goes on its last lines fade, and the system knows nothing of that.
const FADES: f32 = 28.0;
/// `--send`.
const SENDS: Rgba = Rgba::new(250.0 / 255.0, 250.0 / 255.0, 250.0 / 255.0, 1.0);
||||||| 993d694b1b
#[cfg(all(test, target_os = "macos"))]
pub use mac::Lends;
#[cfg(target_os = "macos")]
pub use mac::{Signs, offers};
=======
#[cfg(all(test, target_os = "macos"))]
pub use mac::Lends;
#[cfg(target_os = "macos")]
pub use mac::{Looks, Signs, offers};
>>>>>>> as-it-was

struct Offered;

/// At the root: it was tried, and the system does not play them in this window.
struct Cannot;

<<<<<<< the-base
impl NativeView for Offered {
    fn kind(&self) -> &'static str {
        "sign"
||||||| 993d694b1b
#[cfg(not(target_os = "macos"))]
impl<A: 'static> stencil_window::Extension<A> for Signs {}

#[cfg(target_os = "macos")]
mod mac {
    use std::collections::HashMap;

    use nova_windows::{Plays as Player, Room, Still};
    use stencil_ui::color::Rgba;
    use stencil_ui::{Document, NativeHole, NativeLayer, NativeView, NodeId};
    use stencil_window::{Extension, Host};

    use super::super::cells::{Cells, EARLY, Ring};
    use super::super::small::Dots;
    use super::super::still::{LIGHT, Plays, light};
    use super::{Lent, May};
    use crate::clock;

    /// Nothing about them changes for so long before the system has them.
    const CALM: f64 = 250.0;
    /// More than these at once are drawn as before: each one costs the system something, too.
    const FEW: usize = 8;
    /// Where a list goes on its last lines fade, and the system knows nothing of that.
    const FADES: f32 = 28.0;
    /// `--send`.
    const SENDS: Rgba = Rgba::new(250.0 / 255.0, 250.0 / 255.0, 250.0 / 255.0, 1.0);

    struct Offered;

    impl NativeView for Offered {
        fn kind(&self) -> &'static str {
            "sign"
        }
    }

    pub fn offers(doc: &mut Document, node: NodeId) {
        if doc.state::<May>(doc.root()).is_some() {
            doc.native_slot_or_embed(node, || Box::new(Offered));
            doc.add_class(node, "plays");
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum What {
        Sign(Plays, Rgba),
        Line,
    }

    /// All that what one sees of it follows from.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Looks {
        what: What,
        /// In milliseconds of the document. Of a sign: when it began. Of the line: when the light goes next.
        since: f64,
        /// Left, top, width and height in dots of the window.
        at: [f64; 4],
        light: f32,
        dots: f64,
    }

    /// Which of them the system has.
    #[derive(Default)]
    pub struct Lends {
        layers: Vec<NativeLayer>,
        holes: Vec<NativeHole>,
        /// How each looked, and since when.
        seen: Vec<(NodeId, Looks, f64)>,
        pub out: HashMap<NodeId, Looks>,
        looked: f64,
    }

    impl Lends {
        /// Before each picture. Whether anything goes to the system or comes from it with this one.
        pub fn looks(&mut self, doc: &mut Document) -> bool {
            // Nobody sees it, so it stays as it is.
            if doc.occluded() || self.out.is_empty() && doc.now - self.looked < CALM / 2.0 {
                return false;
            }
            self.looked = doc.now;
            let now = self.calm(doc).unwrap_or_default();
            if now == self.out {
                return false;
            }
            let was = std::mem::replace(&mut self.out, now);
            for node in was.keys().filter(|it| !self.out.contains_key(it)) {
                if doc.take_state::<Lent>(*node).is_some() {
                    clock::lends(doc, *node, false);
                    doc.mark_repaint(*node);
                }
            }
            for node in self.out.keys().filter(|it| !was.contains_key(it)) {
                doc.set_state(*node, Lent);
                clock::lends(doc, *node, true);
                doc.mark_repaint(*node);
            }
            true
        }

        /// All that move and can be seen, once nothing about any of them has changed for a while. One that is drawn brings
        /// the pictures that the others would save, so it is all of them or none.
        fn calm(&mut self, doc: &mut Document) -> Option<HashMap<NodeId, Looks>> {
            let may = doc.state::<May>(doc.root()).is_some_and(|it| it.0) && !doc.reduced_motion;
            if !may || doc.native_slots().iter().all(|it| it.view.downcast_ref::<Offered>().is_none()) {
                self.seen.clear();
                return None;
            }
            doc.native_layers(&mut self.layers, &mut self.holes);
            let mut now = vec![];
            for layer in &self.layers {
                let ours = doc.native_slot(layer.node).is_some_and(|it| it.view.downcast_ref::<Offered>().is_some());
                if !ours || layer.rect.is_none() || rests(doc, layer.node) {
                    continue;
                }
                let Some(looks) = looks(doc, layer) else {
                    self.seen.clear();
                    return None;
                };
                now.push((layer.node, looks));
            }
            let since = |node, looks: &Looks| {
                self.seen.iter().find(|it| (it.0, it.1) == (node, *looks)).map_or(doc.now, |it| it.2)
            };
            let seen: Vec<_> = now.iter().map(|(node, looks)| (*node, *looks, since(*node, looks))).collect();
            self.seen = seen;
            let calm = |it: &(NodeId, Looks, f64)| match self.out.get(&it.0) {
                // The light of the line goes again and again.
                Some(was) => Looks { since: it.1.since, ..*was } == it.1 && (it.1.what == What::Line || *was == it.1),
                None => doc.now - it.2 >= CALM,
            };
            (now.len() <= FEW && self.seen.iter().all(calm)).then(|| now.into_iter().collect())
        }
    }

    /// It stands still, and asks for no pictures.
    fn rests(doc: &Document, node: NodeId) -> bool {
        doc.painted::<Ring>(node).is_some_and(|it| it.still) || doc.painted::<Cells>(node).is_some_and(|it| it.still)
    }

    /// None when we have to draw it.
    fn looks(doc: &Document, layer: &NativeLayer) -> Option<Looks> {
        let node = layer.node;
        let rect = layer.rect?;
        if layer.clip.is_some() || layer.occluded() || layer.moving || layer.transform.is_some() {
            return None;
        }
        if doc.closest(node, ".fades").is_some() {
            return None;
        }
        if let Some(list) = doc.closest(node, ".soft-end") {
            let (its, down, most) = (doc.rect_now(list).raw(), doc.node(list).scroll.y, doc.max_scroll(list).y);
            // It fades only at an end behind which there is more.
            if down > 0.0 && rect.y < its.y + FADES || down < most && rect.y + rect.h > its.y + its.h - FADES {
                return None;
            }
        }
        let now = doc.now;
        let (what, since) = if let Some(it) = doc.painted::<Ring>(node) {
            (What::Sign(Plays::Ring, it.ink), -EARLY)
        } else if let Some(it) = doc.painted::<Dots>(node) {
            (What::Sign(Plays::Dots, it.ink), 0.0)
        } else if let Some(it) = doc.painted::<Cells>(node) {
            let (does, since) = it.round(now / 1000.0)?;
            (What::Sign(Plays::Cells(does), it.ink), since * 1000.0)
        } else {
            (What::Line, clock::next_line(doc)?)
        };
        let dots = f64::from(doc.scale);
        let at = [rect.x, rect.y, rect.w, rect.h].map(|it| f64::from(it) * dots);
        Some(Looks { what, since, at, light: layer.alpha, dots })
    }

    #[derive(Default)]
    pub struct Signs {
        lends: Lends,
        players: HashMap<NodeId, (Looks, Player)>,
        /// What the clock of the system says when that of the document is at nothing, in seconds. A picture is made for a
        /// moment that is still to come, so the smallest difference is the right one.
        starts: Option<f64>,
        changed: bool,
        /// To make them takes some milliseconds, and the same ones come again and again.
        made: Vec<(Of, Vec<Still>)>,
    }

    /// What the pictures of a sign follow from: how wide it is, where it lies in them, and how large they are.
    type Of = (Plays, Rgba, f64, [f64; 2], [usize; 2]);
    /// So many kinds of them are kept.
    const KEEPS: usize = 12;

    impl<A: 'static> Extension<A> for Signs {
        fn updated(&mut self, doc: &mut Document) -> bool {
            let changed = self.lends.looks(doc);
            self.changed |= changed;
            changed
        }

        /// They come and go with the picture in which they are not painted, or are again.
        fn stage(&mut self, host: &Host, _: &mut Document, now: f64) -> bool {
            let starts = host.now() - now / 1000.0;
            self.starts = Some(self.starts.map_or(starts, |it| it.max(starts)));
            self.changed
        }

        fn present(&mut self, host: &mut Host, _: f64) {
            if !std::mem::take(&mut self.changed) {
                return;
            }
            let Some(starts) = self.starts else { return };
            self.players.retain(|node, _| self.lends.out.contains_key(node));
            for (node, looks) in &self.lends.out {
                if self.players.get(node).is_some_and(|it| it.0 == *looks) {
                    continue;
                }
                let player = self.players.remove(node).map(|it| it.1);
                let Some(player) = player.or_else(|| Player::new(crate::start::window_of(host)?)) else { continue };
                plays(&player, looks, starts, &mut self.made);
                self.players.insert(*node, (*looks, player));
            }
        }
    }

    fn plays(player: &Player, it: &Looks, starts: f64, made: &mut Vec<(Of, Vec<Still>)>) {
        let [x, y, w, h] = it.at;
        let began = starts + it.since / 1000.0;
        match it.what {
            What::Line => {
                let room = room([x.round(), y.round(), w.round(), h.round().max(1.0)]);
                let [wide, high] = [(LIGHT * it.dots).round() as usize, room.high() as usize];
                let still = Still { wide, high, dots: light(wide, high, SENDS) };
                player.passes(&still, room, began, clock::RUNS / 1000.0, it.light);
            }
            What::Sign(plays, ink) => {
                let (left, top) = (x.floor() - 1.0, y.floor() - 1.0);
                let [wide, high] = [(x + w).ceil() + 1.0 - left, (y + h).ceil() + 1.0 - top];
                let (many, each) = plays.round();
                let size = [wide as usize, high as usize];
                let of = (plays, ink, w, [x - left, y - top], size);
                let at = made.iter().position(|it| it.0 == of).unwrap_or_else(|| {
                    let still = |n| Still { wide: size[0], high: size[1], dots: plays.still(n, w, of.3, size, ink) };
                    made.truncate(KEEPS - 1);
                    made.insert(0, (of, (0..many).map(still).collect()));
                    0
                });
                player.turns(&made[at].1, each, room([left, top, wide, high]), began, it.light);
            }
        }
    }

    fn room([x, y, w, h]: [f64; 4]) -> Room {
        Room { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }
=======
#[cfg(not(target_os = "macos"))]
impl<A: 'static> stencil_window::Extension<A> for Signs {}

#[cfg(target_os = "macos")]
mod mac {
    use std::collections::HashMap;
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::rc::Rc;

    use nova_windows::{Plays as Player, Room, Still};
    use stencil_ui::color::Rgba;
    use stencil_ui::{Document, NativeHole, NativeLayer, NativeView, NodeId};
    use stencil_window::{Extension, Host};

    use super::super::cells::{Cells, EARLY, Ring};
    use super::super::letters::{self, Letters};
    use super::super::small::Dots;
    use super::super::still::{LIGHT, Plays, light, lights};
    use super::super::under;
    use super::{Lent, May};
    use crate::clock;

    /// Nothing about them changes for so long before the system has them.
    const CALM: f64 = 250.0;
    /// More than these at once are drawn as before: each one costs the system something, too. That is a list of all that work
    /// over the whole height of a large screen, with their tabs.
    const FEW: usize = 64;
    /// Where a list goes on its last lines fade, and the system knows nothing of that.
    const FADES: f32 = 28.0;
    /// `--send`.
    const SENDS: Rgba = Rgba::new(250.0 / 255.0, 250.0 / 255.0, 250.0 / 255.0, 1.0);

    struct Offered;

    impl NativeView for Offered {
        fn kind(&self) -> &'static str {
            "sign"
        }
    }

    pub fn offers(doc: &mut Document, node: NodeId) {
        if doc.state::<May>(doc.root()).is_some() {
            doc.native_slot_or_embed(node, || Box::new(Offered));
            doc.add_class(node, "plays");
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum What {
        Sign(Plays, Rgba),
        Line,
        /// These words, their colour, and that of the light over them.
        Words(u64, Rgba, Rgba),
    }

    /// All that what one sees of it follows from.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Looks {
        what: What,
        /// In milliseconds of the document. Of a sign and of words: when it began. Of the line: when the light goes next.
        since: f64,
        /// Left, top, width and height in dots of the window.
        at: [f64; 4],
        light: f32,
        dots: f64,
    }

    /// Which of them the system has.
    #[derive(Default)]
    pub struct Lends {
        layers: Vec<NativeLayer>,
        holes: Vec<NativeHole>,
        /// How each looked, and since when.
        seen: Vec<(NodeId, Looks, f64)>,
        pub out: HashMap<NodeId, Looks>,
        looked: f64,
    }

    impl Lends {
        /// Before each picture. Whether anything goes to the system or comes from it with this one.
        pub fn looks(&mut self, doc: &mut Document) -> bool {
            // Nobody sees it, so it stays as it is.
            if doc.occluded() || self.out.is_empty() && doc.now - self.looked < CALM / 2.0 {
                return false;
            }
            self.looked = doc.now;
            let now = self.calm(doc).unwrap_or_default();
            if now == self.out {
                return false;
            }
            let was = std::mem::replace(&mut self.out, now);
            for node in was.keys().filter(|it| !self.out.contains_key(it)) {
                if doc.take_state::<Lent>(*node).is_some() {
                    clock::lends(doc, *node, false);
                    doc.mark_repaint(*node);
                }
            }
            for node in self.out.keys().filter(|it| !was.contains_key(it)) {
                doc.set_state(*node, Lent);
                clock::lends(doc, *node, true);
                doc.mark_repaint(*node);
            }
            true
        }

        /// All that move and can be seen, once nothing about any of them has changed for a while. One that is drawn brings
        /// the pictures that the others would save, so it is all of them or none.
        fn calm(&mut self, doc: &mut Document) -> Option<HashMap<NodeId, Looks>> {
            let may = doc.state::<May>(doc.root()).is_some_and(|it| it.0) && !doc.reduced_motion;
            if !may || doc.native_slots().iter().all(|it| it.view.downcast_ref::<Offered>().is_none()) {
                self.seen.clear();
                return None;
            }
            doc.native_layers(&mut self.layers, &mut self.holes);
            let mut now = vec![];
            for layer in &self.layers {
                let ours = doc.native_slot(layer.node).is_some_and(|it| it.view.downcast_ref::<Offered>().is_some());
                if !ours || layer.rect.is_none() || rests(doc, layer.node) || under::is(doc, layer.node) {
                    continue;
                }
                let Some(looks) = looks(doc, layer) else {
                    self.seen.clear();
                    return None;
                };
                now.push((layer.node, looks));
            }
            let since = |node, looks: &Looks| {
                self.seen.iter().find(|it| (it.0, it.1) == (node, *looks)).map_or(doc.now, |it| it.2)
            };
            let seen: Vec<_> = now.iter().map(|(node, looks)| (*node, *looks, since(*node, looks))).collect();
            self.seen = seen;
            let calm = |it: &(NodeId, Looks, f64)| match self.out.get(&it.0) {
                // The light of the line goes again and again.
                Some(was) => Looks { since: it.1.since, ..*was } == it.1 && (it.1.what == What::Line || *was == it.1),
                None => doc.now - it.2 >= CALM,
            };
            if now.len() > FEW || !self.seen.iter().all(calm) {
                return None;
            }
            // Of words the system has to have the letters first. All are asked for at once.
            let lack = now.iter().filter(|(node, it)| it.has_letters() && letters::of(doc, *node, *it).is_none());
            (lack.count() == 0).then(|| now.into_iter().collect())
        }
    }

    impl Looks {
        fn has_letters(&self) -> bool {
            matches!(self.what, What::Words(..))
        }
    }

    /// It stands still, and asks for no pictures.
    fn rests(doc: &Document, node: NodeId) -> bool {
        doc.painted::<Ring>(node).is_some_and(|it| it.still) || doc.painted::<Cells>(node).is_some_and(|it| it.still)
    }

    /// None when we have to draw it.
    fn looks(doc: &Document, layer: &NativeLayer) -> Option<Looks> {
        let node = layer.node;
        let rect = layer.rect?;
        if layer.clip.is_some() || layer.occluded() || layer.moving || layer.transform.is_some() {
            return None;
        }
        // Words that fade at their end do so in the picture of their letters, too.
        let words = doc.has_class(node, "talk-says");
        let from = if words { doc.parent(node)? } else { node };
        if doc.closest(from, ".fades").is_some() {
            return None;
        }
        if let Some(list) = doc.closest(node, ".soft-end") {
            let (its, down, most) = (doc.rect_now(list).raw(), doc.node(list).scroll.y, doc.max_scroll(list).y);
            // It fades only at an end behind which there is more.
            if down > 0.0 && rect.y < its.y + FADES || down < most && rect.y + rect.h > its.y + its.h - FADES {
                return None;
            }
        }
        let now = doc.now;
        let (what, since) = if let Some(it) = doc.painted::<Ring>(node) {
            (What::Sign(Plays::Ring, it.ink), -EARLY)
        } else if let Some(it) = doc.painted::<Dots>(node) {
            (What::Sign(Plays::Dots, it.ink), 0.0)
        } else if let Some(it) = doc.painted::<Cells>(node) {
            let (does, since) = it.round(now / 1000.0)?;
            (What::Sign(Plays::Cells(does), it.ink), since * 1000.0)
        } else if words {
            let mut says = DefaultHasher::new();
            doc.text_content(node).hash(&mut says);
            let style = &doc.node(node).style().computed;
            (What::Words(says.finish(), style.var_color("--calm")?, style.var_color("--light")?), clock::began(doc)?)
        } else {
            (What::Line, clock::next_line(doc)?)
        };
        let dots = f64::from(doc.scale);
        let at = [rect.x, rect.y, rect.w, rect.h].map(|it| f64::from(it) * dots);
        Some(Looks { what, since, at, light: layer.alpha, dots })
    }

    #[derive(Default)]
    pub struct Signs {
        lends: Lends,
        letters: HashMap<NodeId, Rc<Letters>>,
        players: HashMap<NodeId, (Looks, Player)>,
        /// What the clock of the system says when that of the document is at nothing, in seconds. A picture is made for a
        /// moment that is still to come, so the smallest difference is the right one.
        starts: Option<f64>,
        changed: bool,
        /// To make them takes some milliseconds, and the same ones come again and again.
        made: Vec<(Of, Vec<Still>)>,
    }

    /// What the pictures of a sign follow from: how wide it is, where it lies in them, and how large they are.
    type Of = (Plays, Rgba, f64, [f64; 2], [usize; 2]);
    /// So many kinds of them are kept.
    const KEEPS: usize = 12;

    impl<A: 'static> Extension<A> for Signs {
        fn updated(&mut self, doc: &mut Document) -> bool {
            let changed = self.lends.looks(doc);
            if changed {
                let words = self.lends.out.iter().filter(|it| it.1.has_letters());
                self.letters = words.filter_map(|(node, it)| Some((*node, letters::of(doc, *node, *it)?))).collect();
            }
            self.changed |= changed;
            changed
        }

        /// They come and go with the picture in which they are not painted, or are again.
        fn stage(&mut self, host: &Host, _: &mut Document, now: f64) -> bool {
            let starts = host.now() - now / 1000.0;
            self.starts = Some(self.starts.map_or(starts, |it| it.max(starts)));
            self.changed
        }

        fn present(&mut self, host: &mut Host, _: f64) {
            if !std::mem::take(&mut self.changed) {
                return;
            }
            let Some(starts) = self.starts else { return };
            self.players.retain(|node, _| self.lends.out.contains_key(node));
            for (node, looks) in &self.lends.out {
                if self.players.get(node).is_some_and(|it| it.0 == *looks) {
                    continue;
                }
                let player = self.players.remove(node).map(|it| it.1);
                let Some(player) = player.or_else(|| Player::new(crate::start::window_of(host)?)) else { continue };
                plays(&player, looks, starts, self.letters.get(node), &mut self.made);
                self.players.insert(*node, (*looks, player));
            }
        }
    }

    fn plays(
        player: &Player,
        it: &Looks,
        starts: f64,
        letters: Option<&Rc<Letters>>,
        made: &mut Vec<(Of, Vec<Still>)>,
    ) {
        let [x, y, w, h] = it.at;
        let began = starts + it.since / 1000.0;
        match it.what {
            What::Line => {
                let room = room([x.round(), y.round(), w.round(), h.round().max(1.0)]);
                let [wide, high] = [(LIGHT * it.dots).round() as usize, room.high() as usize];
                let still = Still { wide, high, dots: light(wide, high, SENDS) };
                player.passes(&still, room, began, clock::RUNS / 1000.0, it.light);
            }
            What::Words(_, calm, shines) => {
                let Some(letters) = letters else { return player.hide() };
                let [left, top] = letters.at;
                let room = room([left, top, letters.still.wide as f64, letters.still.high as f64]);
                let [from, way] = [x - left - clock::WIDE * it.dots, clock::WAY * it.dots];
                let calm = [calm.r(), calm.g(), calm.b(), calm.a()].map(f64::from);
                let lights = lights(it.dots, shines);
                let lights = Still { wide: lights.len() / 4, high: 1, dots: lights };
                player.shines(&letters.still, calm, &lights, room, [from, way], began, clock::WORDS / 1000.0);
            }
            What::Sign(plays, ink) => {
                let (left, top) = (x.floor() - 1.0, y.floor() - 1.0);
                let [wide, high] = [(x + w).ceil() + 1.0 - left, (y + h).ceil() + 1.0 - top];
                let (many, each) = plays.round();
                let size = [wide as usize, high as usize];
                let of = (plays, ink, w, [x - left, y - top], size);
                let at = made.iter().position(|it| it.0 == of).unwrap_or_else(|| {
                    let still = |n| Still { wide: size[0], high: size[1], dots: plays.still(n, w, of.3, size, ink) };
                    made.truncate(KEEPS - 1);
                    made.insert(0, (of, (0..many).map(still).collect()));
                    0
                });
                player.turns(&made[at].1, each, room([left, top, wide, high]), began, it.light);
            }
        }
    }

    fn room([x, y, w, h]: [f64; 4]) -> Room {
        Room { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }
>>>>>>> as-it-was
    }
}

pub fn offers(doc: &mut Document, node: NodeId) {
    if doc.state::<May>(doc.root()).is_some() {
        doc.native_slot_or_embed(node, || Box::new(Offered));
        doc.add_class(node, "plays");
    }
}

/// Whether there are any that the system could play now.
fn asks(doc: &Document) -> bool {
    let may = doc.state::<May>(doc.root()).is_some_and(|it| it.0) && !doc.reduced_motion;
    may && doc.native_slots().iter().any(|it| it.view.downcast_ref::<Offered>().is_some())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Sign(Plays, Rgba),
    Line,
    /// These words, their colour, and that of the light over them.
    Words(u64, Rgba, Rgba),
    /// The light over the sign of a helper that has this drawing.
    Gleam(usize),
    /// The title of a session that works: its words, their colour, the shade beside the light and the light.
    Title(u64, [Rgba; 3]),
}

/// All that what one sees of it follows from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Looks {
    what: What,
    /// In milliseconds of the document. Of a sign and of words: when it began. Of the line: when the light goes, once or again and again (`clock::line`).
    since: f64,
    /// Left, top, width and height in dots of the window, from where the kit paints it.
    pub at: [f64; 4],
    light: f32,
    dots: f64,
}

/// Which of them the system has.
#[derive(Default)]
pub struct Lends {
    layers: Vec<NativeLayer>,
    holes: Vec<NativeHole>,
    /// How each looked, and since when.
    seen: Vec<(NodeId, Looks, f64)>,
    pub out: HashMap<NodeId, Looks>,
    looked: f64,
}

impl Lends {
    /// Before each picture. Whether anything goes to the system or comes from it with this one.
    pub fn looks(&mut self, doc: &mut Document) -> bool {
        // Nobody sees it, so it stays as it is.
        if doc.occluded() || self.out.is_empty() && doc.now - self.looked < CALM / 2.0 {
            return false;
        }
        self.looked = doc.now;
        let now = self.calm(doc).unwrap_or_default();
        if now == self.out {
            return false;
        }
        let was = std::mem::replace(&mut self.out, now);
        for node in was.keys().filter(|it| !self.out.contains_key(it)) {
            if doc.take_state::<Lent>(*node).is_some() {
                clock::lends(doc, *node, false);
                doc.mark_repaint(*node);
            }
        }
        for node in self.out.keys().filter(|it| !was.contains_key(it)) {
            doc.set_state(*node, Lent);
            clock::lends(doc, *node, true);
            doc.mark_repaint(*node);
        }
        true
    }

    /// All that move and can be seen, once nothing about any of them has changed for a while. One that is drawn brings
    /// the pictures that the others would save, so it is all of them or none. Only the lights over helpers and titles
    /// need none for most of their time, so nobody waits for those.
    fn calm(&mut self, doc: &mut Document) -> Option<HashMap<NodeId, Looks>> {
        if !asks(doc) || doc.state::<Cannot>(doc.root()).is_some() {
            self.seen.clear();
            return None;
        }
        doc.native_layers(&mut self.layers, &mut self.holes);
        let mut now = vec![];
        for (at, layer) in self.layers.iter().enumerate() {
            if !ours(doc, layer) || layer.rect.is_none() || rests(doc, layer.node) || under::is(doc, layer.node) {
                continue;
            }
            match looks(doc, layer, &self.layers[at + 1..], &self.holes) {
                Some(looks) => now.push((layer.node, looks)),
                None if doc.painted::<Gleam>(layer.node).is_some() || clock::title(doc, layer.node) => {}
                None => {
                    self.seen.clear();
                    return None;
                }
            }
        }
        let since =
            |node, looks: &Looks| self.seen.iter().find(|it| (it.0, it.1) == (node, *looks)).map_or(doc.now, |it| it.2);
        let seen: Vec<_> = now.iter().map(|(node, looks)| (*node, *looks, since(*node, looks))).collect();
        self.seen = seen;
        // For each that comes the picture waits until the system has it.
        let busy = crate::pace::busy(doc);
        let calm = |it: &(NodeId, Looks, f64)| match self.out.get(&it.0) {
            // The light of the line goes again and again.
            Some(was) => Looks { since: it.1.since, ..*was } == it.1 && (it.1.what == What::Line || *was == it.1),
            None => !busy && doc.now - it.2 >= CALM,
        };
        if now.len() > FEW || !self.seen.iter().all(|it| it.1.is_seldom() || calm(it)) {
            return None;
        }
        let mut goes: HashMap<_, _> = self.seen.iter().filter(|it| calm(it)).map(|it| (it.0, it.1)).collect();
        // Of words, and of the drawing of a helper, the system has to have a picture first. All are asked for at once.
        let mut lacks = false;
        goes.retain(|node, it| {
            let has = !it.has_letters() || letters::of(doc, *node, *it).is_some();
            lacks |= !has && !it.is_seldom();
            has
        });
        (!lacks).then_some(goes)
    }
}

impl Looks {
    fn has_letters(&self) -> bool {
        matches!(self.what, What::Words(..) | What::Gleam(_) | What::Title(..))
    }

    /// Most of the time it asks for no pictures when we have it.
    fn is_seldom(&self) -> bool {
        matches!(self.what, What::Gleam(_) | What::Title(..))
    }

    fn is_gleam(&self) -> bool {
        matches!(self.what, What::Gleam(_))
    }

    /// Of the light over a helper: all that the picture of the drawing follows from, wherever that stands.
    pub fn drawing(&self) -> Option<Self> {
        let [x, y, w, h] = self.at;
        // The same place in another line is a hair off.
        let at = [x - whole(x), y - whole(y), w, h].map(|it| (it * 32.0).round() / 32.0);
        self.is_gleam().then(|| Self { since: 0.0, at, ..*self })
    }
}

/// It stands still, and asks for no pictures.
fn rests(doc: &Document, node: NodeId) -> bool {
    doc.painted::<Ring>(node).is_some_and(|it| it.still) || doc.painted::<Cells>(node).is_some_and(|it| it.still)
}

fn ours(doc: &Document, layer: &NativeLayer) -> bool {
    doc.native_slot(layer.node).is_some_and(|it| it.view.downcast_ref::<Offered>().is_some())
}

/// None when we have to draw it. `later`: the layers that are painted after it.
fn looks(doc: &Document, layer: &NativeLayer, later: &[NativeLayer], holes: &[NativeHole]) -> Option<Looks> {
    let node = layer.node;
    let rect = layer.rect?;
    let gleam = doc.painted::<Gleam>(node);
    // The drawing of a helper lies over that light, in the same place.
    let near = |a: &Rect| [a.x - rect.x, a.y - rect.y, a.w - rect.w, a.h - rect.h].iter().all(|it| it.abs() < 0.01);
    // The kit tells apart what floats, as holes, and all that is glass, as layers like this one. Every menu is one of both.
    let over = &holes[layer.holes.start..layer.occluders.end];
    let glass = later.iter().filter(|it| !ours(doc, it)).filter_map(shown).any(|it| meet(it, rect));
    let covered = glass || over.iter().any(|it| gleam.is_none() || !near(&it.rect));
    // With dots of 150 % a line that shows all of it says so with a difference in the last digit.
    let cut = layer.clip.is_some_and(|it| !near(&it));
    if cut || covered || layer.moving || layer.transform.is_some() {
        return None;
    }
    // Words that fade at their end do so in the picture of their letters, too.
    let (words, title) = (doc.has_class(node, "talk-says"), clock::title(doc, node));
    let from = if words || title { doc.parent(node)? } else { node };
    if doc.closest(from, ".fades").is_some() {
        return None;
    }
    if let Some(list) = doc.closest(node, ".soft-end") {
        let (its, down, most) = (doc.rect_now(list).raw(), doc.node(list).scroll.y, doc.max_scroll(list).y);
        // It fades only at an end behind which there is more.
        if down > 0.0 && rect.y < its.y + FADES || down < most && rect.y + rect.h > its.y + its.h - FADES {
            return None;
        }
    }
    let now = doc.now;
    let (what, since) = if let Some(it) = doc.painted::<Ring>(node) {
        (What::Sign(Plays::Ring, it.ink), -EARLY)
    } else if let Some(it) = doc.painted::<Dots>(node) {
        (What::Sign(Plays::Dots, it.ink), 0.0)
    } else if let Some(it) = doc.painted::<Cells>(node) {
        let (does, since) = it.round(now / 1000.0)?;
        (What::Sign(Plays::Cells(does), it.ink), since * 1000.0)
    } else if let Some(it) = gleam {
        // What is dimmed has its drawing dimmed, too.
        let (place, since) = it.round(doc).filter(|_| layer.alpha >= 1.0)?;
        (What::Gleam(place % WHO.len()), since)
    } else if words || title {
        let mut says = DefaultHasher::new();
        doc.text_content(node).hash(&mut says);
        let (says, style) = (says.finish(), &doc.node(node).style().computed);
        if words {
            (What::Words(says, style.var_color("--calm")?, style.var_color("--light")?), clock::began(doc)?)
        } else if doc.closest(node, ".no-light").is_some() {
            return None;
        } else {
            let [works, shade, light] = ["--row-works", "--row-shade", "--row-light"].map(|it| style.var_color(it));
            // It goes over all of them at once, by the clock of the document.
            (What::Title(says, [works?, shade?, light?]), 0.0)
        }
    } else {
        (What::Line, clock::line(doc)?)
    };
    let dots = f64::from(doc.scale);
    let at = [rect.x, rect.y, rect.w, rect.h].map(|it| f64::from(it) * dots);
    Some(Looks { what, since, at, light: layer.alpha, dots })
}

#[derive(Default)]
pub struct Signs {
    lends: Lends,
    letters: HashMap<NodeId, Rc<Letters>>,
    players: Players,
    /// What the clock of the system says when that of the document is at nothing, in seconds. A picture is made for a
    /// moment that is still to come, so the smallest difference is the right one.
    starts: Option<f64>,
    changed: bool,
    /// The system did not take one of them.
    fails: bool,
    window: Option<isize>,
    /// To make them takes some milliseconds, and the same ones come again and again.
    made: Made,
}

type Made = Vec<(Of, Vec<Still>)>;
/// What the pictures of a sign follow from: how wide it is, where it lies in them, and how large they are.
type Of = (Plays, Rgba, f64, [f64; 2], [usize; 2]);
/// So many kinds of them are kept.
const KEEPS: usize = 12;

impl<A: 'static> Extension<A> for Signs {
    fn updated(&mut self, doc: &mut Document) -> bool {
        if asks(doc) {
            let root = doc.root();
            if !self.fails && self.players.ready(self.window, &mut self.changed) {
                doc.take_state::<Cannot>(root);
            } else {
                doc.set_state(root, Cannot);
            }
        }
        let changed = self.lends.looks(doc);
        if changed {
            let words = self.lends.out.iter().filter(|it| it.1.has_letters());
            self.letters = words.filter_map(|(node, it)| Some((*node, letters::of(doc, *node, *it)?))).collect();
        }
        self.changed |= changed;
        changed
    }

    /// They come and go with the picture in which they are not painted, or are again.
    fn stage(&mut self, host: &Host, _: &mut Document, now: f64) -> bool {
        self.staged(crate::start::window_of(host), host.now() - now / 1000.0)
    }

    fn present(&mut self, host: &mut Host, _: f64) {
        if !self.goes_out() {
            host.request_frame();
        }
    }
}

impl Signs {
    /// `starts`: what the clock of the system says when that of the document is at nothing. Whether any come or go.
    pub fn staged(&mut self, window: Option<isize>, starts: f64) -> bool {
        self.window = window;
        self.starts = Some(self.starts.map_or(starts, |it| it.max(starts)));
        self.changed
    }

    /// Right before a picture goes out. When the system does not take one of them, all are ours again with the next picture, and
    /// stay so.
    pub fn goes_out(&mut self) -> bool {
        if !std::mem::take(&mut self.changed) {
            return true;
        }
        let (Some(starts), Some(window)) = (self.starts, self.window) else { return true };
        let (letters, made) = (&self.letters, &mut self.made);
        let play = |node: &NodeId, player: &Player, it: &Looks| plays(player, it, starts, letters.get(node), made);
        let took = self.players.follow(window, &self.lends.out, play);
        self.fails |= !took;
        took
    }

    #[cfg(all(test, windows))]
    pub fn out(&self) -> &HashMap<NodeId, Looks> {
        &self.lends.out
    }
}

/// Whether the system took it.
fn plays(player: &Player, it: &Looks, starts: f64, letters: Option<&Rc<Letters>>, made: &mut Made) -> bool {
    let [x, y, w, h] = it.at;
    let began = starts + it.since / 1000.0;
    match it.what {
        What::Line => {
            let room = room([x.round(), y.round(), w.round(), h.round().max(1.0)]);
            let [wide, high] = [(LIGHT * it.dots).round() as usize, room.high() as usize];
            let still = Still { wide, high, dots: light(wide, high, SENDS) };
            player.passes(&still, room, began, clock::RUNS / 1000.0, clock::LINE / 1000.0, it.light)
        }
        What::Words(_, calm, shines) => {
            let Some(letters) = letters else { return false };
            let [left, top] = letters.at;
            let room = room([left, top, letters.still.wide as f64, letters.still.high as f64]);
            let [from, way] = [x - left - clock::WIDE * it.dots, clock::WAY * it.dots];
            let calm = [calm.r(), calm.g(), calm.b(), calm.a()].map(f64::from);
            let lights = lights(it.dots, shines);
            let lights = Still { wide: lights.len() / 4, high: 1, dots: lights };
            player.shines(&letters.still, calm, &lights, room, [from, way], began, clock::WORDS / 1000.0)
        }
        What::Title(_, [works, shade, light]) => {
            let Some(letters) = letters else { return false };
            let [left, top] = letters.at;
            let room = room([left, top, letters.still.wide as f64, letters.still.high as f64]);
            let [from, way] = [x - left - clock::TITLE_LIGHT * it.dots, clock::TITLE_WAY * it.dots];
            let calm = [works.r(), works.g(), works.b(), works.a()].map(f64::from);
            let lights = over_title(it.dots, [works, shade, light]);
            let lights = Still { wide: lights.len() / 4, high: 1, dots: lights };
            player.shines(&letters.still, calm, &lights, room, [from, way], began, clock::TITLES / 1000.0)
        }
        What::Gleam(_) => {
            let Some(drawing) = letters else { return false };
            let (inside, size, room) = around(it.at);
            let shows = Still { wide: size[0], high: size[1], dots: lit(w, inside, size, drawing) };
            let (light, [from, way]) = gleam::passes(w, inside[1], size[1]);
            let takes = clock::WORDS / 1000.0;
            player.shines(&shows, [0.0; 4], &light, room, [inside[0] + from, way], began, takes)
        }
        What::Sign(plays, ink) => {
            let (inside, size, room) = around(it.at);
            let times = plays.times();
            let of = (plays, ink, w, inside, size);
            let at = made.iter().position(|it| it.0 == of).unwrap_or_else(|| {
                let mut known = Covers::new();
                let still = |t: &f64| {
                    let dots = plays.still(*t, w, inside, size, ink, &mut known);
                    Still { wide: size[0], high: size[1], dots }
                };
                made.truncate(KEEPS - 1);
                made.insert(0, (of, times[..times.len() - 1].iter().map(still).collect()));
                0
            });
            player.turns(&made[at].1, &times, room, began, it.light)
        }
    }
}

/// The picture of a sign goes a dot beyond it on every side. Where the sign lies in there, how large that is, and where.
fn around([x, y, w, h]: [f64; 4]) -> ([f64; 2], [usize; 2], Room) {
    let [left, top] = [x, y].map(|it| whole(it) - 1.0);
    let [wide, high] = [(x + w).ceil() + 1.0 - left, (y + h).ceil() + 1.0 - top];
    ([x - left, y - top], [wide as usize, high as usize], room([left, top, wide, high]))
}

fn room([x, y, w, h]: [f64; 4]) -> Room {
    Room { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }
}
