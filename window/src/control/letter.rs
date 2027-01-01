//! The box in which the person writes a letter: a new one, an answer, one to all, or one that goes on to somebody else. Its
//! words lie at the engine that has the mailbox (`nova_desk::wrote`), and nothing goes without a press on Send.

use std::fs;
use std::path::PathBuf;

use nova_desk::came::{Id, One};
use nova_desk::notice::About;
use nova_desk::through::At as Asked;
use nova_desk::wrote::{Letter, fits};
use nova_desk::{Desk, Need, words};
use nova_model::wrote::{Begins, HOLDS, Says, Stage, address_of, name_of};
use nova_model::{DecisionId, Ms};
use stencil_kit::MenuItem;
use stencil_ui::{Document, DropOp, Event, Key, NodeId, ui};
use uuid::Uuid;

use super::{At, Mine, Only, Page, change, table};
use crate::nova::Nova;
use crate::press::{drawn, hand, press, taken, typing};
use crate::start::Icon;
use crate::{clock, float::Under, moving};

const TO: &str = "letter-to";
const CC: &str = "letter-cc";
const BCC: &str = "letter-bcc";
const ABOUT: &str = "letter-subject";
pub const TEXT: &str = "letter-text";
/// Of the letters that lie there so many stand over the list at first.
const FEW: usize = 3;

