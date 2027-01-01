//! What the box offers behind the caret and in its empty line. `nova_desk::Near` decides what; Tab takes it. It is there in
//! the picture of the letter that brought it, it moves nothing, and it does not move itself: one types too often for that.

use nova_desk::{Help, Hint, Is, Near};
use nova_model::{ItemId, ThingId};
use stencil_ui::{Document, InputEvent, NodeId, ui};

use super::names;
use crate::nova::Nova;
use crate::press::hand;
use crate::start::Icon;

/// With less room than this behind the caret nothing is offered.
const ROOM: f32 = 28.0;

/// Kept at the field, because Tab may come before the next picture.
#[derive(Default)]
struct Offers {
    near: Near,
    /// How much larger everything is drawn (`Nova::larger`), since the last picture.
    larger: f32,
    words: bool,
    next: Option<(ItemId, String)>,
    /// The latest answer in this talk, so typing right after it rejects an offer that arrives a moment later.
    after: Option<ItemId>,
    /// Something was typed after this answer. That was no, and it is not offered again.
    gone: Option<ItemId>,
    /// Clear slips are put right. How long the text was at the last letter, and what was put right last.
    slips: bool,
    long: usize,
    mended: Option<Mended>,
    /// The text after what Nova itself puts into it for the person: a word that they took, or one put right.
    puts: Option<String>,
}

/// A word that was put right by itself.
struct Mended {
    from: usize,
    was: String,
    is: String,
    /// Where the caret stood after it, as long as nothing was typed since and the person did not take it back.
    fresh: Option<usize>,
}

/// What to say next, if that stands in the box now.
pub fn next(doc: &Document, field: Option<NodeId>, nova: &Nova, thing: ThingId) -> Option<(ItemId, String)> {
    let gone = field.and_then(|field| doc.state::<Offers>(field)).and_then(|it| it.gone);
    nova.desk.next(thing).filter(|(id, _)| Some(*id) != gone)
}

pub fn keep(doc: &mut Document, field: NodeId, nova: &Nova, thing: ThingId, next: Option<(ItemId, String)>) {
    if doc.state::<Offers>(field).is_none() {
        doc.set_state(field, Offers::default());
    }
    let after = (0..nova.desk.rows(thing)).rev().find_map(|i| {
        nova.desk
            .row(thing, i)
            .filter(|row| matches!(row.is, Is::Words { .. } | Is::Head { .. }))
            .map(|row| row.id.item)
    });
    if let Some(it) = doc.state_mut::<Offers>(field) {
        (it.words, it.slips, it.next, it.after) = (nova.desk.offers_words(), nova.desk.helps(Help::Slips), next, after);
    }
}

/// Puts this into the text of the box for the person.
fn puts(doc: &mut Document, field: NodeId, over: std::ops::Range<usize>, word: &str) -> bool {
    let mut text = doc.input_value(field).to_owned();
    text.replace_range(over.clone(), word);
    doc.state_mut::<Offers>(field).into_iter().for_each(|it| it.puts = Some(text.clone()));
    doc.replace_misspelling(field, over, word)
}

/// At a field while something is pasted into it.
struct Pastes(bool);

/// Words of the clipboard go where the keyboard is. One letter of them looks as if it was typed, so the field is told.
pub fn pastes(doc: &mut Document, words: String) {
    let field = doc.focused();
    field.into_iter().for_each(|it| _ = doc.set_state(it, Pastes(true)));
    doc.handle_input(InputEvent::Paste(words));
    field.and_then(|it| doc.state_mut::<Pastes>(it)).into_iter().for_each(|it| it.0 = false);
}

/// How the words that are new in the box came there.
pub enum Came {
    /// Nova itself put them there for the person.
    Ours,
    Pasted,
    /// As they look: see `by_hand`.
    Typed,
}

pub fn came(doc: &mut Document, field: NodeId, text: &str) -> Came {
    if doc.state::<Pastes>(field).is_some_and(|it| it.0) {
        return Came::Pasted;
    }
    let ours = doc.state_mut::<Offers>(field).and_then(|it| it.puts.take()).is_some_and(|it| it == text);
    if ours { Came::Ours } else { Came::Typed }
}

