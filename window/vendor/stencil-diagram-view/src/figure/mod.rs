//! SVG figures: the SVG documents an assistant writes in ```` ```svg ````
//! fences, drawn in place of their source (kit markdown's `figure.sfig`).
//!
//! A figure's source is turned into retained vector geometry in a job of the
//! user pool (parsing lays text out as outlines, too slow for a frame: in the
//! page fonts, characters they lack such as Chinese in the faces the text
//! stack falls back to). The element's painter draws that geometry over its
//! content box while the surrounding markdown streams. Once the view settles,
//! the drawing stays visible until its cached raster is ready.
//!
//! - Colors: the figure's `var(--token)` and `currentColor` take the theme
//!   palette the element's style holds in `--fig-<token>` ([`TOKENS`]); the
//!   palette is part of a drawing's identity, so a theme switch draws the
//!   figure again in its new colors.
//! - Streaming: a fence still being written draws [`repair`]ed partial sources,
//!   at most one in preparation per figure, the newest source replacing any
//!   queued one, and no more often than every [`STREAM_MS`]; the last drawing
//!   stays until the next lands, and one that does not parse is skipped. Its
//!   box comes from the root tag ([`root_size`]), complete before any content,
//!   so the layout holds still. The shapes each drawing adds are drawn on one
//!   after another at the stream's pace ([`pen`]); a figure first seen finished
//!   shows whole at once.
//! - A figure's state outlives the DOM rebuilt on each append: it is kept per
//!   markdown view root and fence position.
//! - No answer leaves a figure blank for good: a drawing still in preparation
//!   after [`LOST_MS`] is asked for again, and a failed drawing cached by
//!   another figure, or before the figure's last build, is asked for once more
//!   ([`request`]).
//!
//! [`settle_figures`] waits for pending drawings (offscreen captures).
//! wasm32 has no threads: there a drawing is prepared when the painter
//! collects it, one frame after the request.

mod pen;
mod source;

#[cfg(native)]
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::{
	cell::RefCell,
	collections::VecDeque,
	hash::{Hash, Hasher},
	rc::Rc,
	sync::{Arc, LazyLock},
};

use stencil_color::Rgba8;
use stencil_diagram::Fonts;
use stencil_hash::{HashMap, HashSet};
use stencil_math::Size;
use stencil_media::{Drawing, Error as SvgError, Look, Svg, WriteOptions};
#[cfg(native)]
use stencil_thread::Qos;
use stencil_ui::{ComputedStyle, Document, NodeId, PaintCx, Painted, VarColor, picture::Picture};

use self::pen::Pen;
pub use self::source::{Palette, TOKENS, label, repair, root_size, size};

/// Least time between two drawings of a figure still being written, in ms.
pub const STREAM_MS: f64 = 200.0;

/// Longest a drawing stays in preparation before its figure asks for it
/// again, in ms: a job whose answer never came would leave it blank.
const LOST_MS: f64 = 10_000.0;

/// Finished drawings kept for figures mounted again (a view scrolled back
/// into its window, a theme switched back).
const KEEP: usize = 48;

/// The page fonts ([`crate::adopt_fonts`]) every figure parse draws text
/// with, loaded by the first.
static FONTS: LazyLock<Fonts> = LazyLock::new(crate::page_fonts);

#[cfg(wasm)]
type WebFonts = std::cell::LazyCell<Fonts, Box<dyn FnOnce() -> Fonts>>;

#[cfg(wasm)]
thread_local! {
	static WEB_FONTS: RefCell<(u64, Option<WebFonts>)> = const { RefCell::new((0, None)) };
}

/// The web page loads fonts after the first frame. Use its current
/// registrations and ask its loader about characters unique to a figure.
#[cfg(wasm)]
pub fn set_web_fonts(
	fonts: &stencil_ui::text::FontSystem,
	missing: impl FnMut(char) + Send + 'static,
) {
	let registrations = fonts.registrations();
	WEB_FONTS.with_borrow_mut(|(generation, current)| {
		*current = Some(WebFonts::new(Box::new(move || {
			let mut fonts = registrations.font_system();
			fonts.on_missing(missing);
			Fonts::from_svg_system(fonts)
		})));
		*generation += 1;
	});
}