/// What the page knows of the letters that one writes.
#[derive(Default)]
pub struct Writing {
    /// The box that one is in.
    pub at: Option<Uuid>,
    /// One began it in this box, and it had no line of its own yet.
    new: bool,
    /// Who else reads along stands there, though nobody is named yet.
    more: bool,
    /// The field for which names are looked up, and the one among them that one went to with the arrows.
    names: Option<(&'static str, Option<usize>)>,
    /// All that lie there show.
    all: bool,
}

/// The names in such a field. A comma in quotes or between the signs around an address parts nothing.
fn people(text: &str) -> Vec<String> {
    parts(text).into_iter().map(|it| it.trim().to_owned()).filter(|it| !it.is_empty()).collect()
}

fn parts(text: &str) -> Vec<&str> {
    let (mut all, mut from, mut quoted, mut inside) = (vec![], 0, false, false);
    for (at, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '<' if !quoted => inside = true,
            '>' if !quoted => inside = false,
            ',' | ';' | '\n' if !quoted && !inside => {
                all.push(&text[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    all.push(&text[from..]);
    all
}

/// To whom it goes, as one says it: "Ada Byron", "Ada Byron and 2 more".
fn whom(it: &Says) -> String {
    let all: Vec<_> = it.to.iter().chain(&it.cc).chain(&it.bcc).collect();
    match all.split_first() {
        None => "Nobody yet".into(),
        Some((one, [])) => name_of(one).into(),
        Some((one, rest)) => format!("{} and {} more", name_of(one), rest.len()),
    }
}

fn of_field<'a>(it: &'a mut Says, field: &str) -> Option<&'a mut Vec<String>> {
    match field {
        TO => Some(&mut it.to),
        CC => Some(&mut it.cc),
        BCC => Some(&mut it.bcc),
        _ => None,
    }
}

/// The letter that such a line is about, when one can write to those it names.
pub fn of_line(d: &Desk, is: table::Is) -> Option<Id> {
    let id = match is {
        table::Is::Talk(id) => id,
        table::Is::Asks(Asked::Need(Need::Decision(card))) => of_card(d, card)?,
        _ => return None,
    };
    d.writes_to(id).map(|_| id)
}

fn of_card(d: &Desk, card: DecisionId) -> Option<Id> {
    d.came().talks().find(|it| it.card == Some(card)).map(|it| it.id)
}

/// The box comes, with the keys in it. False: nobody can write from here now.
pub fn begins(nova: &mut Nova, how: Begins, of: Option<Id>) -> bool {
    let had = of.and_then(|of| nova.desk.came().of(of)).filter(|_| how != Begins::Forward);
    if had.is_some_and(|it| it.deaf) {
        nova.tell("Nobody reads an answer to this");
        return false;
    }
    // Where only one gets it there are no others.
    let how = if how == Begins::All && had.is_some_and(|it| it.others == Some(0)) { Begins::Answer } else { how };
    let id = change(nova, |page, d| {
        let had = d.writing().count();
        let id = d.begin_letter(how, of)?;
        shows(page, d, id);
        page.letter.new = d.writing().count() > had;
        Some(id)
    });
    if id.is_some() {
        nova.focus_on(if matches!(how, Begins::New | Begins::Forward) { TO } else { TEXT }, None);
    }
    id.is_some()
}

/// The box of the answer, with what its agent wrote at the end of what stands there. Nothing goes out.
pub fn answers_with(nova: &mut Nova, of: Id) {
    let Some(words) = nova.desk.made_of(About::Talk(of)).map(str::to_owned) else { return };
    if !begins(nova, Begins::Answer, Some(of)) {
        return;
    }
    let text = change(nova, |page, d| {
        let id = page.letter.at?;
        d.type_letter(id, |it| {
            let had = it.text.trim_end();
            it.text = if had.is_empty() { words } else { format!("{had}\n\n{words}") };
        });
        Some(d.letter(id)?.it.says.text.clone())
    });
    // A field that stood there already hears only of what was changed elsewhere.
    if let Some(text) = text {
        nova.later(move |doc, _| {
            if let Some(field) = words_of(doc).filter(|it| doc.input_value(*it) != text) {
                doc.set_input_value(field, &text);
            }
        });
    }
    nova.focus_on(TEXT, Some(usize::MAX));
}

/// To the letter of a card. False: its service takes only one answer, and that has its own field.
pub fn begins_at_card(nova: &mut Nova, card: DecisionId) -> bool {
    let of = of_card(&nova.desk, card).filter(|id| nova.desk.writes_to(*id).is_some());
    of.is_some() && begins(nova, Begins::Answer, of)
}

/// The new letter from the button and from C. Where that is not possible, one line says why.
pub fn new(nova: &mut Nova) {
    if !begins(nova, Begins::New, None)
        && nova.desk.came().feeds().iter().any(|it| it.kind == nova_model::brain::Kind::Mail)
    {
        nova.tell("The computer with your mailbox does not answer, or its Nova is too old to write letters");
    }
}

/// Under the letter that it answers, or by itself where that is not in the list.
fn shows(page: &mut Page, d: &Desk, id: Uuid) {
    let Some(it) = d.letter(id) else { return };
    let of = it.of.or_else(|| Some(Id { on: it.on, n: it.it.talk? })).filter(|of| d.came().of(*of).is_some());
    match of {
        Some(of) => table::reads(page, d, of),
        None => (page.open, page.reads, page.field) = (Some(At::Letter(id)), false, None),
    }
    page.letter = Writing { at: Some(id), all: page.letter.all, ..Writing::default() };
}

/// The box that stands under this letter: the one that one is in, or the answer that one began once.
pub fn under<'a>(d: &'a Desk, page: &Page, of: Id) -> Option<&'a Letter> {
    let here = page.letter.at.and_then(|id| d.letter(id)).filter(|it| it.is_draft() && !it.is_soon());
    here.filter(|it| it.of == Some(of) || it.on == of.on && it.it.talk == Some(of.n)).or_else(|| d.letter_to(of))
}

fn leaves(nova: &mut Nova, id: Uuid) {
    change(nova, |page, d| {
        d.leave_letter(id);
        page.letter.at = None;
        page.letter.names = None;
        if page.open == Some(At::Letter(id)) {
            page.closes();
        }
    });
    nova.later(|doc, _| super::inbox(doc));
}

fn throws(nova: &mut Nova, id: Uuid) {
    change(nova, |page, d| {
        d.drop_letter(id);
        page.letter.at = None;
        if page.open == Some(At::Letter(id)) {
            page.closes();
        }
    });
    nova.later(|doc, _| super::inbox(doc));
}

/// Which letter stands in the box, and since when by the clock of the pictures.
struct Stands(Uuid, f64);

/// The letter in whose box the button went down.
struct Down(Uuid);

/// So long after another letter came into the box a press is for the one before.
const MEANT: f64 = 500.0;

/// The press on Send, of a key or of the pointer. It counts only for the letter that one saw.
fn presses(doc: &mut Document, ev: &Event, id: Uuid) {
    let (root, now) = (doc.root(), doc.now);
    let down = doc.take_state::<Down>(root).is_none_or(|it| it.0 == id);
    let stands = doc.state::<Stands>(root).is_some_and(|it| it.0 == id && now - it.1 >= MEANT);
    // A screen reader presses without a pointer, and nothing else stood there for it.
    if stands && (down || ev.clicks == 0) {
        hand(doc, move |n| sends(n, id));
    }
}

/// It goes on to the next one, as after Clear.
fn sends(nova: &mut Nova, id: Uuid) {
    let goes = change(nova, |page, d| {
        let goes = d.send_letter(id);
        let answers = d.letter(id).filter(|it| goes && it.it.begins != Begins::Forward).and_then(|it| it.of);
        if let Some(here) = page.here().filter(|is| answers.is_some() && of_line(d, *is) == answers) {
            page.passes(d, here);
        }
        goes
    });
    if goes {
        return nova.later(|doc, _| super::inbox(doc));
    }
    let nobody = nova.desk.letter(id).is_some_and(|it| it.it.says.to.is_empty() && !it.begins);
    if nobody {
        nova.focus_on(TO, None);
    }
}

/// Back into its box, which stands there again with all that was in it.
fn back(nova: &mut Nova, id: Uuid) {
    change(nova, |page, d| {
        d.take_letter_back(id);
        shows(page, d, id);
        page.letter.new = true;
    });
    nova.later(move |doc, _| {
        doc.set_state(doc.root(), Comes { id, since: doc.now, typed: String::new() });
        lands(doc);
    });
}

/// This letter is on its way back into its box, and the keys belong there. Its engine says first that it did not go.
struct Comes {
    id: Uuid,
    since: f64,
    /// What one typed on before the box was there.
    typed: String,
}

/// So long what one types waits for the box, and after the second one the keys stay where they are then.
const TYPED: f64 = 2_000.0;
const LATE: f64 = 10_000.0;

/// Where its words stand. One that is on its way out has a field of the same name.
fn words_of(doc: &Document) -> Option<NodeId> {
    let all = doc.query_all(&format!("#{TEXT}")).unwrap_or_default();
    all.into_iter().find(|it| doc.closest(*it, ".bye").is_none())
}

/// The keys go to the end of its words, as soon as its box stands there.
fn lands(doc: &mut Document) {
    let (root, now) = (doc.root(), doc.now);
    let Some(field) = words_of(doc) else { return };
    let stands = doc.state::<Stands>(root).map(|it| it.0);
    if doc.state::<Comes>(root).is_none_or(|it| Some(it.id) != stands) {
        return;
    }
    let Some(Comes { id, since, typed }) = doc.take_state(root) else { return };
    // Whoever writes somewhere else by now stays there.
    if now - since > LATE || doc.focused().is_some_and(|it| it != field && doc.matches(it, "textarea, input")) {
        return;
    }
    if !typed.is_empty() {
        let text = doc.input_value(field).to_owned() + &typed;
        doc.set_input_value(field, &text);
        hand(doc, move |n| n.act(|d| d.type_letter(id, |it| it.text = text)));
    }
    doc.focus(field);
    doc.select_input_range(field, usize::MAX, usize::MAX);
}

/// While one writes a letter, each key that is a letter is for it, wherever the keys are. And what gives away, clears or puts
/// off never does that beside a letter that stands open, also when one only came by it. True: it is for the letter.
pub fn hears(doc: &mut Document, ev: &mut Event) -> bool {
    let (root, now) = (doc.root(), doc.now);
    let on_a_button = doc.focused().is_some_and(|it| doc.matches(it, "button"));
    let letter = match ev.key {
        Some(Key::Char(' ')) if on_a_button => return false,
        Some(Key::Char(it)) => Some(it),
        Some(Key::Backspace | Key::Delete) => None,
        _ => return false,
    };
    lands(doc);
    if let Some(comes) = doc.state_mut::<Comes>(root).filter(|it| now - it.since < TYPED) {
        match letter {
            Some(it) => comes.typed.push(it),
            None => _ = comes.typed.pop(),
        }
        ev.prevent();
        return true;
    }
    let Some(field) = words_of(doc) else { return false };
    let away = letter.is_none_or(|it| matches!(it.to_ascii_lowercase(), 's' | 'e' | 'l'));
    if !away && doc.closest(field, ".letter.mine").is_none() {
        return false;
    }
    doc.focus(field);
    true
}

/// The last one that is held, and when Send was pressed for it.
pub fn held(d: &Desk) -> Option<(Ms, Uuid)> {
    let at = |it: &Letter| it.soon.or(matches!(it.it.stage, Stage::Holds(_)).then_some(it.until - HOLDS));
    d.writing().filter_map(|it| Some((at(it)?, it.it.id))).max()
}

pub fn takes_back(nova: &mut Nova, id: Uuid) {
    back(nova, id);
}

/// These go with it, as they are now. Those for a mailbox on another computer go there first, and their size is said before.
fn attaches(nova: &mut Nova, id: Uuid, all: Vec<PathBuf>) {
    for path in all {
        let name = path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
        let Ok(about) = fs::metadata(&path) else {
            nova.tell(format!("Nova cannot read {name}"));
            continue;
        };
        if about.is_dir() {
            nova.tell(format!("{name} is a folder. Only files go with a letter."));
            continue;
        }
        if !nova.act(|d| d.letter_holds(id, &name, about.len())) {
            continue;
        }
        let text = path.to_string_lossy().into_owned();
        if !nova.desk.is_letter_far(id) {
            nova.act(|d| d.give_letter(id, text, None));
            continue;
        }
        let post = nova.post();
        std::thread::spawn(move || {
            let data = fs::read(&path);
            post.send(move |n: &mut Nova| match data {
                Ok(data) => n.act(|d| d.give_letter(id, text, Some(data))),
                Err(_) => n.tell(format!("Nova cannot read {name}")),
            });
        });
    }
}

fn chooses(nova: &mut Nova, id: Uuid) {
    let dialog = stencil_platform::OpenDialog { multiple: true, ..Default::default() };
    nova.choose(dialog, move |n, all| attaches(n, id, all));
}

fn over(doc: &mut Document, ev: &mut Event) {
    if ev.kinds.files > 0 {
        doc.add_class(ev.current, "takes");
        lets_go(doc, ev);
        ev.set_drop_operation(Some(DropOp::Copy));
        ev.stop();
    }
}

/// The window took them as long as they were beside the box.
fn lets_go(doc: &mut Document, ev: &Event) {
    if let Some(window) = doc.closest(ev.current, ".window-takes") {
        doc.remove_class(window, "window-takes");
    }
    moving::brought_ends(doc, None);
}

fn dropped(doc: &mut Document, ev: &mut Event, id: Uuid) {
    doc.remove_class(ev.current, "takes");
    if let Some(files) = ev.data.take().map(|it| it.files).filter(|it| !it.is_empty()) {
        lets_go(doc, ev);
        ev.stop();
        hand(doc, move |n| attaches(n, id, files));
    }
}

/// What stands in a field of names is in the letter, and the last of them is looked for.
fn names(nova: &mut Nova, id: Uuid, field: &'static str, text: &str) {
    let all = people(text);
    let last = parts(text).last().map(|it| it.trim().to_owned()).unwrap_or_default();
    nova.act(|d| {
        d.type_letter(id, |it| {
            if let Some(to) = of_field(it, field) {
                *to = all;
            }
        });
        // A whole address needs no other one.
        d.look_for_names(if last.contains('>') { "" } else { &last });
    });
    let names = Some((field, None)).filter(|_| !last.is_empty());
    if nova.see::<Mine>().0.borrow().letter.names != names {
        change(nova, |page, _| page.letter.names = names);
    }
}

/// Those that are looked for now, without who is in the letter already.
fn found<'a>(d: &'a Desk, it: &Letter, field: &str) -> Vec<&'a String> {
    let mut says = it.it.says.clone();
    // What one types is no name yet.
    if let Some(all) = of_field(&mut says, field) {
        all.pop();
    }
    let had: Vec<_> = says.to.iter().chain(&says.cc).chain(&says.bcc).map(|it| address_of(it)).collect();
    d.names_found().iter().filter(|it| !had.contains(&address_of(it))).collect()
}