/// The desk hears what stands in the box. By hand a letter comes after the other. What comes at once was pasted, let go
/// there, brought back or filled in, and nobody learns from that.
pub fn says(nova: &mut Nova, thing: ThingId, text: &str, came: Came, caret: usize) {
    let was = nova.desk.paper(thing).text.to_owned();
    let caret = Some(caret);
    let by_hand = match came {
        Came::Ours => true,
        Came::Pasted => false,
        Came::Typed => by_hand(&was, text),
    };
    nova.act(|d| {
        if by_hand {
            d.typed_by_hand_at(thing, text, caret);
        } else {
            d.typed_at(thing, text, caret);
        }
    });
}

/// Whether one letter at most is new.
fn by_hand(was: &str, text: &str) -> bool {
    let same = |a: &mut dyn Iterator<Item = char>, b: &mut dyn Iterator<Item = char>| {
        a.zip(b).take_while(|(a, b)| a == b).count()
    };
    let before = same(&mut was.chars(), &mut text.chars());
    let left = was.chars().count().min(text.chars().count()) - before;
    let after = same(&mut was.chars().rev(), &mut text.chars().rev()).min(left);
    text.chars().count() - before - after <= 1
}

/// Something was typed.
pub fn typed(doc: &mut Document, field: NodeId) {
    mends(doc, field);
    if let Some(it) = doc.state_mut::<Offers>(field) {
        it.gone = it.next.take().map(|(id, _)| id).or(it.after).or(it.gone);
    }
}

/// A space ended a word. One that was pasted or brought back is none that was just written.
fn mends(doc: &mut Document, field: NodeId) {
    let input = doc.node(field).input();
    let (long, caret) = (input.value().len(), input.caret());
    let still = caret == input.anchor() && input.preedit().is_none();
    let Some(it) = doc.state::<Offers>(field).filter(|it| it.slips && still && long == it.long + 1) else {
        doc.state_mut::<Offers>(field).into_iter().for_each(|it| it.long = long);
        return;
    };
    let hint = it.near.mends(input.value(), caret);
    let was = hint.as_ref().map(|hint| input.value()[hint.over.clone()].to_owned());
    // What the person wanted back stays as it is.
    let no = |hint: &Hint| {
        it.mended.as_ref().is_some_and(|old| old.from == hint.over.start && Some(&old.was) == was.as_ref())
    };
    let hint = hint.filter(|hint| !no(hint));
    if let Some(it) = doc.state_mut::<Offers>(field) {
        it.long = long;
        it.mended.iter_mut().for_each(|old| old.fresh = None);
    }
    let Some((hint, was)) = hint.zip(was) else { return };
    let (from, after) = (hint.over.start, caret - hint.over.end);
    if puts(doc, field, hint.over, &hint.word) {
        let caret = from + hint.word.len() + after;
        put_caret(doc, field, caret);
        if let Some(it) = doc.state_mut::<Offers>(field) {
            it.long = long + hint.word.len() - was.len();
            it.mended = Some(Mended { from, was, is: hint.word, fresh: Some(caret) });
        }
    }
}

/// Spelling ranges and input.caret() use bytes. The selection setter counts characters.
fn put_caret(doc: &mut Document, field: NodeId, byte: usize) {
    let at = doc.input_value(field)[..byte].chars().count();
    doc.select_input_range(field, at, at);
}

/// The backspace right after a word was put right brings back what was written. False: it takes a letter away as ever.
pub fn takes_back(doc: &mut Document, field: NodeId) -> bool {
    let input = doc.node(field).input();
    let (caret, anchor) = (input.caret(), input.anchor());
    let Some(it) = doc.state_mut::<Offers>(field).and_then(|it| it.mended.as_mut()) else { return false };
    if it.fresh.take() != Some(caret) || caret != anchor {
        return false;
    }
    let (over, was) = (it.from..it.from + it.is.len(), it.was.clone());
    let caret = caret - it.is.len() + was.len();
    if !puts(doc, field, over, &was) {
        return false;
    }
    put_caret(doc, field, caret);
    true
}

/// Tab. False when nothing was offered, and then the keyboard goes on to what comes next.
pub fn take(doc: &mut Document, field: NodeId, thing: ThingId) -> bool {
    if doc.input_value(field).is_empty() {
        let next = doc.state::<Offers>(field).and_then(|it| it.next.clone());
        next.inspect(|(_, words)| doc.insert_input_text(field, words)).is_some()
    } else if let Some((hint, _)) = offered(doc, field) {
        let word = hint.puts(doc.input_value(field));
        hand(doc, move |n| n.desk.word_was(thing, true));
        puts(doc, field, hint.over, &word)
    } else {
        false
    }
}

