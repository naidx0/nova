//! A small page that an agent wrote into its answer. It stands there as a still picture until the pointer or the keyboard
//! comes to it: then it is alive in its place, and a press that was quicker is felt as soon as it is there. From then on it
//! stays as the person left it while its talk is open. Out of sight it sleeps with all it has, and one that the pointer only
//! passed goes after half an hour. How it is shut in is told in `nova_pages::shut_in`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use nova_desk::{View, Weight};
use nova_model::ThingId;
use nova_pages::{Glass, News as Says, PageId, Pages, SMALL_OUT_OF_SIGHT, Shut, Small, Told, shut_in};
use stencil_image::PremulBitmap;
use stencil_markdown_view::{Builder, Embed, EmbedFence, register_embed};
use stencil_ui::gfx::{ImageData, ImageFormat, Rect, Sampling};
use stencil_ui::{Document, Event, ImageKey, NodeId, PaintCx, Painted, Tag, ui};

use super::glass::{clear_over, clear_rooms, covers, lies_over_small, meet, over_pages};
use super::small::unpacked;
use super::{AGENTS, Pixels, seat, seen, start, web, whole};
use crate::lately::{Kept, Lately};
use crate::nova::Nova;
use crate::press::{hand, made, made_in, open, soon};
use crate::start::Icon;

/// It grows with what is in it up to here. All of a longer one is where it stands large, for nothing scrolls within the talk.
const MOST_HIGH: f32 = 1_200.0;
/// So high it stands until one knows.
const HIGH: f32 = 220.0;
/// A page draws what it is about in this time after it came.
const DRAWS: Duration = Duration::from_millis(350);
/// One that is not there by then has no picture.
const LONGEST: Duration = Duration::from_secs(12);
/// A page that hangs makes no picture of itself, and the next one has its turn all the same.
const GOES: Duration = Duration::from_secs(4);
/// Between the picture and the page itself the engine draws its first one.
const FIRST: Duration = Duration::from_millis(50);
/// While it is written: it has drawn what it was told by then, and so long it rests before it is told more.
const DRAWN: Duration = Duration::from_millis(40);
const EACH: Duration = Duration::from_millis(200);
/// It has left its place by then.
const LEFT: Duration = Duration::from_millis(200);
/// Its width stays for so long before it is drawn for that.
const RESTS: Duration = Duration::from_millis(250);
/// So many are alive at once, asleep or not. One takes 31 MB asleep.
const ALIVE: usize = 4;
/// Pictures that are kept, and so many bytes of those that are unpacked.
const KEPT: usize = 24;
const WEIGH: usize = 16 << 20;
pub(super) const LETTERS: &[u8] = include_bytes!("../../../assets/fonts/Geist.woff2");

type Key = u64;

/// What the agent wrote, at its place, and in whose talk that is.
struct Wrote(Rc<str>);
/// As far as it is written, while more comes.
struct Comes(Rc<str>);
struct Title(Rc<str>);
/// The file that it names, and what stands in it, as JSON.
struct Names(Rc<str>);
struct Data(Rc<str>);
/// Its file says something else since, and nobody saw it meanwhile.
struct Old;
struct Of(ThingId);
/// As it was laid out last.
struct Wide(f32);

#[derive(Clone, Default)]
struct Look {
    high: f32,
    /// None: there is no engine, or the page came to nothing.
    picture: Option<Arc<Packed>>,
}

/// The still picture as the engine gives it, whole and packed: 0.1 MB where its dots are 4. The page takes so much of it, in
/// parts of its width.
struct Packed {
    bytes: Vec<u8>,
    wide: f32,
    high: f32,
}

impl Packed {
    fn new(bytes: Vec<u8>, wide: f32, high: f32) -> Arc<Self> {
        let whole = SMALL_OUT_OF_SIGHT.0 as f32;
        Arc::new(Self { bytes, wide: wide / whole, high: high.clamp(24.0, MOST_HIGH) / whole })
    }
}

impl Kept for (Arc<Packed>, Option<Pixels>) {}

#[derive(Clone)]
struct Wants {
    /// This page in this talk, however wide.
    page: Key,
    /// Its picture.
    key: Key,
    html: Rc<str>,
    style: String,
    data: Option<Rc<str>>,
    wide: f32,
    thing: ThingId,
}

impl Wants {
    /// What one that is alive has to hear so that it is this one.
    fn since(&self, was: &Self) -> Option<Told> {
        let data = self.data.as_ref().filter(|it| was.data.as_ref() != Some(it));
        let told = Told {
            style: (self.style != was.style).then(|| self.style.clone()),
            data: data.and_then(|it| serde_json::from_str(it).ok()),
            html: None,
        };
        (told != Told::default()).then_some(told)
    }
}

/// A page that is still written: one page out of sight has all that is there of it, and gives a picture after each piece.
struct Writes {
    id: PageId,
    thing: ThingId,
    style: String,
    wide: f32,
    loaded: bool,
    /// All that is written, and what of it the page was told last, as its how manieth word.
    html: Rc<str>,
    told: Rc<str>,
    /// The same for what its file says.
    data: Option<Rc<str>>,
    knows: Option<Rc<str>>,
    n: u64,
    /// It has not given its picture of that yet.
    busy: bool,
    /// It never gets lower.
    high: f32,
}

/// What stood there last of a page that was written, so that nothing is empty before it is there as a whole.
struct Last {
    thing: ThingId,
    /// So much of it was there.
    html: Rc<str>,
    look: Look,
    dots: Pixels,
}

impl Last {
    fn is(&self, thing: ThingId, html: &str) -> bool {
        self.thing == thing && !self.html.is_empty() && html.starts_with(&*self.html)
    }
}

/// How the person came to it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    /// The pointer or the keyboard is over it.
    Near,
    /// Pressed at this point of it.
    Press(f32, f32),
    /// Pressed with a key: from now on the keys go there.
    Keys,
}

struct Runs {
    is: Wants,
    id: PageId,
    loaded: bool,
    /// It goes as soon as its last picture is made.
    ends: bool,
    says: Shut,
    /// What it wrote into the box last.
    wrote: String,
    /// The person's keys go there.
    keys: bool,
    /// Where it stands, or is to stand as soon as it is there. Nothing while it only makes its picture.
    at: Option<NodeId>,
    /// It has taken the place of its picture.
    shown: bool,
    /// Not felt yet.
    by: By,
    /// Somebody looks at it, or could.
    seen: bool,
    /// When nobody did any more.
    left: f64,
    /// A hand pressed or typed in it.
    used: bool,
}

impl Runs {
    fn new(is: Wants, id: PageId) -> Self {
        Self {
            is,
            id,
            loaded: false,
            ends: false,
            says: Shut::default(),
            wrote: String::new(),
            keys: false,
            at: None,
            shown: false,
            by: By::Near,
            seen: true,
            left: 0.0,
            used: false,
        }
    }
}

#[derive(Default)]
pub struct Tiny {
    looks: HashMap<Key, Look>,
    arrival: VecDeque<Key>,
    /// Those that were unpacked lately, and of which one. Nothing for one that is being unpacked.
    dots: Lately<Key, (Arc<Packed>, Option<Pixels>), KEPT, WEIGH>,
    waits: VecDeque<Wants>,
    /// Makes its picture.
    runs: Option<Runs>,
    /// Those the person came to, the last one at the end.
    lives: Vec<Runs>,
    writes: Option<Writes>,
    /// What the last picture of it shows, and that picture as it stands there.
    written: Rc<str>,
    last: std::cell::RefCell<Option<Last>>,
    /// Where a picture of one stands.
    stills: std::cell::RefCell<Vec<NodeId>>,
    /// The colours of the window itself, for a page that stands large.
    pub(super) style: String,
    /// These came to nothing or hung. Only a press begins them once more, not a pointer that lies there.
    failed: HashSet<Key>,
    /// A test has no engine for pages, and gives them numbers.
    #[cfg(test)]
    pretends: Option<u32>,
    #[cfg(test)]
    did: Vec<String>,
}

impl Tiny {
    /// As if there was an engine, for a test that has none, and the data of the last page that it was asked for.
    #[cfg(test)]
    pub(super) fn pretend(&mut self) {
        self.pretends = Some(10);
    }

    #[cfg(test)]
    pub(super) fn asked(&self) -> Option<String> {
        let last = self.waits.back().or(self.runs.as_ref().map(|it| &it.is))?;
        last.data.as_deref().map(Into::into)
    }

    fn of(&mut self, id: PageId) -> Option<&mut Runs> {
        self.lives.iter_mut().chain(&mut self.runs).find(|it| it.id == id)
    }

    fn live(&mut self, page: Key) -> Option<&mut Runs> {
        self.lives.iter_mut().find(|it| it.is.page == page)
    }

    /// One lies under the window's own picture.
    #[cfg_attr(not(windows), allow(dead_code, reason = "elsewhere the picture always lets it through"))]
    pub fn lives(&self) -> bool {
        !self.lives.is_empty()
    }
}

pub fn weighs(nova: &Nova) -> Weight {
    let (many, bytes) = nova.see::<Tiny>().dots.weighs();
    Weight { what: "small page previews", many, bytes }
}

pub fn begins() {
    register_embed(Embed { langs: &["page"], render: draw, height });
}

/// What an agent says of its page before it begins: `title Orders`, `data orders.json`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Head<'a> {
    title: &'a str,
    data: &'a str,
}

const HEADS: [&str; 2] = ["title ", "data "];

/// That, and the page.
fn read(text: &str) -> (Head<'_>, &str) {
    let (mut head, mut rest) = (Head::default(), text);
    loop {
        let (line, more) = rest.split_once('\n').unwrap_or((rest, ""));
        if let Some(title) = line.strip_prefix(HEADS[0]) {
            head.title = title.trim();
        } else if let Some(data) = line.strip_prefix(HEADS[1]) {
            head.data = data.trim();
        } else {
            return (head, rest);
        }
        rest = more;
        if rest.is_empty() {
            return (head, rest);
        }
    }
}

/// A page at the end of an answer that is still written: where it begins behind its head, and what is there of it. All before
/// that stays as it stands, however much more comes.
pub fn on_its_way(text: &str) -> Option<(usize, &str)> {
    let (mut at, mut open) = (0, None);
    for line in text.split_inclusive('\n') {
        at += line.len();
        if line.starts_with("```") {
            open = if open.is_none() { Some((at, line)) } else { None };
        }
    }
    let (mut from, _) = open.filter(|(_, line)| line.ends_with('\n') && line[3..].trim() == "page")?;
    while let Some(end) = text[from..].find('\n').filter(|_| HEADS.iter().any(|it| text[from..].starts_with(it))) {
        from += end + 1;
    }
    let page = &text[from..];
    // It can still become one of its heads.
    let half = !page.contains('\n') && HEADS.iter().any(|it| it.starts_with(page) || page.starts_with(it));
    Some((from, if half { "" } else { page }))
}

/// The place of a small page in an answer.
struct Inlay;

fn draw(builder: &mut Builder<'_>, parent: NodeId, fence: &EmbedFence<'_>) -> Option<NodeId> {
    let (Head { title, data }, html) = read(fence.source);
    if !fence.partial && (html.trim().is_empty() || shut_in(html, "", &[], 0).is_none()) {
        return None;
    }
    let figure = builder.el(parent, Tag::Figure, &["part", "has-page"]);
    let doc = builder.doc();
    let mut place = NodeId::default();
    ui!(retain doc, figure =>
        <div>
            if !title.is_empty() { <p class="part-title">{title}</p> }
            <div ref={&mut place} class="inlay" class:still-comes={fence.partial}>
                <button class="inlay-use" title="Use it" aria-label={if title.is_empty() { "Use this page" } else { title }} disabled={true}
                    on:pointerenter={|doc: &mut Document, ev: &mut Event| reaches(doc, ev.current, By::Near)}
                    on:focus={|doc: &mut Document, ev: &mut Event| if doc.matches(ev.current, ":focus-visible") { reaches(doc, ev.current, By::Near) }}
                    on:click={|doc: &mut Document, ev: &mut Event| uses(doc, ev)}></button>
                <div class="inlay-ways">
                    <button class="icon" title="Open to the side" aria-label="Open this page to the side" on:click={|doc: &mut Document, ev: &mut Event| goes_large(doc, ev.current, false)}><i:{Icon::Sides}/></button>
                    <button class="icon" title="Expand" aria-label="Expand this page" on:click={|doc: &mut Document, ev: &mut Event| goes_large(doc, ev.current, true)}><i:{Icon::Larger}/></button>
                </div>
            </div>
            if !data.is_empty() { <p class="inlay-lacks" hidden={true}></p> }
        </div>
    );
    made::<Inlay>(doc, place);
    doc.toggle_class(place, "goes-wide", needs_room(html));
    if !title.is_empty() {
        doc.set_state(place, Title(title.into()));
    }
    if !data.is_empty() {
        doc.add_class(place, "names-a-file");
        doc.set_state(place, Names(data.into()));
    }
    if !fence.partial {
        doc.set_state(place, Wrote(html.into()));
    }
    Some(figure)
}

