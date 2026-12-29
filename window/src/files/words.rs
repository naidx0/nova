//! A Markdown file, set for reading: one column, the pictures that lie beside the file, and its headings at the side.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use nova_desk::words as says;
use nova_model::ThingId;
use nova_model::files::{plain, within};
use stencil_markdown::{Options, chunk_iter, definitions, parse};
use stencil_markdown_view::{Answer, MarkdownHandle, Picture};
use stencil_ui::gfx::Size;
use stencil_ui::{Document, NodeId, ScrollBlock, Tag, ui};

use super::read::{Drawn, Got, SIDE, Seen};
use super::{Files, Place, body_id, fine, folders, lies_in, path, says_all};
use crate::all;
use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{item, press, soon};
use crate::start::Icon;
use crate::talk::{links, rows};

/// From so many headings on they stand at the side.
const HEADINGS: usize = 6;

/// So much of a file is set for one picture, in bytes: the first one is there at once, however long the file is.
const PART: usize = 16 * 1024;

/// The pictures it names. Nova reads none from the net for a file.
type Pictures = Rc<RefCell<HashMap<String, Picture>>>;

pub struct Words {
    thing: ThingId,
    at: NodeId,
    scroll: NodeId,
    view: MarkdownHandle,
    round: u64,
    /// So far it is set, and what is after that comes with the next pictures.
    set: usize,
    /// It has enough headings for a list.
    many: bool,
    /// The list of its headings, and where each of them leads.
    list: NodeId,
    headings: Rc<RefCell<Vec<(NodeId, String)>>>,
    pictures: Pictures,
    /// The place one was at is to be found again.
    back: bool,
    /// The heading one reads under.
    under: Option<usize>,
}

/// Pictures that were decoded for a file, until its pane takes them.
#[derive(Default)]
struct Came(Vec<(ThingId, String, Result<Seen, String>)>);

impl Words {
    pub fn new(doc: &mut Document, at: NodeId, thing: ThingId) -> Self {
        let [mut scroll, mut column, mut list] = [NodeId::default(); 3];
        let headings = Rc::<RefCell<Vec<(NodeId, String)>>>::default();
        let (menu, id) = (Rc::clone(&headings), format!("headings-{thing}"));
        let at = ui!(retain doc, at =>
            <div class="file-words">
                <div ref={&mut scroll} id={body_id(thing)} class="file-scroll scrolls soft-end" role="document" tabindex="0">
                    <div ref={&mut column} class="answer file-column reads"></div>
                </div>
                <nav ref={&mut list} class="file-headings scrolls" aria-label="Headings"></nav>
                <button id={id.clone()} class="icon file-headings-button" title="Headings" aria-label="Headings" aria-haspopup="menu" on:click={press(move |n| {
                    let one = |(node, text): &(NodeId, String)| { let node = *node; item(Icon::List, text, move |n| to(n, node)) };
                    let all = menu.borrow().iter().map(one).collect();
                    n.menu(Under::Node(id.clone()), "Headings", all);
                })}><i:list/></button>
            </div>
        );
        links::listen(doc, scroll, thing);
        all::reads(doc, scroll, move |n| says_all(n, thing));
        let pictures = Pictures::default();
        let known = pictures.clone();
        let of = move |doc: &mut Document, name: &str| {
            let asks = || {
                let name = name.to_owned();
                soon(doc, move |n| ask(n, thing, name));
                Picture::Loading { size: None }
            };
            Answer::from(known.borrow_mut().entry(name.to_owned()).or_insert_with(asks).clone())
        };
        let view = rows::view().on_image(of).mount(doc, column);
        Self {
            thing,
            at,
            scroll,
            view,
            round: 0,
            set: 0,
            many: false,
            list,
            headings,
            pictures,
            back: true,
            under: None,
        }
    }

    /// The next part of it. What only says where links lead draws nothing, and that was known before the first part.
    fn more(&mut self, doc: &mut Document, text: &str) {
        // Show the top before building hundreds of headings below it.
        let limit = if self.view.sections().is_empty() { 2 * 1024 } else { PART };
        let (mut part, rest) = (String::new(), &text[self.set..]);
        for piece in chunk_iter(rest).map(|it| &rest[it]) {
            self.set += piece.len();
            if !piece.starts_with('[') || !parse(piece, &Options::default()).blocks.is_empty() {
                part.push_str(piece);
            }
            if part.len() >= limit {
                break;
            }
        }
        // What stood at the end may be set again.
        let was: Vec<_> = self.view.sections().iter().map(|it| it.1).collect();
        self.view.append(doc, &says::numbers(&says::drives(&part)));
        let from = was.iter().zip(self.view.sections()).take_while(|(was, is)| **was == is.1).count();
        rows::sets(doc, &self.view, from, None);
        let mut all = self.headings.borrow_mut();
        let same = all.iter().zip(&self.view.headings).take_while(|(was, is)| was.0 == is.1).count();
        all.truncate(same);
        self.under = self.under.filter(|at| *at < same);
        while let Some(it) = doc.children(self.list).get(same).copied() {
            doc.remove(it);
        }
        for (_, node) in &self.view.headings[same..] {
            let (node, text) = (*node, doc.text_content(*node));
            let (line, deep) = (doc.create(Tag::Button), !matches!(doc.node(node).tag(), Some(Tag::H1 | Tag::H2)));
            doc.append(self.list, line);
            ui!(patch doc, line =>
                <button class="row file-heading" class:file-h3={deep} title={&text} on:click={press(move |n| to(n, node))}>
                    <span class="fades">{&text}</span>
                </button>
            );
            all.push((node, text));
        }
        doc.toggle_class(self.at, "file-has-side", self.many || all.len() >= HEADINGS);
    }

