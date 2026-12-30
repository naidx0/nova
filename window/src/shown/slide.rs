//! A number that one pulls, and what follows from it. The knob is the pointer while a hand is on it; let go, or by key, it goes
//! one way to its step. Only the knob, the lit part and the numbers change while it moves.

use stencil_ui::{Document, Event, Key, NodeId, PointerButton, ui};

use super::picks;
use crate::press::{drawn_in, taken};

/// `guests | 10 to 60 by 2 | 24`, and lines like `Dinner | 45 * x | €`.
pub const LANG: &str = "slider";
/// More steps than that no hand can tell apart.
const MOST: f64 = 1_000.0;
/// A sum is short, and there are few: each is reckoned for every step, with each word that comes.
const LONG: usize = 80;
const SUMS: usize = 8;
/// So many digits behind the point, and no number so large that it is not exact any more.
const DIGITS: usize = 6;
const LARGE: f64 = 1e15;

#[derive(Clone, Debug, PartialEq)]
pub struct Slides {
    unit: String,
    low: f64,
    by: f64,
    last: usize,
    begins: usize,
    /// So many digits behind the point has each of its numbers.
    behind: usize,
    sums: Vec<Sum>,
}

#[derive(Clone, Debug, PartialEq)]
struct Sum {
    name: String,
    unit: String,
    sum: String,
    behind: usize,
}

/// What a slider knows while it is moved.
struct Held {
    all: Slides,
    step: usize,
    /// Where the press began, and whether it was moved since.
    from: Option<(f32, bool)>,
}

fn behind(number: &str) -> usize {
    number.split_once('.').map_or(0, |it| it.1.len())
}

/// `1240.5` as `1,240.5`.
fn digits(is: f64, behind: usize) -> String {
    let plain = format!("{:.behind$}", is.abs());
    let (whole, rest) = plain.split_at(plain.find('.').unwrap_or(plain.len()));
    let mut out = String::new();
    if is < 0.0 && plain.bytes().any(|it| (b'1'..=b'9').contains(&it)) {
        out.push('-');
    }
    for (n, it) in whole.chars().enumerate() {
        if n > 0 && (whole.len() - n) % 3 == 0 {
            out.push(',');
        }
        out.push(it);
    }
    out + rest
}

/// The number with a sign for money or parts of a hundred, and what stands behind it as a word.
fn with(unit: &str, number: String) -> (String, &str) {
    match unit {
        "%" | "°" => (number + unit, ""),
        _ if unit.chars().count() == 1 && !unit.chars().all(char::is_alphanumeric) => {
            let sign = if number.starts_with('-') { "-" } else { "" };
            (format!("{sign}{unit}{}", number.trim_start_matches('-')), "")
        }
        _ => (number, unit),
    }
}

impl Slides {
    pub fn read(lines: &[&str]) -> Option<Self> {
        let mut first = lines.first()?.split('|').map(str::trim);
        let (unit, range, at) = (first.next()?, first.next()?, first.next());
        let (low, rest) = range.split_once(" to ")?;
        let (high, by) = rest.split_once(" by ").unwrap_or((rest, "1"));
        let number = |it: &str| {
            let it = it.trim().replace(',', "");
            let plain = it.bytes().all(|it| it.is_ascii_digit() || b".-".contains(&it)) && behind(&it) <= DIGITS;
            it.parse::<f64>().ok().filter(|it| plain && it.abs() < LARGE)
        };
        let (from, to, step) = (number(low)?, number(high)?, number(by)?);
        let last = ((to - from) / step + 1e-9).floor();
        if lines.len() > SUMS + 1 || first.next().is_some() || step <= 0.0 || !(1.0..=MOST).contains(&last) {
            return None;
        }
        let begins = at
            .filter(|it| !it.is_empty())
            .map_or(Some((last / 2.0).floor()), |it| Some((number(it)? - from) / step))?;
        let mut it = Self {
            unit: unit.into(),
            low: from,
            by: step,
            last: last as usize,
            begins: begins.round().clamp(0.0, last) as usize,
            behind: behind(low.trim()).max(behind(by.trim())),
            sums: vec![],
        };
        for line in &lines[1..] {
            let mut all = line.split('|').map(str::trim);
            let (name, sum, unit) = (all.next()?, all.next()?, all.next().unwrap_or_default());
            if name.is_empty() || sum.len() > LONG || all.next().is_some() {
                return None;
            }
            let each = (0..=it.last).map(|n| reckon(sum, it.at(n))).collect::<Option<Vec<_>>>()?;
            let behind = if each.iter().all(|it| (it - it.round()).abs() < 1e-6) { 0 } else { 2 };
            it.sums.push(Sum { name: name.into(), unit: unit.into(), sum: sum.into(), behind });
        }
        Some(it)
    }

    pub fn sums(&self) -> usize {
        self.sums.len()
    }

