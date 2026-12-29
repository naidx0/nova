//! A day and an hour. Only what is free can be pressed: the days in a row of seven, one week at a time, and the hours of the
//! day that is open under it.

use std::collections::BTreeMap;

use chrono::{Datelike, Days, NaiveDate};
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::picks;
use crate::press::{drawn_in, taken};
use crate::rove;
use crate::start::Icon;

/// `2027-01-05 | 9:00, 10:30, 14:00`, one day a line. Without hours the day itself is taken.
pub const LANG: &str = "day";
const HOURS: usize = 24;

#[derive(Debug, PartialEq)]
pub struct Free(BTreeMap<NaiveDate, Vec<String>>);

impl Free {
    pub fn read(lines: &[&str]) -> Option<Self> {
        let mut all = BTreeMap::new();
        for line in lines {
            let (day, hours) = line.split_once('|').unwrap_or((line, ""));
            // A year can have six digits and a sign, and the week around the last one is none.
            let day = Some(day.trim()).filter(|it| it.len() == 10 && it.starts_with(|c: char| c.is_ascii_digit()))?;
            let day = NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
            let hours: Vec<_> = hours.split(',').map(str::trim).filter(|it| !it.is_empty()).map(String::from).collect();
            if hours.len() > HOURS || all.insert(day, hours).is_some() {
                return None;
            }
        }
        // Either all have hours or none has.
        let some = all.values().filter(|it| !it.is_empty()).count();
        (some == 0 || some == all.len()).then_some(Self(all))
    }

    /// The Mondays of the weeks in which something is free.
    fn weeks(&self) -> Vec<NaiveDate> {
        let mut all: Vec<_> = self.0.keys().map(monday).collect();
        all.dedup();
        all
    }

    /// The most hours that a day has.
    pub fn hours(&self) -> usize {
        self.0.values().map(Vec::len).max().unwrap_or_default()
    }
}

fn monday(day: &NaiveDate) -> NaiveDate {
    *day - Days::new(day.weekday().num_days_from_monday().into())
}

/// `4 to 10 January`, `28 December to 3 January`.
fn about(monday: NaiveDate) -> String {
    let sunday = monday + Days::new(6);
    let from = if monday.month() == sunday.month() { "%-d" } else { "%-d %B" };
    format!("{} to {}", monday.format(from), sunday.format("%-d %B"))
}

pub fn draw(doc: &mut Document, at: NodeId, title: &str, free: &Free) -> NodeId {
    let weeks = free.weeks();
    let with_hours = free.hours() > 0;
    let each = |week: usize| (0..7).map(move |n| n + week * 7);
    let day_of = |n: usize| weeks[n / 7] + Days::new(n as u64 % 7);
    let place = |day: &NaiveDate| free.0.keys().position(|it| it == day);
    ui!(retain doc, at =>
        <div class="part-asks" data-is={title} on:keydown={|doc: &mut Document, ev: &mut Event| { along(doc, ev); picks::keys(doc, ev) }}>
            <div class="part-days">
                if weeks.len() > 1 {
                    <div class="part-turns">
                        <button class="icon small" data-does="week-before" title="Earlier" aria-label="Earlier" disabled={true} on:click={|doc: &mut Document, ev: &mut Event| turns(doc, ev.current, false)}><i:{Icon::ArrowLeft}/></button>
                        <button class="icon small" data-does="week-after" title="Later" aria-label="Later" disabled={true} on:click={|doc: &mut Document, ev: &mut Event| turns(doc, ev.current, true)}><i:{Icon::ArrowRight}/></button>
                    </div>
                }
                <div class="part-weeks"><div class="part-strip">
                    for (week, monday) in weeks.iter().enumerate(), key = week {
                        <div class="part-week">
                            <p class="part-when digits">{about(*monday)}</p>
                            <div class="part-seven" role={if with_hours { "group" } else { "radiogroup" }}>
                                for n in each(week), key = n {
                                    <div>
                                        if let Some(nth) = place(&day_of(n)) { {|doc: &mut Document, at| tile(doc, at, day_of(n), nth, week, with_hours)} }
                                        else { <p class="part-not-free" aria-hidden="true"><span>{day_of(n).format("%a").to_string()}</span><span class="digits">{day_of(n).format("%-d").to_string()}</span></p> }
                                    </div>
                                }
                            </div>
                        </div>
                    }
                </div></div>
                if with_hours {
                    <div class="part-all-hours">
                        for (n, (day, hours)) in free.0.iter().enumerate(), key = n {
                            <div class="part-hours" role="radiogroup" aria-label={day.format("%A %-d %B").to_string()}>
                                for (i, hour) in hours.iter().enumerate(), key = i {
                                    <button class="part-hour part-takes digits" role="radio" aria-checked="false" data-is={format!("{}, {hour}", day.format("%A %-d %B"))} disabled={true}
                                        on:click={|doc: &mut Document, ev: &mut Event| picks::picks(doc, ev.current)}>{hour}</button>
                                }
                            </div>
                        }
                    </div>
                }
            </div>
            {|doc: &mut Document, at| picks::send(doc, at)}
        </div>
    )
}

