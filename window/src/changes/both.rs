//! What one sees of it, before and now: one over the other, with a line to pull. Of the files that changed, and of a page of
//! this computer that stood open beside the talk while the agent worked.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use nova_desk::View;
use nova_model::changes::{AskChanges, Became, FileChange, Look};
use nova_model::files::{FileKind, file_url, local};
use nova_model::{Kind, ThingId};
use stencil_image::PremulBitmap;
use stencil_ui::color::Rgba8;
use stencil_ui::gfx::{ImageData, Rect, Size, Vec2};
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::view::name_of;
use super::{Changes, Pane, ask};
use crate::files::{Drawn, Got, Seen, Stage, sized};
use crate::nova::Nova;
use crate::pages;
use crate::press::{along, hand, taken};
use crate::rove::several;
use crate::start::Icon;
use crate::talk::rows;

/// So many files are pictured, and so high is the room for one.
const MOST: usize = 4;
const HIGH: f32 = 210.0;
/// The picture of the page beside the talk, among those of the files.
const PAGE: &str = "Current page";

/// Names, and where each lies as it was and as it is.
type Places = VecDeque<(String, [String; 2])>;

/// One thing as it was and as it is now.
pub struct Both {
    name: String,
    sides: [Got; 2],
    /// Where the two pictures are different.
    place: Rect,
}

#[derive(Default)]
pub struct Boths {
    /// Of which look they are, or will be.
    of: String,
    waits: bool,
    all: Vec<Both>,
    on: usize,
    /// So much of it is as it was, from the left. Before it is pulled it stands on what is different.
    line: Option<f32>,
}

impl Boths {
    pub fn shows(&self) -> bool {
        self.waits || !self.all.is_empty()
    }
}

/// Files that one sees and does not only read.
fn files(look: &Look) -> Vec<u32> {
    let seen = |it: &FileChange| match FileKind::of(&it.path) {
        FileKind::Page | FileKind::Picture | FileKind::Solid => true,
        // The words beside a lot of code are not what one looks for first.
        FileKind::Markdown => 3 * (it.added + it.removed) >= look.added + look.removed,
        _ => false,
    };
    let all = (0..).zip(&look.files).filter(|(_, it)| it.became == Became::Changed && seen(it));
    all.map(|it| it.0).take(MOST).collect()
}

/// Another look is there: how it was is asked of the engine. Only of this computer, where the window can read it.
pub fn begin(nova: &mut Nova, thing: ThingId) {
    let here = nova.desk.is_here(thing);
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) else { return };
    let Some(look) = pane.look.clone().filter(|look| look.id != pane.both.of) else { return };
    let files = if here { files(&look) } else { vec![] };
    (pane.both.of, pane.both.waits) = (look.id.clone(), true);
    if files.is_empty() {
        return got(nova, thing, look.id.clone(), files, vec![]);
    }
    pane.pictured += 1;
    pane.lay_out();
    ask(nova, thing, AskChanges::Both { look: look.id.clone(), files });
}

/// Where they lie, and with them the page that was open beside the talk.
pub fn got(nova: &mut Nova, thing: ThingId, id: String, files: Vec<u32>, lie: Vec<Option<[String; 2]>>) {
    let shot = [0, 1].map(|side| place(nova, thing, side));
    let here = nova.desk.is_here(thing);
    let Some(look) = nova.see::<Changes>().panes.get(&thing).and_then(|it| it.look.as_ref()).filter(|it| it.id == id)
    else {
        return;
    };
    let page = (here && look.last && shot.iter().all(|it| it.exists()))
        .then(|| (PAGE.to_owned(), shot.map(|it| it.to_string_lossy().into_owned())));
    let name = |at: u32| name_of(&look.files[at as usize].path).1.to_owned();
    let all = page.into_iter().chain(files.into_iter().zip(lie).filter_map(|(at, it)| Some((name(at), it?)))).collect();
    came(nova, thing, id, all, vec![]);
}