/// One is in this field. The names stand only under that one.
fn stands_in(nova: &mut Nova, id: Uuid, field: &'static str) {
    if nova.see::<Mine>().0.borrow().letter.at != Some(id) {
        change(nova, |page, _| page.letter.at = Some(id));
    }
    if nova.see::<Mine>().0.borrow().letter.names.is_some_and(|it| it.0 != field) {
        change(nova, |page, _| page.letter.names = None);
    }
}

fn picks(doc: &mut Document, ev: &Event, id: Uuid, field: &'static str) {
    let name = doc.attr(ev.current, "data-name").and_then(|it| Some(it.text()?.into_owned()));
    if let Some(name) = name {
        takes(doc, id, field, &name);
    }
}

/// This one, in place of what one typed of it.
fn takes(doc: &mut Document, id: Uuid, field: &'static str, name: &str) {
    let Some(at) = drawn(doc, &format!("#{field}")) else { return };
    let text = doc.input_value(at).to_owned();
    let all = parts(&text);
    let before = text.len() - all.last().map_or(0, |it| it.len());
    let gap = if before > 0 && !text[..before].ends_with(' ') { " " } else { "" };
    let text = format!("{}{gap}{name}, ", &text[..before]);
    doc.set_input_value(at, &text);
    doc.focus(at);
    doc.select_input_range(at, usize::MAX, usize::MAX);
    hand(doc, move |n| names(n, id, field, &text));
}