    /// A part and the one after it, because the same few words can stand in many places.
    fn passage(&self, at: usize) -> &str {
        let all = self.view.sections();
        &self.view.source()[all[at].0.start..all.get(at + 1).unwrap_or(&all[at]).0.end]
    }

    /// What one read stays where it was, also when something was written above it. How high a part is that nobody has seen
    /// yet is only known when it comes near, so this goes on until nothing moves any more: then it is true.
    fn goes_back(&self, doc: &mut Document, place: &Place) -> bool {
        let all = self.view.sections();
        let same = (0..all.len()).filter(|at| place.text.starts_with(&self.view.source()[all[*at].0.clone()]));
        let at = same.min_by_key(|at| (self.passage(*at) != place.text, at.abs_diff(place.at))).unwrap_or(place.at);
        let Some((_, node)) = all.get(at).or(all.last()).filter(|_| place.at > 0 || place.y < 0.0) else { return true };
        let (was, top) = (doc.node(self.scroll).scroll.y, doc.rect(self.scroll).raw().y);
        let stands = doc.rect(*node).raw().y - top;
        doc.set_scroll(self.scroll, 0.0, was + stands - place.y);
        (doc.node(self.scroll).scroll.y - was).abs() < 0.5
    }
}

/// What stands between two lines of `---` at the top is for programs, and one sees it as text. So far that goes.
fn facts(text: &str) -> usize {
    let Some(rest) = text.strip_prefix("---").filter(|it| it.starts_with(['\n', '\r'])) else { return 0 };
    let mut at = text.len() - rest.len();
    for (n, line) in rest.split_inclusive('\n').enumerate() {
        at += line.len();
        if n > 0 && line.trim_end() == "---" {
            return at;
        }
    }
    0
}

const OUTSIDE: &str = "This picture lies outside of the project.";
/// No picture stands wider than the words, in points.
const COLUMN: f32 = 780.0;

/// One that it names is read away from the window. When it is written again, all is read again.
fn ask(nova: &mut Nova, thing: ThingId, name: String) {
    let Some(folder) =
        path(nova, thing).filter(|_| nova.desk.is_here(thing)).and_then(|it| Some(it.parent()?.to_owned()))
    else {
        return;
    };
    let Some(file) = within(&folder, &plain(name.strip_prefix("file://").unwrap_or(&name))) else {
        return nova.my::<Came>().0.push((thing, name, Err(OUTSIDE.into())));
    };
    if let Some(mut also) = nova.see::<Files>().open.get(&thing).and_then(|it| it.also.lock().ok())
        && !also.contains(&file)
    {
        also.push(file.clone());
    }
    let (post, folders, wide) = (nova.post(), folders(nova, thing), COLUMN * fine(nova));
    std::thread::spawn(move || {
        let seen = reads(&folders, &file, wide);
        post.send(move |n| n.my::<Came>().0.push((thing, name, seen)));
    });
}

/// `wide`: so many dots its column has.
fn reads(folders: &[PathBuf], file: &Path, wide: f32) -> Result<Seen, String> {
    if !lies_in(folders, file) {
        return Err(OUTSIDE.into());
    }
    Ok(Seen::read(file, SIDE / 2)?.fitting([wide, f32::MAX]))
}

/// The graphics card keeps a picture for as long as the pane is open, also one that nothing shows any more.
fn lets_go(doc: &mut Document, all: &Pictures) {
    for (_, it) in all.borrow_mut().drain() {
        if let Picture::Ready { key, .. } = it {
            doc.remove_image(key);
        }
    }
}

fn to(nova: &mut Nova, heading: NodeId) {
    nova.later(move |doc, _| doc.scroll_into_view(heading, ScrollBlock::Start));
}