/// Each becomes a picture, one after the other: the engine of the pages has only so much room.
fn came(nova: &mut Nova, thing: ThingId, look: String, mut all: Places, mut made: Vec<Both>) {
    let next = all.pop_front();
    let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing).filter(|it| it.both.of == look) else { return };
    let Some((name, places)) = next else {
        pane.both = Boths { of: look, all: made, ..Boths::default() };
        pane.pictured += 1;
        return pane.lay_out();
    };
    let done = move |n: &mut Nova, both: Option<Both>| {
        made.extend(both);
        came(n, thing, look, all, made);
    };
    if FileKind::of(&places[0]) == FileKind::Page {
        let [was, is] = places.map(|it| file_url(&it));
        return pages::small(nova, &was, move |n, was| {
            pages::small(n, &is, move |n, is| {
                let sides = was.zip(is).map(|(was, is)| [was, is].map(|it| Got::Picture(Seen::dots(it))));
                done(n, sides.and_then(|it| compared(name, it)));
            });
        });
    }
    let (post, data) = (nova.post(), nova.data.clone());
    std::thread::spawn(move || {
        let both = read(places.map(PathBuf::from), &data).and_then(|it| compared(name, it));
        post.send(move |n| done(n, both));
    });
}

fn read(places: [PathBuf; 2], data: &Path) -> Option<[Got; 2]> {
    let [was, is] = [0, 1].map(|side| std::fs::read_to_string(&places[side]).unwrap_or_default());
    if !was.is_empty() && was.split_whitespace().eq(is.split_whitespace()) {
        return None;
    }
    if FileKind::of(&places[0].to_string_lossy()) != FileKind::Markdown {
        let [was, is] = places.map(|it| sized(&it, data, [560.0, HIGH]));
        return was.zip(is).map(Into::into);
    }
    // From the part in which the first word is another one.
    let same = was.lines().zip(is.lines()).take_while(|(a, b)| a == b).count();
    let from =
        was.lines().take(same).collect::<Vec<_>>().iter().rposition(|it| it.trim().is_empty()).map_or(0, |at| at + 1);
    Some([was, is].map(|it| Got::Words(it.lines().skip(from).take(40).collect::<Vec<_>>().join("\n").into())))
}

/// Nothing when nobody would see a difference.
fn compared(name: String, sides: [Got; 2]) -> Option<Both> {
    let mut place = Rect::default();
    if let [Got::Picture(was), Got::Picture(is)] = &sides {
        place = Rect::new(0.0, 0.0, is.size.w, is.size.h);
        if let (Drawn::Dots(a), Drawn::Dots(b)) = (&was.is, &is.is) {
            let by = is.size.w / b.width.max(1) as f32;
            let it = differs(a, b)?;
            place = Rect::new(it.x * by, it.y * by, it.w * by, it.h * by);
        }
    }
    Some(Both { name, sides, place })
}

/// Where two pictures are not the same. Of several places it is the one where most is: on a page something may move by
/// itself. A few dots, or a little of each, are how they were drawn.
fn differs(a: &ImageData, b: &ImageData) -> Option<Rect> {
    const CELL: usize = 16;
    let (wide, high) = (b.width as usize, b.height as usize);
    if (a.width, a.height) != (b.width, b.height) {
        return Some(Rect::new(0.0, 0.0, wide as f32, high as f32));
    }
    let (across, down) = (wide.div_ceil(CELL), high.div_ceil(CELL));
    let mut cells = vec![0; across * down];
    for (i, (a, b)) in a.bytes.as_chunks::<4>().0.iter().zip(b.bytes.as_chunks::<4>().0).enumerate() {
        if a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 24) {
            cells[i / wide / CELL * across + i % wide / CELL] += 1;
        }
    }
    let (mut most, mut place) = (0, [0; 4]);
    for first in 0..cells.len() {
        let (mut count, mut its, mut next) = (0, [across, down, 0, 0], vec![first]);
        while let Some(at) = next.pop() {
            let (here, x, y) = (std::mem::take(&mut cells[at]), at % across, at / across);
            if here > 0 {
                count += here;
                its = [its[0].min(x), its[1].min(y), its[2].max(x + 1), its[3].max(y + 1)];
                // The next line of a text is not far from this one.
                let near = |at: usize, end: usize| at.saturating_sub(2)..(at + 3).min(end);
                next.extend(near(y, down).flat_map(|y| near(x, across).map(move |x| y * across + x)));
            }
        }
        if count > most {
            (most, place) = (count, its);
        }
    }
    let [x, y, right, foot] = place.map(|it| (it * CELL) as f32);
    (most * 20_000 > wide * high).then(|| Rect::new(x, y, right.min(wide as f32) - x, foot.min(high as f32) - y))
}