/// The one of the names that Enter takes. One that begins like a whole address is somebody else, unless one goes to it.
fn takes_now(typed: &str, nth: Option<usize>) -> Option<usize> {
    nth.or(Some(0).filter(|_| !typed.is_empty() && !nova_model::servers::is_address(typed)))
}

/// A key in one of its fields.
fn key(
    doc: &mut Document,
    ev: &mut Event,
    id: Uuid,
    (field, next): (&'static str, &'static str),
    found: &[String],
    nth: Option<usize>,
) {
    if super::fills(ev) {
        return;
    }
    // The names can be from the key before this one: what counts is what stands there now.
    let typed = parts(doc.input_value(ev.current)).last().map(|it| it.trim().to_owned()).unwrap_or_default();
    let taken_now = takes_now(&typed, nth).and_then(|nth| found.get(nth)).filter(|it| fits(it, &typed));
    match ev.key {
        Some(Key::Enter) if ev.mods.primary => presses(doc, ev, id),
        Some(Key::Enter | Key::Tab)
            if !ev.mods.shift
                && let Some(name) = taken_now =>
        {
            takes(doc, id, field, name)
        }
        Some(Key::Down | Key::Up) if !found.is_empty() => {
            let last = found.len() - 1;
            let to = match (ev.key, takes_now(&typed, nth)) {
                (Some(Key::Down), None) => 0,
                (Some(Key::Down), Some(nth)) => (nth + 1) % found.len(),
                (_, Some(nth @ 1..)) => nth - 1,
                _ => last,
            };
            hand(doc, move |n| change(n, |page, _| page.letter.names = Some((field, Some(to)))));
        }
        Some(Key::Escape) if !found.is_empty() => hand(doc, |n| change(n, |page, _| page.letter.names = None)),
        Some(Key::Escape) => hand(doc, move |n| leaves(n, id)),
        // Enter in the field for the words is a line of them. What stands beside a field is reached on the way back.
        Some(Key::Enter | Key::Tab) if field != TEXT && ev.mods == stencil_ui::Modifiers::default() => {
            if let Some(at) = drawn(doc, &format!("#{next}")) {
                doc.focus(at);
            }
        }
        _ => return,
    }
    taken(ev);
}

