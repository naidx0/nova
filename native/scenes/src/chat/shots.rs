//! Screenshots in the transcript, sent back while an agent uses the screen or the browser: the shot a computer or
//! browser step took, small under its row and full size on a press, and steps in a row that drove the same thing as
//! one "Used the computer, 3 steps" row that opens on them.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{div, img, px, AnyElement, App, ImageSource, InteractiveElement, IntoElement, ParentElement, RenderImage, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::serde_json::Value;
use nova_kit::overlays::{self, Overlay};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{hair, radius, sp_2, sp_4};
use nova_kit::{u, ActiveTheme};

use super::data::{Drove, Shot, Step};
use super::items::STEP_GLYPH;

/// The widest a shot draws under its step (CSS px); its height follows the picture, at most [`THUMB_H`].
pub const THUMB_W: f32 = 240.0;
pub const THUMB_H: f32 = 150.0;
/// The full-size sheet's overlay id.
pub const FULL: &str = "shot-full";
/// The glyph a browser step wears (a harness browser call arrives as a plain tool call).
pub const BROWSER_GLYPH: &str = "globe";
/// The full-size picture keeps this much of the window around it.
const FULL_EDGE: f32 = 48.0;
/// The caption line under the full-size picture.
const CAPTION_H: f32 = 40.0;
/// The most an event's own picture may hold; a bigger one is no shot.
const MAX_SHOT_BYTES: usize = 4 * 1024 * 1024;
/// Small copies kept decoded; the oldest leaves the GPU when more come.
const KEEP_THUMBS: usize = 16;

/// The shot a `screen` (computer use) or `browser` widget carries: a saved frame of a run with a plain id, or the
/// browser's own picture. `None` for anything else, a run id that is not plain, or a picture too big.
pub fn from_widget(kind: &str, d: &Value) -> Option<Shot> {
    match kind {
        "screen" => {
            let run = d.get("run")?.as_str()?;
            let frame = d.get("frame")?.as_u64()?;
            nova_data::seq_shell::computer::safe_run(run).map(|run| Shot::Frame { run: run.into(), frame })
        }
        "browser" => {
            let (_, b) = d.get("src")?.as_str()?.split_once(";base64,")?;
            let bytes = crate::pages::surfaces::real::unbase64(b)?;
            (!bytes.is_empty() && bytes.len() <= MAX_SHOT_BYTES).then(|| Shot::Image(bytes.into()))
        }
        _ => None,
    }
}

/// `s` drove `drove`, and took `shot` when there is one: a browser step wears its action's glyph, or the browser's.
pub fn mark(s: &mut Step, drove: Drove, shot: Option<Shot>) {
    let c = s.call.get_or_insert_with(Default::default);
    c.drove = Some(drove);
    if shot.is_some() {
        c.shot = shot;
    }
    if drove == Drove::Browser {
        s.glyph = action_glyph(&s.text).unwrap_or(BROWSER_GLYPH);
    }
}

/// `s`'s result said what it did (a click on a ref names what it clicked): its words, kept over the call's later updates.
pub fn name(s: &mut Step, said: SharedString) {
    s.text = said.clone();
    s.call.get_or_insert_with(Default::default).said = Some(said);
}

/// A call's later update took `old`'s place: what it drove, its shot and what its result said stay.
pub fn keep(new: &mut Step, old: Step) {
    let Some(was) = old.call else { return };
    if let Some(drove) = was.drove.filter(|_| new.call.as_ref().is_none_or(|c| c.drove.is_none())) {
        mark(new, drove, None);
    }
    let c = new.call.get_or_insert_with(Default::default);
    if c.shot.is_none() {
        c.shot = was.shot;
    }
    if let Some(said) = c.said.clone().or(was.said) {
        name(new, said);
    }
}

/// What a step drove: what its call says, or the computer for a computer-use step that named no call.
pub fn drove(s: &Step) -> Option<Drove> {
    s.call.as_ref().and_then(|c| c.drove).or_else(|| (s.glyph == "monitor").then_some(Drove::Computer))
}

/// A run's steps as they draw: each on its own, or two or more in a row that drove the same thing as one fold.
#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    One(usize),
    Fold(Drove, Range<usize>),
}

