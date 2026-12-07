//! Presentations (docs/brand/MOTION.md): how a screen comes and goes. A page push, a surface dropping in and out (a
//! popover from its anchor, a sheet rising into place: [`Appear`] on one shared [`Recipe`]), a row arriving in or
//! leaving a list, a box following its content's size ([`fold`], [`fit`]), and the newest words of a streaming reply
//! fading in. Each is a pose read off the motion clock: under reduced motion it is the end pose at once, once it ran it
//! rests, and it asks for frames only while it moves (how a screen opens matters). Whatever opens and closes
//! turns back from where it is when reversed, never restarting (people open things several times in a row, or close
//! one at once).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::time::Instant;

use gpui::{canvas, div, AnyElement, App, Div, ElementId, IntoElement, ParentElement, Styled, Window};

use super::{ease, now, resting, spring, Ease, Spring, Sprung, Transition, Tween};

/// How far a pushed page travels (CSS px): M3's shared axis slides 30 dp; the app's deeper slide was already 24.
pub const PUSH_DIST: f32 = 24.0;
/// How far a sheet or modal rises as it presents (CSS px): Radix's dialog comes up 2% of the screen, about 16 here.
pub const SHEET_RISE: f32 = 16.0;
/// How far it drops as it is dismissed: half its rise, so the exit is quieter than the entrance.
pub const SHEET_DROP: f32 = 8.0;

/// Where a presented surface draws on one frame: its offset from its place (CSS px) and its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Presence {
    pub dx: f32,
    pub dy: f32,
    pub alpha: f32,
}

impl Presence {
    pub const REST: Presence = Presence { dx: 0.0, dy: 0.0, alpha: 1.0 };
    pub const GONE: Presence = Presence { dx: 0.0, dy: 0.0, alpha: 0.0 };
}

/// How a surface drops in and out: the one recipe every overlay shares, so like surfaces move alike. It comes from its
/// origin (its anchor, a little small; or a little low) on a spring as it fades in, and leaves the same way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recipe {
    /// The scale it grows from about its anchor (1: it does not scale).
    pub scale_from: f32,
    /// How far below its place it starts (CSS px; 0: it does not travel).
    pub rise: f32,
    /// How much of the way back to its origin it goes as it leaves (1: all the way, the way it came).
    pub out: f32,
    pub spring_in: Spring,
    pub spring_out: Spring,
    pub fade_in: Ease,
    pub fade_out: Ease,
}

/// Popovers, menus, picker flyouts and tooltips: they grow from .96 at their anchor and fade in, and shrink back to it
/// as they fade out. The scale's history: spec 4.4 said .98; menus should be felt growing from what
/// opened them, so .94; .94 read as no motion and left the blur nothing to smear, so .9; then, for how the @ menu
/// pops up with its motion blur, .96 over the longer 160 ms `MENU_IN` eased out, so the growth is seen rather than
/// snapped (the .9 on the 120 ms `Soft` curve was nearly whole within two frames).
pub const POP: Recipe = Recipe { scale_from: 0.96, rise: 0.0, out: 1.0, spring_in: spring::POP_IN, spring_out: spring::POP_OUT, fade_in: ease::MENU_IN, fade_out: ease::MENU_OUT };
/// Sheets, dialogs and modal cards: they rise [`SHEET_RISE`] into place as they fade in, and drop [`SHEET_DROP`] as they
/// fade away, faster than they came.
pub const SHEET: Recipe = Recipe { scale_from: 1.0, rise: SHEET_RISE, out: SHEET_DROP / SHEET_RISE, spring_in: spring::SHEET_IN, spring_out: spring::SHEET_OUT, fade_in: ease::SHEET_IN, fade_out: ease::SHEET_OUT };
/// How far a new message in a thread, or a pill over the chat box (Scroll to end, New messages), rises as it comes in,
/// and a pill drops as it goes (CSS px, spec 4.6).
pub const ARRIVE_RISE: f32 = 8.0;
/// A pill over the chat box: it rises [`ARRIVE_RISE`] into place on the `arrive` spring as it fades in like a toast, and
/// drops back as it fades out, faster than it came.
pub const PILL: Recipe = Recipe { scale_from: 1.0, rise: ARRIVE_RISE, out: 1.0, spring_in: spring::ARRIVE, spring_out: spring::POP_OUT, fade_in: ease::TOAST, fade_out: ease::TOAST_OUT };
/// A row arriving in a list or leaving it: its height opens as it fades in, and closes as it fades out.
pub const ROW: Recipe = Recipe { scale_from: 1.0, rise: 0.0, out: 1.0, spring_in: spring::SIZE, spring_out: spring::POP_OUT, fade_in: ease::INSERT, fade_out: ease::REMOVE };

/// A surface's presence on screen on its [`Recipe`]: how far it is from its place (`away`, 0 in place to 1 at its
/// origin) on a spring that keeps its velocity through a reversal, and its opacity on a tween. Shown again while it
/// leaves, or hidden while it comes, it turns back from where it is and as fast as it moves: it never restarts and never
/// waits to finish (Apple's HIG: interruptible by default).
#[derive(Clone, Copy, Debug)]
pub struct Appear {
    away: Sprung,
    alpha: Tween,
    shown: bool,
    recipe: Recipe,
}

