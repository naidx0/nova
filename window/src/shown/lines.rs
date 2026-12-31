//! A chart that goes along a number or along the days, as lines: each from edge to edge, with its name and its last number at
//! its end, and a dot where two of them meet.

use nova_model::sums::{Head, Row};
use stencil_ui::{Document, NodeId, ui};

use super::sums::{Figure, LETTER, Look, number_in};

/// How high the ground of a chart is, a name with its number at the end of a line, and what lies over the highest point.
const GROUND: f32 = 176.0;
const END: f32 = 40.0;
const OVER: f32 = 12.0;
/// More lines than that have their names above, because at their ends is no room.
const ENDS: usize = 4;

/// `60k`, as one reads it beside an axis.
fn short(is: f64) -> String {
    let (by, sign) = [(1e9, "bn"), (1e6, "M"), (1e3, "k")]
        .into_iter()
        .find(|it| is.abs() >= it.0 * 10.0 || is.abs() >= it.0 && is % (it.0 / 10.0) == 0.0)
        .unwrap_or((1.0, ""));
    format!("{}{sign}", (is / by * 1e6).round() / 1e6)
}

/// The lines of an axis from here to there: three to five of them, at numbers one counts in.
fn ticks((low, high): (f64, f64)) -> Vec<f64> {
    let rough = (high - low) / 3.5;
    let ten = 10_f64.powf(rough.log10().floor());
    let by = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|it| it * ten).find(|it| *it >= rough * 0.999).unwrap_or(rough);
    let (from, to) = ((low / by - 1e-9).ceil() as i64, (high / by + 1e-9).floor() as i64);
    (from..=to).map(|it| it as f64 * by).collect()
}

/// As near as they come to where they belong, one below the other.
fn apart(places: &[f32], high: f32, room: f32) -> Vec<f32> {
    let mut order: Vec<_> = (0..places.len()).collect();
    order.sort_by(|a, b| places[*a].total_cmp(&places[*b]));
    let mut all = places.to_vec();
    let mut from = 0.0;
    for n in &order {
        all[*n] = all[*n].max(from);
        from = all[*n] + high;
    }
    let mut to = room;
    for n in order.iter().rev() {
        all[*n] = all[*n].min(to - high);
        to = all[*n];
    }
    all
}

/// What is counted there is time, so that one can say now and after.
fn is_time(head: Option<&Head>) -> bool {
    let of = head.map_or("", |it| it.name.trim()).to_lowercase();
    ["hours", "days", "weeks", "months", "years"].contains(&&*of)
}

/// Where two lines meet, when they do it once: how far along, and at which number.
fn crosses(along: &[f64], a: &[f64], b: &[f64]) -> Option<(f64, f64)> {
    let far: Vec<_> = a.iter().zip(b).map(|(a, b)| a - b).collect();
    let mut all = (1..far.len())
        .filter(|n| far[n - 1] * far[*n] < 0.0 || far[*n] == 0.0 && n + 1 < far.len() && far[n - 1] * far[n + 1] < 0.0);
    let n = all.next().filter(|_| all.next().is_none())?;
    let part = far[n - 1] / (far[n - 1] - far[n]);
    Some((along[n - 1] + (along[n] - along[n - 1]) * part, a[n - 1] + (a[n] - a[n - 1]) * part))
}

/// `6 years`: what is counted along the axis, behind a number that says nothing of it.
fn counted(name: &str, head: Option<&Head>) -> String {
    let is_bare = name.chars().all(|it| it.is_ascii_digit() || matches!(it, '.' | ','));
    let of = head.map_or("", |it| it.name.trim());
    let fits = of.ends_with('s') && !of.contains(' ') || (1..4).contains(&of.chars().count());
    if !is_bare || !fits { name.into() } else { format!("{name} {}", of.to_lowercase()) }
}