fn offered(doc: &mut Document, field: NodeId) -> Option<(Hint, [f32; 3])> {
    let input = doc.node(field).input();
    let hint = doc.state::<Offers>(field).filter(|it| it.words)?.near.hint(input.value(), input.caret())?;
    Some((hint, behind(doc, field)?))
}

/// What was put right a moment ago, as it was. It stands there until the next letter, and the backspace brings it back.
fn before(doc: &mut Document, field: NodeId) -> Option<(String, [f32; 3])> {
    let caret = doc.node(field).input().caret();
    let was = doc.state::<Offers>(field)?.mended.as_ref().filter(|it| it.fresh == Some(caret))?.was.clone();
    Some((was, behind(doc, field)?))
}

/// The place behind the caret, in the middle of its line, and its room, when there is some and nothing is chosen.
fn behind(doc: &mut Document, field: NodeId) -> Option<[f32; 3]> {
    let input = doc.node(field).input();
    let caret = input.caret();
    if caret != input.anchor() || input.preedit().is_some() || doc.focused() != Some(field) {
        return None;
    }
    let larger = doc.state::<Offers>(field)?.larger;
    let around = doc.rect(field).raw();
    let lines = doc.field_lines(field);
    let line = lines.iter().rfind(|line| line.stops.first().is_some_and(|it| it.0 <= caret))?;
    // Behind the caret, which is one wide, so that both are seen.
    let x = (line.stops.iter().find(|it| it.0 == caret)?.1 - around.x) / larger + 1.0;
    let room = around.w / larger - 20.0 - x;
    (room > ROOM).then_some([x, (line.rect.y + line.rect.h / 2.0 - around.y) / larger, room])
}

/// Nothing is written behind the caret.
pub fn at_end(doc: &Document, field: NodeId) -> bool {
    let input = doc.node(field).input();
    input.caret() == input.anchor() && input.caret() == input.value().len()
}

type QuietLayout = ((u64, u64), bool, f32, f32, f32);

/// The quiet letters behind the caret.
#[derive(Default)]
pub struct Quiet {
    seen: Option<QuietLayout>,
}

impl Quiet {
    /// Another talk, other files or a switch: what is shown is worked out again.
    pub fn stale(&mut self) {
        self.seen = None;
    }

    pub fn fit(&mut self, doc: &mut Document, field: NodeId, quiet: NodeId, nova: &Nova, thing: ThingId) {
        let (wide, larger) = (doc.rect(field).raw().w, nova.larger());
        let now = (doc.field_generations(field), doc.focused() == Some(field), wide, doc.node(field).scroll.y, larger);
        if self.seen.replace(now) == Some(now) {
            return;
        }
        if let Some(it) = doc.state_mut::<Offers>(field).filter(|it| it.words || it.slips) {
            it.near.read(&nova.desk, thing);
            it.larger = larger;
        }
        names::looks(doc, field, nova, thing);
        names::grounds(doc, field, larger);
        let (was, hint) = match before(doc, field) {
            None => (None, if names::open(doc, field) { None } else { offered(doc, field) }),
            was => (was, None),
        };
        if hint.is_some() && !nova.desk.word_seen(thing) {
            hand(doc, move |n| n.desk.word_was(thing, false));
        }
        if let Some([x, y, room]) = was.as_ref().map(|it| it.1).or(hint.as_ref().map(|it| it.1)) {
            let mut style = doc.style(quiet);
            style.var("--x", &format!("{x}px")).var("--y", &format!("{y}px")).var("--room", &format!("{room}px"));
        }
        ui!(retain doc, quiet =>
            <div class="quiet" aria-hidden="true">
                if let Some((was, _)) = &was { <i:arrow-left class="small"/><span class="fades">{was}</span> }
                if let Some((hint, _)) = &hint {
                    if hint.rest.is_none() { <i:arrow-right class="small"/> }
                    <span class="fades">{hint.rest.as_ref().unwrap_or(&hint.word)}</span>
                }
            </div>
        );
    }
}