/// What stands in this field of the document is no longer what the letter says: it was changed elsewhere, or came just now,
/// or the field was that of another letter.
fn fills(doc: &mut Document, at: NodeId, of: &Letter, says: &str, same: impl Fn(&str) -> bool) {
    let turn = format!("{} {}", of.it.id, of.turn);
    let turned = doc.attr(at, "data-turn").and_then(|it| it.text()).is_none_or(|it| *it != *turn);
    if turned {
        if !same(doc.input_value(at)) {
            doc.set_input_value(at, says);
        }
        doc.set_attr(at, "data-turn", turn);
    }
}

/// One line of its head, with the names that fit to what one types.
fn line(
    doc: &mut Document,
    host: NodeId,
    nova: &Nova,
    page: &Page,
    it: &Letter,
    (field, next, name): (&'static str, &'static str, &'static str),
) -> NodeId {
    let id = it.it.id;
    let (known, nth) = match page.letter.names {
        Some((of, nth)) if of == field => (found(&nova.desk, it, field).into_iter().cloned().collect(), nth),
        _ => (vec![], None),
    };
    let nth = nth.map(|nth| nth.min(known.len().saturating_sub(1)));
    let mut says = it.it.says.clone();
    let all = of_field(&mut says, field).cloned();
    let text = all.as_ref().map_or_else(|| says.subject.clone(), |all| all.join(", "));
    let last = all.iter().flatten().last().map(String::as_str).unwrap_or_default();
    let taken = takes_now(last, nth);
    let holds = if it.begins && field != ABOUT { "One moment" } else { "" };
    let mut at = NodeId::default();
    let keys = known.clone();
    let node = ui!(retain doc, host => <div class="letter-line">
        <label class="letter-name-of" for={field}>{name}</label>
        <input ref={&mut at} id={field} on:focus={move |doc: &mut Document, _: &mut Event| hand(doc, move |n| stands_in(n, id, field))} class="letter-field" type="text" autocomplete="off" placeholder={holds} aria-label={name} aria-expanded={(!known.is_empty()).to_string()}
            on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| if field == ABOUT { n.act(|d| d.type_letter(id, |it| it.subject = text)) } else { names(n, id, field, &text) })}
            on:keydown={move |doc: &mut Document, ev: &mut Event| key(doc, ev, id, (field, next), &keys, nth)}/>
        if !known.is_empty() { <div class="letter-names glass" role="listbox" aria-label="People">
            for (n, one) in known.iter().enumerate(), key = one.clone() {
                <button class="row letter-name" class:on={taken == Some(n)} role="option" aria-selected={(taken == Some(n)).to_string()} tabindex="-1" data-name={one.clone()} on:click={move |doc: &mut Document, ev: &mut Event| picks(doc, ev, id, field)}>
                    <span class="fades">{name_of(one)}</span><span class="letter-address fades">{address_of(one)}</span>
                </button>
            }
        </div> }
    </div>);
    fills(doc, at, it, &text, |had| all.as_ref().map_or_else(|| had == text, |all| people(had) == *all));
    node
}