impl Appear {
    /// Not on screen, at its origin.
    pub fn hidden(recipe: Recipe) -> Self {
        Self { away: Sprung::new(1.0), alpha: Tween::new(0.0), shown: false, recipe }
    }
    /// In place and still (a first draw at rest, a scene).
    pub fn shown(recipe: Recipe) -> Self {
        Self { away: Sprung::new(0.0), alpha: Tween::new(1.0), shown: true, recipe }
    }
    /// Comes in, or turns back in, from wherever it is; in place at once under reduced motion.
    pub fn show(&mut self, reduce: bool) {
        self.show_at(reduce, now());
    }
    /// [`Self::show`] as from moment `at` (a surface first drawn one frame into its entrance).
    pub fn show_at(&mut self, reduce: bool, at: Instant) {
        self.shown = true;
        if reduce {
            self.away.set(0.0);
            self.alpha.set(1.0);
            return;
        }
        let e = self.recipe.fade_in;
        self.away.to_at(0.0, self.recipe.spring_in, at);
        self.alpha.to_at(1.0, e.dur, e.curve, at);
    }
    /// Leaves, or turns back out, from wherever it is; gone at once under reduced motion.
    pub fn hide(&mut self, reduce: bool) {
        self.shown = false;
        if reduce {
            self.away.set(self.recipe.out);
            self.alpha.set(0.0);
            return;
        }
        // Closed while it still comes in, it fades from where it is at once: the exit's ease-in would hold it there.
        let e = if self.alpha.active() { ease::TURN_BACK } else { self.recipe.fade_out };
        self.away.to(self.recipe.out, self.recipe.spring_out);
        self.alpha.to(0.0, e.dur, e.curve);
    }
    pub fn is_shown(&self) -> bool {
        self.shown
    }
    /// How far from its place it is (0 in place, 1 at its origin).
    pub fn away(&self) -> f32 {
        self.away.value()
    }
    /// [`Self::away`] at moment `at` (a motion-blur sample a little in the past).
    pub fn away_at(&self, at: Instant) -> f32 {
        self.away.value_at(at)
    }
    pub fn alpha(&self) -> f32 {
        self.alpha.value().clamp(0.0, 1.0)
    }
    /// Its scale about its anchor now (1 in place).
    pub fn scale(&self) -> f32 {
        self.scale_at(now())
    }
    pub fn scale_at(&self, at: Instant) -> f32 {
        1.0 - self.away_at(at) * (1.0 - self.recipe.scale_from)
    }
    /// Its offset and opacity now, for a surface that rises into place.
    pub fn presence(&self) -> Presence {
        Presence { dx: 0.0, dy: self.away() * self.recipe.rise, alpha: self.alpha() }
    }
    pub fn active(&self) -> bool {
        self.away.active() || self.alpha.active()
    }
    /// Hidden and faded out: nothing of it shows any more.
    pub fn gone(&self) -> bool {
        !self.shown && !self.alpha.active() && self.alpha.value() <= 0.0
    }
    /// While drawing: asks for the next frame while it moves, none at rest.
    pub fn tick(&self, window: &mut Window) {
        if self.active() {
            window.request_animation_frame();
        }
    }
}

/// A page pushed in: the new page comes [`PUSH_DIST`] from the side it is reached from (`dir` +1 from the right, going
/// forward or down a list; -1 from the left, going back) and fades in as it travels, on [`ease::PUSH`]. The page it
/// replaces is gone on the first frame, so nothing already on screen fades out and back (DECISIONS: no flicker).
#[derive(Clone, Copy, Debug)]
pub struct Push {
    tr: Transition,
    dir: f32,
}

impl Push {
    pub fn start(dir: f32) -> Self {
        Self { tr: Transition::start(ease::PUSH), dir: if dir < 0.0 { -1.0 } else { 1.0 } }
    }
    /// Already in place (a first draw).
    pub fn done() -> Self {
        Self { tr: Transition::done(ease::PUSH), dir: 1.0 }
    }
    pub fn active(&self) -> bool {
        self.tr.active()
    }
    pub fn dir(&self) -> f32 {
        self.dir
    }
    /// The incoming page's pose now; at rest under reduced motion.
    pub fn pose(&self, reduce: bool) -> Presence {
        if reduce || !self.active() {
            return Presence::REST;
        }
        let p = self.tr.progress();
        Presence { dx: (1.0 - p) * PUSH_DIST * self.dir, dy: 0.0, alpha: p }
    }
    /// [`Self::pose`] while drawing: asks for the next frame while it moves, none at rest or under reduced motion.
    pub fn tick(&self, window: &mut Window, cx: &App) -> Presence {
        let reduce = cx.reduce_motion();
        if !reduce && self.active() {
            window.request_animation_frame();
        }
        self.pose(reduce)
    }
}

/// A row's pose in a list: the share of its height it takes (0 closed, 1 whole) and its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowPose {
    pub height: f32,
    pub alpha: f32,
}

impl RowPose {
    pub const REST: RowPose = RowPose { height: 1.0, alpha: 1.0 };

    fn of(a: &Appear) -> Self {
        RowPose { height: (1.0 - a.away()).clamp(0.0, 1.0), alpha: a.alpha() }
    }
}

/// A row that left the list, still closing at the place it held.
#[derive(Clone, Debug)]
pub struct Leaving<K> {
    pub key: K,
    /// Where it stood in the list it left.
    pub index: usize,
    pose: Appear,
}

/// A list's rows arriving and leaving on [`ROW`]: a new key opens its height and fades in, a gone key closes and fades
/// out where it stood, and a key that comes back while it closes (or goes while it opens) turns back from where it is.
/// The first list it sees is drawn at rest (opening a page never plays every row in), and under reduced motion rows
/// simply appear and go.
#[derive(Clone, Debug)]
pub struct ListMotion<K: Clone + Eq + Hash> {
    keys: Vec<K>,
    primed: bool,
    entering: HashMap<K, Appear>,
    leaving: Vec<Leaving<K>>,
}

impl<K: Clone + Eq + Hash> Default for ListMotion<K> {
    fn default() -> Self {
        Self { keys: Vec::new(), primed: false, entering: HashMap::new(), leaving: Vec::new() }
    }
}