pub fn runs(steps: &[Step]) -> Vec<Run> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < steps.len() {
        let d = drove(&steps[k]);
        let end = match d {
            Some(d) => k + steps[k..].iter().take_while(|s| drove(s) == Some(d)).count(),
            None => k + 1,
        };
        match d {
            Some(d) if end - k >= 2 => out.push(Run::Fold(d, k..end)),
            _ => out.extend((k..end).map(Run::One)),
        }
        k = end;
    }
    out
}

/// The most a step quotes of what it typed or clicked, in characters, before it ends in "…".
pub const SAID_MAX: usize = 40;

/// Each computer and browser action's glyph, by the words core's phrases open with. The glyphs the closed line counts
/// as searches, reads, edits and commands (search, file, code, play) are left to those steps.
const ACTION_GLYPHS: &[(&str, &str)] = &[
    ("Took a screenshot", "image"),
    ("Zoomed in", "scan"),
    ("Opened", "link"),
    ("Went back", "corner-up-left"),
    ("Reloaded the page", "refresh"),
    ("Closed the browser", "x"),
    ("Clicked", "pointer"),
    ("Double-clicked", "pointer"),
    ("Triple-clicked", "pointer"),
    ("Right-clicked", "pointer"),
    ("Middle-clicked", "pointer"),
    ("Pointed at the page", "pointer"),
    ("Moved the pointer", "pointer"),
    ("Found the pointer", "pointer"),
    ("Dragged", "pointer"),
    ("Scrolled", "hand"),
    ("Typed", "keyboard"),
    ("Pressed", "corner-down-left"),
    ("Held", "corner-down-left"),
    ("Chose", "check-square"),
    ("Waited", "hourglass"),
    ("Listed windows", "layers"),
    ("Brought forward", "layers"),
    ("Read the controls", "eye"),
    ("Read the page", "eye"),
    ("Ran a script on the page", "braces"),
    ("Asked to sign in", "key"),
];

/// The verbs whose step quotes what it typed, pressed or clicked when its call carried it.
const QUOTES: [&str; 8] = ["Typed", "Pressed", "Held", "Clicked", "Double-clicked", "Triple-clicked", "Right-clicked", "Middle-clicked"];

/// `words` open with `lead` as a whole word or more.
fn opens(words: &str, lead: &str) -> bool {
    words.strip_prefix(lead).is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// The kit glyph of what a computer or browser step did, from its words; `None` for a catch-all, which keeps its group's.
pub fn action_glyph(text: &str) -> Option<&'static str> {
    ACTION_GLYPHS.iter().find(|(lead, _)| opens(text, lead)).map(|(_, g)| *g)
}

/// `what` on one line in quotes, cut at [`SAID_MAX`] characters with an ellipsis.
fn quoted(what: &str) -> String {
    let what = what.split_whitespace().collect::<Vec<_>>().join(" ");
    if what.chars().count() <= SAID_MAX {
        return format!("\"{what}\"");
    }
    let cut: String = what.chars().take(SAID_MAX - 1).collect();
    format!("\"{}\u{2026}\"", cut.trim_end())
}

/// A step's words from its label and target. A computer step that carried what it typed, pressed or clicked quotes it
/// before the app (Typed "761" in Numbers, Clicked "Save" in Numbers), and a browser write quotes its text; a click at
/// a point carries nothing and keeps "Clicked in Numbers". Every other step reads as its label and target.
pub fn step_words(kind: &str, label: &str, target: &str) -> String {
    let what = target.trim();
    let verb = QUOTES.iter().find(|v| opens(label, v)).filter(|_| !what.is_empty());
    match verb {
        Some(v) if kind == "computer" => format!("{v} {}{}", quoted(what), &label[v.len()..]),
        Some(v) if &label[v.len()..] == " on the page" => format!("{v} {}", quoted(what)),
        _ => [label, target].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" "),
    }
}

/// A browser click whose result named what it clicked: Clicked "Updates".
pub fn clicked(label: &str) -> SharedString {
    format!("Clicked {}", quoted(label)).into()
}

/// A fold's words: "Used the computer, 3 steps".
pub fn fold_words(d: Drove, n: usize) -> String {
    let what = match d {
        Drove::Computer => "computer",
        Drove::Browser => "browser",
    };
    format!("Used the {what}, {n} steps")
}