fn from(nova: &mut Nova, id: Uuid) {
    let now = nova.desk.letter(id).map(|it| (it.on, it.it.feed.clone()));
    let one = |it: nova_desk::wrote::Mailbox| {
        let is = now.as_ref().is_some_and(|now| (now.0, &now.1) == (it.on, &it.key));
        MenuItem::new(it.name.clone()).checked(is).on_click(move |doc| {
            let it = it.clone();
            hand(doc, move |n| n.act(|d| d.letter_from(id, &it)))
        })
    };
    let all: Vec<_> = nova.desk.mailboxes().into_iter().map(one).collect();
    nova.menu(Under::Node("letter-from".into()), "From", all);
}

/// The box itself.
pub fn draw(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page, it: &Letter) -> NodeId {
    let id = it.it.id;
    let says = &it.it.says;
    let mailbox =
        nova.desk.came().feeds().iter().find(|feed| {
            nova.desk.came().sources(&feed.key).iter().any(|(on, key)| *on == it.on && *key == it.it.feed)
        });
    let mailbox = mailbox.map(|it| it.name.clone()).unwrap_or_default();
    let choice = it.it.begins == Begins::New && nova.desk.mailboxes().len() > 1;
    let along = page.letter.more || !says.cc.is_empty() || !says.bcc.is_empty();
    let gifts: Vec<_> = nova.desk.letter_gifts(id).map(|(name, size)| (name.to_owned(), size)).collect();
    let files = !it.it.files.is_empty() || !gifts.is_empty() || it.it.comes;
    let wrong = [&it.wrong, &it.it.wrong].into_iter().find(|it| !it.is_empty());
    let unknown = it.it.stage == Stage::Unknown;
    let wrong = if unknown && it.wrong.is_empty() {
        Some("Nobody knows whether it went. Look in your mailbox before you send it again.".to_owned())
    } else {
        wrong.map(|it| it.trim_end_matches('.').to_owned() + ".")
    };
    let again = it.begins && !it.wrong.is_empty() || !it.it.lacks.is_empty() && !it.it.comes;
    let name = match it.it.begins {
        Begins::New => "New letter",
        Begins::Answer => "Your answer",
        Begins::All => "Your answer to all",
        Begins::Forward => "Forward",
    };
    let mut text = NodeId::default();
    let node = ui!(retain doc, host => <div class="letter" class:mine={page.letter.at == Some(id)} role="group" aria-label={name}
        on:dragenter={|doc: &mut Document, ev: &mut Event| over(doc, ev)} on:dragover={|doc: &mut Document, ev: &mut Event| over(doc, ev)} on:dragleave={|doc: &mut Document, ev: &mut Event| doc.remove_class(ev.current, "takes")} on:drop={move |doc: &mut Document, ev: &mut Event| dropped(doc, ev, id)}>
        <div class="letter-head">
            if choice { <div class="letter-line"><span class="letter-name-of">"From"</span><button id="letter-from" class="act bare" aria-haspopup="menu" on:click={press(move |n| from(n, id))}><span class="fades">{mailbox}</span><i:chevron-down12/></button></div> }
            <div class="letter-to">
                <div class="letter-grows">{|doc: &mut Document, at| line(doc, at, nova, page, it, (TO, if along { CC } else { ABOUT }, "To"))}</div>
                if !along { <button class="act bare" data-does="copies" title="Who else gets it" on:click={press(|n| { change(n, |page, _| page.letter.more = true); n.focus_on(CC, None); })}>"Copies"</button> }
            </div>
            if !it.it.elsewhere.is_empty() { <p class="letter-elsewhere" role="note">{format!("The letter came from {}. Its answers go to another address, the one above.", it.it.elsewhere)}</p> }
            if !it.it.note.is_empty() { <p class="letter-elsewhere" role="note">{it.it.note.clone()}</p> }
            if along {
                <div>{|doc: &mut Document, at| line(doc, at, nova, page, it, (CC, BCC, "Copy"))}</div>
                <div>{|doc: &mut Document, at| line(doc, at, nova, page, it, (BCC, ABOUT, "Hidden copy"))}</div>
            }
            <div>{|doc: &mut Document, at| line(doc, at, nova, page, it, (ABOUT, TEXT, "About"))}</div>
        </div>
        <textarea ref={&mut text} id={TEXT} on:focus={move |doc: &mut Document, _: &mut Event| hand(doc, move |n| stands_in(n, id, TEXT))} class="letter-text" rows="6" placeholder="Your words" aria-label={name}
            on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| n.act(|d| d.type_letter(id, |it| it.text = text)))}
            on:keydown={move |doc: &mut Document, ev: &mut Event| key(doc, ev, id, (TEXT, TEXT), &[], None)}></textarea>
        if files { <div class="letter-files">
            for one in it.it.files.iter(), key = one.name.clone() {
                <span class="letter-file plate"><i:file-text/><span class="fades" title={one.name.clone()}>{&one.name}</span><span class="letter-size digits">{words::file_size(one.size)}</span><button class="icon small" title="Take it out" aria-label={format!("Take {} out", one.name)} on:click={{ let name = one.name.clone(); press(move |n| n.act(|d| d.take_file_out(id, &name))) }}><i:{Icon::X12}/></button></span>
            }
            for (name, size) in gifts.iter(), key = format!("goes-{name}") {
                <span class="letter-file plate letter-comes"><i:file-text/><span class="fades">{name}</span><span class="letter-size digits">{format!("{}, on its way", words::file_size(*size))}</span></span>
            }
            if it.it.comes { <span class="letter-file plate letter-comes" role="status"><i:file-text/><span>"Its files are on their way"</span></span> }
        </div> }
        if let Some(wrong) = wrong { <p class="letter-wrong" role="status"><span>{wrong}</span>if again { <button class="act" data-does="again" on:click={press(move |n| n.act(|d| d.begin_again(id)))}>"Try again"</button> }</p> }
        <div class="letter-acts">
            <button class="act large main" data-does="send-letter" disabled={it.sends() || it.begins} 
                on:pointerdown={move |doc: &mut Document, _: &mut Event| { let root = doc.root(); doc.set_state(root, Down(id)); }} on:click={move |doc: &mut Document, ev: &mut Event| presses(doc, ev, id)}>{if unknown { "Send again" } else { "Send" }}<kbd>{crate::keys::here("Ctrl Enter")}</kbd></button>
            <button class="icon" data-does="attach" title="Attach files, up to 25 MB. You can also drop them here." aria-label="Attach files" on:click={press(move |n| chooses(n, id))}><i:{Icon::Paperclip}/></button>
            <span class="letter-grows"></span>
            <button class="act bare" data-does="leave" title="Not now, Esc. It stays as a draft." on:click={press(move |n| leaves(n, id))}>"Not now"</button>
            <button class="icon" data-does="throw-letter" title="Throw it away" aria-label="Throw it away" on:click={press(move |n| throws(n, id))}><i:{Icon::Trash}/></button>
        </div>
    </div>);
    fills(doc, text, it, &says.text, |had| had == says.text);
    let (root, now) = (doc.root(), doc.now);
    let was = doc.state::<Stands>(root).map(|it| it.0);
    if was != Some(id) {
        // Where no other one stood before, no press can be meant for it.
        doc.set_state(root, Stands(id, if was.is_some() { now } else { f64::NEG_INFINITY }));
    }
    if doc.state::<Comes>(root).is_some_and(|it| it.id == id) {
        hand(doc, |n| n.later(|doc, _| lands(doc)));
    }
    node
}

