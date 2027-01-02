//! One of several that stand beside each other is taken and put somewhere else among them. It goes with the hand itself, and
//! the others make room at once. Nothing is laid out for that: each stands where it stood and is only painted elsewhere, until
//! it is let go and their order is another one.

use std::collections::HashMap;

use stencil_kit::drag::{AutoScroll, Axis, edge_speed, scroll_axis};
use stencil_math::Vec2;
use stencil_ui::gfx::Rect;
use stencil_ui::{Document, NodeId};

use crate::glide::{self, SLIDES};
use crate::nova::Nova;
use crate::press::{hand, soon};

/// Whoever can be put elsewhere says its name here. What stands among them without one stays where it is.
const NAMED: &str = "[data-place]";
/// What its own style says besides where it is painted.
const SHAPE: &str = "data-shape";
/// So near the ends of the page it scrolls, and so far in each picture.
const END: (f32, f32) = (48.0, 12.0);
/// In a list that folds: what stands over all of them and stays, and the line that is none of them and goes along.
const OVER: &str = ".line.holds:not(.bye)";
const ALONG: &str = ".line.heads:not(.bye):not(:has([data-place])) > *";
/// It is in the hand, and over all others.
const HELD: &str = "in-the-hand";
/// It has no ground of its own, and the others go by under it.
const BARE: &str = "bare-in-hand";

/// This one comes before that one, or behind all.
pub type Puts = fn(&mut Nova, &str, Option<&str>);
/// What stands under each of them goes out of sight while this one is in the hand, and comes back.
pub type Folds = fn(&mut Nova, Option<&str>);

#[derive(Clone)]
pub struct Sorts {
    among: NodeId,
    name: String,
    puts: Puts,
    /// Then they stand one under the other in what scrolls, and nothing goes before that is folded.
    folds: Option<Folds>,
}

/// Kept at what they stand in while one of them is in the hand.
#[derive(Default)]
struct Up {
    /// How far from its place each of them is painted.
    off: HashMap<NodeId, Vec2>,
    /// Where it would stand now.
    to: usize,
    /// How far the hand took all of them along, beyond the first or the last place.
    along: f32,
    scroll: AutoScroll,
    /// How high on the screen it was let go, somewhere else among them.
    let_go: Option<f32>,
}

fn name_of(doc: &Document, node: NodeId) -> Option<String> {
    Some(doc.attr(node, "data-place")?.text()?.into_owned())
}

/// It is painted there, and is as wide as it was.
fn painted(doc: &mut Document, node: NodeId, transform: &str) {
    let shape = doc.attr(node, SHAPE).and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default();
    doc.set_style(node, format!("{shape}; {transform}"));
}

/// All of them as they are laid out, whatever is painted elsewhere just now.
fn places(doc: &Document, among: NodeId) -> Vec<(NodeId, String, Rect)> {
    let all = doc.query_all_in(among, NAMED).unwrap_or_default();
    let place = |it: NodeId| {
        let (at, size) = (doc.offset_in(it, among), doc.box_size(it));
        // Of one that does not show nobody can say whether something goes before it.
        Some((it, name_of(doc, it)?, Rect::new(at.x, at.y, size.w, size.h))).filter(|_| size.h > 0.0)
    };
    all.into_iter().filter_map(place).collect()
}

/// How far from where it is laid out one sees it, while another one is in the hand.
pub fn off(doc: &Document, among: NodeId, node: NodeId) -> Vec2 {
    let off = doc.state::<Up>(among).and_then(|it| it.off.get(&node).copied());
    off.map_or(Vec2::ZERO, |it| it + glide::off(doc, node))
}

/// Everything is folded and laid out: from now on they go with the hand.
pub fn folded(doc: &mut Document, among: NodeId) {
    doc.set_state(among, Up::default());
}

pub fn is_folded(doc: &Document, among: NodeId) -> bool {
    doc.state::<Up>(among).is_some()
}

/// Nothing is in the hand, and each is painted where it stands. Gives how high the one was let go that has another place.
pub fn unfolds(doc: &mut Document, among: NodeId) -> Option<f32> {
    let up = doc.take_state::<Up>(among)?;
    for node in up.off.into_keys().filter(|it| doc.contains(*it)).collect::<Vec<_>>() {
        painted(doc, node, "");
        glide::rests(doc, node);
        // Until it has arrived it stays over the others.
        doc.after_for(node, SLIDES, move |doc| doc.remove_class(node, HELD));
    }
    up.let_go
}

