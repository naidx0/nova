//! Beside the names of the models: a dot for each that this person has, in the colour of its maker, using local scores
//! at the effort it begins with. Up is better, right costs more, and one dotted line goes through those that nobody beats in
//! both. The dot of the chosen one glides along with the slider, with its ring, its name and the line; the others stay.

use nova_desk::{Choosing, Did, Dot, SOURCE};
use stencil_ui::{Document, Event, NodeId, ui};

use super::line::Line;
use crate::nova::Nova;
use crate::press::{press, soon};

/// The field that the dots stand in, before the sheet has said how much room it has.
const FIELD: [f32; 2] = [360.0, 216.0];
/// The air in it: over the best stands its name, and beside the lowest a little under it.
const AIR: [f32; 4] = [24.0, 18.0, 20.0, 18.0];
/// A letter of a name, as wide as it is on the average, and the height of a name.
const LETTER: f32 = 6.9;
const LINE: f32 = 16.0;
/// Half a dot, and half the ring round the chosen one.
const HALF: f32 = 5.0;
const RING: f32 = 9.5;
/// Of so many models each has its name, however far away.
const EACH: usize = 8;
/// From a name to the edge.
const EDGE: f32 = 6.0;
/// Over the first number stands the word "Score".
const TOP: f32 = 26.0;
/// The words in the green corner.
const BEST: Place = [10.0, 7.0, 66.0, LINE];

/// The model under the pointer, here or in the list.
#[derive(Default)]
pub struct Over(pub Option<usize>);

/// The step where the knob of the slider is, as long as it is held.
#[derive(Default)]
pub struct Held(pub Option<usize>);

pub fn over(doc: &mut Document, model: usize, is: bool) {
    soon(doc, move |n| {
        if is || n.see::<Over>().0 == Some(model) {
            n.my::<Over>().0 = is.then_some(model);
        }
    });
}

/// A corner and a size.
type Place = [f32; 4];

/// Where a cost and a score stand. Costs go from cents to tens of dollars, so each step across is a multiple. The line
/// climbs from the cheap and less able at the lower left to the dear and most able at the upper right.
struct Field {
    wide: f32,
    tall: f32,
    /// The lowest and the highest, the costs as their logarithm.
    cost: [f32; 2],
    score: [f32; 2],
}

impl Field {
    fn new(dots: &[Dot], wide: f32, tall: f32) -> Self {
        // Few that are nearly alike do not stand in opposite corners, and one alone stands in the middle.
        let ends = |all: &mut dyn Iterator<Item = f32>, least: f32| {
            let (low, high) = all.fold((f32::MAX, f32::MIN), |(low, high), it| (low.min(it), high.max(it)));
            let more = ((least - (high - low)) / 2.0).max(0.0);
            [low - more, high + more]
        };
        // At every effort of all of them, so that it keeps still while the slider moves.
        let all = || dots.iter().flat_map(|it| &it.did);
        let cost = ends(&mut all().map(|it| it.cost.ln()), 4f32.ln());
        let score = ends(&mut all().map(|it| it.score), 10.0);
        Self { wide, tall, cost, score }
    }

    fn x(&self, cost: f32) -> f32 {
        let [_, right, _, left] = AIR;
        left + (self.wide - left - right) * (cost.ln() - self.cost[0]) / (self.cost[1] - self.cost[0])
    }

    fn y(&self, score: f32) -> f32 {
        let [over, _, under, _] = AIR;
        over + (self.tall - over - under) * (self.score[1] - score) / (self.score[1] - self.score[0])
    }

    /// Along the lower edge: steps of ten, and what lies between only where those say too little.
    fn dollars(&self) -> Vec<(f32, String)> {
        let mut all: Vec<(f32, String)> = vec![];
        for part in [1, 3] {
            if all.len() > 1 {
                break;
            }
            for tens in -3..4i32 {
                let cost = part as f32 * 10f32.powi(tens);
                let x = self.x(cost);
                if (14.0..=self.wide - 14.0).contains(&x) && all.iter().all(|it| (it.0 - x).abs() >= 40.0) {
                    let places = (-tens).max(0) as usize;
                    all.push((x, format!("${cost:.places$}")));
                }
            }
        }
        all
    }

    /// Beside the left edge: a few whole numbers.
    fn scores(&self) -> Vec<(f32, u32)> {
        let step = [5, 10].into_iter().find(|step| (self.score[1] - self.score[0]) / *step as f32 <= 5.0).unwrap_or(20);
        let all = (0..=100).step_by(step).map(|it| (self.y(it as f32), it as u32));
        all.filter(|it| (TOP..=self.tall - 8.0).contains(&it.0)).collect()
    }
}

fn meet(a: &Place, b: &Place) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn middle([x, y, w, h]: Place) -> [f32; 2] {
    [x + w / 2.0, y + h / 2.0]
}

/// From a point to the nearest edge of a name.
fn far([px, py]: [f32; 2], [x, y, w, h]: Place) -> f32 {
    (px - px.clamp(x, x + w)).hypot(py - py.clamp(y, y + h))
}

/// Round a dot, from its middle.
fn round([x, y]: [f32; 2], half: f32) -> Place {
    [x - half, y - half, 2.0 * half, 2.0 * half]
}

/// A dot that says its name.
struct Says<'a> {
    at: [f32; 2],
    half: f32,
    name: &'a str,
    best: bool,
}

/// The names that have their place, and all that no other may lie over.
struct Names {
    /// The dots, that no thin line may go through either.
    dots: Vec<Place>,
    taken: Vec<Place>,
    said: Vec<Place>,
    /// Where the chosen name comes along as it glides. Who finds another place stays clear of it.
    ways: Vec<Place>,
    size: [f32; 2],
}

/// So much nearer a name without a line is to its own dot than to any other. The chosen one is told by its ring as well.
const NEARER: [f32; 2] = [6.0, 1.0];
/// Of more, and where the chosen name comes along, one looks no further than this: longer lines are a tangle.
const NEAR: f32 = 64.0;

impl Names {
    /// Where it stands: of one on the line over it to the left, where nobody is better and cheaper, of another one beside it,
    /// or wherever else within reach it lies over nothing. One without room has none.
    fn place(&mut self, it: &Says, reach: f32) -> Option<Place> {
        let ([x, y], half, [wide, tall]) = (it.at, it.half, self.size);
        let long = it.name.chars().count() as f32 * LETTER;
        let within = |x: f32| x.clamp(EDGE, (wide - EDGE - long).max(EDGE));
        let (over, under, right, left) = (y - half - 1.0 - LINE, y + half + 1.0, x + half + 4.0, x - half - 4.0 - long);
        let mut ways = vec![
            [within(x - 3.0 - long), over],
            [within(x - long / 2.0), over],
            [right, y - LINE / 2.0],
            [left, y - LINE / 2.0],
            [right, y + 2.0],
            [right, y - 2.0 - LINE],
            [within(x - long / 2.0), under],
            [within(x), under],
            [within(x - long), under],
        ];
        if !it.best {
            ways.rotate_left(2);
        }
        ways.extend([[right, under], [left, under]]);
        // Where many stand close together, further away, and a thin line leads there.
        for far in [10.0, 20.0, 32.0] {
            ways.extend(
                [x - long / 2.0, x, x - long]
                    .into_iter()
                    .flat_map(|x| [[within(x), under + far], [within(x), over - far]]),
            );
        }
        let nearer = NEARER[usize::from(half == RING)];
        let fits = |[left, top]: [f32; 2], calm: bool| {
            let own = [left, top, long, LINE];
            let inside = left >= EDGE && left + long <= wide - EDGE + 0.01 && top >= 0.0 && top + LINE <= tall;
            let here = |dot: &Place| meet(dot, &round(it.at, 0.5));
            let clear = |way: &Place| {
                !self
                    .said
                    .iter()
                    .chain(self.dots.iter().filter(|dot| !here(dot)))
                    .chain(self.ways.iter().filter(|_| calm))
                    .any(|other| meet(way, other))
            };
            let fits = inside
                && !self
                    .taken
                    .iter()
                    .chain(&self.dots)
                    .chain(&self.said)
                    .chain(self.ways.iter().filter(|_| calm))
                    .any(|other| meet(&own, other));
            let fits = fits
                && match leads(it.at, half, own) {
                    Some(lead) => pieces(&lead).iter().all(clear),
                    // Without a line one takes it for the name of the dot that is nearest.
                    None => self
                        .dots
                        .iter()
                        .map(|dot| middle(*dot))
                        .filter(|dot| (dot[0] - x).hypot(dot[1] - y) > 0.1)
                        .all(|dot| far(dot, own) >= far(it.at, own) + nearer),
                };
            fits.then_some(own)
        };
        let mut found = ways.iter().find_map(|way| fits(*way, true));
        let away = |at: &[f32; 2]| (at[0] + long / 2.0 - x).hypot(at[1] + LINE / 2.0 - y);
        let mut all = vec![];
        if found.is_none() {
            all.extend(
                (0..tall as usize / 6)
                    .flat_map(|n| (0..wide as usize / 6).map(move |m| [EDGE + m as f32 * 6.0, n as f32 * 6.0])),
            );
            // The nearest first.
            all.retain(|at| away(at) < reach);
            all.sort_by(|a, b| away(a).total_cmp(&away(b)));
            found = all.iter().take_while(|at| away(at) < NEAR).find_map(|way| fits(*way, true));
        }
        let found = found.or_else(|| ways.iter().chain(&all).find_map(|way| fits(*way, false)));
        let found = found?;
        self.takes(it, found);
        Some(found)
    }