/// One by itself, where a letter would be read.
pub fn alone(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &Letter) -> NodeId {
    ui!(retain doc, at => <div class="letter-alone">
        <h2 class="mail-head">"New letter"</h2>
        <div>{|doc: &mut Document, at| draw(doc, at, nova, page, it)}</div>
    </div>)
}

/// Under a letter that one reads.
pub fn ways(doc: &mut Document, at: NodeId, it: &One) -> NodeId {
    let of = it.id;
    let all = [
        (Begins::Answer, "answer", Icon::Pencil, "Answer", "R"),
        (Begins::All, "answer-all", Icon::Pencil, "Answer all", "A"),
        (Begins::Forward, "forward", Icon::ArrowRight, "Forward", "F"),
    ];
    ui!(retain doc, at => <div class="letter-ways">
        for (how, does, _, words, key) in all.into_iter().filter(|way| way.0 != Begins::All || it.others != Some(0)), key = does {
            <button class="act large" class:main={how == Begins::Answer} data-does={does} on:click={press(move |n| _ = begins(n, how, Some(of)))}>{words}<kbd>{key}</kbd></button>
        }
    </div>)
}

/// Those that lie there and did not go, over the list.
pub fn rows(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let looks = !nova.desk.came().look.words.trim().is_empty();
    let place = matches!(page.only, None | Some(Only::All | Only::Sent)) && !looks;
    // What one is writing stands beside the list. Its line comes when one leaves it, and moves nothing until then.
    let here = match page.open {
        Some(At::Talk(of)) => under(&nova.desk, page, of).map(|it| it.it.id),
        Some(At::Letter(id)) => Some(id),
        _ => None,
    };
    let here = here.filter(|id| page.letter.new && page.letter.at == Some(*id));
    let lies = |it: &&Letter| it.is_draft() && !it.is_soon() && it.is_kept() && Some(it.it.id) != here;
    let all: Vec<_> = nova.desk.writing().filter(|it| place && lies(it)).collect();
    let more = all.len().saturating_sub(FEW);
    let some = if page.letter.all { all.len() } else { all.len().min(FEW) };
    ui!(retain doc, at => <div class="letter-rows">
        for it in all[..some].iter(), key = it.it.id {
            <div>{|doc: &mut Document, at| one(doc, at, page, it)}</div>
        }
        if more > 0 { <button class="act bare letter-more" on:click={press(|n| change(n, |page, _| page.letter.all = !page.letter.all))}>{if page.letter.all { "Show fewer".to_owned() } else { format!("{more} more {}", if more == 1 { "draft" } else { "drafts" }) }}</button> }
    </div>)
}

