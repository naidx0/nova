//! Numbers, steps and colours in an answer. Each is a fence with one thing a line and its parts between `|`, so whoever does
//! not draw them reads them all the same. While one is written each whole line stands, and none that is there moves.

use nova_model::parts::Form;
use stencil_kit::components::meter::paths;
use stencil_markdown_view::{Builder, EmbedFence};
use stencil_math::DVec2;
use stencil_ui::{Document, Event, NodeId, Tag, ui};

use super::card;
use super::day::{self, Free};
use super::picks::{self, Pick};
use super::pictures::{self, Shot};
use super::slide::{self, Slides};
use crate::start::Icon;

pub const LANGS: &[&str] = &[
    "numbers",
    "steps",
    "colors",
    "colours",
    picks::ONE,
    picks::MANY,
    slide::LANG,
    day::LANG,
    pictures::TWO,
    pictures::ROW,
    card::LANG,
];
/// Those that ask something.
const ASKS: [&str; 5] = [picks::ONE, picks::MANY, slide::LANG, day::LANG, card::LANG];
/// More than that nobody looks through.
const MOST: usize = 40;
/// Nor does a small line show more than so many numbers.
const MOST_BEFORE: usize = 400;

#[derive(Debug, PartialEq)]
pub enum Part {
    Numbers(Vec<Number>),
    Steps(Vec<Step>),
    Colours(Vec<Colour>),
    /// One of them, or `true`: as many as one likes.
    Picks(Vec<Pick>, bool),
    Slider(Slides),
    Day(Free),
    /// How it was and how it is.
    Two(Vec<Shot>),
    Row(Vec<Shot>),
}

#[derive(Debug, Default, PartialEq)]
pub struct Number {
    name: String,
    is: String,
    /// How it changed, or what else there is to say of it.
    note: String,
    /// How it was before, for the small line.
    was: Vec<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stands {
    Done,
    Now,
    Next,
}

#[derive(Debug, PartialEq)]
pub struct Step {
    stands: Stands,
    name: String,
    note: String,
}

#[derive(Debug, PartialEq)]
pub struct Colour {
    name: String,
    /// As it is copied: `#1b2a41`.
    is: String,
    note: String,
}

impl Number {
    fn read(line: &str) -> Option<Self> {
        let mut all = line.split('|').map(str::trim);
        let mut it = Self { name: all.next()?.into(), is: all.next()?.into(), ..Self::default() };
        for more in all.filter(|it| !it.is_empty()) {
            let was = more.split(',').map(|it| it.trim().parse().ok().filter(|it: &f64| it.abs() < 1e15));
            match was.collect::<Option<Vec<_>>>() {
                Some(was) if was.len() > MOST_BEFORE => return None,
                Some(was) if was.len() > 2 && it.was.is_empty() => it.was = was,
                _ if it.note.is_empty() => it.note = more.into(),
                _ => return None,
            }
        }
        (!it.name.is_empty() && !it.is.is_empty()).then_some(it)
    }
}

impl Step {
    fn read(line: &str) -> Option<Self> {
        let (word, rest) = line.split_once(' ')?;
        let stands = match word.trim_end_matches(':') {
            "done" => Stands::Done,
            "now" => Stands::Now,
            "next" => Stands::Next,
            _ => return None,
        };
        let (name, note) = rest.split_once('|').unwrap_or((rest, ""));
        let (name, note) = (name.trim().to_owned(), note.trim().to_owned());
        (!name.is_empty()).then_some(Self { stands, name, note })
    }

    fn heard(&self) -> &'static str {
        match self.stands {
            Stands::Done => "Done",
            Stands::Now => "Now",
            Stands::Next => "Next",
        }
    }
}

impl Colour {
    fn read(line: &str) -> Option<Self> {
        let (first, note) = line.split_once('|').unwrap_or((line, ""));
        let (name, is) = first.trim().rsplit_once(' ').unwrap_or(("", first.trim()));
        let digits = is.strip_prefix('#')?;
        let fits = matches!(digits.len(), 3 | 6) && digits.bytes().all(|it| it.is_ascii_hexdigit());
        fits.then(|| Self { name: name.trim().into(), is: is.to_lowercase(), note: note.trim().into() })
    }
}