fn height(fence: &EmbedFence<'_>) -> Option<f32> {
    Some(HIGH + if read(fence.source).0.title.is_empty() { 0.0 } else { 28.0 })
}

/// Three columns, or a table of many. It takes what is free beside the words, where there is something.
fn needs_room(html: &str) -> bool {
    let three = html.match_indices("class=").any(|(at, it)| {
        let rest = &html[at + it.len()..];
        let ends =
            |c: char| if rest.starts_with(['"', '\'']) { c == '"' || c == '\'' } else { c.is_whitespace() || c == '>' };
        let names = rest.trim_start_matches(['"', '\'']).split(ends).next().unwrap_or_default();
        names.split_whitespace().any(|it| matches!(it, "three" | "wide"))
    });
    three
        || html.split("<tr").skip(1).take(50).any(|row| {
            let row = row.split("</tr").next().unwrap_or_default();
            row.matches("<td").count() + row.matches("<th").count() > 6
        })
}

/// So much is written of the page at the end of this view.
pub fn so_far(doc: &mut Document, view: NodeId, html: &str) {
    let all = doc.query_all_in(view, ".inlay.still-comes").unwrap_or_default();
    if let Some(at) = all.last() {
        // Once wide it stays so.
        if needs_room(html) {
            doc.add_class(*at, "goes-wide");
        }
        doc.set_state(*at, Comes(html.into()));
    }
}

/// After the row of an answer was drawn. One that is far out of sight has no width yet: it stands once it is laid out, and
/// anew when it is wider or narrower.
pub fn stands(doc: &mut Document, row: NodeId, thing: ThingId) {
    for at in made_in::<Inlay>(doc, row) {
        if doc.state::<Comes>(at).is_some() {
            doc.set_state(at, Of(thing));
            if doc.state::<Wide>(at).is_none() {
                doc.set_state(at, Wide(0.0));
                doc.observe_size(at, |doc, at, _| writes_on(doc, at));
            }
            writes_on(doc, at);
            continue;
        }
        if doc.state::<Wrote>(at).is_none() {
            continue;
        }
        doc.set_state(at, Of(thing));
        doc.set_state(at, Wide(0.0));
        doc.observe_size(at, |doc, at, room| {
            let was = std::mem::replace(doc.state_mut::<Wide>(at).map_or(&mut 0.0, |it| &mut it.0), room.w);
            if room.w > 0.0 && room.w.round() != was.round() {
                // Not at each step of an edge that is pulled.
                let rests = if was > 0.0 { RESTS } else { Duration::ZERO };
                hand(doc, move |n| {
                    after(n, rests, move |n| n.later(move |doc, nova| stand(doc, nova, at, room.w)));
                });
            }
        });
    }
}

fn stand(doc: &mut Document, nova: &Nova, at: NodeId, wide: f32) {
    if !doc.contains(at) || doc.state::<Wide>(at).is_none_or(|it| it.0.round() != wide.round()) {
        return;
    }
    if !has_its_file(doc, nova, at) {
        return;
    }
    let Some(wants) = wants(doc, at) else { return };
    let tiny = &seen(nova).tiny;
    match tiny.looks.get(&wants.key) {
        Some(look) => shows(doc, nova, at, wants.key, look),
        None => {
            // While it was written it already looked so.
            if let Some(last) = tiny.last.borrow().as_ref().filter(|it| it.is(wants.thing, &wants.html)) {
                stands_as(doc, nova, at, &last.look, &last.dots);
            }
            let wants = wants.clone();
            hand(doc, move |n| {
                // All of it is there.
                let ends =
                    web(n).tiny.writes.as_ref().filter(|it| it.thing == wants.thing).map(|it| (it.id, it.html.clone()));
                if let Some((id, _)) = ends.filter(|(_, html)| wants.html.starts_with(&**html)) {
                    writes_no_more(n, id);
                }
                asks(n, wants);
            });
        }
    }
    let alive = tiny.lives.iter().any(|it| it.is.page == wants.page);
    let lost = alive && place(doc, wants.page).is_none();
    if alive {
        hand(doc, move |n| {
            let was = web(n).tiny.live(wants.page).map(|it| (it.id, std::mem::replace(&mut it.is, wants.clone())));
            if let Some((id, told)) = was.and_then(|(id, was)| Some((id, wants.since(&was)?))) {
                does(n, "tells", |pages| pages.tells(id, &told, 0));
            }
            // Its row was drawn anew.
            if lost {
                wakes(n, wants, at, By::Near);
            }
        });
    }
}

/// The picture that this place wants: this page at this width, which it has also while it is out of sight, in these colours
/// and with what its file says. Of one that is still written there is one picture, the last.
fn key_of(doc: &Document, at: NodeId) -> Option<Key> {
    if doc.state::<Comes>(at).is_some() {
        return Some(key_of_written(doc.state::<Of>(at)?.0));
    }
    let wide = doc.box_size(at).w.round() as u32;
    let mut key = DefaultHasher::new();
    let data = doc.state::<Data>(at).map(|it| &it.0);
    (&doc.state::<Wrote>(at)?.0, wide, style(doc, at), data).hash(&mut key);
    (wide > 0).then(|| key.finish())
}

fn key_of_written(thing: ThingId) -> Key {
    let mut key = DefaultHasher::new();
    ("written", thing.0).hash(&mut key);
    key.finish()
}

fn wants(doc: &Document, at: NodeId) -> Option<Wants> {
    let (html, thing) = (doc.state::<Wrote>(at)?.0.clone(), doc.state::<Of>(at)?.0);
    let mut page = DefaultHasher::new();
    (&html, thing.0).hash(&mut page);
    Some(Wants {
        page: page.finish(),
        key: key_of(doc, at)?,
        html,
        style: style(doc, at),
        data: doc.state::<Data>(at).map(|it| it.0.clone()),
        wide: doc.box_size(at).w.round(),
        thing,
    })
}

/// Nova's own colours, as names an agent can use. The page stands on the ground of the talk.
fn style(doc: &Document, at: NodeId) -> String {
    let style = &doc.node(at).style().computed;
    let colour = |name| {
        let it = style.var_color(name).unwrap_or(stencil_ui::color::Rgba::WHITE).to_rgba8().0;
        format!("rgb({} {} {} / {:.2})", it[0], it[1], it[2], f32::from(it[3]) / 255.0)
    };
    let names = [
        ("ground", "--page"),
        ("words", "--words"),
        ("words2", "--words2"),
        ("quiet", "--words3"),
        ("tile", "--kind"),
        ("chosen", "--chosen"),
        ("strong", "--words"),
        ("on-strong", "--on-white"),
        ("blue", "--ask"),
        ("green", "--good"),
        ("red", "--stopped"),
        ("link", "--link"),
        ("under", "--under"),
        // As in `shown.css`: what stands alone, what it stands on, and up to four beside each other.
        ("bar", "--gauge"),
        ("bar-rest", "--to-come"),
        ("grey0", "--menu"),
        ("grey1", "--words3"),
        ("grey2", "--grip"),
        ("grey3", "--to-come"),
    ];
    let names: String = names.iter().map(|(name, of)| format!("--{name}:{};", colour(of))).collect();
    format!(":root{{{names}}}")
}

/// The still picture, or the word that there is none.
fn shows(doc: &mut Document, nova: &Nova, at: NodeId, key: Key, look: &Look) {
    // One that is alive says itself how high it is, also when no picture came of it in another look.
    if !doc.has_class(at, "inlay-lives") {
        doc.style(at).var("--high", look.high.clamp(24.0, MOST_HIGH));
        // All of a longer one is where it stands large.
        doc.toggle_class(at, "inlay-long", look.high >= MOST_HIGH);
        doc.toggle_class(at, "inlay-none", look.picture.is_none());
    }
    let Some(button) = crate::press::drawn_in(doc, at, ".inlay-use") else { return };
    let Some(picture) = &look.picture else { return };
    let comes = doc.state::<Comes>(at).is_some();
    if doc.painted::<Still>(button).is_none_or(|it| !Arc::ptr_eq(&it.of, picture)) {
        let dots = seen(nova).tiny.dots.get(&key, nova.clock).filter(|it| Arc::ptr_eq(&it.0, picture));
        let Some((_, Some(dots))) = dots else {
            // What stood there stays until it is unpacked.
            return hand(doc, move |n| unpacks(n, key));
        };
        paints(doc, nova, button, picture, dots);
        if let Some(thing) = doc.state::<Of>(at).filter(|_| comes).map(|it| it.0) {
            let html = seen(nova).tiny.written.clone();
            let last = Last { thing, html, look: look.clone(), dots: Pixels(dots.0.clone()) };
            *seen(nova).tiny.last.borrow_mut() = Some(last);
        }
    }
    if !comes {
        doc.remove_attr(button, "disabled");
    }
}

/// The picture is there in the next one of the window, and none is between.
fn paints(doc: &mut Document, nova: &Nova, button: NodeId, picture: &Arc<Packed>, Pixels(dots): &Pixels) {
    let was = doc.painted::<Still>(button).map(|it| (it.image, it.clear.clone()));
    let clear = match was {
        Some((gone, clear)) => {
            doc.remove_image(gone);
            clear
        }
        None => {
            seen(nova).tiny.stills.borrow_mut().push(button);
            vec![]
        }
    };
    let image = doc.add_image_for(button, (**dots).clone());
    doc.set_painted(button, Still { of: picture.clone(), image, wide: dots.width, high: dots.height, clear });
}

fn stands_as(doc: &mut Document, nova: &Nova, at: NodeId, look: &Look, dots: &Pixels) {
    let Some(button) = crate::press::drawn_in(doc, at, ".inlay-use") else { return };
    if let Some(picture) = look.picture.as_ref().filter(|_| doc.painted::<Still>(button).is_none()) {
        doc.style(at).var("--high", look.high.clamp(24.0, MOST_HIGH));
        paints(doc, nova, button, picture, dots);
    }
}

/// Another look, and all pages with it at once: those that are alive hear it, and of the others the old picture stays until
/// the new one is there.
pub fn looks_anew(ui: &mut Document, nova: &mut Nova) {
    let root = ui.root();
    // The new colours count from here on.
    ui.rect(root);
    let style = style(ui, root);
    web(nova).tiny.style = style;
    for at in ui.query_all(".inlay").unwrap_or_default() {
        let wide = ui.state::<Wide>(at).map_or(0.0, |it| it.0);
        if ui.state::<Comes>(at).is_some() {
            writes_on(ui, at);
        } else if wide > 0.0 {
            stand(ui, nova, at, wide);
        }
    }
}

/// What a file says that a page names is read before the page is. False: it is not known yet.
fn has_its_file(doc: &mut Document, nova: &Nova, at: NodeId) -> bool {
    let Some((name, thing)) = doc.state::<Names>(at).map(|it| it.0.clone()).zip(doc.state::<Of>(at).map(|it| it.0))
    else {
        return true;
    };
    let Some(file) = whole::file(nova, thing, &name) else {
        hand(doc, move |n| whole::asks(n, thing, &name));
        return false;
    };
    let lacks = file.why.clone();
    doc.set_state(at, Data(file.json.clone().unwrap_or_else(|| "null".into())));
    if let Some(line) = doc.parent(at).and_then(|it| crate::press::drawn_in(doc, it, ".inlay-lacks")) {
        if lacks.is_empty() {
            doc.set_attr(line, "hidden", "")
        } else {
            doc.remove_attr(line, "hidden")
        }
        doc.set_text(line, &lacks);
    }
    true
}