    fn at(&self, step: usize) -> f64 {
        self.low + self.by * step as f64
    }

    fn number(&self, step: usize) -> (String, &str) {
        with(&self.unit, digits(self.at(step), self.behind))
    }

    fn says(&self, step: usize) -> String {
        let (number, word) = self.number(step);
        format!("{number} {word}").trim().into()
    }

    fn sum(&self, sum: &Sum, step: usize) -> String {
        let (number, word) = with(&sum.unit, digits(reckon(&sum.sum, self.at(step)).unwrap_or_default(), sum.behind));
        format!("{number} {word}").trim().into()
    }
}

/// Plus, minus, times and divided, with brackets. `x` is where the knob stands.
fn reckon(sum: &str, x: f64) -> Option<f64> {
    let signs: Vec<char> = sum.chars().filter(|it| !it.is_whitespace()).collect();
    let mut at = 0;
    let is = adds(&signs, &mut at, x)?;
    (at == signs.len() && is.abs() < LARGE).then_some(is)
}

fn adds(all: &[char], at: &mut usize, x: f64) -> Option<f64> {
    let mut is = times(all, at, x)?;
    while let Some(sign @ ('+' | '-')) = all.get(*at) {
        *at += 1;
        let next = times(all, at, x)?;
        is += if *sign == '+' { next } else { -next };
    }
    Some(is)
}

fn times(all: &[char], at: &mut usize, x: f64) -> Option<f64> {
    let mut is = one(all, at, x)?;
    while let Some(sign @ ('*' | '/')) = all.get(*at) {
        *at += 1;
        let next = one(all, at, x)?;
        is = if *sign == '*' { is * next } else { is / next };
    }
    Some(is)
}

fn one(all: &[char], at: &mut usize, x: f64) -> Option<f64> {
    let first = *all.get(*at)?;
    *at += 1;
    match first {
        'x' => Some(x),
        '-' => one(all, at, x).map(|it| -it),
        '(' => {
            let is = adds(all, at, x)?;
            *at += 1;
            (all.get(*at - 1) == Some(&')')).then_some(is)
        }
        _ => {
            let from = *at - 1;
            while all.get(*at).is_some_and(|it| it.is_ascii_digit() || *it == '.') {
                *at += 1;
            }
            all[from..*at].iter().collect::<String>().parse().ok()
        }
    }
}

pub fn draw(doc: &mut Document, at: NodeId, title: &str, all: &Slides) -> NodeId {
    let mut slider = NodeId::default();
    let step = all.begins;
    let node = ui!(retain doc, at =>
        <div class="part-asks" data-is={title} on:keydown={|doc: &mut Document, ev: &mut Event| picks::keys(doc, ev)}>
            <div class="part-slides">
                <div ref={&mut slider} class="part-slide" role="slider" tabindex="-1" aria-label={if title.is_empty() { &all.unit } else { title }}
                    aria-valuemin={all.at(0).to_string()} aria-valuemax={all.at(all.last).to_string()}
                    on:pointerdown={|doc: &mut Document, ev: &mut Event| down(doc, ev)}
                    on:pointermove={|doc: &mut Document, ev: &mut Event| pull(doc, ev)} on:pointerup={|doc: &mut Document, ev: &mut Event| drop(doc, ev)}
                    on:pointercancel={|doc: &mut Document, ev: &mut Event| drop(doc, ev)} on:lostpointercapture={|doc: &mut Document, ev: &mut Event| drop(doc, ev)}
                    on:keydown={|doc: &mut Document, ev: &mut Event| key(doc, ev)}>
                    <div class="part-way"><p class="part-is"><b class="digits">{all.number(step).0}</b><span>{all.number(step).1}</span></p></div>
                    <div class="part-rail"><div class="part-lit"></div></div>
                    <div class="part-run"><div class="part-way"><i class="part-knob"></i></div></div>
                </div>
                <div class="part-ends digits" aria-hidden="true"><span>{all.number(0).0}</span><span>{all.number(all.last).0}</span></div>
            </div>
            if !all.sums.is_empty() {
                <div class="part-sums">
                    for (n, it) in all.sums.iter().enumerate(), key = n {
                        <div class="part-sum"><span>{&it.name}</span><b class="digits">{all.sum(it, step)}</b></div>
                    }
                </div>
            }
            {|doc: &mut Document, at| picks::send(doc, at)}
        </div>
    );
    let step = doc.state::<Held>(slider).filter(|it| it.all == *all).map_or(step, |it| it.step);
    let from = doc.state::<Held>(slider).and_then(|it| it.from);
    doc.set_state(slider, Held { all: all.clone(), step, from });
    shows(doc, slider, step, None);
    node
}

fn writes(doc: &mut Document, node: Option<NodeId>, words: &str) {
    if let Some(text) = node.and_then(|it| doc.children(it).first().copied()) {
        doc.set_text(text, words);
    }
}