fn drawing_key(source: u64, palette: Palette) -> u64 {
	#[cfg(wasm)]
	let source = (source, WEB_FONTS.with_borrow(|fonts| fonts.0));
	hash((source, palette))
}

/// Parses a figure with inherited palette properties and the page's fonts.
/// The default image resolver only reads images embedded in `data:` URLs.
fn parse(svg: &str, palette: &Palette) -> Result<Svg, SvgError> {
	#[cfg(native)]
	let mut options = FONTS.options();
	#[cfg(wasm)]
	let mut options =
		WEB_FONTS.with_borrow(|fonts| fonts.1.as_deref().unwrap_or_else(|| &FONTS).options());
	options.properties = palette.properties();
	Svg::parse_with(source::normalize(svg).as_bytes(), options)
}

/// The palette an element's style holds in `--fig-<token>` ([`TOKENS`]):
/// what figures and surface SVG images draw their tokens in.
#[derive(Default)]
pub struct PaletteVars {
	/// `--fig-<token>` as last read.
	colors:  [VarColor; TOKENS.len()],
	/// The palette they make; `None` until first read.
	palette: Option<Palette>,
}

impl PaletteVars {
	/// The palette `style` holds, read again only when a token changed;
	/// tokens it does not set take its text color, else black.
	pub fn read(&mut self, style: &ComputedStyle) -> Palette {
		let mut changed = false;
		for (color, &name) in self.colors.iter_mut().zip(&source::FIG_PROPERTIES) {
			changed |= color.sync(style, name);
		}
		match self.palette {
			Some(palette) if !changed => palette,
			_ => {
				let fg = self.colors[0]
					.color()
					.map_or(Rgba8([0, 0, 0, 255]), |c| c.to_rgba8());
				let palette = Palette(std::array::from_fn(|at| {
					self.colors[at].color().map_or(fg, |c| c.to_rgba8())
				}));
				self.palette = Some(palette);
				palette
			},
		}
	}

	/// The palette last [`read`](Self::read); `None` before the first read.
	pub const fn last(&self) -> Option<Palette> {
		self.palette
	}
}

/// A closed SVG can still be remounted on every append to its enclosing
/// markdown block.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
	/// The fence is still arriving. Repair and reveal the partial source.
	Open,
	/// The source is complete, but the surrounding block is streaming.
	Closed,
	/// The block is stable enough to cache the drawing on its DOM node.
	Settled,
}

/// One figure's state, shared by its painter and kept across rebuilds.
pub struct State {
	/// The fence text it was last built from.
	text:   String,
	/// What to draw (the repaired partial or the whole source) and its
	/// hash; `None` until the root tag is complete.
	source: Option<(u64, Arc<str>)>,
	phase:  Phase,
	/// The `figure` element drawing it.
	fig:    Option<NodeId>,
	/// The palette its element holds.
	vars:   PaletteVars,
	/// The drawing shown and its key.
	shown:  Option<(u64, Arc<Drawing>)>,
	/// How far the shown drawing is drawn on, once a build was partial;
	/// `None` draws it whole.
	pen:    Option<Pen>,
	/// When its fence text last changed (document ms).
	built:  f64,
	/// When it last painted, and the latest paint before that time (a
	/// capture paints twice at one time, around waiting for drawings).
	paints: [f64; 2],
	/// The drawing in preparation: its key, and whether it is a partial's
	/// (not kept once shown).
	flying: Option<(u64, bool)>,
	/// When the last drawing was requested (document ms).
	sent:   f64,
	/// The key this figure last asked for since its last build: a failure
	/// cached for it is final only then.
	tried:  Option<u64>,
}

impl State {
	/// Shows `drawing`, of key `key`, landed by document time `now`: a
	/// streamed figure draws on the shapes it adds ([`Pen::arrive`]) from
	/// when a paint could first have shown them, its paint before `now` or
	/// its text's last change if later. A headless capture paints only when
	/// it shoots, then waits for the drawing: its shapes have been drawing
	/// on since their text came.
	fn show(&mut self, key: u64, drawing: Arc<Drawing>, now: f64) {
		if let Some(pen) = &mut self.pen {
			pen.arrive(drawing.shapes(), self.built.max(self.paints[1]).min(now));
		}
		self.shown = Some((key, drawing));
	}
}