/// What of its file this place shows.
#[cfg(test)]
pub(super) fn holds(doc: &Document, at: NodeId) -> Option<String> {
    doc.state::<Data>(at).map(|it| it.0.to_string())
}

/// The file of these pages says something else.
pub(super) fn file_says(nova: &mut Nova, thing: ThingId, name: &str) {
    let name = name.to_owned();
    nova.later(move |doc, nova| {
        for at in doc.query_all(".inlay").unwrap_or_default() {
            let its = doc.state::<Names>(at).is_some_and(|it| *it.0 == *name)
                && doc.state::<Of>(at).is_some_and(|it| it.0 == thing);
            if its && doc.state::<Comes>(at).is_some() {
                writes_on(doc, at);
                continue;
            }
            let wide = doc.state::<Wide>(at).map_or(0.0, |it| it.0);
            if its && wide > 0.0 {
                if in_sight(doc, at) {
                    stand(doc, nova, at, wide);
                } else {
                    doc.set_state(at, Old);
                }
            }
        }
    });
}

/// Before each picture: one that comes into sight has what its file says by now.
fn catches_up(doc: &mut Document, nova: &Nova) {
    if !has_files(nova) {
        return;
    }
    for at in doc.query_all(".names-a-file").unwrap_or_default() {
        if doc.state::<Old>(at).is_some() && in_sight(doc, at) {
            doc.take_state::<Old>(at);
            let wide = doc.state::<Wide>(at).map_or(0.0, |it| it.0);
            stand(doc, nova, at, wide);
        }
    }
}

fn has_files(nova: &Nova) -> bool {
    !nova.see::<whole::Files>().0.is_empty()
}

fn in_sight(doc: &mut Document, at: NodeId) -> bool {
    let talk = doc.closest(at, ".talk-scroll").map(|it| doc.rect(it).raw());
    let its = doc.rect(at).raw();
    doc.visible(at) && talk.is_none_or(|talk| its.y < talk.y + talk.h && its.y + its.h > talk.y)
}

/// One press: beside the session, or alone and large.
fn goes_large(doc: &mut Document, button: NodeId, alone: bool) {
    let Some(at) = doc.closest(button, ".inlay") else { return };
    let title = doc.state::<Title>(at).map(|it| it.0.clone()).unwrap_or_default();
    let name = doc.state::<Names>(at).map(|it| it.0.clone()).unwrap_or_default();
    if let (Some(html), Some(thing)) = (doc.state::<Wrote>(at).map(|it| it.0.clone()), doc.state::<Of>(at)) {
        let thing = thing.0;
        open(doc, move |n| whole::opens(n, thing, &title, &name, &html, alone));
    }
}

/// The page around what is written so far hears the rest, once before the next picture.
fn writes_on(doc: &mut Document, at: NodeId) {
    let wide = doc.box_size(at).w.round();
    let Some((html, thing)) = doc.state::<Comes>(at).map(|it| it.0.clone()).zip(doc.state::<Of>(at).map(|it| it.0))
    else {
        return;
    };
    let name = doc.state::<Names>(at).map(|it| it.0.clone());
    // Nobody sees it: then nothing is drawn, and the next word asks again.
    if wide > 0.0 && in_sight(doc, at) {
        let style = style(doc, at);
        soon(doc, move |n| writes(n, thing, name.as_deref(), html, style, wide));
    }
}

fn writes(nova: &mut Nova, thing: ThingId, name: Option<&str>, html: Rc<str>, style: String, wide: f32) {
    if nova.unseen {
        return;
    }
    // Its head line comes first, and with it its file is read. What that says comes back here.
    let file = name.map(|name| whole::file(nova, thing, name).map(|it| it.json.clone()));
    let data = match (file, name) {
        (Some(None), Some(name)) => return whole::asks(nova, thing, name),
        (Some(Some(json)), _) => Some(json.unwrap_or_else(|| "null".into())),
        _ => None,
    };
    if html.trim().is_empty() {
        return;
    }
    let tiny = &mut web(nova).tiny;
    if let Some(it) = &mut tiny.writes {
        if it.thing == thing && it.style == style && it.wide == wide && html.starts_with(&*it.html) {
            (it.html, it.data) = (html, data);
            return writes_more(nova);
        }
        let id = it.id;
        tiny.writes = None;
        web(nova).close(id);
    }
    // As high as it already stood there: another look or another width takes nothing from it.
    let last = seen(nova).tiny.last.borrow().as_ref().filter(|it| it.is(thing, &html)).map(|it| it.look.high);
    let high = last.unwrap_or(0.0);
    let is = Wants { page: 0, key: key_of_written(thing), html: "".into(), style: style.clone(), data, wide, thing };
    let Some(id) = opens(nova, &is) else { return };
    web(nova).tiny.writes = Some(Writes {
        id,
        thing,
        style,
        wide,
        loaded: false,
        html,
        told: "".into(),
        knows: is.data.clone(),
        data: is.data,
        n: 0,
        busy: false,
        high,
    });
    after(nova, LONGEST, move |n| {
        if web(n).tiny.writes.as_ref().is_some_and(|it| it.id == id && !it.loaded) {
            writes_no_more(n, id);
        }
    });
}

fn writes_more(nova: &mut Nova) {
    let Some(it) = &mut web(nova).tiny.writes else { return };
    if !it.loaded || it.busy || it.told == it.html && it.knows == it.data {
        return;
    }
    let new = it.data.as_ref().filter(|new| it.knows.as_ref() != Some(new));
    let data = new.and_then(|it| serde_json::from_str(it).ok());
    (it.busy, it.told, it.knows, it.n) = (true, it.html.clone(), it.data.clone(), it.n + 1);
    let (id, n, told) = (it.id, it.n, Told { html: Some(it.html.to_string()), data, style: None });
    does(nova, "writes", |pages| pages.tells(id, &told, n));
    after(nova, GOES, move |nova| {
        if web(nova).tiny.writes.as_ref().is_some_and(|it| it.id == id && it.n == n && it.busy) {
            writes_no_more(nova, id);
        }
    });
}

fn writes_no_more(nova: &mut Nova, id: PageId) {
    if web(nova).tiny.writes.take_if(|it| it.id == id).is_some() {
        web(nova).close(id);
    }
}

/// What the page says to which the agent still writes. It has drawn what it was told: now its picture.
fn hears_written(nova: &mut Nova, id: PageId, says: &Says) {
    let Some(it) = web(nova).tiny.writes.as_mut().filter(|it| it.id == id) else { return };
    match says {
        Says::Loaded { ok: true } => {
            it.loaded = true;
            writes_more(nova);
        }
        Says::Title(title) => {
            let Some(says) = Shut::read(title).filter(|says| it.busy && says.did == it.n) else { return };
            it.high = it.high.max(says.high as f32);
            let n = it.n;
            after(nova, DRAWN, move |nova| {
                let post = nova.post();
                if web(nova).tiny.writes.as_ref().is_some_and(|it| it.id == id && it.n == n && it.busy) {
                    does(nova, "look", |pages| {
                        pages.still(id, move |bytes| post.send(move |nova| was_drawn(nova, id, n, bytes)))
                    });
                }
            });
        }
        Says::Loaded { ok: false } | Says::Failed(_) | Says::Died { .. } | Says::Hangs(true) => {
            writes_no_more(nova, id)
        }
        Says::Opened { page, .. } => web(nova).close(*page),
        _ => {}
    }
}

fn was_drawn(nova: &mut Nova, id: PageId, n: u64, bytes: Option<Vec<u8>>) {
    let Some(it) = web(nova).tiny.writes.as_mut().filter(|it| it.id == id && it.n == n && it.busy) else { return };
    it.busy = false;
    let (thing, wide, high) = (it.thing, it.wide, it.high.clamp(24.0, MOST_HIGH));
    let told = it.told.clone();
    if let Some(bytes) = bytes {
        web(nova).tiny.written = told;
        keeps(nova, key_of_written(thing), Look { high, picture: Some(Packed::new(bytes, wide, high)) });
    }
    after(nova, EACH, writes_more);
}

/// For all who have a place for it.
fn unpacks(nova: &mut Nova, key: Key) {
    let (now, post) = (nova.clock, nova.post());
    let tiny = &mut nova.quiet::<super::Web>().tiny;
    let Some(it) = tiny.looks.get(&key).and_then(|it| it.picture.clone()) else { return };
    if tiny.dots.get(&key, now).is_some_and(|(of, _)| Arc::ptr_eq(of, &it)) {
        return;
    }
    tiny.dots.put(key, (it.clone(), None), 0, now);
    std::thread::spawn(move || {
        let dots = unpacked(&it.bytes).and_then(|all| cut(all, it.wide, it.high));
        post.send(move |n| {
            let of = |look: &Look| look.picture.as_ref().is_some_and(|its| Arc::ptr_eq(its, &it));
            if !seen(n).tiny.looks.get(&key).is_some_and(of) {
                return;
            }
            let Some(dots) = dots else { return keeps(n, key, Look::default()) };
            let (now, weighs) = (n.clock, dots.0.bytes.len());
            n.quiet::<super::Web>().tiny.dots.put(key, (it, Some(dots)), weighs, now);
            stand_there(n, key);
        });
    });
}

/// Before each picture. One that stands there needs no other copy of itself. And a page in which nobody did anything gives its
/// place back once it is out of sight for as long as a tab may be: it would keep 31 MB, and where no other page is open the whole
/// engine. Gives when that is due for the next one.
pub fn rests(nova: &mut Nova) -> Option<f64> {
    let (now, alone) = (nova.clock, nova_pages::alone().as_secs_f64());
    nova.quiet::<super::Web>().tiny.dots.rests(now, |_| false);
    let passed = seen(nova).tiny.lives.iter().filter(|it| !it.seen && !it.used && !it.ends);
    let (at, id) = passed.map(|it| (it.left + alone, it.id)).min_by(|a, b| a.0.total_cmp(&b.0))?;
    if at <= now {
        ends(nova, id);
    }
    Some(at.max(now))
}

struct Still {
    of: Arc<Packed>,
    image: ImageKey,
    wide: u32,
    high: u32,
    /// The clear glass over it.
    clear: Vec<Glass>,
}

impl Painted for Still {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let (room, corners) = (cx.content.raw(), cx.radii());
        let Some(image) = cx.image(self.image) else { return };
        // At the width it was drawn for. In a narrower place its end is cut until the next one is there.
        let high = room.w * self.high as f32 / self.wide.max(1) as f32;
        cx.scene.push_clip(room, corners);
        cx.scene.image(Rect::new(room.x, room.y, room.w, high), corners, image, 1.0, Sampling::Linear);
        covers(cx, &self.clear);
        cx.scene.pop_clip();
    }
}

fn uses(doc: &mut Document, ev: &mut Event) {
    let place = doc.rect_now(ev.current).raw();
    let by = if ev.clicks == 0 { By::Keys } else { By::Press(ev.x - place.x, ev.y - place.y) };
    reaches(doc, ev.current, by);
}

fn reaches(doc: &mut Document, button: NodeId, by: By) {
    let Some(at) = doc.closest(button, ".inlay") else { return };
    if let Some(wants) = wants(doc, at) {
        soon(doc, move |n| wakes(n, wants, at, by));
    }
}

/// It wants a picture.
fn asks(nova: &mut Nova, it: Wants) {
    let tiny = &mut web(nova).tiny;
    if tiny.runs.as_ref().is_none_or(|runs| runs.is.key != it.key) {
        // What it said before that, or how it looked, nobody waits for any more.
        tiny.waits.retain(|other| other.key != it.key && (other.page, other.wide) != (it.page, it.wide));
        tiny.waits.push_back(it);
        next(nova);
    }
}