/// It is at this step, and the knob there, or `at` this place under the hand.
fn shows(doc: &mut Document, slider: NodeId, step: usize, at: Option<f32>) {
    let Some(it) = doc.state_mut::<Held>(slider) else { return };
    it.step = step;
    let all = &it.all;
    let at = at.unwrap_or(step as f32 / all.last as f32);
    let (number, says, value) = (all.number(step).0, all.says(step), all.at(step));
    let sums: Vec<_> = all.sums.iter().map(|it| all.sum(it, step)).collect();
    doc.style(slider).var("--at", at);
    let is = drawn_in(doc, slider, ".part-is b");
    writes(doc, is, &number);
    doc.set_attr(slider, "aria-valuenow", value.to_string());
    doc.set_attr(slider, "aria-valuetext", says);
    let asks = doc.closest(slider, ".part-asks");
    for (node, sum) in asks.map(|it| picks::within(doc, it, ".part-sum b")).unwrap_or_default().into_iter().zip(sums) {
        writes(doc, Some(node), &sum);
    }
}

/// The step that is nearest to there, and how far along it the pointer is, from 0 to 1.
fn along(doc: &Document, slider: NodeId, x: f32) -> Option<(usize, f32)> {
    let last = doc.state::<Held>(slider)?.all.last;
    let run = doc.rect_now(drawn_in(doc, slider, ".part-run")?).raw();
    let at = ((x - run.x) / run.w.max(1.0)).clamp(0.0, 1.0);
    Some(((at * last as f32).round() as usize, at))
}

fn may(doc: &Document, slider: NodeId) -> bool {
    doc.closest(slider, ".picks-open").is_some()
}

fn tells(doc: &mut Document, slider: NodeId) {
    if let Some(asks) = doc.closest(slider, ".part-asks") {
        picks::changed(doc, asks);
    }
}

fn down(doc: &mut Document, ev: &mut Event) {
    let slider = ev.current;
    if ev.button != PointerButton::Primary || !may(doc, slider) {
        return;
    }
    taken(ev);
    doc.focus(slider);
    doc.set_pointer_capture(slider);
    let Some((step, _)) = along(doc, slider, ev.x) else { return };
    if let Some(it) = doc.state_mut::<Held>(slider) {
        it.from = Some((ev.x, false));
    }
    shows(doc, slider, step, None);
}

fn pull(doc: &mut Document, ev: &mut Event) {
    let slider = ev.current;
    let Some(from) = doc.state_mut::<Held>(slider).and_then(|it| it.from.as_mut()) else { return };
    from.1 |= (ev.x - from.0).abs() > 2.0;
    if from.1
        && let Some((step, at)) = along(doc, slider, ev.x)
    {
        doc.add_class(slider, "part-held");
        shows(doc, slider, step, Some(at));
    }
}

fn drop(doc: &mut Document, ev: &mut Event) {
    let slider = ev.current;
    let Some(it) = doc.state_mut::<Held>(slider).filter(|it| it.from.is_some()) else { return };
    it.from = None;
    let step = it.step;
    doc.remove_class(slider, "part-held");
    shows(doc, slider, step, None);
    tells(doc, slider);
}

fn key(doc: &mut Document, ev: &mut Event) {
    let slider = ev.current;
    let Some((step, last)) = doc.state::<Held>(slider).map(|it| (it.step, it.all.last)).filter(|_| may(doc, slider))
    else {
        return;
    };
    let far = (last / 10).max(1);
    let step = match ev.key {
        Some(Key::Left | Key::Down) => step.saturating_sub(1),
        Some(Key::Right | Key::Up) => step + 1,
        Some(Key::PageDown) => step.saturating_sub(far),
        Some(Key::PageUp) => step + far,
        Some(Key::Home) => 0,
        Some(Key::End) => last,
        _ => return,
    };
    taken(ev);
    shows(doc, slider, step.min(last), None);
    tells(doc, slider);
}

/// `24 guests`. None: this part is no slider.
pub fn says(doc: &Document, asks: NodeId) -> Option<String> {
    let it = doc.state::<Held>(drawn_in(doc, asks, ".part-slide")?)?;
    Some(it.all.says(it.step))
}

/// It goes to where these words say it is. When they say something else it shows no number.
pub fn reads(doc: &mut Document, asks: NodeId, line: &str) {
    let Some(slider) = drawn_in(doc, asks, ".part-slide") else { return };
    // In a hand it is where the hand is.
    let Some(it) = doc.state::<Held>(slider).filter(|it| it.from.is_none()) else { return };
    let step = (0..=it.all.last).find(|n| it.all.says(*n) == line || it.all.number(*n).0 == line);
    doc.toggle_class(asks, "says-nothing", step.is_none());
    if let Some(step) = step {
        shows(doc, slider, step, None);
    }
}