/// A request for the worker.
struct Job {
	/// The drawing's key.
	key:     u64,
	/// The source to draw.
	source:  Arc<str>,
	/// The palette to theme it with.
	palette: Palette,
}

/// A finished job.
struct Done {
	/// The job's key.
	key:     u64,
	/// The drawing; `None` when the source did not parse.
	drawing: Option<Arc<Drawing>>,
}

/// Runs a job.
fn run(job: Job) -> Done {
	let _span = tracing::trace_span!("figure_prepare", bytes = job.source.len()).entered();
	let drawing = parse(&job.source, &job.palette)
		.inspect_err(
			|e| tracing::debug!(error = %e, bytes = job.source.len(), "a figure does not parse"),
		)
		.ok()
		.map(|svg| Arc::clone(svg.drawing()));
	Done { key: job.key, drawing }
}

/// Runs jobs in the user pool (the figure on screen waits for its drawing).
#[cfg(native)]
struct Worker {
	/// Cloned into each job to report back.
	finished: flume::Sender<Done>,
	/// Finished jobs.
	done:     flume::Receiver<Done>,
}

#[cfg(native)]
impl Worker {
	/// No job yet.
	fn new() -> Self {
		let (finished, done) = flume::unbounded();
		Self { finished, done }
	}

	/// Starts `job` in the pool; always `true` (the wasm32 queue's
	/// signature).
	#[expect(clippy::needless_pass_by_ref_mut, reason = "same signature as the wasm32 queue")]
	fn send(&mut self, job: Job) -> bool {
		let finished = self.finished.clone();
		stencil_thread::pool(Qos::User).spawn(move || {
			let key = job.key;
			// A job that panics still reports, as a source that did not
			// parse, so nothing waits for it forever.
			let done =
				catch_unwind(AssertUnwindSafe(|| run(job))).unwrap_or(Done { key, drawing: None });
			let _ = finished.send(done);
		});
		true
	}

	/// The next finished job, waiting for one with `block`.
	#[expect(clippy::needless_pass_by_ref_mut, reason = "same signature as the wasm32 queue")]
	fn recv(&mut self, block: bool) -> Option<Done> {
		if block {
			self.done.recv().ok()
		} else {
			self.done.try_recv().ok()
		}
	}
}

/// Jobs run on the UI thread when collected (wasm32 has no threads).
#[cfg(wasm)]
struct Worker {
	/// Jobs not run yet.
	queued: VecDeque<Job>,
}

#[cfg(wasm)]
impl Worker {
	/// An empty queue.
	const fn new() -> Self {
		Self { queued: VecDeque::new() }
	}

	/// Queues `job`.
	fn send(&mut self, job: Job) -> bool {
		self.queued.push_back(job);
		true
	}

	/// Runs the next queued job.
	fn recv(&mut self, _block: bool) -> Option<Done> {
		let job = self.queued.pop_front()?;
		Some(run(job))
	}
}

/// The figures of this (UI) thread.
struct Figures {
	/// Prepares drawings.
	worker:  Worker,
	/// Keys sent and not received yet.
	pending: HashSet<u64>,
	/// Finished drawings by key, `None` for a source that did not parse.
	done:    HashMap<u64, Option<Arc<Drawing>>>,
	/// Keys of [`Self::done`], oldest first.
	order:   VecDeque<u64>,
	/// Figure states by (markdown root, fence position).
	states:  HashMap<(NodeId, usize), Rc<RefCell<State>>>,
	/// A finished source as drawn, by hash: the source to draw (its own
	/// text, or its [`repair`]ed form) with its intrinsic size; `None` for
	/// a source that parses neither way.
	checked: HashMap<u64, Option<(Arc<str>, Size)>>,
}

thread_local! {
	static FIGURES: RefCell<Figures> = RefCell::new(Figures::new());
}

impl Figures {
	/// Nothing asked for yet.
	fn new() -> Self {
		Self {
			worker:  Worker::new(),
			pending: HashSet::default(),
			done:    HashMap::default(),
			order:   VecDeque::new(),
			states:  HashMap::default(),
			checked: HashMap::default(),
		}
	}