/// The shot step `k` of item `ix` took, small under its words; a press opens it full size. `None` when it took none
/// or its picture cannot be read any more (a frame the app has since let go).
pub fn thumb_under(ix: usize, k: usize, s: &Step, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let shot = s.call.as_ref()?.shot.clone()?;
    let r = thumb(&shot, window, cx)?;
    let (w, h) = shown(&r);
    let caption = s.text.clone();
    let t = cx.theme();
    let sel = format!("step-shot-{ix}-{k}");
    Some(
        div()
            .id(gpui::ElementId::Name(sel.clone().into()))
            .debug_selector(move || sel)
            .mt(u(sp_2))
            .ml(u(STEP_GLYPH + sp_4))
            .flex_none()
            .w(u(w))
            .h(u(h))
            .rounded(u(radius::ROW))
            .border(hair(0.5))
            .border_color(t.hairline)
            .cursor_pointer()
            .on_click(move |_, window, cx| open_full(&shot, caption.clone(), window, cx))
            .child(img(ImageSource::Render(r)).size_full().rounded(u(radius::ROW)))
            .into_any_element(),
    )
}

/// The size a small copy draws at (CSS px): the picture's shape, as large as fits [`THUMB_W`] by [`THUMB_H`].
fn shown(r: &RenderImage) -> (f32, f32) {
    let s = r.size(0);
    let (pw, ph) = (s.width.0.max(1) as f32, s.height.0.max(1) as f32);
    let k = (THUMB_W / pw).min(THUMB_H / ph);
    ((pw * k).round(), (ph * k).round())
}

thread_local! {
    static THUMBS: RefCell<VecDeque<(u64, Option<Arc<RenderImage>>)>> = const { RefCell::new(VecDeque::new()) };
}

/// The data folder a frame lives under (the app's, or none off real data).
fn root(cx: &App) -> Option<PathBuf> {
    nova_data::data_dir(cx)
}

fn key(shot: &Shot, root: Option<&Path>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    match shot {
        Shot::Frame { run, frame } => (root, run.as_ref(), frame).hash(&mut h),
        Shot::Image(bytes) => bytes.hash(&mut h),
    }
    h.finish()
}

/// `shot`'s small copy, decoded once and kept while it is among the newest [`KEEP_THUMBS`].
fn thumb(shot: &Shot, window: &mut Window, cx: &App) -> Option<Arc<RenderImage>> {
    let root = root(cx);
    let k = key(shot, root.as_deref());
    THUMBS.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(entry) = c.iter().position(|(x, _)| *x == k).and_then(|pos| c.remove(pos)) {
            let out = entry.1.clone();
            c.push_back(entry);
            return out;
        }
        #[cfg(test)]
        THUMB_DECODES.with(|d| d.set(d.get() + 1));
        let r = small(shot, root.as_deref()).map(render);
        c.push_back((k, r.clone()));
        while c.len() > KEEP_THUMBS {
            if let Some((_, Some(old))) = c.pop_front() {
                let _ = window.drop_image(old);
            }
        }
        r
    })
}

/// A run's frames folder: never outside `<data>/computer` (the run is a plain id).
fn frames(root: &Path, run: &str) -> Option<PathBuf> {
    let run = nova_data::seq_shell::computer::safe_run(run)?;
    Some(nova_data::seq_shell::computer::frames_dir(root).join(run))
}

/// A saved frame's picture, never over the served size.
fn frame_file(path: &Path) -> Option<image::DynamicImage> {
    let len = path.metadata().ok()?.len();
    (len <= nova_data::seq_shell::computer::MAX_FRAME_BYTES).then(|| image::open(path).ok()).flatten()
}

/// The small copy: the one the app saved beside a frame (`<frame>.thumb.png`), else the picture cut down here.
fn small(shot: &Shot, root: Option<&Path>) -> Option<image::DynamicImage> {
    let img = match shot {
        Shot::Frame { run, frame } => {
            let dir = frames(root?, run)?;
            if let Some(t) = frame_file(&dir.join(format!("{frame}.thumb.png"))) {
                return Some(t);
            }
            frame_file(&dir.join(format!("{frame}.png")))?
        }
        Shot::Image(bytes) => image::load_from_memory(bytes).ok()?,
    };
    // Two picture pixels to a CSS px: sharp on a Retina screen.
    let (w, h) = ((THUMB_W * 2.) as u32, (THUMB_H * 2.) as u32);
    Some(if img.width() > w || img.height() > h { img.resize(w, h, image::imageops::FilterType::Triangle) } else { img })
}

