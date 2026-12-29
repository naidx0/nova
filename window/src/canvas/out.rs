//! Out of a drawing: as a picture for another program, or as a file. And the menu of what one can do with what is chosen,
//! which looks as every other one here and shows no key that the window has for something else.

use std::path::PathBuf;
use std::time::Duration;

use nova_model::ThingId;
use stencil_canvas::doc::Doc;
use stencil_canvas::editor::{Command, MenuFacts};
use stencil_canvas::export::{self, ExportError};
use stencil_canvas::model::Id;
use stencil_canvas::view::{CanvasView, Export, ImageFormat, MenuCommand, menu_items};
use stencil_kit::{MenuData, MenuItem};
use stencil_ui::picture::Picture;
use stencil_ui::text::FontSystem;
use stencil_ui::{ClipboardData, Document};
use stencil_window::system::{FileFilter, SaveDialog};

use super::agent::Letters;
use super::{around, by_name, frames, list, names, sets, sight};
use crate::float::Under;
use crate::nova::Nova;
use crate::press::{Press, hand, press};

pub const COPIED: &str = "Copied as a picture.";
const NOTHING: &str = "No picture came of it.";

/// What is chosen, or all of it when nothing is.
pub const WAYS: [(&str, MenuCommand); 4] = [
    ("Copy as picture", MenuCommand::CopyAs(ImageFormat::Png)),
    ("Copy as SVG", MenuCommand::CopyAs(ImageFormat::Svg)),
    ("Save as PNG", MenuCommand::ExportAs(ImageFormat::Png)),
    ("Save as SVG", MenuCommand::ExportAs(ImageFormat::Svg)),
];

/// Everything that can be done with what is chosen.
pub fn menu(doc: &mut Document, thing: ThingId, under: Under, facts: &MenuFacts) {
    let mut all = lines(thing, menu_items(&MenuFacts { shapes: false, ..*facts }));
    if facts.shapes {
        all.push(MenuItem::separator());
        all.extend(ways(thing));
    }
    if facts.selected {
        all.push(MenuItem::separator());
        all.push(line(thing, "Put a frame around it", frames::surrounds));
        all.push(line(thing, "Save as a set", sets::saves));
    }
    all.push(MenuItem::separator());
    all.push(keys(thing));
    hand(doc, move |n| n.menu(under, "What is chosen", all));
}

pub fn keys(thing: ThingId) -> MenuItem {
    line(thing, "All keys", list::turns).keys("?")
}

/// A line of ours among those of the kit.
#[track_caller]
fn line(thing: ThingId, name: &str, does: impl Fn(&mut Document, &CanvasView) + 'static) -> MenuItem {
    let does: Press = super::bar::on(thing, move |doc, view| {
        does(doc, view);
        view.focus(doc);
    });
    MenuItem::new(name).on_click(move |doc| does.now(doc))
}

pub fn ways(thing: ThingId) -> impl Iterator<Item = MenuItem> {
    let ways = WAYS.into_iter().map(move |(name, command)| {
        let keys = if name == "Copy as picture" { crate::keys::here("Ctrl+Shift+C") } else { String::new() };
        does(thing, name, command).keys(&keys)
    });
    ways.chain([line(thing, "Print", move |doc, view| prints(doc, view, thing))])
}

/// As thick as the line of a frame can be, drawn by hand.
const LINE: f64 = 6.0;
/// So long a page that was printed lies there.
const PRINTED: Duration = Duration::from_secs(24 * 3600);

/// As a page of the browser, which has the printers and can make a PDF of it. Dark on white, whatever the window looks like.
fn prints(doc: &mut Document, view: &CanvasView, thing: ThingId) {
    let (frame, name) = {
        let it = view.editor();
        let frame = frames::chosen(&it);
        (frame.map(|frame| frames::called(it.doc(), &frame)), frame.and_then(|it| it.name))
    };
    let made = goes(doc, view, |all, ids, options, fonts| {
        // Half of the line of a frame lies outside of it, and its name stands over it.
        let frame = options.frame.map(|it| around(&[it, name.map_or(it, |name| all.bounds(name))]).unwrap_or(it));
        let frame = frame.map(|it| it.outset(LINE));
        export::svg(all, ids, false, &export::Options { background: false, frame, ..*options }, fonts)
    });
    hand(doc, move |n| {
        let Ok(svg) = made else { return n.tell("There is nothing to print.") };
        let name = named(n, thing, frame);
        let (post, page) = (n.post(), page(&name, &svg));
        std::thread::spawn(move || {
            let folder = std::env::temp_dir().join("nova-print");
            // The browser may still read the last ones.
            for old in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let age = old.metadata().and_then(|it| it.modified()).ok().and_then(|it| it.elapsed().ok());
                if age.is_some_and(|it| it > PRINTED) {
                    _ = std::fs::remove_file(old.path());
                }
            }
            let to = folder.join(format!("{name}.html"));
            let made = std::fs::create_dir_all(&folder).and_then(|()| nova_first::whole(&to, page.as_bytes()));
            post.send(move |n| match made {
                Ok(()) => {
                    n.file(to, false);
                    n.tell("It opens in your browser, to print.");
                }
                Err(why) => n.tell(format!("It cannot be printed: {why}.")),
            });
        });
    });
}