	/// Takes finished drawings; with `block`, waits for every pending one.
	/// Returns whether any arrived.
	fn receive(&mut self, block: bool) -> bool {
		let mut any = false;
		loop {
			let waiting = block && !self.pending.is_empty();
			let Some(done) = self.worker.recv(waiting) else {
				if waiting {
					// The worker is gone: nothing pending will arrive.
					self.pending.clear();
				}
				return any;
			};
			self.pending.remove(&done.key);
			self.done.insert(done.key, done.drawing);
			self.order.push_back(done.key);
			while self.order.len() > KEEP {
				if let Some(old) = self.order.pop_front() {
					self.done.remove(&old);
				}
			}
			any = true;
		}
	}

	/// [`settle_figures`]: waits for every drawing asked for and draws each
	/// figure's shapes whole; whether any landed or any pen was drawing.
	fn settle(&mut self) -> bool {
		let landed = self.receive(true);
		let mut drew = false;
		for state in self.states.values() {
			if let Some(pen) = state.borrow_mut().pen.as_mut() {
				drew |= pen.finish();
			}
		}
		landed || drew
	}

	/// Asks the worker for drawing `key`; `false` when it is gone.
	fn send(&mut self, key: u64, source: Arc<str>, palette: Palette) -> bool {
		if !self.pending.insert(key) {
			return true;
		}
		let sent = self.worker.send(Job { key, source, palette });
		if !sent {
			self.pending.remove(&key);
		}
		sent
	}

	/// Drops finished drawing `key`: a partial's once shown (never asked
	/// again), or a failure to ask for again.
	fn forget(&mut self, key: u64) {
		self.done.remove(&key);
		self.order.retain(|k| *k != key);
	}
}

/// Blocks until every figure drawing requested so far is prepared, and draws
/// every figure's shapes whole (its pen done).
///
/// A capture shows each figure as it settles, whatever frames painted it
/// before (a headless settle paints as a window does, so a pen can be
/// mid-shape, though a capture's time stands still). Returns whether any
/// drawing was pending or any pen still drawing: painting again then shows
/// them (hosts call this before capturing a frame so every figure is in it,
/// whole).
pub fn settle_figures() -> bool {
	FIGURES.with_borrow_mut(Figures::settle)
}

/// Hash of `value` (figure keys).
pub(crate) fn hash(value: impl Hash) -> u64 {
	let mut hasher = stencil_hash::hasher();
	value.hash(&mut hasher);
	hasher.finish()
}

/// What a fence draws as.
pub enum Fence {
	/// A figure of intrinsic size `size` (CSS px); `None` until a streamed
	/// root tag is complete.
	Figure {
		/// The figure's state, for [`attach`].
		state: Rc<RefCell<State>>,
		/// Its intrinsic size.
		size:  Option<Size>,
	},
	/// Its source, as code: a finished source that does not parse, even
	/// [`repair`]ed.
	Code,
}

/// Finished fence `text` as drawn: its own text when it parses, else its
/// [`repair`]ed form when that parses (an end tag left stray, content left
/// open), `None` when neither does (it shows as its code).
fn finished(text: &str) -> Option<(Arc<str>, Size)> {
	if let Some(size) = size(text) {
		return Some((Arc::from(text), size));
	}
	let repaired = repair(text)?;
	let size = size(&repaired)?;
	Some((Arc::from(repaired), size))
}