/// How near one looks, how far the picture is pulled for that, and where in the room the line stands: on what is different,
/// a third of it before and the rest now, so that new words in its middle can be read. It is in the middle of the room if the
/// picture has more on all sides, and as large as it can be. A drawing has no dots that one would see then.
fn nearer(seen: &Seen, place: Rect, room: Size) -> (f32, Vec2, Vec2) {
    let size = seen.size;
    let whole = (room.w / size.w.max(1.0)).min(room.h / size.h.max(1.0));
    let most = if matches!(seen.is, Drawn::Lines(_)) { (whole * 0.7).max(1.0) } else { 1.0 };
    let whole = whole.min(1.0);
    let fits = |room: f32, all: f32, part: f32| room / (part * 1.15).min(all).max(1.0);
    let by = fits(room.w, size.w, place.w).min(fits(room.h, size.h, place.h)).clamp(whole, most.max(whole));
    let off = Vec2::new(size.w / 2.0 - place.x - place.w / 2.0, size.h / 2.0 - place.y - place.h / 2.0) * by;
    // No edge comes further in than the edge of the room.
    let at = |off: f32, all: f32, room: f32| {
        let most = ((all * by - room) / 2.0).max(0.0);
        0.5 + (off.clamp(-most, most) - off) / room.max(1.0)
    };
    (
        by / whole,
        off,
        Vec2::new(at(off.x, size.w, room.w) - place.w * by / 6.0 / room.w.max(1.0), at(off.y, size.h, room.h)),
    )
}

/// Where the picture of the page beside a talk lies: as an agent began, and as it ended.
fn place(nova: &Nova, thing: ThingId, side: usize) -> PathBuf {
    nova.data.join("previews/both").join(format!("{thing}-{side}.png"))
}

/// Before each picture of the window: an agent begins or ends, and a page of this computer is open beside its talk.
pub fn watch(nova: &mut Nova) {
    let (works, runs) = (&nova.see::<Changes>().works, nova.desk.running());
    let begun: Vec<_> = runs.iter().filter(|it| !works.contains_key(it)).copied().collect();
    let over: Vec<_> = works.iter().filter(|it| !runs.contains(it.0)).map(|(thing, at)| (*thing, at.clone())).collect();
    for thing in begun {
        let beside = nova.desk.tab().filter(|_| nova.desk.is_here(thing)).map(|tab| tab.panes()).unwrap_or_default();
        let page = |view: View| match &nova.desk.thing(view.thing()?)?.kind {
            Kind::Page { url, .. } => local(url),
            _ => None,
        };
        let at = beside
            .iter()
            .any(|it| it.view == View::Thing(thing))
            .then(|| beside.iter().find_map(|it| page(it.view)))
            .flatten();
        nova.my::<Changes>().works.insert(thing, at.clone());
        for side in [0, 1] {
            let _ = std::fs::remove_file(place(nova, thing, side));
        }
        shoot(nova, thing, at, 0);
    }
    for (thing, at) in over {
        nova.my::<Changes>().works.remove(&thing);
        shoot(nova, thing, at, 1);
    }
}

fn shoot(nova: &mut Nova, thing: ThingId, at: Option<String>, side: usize) {
    let Some(at) = at else { return };
    let to = place(nova, thing, side);
    pages::small(nova, &at, move |n, seen| {
        let Some(dots) = seen else { return };
        let post = n.post();
        std::thread::spawn(move || {
            let PremulBitmap { width, height, pixels } = dots;
            let all: Vec<_> = pixels.into_iter().map(|it| Rgba8(it.0)).collect();
            let _ = to.parent().map(std::fs::create_dir_all);
            let _ = stencil_image::write_png(&to, width, height, &all);
            // What is shown was asked for before this one was there.
            post.send(move |n| {
                if let Some(pane) = n.my::<Changes>().panes.get_mut(&thing).filter(|_| side == 1) {
                    pane.both.of.clear();
                    begin(n, thing);
                }
            });
        });
    });
}