fn one(doc: &mut Document, at: NodeId, page: &Page, it: &Letter) -> NodeId {
    let (id, says) = (it.it.id, &it.it.says);
    let (state, bad) = match it.it.stage {
        Stage::Unknown => ("Perhaps sent", true),
        _ if !it.it.wrong.is_empty() && it.it.lacks.is_empty() => ("Not sent", true),
        _ => ("Draft", false),
    };
    let title = if says.subject.trim().is_empty() { "No title yet" } else { &says.subject };
    let begins = says.text.trim().lines().next().unwrap_or_default().to_owned();
    let on = page.open == Some(At::Letter(id)) || page.letter.at == Some(id);
    ui!(retain doc, at => <button class="row letter-row" class:on={on} aria-label={format!("{state} to {}: {title}", whom(says))} on:click={press(move |n| { change(n, |page, d| shows(page, d, id)); n.focus_on(TEXT, None); })}>
        <span class="mail-sign"><i:{Icon::Pencil}/></span>
        <span class="mail-by-whom"><span class="mail-who fades">{whom(says)}</span></span>
        <span class="mail-what"><span class="mail-words fades"><span class="letter-state" class:bad={bad}>{state}</span><span class="mail-title">{title}</span>if !begins.is_empty() { <span class="mail-about">{begins}</span> }</span></span>
        <span class="mail-since digits">{|doc: &mut Document, at| clock::brief(doc, at, it.it.at)}</span>
    </button>)
}

/// Those that go now, over the foot of the page wherever one is in the Inbox, with the way back as long as there is one.
pub fn goes(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let all: Vec<_> = nova.desk.writing().filter(|it| is_going(it)).collect();
    ui!(retain doc, at => <div class="letter-foot">
        for it in all.iter(), key = it.it.id { <div class="glass clear floats centre-picked letter-goes" role="status">
            <span class="need-was fades">{if it.is_soon() { "Your answer".to_owned() } else { format!("To {}", whom(&it.it.says)) }}</span>
            if let Stage::Holds(_) = it.it.stage {
                <span class="need-chose digits">{|doc: &mut Document, at| clock::until(doc, at, it.until, |ms| format!("Goes in {} s", ((-ms).max(0) + 999) / 1000))}</span>
                <button class="act bare need-undo" aria-label="Undo" on:click={{ let id = it.it.id; press(move |n| back(n, id)) }}>"Undo"<kbd>"Z"</kbd></button>
            } else if it.is_soon() {
                <span class="need-chose">"One moment"</span>
                <button class="act bare need-undo" aria-label="Undo" on:click={{ let id = it.it.id; press(move |n| back(n, id)) }}>"Undo"<kbd>"Z"</kbd></button>
            } else if it.went.is_some() {
                <span class="need-chose"><i:check/><span>"Sent"</span></span>
            } else {
                <span class="need-chose">"On its way"</span>
            }
        </div> }
    </div>)
}

pub fn is_going(it: &Letter) -> bool {
    matches!(it.it.stage, Stage::Holds(_) | Stage::Goes) || it.went.is_some() || it.is_soon()
}