    /// Nothing else stands there from now on.
    fn takes(&mut self, it: &Says, found: Place) {
        self.taken.extend(leads(it.at, it.half, found).iter().flat_map(|lead| pieces(lead)));
        self.said.push(found);
    }
}

/// Through all that nobody beats in both, from the cheapest to the dearest.
fn best(all: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let beats = |a: &[f32; 2], b: &[f32; 2]| a[0] <= b[0] && a[1] <= b[1] && a != b;
    let mut line: Vec<_> = all.iter().filter(|it| !all.iter().any(|other| beats(other, it))).copied().collect();
    line.sort_by(|a, b| a[0].total_cmp(&b[0]));
    line
}

/// The line from one to the next as small pieces, so that no name lies over it.
fn pieces(line: &[[f32; 2]]) -> Vec<Place> {
    let between = |pair: &[[f32; 2]]| {
        let ([ax, ay], [bx, by]) = (pair[0], pair[1]);
        let many = ((bx - ax).hypot(by - ay) / 4.0).ceil().max(1.0);
        (0..=many as usize)
            .map(move |n| n as f32 / many)
            .map(move |n| [ax + (bx - ax) * n - 1.0, ay + (by - ay) * n - 1.0, 2.0, 2.0])
    };
    line.windows(2).flat_map(between).collect()
}

/// From the edge of a dot to its name, when that stands so far away that it could be another one's.
pub fn leads([x, y]: [f32; 2], half: f32, [left, top, long, high]: Place) -> Option<[[f32; 2]; 2]> {
    let right = left + long;
    let to = if x > left && x < right {
        [x.clamp(left + 4.0, right - 4.0), y.clamp(top, top + high)]
    } else {
        [x.clamp(left, right), y.clamp(top + 4.0, top + high - 4.0)]
    };
    let (dx, dy) = (to[0] - x, to[1] - y);
    let far = dx.hypot(dy);
    (far > half + 9.0).then_some([[x + dx / far * half, y + dy / far * half], to])
}

/// Its width is only guessed: one that ends before its dot or at the edge is held there.
fn stands([x, _]: [f32; 2], [left, top, long, _]: Place, wide: f32) -> String {
    let end = left + long;
    let held = (end - wide + EDGE).abs() < 0.1 || end < x;
    let (part, x) = if held { (-100, end) } else { (0, left) };
    format!("transform: translate(calc({part}% + {x:.1}px), {top:.1}px)")
}

/// A model of the chart as it stands now.
struct Spot<'a> {
    dot: &'a Dot,
    did: &'a Did,
    /// The test has a number for just this effort.
    exact: bool,
    at: [f32; 2],
    mine: bool,
}

const INDEX: &str = "Artificial Analysis Intelligence Index";
const LEADERBOARD: &str = "https://artificialanalysis.ai/leaderboards/models";

