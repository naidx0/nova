//! While nothing about them changes the system of a Mac plays the signs itself, and the lights over what an agent does now and
//! over the signs of helpers, and Nova draws none of the pictures for that. They are ours again in the same picture in which
//! anything about them changes: where they lie, what lies over them, what they show. Whatever is not known here means that we
//! draw them.

use stencil_ui::color::Rgba;
use stencil_ui::{Document, NodeId, PaintCx};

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

#[cfg(all(test, target_os = "macos"))]
pub use mac::Lends;
#[cfg(target_os = "macos")]
pub use mac::{Looks, Signs, offers};

/// It asks for no pictures of its own while the system plays it.
#[cfg(not(target_os = "macos"))]
pub fn offers(_: &mut Document, _: NodeId) {}

#[cfg(not(target_os = "macos"))]
#[derive(Default)]
pub struct Signs;

#[cfg(not(target_os = "macos"))]
impl<A: 'static> stencil_window::Extension<A> for Signs {}

#[cfg(target_os = "macos")]
mod mac {
    use std::collections::HashMap;
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::rc::Rc;

    use nova_windows::{Plays as Player, Room, Still};
    use stencil_ui::color::Rgba;
    use stencil_ui::gfx::Rect;
    use stencil_ui::{Document, NativeHole, NativeLayer, NativeView, NodeId};
    use stencil_window::{Extension, Host};

    use super::super::cells::{Cells, EARLY, Ring};
    use super::super::gleam::{self, Gleam};
    use super::super::letters::{self, Letters};
    use super::super::small::Dots;
    use super::super::still::{Covers, LIGHT, Plays, light, lights, lit, whole};
    use super::super::{WHO, under};
    use super::{Lent, May};
    use crate::clock;
    use crate::pages::{meet, shown};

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
        /// The light over the sign of a helper that has this drawing.
        Gleam(usize),
    }

    /// All that what one sees of it follows from.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Looks {
        what: What,
        /// In milliseconds of the document. Of a sign and of words: when it began. Of the line: when the light goes next.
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
        /// the pictures that the others would save, so it is all of them or none. Only the light over a helper needs none
        /// for most of its time, so nobody waits for that.
        fn calm(&mut self, doc: &mut Document) -> Option<HashMap<NodeId, Looks>> {
            let may = doc.state::<May>(doc.root()).is_some_and(|it| it.0) && !doc.reduced_motion;
            if !may || doc.native_slots().iter().all(|it| it.view.downcast_ref::<Offered>().is_none()) {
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
                    None if doc.painted::<Gleam>(layer.node).is_some() => {}
                    None => {
                        self.seen.clear();
                        return None;
                    }
                }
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
            if now.len() > FEW || !self.seen.iter().all(|it| it.1.is_gleam() || calm(it)) {
                return None;
            }
            let mut goes: HashMap<_, _> = self.seen.iter().filter(|it| calm(it)).map(|it| (it.0, it.1)).collect();
            // Of words, and of the drawing of a helper, the system has to have a picture first. All are asked for at once.
            let mut lacks = false;
            goes.retain(|node, it| {
                let has = !it.has_letters() || letters::of(doc, *node, *it).is_some();
                lacks |= !has && !it.is_gleam();
                has
            });
            (!lacks).then_some(goes)
        }
    }

    impl Looks {
        fn has_letters(&self) -> bool {
            matches!(self.what, What::Words(..) | What::Gleam(_))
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
        if layer.clip.is_some() || covered || layer.moving || layer.transform.is_some() {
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
        } else if let Some(it) = gleam {
            // What is dimmed has its drawing dimmed, too.
            let (place, since) = it.round(doc).filter(|_| layer.alpha >= 1.0)?;
            (What::Gleam(place % WHO.len()), since)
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
            What::Gleam(_) => {
                let Some(drawing) = letters else { return player.hide() };
                let (inside, size, room) = around(it.at);
                let shows = Still { wide: size[0], high: size[1], dots: lit(w, inside, size, drawing) };
                let (light, [from, way]) = gleam::passes(w, inside[1], size[1]);
                let takes = clock::WORDS / 1000.0;
                player.shines(&shows, [0.0; 4], &light, room, [inside[0] + from, way], began, takes);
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
                player.turns(&made[at].1, &times, room, began, it.light);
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
}