fn corner(r: Rect) -> Vec2 {
    Vec2::new(r.x, r.y)
}

fn middle(r: Rect) -> Vec2 {
    Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
}

impl Sorts {
    /// `node` is one of them. Nothing when it has no other place.
    pub fn new(doc: &Document, node: NodeId, puts: Puts) -> Option<Self> {
        Some(Self { among: doc.parent(node)?, name: name_of(doc, node)?, puts, folds: None })
    }

    /// The same for the heads of a list, which folds for it.
    pub fn heads(doc: &Document, node: NodeId, puts: Puts, folds: Folds) -> Option<Self> {
        Some(Self { among: doc.closest(node, ".scrolls")?, name: name_of(doc, node)?, puts, folds: Some(folds) })
    }

    /// It is really taken.
    pub fn begins(&self, doc: &mut Document) {
        if let Some(folds) = self.folds {
            let name = self.name.clone();
            soon(doc, move |n| folds(n, Some(&name)));
        }
    }

    pub fn among(&self) -> NodeId {
        self.among
    }

    /// It is not folded yet, so nobody knows where it is.
    pub fn waits(&self, doc: &Document) -> bool {
        self.folds.is_some() && doc.is_attached(self.among) && !is_folded(doc, self.among)
    }

    /// The hand is there, and took it so far from its corner. False when it is gone meanwhile. `again` is for a page that went
    /// on under a hand that holds still.
    pub fn over(&self, doc: &mut Document, at: Vec2, inside: Vec2, again: fn(&mut Document)) -> bool {
        let among = self.among;
        if !doc.is_attached(among) {
            return false;
        }
        if self.waits(doc) {
            return true;
        }
        let r = doc.rect(among).raw();
        let (all, zoom, calm) = (places(doc, among), doc.current_zoom(among), doc.reduced_motion);
        let Some(held) = all.iter().position(|it| it.1 == self.name) else { return false };
        let mut up = doc.take_state::<Up>(among).unwrap_or_default();
        let down = doc.node(among).scroll;
        let mut lies = at - corner(r) + down - inside;
        let (first, last) = (all[0].2, all[all.len() - 1].2);
        if self.folds.is_some() {
            // Under the hand also where no other one is, as far as one sees.
            let over = doc.query_all_in(among, OVER).unwrap_or_default().pop();
            let ends = over.map_or(0.0, |it| doc.offset_in(it, among).y + doc.box_size(it).h);
            let top = down.y.max(ends);
            lies = Vec2::new(all[held].2.x, lies.y.clamp(top, top.max(down.y + r.h - last.h)));
        }
        let was_along = up.along;
        if self.folds.is_some() {
            // Nothing is empty between the hand and the others: it is never further than the first or the last place.
            up.along = up.along.clamp(lies.y - last.y, lies.y - first.y);
        }
        let (along, more) = (Vec2::new(0.0, up.along), Vec2::new(0.0, up.along - was_along));
        let its = middle(all[held].2) + lies - corner(all[held].2);
        let far = |it: &(NodeId, String, Rect)| (middle(it.2) + along - its).length();
        up.to = (0..all.len()).min_by(|a, b| far(&all[*a]).total_cmp(&far(&all[*b]))).unwrap_or(held);
        for (n, (node, _, place)) in all.iter().enumerate() {
            let stands = match n {
                _ if n == held => lies,
                _ if n > held && n <= up.to => corner(all[n - 1].2) + along,
                _ if n < held && n >= up.to => corner(all[n + 1].2) + along,
                _ => corner(*place) + along,
            };
            let (now, was) = (stands - corner(*place), up.off.get(node).copied().unwrap_or(Vec2::ZERO));
            if now == was && up.off.contains_key(node) {
                continue;
            }
            painted(doc, *node, &format!("transform: translate({}px, {}px)", now.x / zoom, now.y / zoom));
            // With the hand they go as it does. Only into another place they glide.
            let by = was + more - now;
            if n != held && by.length() > 0.5 && !calm {
                glide::goes(doc, *node, by, SLIDES);
            }
            up.off.insert(*node, now);
        }
        if more != Vec2::ZERO {
            for node in doc.query_all_in(among, ALONG).unwrap_or_default() {
                painted(doc, node, &format!("transform: translate(0, {}px)", along.y / zoom));
                up.off.insert(node, along);
            }
        }
        doc.add_class(all[held].0, HELD);
        if self.folds.is_some() {
            doc.add_class(all[held].0, BARE);
        }
        if let Some(page) = doc.closest(among, ".scrolls") {
            let r = doc.rect(page).raw();
            let speed = edge_speed(at.y, r.y, r.h, zoom, END.0, END.1);
            // Behind the last one there is nothing to come to.
            let ended = if speed < 0.0 {
                first.y + up.along.max(0.0) >= down.y
            } else {
                last.y + up.along.min(0.0) + last.h * 2.0 <= down.y + r.h
            };
            let speed = if self.folds.is_some() && ended { 0.0 } else { speed };
            up.scroll.update(doc, page, speed, move |doc| {
                let speed = doc.state_mut::<Up>(among).map(|it| it.scroll.tick());
                if speed.is_some_and(|speed| scroll_axis(doc, page, speed, Axis::Vertical)) {
                    again(doc);
                }
            });
        }
        doc.set_state(among, up);
        true
    }

