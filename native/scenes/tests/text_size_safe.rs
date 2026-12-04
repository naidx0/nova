//! Text size needs care: the busiest screens (a coding thread, Settings > Providers,
//! Usage > Limits) are drawn in the real shell at Small and Large, and neither size may clip or overlap anything that
//! Default draws apart. A clip is a named element running past the right edge of the nearest named element holding it;
//! an overlap is two named leaves (elements holding no other) crossing each other. Default is the control: what it
//! already draws is the floor, and each size is measured against it, so a finding names what the size broke.

use std::collections::BTreeSet;

use gpui::{point, px, Bounds, Pixels, TestAppContext, VisualTestContext};
use nova_kit::typeface::TextSize;
use nova_scenes::{registry, Nova};
use nova_shell::{Chrome, Route};

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
    vcx.run_until_parked();
}

fn holds(a: &Bounds<Pixels>, b: &Bounds<Pixels>) -> bool {
    a.left() <= b.left() && a.top() <= b.top() && a.right() >= b.right() && a.bottom() >= b.bottom()
}

fn area(b: &Bounds<Pixels>) -> f32 {
    f32::from(b.size.width) * f32::from(b.size.height)
}

/// Two faces of one group's stack (kit `face_stack`): they overlap by design, the front one cut over the one behind
/// (stacked three deep). The lower sidebar foot first brought a group row into view
/// on these screens.
fn stacked(a: &str, b: &str) -> bool {
    a.starts_with("face-stack-") && b.starts_with("face-stack-")
}

/// A session row's "..." and its time share the title line's end by design: the "..." fades in over the time (and the
/// light) on hover and the time fades out (the light and a recency time top right). At
/// Large the time's label, and the end line holding it with the light, grow to hold the "..."'s corner, which is not
/// their frame: the "..." centres on the light's column, a little wider than it. Only one row's own end.
fn own_end(a: &str, b: &str) -> bool {
    let pair = |m: &str, t: &str| m.strip_prefix("sb-more-").is_some_and(|k| t.strip_prefix("sb-time-").or_else(|| t.strip_prefix("sb-end-line-")) == Some(k));
    pair(a, b) || pair(b, a)
}

/// A name and its `<name>-clip` are one element: the row's own cut of its title (`clip_line`), which overlaps the box it
/// cuts by design. Under a window's foot GPUI's mask leaves the label between them too thin to measure, so the two met
/// as leaves (628's last run row at Large).
fn own_clip(a: &str, b: &str) -> bool {
    a.strip_suffix("-clip") == Some(b) || b.strip_suffix("-clip") == Some(a)
}

/// A `<name>-clip` (`clip_line`) reaches `INK_OVERHANG` above and below its line for the descenders. Cut by a window's
/// foot to no more than that, what shows is the band alone, no line: nothing to cross (Memory's last note row under the
/// 964 window at Large, where the detail's band met the title above it).
fn band_only(n: &str, b: &Bounds<Pixels>) -> bool {
    n.ends_with("-clip") && b.size.height <= px(nova_kit::typeface::INK_OVERHANG)
}

/// What the drawn frame clips or overlaps, by element name (no coordinates, so two sizes compare).
pub fn faults(drawn: &[(String, Bounds<Pixels>)]) -> BTreeSet<String> {
    let all: Vec<&(String, Bounds<Pixels>)> = drawn.iter().filter(|(n, b)| b.size.width > px(2.) && b.size.height > px(2.) && !band_only(n, b)).collect();
    let leaves: Vec<_> = all.iter().filter(|(n, b)| !all.iter().any(|(m, c)| m != n && c != b && holds(b, c))).collect();
    let mut out = BTreeSet::new();
    for (i, (a, ab)) in leaves.iter().enumerate() {
        for (b, bb) in &leaves[i + 1..] {
            let w = f32::from(ab.right().min(bb.right()) - ab.left().max(bb.left()));
            let h = f32::from(ab.bottom().min(bb.bottom()) - ab.top().max(bb.top()));
            // Two names on one box are a wrapper and what it wraps (a row's title and its label), not two things.
            if w > 1.0 && h > 1.0 && ab != bb && !stacked(a, b) && !own_clip(a, b) && !own_end(a, b) {
                out.insert(format!("overlap {a} x {b}"));
            }
        }
        // The nearest named element that holds this one's top-left corner and is larger: its frame. A face held by its
        // own slot of a group's stack is framed by that slot, never by a slot it covers by design.
        let in_slot = all.iter().any(|(m, c)| m.starts_with("face-stack-") && c != ab && holds(c, ab));
        let frame = all
            .iter()
            .filter(|(m, c)| !(in_slot && m.starts_with("face-stack-") && !holds(c, ab)))
            .filter(|(m, c)| m != a && !stacked(a, m) && !own_end(a, m) && !m.ends_with("-clip") && area(c) > area(ab) && c.left() <= ab.left() && c.top() <= ab.top() && c.bottom() >= ab.top() && c.right() > ab.left())
            .min_by(|x, y| area(&x.1).total_cmp(&area(&y.1)));
        if let Some((f, fb)) = frame {
            if f32::from(ab.right() - fb.right()) > 0.5 {
                out.insert(format!("clip {a} past {f}"));
            }
        }
    }
    out
}

/// The regions that clip what scrolls inside them (the sidebar's list scrolls under its profile footer; a Pilot's home
/// scrolls its cards above the chat box and what stands on it; a ticket's talk scrolls above its chat box; a dialog's
/// body scrolls above its foot).
const SCROLLERS: [&str; 4] = ["sidebar-scroll", "dm-home", "ticket-scroll", "dialog-scroll"];

/// The transcript's viewport: a row that starts above it is scrolled up under the top bar, and what shows is the part
/// inside it (chat prose follows the text size, so a transcript is taller at Large and its first row
/// scrolls further up).
const TRANSCRIPT: &str = "thread-rows";

/// The fades over scrolling edges: overlays by design, drawn over the rows under them (the board's right edge fades
/// the columns that scroll under it).
const OVERLAYS: [&str; 5] = ["chat-top-fade", "chat-bottom-fade", "sb-foot-fade", "factory-edge", SOLID];