/// One page, as large as the paper has room, and nothing in it but the drawing.
fn page(name: &str, svg: &str) -> String {
    let title = name.replace('&', "&amp;").replace('<', "&lt;");
    let sides = svg.split_once("viewBox=\"").and_then(|it| it.1.split_once('"')).map(|it| it.0);
    let sides: Vec<f64> = sides.into_iter().flat_map(str::split_whitespace).filter_map(|it| it.parse().ok()).collect();
    let (wide, high) = if let [_, _, wide, high] = sides[..] { (wide, high) } else { (4.0, 3.0) };
    let lies = if wide < high { "portrait" } else { "landscape" };
    // Not larger than the drawing on any side: there one would see what lies beside it.
    let part = wide / high.max(1.0);
    let once = uuid::Uuid::new_v4().simple();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" \
         content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'; script-src 'nonce-{once}'\">\
         <title>{title}</title><style>@page {{ size: {lies}; margin: 12mm; }} body {{ margin: 0; }} \
         svg {{ display: block; margin: auto; width: min(100%, calc((100vh - 1px) * {part})); height: auto; }}</style></head><body>{svg}\
         <script nonce=\"{once}\">addEventListener(\"load\", () => print());</script></body></html>"
    )
}

#[track_caller]
pub fn does(thing: ThingId, name: impl Into<String>, command: MenuCommand) -> MenuItem {
    let does = press(move |n| {
        n.later(move |doc, _| {
            if let Some(view) = by_name(doc, thing) {
                frames::runs(doc, &view, command);
                view.focus(doc);
            }
        });
    });
    MenuItem::new(name).on_click(move |doc| does.now(doc))
}

fn lines(thing: ThingId, all: Vec<MenuData<MenuCommand>>) -> Vec<MenuItem> {
    let mut lines = vec![];
    for it in all {
        if it.separator {
            lines.push(MenuItem::separator());
        }
        let name = as_we_write(&it.label);
        let Some(command) = it.command else {
            lines.push(MenuItem::submenu(name, self::lines(thing, it.submenu)));
            continue;
        };
        let keys = match command {
            // Its key splits the pane here.
            MenuCommand::Run(Command::Duplicate) => {
                if cfg!(target_os = "macos") { "Option+drag" } else { "Alt+drag" }.to_owned()
            }
            _ => it.keys.filter(|it| !is_of_the_window(it)).unwrap_or_default(),
        };
        lines.push(does(thing, name, command).keys(&keys).disabled(!it.enabled));
    }
    lines
}

/// "Bring to Front": only its first letter is large here.
fn as_we_write(label: &str) -> String {
    let mut letters = label.chars();
    letters.next().into_iter().chain(letters.as_str().to_lowercase().chars()).collect()
}

/// `written` as the kit writes keys on this computer.
pub fn is_of_the_window(written: &str) -> bool {
    nova_desk::KEYS.iter().any(|(ours, ..)| {
        if !cfg!(target_os = "macos") {
            return *ours == written;
        }
        let parts: Vec<_> = ours.split('+').collect();
        let sign = |name, sign| if parts.contains(&name) { sign } else { "" };
        let last = parts.last().copied().unwrap_or_default();
        format!("{}{}{}{last}", sign("Alt", "\u{2325}"), sign("Shift", "\u{21e7}"), sign("Ctrl", "\u{2318}")) == written
    })
}