fn opens(nova: &mut Nova, is: &Wants) -> Option<PageId> {
    let small = Small {
        html: &is.html,
        style: &is.style,
        letters: LETTERS,
        wide: is.wide as u32,
        whole: false,
        data: is.data.as_deref(),
    };
    let address = small.address()?;
    #[cfg(test)]
    if let Some(n) = &mut web(nova).tiny.pretends {
        *n += 1;
        return Some(PageId(*n));
    }
    let pages = if start(nova) { web(nova).pages.clone() } else { None }?;
    let id = pages.open(AGENTS, &address);
    pages.silence(id, true);
    Some(id)
}

/// What the engine does with it.
fn does(nova: &mut Nova, _what: &str, does: impl FnOnce(&Pages)) {
    #[cfg(test)]
    web(nova).tiny.did.push(_what.into());
    if let Some(pages) = &seen(nova).pages {
        does(pages);
    }
}

fn next(nova: &mut Nova) {
    if web(nova).tiny.runs.is_some() {
        return;
    }
    let Some(is) = web(nova).tiny.waits.pop_front() else { return };
    let Some(id) = opens(nova, &is) else {
        keeps(nova, is.key, Look { high: 0.0, picture: None });
        return next(nova);
    };
    web(nova).tiny.runs = Some(Runs::new(is, id));
    comes_or_goes(nova, id);
}

fn comes_or_goes(nova: &mut Nova, id: PageId) {
    after(nova, LONGEST, move |n| {
        if web(n).tiny.of(id).is_some_and(|it| !it.loaded) {
            fails(n, id);
        }
    });
}

/// The person is at it, in this place.
fn wakes(nova: &mut Nova, is: Wants, at: NodeId, by: By) {
    let tiny = &mut web(nova).tiny;
    let page = is.page;
    if by == By::Near && tiny.failed.contains(&page) {
        return;
    }
    tiny.failed.remove(&page);
    if let Some(n) = tiny.lives.iter().position(|it| it.is.page == page) {
        let mut runs = tiny.lives.remove(n);
        // It was about to be given up.
        runs.ends = false;
        tiny.lives.push(runs);
    } else if let Some(mut runs) = tiny.runs.take_if(|it| it.is.page == page && !it.ends) {
        // It is there for its picture already.
        runs.is = is;
        tiny.lives.push(runs);
        next(nova);
    } else {
        let Some(id) = opens(nova, &is) else { return };
        web(nova).tiny.lives.push(Runs::new(is, id));
        comes_or_goes(nova, id);
    }
    let tiny = &mut web(nova).tiny;
    let Some(runs) = tiny.lives.last_mut() else { return };
    runs.at = Some(at);
    if by != By::Near {
        (runs.by, runs.used) = (by, true);
    }
    if runs.loaded {
        sits(nova, page);
    }
    // The one that was let alone the longest goes, and first of all one that nobody sees.
    let tiny = &web(nova).tiny;
    if tiny.lives.len() > ALIVE {
        let old = tiny.lives.iter().find(|it| !it.seen).unwrap_or(&tiny.lives[0]).id;
        ends(nova, old);
    }
}

fn after(nova: &mut Nova, time: Duration, does: impl FnOnce(&mut Nova) + Send + 'static) {
    if time.is_zero() {
        return does(nova);
    }
    let post = nova.post();
    _ = std::thread::spawn(move || {
        std::thread::sleep(time);
        post.send(does);
    });
}

/// True: it was said by such a page, and nobody else is to hear it.
pub fn hear(nova: &mut Nova, id: PageId, says: &Says) -> bool {
    if web(nova).tiny.writes.as_ref().is_some_and(|it| it.id == id) {
        hears_written(nova, id, says);
        return true;
    }
    let tiny = &mut web(nova).tiny;
    let live = tiny.lives.iter().any(|it| it.id == id);
    let Some(runs) = tiny.of(id) else { return false };
    let (page, thing) = (runs.is.page, runs.is.thing);
    match says {
        Says::Title(title) => {
            if let Some(says) = Shut::read(title) {
                let was = std::mem::replace(&mut runs.says, says);
                heard(nova, id, &was);
            }
        }
        Says::Loaded { ok: true } if !runs.loaded => {
            runs.loaded = true;
            if live {
                sits(nova, page);
            } else {
                after(nova, DRAWS, move |n| {
                    if web(n).tiny.runs.as_ref().is_some_and(|it| it.id == id) {
                        ends(n, id);
                    }
                });
            }
        }
        // One that does not answer has its picture again, and the next press begins anew.
        Says::Loaded { ok: false } | Says::Failed(_) | Says::Died { .. } | Says::Hangs(true) => fails(nova, id),
        // One that only sits for its picture takes the keys from nobody.
        Says::Focus(on) => {
            runs.keys = *on && live;
            runs.used |= runs.keys;
            if runs.keys {
                does(nova, "keys", |pages| pages.keyboard(Some(id)));
                nova.later(|doc, _| doc.blur());
                let pane = nova.desk.tab().and_then(|tab| tab.pane_of(View::Thing(thing)));
                pane.into_iter().for_each(|pane| nova.act(|d| d.focus_pane(pane)));
            }
        }
        // The engine already made it, and nobody wants it.
        Says::Opened { page, .. } => web(nova).close(*page),
        _ => {}
    }
    true
}

/// It is higher, the wheel was not for it, or the person said something in it.
fn heard(nova: &mut Nova, id: PageId, was: &Shut) {
    let Some(runs) = web(nova).tiny.lives.iter_mut().find(|it| it.id == id && it.shown) else { return };
    let (page, thing, high) = (runs.is.page, runs.is.thing, runs.says.high as f32);
    let wheel = (runs.says.wheel - was.wheel) as f32;
    // Who went on to the box has read what stands there, and it changes no more. Nor does a page give a command.
    let words = (runs.keys && runs.says.said.0 > was.said.0)
        .then(|| runs.says.said.1.trim_start_matches(|it: char| it == '/' || it.is_whitespace()).trim_end())
        .map(nova_model::inert)
        .filter(|it| !it.is_empty());
    let wrote = words.clone().map(|it| std::mem::replace(&mut runs.wrote, it));
    // The end of a long table, which has its place only where the page stands large.
    let opens = runs.says.opens > was.opens;
    if high != was.high as f32 || wheel != 0.0 {
        nova.later(move |doc, _| {
            let Some(at) = place(doc, page) else { return };
            doc.style(at).var("--high", high.clamp(24.0, MOST_HIGH));
            doc.toggle_class(at, "inlay-long", high >= MOST_HIGH);
            if let Some(talk) = doc.closest(at, ".talk-scroll").filter(|_| wheel != 0.0) {
                let to = doc.node(talk).scroll.y + wheel;
                doc.set_scroll(talk, 0.0, to);
            }
        });
    }
    if let Some((words, wrote)) = words.zip(wrote) {
        let text = joins(&nova.desk.paper(thing).text, &wrote, &words);
        nova.act(|d| d.typed(thing, &text));
        // One goes on writing there, and `beat` takes the keys from the page.
        nova.focus_on(crate::nova::box_id(thing), Some(usize::MAX));
    }
    if opens {
        nova.later(move |doc, _| {
            let button = place(doc, page).and_then(|at| crate::press::drawn_in(doc, at, ".inlay-ways"));
            button.into_iter().for_each(|it| goes_large(doc, it, true));
        });
    }
}

/// What stands in the box is the person's and stays. Only what the page wrote there last gives way to the next.
pub(super) fn joins(stands: &str, wrote: &str, words: &str) -> String {
    let mine = if wrote.is_empty() { stands } else { stands.strip_suffix(wrote).unwrap_or(stands) }.trim_end();
    if mine.is_empty() { words.into() } else { format!("{mine}\n{words}") }
}

/// Where the page that is alive has its place.
fn place(doc: &Document, page: Key) -> Option<NodeId> {
    let all = doc.query_all(".inlay-holds").unwrap_or_default();
    all.into_iter().find(|it| doc.state::<Lives>(*it).is_some_and(|it| it.0 == page))
}

struct Lives(Key);

/// It stands under its picture, and when it has drawn itself there the picture goes.
fn sits(nova: &mut Nova, page: Key) {
    let Some((id, at)) = web(nova).tiny.live(page).and_then(|it| Some((it.id, it.at?))) else { return };
    // As large as all else in the window. On Windows the engine hears that with its place.
    #[cfg(target_os = "macos")]
    {
        let size = f64::from(nova.desk.size()) / 100.0;
        does(nova, "size", |pages| pages.zoom(id, size));
    }
    nova.later(move |doc, nova| {
        let old = place(doc, page);
        if old != Some(at) {
            old.into_iter().for_each(|it| leaves(doc, it));
            // Its row went meanwhile. The next one that is drawn has it.
            let Some(button) = crate::press::drawn_in(doc, at, ".inlay-use") else { return };
            let hole = doc.create(Tag::Div);
            doc.add_class(hole, "inlay-hole");
            doc.insert_before(at, hole, Some(button));
            doc.add_class(at, "inlay-holds");
            doc.set_state(at, Lives(page));
            seen(nova).pages.iter().for_each(|pages| seat::sit(doc, hole, pages, id));
        }
        hand(doc, move |n| after(n, FIRST, move |n| comes(n, id)));
    });
}

/// It is there, and feels what the person did before.
fn comes(nova: &mut Nova, id: PageId) {
    let Some(runs) = web(nova).tiny.lives.iter_mut().find(|it| it.id == id) else { return };
    runs.shown = true;
    let (page, high, by) = (runs.is.page, runs.says.high as f32, std::mem::replace(&mut runs.by, By::Near));
    nova.later(move |doc, _| {
        if let Some(at) = place(doc, page) {
            doc.add_class(at, "inlay-lives");
            doc.style(at).var("--high", high.clamp(24.0, MOST_HIGH));
        }
    });
    match by {
        By::Near => {}
        By::Press(x, y) => {
            // On a Mac a page is as large as the window's points, and not as Nova's own.
            let size = if cfg!(target_os = "macos") { nova.desk.size() as f32 / 100.0 } else { 1.0 };
            does(nova, &format!("press {x} {y}"), |pages| pages.press(id, (x * size, y * size)));
        }
        By::Keys => _ = hear(nova, id, &Says::Focus(true)),
    }
}

fn leaves(doc: &mut Document, at: NodeId) {
    crate::press::drawn_in(doc, at, ".inlay-hole").into_iter().for_each(|it| doc.remove(it));
    doc.remove_class(at, "inlay-lives");
    doc.remove_class(at, "inlay-holds");
}

/// Before each picture while one is alive: who writes in the window has the keys again, one that goes out of sight leaves a
/// picture of how it stands, and with its talk it ends.
pub fn beat(doc: &mut Document, nova: &Nova) {
    catches_up(doc, nova);
    // Its answer is whole, stopped, or nowhere to be seen.
    let writes = seen(nova).tiny.writes.as_ref().map(|it| it.id);
    if let Some(id) = writes.filter(|_| doc.query_all(".inlay.still-comes").is_ok_and(|all| all.is_empty())) {
        hand(doc, move |n| writes_no_more(n, id));
    }
    let mut writes = false;
    for runs in seen(nova).tiny.lives.iter().filter(|it| it.shown && !it.ends) {
        let id = runs.id;
        let at = place(doc, runs.is.page).filter(|at| doc.visible(*at));
        let there = at.is_some_and(|at| in_sight(doc, at));
        writes |= runs.keys && doc.focused().is_some_and(|it| doc.matches(it, "textarea, input"));
        let of = runs.is.thing;
        if !there && !nova.desk.has_tab(View::Thing(of)) && nova.desk.nova() != Some(of) {
            hand(doc, move |n| closes(n, id));
        } else if there != runs.seen {
            hand(doc, move |n| {
                let now = n.clock;
                web(n).tiny.of(id).into_iter().for_each(|it| (it.seen, it.left) = (there, now));
                if !there {
                    after(n, LEFT, move |n| {
                        if web(n).tiny.of(id).is_some_and(|it| !it.seen) {
                            looks(n, id);
                        }
                    });
                }
            });
        }
    }
    if writes {
        hand(doc, |n| {
            web(n).tiny.lives.iter_mut().for_each(|it| it.keys = false);
            does(n, "no keys", |pages| pages.keyboard(None));
        });
    }
}