impl Part {
    /// Its title and what it is. None: this is none. `whole`: nothing more of it comes.
    pub fn read(lang: &str, text: &str, whole: bool) -> Option<(String, Self)> {
        // The last line may be written still.
        let text = if whole { text } else { &text[..text.rfind('\n')? + 1] };
        let mut lines = text.lines().map(str::trim).filter(|it| !it.is_empty()).peekable();
        let title = lines.next_if(|it| it.starts_with("title ")).map_or(String::new(), |it| it[6..].trim().into());
        let lines: Vec<_> = lines.collect();
        if lines.is_empty() || lines.len() > MOST {
            return None;
        }
        fn each<T>(lines: &[&str], read: fn(&str) -> Option<T>) -> Option<Vec<T>> {
            lines.iter().map(|it| read(it)).collect()
        }
        let part = match &*lang.to_ascii_lowercase() {
            "numbers" => Self::Numbers(each(&lines, Number::read)?),
            "steps" => Self::Steps(each(&lines, Step::read)?),
            it @ (picks::ONE | picks::MANY) => Self::Picks(each(&lines, Pick::read)?, it == picks::MANY),
            slide::LANG => Self::Slider(Slides::read(&lines)?),
            day::LANG => Self::Day(Free::read(&lines)?),
            pictures::TWO => Self::Two(each(&lines, Shot::read).filter(|it| it.len() == 2)?),
            pictures::ROW => Self::Row(each(&lines, Shot::read)?),
            _ => Self::Colours(each(&lines, Colour::read)?),
        };
        Some((title, part))
    }
}

/// Quick, for each row that is drawn: it can ask something.
pub fn may_ask(text: &str) -> bool {
    fences(text).any(|(lang, _)| ASKS.contains(&lang))
}

/// It asks something that is drawn. One with a mistake in it stands there as its words.
pub fn asks(text: &str) -> bool {
    let reads = |lang: &str, it: &str| Part::read(lang, it, true).is_some();
    fences(text).any(|(lang, it)| ASKS.contains(&lang) && lang != card::LANG && reads(lang, it))
        || forms(text).next().is_some()
}

/// The questionnaires in it.
pub fn forms(text: &str) -> impl Iterator<Item = Form> {
    fences(text).filter(|it| it.0 == card::LANG).filter_map(|it| Form::read(it.1, true))
}

/// The sign that a line begins or ends a fence with, how many of it, and what stands behind them.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let line = line.trim();
    let sign = line.chars().next().filter(|it| matches!(it, '`' | '~'))?;
    let lang = line.trim_start_matches(sign);
    let many = line.len() - lang.len();
    // Three of them around a word in a sentence begin nothing.
    (many > 2 && !(sign == '`' && lang.contains(sign))).then_some((sign, many, lang.trim()))
}

/// The language of each fence, and what is in it. The last one may still come.
fn fences(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut lines = text.split_inclusive('\n').scan(0, |at, line| {
        *at += line.len();
        Some((*at, line))
    });
    std::iter::from_fn(move || {
        let (from, (sign, many, lang)) = lines.find_map(|(end, line)| Some((end, fence(line)?)))?;
        let ends = |line: &str| fence(line).is_some_and(|it| it.0 == sign && it.1 >= many && it.2.is_empty());
        let to = lines.find(|(_, line)| ends(line)).map_or(text.len(), |(end, line)| end - line.len());
        Some((lang, &text[from..to]))
    })
}

pub fn draw(builder: &mut Builder<'_>, parent: NodeId, fence: &EmbedFence<'_>) -> Option<NodeId> {
    if fence.lang == card::LANG {
        let form = Form::read(fence.source, !fence.partial);
        if form.is_none() && !fence.partial {
            return None;
        }
        let figure = builder.el(parent, Tag::Figure, &["part"]);
        if let Some(form) = form {
            card::draw(builder.doc(), figure, form, !fence.partial);
        }
        return Some(figure);
    }
    let part = Part::read(fence.lang, fence.source, !fence.partial);
    if part.is_none() && !fence.partial {
        return None;
    }
    let figure = builder.el(parent, Tag::Figure, &["part"]);
    let Some((title, part)) = part else { return Some(figure) };
    let doc = builder.doc();
    if !title.is_empty() {
        doc.set_attr(figure, "aria-label", title.clone());
    }
    ui!(retain doc, figure =>
        <div>
            if !title.is_empty() { <p class="part-title">{&title}</p> }
            {|doc: &mut Document, at| match &part {
                Part::Numbers(all) => numbers(doc, at, all),
                Part::Steps(all) => steps(doc, at, all),
                Part::Colours(all) => colours(doc, at, all),
                Part::Picks(all, many) => picks::draw(doc, at, &title, all, *many),
                Part::Slider(all) => slide::draw(doc, at, &title, all),
                Part::Day(all) => day::draw(doc, at, &title, all),
                Part::Two(all) => pictures::two(doc, at, &title, all),
                Part::Row(all) => pictures::row(doc, at, all),
            }}
        </div>
    );
    Some(figure)
}