impl<K: Clone + Eq + Hash> ListMotion<K> {
    pub fn new() -> Self {
        Self::default()
    }
    /// The list as it is now, in order.
    pub fn sync(&mut self, keys: &[K], reduce: bool) {
        if !self.primed || reduce {
            self.primed = true;
            self.keys = keys.to_vec();
            self.entering.clear();
            self.leaving.clear();
            return;
        }
        let now: HashSet<&K> = keys.iter().collect();
        let was: HashSet<&K> = self.keys.iter().collect();
        for (index, key) in self.keys.iter().enumerate().filter(|(_, k)| !now.contains(k)) {
            let mut pose = self.entering.remove(key).unwrap_or(Appear::shown(ROW));
            pose.hide(false);
            self.leaving.push(Leaving { key: key.clone(), index, pose });
        }
        for key in keys.iter().filter(|k| !was.contains(k)) {
            let mut pose = match self.leaving.iter().position(|l| l.key == *key) {
                Some(i) => self.leaving.remove(i).pose,
                None => Appear::hidden(ROW),
            };
            pose.show(false);
            self.entering.insert(key.clone(), pose);
        }
        self.keys = keys.to_vec();
        self.prune();
    }
    fn prune(&mut self) {
        self.entering.retain(|_, a| a.active());
        self.leaving.retain(|l| l.pose.active());
    }
    /// A row of the list now: opening while it arrives, whole otherwise.
    pub fn pose(&self, key: &K) -> RowPose {
        self.entering.get(key).filter(|a| a.active()).map_or(RowPose::REST, RowPose::of)
    }
    /// The rows still closing where they stood, with their pose.
    pub fn leaving(&self) -> impl Iterator<Item = (&Leaving<K>, RowPose)> {
        self.leaving.iter().filter(|l| l.pose.active()).map(|l| (l, RowPose::of(&l.pose)))
    }
    pub fn active(&self) -> bool {
        self.entering.values().any(Appear::active) || self.leaving.iter().any(|l| l.pose.active())
    }
    /// Once a frame while drawing: drops what finished and asks for the next frame while anything moves.
    pub fn tick(&mut self, window: &mut Window) {
        self.prune();
        if self.active() {
            window.request_animation_frame();
        }
    }
}

/// A length on [`spring::SIZE`] rests within this much of its target (CSS px).
const REST_PX: f32 = 0.25;

#[derive(Default)]
struct Size {
    /// The height drawn while it follows; `None` until the content is first measured.
    h: Option<Sprung>,
    /// The content's own height, as last measured.
    natural: Option<f32>,
    /// The box's width as last measured: a new width (a window resize) re-lays the content out at once.
    width: Option<f32>,
    open: bool,
    /// Opening or shutting since the last toggle, so the content fades with the share showing; a box that only follows
    /// its content's new size keeps what is already on screen whole.
    folding: bool,
    /// A fold inside it moved on this render.
    inside: bool,
    /// A fold inside it moves, or has not yet been measured at rest: the box takes its content's own height, so only
    /// the inner box moves. Let go once a frame measures the content still with nothing inside moving (a count of
    /// renders let go early, as a list draws a row twice in a frame it measures).
    nested: bool,
}