/// Along a number or the days. A line goes from edge to edge, with its name and its last number at its end, and where two meet
/// there is a dot that says where that is.
pub fn draw(
    doc: &mut Document,
    at: NodeId,
    look: &Look<'_>,
    figure: &Figure,
    rows: &[&Row],
    (low, high): (f64, f64),
) -> NodeId {
    let sheet = &figure.sheet;
    let (heads, along) = (&sheet.heads, &sheet.along);
    let many = rows[0].cells.len();
    let (from, to) = (along[0], along[along.len() - 1]);
    let across = |it: f64| (it - from) / (to - from);
    let up = |it: f64| ((it - low) / (high - low)).clamp(0.0, 1.0);
    // What is there of each line, one point for each row.
    let all: Vec<Vec<Option<f64>>> = (0..many)
        .map(|n| {
            let is =
                |row: &&Row| row.cells.get(n).and_then(number_in).map(|id| look.now[id]).filter(|it| it.is_finite());
            rows.iter().map(is).collect()
        })
        .collect();
    let path = |points: &mut dyn Iterator<Item = Option<(f64, f64)>>| {
        let mut goes = false;
        let mut path = String::new();
        for it in points {
            let Some((x, y)) = it else {
                goes = false;
                continue;
            };
            path += &format!(
                "{}{:.3} {:.3}",
                if std::mem::replace(&mut goes, true) { "L" } else { "M" },
                x * 100.0,
                100.0 - y * 100.0
            );
        }
        path
    };
    let name = |n: usize| heads.get(n + 1).map_or("", |it| &*it.name);
    let is_star = |n: usize| many == 1 || heads.get(n + 1).is_some_and(|it| it.star);
    // The one that counts lies over the others.
    let mut order: Vec<_> = (0..many).collect();
    order.sort_by_key(|n| is_star(*n));
    let ends = many <= ENDS;
    let way = GROUND - OVER;
    let last = |n: usize| rows[rows.len() - 1].cells.get(n).and_then(number_in);
    let says = |n: usize| last(n).map(|id| look.number(id)).unwrap_or_default();
    let heights: Vec<_> =
        (0..many).map(|n| last(n).map_or(0.0, |id| OVER + way * (1.0 - up(look.now[id]) as f32))).collect();
    let high_of = |n: usize| if name(n).is_empty() { END / 2.0 } else { END };
    let wanted: Vec<_> = heights.iter().enumerate().map(|(n, it)| it - high_of(n) / 2.0).collect();
    let places = apart(&wanted, (0..many).map(high_of).fold(0.0, f32::max), GROUND);
    let room =
        (0..many).map(|n| name(n).chars().count().max(says(n).chars().count())).max().unwrap_or(0).max(6) * LETTER + 26;
    let room = if ends { room } else { 14 };
    // Two lines are the same somewhere, and from there on one of them is better.
    let full = |n: usize| all[n].iter().copied().collect::<Option<Vec<_>>>();
    let meets =
        if many == 2 { full(0).zip(full(1)).and_then(|(a, b)| Some((crosses(along, &a, &b)?, a, b))) } else { None };
    let tint = meets.as_ref().map(|((x, y), a, b)| {
        let later = |it: &[f64]| along.iter().copied().zip(it.to_vec()).filter(|it| it.0 > *x).collect::<Vec<_>>();
        let (a, mut b) = (later(a), later(b));
        b.reverse();
        let mut points = std::iter::once((*x, *y)).chain(a).chain(b).map(|(x, y)| Some((across(x), up(y))));
        path(&mut points) + "Z"
    });
    let cross = meets.as_ref().map(|((x, y), ..)| {
        let near = along
            .iter()
            .zip(rows)
            .min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs()))
            .map_or("", |it| &*it.1.name);
        let last = &*rows[rows.len() - 1].name;
        let unit = last.trim_start_matches(|it: char| it.is_ascii_digit() || it == '.' || it == ',');
        let is = (x * 10.0).round() / 10.0;
        let words = match () {
            () if last.contains('-') || !last.starts_with(|it: char| it.is_ascii_digit()) => near.to_owned(),
            () if unit.is_empty() => counted(&is.to_string(), heads.first()),
            () => format!("{is}{unit}"),
        };
        let words = if is == 1.0 { words.trim_end_matches('s').to_owned() } else { words };
        let after = from == 0.0 && (is_time(heads.first()) || !unit.is_empty()) && !last.contains('-');
        (
            across(*x),
            OVER + way * (1.0 - up(*y) as f32),
            format!("The same {} {words}", if after { "after" } else { "at" }),
        )
    });
    // So many names as have room in a narrow pane, the first and the last one always.
    let names: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(n, it)| match () {
            () if n + 1 == rows.len() => counted(&it.name, heads.first()),
            () if it.name == "0" && is_time(heads.first()) => "Now".into(),
            () => it.name.clone(),
        })
        .collect();
    let step = (1..)
        .find(|by| names.iter().step_by(*by).map(|it| it.chars().count() * LETTER + 14).sum::<usize>() <= 290)
        .unwrap_or(1);
    let is_seen = |n: usize| {
        n + 1 == names.len()
            || n % step == 0 && (n + step.div_ceil(2) + usize::from(step > 1) <= names.len() || step == 1)
    };
    ui!(retain doc, at =>
        <div class="sum-lines" style={format!("--room: {room}px")}>
            if !ends {
                <div class="sum-keys">
                    for (n, head) in heads.iter().skip(1).enumerate(), key = n { <span class:sum-star={head.star} class:sum-past={n % 2 == 1}><i></i>{&head.name}</span> }
                </div>
            }
            <div class="sum-ground">
                for is in ticks((low, high)), key = is.to_bits() { <span class="sum-tick digits" style={format!("top: {:.1}px", OVER + way * (1.0 - up(is) as f32))}>{short(is)}</span> }
                <div class="sum-run">
                    <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
                        if let Some(it) = &tint { <path class="sum-tint" d={it}/> }
                        for n in order.iter().copied(), key = n {
                            <path class="sum-line" class:sum-star={is_star(n)} class:sum-past={n % 2 == 1} d={path(&mut along.iter().zip(&all[n]).map(|(x, y)| Some((across(*x), up((*y)?)))))}/>
                        }
                    </svg>
                    if let Some((x, y, words)) = &cross {
                        <div class="sum-cross" class:is-late={*x > 0.55} class:is-low={y + 34.0 > GROUND} style={format!("left: {:.2}%; top: {y:.1}px", x * 100.0)}><i></i><span>{words}</span></div>
                    }
                    for (n, name) in names.iter().enumerate().filter(|it| is_seen(it.0)), key = n { <span class="sum-along digits" class:is-first={n == 0} class:is-last={n + 1 == names.len()} style={format!("left: {:.2}%", across(along[n]) * 100.0)}>{name}</span> }
                </div>
                if ends {
                    for n in 0..many, key = n {
                        <i class="sum-dot" class:sum-star={is_star(n)} class:sum-past={n % 2 == 1} style={format!("top: {:.1}px", heights[n])}></i>
                    }
                    for n in 0..many, key = n {
                        <div class="sum-end" class:sum-star={is_star(n)} class:sum-past={n % 2 == 1} data-is={name(n)} style={format!("top: {:.1}px", places[n])}>
                            if !name(n).is_empty() { <b>{name(n)}</b> }<span class="digits">{says(n)}</span>
                        </div>
                    }
                }
            </div>
        </div>
    )
}