pub fn draw(doc: &mut Document, at: NodeId, pane: &Pane, thing: ThingId) -> NodeId {
    let it = &pane.both;
    let one = it.all.get(it.on);
    let key = format!("{} {}", it.of, one.map_or("", |it| &it.name));
    let room = Size::new(pane.room, HIGH);
    let reads = one.is_some_and(|it| matches!(it.sides[0], Got::Words(_)));
    let different = one.map_or(Vec2::ZERO, |one| {
        if let Got::Picture(is) = &one.sides[1] { nearer(is, one.place, room).2 } else { Vec2::ZERO }
    });
    let line = it.line.unwrap_or(different.x);
    let part = (line * 100.0).round();
    let layers = |doc: &mut Document, at: NodeId| {
        ui!(retain doc, at => <div class="ch-layers">for (one, side) in one.iter().flat_map(|one| [(one, 0), (one, 1)]), key = format!("{key} {side}") {
            <div class="ch-layer" class:is={side == 1}>{|doc: &mut Document, at| fill(doc, at, one, side, room)}</div>
        }</div>)
    };
    let pull =
        move |doc: &mut Document, ev: &mut Event| along(doc, ev, move |n, to| with(n, thing, |it| it.line = Some(to)));
    ui!(retain doc, at =>
        <div class="ch-both">
            // Two texts are read beside each other: a line in the middle of one would cut its words.
            if reads { <div class="ch-stage ch-reads">{|doc: &mut Document, at| layers(doc, at)}<span class="ch-when">"Before"</span><span class="ch-when is">"After"</span></div> } else {
                <div id={format!("changes-both-{thing}")} class="ch-stage" class:ch-above={different.y > 0.6} role="slider" tabindex="0" aria-label="Before and after"
                    aria-valuemin="0" aria-valuemax="100" aria-valuenow={part.to_string()} aria-valuetext={format!("{part}% before")} style:--at={line}
                    on:pointerdown={move |doc: &mut Document, ev: &mut Event| pull(doc, ev)}
                    on:pointermove={move |doc: &mut Document, ev: &mut Event| pull(doc, ev)}
                    on:lostpointercapture={move |doc: &mut Document, ev: &mut Event| pull(doc, ev)}
                    on:keydown={move |doc: &mut Document, ev: &mut Event| if let Some(Key::Left | Key::Right) = ev.key {
                        let by = if ev.key == Some(Key::Left) { -0.05 } else { 0.05 };
                        taken(ev);
                        hand(doc, move |n| with(n, thing, |it| it.line = Some((line + by).clamp(0.0, 1.0))));
                    }}>
                    {|doc: &mut Document, at| layers(doc, at)}
                    if one.is_some() {
                        <span class="ch-cut"><b><i:{Icon::Sides}/></b></span>
                        <span class="ch-when" class:gone={line < 0.14}>"Before"</span>
                        <span class="ch-when is" class:gone={line > 0.86}>"After"</span>
                    }
                </div>
            }
            if it.all.len() > 1 { {|doc: &mut Document, at| several(doc, at, "Choose image", "several ch-which",
                it.all.iter().enumerate().map(|(i, one)| (format!("which-{thing}-{i}"), one.name.clone(), i)), it.on, move |n, i| with(n, thing, |it| (it.on, it.line) = (i, None)))} }
        </div>
    )
}