/// The field fills what the sheet leaves it, and `room` is that. Until it is known no dot stands there, so that none glides
/// to its place while the sheet comes.
pub fn draw(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    c: &Choosing,
    dots: &[Dot],
    room: Option<[f32; 2]>,
    its: &mut NodeId,
) -> NodeId {
    let index = nova.desk.uses_index();
    let [wide, tall] = room.unwrap_or(FIELD);
    let field = Field::new(dots, wide, tall);
    let place = |it: &Did| [field.x(it.cost), field.y(it.score)];
    let step = nova.see::<Held>().0.unwrap_or(c.effort);
    let has = |it: &Dot, model: Option<usize>| model.is_some_and(|i| it.ways.contains(&i));
    let spot = |dot| {
        let mine = has(dot, c.chosen);
        let (did, exact) = dot.at(if mine { step } else { dot.usual });
        Spot { dot, did, exact, at: place(did), mine }
    };
    let told = nova.see::<Over>().0.or(c.lit);
    // An older one is there only while it is meant, and then nothing makes room for it.
    let spots: Vec<_> = dots
        .iter()
        .filter(|it| room.is_some() && (!it.older || has(it, c.chosen) || has(it, told)))
        .map(spot)
        .filter(|it| !index || it.exact)
        .collect();
    let guest = |it: &Spot| it.dot.older && !it.mine;
    let line = best(&spots.iter().filter(|it| !guest(it)).map(|it| it.at).collect::<Vec<_>>());
    let mine = spots.iter().position(|it| it.mine);
    let others: Vec<_> = spots.iter().filter(|it| !it.mine && !guest(it)).map(|it| it.at).collect();
    // As if the chosen one were not there: whatever the slider does, nothing about the others depends on it.
    let theirs = best(&others);
    let says = |it: &Spot, at| Says {
        at,
        half: if it.mine { RING } else { HALF },
        name: c.title(it.dot.model),
        best: it.mine || theirs.contains(&at),
    };
    let bare = |way: &[[f32; 2]]| Names {
        dots: others.iter().map(|it| round(*it, HALF)).chain(way.iter().map(|it| round(*it, RING))).collect(),
        taken: pieces(&best(&[&others[..], way].concat())).into_iter().chain([BEST]).collect(),
        said: vec![],
        ways: vec![],
        size: [wide, tall],
    };
    let mut order: Vec<usize> = (0..spots.len()).filter(|n| !spots[*n].mine && !guest(&spots[*n])).collect();
    let turn = |n: &usize| !theirs.contains(&spots[*n].at);
    order.sort_by(|a, b| turn(a).cmp(&turn(b)).then(spots[*b].at[0].total_cmp(&spots[*a].at[0])));
    let reach = if order.len() < EACH { f32::MAX } else { NEAR };
    // Whatever the slider can bring counts at once, so that the others keep their names where they are.
    let arranged = |first: bool| {
        let (mut places, mut ever) = (vec![None; spots.len()], bare(&[]));
        for way in mine.iter().flat_map(|n| &spots[*n].dot.did).map(place) {
            let mut here = bare(&[way]);
            let name = mine.filter(|_| first).and_then(|n| here.place(&says(&spots[n], way), f32::MAX));
            ever.dots.push(round(way, RING));
            ever.taken.extend(&here.taken);
            ever.said.extend(&here.said);
            if let Some(n) = mine.filter(|n| spots[*n].at == way) {
                places[n] = name;
            }
        }
        for (n, a) in ever.said.iter().enumerate() {
            for b in &ever.said[..n] {
                ever.ways.extend(
                    (1..8)
                        .map(|part| part as f32 / 8.0)
                        .map(|part| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * part)),
                );
            }
        }
        order.iter().for_each(|n| places[*n] = ever.place(&says(&spots[*n], spots[*n].at), reach));
        places
    };
    // The chosen name first. Where that leaves too little room for the others it takes what they leave.
    let without = |places: &[Option<Place>]| order.iter().filter(|n| places[**n].is_none()).count();
    let mut places = arranged(true);
    if without(&places) > 0 {
        let other = arranged(false);
        if without(&other) < without(&places) {
            places = other;
        }
    }
    let mut now = bare(mine.map(|n| spots[n].at).as_slice());
    for n in 0..spots.len() {
        if let Some(found) = places[n] {
            now.takes(&says(&spots[n], spots[n].at), found);
        }
    }
    for n in mine.into_iter().chain((0..spots.len()).filter(|n| guest(&spots[*n]))) {
        if places[n].is_none() {
            places[n] = now.place(&says(&spots[n], spots[n].at), f32::MAX);
        }
    }
    let to = |[x, y]: [f32; 2]| format!("transform: translate({x:.1}px, {y:.1}px)");
    let (mut under, mut nodes, mut words) =
        (NodeId::default(), vec![NodeId::default(); spots.len()], vec![NodeId::default(); spots.len()]);
    let node = ui!(retain doc, at =>
        <div class="chart" role="group" aria-label="How well each model works, and what a task costs">
            <p class="chart-score" class:index={index}>{if index { INDEX } else { "Score" }}</p>
            <div ref={its} class="chart-field">
                <p class="chart-best">"Best value"</p>
                if dots.is_empty() && !c.all.is_empty() { <p class="chart-none">"No numbers for these models"</p> }
                for (y, score) in field.scores(), key = score { <span class="chart-left digits" style={format!("top: {y:.1}px")}>{score.to_string()}</span> }
                for (x, price) in field.dollars(), key = price.clone() { <span class="chart-under digits" style={format!("left: {x:.1}px")}>{price}</span> }
                <div ref={&mut under} class="chart-line" aria-hidden="true"></div>
                if let Some(n) = mine { <i class="chart-ring" style={to(spots[n].at)} aria-hidden="true"></i> }
                for (n, i, it, node) in spots.iter().zip(&mut nodes).enumerate().map(|(n, (it, node))| (n, it.dot.model, it, node)), key = i {
                    <button ref={node} class={format!("chart-dot by-{}", it.dot.maker.to_lowercase())} class:chosen={it.mine} class:pale={!it.exact}
                        class:chart-told={has(it.dot, told)} style={to(it.at)} aria-label={format!("{}{}", c.title(it.dot.model), it.did.says)}
                        title={if index { format!("{}{}", c.title(i), it.did.says) } else if places[n].is_none() { c.title(it.dot.model).to_owned() } else { String::new() }}
                        on:click={press(move |n| super::models::takes(n, i))}
                        on:pointerenter={move |doc: &mut Document, _: &mut Event| over(doc, i, true)}
                        on:pointerleave={move |doc: &mut Document, _: &mut Event| over(doc, i, false)}><i></i></button>
                }
                for ((it, place), node) in spots.iter().zip(&places).zip(&mut words).filter_map(|((it, place), node)| Some(((it, (*place)?), node))), key = it.dot.model {
                    <span ref={node} class="chart-name" class:chosen={it.mine} class:chart-told={has(it.dot, told)} style={stands(it.at, place, wide)}>{c.title(it.dot.model)}</span>
                }
            </div>
            <div class="chart-foot">
                if index {
                    <button class="act bare chart-from" title={LEADERBOARD}
                        on:click={press(|n| n.browse(LEADERBOARD.into(), |n| n.tell("No browser opened.")))}>"Artificial Analysis"</button>
                } else { <p class="chart-from">{format!("Local {SOURCE}")}</p> }
                <p>"$ per task"</p>
            </div>
        </div>
    );
    let said: Vec<_> = (0..spots.len())
        .filter(|n| places[*n].is_some())
        .map(|n| (nodes[n], if spots[n].mine { RING } else { HALF }, words[n]))
        .collect();
    let all: Vec<_> = spots.iter().map(|it| it.at).chain(places.iter().flatten().map(|it| [it[0], it[1]])).collect();
    if doc.painted::<Line>(under).is_none() {
        doc.set_painted(under, Line::new(line, all, said));
    } else {
        let now = doc.now;
        doc.update_painted::<Line, _>(under, |it| it.goes(line, all, said, now));
    }
    node
}

#[cfg(test)]
mod tests {
    use stencil_ui::{InputEvent, Key, Modifiers, Pointer, PointerButton};

    use super::*;
    use crate::tests::Screen;

    fn with_table(before: impl FnOnce(&std::path::Path)) -> Screen {
        Screen::with(|data| {
            let folder = data.join("window");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(
                folder.join("comparison.csv"),
                include_bytes!("../../../crates/nova-desk/tests/synthetic-comparison.csv"),
            )
            .unwrap();
            before(data);
        })
    }

    /// Beside the chart it is narrow: the line with the press keeps its whole name, and the slider says the effort.
    #[test]
    fn the_line_with_the_press_for_new_chats_keeps_its_whole_name_beside_the_chart() {
        let mut s = opens(30);
        let astra = s.window.nova.desk.choosing().unwrap().all.iter().position(|it| it.name.contains("Astra")).unwrap();
        s.window.nova.act(|d| d.take_model(astra));
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        s.press(".model");
        s.run(400.0);
        let first = s.all(".both .model-row")[0];
        assert!(s.window.ui.text_content(first).ends_with("Use for new chats"), "{}", s.window.ui.text_content(first));
        let (name, effort) = (s.part(first, ".models-name"), s.part(first, ".models-effort"));
        assert_eq!(s.rect(effort)[2], 0.0, "the effort takes the room of the name");
        assert!(s.window.ui.scroll_size(name).w <= s.window.ui.box_size(name).w + 0.5, "its name is cut");
    }