/// So high it stands in for before it is drawn, in a talk of the usual width.
pub fn height(fence: &EmbedFence<'_>) -> Option<f32> {
    if fence.lang == card::LANG {
        return Form::read(fence.source, !fence.partial).map(|it| card::height(&it));
    }
    let (title, part) = Part::read(fence.lang, fence.source, !fence.partial)?;
    let rows = |many: usize, beside: usize, high: f32| many.div_ceil(beside) as f32 * high;
    let high = match &part {
        Part::Numbers(all) => rows(all.len(), 4, 124.0),
        Part::Steps(all) => rows(all.len(), 1, 34.0),
        Part::Colours(all) => rows(all.len(), 5, 146.0),
        Part::Picks(all, _) => rows(all.len(), 1, 58.0) + 50.0,
        Part::Slider(all) => 156.0 + rows(all.sums(), 1, 34.0),
        Part::Two(_) => pictures::height(true),
        Part::Row(_) => pictures::height(false),
        Part::Day(all) => 170.0 + rows(all.hours(), 7, 40.0),
    };
    Some(high + if title.is_empty() { 0.0 } else { 28.0 })
}

fn numbers(doc: &mut Document, at: NodeId, all: &[Number]) -> NodeId {
    // One that has a small line gives its room to the others in the row, so that all of them stand on one ground.
    let lines = all.iter().any(|it| !it.was.is_empty());
    ui!(retain doc, at =>
        <div class="part-numbers">
            for (n, it) in all.iter().enumerate(), key = n {
                <div class="part-number">
                    <span class="part-name fades">{&it.name}</span>
                    <b class="digits fades">{&it.is}</b>
                    <span class="part-note digits">{&it.note}</span>
                    if lines {
                        <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">if !it.was.is_empty() { <path d={line(&it.was)}/> }</svg>
                    }
                </div>
            }
        </div>
    )
}

/// It fills its height, whatever it counts. One that never changed lies in the middle.
fn line(was: &[f64]) -> String {
    let (low, high) = was.iter().fold((f64::MAX, f64::MIN), |(low, high), it| (low.min(*it), high.max(*it)));
    let up = |it: f64| if high > low { (it - low) / (high - low) } else { 0.5 };
    let last = (was.len() - 1) as f64;
    let points = was.iter().enumerate().map(|(n, it)| Some(DVec2::new(n as f64 / last, up(*it))));
    paths(&points.collect::<Vec<_>>(), 100.0, 100.0, 100.0).0
}

fn steps(doc: &mut Document, at: NodeId, all: &[Step]) -> NodeId {
    ui!(retain doc, at =>
        <ol class="part-steps">
            for (n, it) in all.iter().enumerate(), key = n {
                <li class="part-step" class:is-done={it.stands == Stands::Done} class:is-now={it.stands == Stands::Now} aria-label={format!("{}: {}", it.heard(), it.name)}>
                    <i class="part-sign" aria-hidden="true">if it.stands == Stands::Done { <i:{Icon::Check}/> }</i>
                    <span class="part-name">{&it.name}</span>
                    if !it.note.is_empty() { <span class="part-note digits">{&it.note}</span> }
                </li>
            }
        </ol>
    )
}

fn colours(doc: &mut Document, at: NodeId, all: &[Colour]) -> NodeId {
    ui!(retain doc, at =>
        <div class="part-colours">
            for (n, it) in all.iter().enumerate(), key = n {
                <button class="part-colour" title={format!("Copy {}", it.is)} aria-label={format!("Copy {} {}", it.name, it.is)} data-is={&it.is} on:click={|doc: &mut Document, ev: &mut Event| copies(doc, ev.current)}>
                    <span class="part-swatch" style={format!("background: {}", it.is)}></span>
                    <b class="fades">{if it.name.is_empty() { &it.is } else { &it.name }}</b>
                    <span class="part-value"><span class="digits">{&it.is}</span><span class="part-copied">"Copied"</span></span>
                    if !it.note.is_empty() { <span class="part-note fades">{&it.note}</span> }
                </button>
            }
        </div>
    )
}

/// It is on the clipboard, and the colour says so for a moment.
fn copies(doc: &mut Document, button: NodeId) {
    let Some(is) = doc.attr(button, "data-is").and_then(|it| Some(it.text()?.into_owned())) else { return };
    doc.copy(is);
    doc.add_class(button, "copied");
    doc.debounce(button, 1_400.0, move |doc| doc.remove_class(button, "copied"));
}