/// The whole picture, read when it opens.
fn whole(shot: &Shot, root: Option<&Path>) -> Option<image::DynamicImage> {
    match shot {
        Shot::Frame { run, frame } => frame_file(&frames(root?, run)?.join(format!("{frame}.png"))),
        Shot::Image(bytes) => image::load_from_memory(bytes).ok(),
    }
}

thread_local! {
    static FILE_THUMBS: RefCell<VecDeque<(PathBuf, Option<Arc<RenderImage>>)>> = const { RefCell::new(VecDeque::new()) };
    static FILE_THUMBS_EVICTED: RefCell<Vec<Arc<RenderImage>>> = const { RefCell::new(Vec::new()) };
}

/// Drops any evicted file thumbnails from `window`'s GPU sprite atlas.
pub fn flush_evicted(window: &mut Window) {
    let gone = FILE_THUMBS_EVICTED.with(|e| std::mem::take(&mut *e.borrow_mut()));
    for old in gone {
        let _ = window.drop_image(old);
    }
}

/// Releases all cached shot and attachment thumbnails from CPU RAM and `window`'s GPU sprite atlas.
pub(crate) fn release_images(window: &mut Window) {
    flush_evicted(window);
    for (_, img) in THUMBS.with(|c| std::mem::take(&mut *c.borrow_mut())) {
        if let Some(old) = img {
            let _ = window.drop_image(old);
        }
    }
    for (_, img) in FILE_THUMBS.with(|c| std::mem::take(&mut *c.borrow_mut())) {
        if let Some(old) = img {
            let _ = window.drop_image(old);
        }
    }
}

/// An image file's small copy for its attachment card, decoded once and kept while among the newest [`KEEP_THUMBS`];
/// `None` when it cannot be read as a picture (the card then draws the file).
pub fn file_thumb(path: &Path) -> Option<Arc<RenderImage>> {
    FILE_THUMBS.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(entry) = c.iter().position(|(p, _)| p == path).and_then(|pos| c.remove(pos)) {
            let out = entry.1.clone();
            c.push_back(entry);
            return out;
        }
        let (w, h) = ((nova_kit::controls::attachment::IMAGE_MAX_W * 2.) as u32, (nova_kit::controls::attachment::IMAGE_MAX_H * 2.) as u32);
        let r = frame_file(path).map(|i| if i.width() > w || i.height() > h { i.resize(w, h, image::imageops::FilterType::Triangle) } else { i }).map(render);
        c.push_back((path.to_path_buf(), r.clone()));
        while c.len() > KEEP_THUMBS {
            if let Some((_, Some(old))) = c.pop_front() {
                FILE_THUMBS_EVICTED.with(|e| e.borrow_mut().push(old));
            }
        }
        r
    })
}

/// GPUI's RenderImage is BGRA.
fn render(img: image::DynamicImage) -> Arc<RenderImage> {
    let mut rgba = img.to_rgba8();
    for p in rgba.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]))
}