fn fill(doc: &mut Document, at: NodeId, one: &Both, side: usize, room: Size) -> NodeId {
    let there = doc.children(at).first().copied();
    match &one.sides[side] {
        Got::Picture(seen) => {
            let shot = there.unwrap_or_else(|| {
                let shot = ui!(retain doc, at => <span class="ch-shot" class:light={seen.on_light}></span>);
                let stage = Stage::new(doc, shot, seen, 1.0);
                doc.set_painted(shot, stage);
                shot
            });
            // In another room it has another place.
            let (near, pulled, _) = nearer(seen, one.place, room);
            doc.update_painted(shot, |it: &mut Stage| (it.near, it.pulled) = (near, pulled));
            shot
        }
        _ if there.is_some() => there.unwrap_or(at),
        Got::Words(text) => {
            let page = ui!(retain doc, at => <span class="ch-paper answer"></span>);
            rows::page(doc, page, text);
            page
        }
        _ => ui!(retain doc, at => <span></span>),
    }
}

fn with(nova: &mut Nova, thing: ThingId, does: impl FnOnce(&mut Boths)) {
    if let Some(pane) = nova.my::<Changes>().panes.get_mut(&thing) {
        does(&mut pane.both);
        (pane.pictured, pane.turn) = (pane.pictured + 1, pane.turn + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stencil_ui::gfx::ImageFormat;

    fn dots(paint: impl Fn(usize, usize) -> u8) -> ImageData {
        let bytes = (0..100 * 50).flat_map(|i| [paint(i % 100, i / 100), 9, 9, 255]).collect();
        ImageData { width: 100, height: 50, format: ImageFormat::Rgba8Premul, bytes }
    }

    #[test]
    fn what_looks_the_same_is_not_shown_and_what_differs_is_found() {
        let was = dots(|_, _| 100);
        assert_eq!(
            differs(&was, &dots(|x, y| 100 + ((x + y) % 20) as u8)),
            None,
            "a little of each is only how it was drawn"
        );
        // Something small moves far away from what was changed.
        let is = dots(|x, y| if (20..30).contains(&x) && y == 40 || x > 95 && y < 2 { 200 } else { 100 });
        assert_eq!(differs(&was, &is), Some(Rect::new(16.0, 32.0, 16.0, 16.0)));
        let seen = |w, h| Seen {
            size: Size::new(w, h),
            ..Seen::dots(PremulBitmap { width: 1, height: 1, pixels: vec![Default::default()] })
        };
        let (page, room) = (seen(1000.0, 800.0), Size::new(500.0, 200.0));
        // It is as large as it can be and in the middle, and the line stands on it.
        let (near, pulled, line) = nearer(&page, Rect::new(400.0, 600.0, 200.0, 100.0), room);
        assert_eq!((near, pulled, (line.x * 1000.0).round(), line.y), (4.0, Vec2::new(0.0, -250.0), 433.0, 0.5));
        // At the edge of the page the line stands there too, and what is wide or high is there as a whole.
        let foot = nearer(&page, Rect::new(0.0, 700.0, 100.0, 100.0), room).2;
        assert!((foot.x - 0.067).abs() < 0.001 && (foot.y - 0.75).abs() < 0.001, "{foot:?}");
        assert_eq!(nearer(&page, Rect::new(0.0, 600.0, 1000.0, 100.0), room).0, 2.0);
        assert_eq!(nearer(&page, Rect::new(0.0, 0.0, 1000.0, 800.0), room).0, 1.0);
    }

    #[test]
    fn what_is_only_written_in_another_way_is_nothing_new() {
        let room = tempfile::tempdir().unwrap();
        let read = |end: &str, both: [&str; 2]| {
            let places = [0, 1].map(|side| room.path().join(format!("{side}.{end}")));
            places.iter().zip(both).for_each(|(place, text)| std::fs::write(place, text).unwrap());
            read(places, room.path())
        };
        assert!(read("svg", ["<svg  viewBox='0 0 9 9'/>", "<svg viewBox='0 0 9 9'/>\n"]).is_none());
        // A text is shown from the part on that is another one.
        let all = read("md", ["# One\n\nTwo\n\nThree\nfour\n", "# One\n\nTwo\n\nThree\nfive\n"]);
        let Some([Got::Words(was), Got::Words(is)]) = all else { panic!("no words") };
        assert_eq!((&*was, &*is), ("Three\nfour", "Three\nfive"));
    }
}