fn tile(doc: &mut Document, at: NodeId, day: NaiveDate, nth: usize, week: usize, with_hours: bool) -> NodeId {
    let says = day.format("%A %-d %B").to_string();
    ui!(retain doc, at =>
        <button class="part-day" class:part-takes={!with_hours} role={(!with_hours).then_some("radio")} aria-label={&says} data-is={&says} data-nth={nth.to_string()} data-week={week.to_string()} disabled={true}
            on:click={|doc: &mut Document, ev: &mut Event| takes(doc, ev.current)}>
            <span>{day.format("%a").to_string()}</span><b class="digits">{day.format("%-d").to_string()}</b>
        </button>
    )
}

fn number(doc: &Document, node: NodeId, what: &str) -> usize {
    doc.attr(node, what).and_then(|it| it.text()?.parse().ok()).unwrap_or_default()
}

/// Its hours are there, or it is what is taken.
fn takes(doc: &mut Document, day: NodeId) {
    let Some(asks) = doc.closest(day, ".part-asks") else { return };
    if doc.has_class(day, "part-takes") {
        opens(doc, asks, day);
        return picks::picks(doc, day);
    }
    if !doc.has_class(day, "is-open") {
        opens(doc, asks, day);
        picks::unticks(doc, asks);
        picks::changed(doc, asks);
    }
}

fn opens(doc: &mut Document, asks: NodeId, day: NodeId) {
    let nth = number(doc, day, "data-nth");
    for it in picks::within(doc, asks, ".part-day") {
        let is = it == day;
        doc.toggle_class(it, "is-open", is);
        doc.set_attr(it, "tabindex", rove::stop(is));
        if !doc.has_class(it, "part-takes") {
            doc.set_attr(it, "aria-expanded", if is { "true" } else { "false" });
        }
    }
    for (n, it) in picks::within(doc, asks, ".part-hours").into_iter().enumerate() {
        doc.toggle_class(it, "is-open", n == nth);
    }
    turned(doc, asks);
}

/// The week of the day that is open is in sight, and there is a way to those beside it.
pub fn turned(doc: &mut Document, asks: NodeId) {
    let Some(strip) = drawn_in(doc, asks, ".part-strip") else { return };
    let week = drawn_in(doc, asks, ".part-day.is-open").map_or(0, |it| number(doc, it, "data-week"));
    doc.style(strip).var("--week", week as f32);
    let weeks = picks::within(doc, asks, ".part-week");
    let last = weeks.len().saturating_sub(1);
    for (n, it) in weeks.into_iter().enumerate() {
        if n == week { doc.remove_attr(it, "inert") } else { doc.set_attr(it, "inert", true) }
    }
    let rests = doc.closest(asks, ".picks-open").is_none();
    for (what, end) in [("[data-does=week-before]", 0), ("[data-does=week-after]", last)] {
        if let Some(it) = drawn_in(doc, asks, what) {
            picks::locks(doc, it, rests || week == end);
        }
    }
}

/// The first day that is free there is open: what stands under the row belongs to a day in it.
fn turns(doc: &mut Document, button: NodeId, on: bool) {
    let Some(asks) = doc.closest(button, ".part-asks") else { return };
    let week = drawn_in(doc, asks, ".part-day.is-open").map_or(0, |it| number(doc, it, "data-week"));
    let to = if on { week + 1 } else { week.saturating_sub(1) };
    if let Some(day) = drawn_in(doc, asks, &format!(".part-day[data-week=\"{to}\"]")) {
        opens(doc, asks, day);
        picks::unticks(doc, asks);
        picks::changed(doc, asks);
    }
}

/// Left and right go from day to day and from hour to hour, down to the hours and up to the day.
fn along(doc: &mut Document, ev: &mut Event) {
    let (asks, target) = (ev.current, ev.target);
    if doc.has_class(target, "part-day") {
        if ev.key == Some(Key::Down)
            && let Some(hour) = drawn_in(doc, asks, ".part-hours.is-open .part-takes[tabindex=\"0\"]")
        {
            taken(ev);
            rove::goes(doc, hour);
        } else if rove::along(doc, ev, asks, ".part-day", [&[Key::Left], &[Key::Right]])
            && let Some(day) = doc.focused().filter(|it| *it != target)
        {
            takes(doc, day);
        }
    } else if doc.has_class(target, "part-hour") {
        if ev.key == Some(Key::Up)
            && let Some(day) = drawn_in(doc, asks, ".part-day.is-open")
        {
            taken(ev);
            rove::goes(doc, day);
        } else if rove::along(doc, ev, asks, ".part-hours.is-open .part-hour", [&[Key::Left], &[Key::Right]])
            && let Some(hour) = doc.focused().filter(|it| *it != target)
        {
            picks::picks(doc, hour);
        }
    }
}

/// It was drawn: one day is always open.
pub fn stands(doc: &mut Document, asks: NodeId) {
    if drawn_in(doc, asks, ".part-day.is-open").is_none()
        && let Some(day) = drawn_in(doc, asks, ".part-day")
    {
        opens(doc, asks, day);
    }
}

/// The day of this hour, or this day, is open.
pub fn shows(doc: &mut Document, asks: NodeId, pick: NodeId) {
    let nth = match doc.closest(pick, ".part-hours") {
        Some(hours) => picks::within(doc, asks, ".part-hours").iter().position(|it| *it == hours).unwrap_or_default(),
        None => number(doc, pick, "data-nth"),
    };
    if let Some(day) = picks::within(doc, asks, ".part-day").get(nth).copied() {
        opens(doc, asks, day);
    }
}