    /// It was let go: it stays there. Or all are where they were.
    pub fn ends(self, doc: &mut Document, lands: bool) {
        let Self { among, name, puts, folds } = self;
        let Some(mut up) = doc.take_state::<Up>(among) else {
            return folds.into_iter().for_each(|folds| hand(doc, move |n| folds(n, None)));
        };
        up.scroll.stop(doc);
        let all = places(doc, among);
        let seen: HashMap<_, _> = all
            .iter()
            .map(|(node, name, r)| (name.clone(), corner(*r) + up.off.get(node).copied().unwrap_or(Vec2::ZERO)))
            .collect();
        let was = all.iter().position(|it| it.1 == name);
        let others: Vec<_> = all.iter().map(|it| &it.1).filter(|it| **it != name).collect();
        let before = others.get(up.to).map(|it| (*it).clone());
        let goes = lands && was.is_some_and(|was| was != up.to);
        if let Some(folds) = folds {
            let top = doc.rect(among).raw().y - doc.node(among).scroll.y;
            up.let_go = seen.get(&name).filter(|_| goes).map(|it| it.y + top);
            // One goes on seeing them there until all is open again.
            doc.set_state(among, up);
            return hand(doc, move |n| {
                if goes {
                    puts(n, &name, before.as_deref());
                }
                folds(n, None);
            });
        }
        hand(doc, move |n| {
            if goes {
                puts(n, &name, before.as_deref());
            }
            // Drawn in their order now, each goes from where one saw it to where it stands.
            n.later(move |doc, _| rests(doc, among, &seen, &name));
        });
    }
}

/// Where each stood before keys put one of them elsewhere. Several of those can come between two pictures.
struct Stood(HashMap<String, Vec2>);

/// A key is about to put one of them elsewhere. `glides` lets them glide there once they are drawn.
pub fn by_key(doc: &mut Document, node: NodeId) {
    let named = doc.parent(node).filter(|_| name_of(doc, node).is_some());
    let Some(among) = named.filter(|it| doc.state::<Stood>(*it).is_none()) else { return };
    let all = places(doc, among).into_iter().map(|(_, name, r)| (name, corner(r))).collect();
    doc.set_state(among, Stood(all));
}

/// This one was put elsewhere, and is over those that it goes by.
pub fn glides(doc: &mut Document, node: NodeId) {
    let Some(among) = doc.parent(node) else { return };
    let (Some(Stood(seen)), Some(name)) = (doc.take_state::<Stood>(among), name_of(doc, node)) else { return };
    if !doc.reduced_motion {
        doc.add_class(node, HELD);
    }
    rests(doc, among, &seen, &name);
}

fn rests(doc: &mut Document, among: NodeId, seen: &HashMap<String, Vec2>, held: &str) {
    if !doc.is_attached(among) {
        return;
    }
    let root = doc.root();
    // Their new order is laid out before anybody asks where they stand.
    doc.rect(root);
    for (node, name, r) in places(doc, among) {
        painted(doc, node, "");
        let by = seen.get(&name).map_or(Vec2::ZERO, |it| *it - corner(r));
        if by != Vec2::ZERO && !doc.reduced_motion {
            glide::goes(doc, node, by, SLIDES);
        }
        if name == held {
            // Until it has arrived it stays over the others.
            doc.after_for(node, SLIDES, move |doc| {
                // Put elsewhere once more meanwhile, it is still on its way.
                if glide::off(doc, node).length() < 1.0 {
                    doc.remove_class(node, HELD);
                }
            });
        }
    }
}