/// The solid foot of the transcript's bottom fade under the "Scroll to end" pill: the page's fill, opaque.
const SOLID: &str = "chat-bottom-solid";

/// What shows of the transcript's rows over the solid band (102se): a row painted before the band and
/// reaching into it is cut at its top, and one wholly under it is not seen; what paints after it (the pill) is kept.
fn under_solid(drawn: Vec<(String, Bounds<Pixels>)>) -> Vec<(String, Bounds<Pixels>)> {
    let solid = drawn.iter().position(|(n, _)| n == SOLID).map(|i| (i, drawn[i].1));
    let rows = drawn.iter().find(|(n, _)| n == TRANSCRIPT).map(|(_, b)| *b);
    let (Some((at, band)), Some(rows)) = (solid, rows) else { return drawn };
    drawn
        .into_iter()
        .enumerate()
        .filter_map(|(i, (n, b))| {
            if i >= at || n == TRANSCRIPT || !rows.contains(&b.origin) || b.bottom() <= band.top() {
                return Some((n, b));
            }
            (b.top() < band.top()).then(|| (n, Bounds::from_corners(b.origin, point(b.right(), band.top()))))
        })
        .collect()
}

/// Each element as the screen shows it: cut to the scroll region its top-left sits in, so a row scrolled half under
/// the footer is measured by its visible part, as drawn; a transcript row that starts above the transcript is cut to
/// the transcript, and the fades over its edges are not rows.
///
/// A scroller's content is what paints between it and its end mark (`<scroller>-end`; GPUI records a parent before its
/// children): each of those is cut to the scroller, and one scrolled wholly out of view is not seen at all. Before
/// this, a row whose top lay past the scroller's foot (the sidebar at Large, once Search joined the nav) was measured
/// uncut, as if it drew over the footer.
pub fn seen(drawn: Vec<(String, Bounds<Pixels>)>) -> Vec<(String, Bounds<Pixels>)> {
    let drawn = under_solid(drawn);
    let clips: Vec<Bounds<Pixels>> = drawn.iter().filter(|(n, _)| SCROLLERS.contains(&n.as_str())).map(|(_, b)| *b).collect();
    let mut inside: Vec<Option<Bounds<Pixels>>> = vec![None; drawn.len()];
    for s in SCROLLERS {
        let end = format!("{s}-end");
        if let (Some(a), Some(z)) = (drawn.iter().position(|(n, _)| n == s), drawn.iter().position(|(n, _)| *n == end)) {
            for slot in inside.iter_mut().take(z).skip(a + 1) {
                *slot = Some(drawn[a].1);
            }
        }
    }
    let transcript = drawn.iter().find(|(n, _)| n == TRANSCRIPT).map(|(_, b)| *b);
    drawn
        .into_iter()
        .zip(inside)
        .filter(|((n, _), _)| !OVERLAYS.contains(&n.as_str()) && !n.ends_with("-end"))
        .filter_map(|((n, b), clip)| match clip {
            Some(c) => {
                let cut = down_cut(b, c);
                (cut.size.width > px(0.) && cut.size.height > px(0.)).then_some((n, cut))
            }
            None => Some((n, b)),
        })
        .map(|(n, b)| match clips.iter().find(|c| !SCROLLERS.contains(&n.as_str()) && c.contains(&b.origin)) {
            Some(c) => (n, down_cut(b, *c)),
            None => match transcript {
                Some(t) if n != TRANSCRIPT && b.top() < t.top() && b.bottom() > t.top() && b.left() >= t.left() && b.right() <= t.right() => (n, b.intersect(&t)),
                _ => (n, b),
            },
        })
        .collect()
}

/// `b` cut to the scroller `c` on the axis it scrolls, down: what runs past its top or foot is hidden, what runs past
/// its sides is not (a row wider than the body is a clip the measure must still see).
fn down_cut(b: Bounds<Pixels>, c: Bounds<Pixels>) -> Bounds<Pixels> {
    let (top, bottom) = (b.top().max(c.top()), b.bottom().min(c.bottom()));
    Bounds::from_corners(point(b.left(), top), point(b.right(), bottom.max(top)))
}

fn drawn_at(cx: &mut TestAppContext, route: Route, w: f32, h: f32, text: TextSize) -> BTreeSet<String> {
    layered(raw_at(cx, route, w, h, text))
}

/// What can show of each element: one painted wholly under a parent's clip (a chat column folded to no width beside a
/// pane, a row scrolled out) is not drawn; one inside a one-line clip (`clip_line`, named `*-clip`) is cut to it, since
/// the clip ends its words in an ellipsis. Everything else keeps its laid-out bounds, so a hard cut still shows.
pub fn shown(raw: Vec<(String, Bounds<Pixels>)>, visible: &[Bounds<Pixels>]) -> Vec<(String, Bounds<Pixels>)> {
    let clips: Vec<(usize, Bounds<Pixels>)> = raw.iter().enumerate().filter(|(_, (n, _))| n.ends_with("-clip")).map(|(i, (_, b))| (i, *b)).collect();
    raw.iter()
        .zip(visible)
        .enumerate()
        .filter(|(_, (_, v))| v.size.width > px(0.) && v.size.height > px(0.))
        .map(|(i, ((n, b), v))| match clips.iter().any(|(j, c)| *j < i && c.contains(&b.origin)) {
            true => (n.clone(), *v),
            false => (n.clone(), *b),
        })
        .collect()
}

/// A part of a chat box's `@` or `/` list: `composer-<id>-mention-...` or `composer-<id>-slash-...`.
fn is_box_menu(name: &str) -> bool {
    name.starts_with("composer-") && (name.contains("-mention-") || name.contains("-slash-"))
}

/// The marker the shell puts over the page: what is drawn after it (a sheet, a menu, a toast) paints over the page. A
/// popover inside one of those (the model menu's access levels) puts its own: it paints over the menu, a layer again.
const OVER: &str = "overlay-layer";