/// What goes out, as it is seen close up: a frame alone is cut at its edge and has all that is there, and else what is chosen
/// or all of it.
fn goes<R>(
    doc: &mut Document,
    view: &CanvasView,
    does: impl FnOnce(&Doc, Option<&[Id]>, &export::Options, &mut FontSystem) -> R,
) -> R {
    let (it, options) = (view.editor(), export::Options::default());
    let is = sight::whole(it.doc(), false, &mut Letters(&mut doc.fonts));
    if let Some(frame) = frames::chosen(&it) {
        return does(&is, None, &export::Options { frame: Some(frame.lies), ..options }, &mut doc.fonts);
    }
    let mut all = frames::with_theirs(&it);
    all.extend(all.clone().into_iter().flat_map(names::texts).filter(|it| is.shape(*it).is_some()));
    does(&is, (!all.is_empty()).then_some(&all[..]), &options, &mut doc.fonts)
}

pub fn svg(doc: &mut Document, view: &CanvasView) -> Result<String, ExportError> {
    goes(doc, view, |all, ids, options, fonts| export::svg(all, ids, true, options, fonts))
}

pub fn picture(doc: &mut Document, view: &CanvasView) -> Result<Picture, ExportError> {
    goes(doc, view, |all, ids, options, fonts| export::picture(all, ids, true, options, fonts, export::SCALE))
}

pub fn copies_as(doc: &mut Document, view: &CanvasView, format: ImageFormat) {
    let put = |doc: &mut Document, data: ClipboardData| {
        hand(doc, move |n| {
            n.system(move |host| host.set_clipboard(&data));
            n.tell(COPIED);
        });
    };
    match format {
        ImageFormat::Svg => match svg(doc, view) {
            Ok(svg) => put(doc, ClipboardData { text: Some(svg), ..Default::default() }),
            Err(_) => hand(doc, |n| n.tell(NOTHING)),
        },
        ImageFormat::Png => {
            let Ok(picture) = picture(doc, view) else { return hand(doc, |n| n.tell(NOTHING)) };
            let scale = export::SCALE.into();
            stencil_ui::picture::copy(
                doc,
                view.root(),
                picture,
                scale,
                Default::default(),
                move |doc, data| match data {
                    Some(data) => put(doc, data),
                    None => hand(doc, |n| n.tell(NOTHING)),
                },
            );
        }
    }
}

/// It looks as it does here, on the same ground.
pub fn saves_as(doc: &mut Document, view: &CanvasView, thing: ThingId, format: Export) {
    let frame = {
        let it = view.editor();
        frames::chosen(&it).map(|frame| frames::called(it.doc(), &frame))
    };
    match format {
        Export::Svg => {
            let svg = svg(doc, view);
            hand(doc, move |n| match svg {
                Ok(svg) => saves(n, thing, frame, "svg", svg.into_bytes()),
                Err(_) => n.tell(NOTHING),
            });
        }
        Export::Png => {
            let Ok(picture) = picture(doc, view) else { return hand(doc, |n| n.tell(NOTHING)) };
            let size = picture.size;
            doc.picture_for(view.root(), picture, move |doc, pixels| {
                let made = export::png(size, pixels);
                hand(doc, move |n| match made {
                    Ok(png) => saves(n, thing, frame, "png", png),
                    Err(_) => n.tell(NOTHING),
                });
            });
        }
        // Its file is that already.
        Export::Canvas => {}
    }
}

fn named(nova: &Nova, thing: ThingId, frame: Option<String>) -> String {
    let name = frame.or_else(|| Some(nova.desk.thing(thing)?.name.clone()));
    name.and_then(|it| nova_model::plugs::as_file(&it)).unwrap_or_else(|| super::PLUG.is().one.to_owned())
}

/// A frame is saved under its own name.
fn saves(nova: &mut Nova, thing: ThingId, frame: Option<String>, end: &'static str, bytes: Vec<u8>) {
    let name = format!("{}.{end}", named(nova, thing, frame));
    let filters = vec![FileFilter { name: end.to_uppercase(), extensions: vec![end.into()] }];
    nova.saves(SaveDialog { name: Some(name), filters, ..SaveDialog::default() }, move |n, to| {
        let Some(to): Option<PathBuf> = to.into_iter().next() else { return };
        let post = n.post();
        std::thread::spawn(move || {
            let says = match nova_first::whole(&to, &bytes) {
                Ok(()) => format!("Saved as {}.", to.file_name().unwrap_or_default().to_string_lossy()),
                Err(why) => format!("It cannot be saved there: {why}."),
            };
            post.send(move |n| n.tell(says));
        });
    });
}