#[cfg(test)]
thread_local! {
    /// How often it was asked where all glass lies.
    static LOOKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Before each picture: what lies over one. The place of one that is alive is a hole in the picture of the window, and glass blurs
/// and darkens that picture alone. So below the glass its own picture is drawn into the hole, and above it all is read as anywhere.
/// Clear glass darkens too little, so below it only a hint is left, of one that is alive and of a picture that stands there.
pub fn fit(doc: &mut Document, nova: &Nova) {
    let lives = seen(nova).tiny.lives.iter().filter(|it| it.shown && !it.ends);
    let all: Vec<_> = lives.filter_map(|it| Some((it.id, place(doc, it.is.page)?))).collect();
    let mut stills = seen(nova).tiny.stills.borrow_mut();
    stills.retain(|it| doc.contains(*it));
    let stills = stills.clone();
    let rooms = if stills.is_empty() { vec![] } else { clear_rooms(doc) };
    // Almost never any lies over one, and then nobody asks for more.
    let stills: Vec<_> = stills
        .into_iter()
        .filter(|it| {
            let its = doc.rect(*it).raw();
            doc.painted::<Still>(*it).is_some_and(|it| !it.clear.is_empty()) || rooms.iter().any(|it| meet(its, *it))
        })
        .collect();
    if all.is_empty() && stills.is_empty() {
        return;
    }
    #[cfg(test)]
    LOOKED.set(LOOKED.get() + 1);
    let mut layers = vec![];
    doc.native_layers(&mut layers, &mut vec![]);
    for it in stills {
        let over = clear_over(doc, it, &layers);
        if doc.painted::<Still>(it).is_some_and(|was| was.clear != over) {
            doc.update_painted::<Still, _>(it, |it| it.clear = over);
        }
    }
    let over = over_pages(doc, &layers);
    for (id, at) in all {
        let [hole, button] = [".inlay-hole", ".inlay-use"].map(|it| crate::press::drawn_in(doc, at, it));
        let still = button.and_then(|it| doc.painted::<Still>(it));
        let still = still.map(|it| (it.image, it.high as f32 / it.wide.max(1) as f32));
        // The person did something in it since that picture was made.
        if hole.is_some_and(|hole| lies_over_small(doc, hole, &over, still)) {
            hand(doc, move |n| looks(n, id));
        }
    }
}

/// How it stands now: below what lies over it, for when its row is drawn again, and until it is there.
fn looks(nova: &mut Nova, id: PageId) {
    let Some(runs) = web(nova).tiny.lives.iter().find(|it| it.id == id) else { return };
    let (key, wide, high) = (runs.is.key, runs.is.wide, runs.says.high as f32);
    let post = nova.post();
    does(nova, "look", |pages| {
        pages.still(id, move |bytes| {
            if let Some(bytes) = bytes {
                let look = Look { high: high.clamp(24.0, MOST_HIGH), picture: Some(Packed::new(bytes, wide, high)) };
                post.send(move |n| keeps(n, key, look));
            }
        });
    });
}

/// One that only sits for a picture has none. The same page can be alive in it meanwhile, and that one stays.
fn has_place(nova: &Nova, id: PageId) -> bool {
    seen(nova).tiny.lives.iter().any(|it| it.id == id)
}

/// It gives its place back, and its last picture is made out of sight.
fn ends(nova: &mut Nova, id: PageId) {
    let Some(runs) = web(nova).tiny.of(id).filter(|it| !it.ends) else { return };
    runs.ends = true;
    let page = runs.is.page;
    after(nova, GOES, move |n| ended(n, id, None));
    let has_place = has_place(nova, id);
    nova.later(move |doc, _| {
        place(doc, page).filter(|_| has_place).into_iter().for_each(|at| leaves(doc, at));
        hand(doc, move |n| {
            let post = n.post();
            does(n, "look", |pages| pages.still(id, move |bytes| post.send(move |n| ended(n, id, bytes))));
        });
    });
}

/// Unless the person came back to it meanwhile.
fn ended(nova: &mut Nova, id: PageId, bytes: Option<Vec<u8>>) {
    if web(nova).tiny.of(id).is_some_and(|it| it.ends) {
        came(nova, id, bytes);
    }
}

/// It came to nothing, or does not answer.
fn fails(nova: &mut Nova, id: PageId) {
    let has_place = has_place(nova, id);
    let tiny = &mut web(nova).tiny;
    let Some(page) = tiny.of(id).map(|it| it.is.page) else { return };
    tiny.failed.insert(page);
    nova.later(move |doc, _| place(doc, page).filter(|_| has_place).into_iter().for_each(|at| leaves(doc, at)));
    came(nova, id, None);
}

/// Its talk is not open any more.
fn closes(nova: &mut Nova, id: PageId) {
    web(nova).tiny.lives.retain(|it| it.id != id);
    web(nova).close(id);
}

fn came(nova: &mut Nova, id: PageId, bytes: Option<Vec<u8>>) {
    let tiny = &mut web(nova).tiny;
    let live = tiny.lives.iter().position(|it| it.id == id).map(|at| tiny.lives.remove(at));
    let Some(runs) = live.or_else(|| tiny.runs.take_if(|it| it.id == id)) else { return };
    web(nova).close(id);
    let high = (runs.says.high as f32).clamp(24.0, MOST_HIGH);
    let picture = bytes.map(|bytes| Packed::new(bytes, runs.is.wide, high));
    // One that was alive keeps what it had when the engine gives nothing more.
    let had = nova.see::<super::Web>().tiny.looks.get(&runs.is.key).cloned();
    keeps(
        nova,
        runs.is.key,
        match (picture, had) {
            (None, Some(had)) => had,
            (picture, _) => Look { high: if picture.is_some() { high } else { 0.0 }, picture },
        },
    );
    next(nova);
}

/// The page lies in the corner of a larger one. `wide` and `high` are parts of the width of that.
fn cut(all: PremulBitmap, wide: f32, high: f32) -> Option<Pixels> {
    let dots = |part: f32| (part * all.width as f32).round() as u32;
    let (width, height, long) = (dots(wide).min(all.width), dots(high).min(all.height), all.width as usize * 4);
    if width == 0 || height == 0 {
        return None;
    }
    let mut bytes = Vec::with_capacity(width as usize * height as usize * 4);
    for line in all.into_bytes().chunks_exact(long).take(height as usize) {
        bytes.extend_from_slice(&line[..width as usize * 4]);
    }
    Some(Pixels(Arc::new(ImageData { width, height, format: ImageFormat::Rgba8Premul, bytes })))
}

fn keeps(nova: &mut Nova, key: Key, look: Look) {
    let tiny = &mut web(nova).tiny;
    if tiny.looks.insert(key, look).is_none() {
        tiny.arrival.push_back(key);
    }
    if tiny.arrival.len() > KEPT
        && let Some(oldest) = tiny.arrival.pop_front()
    {
        tiny.looks.remove(&oldest);
    }
    stand_there(nova, key);
}

/// Wherever this one has its place.
fn stand_there(nova: &mut Nova, key: Key) {
    nova.later(move |doc, nova| {
        let Some(look) = seen(nova).tiny.looks.get(&key) else { return };
        for at in doc.query_all(".inlay").unwrap_or_default() {
            if key_of(doc, at) == Some(key) {
                shows(doc, nova, at, key, look);
            }
        }
    });
}

#[cfg(test)]
pub(super) mod tests {
    use stencil_ui::color::Rgba8;

    use super::*;
    use crate::shown::tests::answer;
    use crate::tests::Screen;

    const PAGE: &str =
        "Try it:\n\n```page\ntitle Tip\n<body><button onclick=\"nova.say('12 percent')\">12</button>\n```\n";

    fn says(high: f64, said: (u64, &str), wheel: f64) -> Says {
        let is = serde_json::json!({ "high": high, "said": said.0, "words": said.1, "wheel": wheel }).to_string();
        Says::Title("nova ".to_owned() + &is.bytes().map(|it| format!("%{it:02X}")).collect::<String>())
    }

    fn picture_of(grey: u8) -> Vec<u8> {
        let mut bytes = vec![];
        stencil_image::encode_png(1280, 800, &vec![Rgba8([grey, grey, grey, 255]); 1280 * 800], &mut bytes).unwrap();
        bytes
    }

    /// As if there was an engine: this page is open there for its picture.
    fn opens(s: &mut Screen, id: PageId) {
        let at = s.one(".inlay");
        let is = wants(&s.window.ui, at).expect("it has a place");
        web(&mut s.window.nova).tiny.runs = Some(Runs::new(is, id));
    }

    fn stand(text: &str) -> Screen {
        stand_in(answer(text))
    }

    /// Each stands there as a picture, and the engine gives the next ones numbers from 11 on.
    fn stand_in(s: Screen) -> Screen {
        stand_in_with(s, 140.0, 40)
    }

    fn stand_in_with(mut s: Screen, high: f32, grey: u8) -> Screen {
        looks_like(&mut s, [640.0, high], &picture_of(grey));
        s
    }

    /// Each small page in there has this picture, as if it had been made: so wide and high it stands in the corner of one that is
    /// 1280 wide.
    pub fn looks_like(s: &mut Screen, [wide, high]: [f32; 2], picture: &[u8]) {
        s.run(300.0);
        web(&mut s.window.nova).tiny.pretends = Some(10);
        // A talk follows its end until the person turns the wheel.
        if s.all(".inlay").iter().any(|it| s.window.ui.rect_now(*it).raw().w == 0.0) {
            s.wheel(".talk-scroll", -1e6);
        }
        s.until("it is laid out", |s| s.all(".inlay").iter().all(|it| s.window.ui.rect_now(*it).raw().w > 0.0));
        for at in s.all(".inlay") {
            let key = key_of(&s.window.ui, at).unwrap();
            let picture = Some(Packed::new(picture.to_vec(), wide, high));
            keeps(&mut s.window.nova, key, Look { high, picture });
        }
        s.until("each has its picture", |s| s.all(".inlay-use[disabled]").is_empty());
        s.run(300.0);
    }

    /// The talk goes up by so much, so that its end goes on behind what stands at the box. That can cover the middle of it.
    pub fn goes_up(s: &mut Screen, by: f32) {
        let [x, y, wide, _] = s.rect(s.one(".talk-scroll"));
        let (x, y, mods) = (x + wide / 2.0, y + 40.0, Default::default());
        let (phase, momentum) = Default::default();
        s.does(stencil_ui::InputEvent::Wheel { x, y, dx: 0.0, dy: -by, precise: true, phase, momentum, mods });
        s.run(600.0);
    }

    /// The pointer lies on the small page, and it is alive: a hole in the picture of the window, in which the system shows it.
    pub fn comes_alive(s: &mut Screen, high: f64) -> NodeId {
        struct Below;
        impl stencil_ui::NativeView for Below {
            fn kind(&self) -> &'static str {
                "page"
            }
        }
        let [x, y, ..] = s.rect(s.one(".inlay-use"));
        let y = y.max(s.rect(s.one(".talk-scroll"))[1] + 60.0);
        let (pointer, mods) = Default::default();
        // The pointer may lie there since the wheel was turned. No engine answers here, so on a slow machine the page that it woke then
        // has failed by now, and only one that comes anew wakes it once more.
        s.does(stencil_ui::InputEvent::PointerMove { x: 1.0, y: 1.0, pointer, mods });
        s.run(200.0);
        web(&mut s.window.nova).tiny.failed.clear();
        s.does(stencil_ui::InputEvent::PointerMove { x: x + 20.0, y: y + 20.0, pointer, mods });
        s.run(200.0);
        // Another look gave it another one.
        let id = alive(s)[0];
        loads_as_high(s, id, high);
        let hole = s.one(".inlay-hole");
        s.window.ui.set_painted(hole, super::super::glass::Hole::default());
        s.window.ui.native_slot_or_embed(hole, || Box::new(Below));
        s.run(600.0);
        hole
    }

    fn did(s: &mut Screen) -> Vec<String> {
        let all = std::mem::take(&mut web(&mut s.window.nova).tiny.did);
        all.into_iter().filter(|it| it != "size").collect()
    }

    fn hears(s: &mut Screen, id: u32, news: Says) {
        assert!(hear(&mut s.window.nova, PageId(id), &news));
        s.run(48.0);
    }

    /// Its program is there, and has said how high it is.
    fn loads(s: &mut Screen, id: u32) {
        loads_as_high(s, id, 140.0);
    }

    fn loads_as_high(s: &mut Screen, id: u32, high: f64) {
        hears(s, id, says(high, (0, ""), 0.0));
        hears(s, id, Says::Loaded { ok: true });
        s.until("it stands there", |s| seen(&s.window.nova).tiny.lives.iter().any(|it| it.id.0 == id && it.shown));
        s.run(100.0);
    }

    fn alive(s: &Screen) -> Vec<u32> {
        seen(&s.window.nova).tiny.lives.iter().map(|it| it.id.0).collect()
    }

    /// What the system shows at this dot: the window, and through its hole the page below it.
    fn on_screen(image: &stencil_ui::gfx::Image, x: u32, y: u32, page: u8) -> [u8; 3] {
        let [r, g, b, there] = image.pixel(x, y).0;
        let mix = |it: u8| (u32::from(it) * u32::from(there) + u32::from(page) * (255 - u32::from(there))) / 255;
        [r, g, b].map(|it| mix(it) as u8)
    }

    /// Words in there that can hardly be read on what lies behind them.
    fn hardly_read(s: &mut Screen, image: &stencil_ui::gfx::Image, panel: NodeId, page: u8) -> Vec<String> {
        use stencil_ui::color::Rgb8;
        use stencil_ui::css::Property;
        let [left, top, wide, high] = s.rect(panel);
        let (mut wrong, mut read) = (vec![], 0);
        for node in s.window.ui.query_all_in(panel, "*").unwrap() {
            let [x, y, w, h] = s.seen(node);
            let doc = &s.window.ui;
            let says: String = doc
                .children(node)
                .iter()
                .filter(|it| doc.node(**it).is_text())
                .map(|it| doc.text_content(*it))
                .collect();
            let inside = x >= left && y >= top && x + w <= left + wide + 1.0 && y + h <= top + high + 1.0;
            let hidden = std::iter::successors(Some(node), |it| doc.parent(*it))
                .any(|it| doc.node(it).style().computed.number(Property::Opacity) == Some(0.0));
            if says.trim().is_empty() || w < 4.0 || h < 4.0 || !inside || hidden {
                continue;
            }
            let mut all = HashMap::<[u8; 3], (u32, [u32; 3])>::new();
            for (x, y) in (y as u32..(y + h) as u32)
                .step_by(2)
                .flat_map(|y| (x as u32..(x + w) as u32).step_by(2).map(move |x| (x, y)))
            {
                let dot = on_screen(image, x, y, page);
                let (many, sum) = all.entry(dot.map(|it| it / 4)).or_default();
                *many += 1;
                sum.iter_mut().zip(dot).for_each(|(sum, it)| *sum += u32::from(it));
            }
            let (many, sum) = all.into_values().max_by_key(|it| it.0).unwrap();
            let ground = sum.map(|it| (it / many) as u8);
            let [r, g, b, there] = doc.node(node).style().computed.color(Property::Color).to_rgba8().0;
            let ink = std::array::from_fn(|n| {
                let (ink, there) = (u32::from([r, g, b][n]), u32::from(there));
                ((ink * there + u32::from(ground[n]) * (255 - there)) / 255) as u8
            });
            let is = Rgb8(ink).contrast(Rgb8(ground));
            read += 1;
            if is < 4.5 {
                wrong.push(format!("{says:?}: {ink:?} on {ground:?} has {is:.2}"));
            }
        }
        assert!(read > 0, "there are words in it");
        wrong
    }

    /// Where a page is alive the window's picture has a hole, and the kit blurs and darkens that picture alone. So what opened over
    /// it was no glass at all there, and its words lay on those of the page.
    #[test]
    fn whatever_opens_over_a_white_small_page_can_be_read() {
        whatever_opens_can_be_read(255);
    }

    #[test]
    fn whatever_opens_over_a_black_small_page_can_be_read() {
        whatever_opens_can_be_read(0);
    }

    fn whatever_opens_can_be_read(page: u8) {
        const SAYS: &str = "say Two are on it.\\n\\n```page\\ntitle Tip\\n<body><p>12</p>\\n```";
        const HELPERS: &str = "help a asks Explore | Hotels in Oslo | Find three.\nhelp a behind\nhelp b asks Explore | Letters of the tax office | Read them.\nhelp b behind";
        type Opens = fn(&mut Screen);
        let list: Opens = |s| {
            s.press(".crew-switch");
            s.until("the list", |s| !s.all(".over-view.open .crew-glass").is_empty());
        };
        let plan: Opens = |s| s.press(".step-now");
        let runs: Opens = |s| s.press(".over-sign");
        let menu: Opens = |s| s.press("[id^=model-]");
        let nothing: Opens = |_| ();
        let aside: Opens = |s| {
            s.press("[data-does=minimize]");
            s.run(600.0);
            s.press(".crew-switch");
        };
        let all: [(&str, String, Opens, &[&str]); 7] = [
            (
                "two questions",
                format!("{SAYS}\nalso Which paper? White, Cream\nfree How many? 6, 12"),
                nothing,
                &[".over-card"],
            ),
            (
                "helpers over a line",
                format!("{HELPERS}\n{SAYS}\nchoose Which paper? White, Cream"),
                aside,
                &[".over-view.open", ".aside-line"],
            ),
            ("helpers", format!("{HELPERS}\n{SAYS}\nhold"), list, &[".over-view.open"]),
            (
                "a plan",
                format!("plan Read the code, Mend it, Run the checks\n{SAYS}\nhold"),
                plan,
                &[".over-view.open"],
            ),
            ("what runs on", format!("behind npm run dev => Ready on port 3000\n{SAYS}"), runs, &[".over-view.open"]),
            ("a question", format!("{SAYS}\nchoose Which paper? White, Cream"), nothing, &[".question-place"]),
            ("a menu", SAYS.into(), menu, &[".models"]),
        ];
        let mut wrong = vec![];
        for (what, steps, opens, panels) in all {
            let mut s = Screen::new();
            // In a wide window a plan has its place at the side.
            s.window.ui.set_viewport(if what == "a plan" { 860.0 } else { 1440.0 }, 900.0, 1.0);
            s.say(&steps);
            s.until("its page", |s| !s.all(".inlay").is_empty());
            let mut s = stand_in_with(s, 560.0, page);
            s.wheel(".talk-scroll", 1e6);
            s.run(600.0);
            goes_up(&mut s, 160.0);
            opens(&mut s);
            s.run(600.0);
            for alive in [false, true] {
                if alive {
                    // The engine has made its picture for this look too.
                    looks_like(&mut s, [640.0, 560.0], &picture_of(page));
                    let hole = comes_alive(&mut s, 560.0);
                    let [x, y, ..] = s.rect(hole);
                    let y = y.max(s.rect(s.one(".talk-scroll"))[1] + 60.0);
                    let image = s.image();
                    assert_eq!(image.pixel(x as u32 + 30, y as u32 + 30).0[3], 0, "{what}: the page is seen");
                }
                for look in nova_desk::Ground::ALL {
                    s.window.nova.act(|d| _ = d.set("frame", look.key()));
                    s.run(300.0);
                    s.shot(&format!("over-page-{what}-{page}-{alive}-{}", look.key()));
                    let image = s.image();
                    for panel in panels {
                        let node = s.one(panel);
                        let ([_, y, _, h], [_, from, _, high]) = (s.rect(node), s.rect(s.one(".inlay")));
                        assert!(y < from + high && from < y + h, "{what}, {panel}: it lies over the page");
                        let hardly = hardly_read(&mut s, &image, node, page);
                        if !hardly.is_empty() {
                            wrong.push(format!("{what}, {panel}, alive {alive}, page {page}, {look:?}: {hardly:?}"));
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Clear glass keeps the contrast of what lies below it. So over a white page a list was black with a light patch in it, and one
    /// thought that it was broken.
    #[test]
    fn a_list_over_a_white_small_page_has_one_calm_ground() {
        for is_alive in [false, true] {
            let mut s = Screen::new();
            s.window.ui.set_viewport(1440.0, 900.0, 1.0);
            s.say(
                "help a asks Explore | Hotels in Oslo | Find three.\nhelp a behind\nsay One is on it.\\n\\n```page\\ntitle Tip\\n<body><p>12</p>\\n```\nhold",
            );
            s.until("its page", |s| !s.all(".inlay").is_empty());
            let mut s = stand_in_with(s, 560.0, 255);
            s.wheel(".talk-scroll", 1e6);
            s.run(600.0);
            s.press(".crew-switch");
            s.until("the list", |s| !s.all(".over-view.open .crew-glass").is_empty());
            s.run(600.0);
            if is_alive {
                comes_alive(&mut s, 560.0);
            }
            let mut wrong = vec![];
            for look in nova_desk::Ground::ALL {
                s.window.nova.act(|d| _ = d.set("frame", look.key()));
                s.run(300.0);
                assert_eq!(s.all(".inlay-hole").len(), usize::from(is_alive), "{look:?}: it is as it was");
                let image = s.image();
                let ([x, y, wide, _], [_, to, ..]) = (s.rect(s.one(".over-view.open")), s.rect(s.one(".box")));
                let [_, from, _, high] = s.rect(s.one(".inlay"));
                let end = from + high;
                assert!(y + 30.0 < end && end < to, "the page ends behind the list: {y}, {end}, {to}");
                // Between the names and the times nothing is said.
                let at = (x + wide * 0.62) as u32;
                let grounds = || (y as u32 + 4..to as u32 - 4).map(|y| image.pixel(at, y).0[1]);
                let (dark, light) = (grounds().min().unwrap(), grounds().max().unwrap());
                if light - dark > 32 {
                    wrong.push(format!("{look:?}: from {dark} to {light}"));
                }
            }
            assert!(wrong.is_empty(), "alive {is_alive}: {wrong:#?}");
        }
    }

    /// As long as no clear glass lies over it, nobody asks before each picture where all glass is.
    #[test]
    fn a_small_page_costs_nothing_while_no_clear_glass_lies_over_it() {
        let asked = || LOOKED.with(std::cell::Cell::get);
        let mut s = stand_in_with(stand(PAGE), 140.0, 255);
        s.run(300.0);
        let none = asked();
        s.run(300.0);
        s.wheel(".talk-scroll", -40.0);
        _ = s.image();
        assert_eq!(asked(), none);
    }

    /// Only what lies below the glass is covered, wherever it was scrolled to, and nothing when the glass is gone.
    #[test]
    fn a_small_page_is_whole_again_when_the_glass_over_it_goes() {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        let long = "Much to read.\\n\\n".repeat(20);
        s.say(&format!(
            "help a asks Explore | Hotels in Oslo | Find three.\nhelp a behind\nsay {long}```page\\ntitle Tip\\n<body><p>12</p>\\n```\nhold"
        ));
        s.until("its page", |s| !s.all(".inlay").is_empty());
        let mut s = stand_in_with(s, 560.0, 255);
        s.wheel(".talk-scroll", 1e6);
        s.run(600.0);
        // So white is the page from above to below, where no list says anything.
        let white = |s: &mut Screen| {
            let ([x, y, wide, high], [_, top, ..]) = (s.rect(s.one(".inlay")), s.rect(s.one(".talk-scroll")));
            let to = s.rect(s.one(".box"))[1];
            let image = s.image();
            let rows = (y.max(top + 80.0) as u32..(y + high).min(to) as u32).step_by(4);
            rows.map(|y| image.pixel((x + wide * 0.62) as u32, y).0[1]).collect::<Vec<_>>()
        };
        let clear = |s: &Screen| s.window.ui.painted::<Still>(s.one(".inlay-use")).map(|it| it.clear.clone()).unwrap();
        let (before, was) = (white(&mut s), clear(&s));
        s.press(".crew-switch");
        s.until("the list", |s| !s.all(".over-view.open .crew-glass").is_empty());
        s.run(600.0);
        assert_ne!(clear(&s), was);
        for by in [0.0, -120.0] {
            goes_up(&mut s, -by);
            let list = s.rect(s.one(".over-view.open"))[1];
            let y = s.rect(s.one(".inlay"))[1].max(s.rect(s.one(".talk-scroll"))[1] + 80.0);
            // The soft ground over the box begins there, when the talk goes on below it.
            let (above, below) = (((list - 110.0 - y) / 4.0) as usize, ((list + 24.0 - y) / 4.0) as usize);
            let all = white(&mut s);
            assert!(above > 10 && all[..above].iter().all(|it| *it > 240), "{by}: above the list it is white: {all:?}");
            assert!(all[below..].iter().all(|it| *it < 60), "{by}: below it is not: {all:?}");
        }
        s.wheel(".talk-scroll", 1e6);
        s.press(".crew-switch");
        s.until("it went", |s| s.all(".over-view.open .crew-glass").is_empty());
        s.run(900.0);
        assert_eq!((white(&mut s), clear(&s)), (before, was));
    }

    /// With another look it gets another picture, made in another page. When that one is done, or fails, the one that the person is
    /// at stays where it is: it was gone from under the pointer each time.
    #[test]
    fn a_page_that_is_alive_stays_while_its_next_picture_is_made() {
        for ends in [Says::Loaded { ok: true }, Says::Failed("No.".into())] {
            let mut s = stand(PAGE);
            s.over(s.one(".inlay-use"));
            s.run(100.0);
            loads(&mut s, 11);
            s.window.nova.act(|d| _ = d.set("frame", nova_desk::Ground::ALL[3].key()));
            s.run(300.0);
            let makes = web(&mut s.window.nova).tiny.runs.as_ref().map(|it| it.id.0).expect("its next picture");
            assert_ne!(makes, 11);
            hears(&mut s, makes, ends);
            s.until("that one is through", |s| {
                seen(&s.window.nova).tiny.runs.as_ref().is_none_or(|it| it.id.0 != makes || it.ends)
            });
            s.run(300.0);
            assert_eq!((alive(&s), s.all(".inlay-hole").len(), s.all(".inlay-lives").len()), (vec![11], 1, 1));
            let high = s.rect(s.one(".inlay"))[3];
            assert_eq!((high, s.all(".inlay-none").len()), (140.0, 0), "nor is it said that it cannot be shown");
        }
    }

    /// One goes to "Next" and presses at once: that press counts, where it was, and only once.
    #[test]
    fn the_first_press_on_a_small_page_counts_though_it_is_not_there_yet() {
        let mut s = stand(PAGE);
        let button = s.one(".inlay-use");
        let [x, y, ..] = s.rect(button);
        s.press_at(x + 40.0, y + 25.0, stencil_ui::PointerButton::Primary);
        s.run(100.0);
        assert_eq!((alive(&s), did(&mut s)), (vec![11], vec![]), "it is on its way");
        assert_eq!(s.all(".inlay-lives").len(), 0, "and its picture stands there meanwhile");
        loads(&mut s, 11);
        assert_eq!(did(&mut s), ["press 40 25"]);
        assert_eq!((s.all(".inlay-lives").len(), s.all(".inlay-hole").len()), (1, 1));
        assert_eq!(s.rect(s.one(".inlay"))[3], 140.0, "nothing moves");
        // The pointer over it is enough, and presses nothing.
        let mut s = stand(PAGE);
        let button = s.one(".inlay-use");
        s.over(button);
        s.run(100.0);
        loads(&mut s, 11);
        assert_eq!((alive(&s), did(&mut s)), (vec![11], vec![]));
        // With a key it has the keys.
        let mut s = stand(PAGE);
        let button = s.one(".inlay-use");
        s.window.ui.click(button);
        s.run(100.0);
        loads(&mut s, 11);
        assert_eq!(did(&mut s), ["keys"]);
    }

    /// The pointer lies still, and one scrolls: a page that passes under it is not begun, and one that stays there is. The
    /// kit holds still what is under the pointer until a scroll has rested for 100 ms.
    #[test]
    fn a_scroll_past_a_small_page_does_not_wake_it() {
        let much = |n| "Much to read.\n\n".repeat(n);
        let mut s = stand(&format!("{}{PAGE}\n{}", much(20), much(60)));
        let button = s.one(".inlay-use");
        s.over(s.one(".talk-scroll"));
        let talk = s.middle(s.one(".talk-scroll")).1;
        // As the real window does with every picture: what is under the pointer now?
        let scrolls = |s: &mut Screen, by: f32| {
            s.wheel(".talk-scroll", by);
            s.window.ui.update_hover();
        };
        for _ in 0..3 {
            let by = s.middle(button).1 - talk;
            scrolls(&mut s, by);
            assert!((s.middle(button).1 - talk).abs() < 2.0, "it is under the pointer");
            scrolls(&mut s, 600.0);
            s.run(200.0);
            s.window.ui.update_hover();
            assert_eq!(alive(&s), [0; 0], "nobody came to it");
        }
        let by = s.middle(button).1 - talk;
        scrolls(&mut s, by);
        s.run(200.0);
        s.window.ui.update_hover();
        s.until("it stays there", |s| alive(s) == [11]);
    }

    /// It stands at the top of a long answer, or beside a pane that grows: it has its picture each time.
    #[test]
    fn a_small_page_far_up_in_a_long_answer_gets_its_picture() {
        let mut s = answer(&format!("{PAGE}\n{}", "Much to read.\n\n".repeat(300)));
        web(&mut s.window.nova).tiny.pretends = Some(10);
        s.run(400.0);
        // Its row is drawn anew meanwhile, as in a talk that is opened at its end.
        web(&mut s.window.nova).tiny.looks.clear();
        let (row, thing) = (s.one(".row-answer"), crate::talk::tests::thing(&s));
        stands(&mut s.window.ui, row, thing);
        s.until("its picture is made", |s| seen(&s.window.nova).tiny.runs.is_some());
        let first = seen(&s.window.nova).tiny.runs.as_ref().unwrap().is.wide;
        came(&mut s.window.nova, PageId(11), Some(picture_of(40)));
        s.window.ui.set_viewport(560.0, 900.0, 1.0);
        s.wheel(".talk-scroll", -1e6);
        s.until("and one for the narrower place", |s| seen(&s.window.nova).tiny.runs.is_some());
        assert!(seen(&s.window.nova).tiny.runs.as_ref().unwrap().is.wide < first);
    }

    /// Its dots are 4 MB. They are made away from the window, and go when it stands there and nobody needed them for a while.
    #[test]
    fn the_picture_of_a_small_page_is_unpacked_elsewhere_and_packed_while_nobody_needs_it() {
        let mut s = Screen::new();
        // Its engine has it too, for who comes back to it.
        s.say(&format!("say {}", PAGE.trim_end().replace('\n', "\\n")));
        s.until("its place", |s| s.all(".inlay").len() == 1 && s.window.nova.desk.running().is_empty());
        let mut s = stand_in(s);
        let there = |s: &Screen| s.all(".inlay-use:not([disabled])").len();
        let dots = |s: &Screen| seen(&s.window.nova).tiny.dots.len();
        assert_eq!((there(&s), dots(&s)), (1, 1));
        s.jump(crate::lately::STAYS + 1.0);
        assert_eq!((there(&s), dots(&s)), (1, 0));
        s.press("#new-tab");
        s.run(400.0);
        assert_eq!(there(&s), 0);
        s.press_with(s.all(".tab")[0], stencil_ui::PointerButton::Primary);
        s.until("it stands there again", |s| there(s) == 1);
        assert_eq!((dots(&s), seen(&s.window.nova).tiny.pretends), (1, Some(10)), "no page began anew for it");
        assert_eq!(super::super::small::UNPACKED.get(), 0, "the window waits for none");
    }

    /// At step 7 one reads on below, or looks into another tab, and comes back.
    #[test]
    fn a_small_page_stays_as_it_was_left_while_its_talk_is_open() {
        let mut s = stand(&format!("{PAGE}\n{}", "Much to read.\n\n".repeat(120)));
        let button = s.one(".inlay-use");
        s.over(button);
        s.run(100.0);
        loads(&mut s, 11);
        s.wheel(".talk-scroll", 1e6);
        s.until("a picture of how it stands", |s| seen(&s.window.nova).tiny.did.iter().any(|it| it == "look"));
        assert_eq!((alive(&s), seen(&s.window.nova).closed.len()), (vec![11], 0));
        s.wheel(".talk-scroll", -1e6);
        s.run(300.0);
        assert_eq!((alive(&s), s.all(".inlay-lives").len()), (vec![11], 1), "the very same page");
        // Its talk is closed, and with it the page.
        let tab = s.window.nova.desk.tab().unwrap().id;
        s.window.nova.act(|d| {
            d.new_tab(nova_desk::Strip::Agent);
            d.close_tab(tab);
        });
        s.until("it is over", |s| alive(s).is_empty());
        assert_eq!(seen(&s.window.nova).closed, [PageId(11)]);
    }

    /// The pointer went over it on its way to something else, and nobody did anything in it. It slept there for as long as its talk
    /// was open, with 31 MB, and kept the whole engine for itself. One in which somebody did something stays as they left it.
    #[test]
    fn a_small_page_that_the_pointer_only_passed_goes_after_half_an_hour_out_of_sight() {
        for used in [false, true] {
            let mut s = stand(&format!("{PAGE}\n{}", "Much to read.\n\n".repeat(120)));
            let button = s.one(".inlay-use");
            s.over(button);
            s.run(100.0);
            loads(&mut s, 11);
            if used {
                // The engine says that the person pressed there.
                hears(&mut s, 11, Says::Focus(true));
            }
            s.over_nothing();
            s.wheel(".talk-scroll", 1e6);
            s.run(300.0);
            s.jump(1_790.0);
            s.run(300.0);
            assert_eq!(alive(&s), [11], "somebody may come back to it");
            s.jump(20.0);
            s.run(300.0);
            if used {
                assert_eq!(alive(&s), [11], "what they did there is gone");
                continue;
            }
            s.until("its place is free again", |s| alive(s).is_empty());
            assert_eq!(seen(&s.window.nova).closed, [PageId(11)]);
            s.wheel(".talk-scroll", -1e6);
            s.run(300.0);
            let high = s.rect(s.one(".inlay"))[3];
            assert_eq!((high, s.all(".inlay-none").len(), s.all(".inlay-lives").len()), (140.0, 0, 0), "its picture");
            let button = s.one(".inlay-use");
            s.over(button);
            s.run(100.0);
            loads(&mut s, 12);
            assert_eq!(alive(&s), [12], "and it is there again for who comes to it");
        }
    }

    #[test]
    fn several_small_pages_are_alive_and_the_one_let_alone_longest_is_given_up_first() {
        let one = |n: usize| format!("```page\n<body><button>{n}</button>\n```\n\n");
        let mut s = stand(&(0..ALIVE + 1).map(one).collect::<String>());
        s.window.ui.set_viewport(1440.0, 1800.0, 1.0);
        s.run(300.0);
        let all = s.all(".inlay-use");
        for (n, button) in all.iter().enumerate().take(ALIVE) {
            s.over(*button);
            s.run(100.0);
            loads(&mut s, 11 + n as u32);
        }
        assert_eq!(s.all(".inlay-lives").len(), ALIVE, "none puts another one back");
        assert!(seen(&s.window.nova).closed.is_empty());
        s.over(all[ALIVE]);
        s.until("the first one is given up", |s| !alive(s).contains(&11));
        assert_eq!(alive(&s).len(), ALIVE);
        assert_eq!(seen(&s.window.nova).closed, [PageId(11)]);
    }

    #[test]
    fn a_small_page_that_hangs_has_its_picture_again_and_begins_anew_with_the_next_press() {
        let mut s = stand(PAGE);
        let button = s.one(".inlay-use");
        s.over(button);
        s.run(100.0);
        loads(&mut s, 11);
        hears(&mut s, 11, Says::Hangs(true));
        s.run(100.0);
        assert_eq!((alive(&s).len(), s.all(".inlay-hole").len(), s.all(".inlay-none").len()), (0, 0, 0));
        assert_eq!(seen(&s.window.nova).closed, [PageId(11)]);
        let [x, y, ..] = s.rect(button);
        s.press_at(x + 10.0, y + 10.0, stencil_ui::PointerButton::Primary);
        s.run(100.0);
        loads(&mut s, 12);
        assert_eq!(did(&mut s), ["press 10 10"]);
    }

    #[test]
    fn a_small_page_stands_as_a_picture_and_without_an_engine_it_says_so() {
        let mut s = answer(PAGE);
        s.run(300.0);
        assert_eq!(s.all(".inlay-none").len(), 1);
        assert_eq!(s.each(".part-title"), ["Tip"]);
        opens(&mut s, PageId(901));
        assert!(hear(&mut s.window.nova, PageId(901), &says(140.0, (1, "Buy it"), 0.0)));
        came(&mut s.window.nova, PageId(901), Some(picture_of(40)));
        s.run(100.0);
        let [.., high] = s.rect(s.one(".inlay"));
        assert_eq!((high, s.all(".inlay-none").len()), (140.0, 0));
        assert!(web(&mut s.window.nova).closed.contains(&PageId(901)), "no engine runs for a picture");
        assert_eq!(s.window.nova.desk.paper(crate::talk::tests::thing(&s)).text, "", "nobody pressed");
        // An empty page, and one that is too long, stand there as they were written.
        for text in ["```page\n```\n".to_owned(), format!("```page\n{}\n```\n", "x".repeat(300_000))] {
            assert!(answer(&text).all(".inlay").is_empty());
        }
    }

    /// Never sent, never over what the person wrote, and what it wrote before gives way.
    #[test]
    fn what_a_small_page_says_stands_in_the_box_behind_the_persons_own_words() {
        assert_eq!(joins("", "", "12 percent"), "12 percent");
        assert_eq!(joins("Thanks.", "", "12 percent"), "Thanks.\n12 percent");
        assert_eq!(joins("Thanks.\n12 percent", "12 percent", "15 percent"), "Thanks.\n15 percent");
        let mut s = stand(PAGE);
        s.types("Thanks.");
        let button = s.one(".inlay-use");
        s.over(button);
        s.run(100.0);
        loads(&mut s, 11);
        let thing = crate::talk::tests::thing(&s);
        let field = s.one(&format!("#{}", crate::nova::box_id(thing)));
        for (n, words) in [(1, "12 percent"), (2, " /15 percent")] {
            // The engine says that the person pressed there, and then what the page says to it.
            assert!(hear(&mut s.window.nova, PageId(11), &Says::Focus(true)));
            hears(&mut s, 11, says(140.0, (n, words), 0.0));
            s.run(100.0);
            assert_eq!(s.window.ui.focused(), Some(field), "one writes on there");
            assert_eq!(did(&mut s), ["keys", "no keys"]);
        }
        assert_eq!(s.window.nova.desk.paper(thing).text, "Thanks.\n15 percent");
        assert!(s.all(".row-mine").is_empty(), "nothing is sent by itself");
        assert_eq!(s.window.ui.input_value(field), "Thanks.\n15 percent");
        // Back in the box, what stands there is what one read.
        hears(&mut s, 11, says(140.0, (3, "Buy it"), 0.0));
        s.run(100.0);
        assert_eq!(s.window.nova.desk.paper(thing).text, "Thanks.\n15 percent");
    }

    #[test]
    fn a_page_that_hangs_makes_way_for_the_next_one_and_takes_no_keys_for_its_picture() {
        let mut s = answer(PAGE);
        s.run(300.0);
        opens(&mut s, PageId(904));
        let runs = web(&mut s.window.nova).tiny.runs.as_mut().unwrap();
        runs.loaded = true;
        hear(&mut s.window.nova, PageId(904), &Says::Focus(true));
        assert!(!web(&mut s.window.nova).tiny.runs.as_ref().unwrap().keys, "nobody pressed it");
        ends(&mut s.window.nova, PageId(904));
        s.until("its turn is over", |s| seen(&s.window.nova).tiny.runs.is_none());
        assert!(web(&mut s.window.nova).closed.contains(&PageId(904)), "and nothing of it goes on");
    }

    #[test]
    fn a_page_grows_up_to_a_height_and_its_picture_is_cut_to_it() {
        let all =
            PremulBitmap { width: 1280, height: 800, pixels: vec![stencil_ui::color::PremulRgba8([9; 4]); 1280 * 800] };
        let Pixels(it) = cut(all, 0.5, 0.1).expect("a picture");
        assert_eq!((it.width, it.height, it.bytes.len()), (640, 128, 640 * 128 * 4));
        let mut s = answer(PAGE);
        s.run(300.0);
        opens(&mut s, PageId(903));
        hear(&mut s.window.nova, PageId(903), &says(9_000.0, (0, ""), 0.0));
        came(&mut s.window.nova, PageId(903), Some(picture_of(40)));
        s.run(100.0);
        assert_eq!(s.rect(s.one(".inlay"))[3], MOST_HIGH);
    }

    /// An answer on its way: this much of it is here.
    fn comes_so_far(s: &mut Screen, text: &str) {
        let at = s.all("#on-its-way").first().copied().unwrap_or_else(|| {
            let (row, at) = (s.one(".row-answer"), s.window.ui.create(Tag::Div));
            s.window.ui.set_attr(at, "id", "on-its-way");
            s.window.ui.append(row, at);
            at
        });
        crate::talk::rows::say(&mut s.window.ui, at, text, Some(""));
        s.frame();
    }

    /// Code of more than 64 lines comes in parts. A page is one thing.
    #[test]
    fn a_long_page_on_its_way_is_never_code() {
        let mut s = answer("OK");
        for lines in [3, 10, 70, 71, 140] {
            let page: String = (0..lines).map(|n| format!("<p>Line {n}</p>\n")).collect();
            comes_so_far(&mut s, &format!("So it goes:\n\n```page\ntitle Lines\n{page}"));
            assert_eq!(s.all("#on-its-way .code").len(), 0, "after {lines} lines");
            assert_eq!(s.all("#on-its-way .inlay").len(), 1, "after {lines} lines");
        }
        assert_eq!(s.each("#on-its-way .part-title"), ["Lines"]);
    }

    /// With each word that comes it stays the very same place, and all that is there of it goes to one page out of sight.
    #[test]
    fn a_page_on_its_way_is_one_place_and_one_page_that_grows() {
        let mut s = answer("OK");
        web(&mut s.window.nova).tiny.pretends = Some(10);
        let far = |lines: usize| -> String { (0..lines).map(|n| format!("<p>Line {n}</p>\n")).collect() };
        let comes = |s: &mut Screen, lines| {
            let text = format!("So it goes:\n\n```page\ntitle Lines\n{}", far(lines));
            comes_so_far(s, &text);
            let (row, thing) = (s.one("#on-its-way"), crate::talk::tests::thing(s));
            stands(&mut s.window.ui, row, thing);
            s.run(48.0);
        };
        comes(&mut s, 3);
        let place = s.one("#on-its-way .inlay");
        comes(&mut s, 10);
        s.until("a page for it", |s| seen(&s.window.nova).tiny.writes.is_some());
        let id = seen(&s.window.nova).tiny.writes.as_ref().unwrap().id;
        for lines in [70, 71, 140] {
            comes(&mut s, lines);
            assert_eq!(s.one("#on-its-way .inlay"), place, "it was made anew after {lines} lines");
            assert_eq!(seen(&s.window.nova).tiny.writes.as_ref().unwrap().id, id, "one page for all of it");
        }
        // Told once it is there, and then not before it has drawn that.
        hears(&mut s, id.0, Says::Loaded { ok: true });
        let writes = |s: &Screen| {
            let it = seen(&s.window.nova).tiny.writes.as_ref().unwrap();
            (it.n, it.told.len(), it.html.len())
        };
        let whole = far(140).len();
        assert_eq!(writes(&s), (1, whole, whole));
        comes(&mut s, 150);
        assert_eq!(writes(&s).0, 1, "it still draws");
        assert_eq!(s.all(".inlay-use:not([disabled])").len(), 0, "nobody presses in half a page");
        // The person stops it there.
        let all = s.one("#on-its-way");
        s.window.ui.remove(all);
        s.until("nothing runs for it any more", |s| seen(&s.window.nova).tiny.writes.is_none());
        assert_eq!(seen(&s.window.nova).closed, [id]);
    }

    /// Its file is read when its head line is there, so no word of the page stands there without its numbers.
    #[test]
    fn a_page_on_its_way_has_what_its_file_says() {
        let mut s = answer("OK");
        web(&mut s.window.nova).tiny.pretends = Some(10);
        let thing = crate::talk::tests::thing(&s);
        let folder = crate::files::works_in(&s.window.nova, thing).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("rooms.json"), r#"{"open":3}"#).unwrap();
        let comes = |s: &mut Screen, page: &str| {
            comes_so_far(s, &format!("So it goes:\n\n```page\ndata rooms.json\n{page}"));
            let row = s.one("#on-its-way");
            stands(&mut s.window.ui, row, thing);
            s.run(48.0);
        };
        comes(&mut s, "");
        s.until("its file", |s| whole::file(&s.window.nova, thing, "rooms.json").is_some());
        assert!(seen(&s.window.nova).tiny.writes.is_none(), "there is no word of the page yet");
        comes(&mut s, "<p>{open} still open</p>\n");
        s.until("a page for it", |s| seen(&s.window.nova).tiny.writes.is_some());
        let knows = |s: &Screen| seen(&s.window.nova).tiny.writes.as_ref().and_then(|it| it.knows.clone());
        assert_eq!(knows(&s).as_deref(), Some(r#"{"open":3}"#), "it begins with it");
        // And while it is written the file can change.
        let id = seen(&s.window.nova).tiny.writes.as_ref().unwrap().id;
        hears(&mut s, id.0, Says::Loaded { ok: true });
        web(&mut s.window.nova).tiny.writes.as_mut().unwrap().busy = false;
        std::fs::write(folder.join("rooms.json"), r#"{"open":20}"#).unwrap();
        s.until("what it says now", |s| knows(s).as_deref() == Some(r#"{"open":20}"#));
        assert_eq!(seen(&s.window.nova).tiny.writes.as_ref().unwrap().id, id, "in the same page");
    }

    /// The whole window goes into another look, and the pages with it.
    #[test]
    fn a_small_page_takes_the_new_look_and_its_old_picture_stays_until_then() {
        let mut s = stand(PAGE);
        let was = wants(&s.window.ui, s.one(".inlay")).unwrap();
        assert!(s.window.nova.act(|d| d.set("frame", nova_desk::Ground::Dusk.key())));
        s.until("a picture in the new look is asked for", |s| seen(&s.window.nova).tiny.runs.is_some());
        let now = seen(&s.window.nova).tiny.runs.as_ref().unwrap().is.clone();
        assert!(now.html == was.html && now.style != was.style, "{}", now.style);
        assert_eq!(s.all(".inlay-use:not([disabled])").len(), 1, "the old one stands there meanwhile");
    }

    /// The twelve example pages of the kit are looked at in these colours, so they are those of the window.
    #[test]
    fn the_examples_of_the_kit_have_the_colours_of_the_window() {
        let looks = include_str!("../../../crates/nova-pages/tests/pages/kit/looks.txt");
        let mut s = Screen::new();
        let now: String = nova_desk::Ground::ALL
            .iter()
            .map(|ground| {
                s.window.nova.act(|d| d.set("frame", ground.key()));
                s.run(400.0);
                format!("{} {}\n", ground.key(), seen(&s.window.nova).tiny.style)
            })
            .collect();
        assert_eq!(now, looks);
        let kit = include_str!("../../../crates/nova-pages/src/kit/kit.css");
        for name in now.split("--").skip(1).filter_map(|it| it.split(':').next()) {
            assert!(kit.contains(&format!("var(--{name}")), "nobody uses {name}");
        }
    }
}