#[cfg(test)]
thread_local! {
    static THUMB_DECODES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many step shots have been cut down to their small copy (tests).
#[cfg(test)]
pub(crate) fn thumb_decodes() -> usize {
    THUMB_DECODES.with(std::cell::Cell::get)
}

#[cfg(test)]
thread_local! {
    static LAST_FULL: RefCell<Option<Arc<RenderImage>>> = const { RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn take_last_full_image() -> Option<Arc<RenderImage>> {
    LAST_FULL.with(|f| f.borrow_mut().take())
}

/// The shot full size over the page, at most its own size and as large as the window allows, its step's words under
/// it. Escape or a click outside closes it, and its picture leaves the GPU.
pub fn open_full(shot: &Shot, caption: SharedString, window: &mut Window, cx: &mut App) {
    let Some(r) = whole(shot, root(cx).as_deref()).map(render) else { return };
    #[cfg(test)]
    LAST_FULL.with(|f| *f.borrow_mut() = Some(r.clone()));
    let s = r.size(0);
    let (pw, ph) = (s.width.0.max(1) as f32, s.height.0.max(1) as f32);
    let z = nova_kit::zoom();
    let vp = window.viewport_size();
    let (vw, vh) = (f32::from(vp.width) / z, f32::from(vp.height) / z);
    let k = ((vw - 2. * FULL_EDGE) / pw).min((vh - 2. * FULL_EDGE - CAPTION_H) / ph).clamp(0.05, 1.);
    let (w, h) = ((pw * k).round(), (ph * k).round());
    let top = ((vh - h - CAPTION_H) / 2.).max(FULL_EDGE).round();
    let shown = r.clone();
    let sheet = Overlay::sheet(FULL, top, w, move |_, cx| {
        let t = cx.theme();
        div()
            .debug_selector(|| FULL.into())
            .relative()
            .flex()
            .flex_col()
            .child(img(ImageSource::Render(shown.clone())).w(u(w)).h(u(h)).rounded_t(u(radius::POPOVER)))
            // The step's words as the shell's line under a title: second text, at the shell's inset.
            .child(
                div()
                    .h(u(CAPTION_H))
                    .px(u(nova_kit::controls::dialog::PAD))
                    .flex()
                    .items_center()
                    .min_w(px(0.))
                    .child(label(caption.clone(), Role::SECONDARY, t.text2).whitespace_nowrap().overflow_hidden().text_ellipsis().debug_selector(|| "shot-full-caption".into())),
            )
            // The one way out of every pop-up: the shell's x, as Escape and a click outside.
            .child(nova_kit::controls::dialog::close("shot-full-close"))
            .into_any_element()
    })
    .on_gone(move |window, _| {
        let _ = window.drop_image(r.clone());
    });
    overlays::open(sheet, window, cx);
}

/// Scenes: the browser step's sample shot full size.
pub fn sample_full(window: &mut Window, cx: &mut App) {
    if let Some(bytes) = sample_frame("staging-signup.png", 0, 0, 1412, 882) {
        open_full(&Shot::Image(bytes), "Took a screenshot of the page".into(), window, cx);
    }
}

/// Scenes: a sample frame cut to a window's shape (the samples are tall pictures), as PNG bytes.
fn sample_frame(name: &str, x: u32, y: u32, w: u32, h: u32) -> Option<Arc<[u8]>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join("frames").join(name);
    let cut = image::open(path).ok()?.crop_imm(x, y, w, h);
    let mut out = std::io::Cursor::new(Vec::new());
    cut.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner().into())
}

/// Scenes: Lead's direct thread after a run that drove the browser (three steps, one screenshot) or the computer
/// (four steps, two screenshots), its work open. The run's row is item [`SCENE_RUN`].
pub fn scene_items(computer: bool) -> Vec<super::data::Item> {
    use super::data::{Call, Item};
    use nova_kit::icons::Mark;
    let step = |text: &str, id: &str, drove: Drove, shot: Option<Arc<[u8]>>| Step {
        glyph: action_glyph(text).unwrap_or("monitor"),
        text: text.to_string().into(),
        meta: None,
        running: false,
        failed: false,
        opens: None,
        call: Some(Call { id: id.to_string().into(), drove: Some(drove), shot: shot.map(Shot::Image), ..Default::default() }),
    };
    let typed = step_words("computer", "Typed in Numbers", "=SUM(C2:C4)");
    let (ask, steps, said) = if computer {
        (
            "Open the Q3 signups sheet in Numbers and check the totals.",
            vec![
                step("Took a screenshot of Numbers", "c1", Drove::Computer, sample_frame("mac-mini.png", 0, 0, 1412, 882)),
                step("Clicked in Numbers", "c2", Drove::Computer, None),
                step(&typed, "c3", Drove::Computer, None),
                step("Took a screenshot of Numbers", "c4", Drove::Computer, sample_frame("mac-mini.png", 120, 120, 1200, 760)),
            ],
            "The totals add up: 7,610 visitors and 761 signups for Q3.",
        )
    } else {
        (
            "Check the signup page on staging.",
            vec![
                step("Opened staging.example.com/signup", "b1", Drove::Browser, None),
                step("Took a screenshot of the page", "b2", Drove::Browser, sample_frame("staging-signup.png", 0, 0, 1412, 882)),
                step(&clicked("Updates"), "b3", Drove::Browser, None),
            ],
            "The signup page is up. The form offers Email and Updates, and Signup reads New.",
        )
    };
    vec![
        Item::Day("Today 11:40".into()),
        Item::bubble(ask),
        Item::Activity { mark: Mark::Lead, verb: "worked".into(), duration: "24s".into(), steps, closing: None, collapsed: false, turn: None },
        Item::line(Mark::Lead, said),
    ]
}

/// The run's row in [`scene_items`].
pub const SCENE_RUN: usize = 2;