    #[test]
    fn intelligence_index_beside_the_models() {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("agents.json"), crowd(8).to_string()).unwrap();
            let folder = data.join("window");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(
                folder.join("intelligence.csv"),
                include_bytes!("../../../crates/nova-desk/tests/synthetic-comparison.csv"),
            )
            .unwrap();
        });
        s.until("a model", |s| !s.all(".model").is_empty());
        s.press(".model");
        s.until("its models", |s| s.each(".model-one").contains(&"Opus 5.6".into()));
        // The first row appears during the sheet's opening scale transition.
        s.run(200.0);
        assert_eq!(s.says(".chart-score"), "Artificial Analysis Intelligence Index");
        assert_eq!(s.all(".chart-dot").len(), 8);
        assert_eq!(s.rect(s.one(".models"))[2], 796.0);
        let opus = s.window.nova.desk.choosing().unwrap().all.iter().position(|it| it.name == "Opus 5.6").unwrap();
        s.window.nova.act(|d| d.take_model(opus));
        for (step, score) in [(0, "64"), (4, "88")] {
            s.window.nova.act(|d| d.take_effort(step));
            s.run(500.0);
            assert_eq!(s.says(".model-row.on .model-index"), score);
        }
        s.still("intelligence-index");
        let sol = s.window.nova.desk.choosing().unwrap().all.iter().position(|it| it.name == "GPT-6.2 Sol").unwrap();
        s.window.nova.act(|d| d.take_model(sol));
        s.run(400.0);
        assert_eq!(s.says(".model-row.on .model-index"), "46");
        assert_eq!(s.each(".model-index")[0], "88");
        let [left, top, width, height] = s.rect(s.one(".slider"));
        let (y, pointer, mods, button) =
            (top + height / 2.0, Pointer::default(), Modifiers::default(), PointerButton::Primary);
        s.does(InputEvent::PointerDown { x: left + width - 12.0, y, button, clicks: 1, pointer, mods });
        let x = left + width / 2.0;
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.run(48.0);
        assert_eq!(s.says(".model-row.on .model-index"), "42");
        assert_eq!(s.window.nova.desk.choosing().unwrap().effort, 4);
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        s.run(400.0);
        assert_eq!(s.window.nova.desk.choosing().unwrap().effort, 2);
        s.still("intelligence-sol");
    }

    #[test]
    fn without_a_local_table_only_the_list_opens() {
        let mut s = Screen::with(|data| std::fs::write(data.join("agents.json"), crowd(8).to_string()).unwrap());
        s.until("a model", |s| !s.all(".model").is_empty());
        s.press(".model");
        s.until("its models", |s| s.each(".model-row").contains(&"Opus 5.6".into()));
        // The first row appears during the sheet's opening scale transition.
        s.run(200.0);
        assert!(s.all(".chart").is_empty());
        assert_eq!(s.rect(s.one(".models"))[2], 560.0);
    }

    #[test]
    fn no_name_lies_over_another_one_over_a_dot_or_the_line_and_none_stands_outside() {
        let mut luck = 7u32;
        let mut next = |most: f32| {
            luck = luck.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (luck >> 16) as f32 / 65_536.0 * most
        };
        let mut said = 0;
        for _ in 0..200 {
            let dots: Vec<_> = (0..8)
                .map(|_| Says {
                    at: [next(440.0), next(FIELD[1])],
                    half: HALF,
                    name: "GPT-6.3 Astra",
                    best: next(1.0) > 0.5,
                })
                .collect();
            let mut taken: Vec<Place> = dots.iter().map(|it| round(it.at, HALF)).collect();
            taken.extend(pieces(&[[0.0, 180.0], [440.0, 20.0]]));
            let mut names = Names {
                dots: taken[..8].to_vec(),
                taken: taken[8..].to_vec(),
                said: vec![],
                ways: vec![],
                size: [440.0, FIELD[1]],
            };
            let all: Vec<_> = dots.iter().map(|it| names.place(it, f32::MAX)).collect();
            let found: Vec<_> = all.iter().flatten().collect();
            said += found.len();
            for (n, a) in found.iter().enumerate() {
                assert!(a[0] >= 0.0 && a[0] + a[2] <= 440.0 && a[1] >= 0.0 && a[1] + a[3] <= FIELD[1], "{a:?}");
                assert!(!found[n + 1..].iter().any(|b| meet(a, b)), "{found:?}");
                assert!(!taken.iter().any(|b| meet(a, b)), "{a:?}");
                for (dot, own) in dots.iter().zip(&all).filter_map(|(dot, own)| Some((dot, (*own)?))) {
                    let lead = leads(dot.at, dot.half, own).map(|lead| pieces(&lead)).unwrap_or_default();
                    assert!(own == **a || !lead.iter().any(|b| meet(a, b)), "a line to {own:?} goes over {a:?}");
                }
            }
        }
        assert!(said >= 1_590, "of eight wherever they stand nearly each has a name: {said} of 1600");
    }

    /// Ten times the price is the same way across everywhere, dear is right, better is up, and one alone is in the middle.
    #[test]
    fn the_dear_and_better_is_at_the_upper_right() {
        let dot = |cost, score| Dot {
            model: 0,
            ways: vec![0],
            maker: "xAI",
            older: false,
            usual: 0,
            did: vec![Did { effort: None, says: String::new(), score, cost }],
        };
        let all = [dot(0.2, 30.0), dot(2.0, 40.0), dot(20.0, 50.0)];
        let field = Field::new(&all, 440.0, FIELD[1]);
        let [a, b, c] = all.map(|it| [field.x(it.did[0].cost), field.y(it.did[0].score)]);
        assert!(
            (a[0] - b[0] - (b[0] - c[0])).abs() < 0.01 && a[0] < b[0] && a[1] > b[1] && b[1] > c[1],
            "{a:?} {b:?} {c:?}"
        );
        assert_eq!((a[0], c[0], c[1]), (18.0, 422.0, 24.0));
        let marks = field.dollars();
        for (x, says) in &marks {
            assert!((field.x(says[1..].parse().unwrap()) - x).abs() < 0.1, "{says} stands where it is: {marks:?}");
        }
        assert!(["$1", "$10"].iter().all(|it| marks.iter().any(|(_, says)| says == it)), "{marks:?}");
        assert_eq!(field.scores().iter().map(|it| it.1).collect::<Vec<_>>(), [30, 35, 40, 45]);
        let alone = Field::new(&[dot(5.0, 50.0)], 440.0, FIELD[1]);
        assert!((alone.x(5.0) - 220.0).abs() < 0.1 && (alone.y(50.0) - (24.0 + (FIELD[1] - 44.0) / 2.0)).abs() < 0.1);
    }

    /// The list was opened right after the start, before its program had said its models: they come while it is open.
    #[test]
    fn the_line_goes_through_the_best_and_the_list_and_the_chart_light_up_together() {
        let claude = |data: &std::path::Path, hangs: bool| {
            let all =
                |name: &str| serde_json::json!({"name": name, "efforts": ["low", "medium", "high", "xhigh", "max"]});
            let models = ["Opus 5.6", "Haiku 5.5", "GPT-6.2 Sol", "Mystery"].map(all);
            let one = |name: &str, hangs: bool| serde_json::json!({"name": name, "label": name, "version": "1", "signed_in": true, "models": models, "hangs": hangs});
            // Two ways lead to each of them.
            std::fs::write(
                data.join("agents.new"),
                serde_json::json!([one("claude", hangs), one("omp", hangs)]).to_string(),
            )
            .unwrap();
            std::fs::rename(data.join("agents.new"), data.join("agents.json")).unwrap();
        };
        let mut s = with_table(|data| claude(data, true));
        s.until("a model", |s| !s.all(".model").is_empty());
        s.press(".model");
        s.run(200.0);
        assert_eq!(
            (
                s.each(".model-row").into_iter().filter(|it| it == "Opus 5.6").collect::<Vec<_>>().len(),
                s.all(".chart").len()
            ),
            (0, 1)
        );
        let at = s.rect(s.one(".models"));
        claude(s.folder(), false);
        s.until("its models", |s| {
            s.each(".model-row").into_iter().filter(|it| it == "Opus 5.6").collect::<Vec<_>>().len() == 2
        });
        s.run(48.0);
        assert_eq!(s.rect(s.one(".models")), at, "nothing jumps");
        let name =
            |s: &Screen, it| s.window.ui.attr(it, "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap();
        let dots = |s: &Screen, what: &str| s.all(what).into_iter().map(|it| name(s, it)).collect::<Vec<_>>();
        // One dot each, where it begins: Opus is chosen, and its program puts it at high.
        let [opus, haiku, sol] = [
            "Opus 5.6, High: 76.0 %, $8.00 a task",
            "Haiku 5.5, High: 25.0 %, $0.25 a task",
            "GPT-6.2 Sol, High: 42.0 %, $1.00 a task",
        ];
        assert_eq!(dots(&s, ".chart-dot"), [opus, haiku, sol], "each once, whatever leads to it");
        let mut named = s.each(".chart-name");
        named.sort();
        assert_eq!(named, ["GPT-6.2 Sol", "Haiku 5.5", "Opus 5.6"]);
        let row = |s: &mut Screen, name: &str| {
            let it = *s.all(".model-row").iter().find(|it| s.window.ui.text_content(**it) == name).unwrap();
            s.window.ui.scroll_into_view(it, stencil_ui::ScrollBlock::Nearest);
            s.run(48.0);
            it
        };
        let its = row(&mut s, "GPT-6.2 Sol");
        s.over(its);
        s.run(48.0);
        assert_eq!(dots(&s, ".chart-told.chart-dot"), [sol]);
        let mystery = row(&mut s, "Mystery");
        s.over(mystery);
        s.run(48.0);
        assert!(s.all(".chart-told").is_empty(), "nothing is said of one without numbers");
        let its = s.all(".chart-dot")[0];
        s.press_with(its, PointerButton::Primary);
        // The other way round, and a press chooses it. The effort stays, and what was chosen goes back to where it begins.
        s.window.nova.act(|d| d.take_effort(0));
        s.run(400.0);
        assert_eq!(dots(&s, ".chart-dot.chosen"), ["Opus 5.6, Low: 64.0 %, $4.00 a task"]);
        let its = s.all(".chart-dot")[1];
        s.over(its);
        s.run(48.0);
        assert_eq!(s.says(".model-row.over"), "Haiku 5.5");
        s.press_with(its, PointerButton::Primary);
        s.run(48.0);
        assert_eq!((s.says(".model-row.on .models-name"), s.says(".hard-name")), ("Haiku 5.5".into(), "Low".into()));
        assert_eq!(s.says(".model-row.on .models-new"), "Use for new chats", "new chats begin with Opus");
        let name = s.one(".model-row.on .models-name");
        assert!(
            s.window.ui.scroll_size(name).w <= s.window.ui.box_size(name).w + 0.5,
            "beside the press its name is cut"
        );
        assert_eq!(dots(&s, ".chart-dot"), [opus, "Haiku 5.5, Low: 21.0 %, $0.13 a task", sol]);
        // The slider and the chart are one thing, also while the knob is held.
        s.over_nothing();
        let slider = s.one(".slider");
        let r = s.rect(slider);
        let (y, pointer, mods, button) =
            (r[1] + r[3] / 2.0, Pointer::default(), Modifiers::default(), PointerButton::Primary);
        s.does(InputEvent::PointerDown { x: r[0] + 12.0, y, button, clicks: 1, pointer, mods });
        s.does(InputEvent::PointerMove { x: r[0] + r[2] / 2.0, y, pointer, mods });
        s.run(48.0);
        assert_eq!(dots(&s, ".chart-dot.chosen"), [haiku]);
        assert_eq!(s.window.nova.desk.choosing().unwrap().effort, 0, "it is only held");
        s.does(InputEvent::PointerUp { x: r[0] + r[2] / 2.0, y, button, pointer, mods });
        s.window.ui.focus(slider);
        s.key(Key::End, Modifiers::default());
        s.run(48.0);
        let effort = "Max";
        assert_eq!(dots(&s, ".chart-dot.chosen"), [format!("Haiku 5.5, {effort}: 29.0 %, $0.50 a task")]);
        // Under the field stands where the numbers are from, and nothing else.
        assert_eq!(s.says(".chart-foot"), "Local comparison.csv$ per task");
        let foot = s.one(".chart-foot");
        let last = s.window.ui.children(s.one(".chart")).last().copied();
        assert_eq!((last, s.says(".chart").contains("Anthropic")), (Some(foot), false));

        // Where there is little room the names stand alone.
        s.key(Key::Escape, Modifiers::default());
        s.window.ui.set_viewport(700.0, 900.0, 1.0);
        s.run(300.0);
        s.press(".model");
        s.run(200.0);
        assert!(s.all(".chart").is_empty());
        let sheet = s.one(".models");
        assert_eq!(s.rect(sheet)[2], 560.0);
    }

    const REAL: usize = 99;

    fn crowd(many: usize) -> serde_json::Value {
        let ours = ["Opus 5.6", "Fable 5.2", "Sonnet 5.6", "Haiku 5.5"];
        let theirs = ["GPT-6.3 Astra", "GPT-6.2 Sol", "GPT-6.1 Terra", "GPT-6 Luna"];
        let others = ["Gemini 4 Neon", "Gemini Helium", "Grok 4.7", "Muse Ember 1.1", "Ergo", "Kimi K3"];
        let old = [
            "Opus 5.5",
            "Opus 5",
            "Sonnet 5.5",
            "Sonnet 5",
            "Haiku 4.5",
            "Grok 4.6",
            "Muse Spark 1.3",
            "GPT-6.2 Astra",
            "GPT-6.1 Sol",
            "GPT-5.6 Sol",
        ];
        let more = ["Gemini 4 Carbon", "Gemini 4 Hydrogen", "Gemini 4 Argon", "Mystery", "Qwen 4", "GLM 5"];
        let agent = |name: &str, label: &str, models: Vec<&str>| {
            let efforts = ["low", "medium", "high", "xhigh", "max"];
            let models: Vec<_> = models.iter().map(|it| serde_json::json!({"name": it, "efforts": efforts})).collect();
            serde_json::json!({"name": name, "label": label, "version": "1", "signed_in": true, "models": models})
        };
        let (claude, codex) =
            (agent("claude", "Claude Code", ours[..many.min(4)].to_vec()), agent("codex", "Codex", theirs.to_vec()));
        match many {
            // As many as somebody has who works with four programs.
            REAL => {
                let older = [
                    "Opus 5.5",
                    "Opus 5",
                    "Opus 4.8",
                    "Sonnet 5.5",
                    "Sonnet 5",
                    "Sonnet 4.6",
                    "Haiku 4.5",
                    "Fable 5.1",
                    "Fable 5",
                    "Opus 4.7",
                ];
                let codex = [&theirs[..], &["GPT-6.2 Astra", "GPT-6.1 Sol", "GPT-5.6 Sol"]].concat();
                vec![
                    agent("claude", "Claude Code", [&ours[..], &older].concat()),
                    agent("codex", "Codex", codex),
                    agent("gemini", "Gemini", vec!["Gemini 4 Neon", "Gemini 4 Carbon", "Gemini Helium"]),
                    agent("grok", "Grok", vec!["Grok 4.7", "Grok 4.6"]),
                ]
            }
            3 => vec![claude],
            8 => vec![claude, codex],
            14 => vec![claude, codex, agent("opencode", "OpenCode", others.to_vec())],
            _ => vec![claude, codex, agent("opencode", "OpenCode", [&others[..], &old, &more].concat())],
        }
        .into()
    }

    /// With the list open and Opus 5.6 at high chosen.
    fn opens(many: usize) -> Screen {
        let mut s = with_table(|data| std::fs::write(data.join("agents.json"), crowd(many).to_string()).unwrap());
        s.until("a model", |s| !s.all(".model").is_empty());
        s.press(".model");
        let is = |s: &Screen, it| {
            s.window
                .ui
                .attr(it, "aria-label")
                .is_some_and(|it| it.text().is_some_and(|it| it.starts_with("Opus 5.6, High")))
        };
        let opus = |s: &Screen| s.all(".chart-dot").into_iter().find(|it| is(s, *it));
        s.until("its dot", |s| opus(s).is_some());
        s.run(200.0);
        let opus = opus(&s).unwrap();
        s.press_with(opus, PointerButton::Primary);
        s.window.nova.act(|d| d.take_effort(2));
        s.over_nothing();
        s.run(400.0);
        s
    }

    /// Of eight each has its name, and that of the chosen one goes with its ring as the slider moves. The others and the
    /// numbers at the edges stay where they are.
    #[test]
    fn the_name_of_the_chosen_one_stands_at_its_ring_and_eight_all_have_one() {
        let mut s = opens(8);
        for (w, h) in [(900.0, 700.0), (1440.0, 900.0)] {
            s.window.ui.set_viewport(w, h, 1.0);
            s.run(400.0);
            let slider = s.one(".slider");
            s.window.ui.focus(slider);
            s.key(Key::Home, Modifiers::default());
            let mut stays = None;
            for step in 0..5 {
                s.run(400.0);
                let mut said = s.each(".chart-name");
                said.sort();
                assert_eq!(
                    said,
                    [
                        "Fable 5.2",
                        "GPT-6 Luna",
                        "GPT-6.1 Terra",
                        "GPT-6.2 Sol",
                        "GPT-6.3 Astra",
                        "Haiku 5.5",
                        "Opus 5.6",
                        "Sonnet 5.6"
                    ],
                    "at {w}, step {step}"
                );
                let ([x, y, wide, high], ring) = (s.rect(s.one(".chart-name.chosen")), s.rect(s.one(".chart-ring")));
                assert_eq!(middle(ring), middle(s.rect(s.one(".chart-dot.chosen"))));
                let [rx, ry] = middle(ring);
                let far = (rx - rx.clamp(x, x + wide)).hypot(ry - ry.clamp(y, y + high));
                assert!(far < 48.0, "{far} from its ring at {w}, step {step}");
                let still: Vec<_> = s
                    .all(".chart-dot:not(.chosen), .chart-name:not(.chosen), .chart-left, .chart-under")
                    .into_iter()
                    .map(|it| s.rect(it))
                    .collect();
                assert_eq!(*stays.get_or_insert(still.clone()), still, "at {w}, step {step}");
                s.key(Key::Right, Modifiers::default());
            }
        }
    }

    /// Where two dots are close, a name between them would be read as the other one's.
    #[test]
    fn a_name_without_a_line_is_nearer_to_its_own_dot_than_to_any_other() {
        let label =
            |s: &Screen, it| s.window.ui.attr(it, "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap();
        let (mut wrong, mut seen) = (vec![], 0);
        for many in [3, 8, 14, REAL] {
            let mut s = opens(many);
            for (w, h) in [(900.0, 700.0), (1440.0, 900.0)] {
                s.window.ui.set_viewport(w, h, 1.0);
                for chosen in s.window.nova.desk.chart().iter().map(|it| it.model).collect::<Vec<_>>() {
                    s.window.nova.act(|d| d.take_model(chosen));
                    for step in 0..5 {
                        s.window.nova.act(|d| d.take_effort(step));
                        s.jump(1.0);
                        s.jump(1.0);
                        let dots: Vec<_> =
                            s.all(".chart-dot").into_iter().map(|it| (label(&s, it), middle(s.rect(it)))).collect();
                        for it in s.all(".chart-name") {
                            let (name, rect) = (s.window.ui.text_content(it), s.rect(it));
                            let own = dots.iter().find(|it| it.0.split([',', ':']).next() == Some(&*name)).unwrap().1;
                            let half = if s.window.ui.has_class(it, "chosen") { RING } else { HALF };
                            seen += 1;
                            let other = dots
                                .iter()
                                .filter(|it| it.1 != own)
                                .min_by(|a, b| far(a.1, rect).total_cmp(&far(b.1, rect)));
                            if let Some(other) = other.filter(|other| {
                                leads(own, half, rect).is_none() && far(other.1, rect) <= far(own, rect)
                            }) {
                                wrong.push(format!(
                                    "{name} beside {} of {many} at {w}: {own:?} {:?} {rect:?}",
                                    other.0, other.1
                                ));
                            }
                        }
                    }
                }
            }
        }
        wrong.sort();
        wrong.dedup();
        assert!(seen > 2_000 && wrong.is_empty(), "of {seen}: {wrong:#?}");
    }

    /// The dot, its ring, its name and the line go there together, turn round on their way, and then no picture is drawn.
    #[test]
    fn the_chosen_one_glides_with_its_ring_its_name_and_the_line_and_turns_round_on_its_way() {
        let mut s = opens(8);
        s.window.nova.act(|d| d.take_effort(0));
        s.run(500.0);
        assert!(!s.window.ui.animating(), "nothing moves at rest");
        let all = [".chart-dot.chosen", ".chart-ring", ".chart-name.chosen"].map(|it| s.one(it));
        let line = s.one(".chart-line");
        let at = |s: &mut Screen| {
            let now = s.now;
            let [dot, ring, name] =
                all.map(|it| s.window.ui.rect_now(it).raw()).map(|r| [r.x + r.w / 2.0, r.y + r.h / 2.0]);
            let calm = s.window.ui.reduced_motion;
            let field = s.window.ui.rect_now(line).raw();
            let ways = s.window.ui.painted::<Line>(line).unwrap().at(now, calm).0;
            let still = s.all(".chart-dot:not(.chosen)")[1];
            let still = s.window.ui.rect_now(still).raw();
            // How far the line runs from the dot, and from Sonnet, which is on it all the time.
            let near = ways
                .windows(2)
                .flat_map(|it| {
                    (0..=20)
                        .map(|n| n as f32 / 20.0)
                        .map(|n| [0, 1].map(|k| it[0][k] + (it[1][k] - it[0][k]) * n))
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            let far = |to: [f32; 2]| {
                near.iter().map(|[x, y]| (field.x + x - to[0]).hypot(field.y + y - to[1])).fold(f32::MAX, f32::min)
            };
            assert!(far([still.x + still.w / 2.0, still.y + still.h / 2.0]) < 1.0, "it keeps to those that stay");
            (dot, ring, name, far(dot))
        };
        let way = |s: &mut Screen, many: usize| {
            let mut way = vec![at(s)];
            for _ in 0..many {
                s.frame();
                way.push(at(s));
            }
            way
        };
        let low = at(&mut s);
        s.window.nova.act(|d| d.take_effort(4));
        let there = way(&mut s, 20);
        let max = there[20];
        println!("{there:?}");
        let far = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let whole = far(low.0, max.0);
        assert!(whole > 60.0 && there[0].0 == low.0, "it has a way to go: {whole}");
        let steps = |way: &[([f32; 2], [f32; 2], [f32; 2], f32)]| {
            for pair in way.windows(2) {
                assert!(far(pair[0].0, pair[1].0) < whole * 0.5, "no leap: {pair:?}");
                assert!(far(pair[0].2, pair[1].2) < whole * 0.6 + 10.0, "its name neither: {pair:?}");
                assert!(far(pair[1].0, pair[1].1) < 0.1, "the ring lies round it: {pair:?}");
                assert!(pair[1].3 < 6.0, "the line goes along: {pair:?}");
            }
        };
        steps(&there);
        assert!(
            there.iter().filter(|it| far(it.0, low.0) > 1.0 && far(it.0, max.0) > 1.0).count() >= 5,
            "it is seen on its way: {there:?}"
        );
        assert!(far(there[13].0, max.0) > 0.0 && far(there[16].0, max.0) < 0.1, "in about 220 ms");
        assert!(!s.window.ui.animating(), "and then nothing moves");
        // Back, and in the middle of it there again.
        s.window.nova.act(|d| d.take_effort(0));
        let back = way(&mut s, 3);
        s.window.nova.act(|d| d.take_effort(4));
        let turns = way(&mut s, 20);
        println!("{back:?} {turns:?}");
        assert!(far(back[3].0, max.0) > 5.0 && far(back[3].0, low.0) > 5.0 && turns[0].0 == back[3].0);
        steps(&back);
        steps(&turns);
        assert_eq!(turns[20].0, max.0);
        // Another model: the ring goes over to it, and the one before back to where it begins.
        let (ring, high) = (all[1], s.window.nova.desk.chart()[1].model);
        s.window.nova.act(|d| d.take_model(high));
        s.frame();
        s.frame();
        let between = s.window.ui.rect_now(ring).raw();
        s.run(400.0);
        let (ends, dot) = (s.window.ui.rect_now(ring).raw(), s.one(".chart-dot.chosen"));
        assert_ne!(dot, all[0]);
        assert_eq!(middle([ends.x, ends.y, ends.w, ends.h]), middle(s.rect(dot)));
        assert!(far([between.x, between.y], [ends.x, ends.y]) > 5.0, "it is seen on its way");
        // With less motion all of it is there at once.
        s.window.ui.set_reduced_motion(true);
        s.window.nova.act(|d| d.take_effort(0));
        s.frame();
        s.frame();
        let once = s.rect(dot);
        s.run(400.0);
        assert_eq!(s.rect(dot), once);
    }

    /// A model stands at the effort its program begins with, and at one without a number it stays where it is and is pale.
    #[test]
    fn it_begins_where_its_program_says_and_is_pale_where_nobody_tried_it() {
        let models = serde_json::json!([
            {"name": "Opus 5.6", "efforts": ["low", "medium", "high"]},
            {"name": "GPT-6.2 Sol", "efforts": ["low", "medium", "high"], "usual": "low"},
            {"name": "Haiku 5.5", "efforts": ["medium", "high", "ultra"]}]);
        let agents = serde_json::json!([{"name": "claude", "label": "Claude", "version": "1", "signed_in": true, "models": models},
            {"name": "grok", "label": "Grok", "version": "1", "signed_in": false, "models": ["Grok 4.7"]}]);
        let mut s = with_table(|data| std::fs::write(data.join("agents.json"), agents.to_string()).unwrap());
        s.until("a model", |s| !s.all(".model").is_empty());
        s.press(".model");
        s.until("its dots", |s| !s.all(".chart-dot").is_empty());
        let label =
            |s: &Screen, it| s.window.ui.attr(it, "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap();
        let says = |s: &Screen, what| {
            s.all(what).into_iter().map(|it| label(s, it).split(':').next().unwrap().to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(
            says(&s, ".chart-dot"),
            ["Opus 5.6, Medium", "GPT-6.2 Sol, Low", "Haiku 5.5, High"],
            "and none of a program where nobody is signed in"
        );
        let haiku = s.all(".chart-dot")[2];
        s.press_with(haiku, PointerButton::Primary);
        s.window.nova.act(|d| d.take_effort(2));
        s.run(400.0);
        assert_eq!(
            (s.says(".hard-name"), says(&s, ".chart-dot.pale")),
            ("Ultra".into(), vec!["Haiku 5.5, High".into()])
        );
        s.window.nova.act(|d| d.take_effort(0));
        s.run(400.0);
        assert_eq!(
            (says(&s, ".chart-dot.chosen"), says(&s, ".chart-dot.pale")),
            (vec!["Haiku 5.5, Medium".into()], vec![])
        );
    }

    /// The answer above it and the sidebar stay in sight.
    #[test]
    fn the_sheet_is_small_and_leaves_the_sidebar_alone() {
        for talks in [false, true] {
            for (w, h) in [(1000.0, 800.0), (1440.0, 900.0), (1920.0, 1080.0)] {
                let mut s =
                    with_table(|data| std::fs::write(data.join("agents.json"), crowd(REAL).to_string()).unwrap());
                s.window.ui.set_viewport(w, h, 1.0);
                s.until("a model", |s| !s.all(".model").is_empty());
                if talks {
                    s.say("say One line");
                    s.until("an answer", |s| s.says(".answer").contains("One line"));
                }
                s.press(".model");
                s.until("its dots", |s| !s.all(".chart-dot").is_empty());
                s.run(400.0);
                let ([x, y, wide, high], [left, ..]) = (s.rect(s.one(".models")), s.rect(s.one(".pane.on")));
                // Six providers and what one of them offers are in sight since 28 December. It was 662 by 290.
                assert!((690.0..=704.0).contains(&wide) && high <= 420.0, "{wide} by {high} at {w}");
                assert!(x >= left && y >= 0.0, "from {x}, and the pane from {left} at {w}");
                for row in s.all(".model-row") {
                    assert_eq!(s.rect(row)[3], 26.0);
                }
            }
        }
    }

    /// The field reaches from edge to edge of what the sheet has beside the names, whatever the window, and
    /// its dots go over all of it.
    #[test]
    fn the_chart_fills_its_place_in_every_window() {
        for (agents, index) in [(crowd(REAL), false), (crowd(8), false), (crowd(8), true)] {
            let mut s = if index {
                Screen::with(|data| {
                    std::fs::write(data.join("agents.json"), agents.to_string()).unwrap();
                    std::fs::create_dir_all(data.join("window")).unwrap();
                    let table = include_bytes!("../../../crates/nova-desk/tests/synthetic-comparison.csv");
                    std::fs::write(data.join("window/intelligence.csv"), table).unwrap();
                })
            } else {
                with_table(|data| std::fs::write(data.join("agents.json"), agents.to_string()).unwrap())
            };
            s.until("a model", |s| !s.all(".model").is_empty());
            for (w, h) in [(480.0, 800.0), (860.0, 800.0), (860.0, 640.0), (1440.0, 900.0), (3600.0, 2182.0)] {
                s.window.ui.set_viewport(w, h, 1.0);
                s.run(300.0);
                s.press(".model");
                s.run(500.0);
                let at = format!("at {w} by {h}, index {index}");
                let sheet = s.rect(s.one(".models"));
                if w < 760.0 {
                    let names = s.rect(s.one(".models-names"));
                    assert!(s.all(".chart").is_empty() && names[2] >= sheet[2] - 20.6, "the names have it all {at}");
                } else {
                    fills(&mut s, &at);
                    let end = s.rect(s.one(".chart-field"));
                    // Also when the window changes while it is open.
                    s.window.ui.set_viewport(w + 40.0, h.max(680.0) + 20.0, 1.0);
                    s.run(500.0);
                    fills(&mut s, &format!("{at}, then larger"));
                    s.window.ui.set_viewport(w, h, 1.0);
                    s.run(500.0);
                    let again = s.rect(s.one(".chart-field"));
                    assert!((0..4).all(|k| (again[k] - end[k]).abs() < 0.6), "{again:?}, not {end:?} {at}");
                }
                s.key(Key::Escape, Modifiers::default());
                s.run(300.0);
            }
        }
    }

    fn fills(s: &mut Screen, at: &str) {
        let [sheet, names, chart, field, foot] =
            [".models", ".models-names", ".chart", ".chart-field", ".chart-foot"].map(|it| s.rect(s.one(it)));
        let end = |it: Place| [it[0] + it[2], it[1] + it[3]];
        let near = |a: f32, b: f32| (a - b).abs() < 0.6;
        // The same air at its three edges, and as high as the names with their slider.
        assert!(near(chart[1], sheet[1] + 8.0) && near(end(chart)[0], end(sheet)[0] - 8.0), "{chart:?} {sheet:?} {at}");
        assert!(near(end(foot)[1], end(sheet)[1] - 8.0), "{foot:?} ends in {sheet:?} {at}");
        assert!(near(chart[1], names[1]) && near(end(chart)[1], end(names)[1]), "{chart:?} beside {names:?} {at}");
        let head = s.all(".chart-score.index").first().map_or(0.0, |it| s.rect(*it)[3]);
        assert!(
            near(field[1], chart[1] + head) && near(end(field)[1], end(chart)[1] - 38.0),
            "{field:?} {chart:?} {at}"
        );
        assert!(near(end(field)[0], end(chart)[0]) && near(field[0], chart[0] + 40.0), "{field:?} {chart:?} {at}");
        // The dots are where the field is, and whatever is written stands in it and apart.
        let dots: Vec<_> = s.all(".chart-dot").into_iter().map(|it| middle(s.rect(it))).collect();
        assert!(dots.len() >= 8, "{at}");
        let span = |k: usize| {
            let all = || dots.iter().map(|it| it[k]);
            all().fold(f32::MIN, f32::max) - all().fold(f32::MAX, f32::min)
        };
        assert!(span(0) > field[2] * 0.6 && span(1) > field[3] * 0.5, "{} by {} in {field:?} {at}", span(0), span(1));
        for what in [".chart-name", ".chart-left", ".chart-under"] {
            let all: Vec<_> = s.all(what).into_iter().map(|it| s.rect(it)).collect();
            for (n, a) in all.iter().enumerate() {
                assert!(!all[n + 1..].iter().any(|b| meet(a, b)), "{what} over another one {at}: {all:?}");
                let inside = a[0] >= chart[0] && end(*a)[0] <= end(chart)[0] + 0.6 && end(*a)[1] <= end(chart)[1] + 0.6;
                assert!(inside && a[1] >= chart[1], "{what} outside {at}: {a:?} {chart:?}");
            }
        }
    }

    /// In both looks and in every window: `NOVA_PICTURES=<folder>`.
    #[test]
    #[ignore = "leaves pictures for somebody to look at"]
    fn pictures_of_a_chart_that_fills_its_place() {
        for ground in ["night", "ultra"] {
            let mut s = with_table(|data| std::fs::write(data.join("agents.json"), crowd(REAL).to_string()).unwrap());
            s.until("a model", |s| !s.all(".model").is_empty());
            s.window.nova.act(|d| _ = d.set("frame", ground));
            s.say("say The button sends the order once now, and a second press while it is on its way does nothing.");
            s.until("an answer", |s| s.says(".answer").contains("once now") && s.window.nova.desk.running().is_empty());
            for (w, h, scale) in [
                (480.0, 800.0, 2.0),
                (860.0, 800.0, 2.0),
                (1440.0, 900.0, 2.0),
                (1800.0, 1091.0, 2.0),
                (3600.0, 2182.0, 1.0),
            ] {
                s.window.ui.set_viewport(w, h, scale);
                s.run(400.0);
                s.press(".model");
                s.over_nothing();
                s.run(600.0);
                s.shot(&format!("fills-{ground}-{w}"));
                s.key(Key::Escape, Modifiers::default());
                s.run(300.0);
            }
        }
    }

    /// The older ones are a few words in the list, and in the chart nothing, until one of them is meant.
    #[test]
    fn only_what_the_list_shows_has_a_dot_and_each_dot_says_who_it_is() {
        let mut s = opens(REAL);
        let label =
            |s: &Screen, it| s.window.ui.attr(it, "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap();
        let who = |s: &Screen| {
            s.all(".chart-dot")
                .into_iter()
                .map(|it| label(s, it).split([',', ':']).next().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let rest = who(&s);
        assert!(rest.len() >= 10 && rest.len() <= 12, "{rest:?}");
        // One provider is open at a time.
        let mut listed = vec![];
        s.window.nova.act(|d| d.open_provider(3));
        for n in 0..s.window.nova.desk.choosing().unwrap().providers.len() {
            s.window.nova.act(|d| d.open_provider(n));
            s.run(400.0);
            listed.extend(s.each(".model-one"));
        }
        assert!(rest.iter().all(|it| listed.contains(it)), "{rest:?} of {listed:?}");
        for (w, h) in [(1000.0, 800.0), (1440.0, 900.0)] {
            s.window.ui.set_viewport(w, h, 1.0);
            s.run(400.0);
            for it in s.all(".chart-dot") {
                let name = label(&s, it).split([',', ':']).next().unwrap().to_owned();
                let tip =
                    s.window.ui.attr(it, "title").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default();
                assert_eq!(s.each(".chart-name").contains(&name), tip.is_empty(), "{name} at {w}: {tip:?}");
            }
        }
        // The list has the older ones, too, and the chart keeps to those.
        let claude =
            s.window.nova.desk.choosing().unwrap().providers.iter().position(|it| it.agent == "claude").unwrap();
        s.window.nova.act(|d| d.open_provider(claude));
        s.run(400.0);
        s.press(".models-more");
        s.over_nothing();
        s.run(400.0);
        assert_eq!(who(&s), rest);
        let row = |s: &mut Screen, name: &str| {
            let it = s.all(".model-row").into_iter().find(|it| s.window.ui.text_content(*it) == name);
            let it = it.unwrap_or_else(|| panic!("no {name} in {:?}", s.says(".models")));
            s.window.ui.scroll_into_view_within(it, s.one(".models-all"), stencil_ui::ScrollBlock::Center);
            s.run(48.0);
            it
        };
        let old = row(&mut s, "Opus 5.5");
        let before: Vec<_> = s.all(".chart-name, .chart-dot").into_iter().map(|it| s.rect(it)).collect();
        s.over(old);
        s.run(400.0);
        assert_eq!(
            who(&s).len(),
            rest.len() + 1,
            "over {:?}, the row at {:?} in {:?} of {:?}",
            s.says(".model-row.over"),
            s.rect(old),
            s.all(".models-its").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>(),
            s.rect(s.one(".models-all"))
        );
        assert!(
            who(&s).contains(&"Opus 5.5".into()) && s.each(".chart-name").contains(&"Opus 5.5".into()),
            "under the pointer it is there with its name"
        );
        let after: Vec<_> = s.all(".chart-name, .chart-dot").into_iter().map(|it| s.rect(it)).collect();
        assert!(before.iter().all(|it| after.contains(it)), "and nothing makes room for it");
        s.over_nothing();
        s.run(100.0);
        assert_eq!(who(&s), rest);
        let old = row(&mut s, "Opus 5.5");
        s.press_with(old, PointerButton::Primary);
        s.over_nothing();
        s.run(400.0);
        assert_eq!(label(&s, s.one(".chart-dot.chosen")).split(',').next(), Some("Opus 5.5"));
    }

    /// A tip that says the row again is one word too many.
    #[test]
    fn a_row_has_a_tip_only_where_its_name_is_cut() {
        let long = "A model with a name that goes on and on until no list has room for the whole of it";
        let agents = serde_json::json!([{"name": "claude", "label": "Claude", "version": "1", "signed_in": true, "models": ["Fable 5.2", long]}]);
        let mut s = with_table(|data| std::fs::write(data.join("agents.json"), agents.to_string()).unwrap());
        s.until("a model", |s| !s.all(".model").is_empty());
        s.press(".model");
        s.until("its models", |s| s.each(".model-row").len() >= 2);
        s.run(200.0);
        let tips: Vec<_> = s
            .all(".model-one")
            .into_iter()
            .filter_map(|it| s.window.ui.attr(it, "title").and_then(|it| Some(it.text()?.into_owned())))
            .collect();
        assert_eq!(tips, [long]);
    }

    /// The colours of DESIGN.md on the field and on its green corner.
    #[test]
    fn every_dot_is_seen_on_the_field() {
        let light = |rgb: [f32; 3]| {
            let [r, g, b] = rgb
                .map(|it| it / 255.0)
                .map(|it| if it <= 0.04045 { it / 12.92 } else { ((it + 0.055) / 1.055).powf(2.4) });
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let field = [26.0f32; 3].map(|it| it + (255.0 - it) * 0.07);
        let green = [0, 1, 2].map(|i| field[i] + ([31.0, 184.0, 92.0][i] - field[i]) * 0.08);
        let tokens = include_str!("../tokens.css");
        let by: Vec<_> =
            include_str!("talk.css").split("--by: var(--").skip(1).filter_map(|it| it.split(')').next()).collect();
        assert_eq!(by.len(), 6);
        for name in by {
            let hex = tokens.split(&format!("--{name}: #")).nth(1).unwrap();
            let own = [0, 2, 4].map(|at| f32::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap()));
            for ground in [field, green] {
                let far = light(own) / light(ground);
                assert!(far >= 3.0, "{name} has {far:.1} to 1");
            }
        }
    }

    /// Not a check of looks: `NOVA_PICTURES=<folder>` gets pictures with 3, 7, 14 and 30 models.
    #[test]
    #[ignore = "leaves pictures for somebody to look at"]
    fn pictures() {
        for (w, h) in [(1000.0, 800.0), (1440.0, 900.0)] {
            let mut s = with_table(|data| std::fs::write(data.join("agents.json"), crowd(REAL).to_string()).unwrap());
            s.window.ui.set_viewport(w, h, 2.0);
            s.until("a model", |s| !s.all(".model").is_empty());
            s.say("say The button sends the order once now, and a second press while it is on its way does nothing.");
            s.until("an answer", |s| s.says(".answer").contains("once now") && s.window.nova.desk.running().is_empty());
            s.press(".model");
            s.until("its dots", |s| !s.all(".chart-dot").is_empty());
            let opus = s.window.nova.desk.choosing().unwrap().all.iter().position(|it| it.name == "Opus 5.6").unwrap();
            s.window.nova.act(|d| d.take_model(opus));
            s.over_nothing();
            for (step, says) in [(0, "low"), (4, "max")] {
                s.window.nova.act(|d| d.take_effort(step));
                s.run(500.0);
                s.shot(&format!("real-{says}-{w}"));
            }
        }
        for many in [3, 8, 14, 30] {
            let mut s = opens(many);
            s.key(Key::Escape, Modifiers::default());
            for (w, h) in [(900.0, 700.0), (1440.0, 900.0), (1920.0, 1080.0)] {
                s.window.ui.set_viewport(w, h, 2.0);
                s.run(300.0);
                s.press(".model");
                s.over_nothing();
                s.run(500.0);
                s.shot(&format!("models-{many}-{w}"));
                s.key(Key::Escape, Modifiers::default());
                s.run(300.0);
            }
        }
        // Each effort, and one glide from the lowest to the highest.
        for (w, h) in [(900.0, 700.0), (1440.0, 900.0)] {
            let mut s = opens(8);
            s.key(Key::Escape, Modifiers::default());
            s.window.ui.set_viewport(w, h, 2.0);
            s.run(300.0);
            s.press(".model");
            s.over_nothing();
            for step in 0..5 {
                s.window.nova.act(|d| d.take_effort(step));
                s.run(500.0);
                s.shot(&format!("step-{step}-{w}"));
            }
            s.window.nova.act(|d| d.take_effort(0));
            s.run(500.0);
            s.window.nova.act(|d| d.take_effort(4));
            for n in 0..6 {
                s.frame();
                s.frame();
                s.shot(&format!("glide-{n}-{w}"));
            }
        }
    }
}