thread_local! {
    /// A fold moved while the content around it was built ([`fold_live`]): the fold around it follows at once.
    static NESTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A box that folds its content away and back: open, its height follows the content's own on [`spring::SIZE`], so a
/// section or card that grows or shrinks never jumps; shut, it closes to nothing and
/// the content goes once it has closed. Reversed mid-fold it turns back from where it is, and the content fades with the
/// share of its height that shows. Under reduced motion, in a scene drawn at rest and on a new width it takes its size
/// at once.
pub fn fold(id: impl Into<ElementId>, open: bool, content: impl FnOnce(&mut Window, &mut App) -> AnyElement, window: &mut Window, cx: &mut App) -> Div {
    fold_live(id, open, false, content, window, cx)
}

/// [`fold`] whose content streams in while `live` (a run's rows as they come): open, it takes each new height at once
/// and asks for no frame after it. Followed on the size spring, a box that grew every few hundred milliseconds never
/// came to rest, and each of its frames drew everything around it again. Opening and shutting still move.
pub fn fold_live(id: impl Into<ElementId>, open: bool, live: bool, content: impl FnOnce(&mut Window, &mut App) -> AnyElement, window: &mut Window, cx: &mut App) -> Div {
    let reduce = cx.reduce_motion() || resting();
    let state = window.use_keyed_state(id, cx, move |_, _| Size { open, ..Size::default() });
    let (h, natural, folding) = state.update(cx, |s, _| {
        if s.open != open {
            s.open = open;
            s.folding = true;
            let target = if open { s.natural } else { Some(0.0) };
            match (&mut s.h, target) {
                (Some(h), Some(t)) if !reduce => h.to(t, spring::SIZE),
                (h, Some(t)) => *h = Some(Sprung::new(t).resting_within(REST_PX)),
                // Opened before it was ever measured: it holds where it is until the probe reads the content's height.
                (h, None) => *h = Some(h.unwrap_or_else(|| Sprung::new(0.0).resting_within(REST_PX))),
            }
        }
        if s.natural.is_some() && !s.h.is_some_and(|h| h.active()) {
            s.folding = false;
        }
        (s.h, s.natural, s.folding)
    });
    let moving = h.is_some_and(|h| h.active());
    if moving {
        window.request_animation_frame();
    }
    let drawn = h.map(|h| h.value().max(0.0));
    let mut outer = div().flex().flex_col().overflow_hidden();
    if !open && drawn.is_none_or(|d| d <= 0.0 || reduce) {
        return outer.h(crate::units::u(0.0));
    }
    // The content first, to learn whether a fold inside it moves; this fold's own move tells the fold around it.
    let above = NESTED.with(|n| n.replace(false));
    let body = content(window, cx);
    let inside = NESTED.with(|n| n.replace(above || moving || n.get()));
    let follow = state.update(cx, |s, _| {
        s.inside = inside;
        s.nested |= inside;
        s.nested && !s.folding
    });
    match (drawn, reduce) {
        // A fold inside it moves: the box is its content's height, so one box moves and this one never trails it.
        _ if follow && open => {}
        (Some(d), false) => outer = outer.h(crate::units::u(d)),
        _ if !open => outer = outer.h(crate::units::u(0.0)),
        _ => {}
    }
    let probe = canvas(
        move |b, window, cx| {
            let z = crate::units::zoom();
            let (w, hgt) = (f32::from(b.size.width) / z, f32::from(b.size.height) / z);
            let moved = state.update(cx, |s, _| {
                let resized = s.width.is_some_and(|was| (was - w).abs() > REST_PX);
                s.width = Some(w);
                if s.natural.is_some_and(|n| (n - hgt).abs() <= REST_PX) {
                    s.nested &= s.inside;
                    return false;
                }
                s.natural = Some(hgt);
                match &mut s.h {
                    None => s.h = Some(Sprung::new(hgt).resting_within(REST_PX)),
                    Some(h) if resized || reduce => h.set(if s.open { hgt } else { 0.0 }),
                    Some(h) if s.open && (live || s.nested) && !s.folding => h.set(hgt),
                    Some(h) if s.open => h.to(hgt, spring::SIZE),
                    Some(_) => {}
                }
                true
            });
            if moved {
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full();
    let share = match (drawn, natural) {
        (Some(d), Some(n)) if moving && folding && n > 0.0 => (d / n).clamp(0.0, 1.0),
        _ => 1.0,
    };
    outer.child(div().relative().flex_none().opacity(share).child(body).child(probe))
}

/// [`fold`] always open: a box whose height follows its content's (an expanding card or row, a growing panel).
pub fn fit(id: impl Into<ElementId>, content: impl IntoElement, window: &mut Window, cx: &mut App) -> Div {
    fold(id, true, move |_, _| content.into_any_element(), window, cx)
}

/// [`fold`] for a layout that places its rows itself (the sidebar's sections): the share (0 to 1) of the rows showing
/// now as section `id` folds or unfolds. Draw the rows while it is above 0, cut to `share` of their height, and stack
/// what follows that much lower. At once under reduced motion; asks for frames only while it moves.
pub fn fold_share(id: impl Into<ElementId>, open: bool, window: &mut Window, cx: &mut App) -> f32 {
    let reduce = cx.reduce_motion();
    let target = if open { 1.0 } else { 0.0 };
    // At rest within 1 % of the rows' height: the last of a fold is under a pixel a frame by then.
    let state = window.use_keyed_state(id, cx, move |_, _| (open, Sprung::new(target).resting_within(0.01)));
    let s = state.update(cx, |(was, s), _| {
        if *was != open {
            *was = open;
            if reduce {
                s.set(target)
            } else {
                s.to(target, spring::SIZE)
            }
        }
        *s
    });
    if s.active() {
        window.request_animation_frame();
    }
    s.value().clamp(0.0, 1.0)
}

/// The newest characters of a streaming text fading in. The pacer (the chat's `Pacer`) lets a slice out each frame; each
/// slice starts at full transparency and comes up over [`ease::STREAM`], so the reply's edge is soft instead of words
/// popping in. Text that is not an extension of what was there (another message drawn in its place) starts at rest.
#[derive(Clone, Debug, Default)]
pub struct Reveal {
    /// Characters shown last time.
    len: usize,
    /// The first characters shown, to tell growth from a different text.
    head: String,
    primed: bool,
    /// Each slice still fading: its first character and its fade.
    marks: Vec<(usize, Transition)>,
}

/// How many leading characters tell one text from another.
const HEAD: usize = 32;

impl Reveal {
    /// The text as it reads now.
    pub fn grow(&mut self, text: &str, reduce: bool) {
        let len = text.trim_end().chars().count();
        let same = self.primed && text.starts_with(self.head.as_str()) && len >= self.len;
        if !same || reduce {
            self.marks.clear();
        } else if len > self.len {
            self.marks.push((self.len, Transition::start(ease::STREAM)));
        }
        self.primed = true;
        self.len = len;
        // A paragraph's closing break is not yet the text's: the next slice lands before it.
        self.head = text.trim_end().chars().take(HEAD).collect();
        self.marks.retain(|(_, t)| t.active());
    }
    /// The fading tail as (first character, opacity) in order: characters from one start to the next draw at that
    /// opacity, those before the first are whole. Empty at rest.
    pub fn tail(&self) -> Vec<(usize, f32)> {
        self.marks.iter().filter(|(_, t)| t.active()).map(|(at, t)| (*at, t.progress())).collect()
    }
    pub fn active(&self) -> bool {
        self.marks.iter().any(|(_, t)| t.active())
    }
}

thread_local! {
    static REVEALS: RefCell<HashMap<String, Reveal>> = RefCell::new(HashMap::new());
}

/// How many texts [`stream_tail`] remembers before it forgets those at rest.
const REVEALS_KEPT: usize = 256;

/// The fading tail of the text drawn as `key` (one message in one view), given what it reads now; asks for the next
/// frame while it fades. A text first seen is at rest, and reduced motion never fades.
pub fn stream_tail(key: &str, text: &str, window: &mut Window, cx: &App) -> Vec<(usize, f32)> {
    let reduce = cx.reduce_motion();
    let tail = REVEALS.with(|r| {
        let mut r = r.borrow_mut();
        if r.len() > REVEALS_KEPT && !r.contains_key(key) {
            r.retain(|_, v| v.active());
        }
        let v = r.entry(key.to_string()).or_default();
        v.grow(text, reduce);
        v.tail()
    });
    if !tail.is_empty() {
        window.request_animation_frame();
    }
    tail
}

/// A label whose word changes in place (a run's line from "Thinking" to "Working"): the new word sweeps in letter by
/// letter on [`ease::STREAM`], the streaming text's fade, instead of snapping. A word first seen, and any change under
/// reduced motion, is whole at once.
#[derive(Clone, Debug, Default)]
pub struct Relabel {
    word: Option<String>,
    sweep: Option<Transition>,
}

impl Relabel {
    /// The word as it reads now.
    pub fn set(&mut self, word: &str, reduce: bool) {
        if self.word.as_deref() != Some(word) {
            self.sweep = (self.word.is_some() && !reduce).then(|| Transition::start(ease::STREAM));
            self.word = Some(word.to_string());
        }
        if reduce {
            self.sweep = None;
        }
    }
    /// How far the new word has come in, 0 to 1, while it sweeps; `None` at rest.
    pub fn sweep(&self) -> Option<f32> {
        self.swept().map(|t| t.progress().clamp(0.0, 1.0))
    }
    /// The sweep while it runs; `None` at rest.
    pub fn swept(&self) -> Option<Transition> {
        self.sweep.filter(|t| t.active())
    }
}

/// How many letters the sweep's soft edge spans.
const SWEEP_EDGE: f32 = 3.0;

/// Letter `i` of a word `n` letters long, `p` of the way through its sweep: 0 not yet in, 1 whole. The edge runs left
/// to right and is [`SWEEP_EDGE`] letters soft, so letters come in one after another rather than all at once.
pub fn sweep_alpha(i: usize, n: usize, p: f32) -> f32 {
    let front = p * (n as f32 + SWEEP_EDGE);
    ((front - i as f32) / SWEEP_EDGE).clamp(0.0, 1.0)
}

thread_local! {
    static RELABELS: RefCell<HashMap<String, Relabel>> = RefCell::new(HashMap::new());
}

/// The sweep of the word drawn as `key`, given the word it reads now; asks for the next frame while it moves.
pub fn relabel(key: &str, word: &str, window: &mut Window, cx: &App) -> Option<f32> {
    let sweep = relabeled(key, word, cx);
    if sweep.is_some() {
        window.request_animation_frame();
    }
    sweep.map(|t| t.progress().clamp(0.0, 1.0))
}

/// [`relabel`]'s sweep as a transition, asking for no frame: whoever draws the word asks for its frames where it draws
/// (on a cached view's stage, [`crate::controls::shimmer_swept`]), so the sweep redraws the word alone.
pub fn relabeled(key: &str, word: &str, cx: &App) -> Option<Transition> {
    let reduce = cx.reduce_motion();
    RELABELS.with(|r| {
        let mut r = r.borrow_mut();
        if r.len() > REVEALS_KEPT && !r.contains_key(key) {
            r.retain(|_, v| v.sweep().is_some());
        }
        let v = r.entry(key.to_string()).or_default();
        v.set(word, reduce);
        v.swept()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::{set_virtual_now, FRAME};
    use gpui::InteractiveElement;
    use std::time::{Duration, Instant};

    fn at(t0: Instant, ms: u64) {
        set_virtual_now(Some(t0 + Duration::from_millis(ms)));
    }

    #[test]
    fn a_push_comes_from_its_side_fading_in_then_rests() {
        let t0 = Instant::now();
        at(t0, 0);
        let fwd = Push::start(1.0);
        let back = Push::start(-1.0);
        assert_eq!(fwd.pose(false), Presence { dx: PUSH_DIST, dy: 0.0, alpha: 0.0 }, "the first frame: a push away, unseen");
        at(t0, ease::PUSH.dur.as_millis() as u64 / 2);
        let (m, b) = (fwd.pose(false), back.pose(false));
        assert!(m.dx > 0.0 && m.dx < PUSH_DIST && m.alpha > 0.5 && m.alpha < 1.0, "mid push it travels in: {m:?}");
        assert!(b.dx < 0.0 && b.dx > -PUSH_DIST, "going back it comes from the left: {b:?}");
        assert_eq!(fwd.pose(true), Presence::REST, "reduced motion: in place at once");
        at(t0, ease::PUSH.dur.as_millis() as u64 + 1);
        assert!(!fwd.active() && fwd.pose(false) == Presence::REST, "then it rests");
        assert!(!Push::done().active());
        set_virtual_now(None);
    }

    #[test]
    fn a_sheet_rises_in_and_drops_out() {
        // The sheet poses were `sheet_in(f)` and `sheet_out(k)` on two separate timelines; closing and opening again
        // put them on one `Appear`, so an exit starts where the entrance is. The poses
        // at the ends are the same as before.
        let t0 = Instant::now();
        at(t0, 0);
        let mut a = Appear::hidden(SHEET);
        a.show(false);
        assert_eq!(a.presence(), Presence { dx: 0.0, dy: SHEET_RISE, alpha: 0.0 });
        at(t0, 1000);
        assert_eq!(a.presence(), Presence::REST);
        a.hide(false);
        assert_eq!(a.presence(), Presence::REST);
        at(t0, 2000);
        assert_eq!(a.presence(), Presence { dx: 0.0, dy: SHEET_DROP, alpha: 0.0 });
        assert!(a.gone());
        const { assert!(SHEET_DROP < SHEET_RISE, "it leaves quieter than it came") };
        assert!(ease::SHEET_OUT.dur < ease::SHEET_IN.dur && spring::SHEET_OUT.omega > spring::SHEET_IN.omega, "and faster");
        set_virtual_now(None);
    }

    /// People open things several times in a row, or close and open them at once: a popover hidden 40 % into its growth
    /// turns back from where it is: no jump, and by the next frame (16 ms) both its scale and its opacity have gone
    /// down. Shown again on its way out, it turns back in the same way, both up by the next frame, and lands open
    /// within one settle; it never replays from its origin. The controls: one left opening has gone on up by then, and
    /// a fresh entrance at the reopen starts from its origin.
    #[test]
    fn a_surface_reversed_mid_flight_turns_back_at_once() {
        let t0 = Instant::now();
        at(t0, 0);
        let (mut a, mut left) = (Appear::hidden(POP), Appear::hidden(POP));
        a.show(false);
        left.show(false);
        at(t0, 46);
        let (s, f) = (a.scale(), a.alpha());
        assert!(s > POP.scale_from && s < 1.0 && f > 0.0 && f < 1.0, "40 % in: scale {s}, opacity {f}");
        assert!(((1.0 - s) / (1.0 - POP.scale_from) - 0.6).abs() < 0.02, "40 % of its growth: {s}");
        a.hide(false);
        assert!((a.scale() - s).abs() < 1e-6 && (a.alpha() - f).abs() < 1e-6, "it turns from where it is");
        at(t0, 46 + 16);
        assert!(a.scale() < s && a.alpha() < f, "a frame on, it has turned back: scale {} < {s}, opacity {} < {f}", a.scale(), a.alpha());
        assert!(left.scale() > s && left.alpha() > f, "the control: one left opening has gone on up: {} {}", left.scale(), left.alpha());
        at(t0, 92);
        let (back, faded) = (a.scale(), a.alpha());
        assert!(back < s && faded > 0.0, "on its way out: {back} at {faded}");
        a.show(false);
        assert!((a.scale() - back).abs() < 1e-6 && (a.alpha() - faded).abs() < 1e-6, "shown again, it turns from {back}");
        let mut fresh = Appear::hidden(POP);
        fresh.show(false);
        assert!((fresh.scale() - back).abs() > 1e-3, "the control: a replay starts from its origin ({}), not {back}", fresh.scale());
        at(t0, 92 + 16);
        assert!(a.scale() > back && a.alpha() > faded, "a frame on, it is coming back in: scale {}, opacity {}", a.scale(), a.alpha());
        at(t0, 92 + POP.spring_in.settle.as_millis() as u64);
        assert!(!a.active() && a.scale() == 1.0 && a.alpha() == 1.0, "open and at rest within one settle");
        a.hide(true);
        assert!(a.gone() && !a.active(), "reduced motion: gone at once");
        a.show(true);
        assert!(a.scale() == 1.0 && a.alpha() == 1.0 && !a.active(), "and back at once");
        set_virtual_now(None);
    }

    #[test]
    fn a_list_opens_new_rows_and_closes_gone_ones_where_they_stood() {
        let t0 = Instant::now();
        at(t0, 0);
        let mut l = ListMotion::new();
        l.sync(&["a", "b", "c"], false);
        assert!(!l.active() && l.pose(&"a") == RowPose::REST, "the first list draws at rest");
        l.sync(&["a", "c", "d"], false);
        assert_eq!(l.pose(&"d"), RowPose { height: 0.0, alpha: 0.0 }, "a new row starts closed");
        let gone: Vec<_> = l.leaving().map(|(r, p)| (r.key, r.index, p)).collect();
        assert_eq!(gone, vec![("b", 1, RowPose::REST)], "a gone row closes from where it stood");
        at(t0, ease::REMOVE.dur.as_millis() as u64 / 2);
        let p = l.pose(&"d");
        assert!(p.height > 0.0 && p.height < 1.0, "half way in: {p:?}");
        assert!(l.leaving().all(|(_, p)| p.height < 1.0 && p.height > 0.0), "half way out");
        // A row's height is a spatial move, so it opens on `spring::SIZE` and rests
        // once that settles; it rested at INSERT's 150 ms when it ran on a tween.
        at(t0, ROW.spring_in.settle.as_millis() as u64 + 1);
        l.sync(&["a", "c", "d"], false);
        assert!(!l.active() && l.leaving().count() == 0 && l.pose(&"d") == RowPose::REST, "then everything rests");
        l.sync(&["a"], true);
        assert!(!l.active() && l.leaving().count() == 0, "reduced motion: rows simply go");
        l.sync(&["a", "z"], true);
        assert_eq!(l.pose(&"z"), RowPose::REST, "and simply appear");
        set_virtual_now(None);
    }

    /// A row taken out while it opens closes from the height it reached, and one put back while it closes opens from
    /// there: neither jumps to whole or to nothing first. The control: the row it replaces would have started whole.
    #[test]
    fn a_row_reversed_mid_move_turns_from_its_height() {
        let t0 = Instant::now();
        at(t0, 0);
        let mut l = ListMotion::new();
        l.sync(&["a"], false);
        l.sync(&["a", "b"], false);
        at(t0, 60);
        let opened = l.pose(&"b").height;
        assert!(opened > 0.1 && opened < 0.9, "part way open: {opened}");
        l.sync(&["a"], false);
        let (_, closing) = l.leaving().next().expect("b closes where it stood");
        assert!((closing.height - opened).abs() < 1e-5, "it closes from {opened}, not from {}", RowPose::REST.height);
        at(t0, 100);
        let shut = l.leaving().next().map(|(_, p)| p.height).expect("still closing");
        assert!(shut < opened, "closing: {shut}");
        l.sync(&["a", "b"], false);
        assert!(l.leaving().count() == 0 && (l.pose(&"b").height - shut).abs() < 1e-5, "back again, it opens from {shut}");
        set_virtual_now(None);
    }

    /// A gpui window for the size wrappers.
    struct Folds {
        open: bool,
        rows: usize,
    }

    impl gpui::Render for Folds {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let rows = self.rows;
            let body = move |_: &mut Window, _: &mut App| {
                div().children((0..rows).map(|i| div().h(crate::units::u(30.0)).bg(gpui::red()).child(format!("Row {i}")))).into_any_element()
            };
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(div().h(crate::units::u(20.0)).child("Head"))
                .child(fold("fold-test", self.open, body, window, cx).debug_selector(|| "fold-box".into()))
                .child(div().h(crate::units::u(20.0)).debug_selector(|| "fold-after".into()).child("After"))
        }
    }

    fn frame(cx: &mut gpui::VisualTestContext) -> usize {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx)
        })
    }

    fn box_h(cx: &mut gpui::VisualTestContext) -> f32 {
        f32::from(cx.debug_bounds("fold-box").expect("the fold draws").size.height)
    }

    /// The faintest row fill drawn last frame (the rows are red), or `None` with no row drawn.
    fn faintest_row(cx: &mut gpui::VisualTestContext) -> Option<f32> {
        let red = gpui::red();
        let quads = cx.update(|w, _| w.painted_quads());
        quads.iter().filter_map(|q| q.background.as_solid()).filter(|c| (c.h - red.h).abs() < 1e-3 && c.s > 0.9).map(|c| c.a).reduce(f32::min)
    }

    /// A fold inside a fold (a run's group inside the run's steps).
    struct Nested {
        open: bool,
    }

    impl gpui::Render for Nested {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let open = self.open;
            let body = move |window: &mut Window, cx: &mut App| {
                let rows = |_: &mut Window, _: &mut App| div().children((0..4).map(|i| div().h(crate::units::u(30.0)).child(format!("Row {i}")))).into_any_element();
                div().flex().flex_col().child(div().h(crate::units::u(20.0)).child("Head")).child(fold("nested-inner", open, rows, window, cx).debug_selector(|| "inner-box".into())).into_any_element()
            };
            div().size_full().flex().flex_col().child(fold("nested-outer", true, body, window, cx).debug_selector(|| "outer-box".into()))
        }
    }

    /// A fold opening inside an open fold: the outer box takes each height the inner one reaches as it moves, so one
    /// box moves and the outer never trails it on a spring of its own (clipping the inner rows as it caught up). Control:
    /// half way the inner box is part open; at rest nothing asks for a frame.
    #[gpui::test]
    fn a_fold_inside_a_fold_moves_once(cx: &mut gpui::TestAppContext) {
        cx.update(crate::theme::init);
        let (view, cx) = cx.add_window_view(|_, _| Nested { open: false });
        let t0 = Instant::now();
        at(t0, 0);
        frame(cx);
        frame(cx);
        let h = |cx: &mut gpui::VisualTestContext, sel: &'static str| f32::from(cx.debug_bounds(sel).expect("drawn").size.height);
        assert!((h(cx, "outer-box") - 20.0).abs() < 0.5, "control: shut, the outer box is its head");
        view.update(cx, |v, cx| {
            v.open = true;
            cx.notify();
        });
        frame(cx);
        for ms in [30, 60, 120] {
            at(t0, ms);
            frame(cx);
            let (inner, outer) = (h(cx, "inner-box"), h(cx, "outer-box"));
            assert!(inner > 1.0 && inner < 119.0, "control: {ms} ms in the inner box is part open: {inner}");
            assert!((outer - (20.0 + inner)).abs() < 0.5, "{ms} ms in the outer box holds the head and the inner box as it is: {outer} for {inner}");
        }
        at(t0, 2000);
        frame(cx);
        frame(cx);
        assert!((h(cx, "outer-box") - 140.0).abs() < 0.5, "open: the head and four rows");
        assert_eq!(frame(cx), 0, "at rest it asks for no frame");
        set_virtual_now(None);
    }

    /// DECISIONS, Motion: "something already on screen never fades out and back": an open box that grows
    /// to fit new content moves its height on the spring and leaves the rows already there whole. The control: the
    /// same rows folding away fade with the share that shows, and the same reading sees it.
    #[gpui::test]
    fn a_box_growing_open_keeps_its_rows_whole(cx: &mut gpui::TestAppContext) {
        cx.update(crate::theme::init);
        let (view, cx) = cx.add_window_view(|_, _| Folds { open: true, rows: 4 });
        let t0 = Instant::now();
        at(t0, 0);
        frame(cx);
        frame(cx);
        view.update(cx, |v, cx| {
            v.rows = 6;
            cx.notify();
        });
        frame(cx);
        at(t0, 60);
        frame(cx);
        let h = box_h(cx);
        assert!(h > 120.0 && h < 180.0, "growing toward 180: {h}");
        assert_eq!(faintest_row(cx), Some(1.0), "the rows already there stay whole while it grows");
        at(t0, 2000);
        frame(cx);
        frame(cx);
        view.update(cx, |v, cx| {
            v.open = false;
            cx.notify();
        });
        frame(cx);
        at(t0, 2060);
        frame(cx);
        let a = faintest_row(cx).expect("the rows draw while it folds");
        assert!(a < 0.95, "the control: folding away, the rows fade with the share showing: {a}");
        set_virtual_now(None);
    }

    /// A folding section closes its height on a spring and takes what follows up with
    /// it, its rows drawn until it has closed; reversed mid-fold it turns from the height it reached; a section that grows
    /// follows its content instead of jumping; at rest it asks for no frame; reduced motion lands at once. Each check
    /// has its control: moving, it asks for frames; a box that jumped would be whole on the first frame.
    #[gpui::test]
    fn a_folding_section_closes_and_opens_on_its_spring(cx: &mut gpui::TestAppContext) {
        cx.update(crate::theme::init);
        let (view, cx) = cx.add_window_view(|_, _| Folds { open: true, rows: 4 });
        let t0 = Instant::now();
        at(t0, 0);
        frame(cx);
        frame(cx);
        assert_eq!(box_h(cx), 120.0, "open at rest it is its content's height");
        assert_eq!(frame(cx), 0, "and asks for no frame");
        view.update(cx, |v, cx| {
            v.open = false;
            cx.notify();
        });
        frame(cx);
        at(t0, 60);
        let asks = frame(cx);
        let mid = box_h(cx);
        assert!(asks > 0, "the control: while it folds it asks for frames");
        assert!(mid > 1.0 && mid < 119.0, "part way shut at 60 ms: {mid}");
        let after = cx.debug_bounds("fold-after").expect("what follows");
        assert!((f32::from(after.top()) - (20.0 + mid)).abs() < 0.6, "what follows moves up with it: {after:?} under {mid}");
        view.update(cx, |v, cx| {
            v.open = true;
            cx.notify();
        });
        frame(cx);
        assert!((box_h(cx) - mid).abs() < 0.6, "reopened mid-fold, it turns from {mid}: {}", box_h(cx));
        at(t0, 60 + spring::SIZE.settle.as_millis() as u64);
        frame(cx);
        frame(cx);
        assert_eq!(box_h(cx), 120.0, "open again within one settle");
        assert_eq!(frame(cx), 0, "and at rest");
        view.update(cx, |v, cx| {
            v.rows = 6;
            cx.notify();
        });
        frame(cx);
        at(t0, 500);
        frame(cx);
        let growing = box_h(cx);
        assert!(growing > 120.0 && growing < 180.0, "two more rows: it grows toward 180 instead of jumping: {growing}");
        at(t0, 1500);
        frame(cx);
        frame(cx);
        assert_eq!(box_h(cx), 180.0);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        view.update(cx, |v, cx| {
            v.open = false;
            cx.notify();
        });
        frame(cx);
        assert_eq!(box_h(cx), 0.0, "reduced motion: shut at once");
        view.update(cx, |v, cx| {
            v.open = true;
            cx.notify();
        });
        frame(cx);
        assert_eq!(box_h(cx), 180.0, "and open at once");
        cx.update(|_, cx| cx.set_reduce_motion(false));
        set_virtual_now(None);
    }

    /// A gpui window that reads [`fold_share`] as a layout that places its own rows does.
    struct Shares {
        open: bool,
        seen: std::rc::Rc<std::cell::Cell<f32>>,
    }

    impl gpui::Render for Shares {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            self.seen.set(fold_share("share-test", self.open, window, cx));
            div()
        }
    }

    /// The sidebar's sections fold by the share this gives. It runs from 1 to 0 on the
    /// size spring, asking for frames only while it moves (the control for the rest checks); reversed mid-fold it turns
    /// from the share it reached (a restart would read 0 or 1); it rests within 300 ms, the sidebar tests' settle; and
    /// under reduced motion it lands at once.
    #[gpui::test]
    fn a_fold_share_runs_on_the_size_spring_and_turns_back_mid_fold(cx: &mut gpui::TestAppContext) {
        cx.update(crate::theme::init);
        let seen = std::rc::Rc::new(std::cell::Cell::new(-1.0));
        let (view, cx) = cx.add_window_view({
            let seen = seen.clone();
            move |_, _| Shares { open: true, seen }
        });
        let set_open = |cx: &mut gpui::VisualTestContext, open: bool| {
            view.update(cx, |v, cx| {
                v.open = open;
                cx.notify();
            })
        };
        let t0 = Instant::now();
        at(t0, 0);
        frame(cx);
        assert_eq!((seen.get(), frame(cx)), (1.0, 0), "open at rest: whole, and no frame asked");
        set_open(cx, false);
        frame(cx);
        at(t0, 60);
        let asks = frame(cx);
        let mid = seen.get();
        assert!(asks > 0, "the control: while it folds it asks for frames");
        assert!(mid > 0.05 && mid < 0.95, "part way folded at 60 ms: {mid}");
        set_open(cx, true);
        frame(cx);
        assert!((seen.get() - mid).abs() < 1e-3, "reopened mid-fold, it turns from {mid}: {}", seen.get());
        at(t0, 60 + 300);
        frame(cx);
        assert_eq!((seen.get(), frame(cx)), (1.0, 0), "open again and still within 300 ms");
        set_open(cx, false);
        frame(cx);
        at(t0, 360 + 300);
        frame(cx);
        assert_eq!((seen.get(), frame(cx)), (0.0, 0), "folded and still within 300 ms");
        cx.update(|_, cx| cx.set_reduce_motion(true));
        set_open(cx, true);
        frame(cx);
        assert_eq!(seen.get(), 1.0, "reduced motion: open at once");
        set_open(cx, false);
        frame(cx);
        assert_eq!(seen.get(), 0.0, "and folded at once");
        cx.update(|_, cx| cx.set_reduce_motion(false));
        set_virtual_now(None);
    }

    #[test]
    fn a_streaming_text_fades_its_newest_characters_in_and_rests() {
        let t0 = Instant::now();
        at(t0, 0);
        let mut r = Reveal::default();
        r.grow("Hello", false);
        assert!(r.tail().is_empty(), "a text first seen is at rest");
        r.grow("Hello there", false);
        assert_eq!(r.tail(), vec![(5, 0.0)], "the new slice starts unseen at its first character");
        at(t0, FRAME.as_millis() as u64);
        r.grow("Hello there, friend", false);
        let tail = r.tail();
        assert_eq!(tail.len(), 2, "each slice fades on its own: {tail:?}");
        assert!(tail[0].1 > tail[1].1, "the older slice is further in: {tail:?}");
        at(t0, ease::STREAM.dur.as_millis() as u64 + FRAME.as_millis() as u64 + 1);
        r.grow("Hello there, friend", false);
        assert!(r.tail().is_empty() && !r.active(), "then it rests");
        r.grow("Something else entirely", false);
        assert!(r.tail().is_empty(), "another text in its place starts at rest");
        r.grow("Something else entirely, and more", true);
        assert!(r.tail().is_empty(), "reduced motion never fades");
        set_virtual_now(None);
    }

    /// A label changes with a stream shimmer, not a snap: a label whose
    /// word changes sweeps the new word in letter by letter on [`ease::STREAM`]; first drawn, or under reduced motion,
    /// it is whole at once.
    #[test]
    fn a_changed_word_sweeps_in_letter_by_letter_and_rests() {
        let t0 = Instant::now();
        at(t0, 0);
        let mut r = Relabel::default();
        r.set("Thinking", false);
        assert_eq!(r.sweep(), None, "a word first seen is at rest");
        r.set("Thinking", false);
        assert_eq!(r.sweep(), None, "the same word stays at rest");
        r.set("Working", false);
        assert_eq!(r.sweep(), Some(0.0), "a new word starts unseen");
        let n = 7;
        assert_eq!(sweep_alpha(0, n, 0.0), 0.0, "its first letter not yet in");
        at(t0, ease::STREAM.dur.as_millis() as u64 / 2);
        let p = r.sweep().expect("mid-way");
        assert!(p > 0.0 && p < 1.0, "{p}");
        let (first, last) = (sweep_alpha(0, n, p), sweep_alpha(n - 1, n, p));
        assert!(first > last, "the sweep runs left to right: {first} {last}");
        assert_eq!(sweep_alpha(0, n, 1.0), 1.0);
        assert_eq!(sweep_alpha(n - 1, n, 1.0), 1.0, "whole at the end");
        at(t0, ease::STREAM.dur.as_millis() as u64 + 1);
        assert_eq!(r.sweep(), None, "then it rests");
        r.set("Thinking", true);
        assert_eq!(r.sweep(), None, "reduced motion swaps at once");
        set_virtual_now(None);
    }
}