/// The drawing for fence `text` at position `at` of the markdown view rooted at
/// `root`.
///
/// A finished source is checked (parsed) here, once per source: its own
/// text when it parses, else its [`repair`]ed form when that parses
/// ([`finished`]), and its code when neither does.
pub fn fence(doc: &Document, root: NodeId, at: usize, text: &str, phase: Phase) -> Fence {
	crate::adopt_fonts(&doc.fonts);
	let partial = phase == Phase::Open;
	let (source, size) = if partial {
		let repaired = repair(text);
		let size = repaired.as_deref().and_then(root_size);
		(repaired.map(Arc::from), size)
	} else {
		let key = hash(text);
		let Some((source, size)) = FIGURES.with_borrow_mut(|f| {
			f.checked
				.entry(key)
				.or_insert_with(|| finished(text))
				.clone()
		}) else {
			return Fence::Code;
		};
		(Some(source), Some(size))
	};

	let source = source.map(|s: Arc<str>| (hash(&*s), s));
	let state = FIGURES.with_borrow_mut(|f| {
		f.states.retain(|(r, _), _| doc.contains(*r));
		let state = f
			.states
			.entry((root, at))
			.or_insert_with(|| Rc::new(RefCell::new(fresh())));
		// Another figure took this place (the source was replaced, not
		// appended to): nothing of the old one stands in.
		if !text.starts_with(state.borrow().text.as_str()) {
			*state = Rc::new(RefCell::new(fresh()));
		}
		Rc::clone(state)
	});
	{
		let mut st = state.borrow_mut();
		if st.text != text {
			st.built = doc.now;
		}
		text.clone_into(&mut st.text);
		st.source = source;
		st.phase = phase;
		if partial && st.pen.is_none() {
			st.pen = Some(Pen::new());
		}
		// Each build asks once more for a drawing that failed.
		st.tried = None;
	}
	Fence::Figure { state, size }
}

/// Records `fig` as the `figure` element now drawing `state`.
pub fn bind(state: &RefCell<State>, fig: NodeId) {
	state.borrow_mut().fig = Some(fig);
}

/// A state with nothing drawn.
fn fresh() -> State {
	State {
		text:   String::new(),
		source: None,
		phase:  Phase::Settled,
		fig:    None,
		vars:   PaletteVars::default(),
		shown:  None,
		pen:    None,
		built:  f64::NEG_INFINITY,
		paints: [f64::NEG_INFINITY; 2],
		flying: None,
		sent:   f64::NEG_INFINITY,
		tried:  None,
	}
}

/// Makes `svg` draw the figure of `state`, `size` CSS px large.
pub fn attach(doc: &mut Document, svg: NodeId, state: Rc<RefCell<State>>, size: Size) {
	doc.set_intrinsic(svg, Some(size));
	doc.set_painted(svg, FigurePaint(state));
}

/// Installs a complete, instance-owned display list. Like markdown figures it
/// resolves theme palette variables at paint and prepares geometry off the UI
/// thread; the owner need not create a streaming markdown fence or manage a
/// figure cache key.
pub fn attach_source(doc: &mut Document, node: NodeId, source: &str) -> Result<(), &'static str> {
	let size = size(source).ok_or("invalid SVG display list")?;
	crate::adopt_fonts(&doc.fonts);
	let mut state = fresh();
	state.text = source.to_owned();
	state.source = Some((hash(source), Arc::from(source)));
	state.fig = Some(node);
	state.built = doc.now;
	attach(doc, node, Rc::new(RefCell::new(state)), size);
	Ok(())
}

/// A figure element's content: its [`State`], shared with the figure map
/// that keeps it across rebuilds. Drawn over the content box, so the
/// default ink holds.
struct FigurePaint(Rc<RefCell<State>>);

impl Painted for FigurePaint {
	/// Requests the drawing of the current source and palette ([`request`])
	/// and draws the last one prepared over the content box, as far as its
	/// pen has drawn it.
	fn paint(&mut self, cx: &mut PaintCx<'_>) {
		let mut st = self.0.borrow_mut();
		if cx.now > st.paints[0] {
			st.paints = [cx.now, st.paints[0]];
		}
		let palette = st.vars.read(cx.style);
		let due = FIGURES.with_borrow_mut(|f| {
			f.receive(false);
			request(&mut st, f, palette, cx.now)
		});
		if let Some(due) = due {
			cx.request_frame_at(due);
		}
		let State { shown, pen, flying, phase, .. } = &mut *st;
		let reveal = pen.as_mut().and_then(|pen| pen.at(cx.now));
		if flying.is_some() || reveal.is_some() {
			cx.request_frame();
		}
		if let Some((_, drawing)) = shown {
			let look = Look { current: palette.fg().into(), ..Look::default() };
			let rect = cx.content.raw();
			if let Some(reveal) = reveal {
				drawing.draw_revealed(cx.scene, rect, &look, reveal);
			} else if *phase != Phase::Settled
				|| flying.is_some()
				|| !cx.zoom_svg(drawing, look.current, rect, rect)
			{
				// A raster belongs to one node. Keep the vectors through remounts
				// and the first paint of the final node, before its overview lands.
				drawing.draw(cx.scene, rect, &look);
			}
		}
	}
}