impl Area for Words {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let Some(open) = nova.see::<Files>().open.get(&self.thing) else { return };
        if let Some(Got::Words(text)) = &open.got {
            if self.round != open.round {
                // What it shows stays until the new one is there.
                lets_go(doc, &self.pictures);
                (self.round, self.set, self.back) = (open.round, facts(text), true);
                self.view.set_definitions(Rc::new(definitions(text)));
                self.view.set_source(doc, "");
                // Its column does not move when the sixth one comes.
                let heading = |it: &Range<usize>| text[it.clone()].starts_with('#');
                self.many = chunk_iter(text).filter(heading).nth(HEADINGS - 1).is_some();
            }
            // As far as one was, or is led to. The rest comes with `beat`, the first part before this picture.
            let (goes, place) = (open.goes.as_deref().map(|it| it.trim_start_matches("h-")), open.place.borrow());
            let there = |it: &Self| {
                let all = it.view.sections().len();
                (!it.back || place.at == 0 || all > place.at + 1 && (0..all).any(|at| it.passage(at) == place.text))
                    && goes.is_none_or(|goes| it.view.headings.iter().any(|it| it.0 == goes))
            };
            while self.set < text.len() && !there(self) {
                self.more(doc, text);
            }
        }
        if news.own::<Came>() {
            let mut some = false;
            for (_, name, seen) in nova.see::<Came>().0.iter().filter(|it| it.0 == self.thing) {
                let it = match seen {
                    Ok(Seen { is: Drawn::Lines(svg), .. }) => Picture::Vector { svg: svg.clone() },
                    Ok(Seen { is: Drawn::Dots(it), .. }) => {
                        let size = Size::new(it.width as f32, it.height as f32);
                        Picture::Ready { key: doc.add_mipmapped_image_for(self.at, (**it).clone()), size }
                    }
                    Err(_) => Picture::Missing,
                };
                self.pictures.borrow_mut().insert(name.clone(), it);
                some = true;
            }
            if some {
                self.view.refresh_images(doc);
                let thing = self.thing;
                soon(doc, move |n| n.my::<Came>().0.retain(|it| it.0 != thing));
            }
        }
        if let Some(goes) = &open.goes {
            let goes = goes.trim_start_matches("h-");
            if let Some((_, node)) = self.view.headings.iter().find(|it| it.0 == goes) {
                doc.scroll_into_view(*node, ScrollBlock::Start);
            }
            let thing = self.thing;
            soon(doc, move |n| n.my::<Files>().open.entry(thing).or_default().goes = None);
        }
    }

    /// What is not set yet comes a part at a time, so that no picture waits for it.
    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        let open = nova.see::<Files>().open.get(&self.thing)?;
        let Some(Got::Words(text)) = open.got.as_ref().filter(|_| self.round == open.round) else { return None };
        if self.set >= text.len() {
            return None;
        }
        self.more(doc, text);
        Some(nova.clock)
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        let Some(open) = nova.see::<Files>().open.get(&self.thing) else { return };
        let mut place = open.place.borrow_mut();
        if self.back {
            self.back = !self.goes_back(doc, &place);
        }
        let top = doc.rect(self.scroll).raw().y;
        if !self.back {
            let all = self.view.sections();
            let at = all.partition_point(|(_, node)| {
                let r = doc.rect(*node).raw();
                r.y + r.h <= top
            });
            if let Some((_, node)) = all.get(at) {
                let text = self.passage(at);
                if place.text != text {
                    place.text = text.into();
                }
                (place.at, place.y) = (at, doc.rect(*node).raw().y - top);
            }
        }
        let headings = &self.view.headings;
        let gone = headings.partition_point(|(_, node)| doc.rect(*node).raw().y < top + 60.0 * nova.larger());
        let under = (!headings.is_empty()).then(|| gone.saturating_sub(1));
        if under != self.under {
            let all = [self.under, under].map(|it| it.and_then(|at| doc.children(self.list).get(at).copied()));
            all.into_iter().zip([false, true]).for_each(|(it, on)| _ = it.map(|it| doc.toggle_class(it, "on", on)));
            self.under = under;
        }
    }
}

#[cfg(test)]
#[test]
fn the_pictures_of_a_report_go_when_it_is_written_again() {
    use stencil_ui::gfx::{ImageData, ImageFormat};
    let mut s = crate::tests::Screen::new();
    let at = s.one(".pane");
    let dots = ImageData { width: 1, height: 1, format: ImageFormat::Rgba8Premul, bytes: vec![255; 4] };
    let key = s.window.ui.add_mipmapped_image_for(at, dots);
    let all = Pictures::default();
    all.borrow_mut().insert("chart.png".into(), Picture::Ready { key, size: Size::new(1.0, 1.0) });
    lets_go(&mut s.window.ui, &all);
    assert!(all.borrow().is_empty() && !s.window.ui.release_image_for(at, key), "it is still on the graphics card");
}

#[cfg(test)]
#[test]
fn a_picture_in_a_report_has_as_many_dots_as_its_column() {
    let all = tempfile::tempdir().unwrap();
    let folder = nova_model::files::real(all.path()).unwrap();
    let dot = stencil_ui::color::Rgba8([9, 90, 9, 255]);
    let dots = |name: &str, wide: u32, high: u32| {
        let file = folder.join(name);
        stencil_image::write_png(&file, wide, high, &vec![dot; (wide * high) as usize]).unwrap();
        let Drawn::Dots(it) = reads(std::slice::from_ref(&folder), &file, 1_560.0).unwrap().is else {
            panic!("{name}")
        };
        [it.width, it.height]
    };
    assert_eq!([dots("wide.png", 3_120, 1_000), dots("small.png", 700, 900)], [[1_560, 500], [700, 900]]);
}