/// The faults of the page and of what paints over it, each measured alone: a sheet over the sidebar covers it, it does
/// not collide with it (most of the first sweep's findings were a dialog "overlapping" the rows under it).
pub fn layered(drawn: Vec<(String, Bounds<Pixels>)>) -> BTreeSet<String> {
    let mut layers: Vec<Vec<(String, Bounds<Pixels>)>> = vec![Vec::new()];
    for e in drawn {
        if e.0 == OVER {
            layers.push(Vec::new());
        } else if let Some(l) = layers.last_mut() {
            l.push(e);
        }
    }
    let mut page = layers.remove(0);
    let mut over = if layers.is_empty() { Vec::new() } else { layers.remove(0) };
    // The chat box's `@` and `/` lists paint over the page in the app (deferred, over everything); scenes draw them in
    // the page's flow only so a stitched shot holds them. Measured with what paints over the page.
    // A list's own parts are those painted after its frame and inside it (a row's face tip is named for its Pilot).
    let frames: Vec<(usize, Bounds<Pixels>)> =
        page.iter().enumerate().filter(|(_, (n, _))| is_box_menu(n) && (n.ends_with("-mention-menu") || n.ends_with("-slash-menu"))).map(|(i, (_, b))| (i, *b)).collect();
    let in_menu = |i: usize, (n, b): &(String, Bounds<Pixels>)| {
        is_box_menu(n) || frames.iter().any(|(at, f)| i > *at && f.contains(&b.origin) && f.contains(&point(b.right() - px(0.5), b.bottom() - px(0.5))))
    };
    let (menus, rest): (Vec<_>, Vec<_>) = page.into_iter().enumerate().partition(|(i, e)| in_menu(*i, e));
    page = rest.into_iter().map(|(_, e)| e).collect();
    over.extend(menus.into_iter().map(|(_, e)| e));
    let mut out = faults(&seen(page));
    out.extend(faults(&seen(over)));
    for layer in layers {
        out.extend(faults(&seen(layer)));
    }
    out
}

fn raw_at(cx: &mut TestAppContext, route: Route, w: f32, h: f32, text: TextSize) -> Vec<(String, Bounds<Pixels>)> {
    drawn_list(cx, route, w, h, text, false)
}

fn shown_at(cx: &mut TestAppContext, route: Route, w: f32, h: f32, text: TextSize) -> Vec<(String, Bounds<Pixels>)> {
    drawn_list(cx, route, w, h, text, true)
}

fn drawn_list(cx: &mut TestAppContext, route: Route, w: f32, h: f32, text: TextSize, shown_only: bool) -> Vec<(String, Bounds<Pixels>)> {
    cx.update(|cx| {
        nova_kit::theme::set_text_size(text, cx);
        cx.set_reduce_motion(true);
    });
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(gpui::size(px(w), px(h)));
    frames(vcx);
    // Measured at rest: a menu that grows in or a row that slides is read where it lands, not wherever the machine's
    // load left it (the sweep found different cuts under the full suite than alone).
    // Until two frames in a row draw the same: a box measured on one frame lays out its content on the next.
    let mut list = vcx.debug_selectors();
    for _ in 0..12 {
        nova_kit::motion::skip_ahead(std::time::Duration::from_secs(1));
        frames(vcx);
        let next = vcx.debug_selectors();
        if next == list {
            break;
        }
        list = next;
    }
    // Each screen is measured alone: a window left open keeps its views and their state, and the next screen's
    // frame read another's DM panel and queued message (101c is clean drawn alone).
    let visible: Vec<Bounds<Pixels>> = vcx.debug_selectors_visible().into_iter().map(|(_, b)| b).collect();
    // The overlay layer is the app's, not the window's: a sheet a screen opened would draw over the next one.
    vcx.update(|w, cx| {
        nova_kit::overlays::reset(w, cx);
        w.remove_window()
    });
    vcx.run_until_parked();
    let list: Vec<_> = list.into_iter().map(|(n, b)| (stable(&n), b)).collect();
    if shown_only {
        shown(list, &visible)
    } else {
        list
    }
}

/// A selectable span is named by its entity ("sel:<id>:msg-0.0"), which differs from window to window: by its span
/// alone, two sizes compare.
fn stable(n: &str) -> String {
    match n.strip_prefix("sel:").and_then(|r| r.split_once(':')) {
        Some((_, span)) => format!("sel:{span}"),
        None => n.to_string(),
    }
}