/// Brings figure `st`'s drawing up to date with `palette` at document time
/// `now`: takes the drawing in preparation once it landed, gives up on one
/// in preparation past [`LOST_MS`], shows the current source's when it is
/// ready and else asks for it (no more often than every [`STREAM_MS`] while
/// streaming). A failed drawing stays failed only once `st` asked for it
/// itself since its last build. Returns when to ask again, while
/// throttled.
fn request(st: &mut State, f: &mut Figures, palette: Palette, now: f64) -> Option<f64> {
	if let Some((key, partial)) = st.flying {
		match f.done.get(&key).cloned() {
			Some(drawing) => {
				st.flying = None;
				if let Some(drawing) = drawing {
					st.show(key, drawing, now);
				}
				if partial {
					f.forget(key);
				}
			},
			None if !f.pending.contains(&key) => st.flying = None,
			None if now - st.sent > LOST_MS => {
				f.pending.remove(&key);
				st.flying = None;
			},
			None => {},
		}
	}
	let (hash_of, source) = st.source.clone()?;
	let key = drawing_key(hash_of, palette);
	if st.flying.is_some() || st.shown.as_ref().is_some_and(|(k, _)| *k == key) {
		return None;
	}
	match f.done.get(&key).cloned() {
		Some(Some(drawing)) => {
			st.show(key, drawing, now);
			return None;
		},
		// It does not parse: the last drawing stays.
		Some(None) if st.tried == Some(key) => return None,
		Some(None) => f.forget(key),
		None => {},
	}
	let partial = st.phase == Phase::Open;
	let due = if partial && st.shown.is_some() {
		st.sent + STREAM_MS
	} else {
		now
	};
	if now < due {
		return Some(due);
	}
	if f.send(key, source, palette) {
		st.flying = Some((key, partial));
		st.sent = now;
		st.tried = Some(key);
	}
	None
}

/// The source of the figure element `el` is in (the whole fence as
/// written, finished or not), or `None` when it is in none.
pub fn source_at(doc: &Document, el: NodeId) -> Option<String> {
	FIGURES.with_borrow(|f| {
		doc.inclusive_ancestors(el).find_map(|n| {
			f.states
				.values()
				.find(|s| s.borrow().fig == Some(n))
				.map(|s| s.borrow().text.clone())
		})
	})
}

/// The palette the figure element `el` is in draws with (its
/// `--fig-<token>` properties); `None` when it is in no figure.
pub fn palette_at(doc: &Document, el: NodeId) -> Option<Palette> {
	FIGURES.with_borrow(|f| {
		doc.inclusive_ancestors(el).find_map(|n| {
			f.states
				.values()
				.find(|s| s.borrow().fig == Some(n))
				.and_then(|s| s.borrow().vars.last())
		})
	})
}

/// Figure `source` (repaired when unfinished) parsed for `palette` on this
/// thread; `None` when it does not parse.
fn standalone(source: &str, palette: &Palette) -> Option<Svg> {
	let repaired = repair(source);
	parse(repaired.as_deref().unwrap_or(source), palette).ok()
}

/// Figure `source` drawn for `palette` as a standalone SVG over opaque
/// `background` (the lightbox's copy).
///
/// Text is outlines in the page fonts, so it draws as the figure does
/// anywhere. `None` when it does not parse.
pub fn to_svg(source: &str, palette: &Palette, background: Rgba8) -> Option<String> {
	Some(standalone(source, palette)?.to_svg_string(&WriteOptions {
		background: Some(background),
		current_color: Some(palette.fg().rgb()),
		..WriteOptions::default()
	}))
}

/// Figure `source` for `palette` as a picture that stands on its own (Copy
/// Image), or `None` when it does not parse.
///
/// `scale` device px per CSS px (capped at 16 Mpx) over `background`;
/// parsed on this thread, drawn by [`stencil_ui::Document::picture_for`].
pub fn picture(source: &str, palette: &Palette, scale: f32, background: Rgba8) -> Option<Picture> {
	let picture = Picture::for_copy(standalone(source, palette)?, scale)?;
	Some(Picture { background: Some(background), current_color: palette.fg().rgb(), ..picture })
}