#[gpui::test]
fn text_size_never_clips_or_overlaps_the_busiest_screens(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let scene = |id: &str| registry::find(id).unwrap_or_else(|| panic!("scene {id}"));
    let screens: Vec<(&str, Route, f32, f32)> = vec![
        ("coding thread", Route::Thread("site-launch".into(), "signup-form".into()), scene("607").width, scene("607").height),
        ("coding thread with its pane", (scene("201").route)(), scene("201").width, scene("201").height),
        ("providers", (scene("607").route)(), scene("607").width, scene("607").height),
        ("usage limits", (scene("402l").route)(), scene("402l").width, scene("402l").height),
    ];
    let mut bad = Vec::new();
    for (name, route, w, h) in screens {
        let floor = drawn_at(cx, route.clone(), w, h, TextSize::Default);
        for text in [TextSize::Small, TextSize::Large] {
            for f in drawn_at(cx, route.clone(), w, h, text).difference(&floor) {
                bad.push(format!("{name} at {text:?}: {f}"));
            }
        }
    }
    cx.update(|cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    assert!(bad.is_empty(), "text size broke {} things:\n{}", bad.len(), bad.join("\n"));
}

/// Controls: a scroller scrolls down only, so it cuts what runs past its foot and never what runs past its sides. A row
/// in a dialog's body wider than the dialog keeps its width and is still a clip past the body; one half under the foot
/// is cut to what shows.
#[test]
fn a_scroller_cuts_only_on_the_axis_it_scrolls() {
    let b = |x: f32, y: f32, w: f32, h: f32| Bounds { origin: gpui::point(px(x), px(y)), size: gpui::size(px(w), px(h)) };
    let drawn = vec![
        ("dialog-scroll".to_string(), b(0., 0., 100., 100.)),
        ("wide".to_string(), b(10., 10., 200., 20.)),
        ("low".to_string(), b(10., 90., 50., 30.)),
        ("dialog-scroll-end".to_string(), b(0., 0., 0., 0.)),
    ];
    let shown = seen(drawn.clone());
    let at = |n: &str| shown.iter().find(|(m, _)| m == n).map(|(_, b)| *b).unwrap_or_else(|| panic!("{n} seen"));
    assert_eq!(f32::from(at("wide").size.width), 200., "past the side: its whole width");
    assert_eq!(f32::from(at("low").size.height), 10., "control: past the foot, cut to what shows");
    assert!(faults(&shown).contains("clip wide past dialog-scroll"), "a row wider than the dialog is a clip: {:?}", faults(&shown));
}

/// Controls: the measure finds a planted overlap and a planted clip, and passes two rows stacked apart.
#[test]
fn the_measure_finds_a_planted_clip_and_overlap() {
    let b = |x: f32, y: f32, w: f32, h: f32| Bounds { origin: gpui::point(px(x), px(y)), size: gpui::size(px(w), px(h)) };
    let apart = vec![("row-a".to_string(), b(0., 0., 100., 20.)), ("row-b".to_string(), b(0., 20., 100., 20.))];
    assert!(faults(&apart).is_empty(), "two rows stacked apart: {:?}", faults(&apart));
    let crossed = vec![("name".to_string(), b(0., 0., 60., 20.)), ("state".to_string(), b(50., 0., 40., 20.))];
    assert!(faults(&crossed).contains("overlap name x state"), "{:?}", faults(&crossed));
    let spill = vec![("row".to_string(), b(0., 0., 100., 40.)), ("label".to_string(), b(10., 10., 120., 18.))];
    assert!(faults(&spill).contains("clip label past row"), "{:?}", faults(&spill));
    // A group's stacked faces overlap by design; a stacked face over a name is still an overlap.
    let stack = vec![("face-stack-0".to_string(), b(0., 0., 20., 20.)), ("face-stack-1".to_string(), b(10., 10., 20., 20.))];
    assert!(faults(&stack).is_empty(), "one stack's faces: {:?}", faults(&stack));
    let over = vec![("face-stack-0".to_string(), b(0., 0., 20., 20.)), ("dm-name-3".to_string(), b(10., 5., 60., 18.))];
    assert!(faults(&over).contains("overlap face-stack-0 x dm-name-3"), "{:?}", faults(&over));
    // A title and its own clip are one element; the same boxes under another name's clip are still an overlap.
    let own = vec![("run-title".to_string(), b(0., 6., 136., 28.)), ("run-title-clip".to_string(), b(0., 0., 52., 40.))];
    assert!(faults(&own).is_empty(), "a title and its own clip: {:?}", faults(&own));
    let other = vec![("run-title".to_string(), b(0., 6., 136., 28.)), ("state-clip".to_string(), b(0., 0., 52., 40.))];
    assert!(faults(&other).contains("overlap run-title x state-clip"), "{:?}", faults(&other));
    // A row's "..." under its own time (the time's label grown at Large) is the row's end by design; under another
    // row's time it is still a clip.
    let own_end = vec![("sb-time-a".to_string(), b(0., 0., 30., 20.)), ("sb-more-a".to_string(), b(10., 2., 24., 16.))];
    assert!(faults(&own_end).is_empty(), "a row's ... under its own time: {:?}", faults(&own_end));
    let other_end = vec![("sb-time-b".to_string(), b(0., 0., 30., 20.)), ("sb-more-a".to_string(), b(10., 2., 24., 16.))];
    assert!(faults(&other_end).contains("clip sb-more-a past sb-time-b"), "{:?}", faults(&other_end));
    let own_line = vec![("sb-end-line-a".to_string(), b(0., 0., 30., 20.)), ("sb-more-a".to_string(), b(10., 2., 24., 16.))];
    assert!(faults(&own_line).is_empty(), "a row's ... over its own end line: {:?}", faults(&own_line));
    let other_line = vec![("sb-end-line-b".to_string(), b(0., 0., 30., 20.)), ("sb-more-a".to_string(), b(10., 2., 24., 16.))];
    assert!(faults(&other_line).contains("clip sb-more-a past sb-end-line-b"), "{:?}", faults(&other_line));
    // A row's detail clip cut by the window's foot to its ink band shows no line of its own, so it crosses nothing; a
    // line of it showing over the title above is still an overlap.
    let band = vec![("row-title".to_string(), b(0., 0., 200., 23.)), ("row-detail-clip".to_string(), b(0., 21., 200., 3.))];
    assert!(faults(&band).is_empty(), "a clip cut to its ink band: {:?}", faults(&band));
    let line = vec![("row-title".to_string(), b(0., 0., 200., 23.)), ("row-detail-clip".to_string(), b(0., 15., 200., 20.))];
    assert!(faults(&line).contains("overlap row-title x row-detail-clip"), "{:?}", faults(&line));
    // A face held by its own slot of a three-face stack is measured by that slot, not by the slot behind it that it
    // covers by design (a stack half under the sidebar's foot is cut so a front slot is the smallest that holds the
    // face's corner); what starts in a slot and runs out of it is still caught.
    let slots = |face: Bounds<Pixels>| {
        vec![
            ("face-stack-0".to_string(), b(7., 0., 23., 23.)),
            ("pilot-tip:Scout".to_string(), b(8.5, 1.5, 20., 20.)),
            ("face-stack-1".to_string(), b(0., 14., 23., 23.)),
            ("pilot-tip:Shipper".to_string(), b(1.5, 15.5, 20., 20.)),
            ("face-stack-2".to_string(), b(14., 14., 23., 23.)),
            ("pilot-tip:Lead".to_string(), face),
        ]
    };
    let clips = |d: Vec<(String, Bounds<Pixels>)>| faults(&d).into_iter().filter(|f| f.starts_with("clip ")).collect::<Vec<_>>();
    let held = slots(b(15.5, 15.5, 20., 20.));
    assert!(clips(held.clone()).is_empty(), "a face in its own slot: {:?}", clips(held.clone()));
    let cut: Vec<_> = vec![("sidebar-scroll".to_string(), b(0., 0., 200., 31.))].into_iter().chain(held).collect();
    assert!(clips(seen(cut.clone())).is_empty(), "the same stack half under the foot: {:?}", clips(seen(cut)));
    let past: Vec<_> = slots(b(15.5, 15.5, 20., 20.)).into_iter().chain([("badge".to_string(), b(36., 20., 6., 4.))]).collect();
    assert_eq!(clips(past.clone()), ["clip badge past face-stack-2"], "out of its slot");
    // A row scrolled half under the footer is cut where the list ends, so it does not cross the footer's name.
    let under = vec![
        ("sidebar-scroll".to_string(), b(0., 0., 200., 100.)),
        ("row-name".to_string(), b(10., 90., 100., 20.)),
        ("profile-name".to_string(), b(10., 100., 100., 20.)),
    ];
    assert!(faults(&under).contains("overlap row-name x profile-name"), "the raw frame crosses: {:?}", faults(&under));
    assert!(faults(&seen(under.clone())).is_empty(), "as seen, it does not: {:?}", faults(&seen(under)));
    // A Pilot's home card scrolled under the home's foot is cut there, so it does not cross the notice over the box;
    // one that reaches past the home's foot while starting outside it is still caught.
    let home = vec![
        ("dm-home".to_string(), b(0., 0., 300., 100.)),
        ("bot-teach-text".to_string(), b(10., 90., 100., 30.)),
        ("dm-home-end".to_string(), b(0., 0., 0., 0.)),
        ("no-provider-line".to_string(), b(10., 110., 100., 20.)),
    ];
    assert!(faults(&home).contains("overlap bot-teach-text x no-provider-line"), "the raw frame crosses: {:?}", faults(&home));
    assert!(faults(&seen(home.clone())).is_empty(), "as seen, the home's card ends at its foot: {:?}", faults(&seen(home)));
}

/// Every place that offers the text size offers the three sizes the kit draws, by their words (Small,
/// Default, Large), never "Medium". Derived from `TextSize::ALL`, so a list that drifts from the kit fails.
#[test]
fn every_text_size_choice_offers_small_default_large() {
    let words: Vec<String> = TextSize::ALL.iter().map(|s| s.word().to_string()).collect();
    assert_eq!(words, ["Small", "Default", "Large"]);
    let offered: Vec<String> = nova_scenes::pages::settings::data::options("text_size").iter().map(|s| s.to_string()).collect();
    assert_eq!(offered, words, "Settings' text size list");
}


/// 201 at Large (shot, Nov 24): a coding thread's second line was cut mid-count ("+30 -!"). At every size its count
/// ends inside the line; the branch before it gives way with an ellipsis.
#[gpui::test]
fn a_threads_count_stays_whole_at_every_size(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let s = registry::find("201").expect("201");
    let mut bad = Vec::new();
    for text in TextSize::ALL {
        cx.update(|cx| nova_kit::theme::set_text_size(text, cx));
        let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new((s.route)(), Chrome::Mac));
        vcx.simulate_resize(gpui::size(px(s.width), px(s.height)));
        frames(vcx);
        let all = vcx.debug_selectors();
        let lines: Vec<_> = all.iter().filter(|(n, _)| n.starts_with("sb-session-line-")).map(|(_, b)| *b).collect();
        // A thread's line ends in its count, or is the working thread's live line: both must end inside it.
        let counts: Vec<_> = all.iter().filter(|(n, _)| ["sb-code-count", "sb-code-live"].contains(&n.to_string().as_str())).map(|(_, b)| *b).collect();
        assert!(!counts.is_empty(), "201's threads draw their lines");
        // A short line keeps its words: giving way is for a line too long for its row, not one collapsed to "...".
        for (n, b) in all.iter().filter(|(n, _)| n == "sb-code-branch") {
            if b.size.width < px(40.) {
                bad.push(format!("{text:?}: {n} collapsed to {:?}", b.size.width));
            }
        }
        // The working thread's live line keeps its count too (201 at Large, Nov 24: "feat/signup-form, +30..."): only
        // the branch shimmers and gives way; the count is drawn whole beside it.
        for (_, live) in all.iter().filter(|(n, _)| n == "sb-code-live") {
            let whole = all.iter().any(|(n, b)| n == "sb-code-count" && b.top() <= live.bottom() && b.bottom() >= live.top());
            if !whole {
                bad.push(format!("{text:?}: the working line {live:?} draws no whole count"));
            }
        }
        for c in counts {
            if let Some(line) = lines.iter().find(|l| l.top() <= c.top() && l.bottom() >= c.bottom()) {
                if c.right() > line.right() + px(0.5) {
                    let branch = all.iter().filter(|(n, _)| n == "sb-code-branch").map(|(_, b)| *b).find(|b| b.top() <= c.bottom() && b.bottom() >= c.top());
                    bad.push(format!("{text:?}: count {c:?} past its line {line:?}; branch {branch:?}"));
                }
            }
        }
    }
    cx.update(|cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    assert!(bad.is_empty(), "{bad:?}");
}

/// Controls: a row scrolled half above the transcript is cut to it (it no longer crosses the top bar's name), a row
/// planted inside the transcript on another is still an overlap, and the fades are not rows.
#[test]
fn the_measure_cuts_a_scrolled_row_to_the_transcript_and_still_finds_an_overlap_inside_it() {
    let b = |x: f32, y: f32, w: f32, h: f32| Bounds { origin: gpui::point(px(x), px(y)), size: gpui::size(px(w), px(h)) };
    let scrolled = vec![
        ("header-name".to_string(), b(300., 0., 100., 40.)),
        ("thread-rows".to_string(), b(260., 57., 430., 700.)),
        ("msg-row-0".to_string(), b(280., 20., 400., 92.)),
        ("chat-top-fade".to_string(), b(260., 57., 430., 12.)),
    ];
    assert!(faults(&scrolled).contains("overlap header-name x msg-row-0"), "uncut, the scrolled row crosses the top bar");
    assert!(faults(&seen(scrolled)).is_empty(), "cut to the transcript it clears the top bar, and the fade is not a row");
    let crossed = vec![
        ("thread-rows".to_string(), b(260., 57., 430., 700.)),
        ("msg-row-1".to_string(), b(280., 100., 400., 60.)),
        ("msg-row-2".to_string(), b(280., 140., 400., 60.)),
    ];
    assert!(faults(&seen(crossed)).contains("overlap msg-row-1 x msg-row-2"), "two rows crossing inside the transcript still show");
}

/// Controls for the solid band under the "Scroll to end" pill: a row reaching under the band is cut at its
/// top and clears the pill on it; without the band the same row crosses the pill; two rows crossing above it still show.
#[test]
fn the_measure_hides_rows_under_the_solid_band_and_still_finds_an_overlap_above_it() {
    let b = |x: f32, y: f32, w: f32, h: f32| Bounds { origin: gpui::point(px(x), px(y)), size: gpui::size(px(w), px(h)) };
    let with = |band: bool| {
        let mut v = vec![
            ("thread-rows".to_string(), b(260., 57., 430., 700.)),
            ("msg-text-3".to_string(), b(280., 630., 300., 24.)),
            ("msg-text-4".to_string(), b(280., 700., 300., 24.)),
            ("chat-bottom-fade".to_string(), b(260., 640., 430., 72.)),
        ];
        if band {
            v.push(("chat-bottom-solid".to_string(), b(260., 652., 430., 60.)));
        }
        v.push(("scroll-to-end-pill".to_string(), b(400., 652., 166., 32.)));
        v
    };
    assert!(faults(&seen(with(false))).contains("overlap msg-text-3 x scroll-to-end-pill"), "no band: the words cross the pill");
    assert!(faults(&seen(with(true))).is_empty(), "on the band: the words end at its top and the row under it is hidden");
    let crossed = vec![
        ("thread-rows".to_string(), b(260., 57., 430., 700.)),
        ("msg-row-1".to_string(), b(280., 100., 400., 60.)),
        ("msg-row-2".to_string(), b(280., 140., 400., 60.)),
        ("chat-bottom-solid".to_string(), b(260., 652., 430., 60.)),
    ];
    assert!(faults(&seen(crossed)).contains("overlap msg-row-1 x msg-row-2"), "two rows crossing above the band still show");
}

/// Controls for the scroller's content: a sidebar row painted wholly past the list's foot (scrolled out of view) is
/// not seen over the footer under it; without its end mark the same row is measured uncut and crosses it; two rows
/// crossing inside the list's view still show.
#[test]
fn the_measure_hides_a_row_scrolled_out_of_the_sidebar_and_still_finds_an_overlap_in_view() {
    let b = |x: f32, y: f32, w: f32, h: f32| Bounds { origin: gpui::point(px(x), px(y)), size: gpui::size(px(w), px(h)) };
    let out_of_view = vec![
        ("sidebar-scroll".to_string(), b(0., 0., 280., 700.)),
        ("dm-name-3".to_string(), b(44., 724., 180., 18.)),
        ("sidebar-scroll-end".to_string(), b(0., 0., 0., 0.)),
        ("sb-working-words".to_string(), b(44., 726., 200., 16.)),
    ];
    assert!(faults(&seen(out_of_view.clone())).is_empty(), "scrolled out of view, the row is not seen over the footer");
    let unmarked: Vec<_> = out_of_view.into_iter().filter(|(n, _)| n != "sidebar-scroll-end").collect();
    assert!(faults(&seen(unmarked)).contains("overlap dm-name-3 x sb-working-words"), "without the end mark it is measured uncut");
    let crossed = vec![
        ("sidebar-scroll".to_string(), b(0., 0., 280., 700.)),
        ("ch-a-label".to_string(), b(44., 100., 180., 18.)),
        ("ch-b-label".to_string(), b(44., 110., 180., 18.)),
        ("sidebar-scroll-end".to_string(), b(0., 0., 0., 0.)),
    ];
    assert!(faults(&seen(crossed)).contains("overlap ch-a-label x ch-b-label"), "two rows crossing in view still show");
}

/// Controls for the layers: a sheet painted over the sidebar is not an overlap with the rows under it; the same sheet
/// without the marker is; two fields crossing inside the sheet still are.
#[test]
fn the_measure_takes_a_sheet_over_the_page_as_a_layer_and_still_finds_a_clash_inside_it() {
    let b = |x: f32, y: f32, w: f32, h: f32| Bounds { origin: gpui::point(px(x), px(y)), size: gpui::size(px(w), px(h)) };
    let drawn = vec![
        ("sb-row-a".to_string(), b(8., 100., 264., 40.)),
        ("overlay-layer".to_string(), b(0., 0., 720., 900.)),
        ("sheet-name".to_string(), b(136., 110., 447., 36.)),
    ];
    assert!(layered(drawn.clone()).is_empty(), "the sheet covers the row: {:?}", layered(drawn.clone()));
    let flat: Vec<_> = drawn.into_iter().filter(|(n, _)| n != "overlay-layer").collect();
    assert!(layered(flat).contains("overlap sb-row-a x sheet-name"), "without the marker the two cross");
    let clash = vec![
        ("overlay-layer".to_string(), b(0., 0., 720., 900.)),
        ("sheet-name".to_string(), b(136., 110., 300., 36.)),
        ("sheet-save".to_string(), b(300., 120., 100., 36.)),
    ];
    assert!(layered(clash).contains("overlap sheet-name x sheet-save"), "a clash inside the sheet still shows");
    // A popover inside the sheet (the model menu's access levels) marks its own layer: it covers the sheet's rows, and a
    // clash inside it still shows.
    let nested = vec![
        ("overlay-layer".to_string(), b(0., 0., 720., 900.)),
        ("sheet-name".to_string(), b(136., 110., 447., 36.)),
        ("overlay-layer".to_string(), b(0., 0., 0., 0.)),
        ("pop-name".to_string(), b(136., 100., 300., 36.)),
    ];
    assert!(layered(nested.clone()).is_empty(), "the popover covers the sheet's row: {:?}", layered(nested.clone()));
    let unmarked: Vec<_> = nested.iter().filter(|(n, b)| n != "overlay-layer" || b.size.width > px(0.)).cloned().collect();
    let crossed = layered(unmarked);
    assert!(crossed.iter().any(|f| f.contains("pop-name") && f.contains("sheet-name")), "without its marker the two cross: {crossed:?}");
    let inner = vec![
        ("overlay-layer".to_string(), b(0., 0., 720., 900.)),
        ("overlay-layer".to_string(), b(0., 0., 0., 0.)),
        ("pop-name".to_string(), b(136., 110., 300., 36.)),
        ("pop-save".to_string(), b(300., 120., 100., 36.)),
    ];
    assert!(layered(inner).contains("overlap pop-name x pop-save"), "a clash inside the popover still shows");
}

/// Controls for what shows: a row inside a column folded to no width is not seen; a label wider than its one-line clip
/// is cut to it (its words end in an ellipsis), and a detail under the clip's overhang is not framed by it; a label
/// wider than a plain box still runs past it.
#[test]
fn the_measure_reads_what_shows_and_still_finds_a_hard_cut() {
    let b = |x: f32, y: f32, w: f32, h: f32| Bounds { origin: gpui::point(px(x), px(y)), size: gpui::size(px(w), px(h)) };
    let zero = b(0., 0., 0., 0.);
    let folded = vec![("sb-name".to_string(), b(40., 100., 200., 20.)), ("ghost-steer-0".to_string(), b(140., 100., 150., 20.))];
    assert!(faults(&folded).contains("overlap sb-name x ghost-steer-0"), "laid out, they cross");
    assert!(faults(&shown(folded, &[b(40., 100., 200., 20.), zero])).is_empty(), "the folded one is not drawn");
    let row = vec![
        ("row-1".to_string(), b(300., 300., 340., 60.)),
        ("row-1-title-clip".to_string(), b(316., 300., 87., 35.)),
        ("row-1-title-label".to_string(), b(316., 306., 127., 23.)),
        ("row-1-detail".to_string(), b(316., 333., 127., 21.)),
    ];
    let vis = [row[0].1, row[1].1, b(316., 306., 87., 23.), row[3].1];
    let cut = faults(&shown(row, &vis));
    assert!(cut.is_empty(), "{cut:?}");
    let wrapped = vec![("dev-title".to_string(), b(10., 10., 63., 23.)), ("dev-title-label".to_string(), b(10., 10., 63., 23.))];
    assert!(faults(&wrapped).is_empty(), "a wrapper and its label on one box: {:?}", faults(&wrapped));
    let hard = vec![("card".to_string(), b(0., 0., 100., 40.)), ("open".to_string(), b(80., 10., 52., 20.))];
    let hard_vis = [hard[0].1, b(80., 10., 20., 20.)];
    assert!(faults(&shown(hard, &hard_vis)).contains("clip open past card"), "a plain box's cut still shows");
}

/// What the smallest window at Large cuts that the same window at Default draws whole, on every registry
/// screen whose id starts with one of `heads`. Each finding is "<id> <name>: <fault>".
fn swept(cx: &mut TestAppContext, heads: &[&str]) -> (Vec<&'static str>, Vec<String>) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let subjects: Vec<_> = registry::SCENES
        .iter()
        .filter(|s| heads.iter().any(|h| s.id.starts_with(h)))
        .collect();
    let mut bad = Vec::new();
    for s in &subjects {
        eprintln!("sweep {} {}", s.id, s.name);
        // The floor is the same window at Default: at 720 a screen folds its panes, so only what Large breaks counts.
        let floor = layered(shown_at(cx, (s.route)(), nova_kit::units::WINDOW_MIN_W, s.height, TextSize::Default));
        let raw = shown_at(cx, (s.route)(), nova_kit::units::WINDOW_MIN_W, s.height, TextSize::Large);
        let large = layered(raw.clone());
        for f in large.difference(&floor) {
            bad.push(format!("{} {}: {f}", s.id, s.name));
            if std::env::var("TEXT_SWEEP_WHERE").is_ok() {
                for (n, b) in raw.iter().filter(|(n, _)| f.contains(n.as_str())) {
                    eprintln!("  where {n}: {:?} {:?}", b.origin, b.size);
                }
            }
        }
    }
    cx.update(|cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    eprintln!("SWEPT {} screens, {} cuts\n{}", subjects.len(), bad.len(), bad.join("\n"));
    (subjects.iter().map(|s| s.id).collect(), bad)
}

/// What the sweep may still find, each block under its reason.
const ALLOWED: &str = include_str!("text_size_large_allow.txt");

/// Every cut the sweep finds is listed with its reason, and every listed cut on these screens is still found: a fix
/// that clears one takes its line out, so Large stays at least as clean as today. Each screen is read alone, at rest,
/// once two frames agree and by what shows, so a run alone and one under the full suite read the same.
fn sweep_holds(cx: &mut TestAppContext, heads: &[&str]) {
    let (ids, bad) = swept(cx, heads);
    assert!(!ids.is_empty(), "read no screens under {heads:?}");
    let listed: BTreeSet<&str> = ALLOWED.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let new: Vec<_> = bad.iter().filter(|f| !listed.contains(f.as_str())).cloned().collect();
    let gone: Vec<_> = listed.iter().filter(|l| ids.iter().any(|id| l.starts_with(&format!("{id} "))) && !bad.iter().any(|f| f == *l)).collect();
    assert!(new.is_empty(), "at the smallest window and Large, {} new cuts:\n{}", new.len(), new.join("\n"));
    assert!(gone.is_empty(), "fixed, so take these out of text_size_large_allow.txt:\n{}", gone.iter().map(|s| s.to_string()).collect::<Vec<_>>().join("\n"));
}

#[gpui::test]
fn large_text_at_the_smallest_window_cuts_nothing_foundations(cx: &mut TestAppContext) {
    sweep_holds(cx, &["0"]);
}

#[gpui::test]
fn large_text_at_the_smallest_window_cuts_nothing_chats(cx: &mut TestAppContext) {
    sweep_holds(cx, &["1"]);
}

#[gpui::test]
fn large_text_at_the_smallest_window_cuts_nothing_threads(cx: &mut TestAppContext) {
    sweep_holds(cx, &["2"]);
}

#[gpui::test]
fn large_text_at_the_smallest_window_cuts_nothing_home_and_pages(cx: &mut TestAppContext) {
    sweep_holds(cx, &["3", "4", "5"]);
}

#[gpui::test]
fn large_text_at_the_smallest_window_cuts_nothing_settings_general(cx: &mut TestAppContext) {
    sweep_holds(cx, &["60"]);
}

#[gpui::test]
fn large_text_at_the_smallest_window_cuts_nothing_settings_agents(cx: &mut TestAppContext) {
    sweep_holds(cx, &["61"]);
}

#[gpui::test]
fn large_text_at_the_smallest_window_cuts_nothing_settings_more(cx: &mut TestAppContext) {
    sweep_holds(cx, &["62", "63", "64", "65", "66", "67", "68", "69"]);
}

#[gpui::test]
fn large_text_at_the_smallest_window_cuts_nothing_elsewhere(cx: &mut TestAppContext) {
    sweep_holds(cx, &["7", "8", "9", "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z"]);
}

/// One registry screen drawn at the smallest window and Large, every named element with its bounds.
fn at_large(cx: &mut TestAppContext, id: &str) -> Vec<(String, Bounds<Pixels>)> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let s = registry::find(id).unwrap_or_else(|| panic!("scene {id}"));
    let raw = raw_at(cx, (s.route)(), nova_kit::units::WINDOW_MIN_W, s.height, TextSize::Large);
    cx.update(|cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    raw
}

fn one(raw: &[(String, Bounds<Pixels>)], name: &str) -> Bounds<Pixels> {
    raw.iter().find(|(n, _)| n == name).map(|(_, b)| *b).unwrap_or_else(|| panic!("{name} not drawn"))
}

/// New's "Coding thread | Chat channel" switch ran off the right edge at 720 and Large; it goes under the
/// name when the row has no room.
#[gpui::test]
fn news_kind_switch_stays_inside_the_window_at_large(cx: &mut TestAppContext) {
    let raw = at_large(cx, "101c");
    let (hero, kinds) = (one(&raw, "start-hero"), one(&raw, "start-kind"));
    assert!(kinds.right() <= hero.right() + px(0.5), "the switch {kinds:?} runs past its row {hero:?}");
    assert!(hero.right() <= px(nova_kit::units::WINDOW_MIN_W), "the row {hero:?} runs past the window");
}

/// A doc's link card kept Open about 12 px past its right edge at Large (its words were labels that never
/// shrink), and it reached the window's edge.
#[gpui::test]
fn the_link_card_keeps_open_inside_at_large(cx: &mut TestAppContext) {
    let raw = at_large(cx, "102");
    let (card, open) = (one(&raw, "link-card"), one(&raw, "link-open"));
    assert!(open.right() <= card.right() + px(0.5), "Open {open:?} runs past the card {card:?}");
    assert!(card.right() <= px(nova_kit::units::WINDOW_MIN_W - 16.), "the card {card:?} reaches the window's edge");
}

/// The model menu's "Save as this Pilot's model" was 250 wide in its 220 row at Large: the menu grows
/// with the type.
#[gpui::test]
fn the_model_menus_save_fits_its_row_at_large(cx: &mut TestAppContext) {
    let raw = at_large(cx, "b10c");
    let (row, words) = (one(&raw, "model-menu-save"), one(&raw, "model-menu-save-label"));
    assert!(words.left() >= row.left() - px(0.5) && words.right() <= row.right() + px(0.5), "Save's words {words:?} past its row {row:?}");
}

/// A Factory card's status line was a fixed 16 px row and its words 19 tall at Large; every line of a card
/// grows with the type and its card with them.
#[gpui::test]
fn a_factory_cards_lines_hold_their_words_at_large(cx: &mut TestAppContext) {
    let raw = at_large(cx, "501");
    let mut seen = 0;
    for (n, state) in raw.iter().filter(|(n, _)| n.starts_with("ticket-state-") && !n.starts_with("ticket-state-clip")) {
        let id = n.trim_start_matches("ticket-state-");
        let Some((_, row)) = raw.iter().find(|(m, r)| *m == format!("ticket-status-{id}") && r.top() <= state.bottom() && r.bottom() >= state.top()) else { continue };
        seen += 1;
        assert!(state.top() >= row.top() - px(0.5) && state.bottom() <= row.bottom() + px(0.5), "{n} {state:?} runs out of its line {row:?}");
    }
    assert!(seen > 2, "read only {seen} status lines");
}

/// At 720 and Large (201p): the PR pane's watch line ran under its switch and its description off the
/// pane's edge; both wrap.
#[gpui::test]
fn the_pr_panes_words_wrap_inside_it_at_large(cx: &mut TestAppContext) {
    let raw = at_large(cx, "201p");
    let (line, sw, view, desc) = (one(&raw, "pr-watch-line"), one(&raw, "pr-watch-sw"), one(&raw, "pr-view"), one(&raw, "pr-description"));
    let edge = px(nova_kit::units::WINDOW_MIN_W);
    assert!(line.right() <= sw.left() + px(0.5), "the watch line {line:?} runs under its switch {sw:?}");
    assert!(sw.right() <= edge && view.right() <= edge, "the switch {sw:?} or the pane {view:?} runs past the window");
    assert!(desc.right() <= view.right() + px(0.5), "the description {desc:?} runs past the pane {view:?}");
}

/// A PR whose reviewer asked for changes put "Address the review" past its grey card at Large; the words
/// beside it wrap so the button stays inside.
#[gpui::test]
fn the_pr_action_stays_inside_its_card_at_large(cx: &mut TestAppContext) {
    let raw = at_large(cx, "201s");
    let (row, work) = (one(&raw, "pr-action-row"), one(&raw, "pr-work"));
    assert!(work.right() <= row.right() + px(0.5), "the action {work:?} runs past its card {row:?}");
}
