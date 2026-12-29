//! Who has which window, and the programs of agents that run in them. What a system has to do for it is in `win` and `mac`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use crate::line::{Hear, Line, Pace, Shared, said};
use crate::sys::{self, Stage, Watch};
use crate::{Answer, Ask, End, Holder, LentId, MOST, News, Open, Room, Uuid, WindowId, motion};

/// The windows of this computer. Costs nothing while none is lent.
#[derive(Clone)]
pub struct Windows(Arc<Inner>);

pub(crate) struct Inner {
    hear: Hear,
    lent: Mutex<BTreeMap<LentId, Arc<Shared>>>,
    runs: AtomicU64,
    watch: Mutex<Option<Watch>>,
    /// Where Nova shows them.
    stages: Mutex<BTreeMap<LentId, Stage>>,
    pub letters: OnceLock<&'static [u8]>,
}

impl Windows {
    pub fn new(hear: impl Fn(LentId, News) + Send + Sync + 'static) -> Self {
        Self(Arc::new(Inner {
            hear: Arc::new(hear),
            lent: Mutex::default(),
            runs: AtomicU64::new(1),
            watch: Mutex::default(),
            stages: Mutex::default(),
            letters: OnceLock::new(),
        }))
    }

    /// The font of what stands at a lent window. Without it that has the letters of Windows.
    pub fn letters(&self, font: &'static [u8]) {
        let _ = self.0.letters.set(font);
    }

    /// While somebody watches the talk of its agent, `News::Before` comes after what it does there.
    pub fn follow(&self, id: LentId, on: bool) {
        self.0.lent().get(&id).iter().for_each(|it| it.followed.store(on, std::sync::atomic::Ordering::Relaxed));
    }

    /// As when the person wants no motion. For all windows.
    pub fn still(&self, on: bool) {
        motion::still(on);
    }

    /// What is open now, the front one first. Only for the person's own eyes.
    pub fn open(&self) -> Vec<Open> {
        sys::open()
    }

    /// It alone, for a message of the person: PNG, with every password black. It takes a moment.
    pub fn picture(&self, window: WindowId) -> Result<Vec<u8>, String> {
        let shared = Arc::new(Shared::new(LentId(Uuid::now_v7()), window, self.0.hear.clone()));
        sys::picture(Line { shared, run: 0 })
    }

    /// The words for the person say why it could not be.
    pub fn lend(&self, window: WindowId) -> Result<LentId, String> {
        // First, so nobody gives a window back for one that is closed.
        sys::lends(window)?;
        let id = LentId(Uuid::now_v7());
        {
            let mut lent = self.0.lent();
            if lent.values().any(|l| l.window == window) {
                return Err("This window is lent already.".into());
            }
            if lent.len() >= MOST {
                return Err(format!("{MOST} windows are lent already. Take one back first."));
            }
            lent.insert(id, Arc::new(Shared::new(id, window, self.0.hear.clone())));
        }
        self.0.look_again();
        Ok(id)
    }

    /// What goes to other people from this one, or is gone for good, waits three seconds for the person to stop it.
    pub fn warns(&self, id: LentId) {
        self.0.get(id).iter().for_each(|shared| shared.board().warns = true);
    }

    /// Does what an agent wants. `done` is called once, on any thread.
    pub fn ask(&self, id: LentId, ask: Ask, done: impl FnOnce(Answer) + Send + 'static) {
        let _ = self.ask_run(id, ask, done);
    }

    /// The run to cancel, or None when the request was refused.
    pub fn ask_run(&self, id: LentId, ask: Ask, done: impl FnOnce(Answer) + Send + 'static) -> Option<u64> {
        let no = |end, text: &str| Answer { end, text: text.into(), pictures: vec![], seen: None };
        let Some(shared) = self.0.get(id) else {
            done(no(End::Gone, "This window is not lent any more."));
            return None;
        };
        if sys::is_locked() {
            done(no(End::Locked, said(End::Locked)));
            return None;
        }
        if let Err(why) = sys::may_work() {
            done(no(End::Failed, why));
            return None;
        }
        let run = self.0.runs.fetch_add(1, Ordering::Relaxed);
        let before = {
            let mut board = shared.board();
            if board.holder == Holder::Person {
                drop(board);
                done(no(End::Taken, "The person has the window now. Wait until they give it back."));
                return None;
            }
            if board.run != 0 {
                drop(board);
                done(no(End::Failed, "A program is still running in this window."));
                return None;
            }
            (board.run, board.until) = (run, Some(Instant::now() + ask.limit));
            board.done = Some(Box::new(done));
            (board.mouse, board.seen, board.did) = (None, None, Default::default());
            board.pace = if motion::moves() { Pace::begins() } else { Pace::default() };
            board.lines.clear();
            board.pictures.clear();
            std::mem::replace(&mut board.holder, Holder::Agent(ask.by))
        };
        if before != Holder::Agent(ask.by) {
            shared.tell(News::Held(Holder::Agent(ask.by)));
        }
        self.0.look_again();
        let inner = self.0.clone();
        std::thread::spawn(move || {
            if !inner.hears() {
                let words = "Nothing was done: Nova could not hear when the person wants the window back.";
                shared.finish(run, End::Failed, words);
                return;
            }
            sys::works(Line { shared, run }, &ask.want);
        });
        Some(run)
    }

    pub fn holder(&self, id: LentId) -> Option<Holder> {
        Some(self.0.get(id)?.board().holder)
    }

    /// The person takes the window. What runs in it ends, and nothing it still wants is done.
    pub fn take(&self, id: LentId) {
        self.0.hold(id, Holder::Person, End::Taken);
    }

    /// The person is done, or its agent is.
    pub fn give_back(&self, id: LentId) {
        self.0.hold(id, Holder::Nobody, End::Cut);
    }

    /// Ends what runs in it, and nothing else.
    pub fn cut(&self, id: LentId) {
        if let Some(shared) = self.0.get(id) {
            let run = shared.board().run;
            shared.finish(run, End::Cut, said(End::Cut));
        }
    }

    /// A reply may still be on its way after another run has begun.
    pub fn cut_run(&self, id: LentId, run: u64) {
        if let Some(shared) = self.0.get(id) {
            shared.finish(run, End::Cut, said(End::Cut));
        }
    }

    /// The window is not lent any more.
    pub fn end(&self, id: LentId) {
        self.0.end(id, "Stopped here: the person does not lend the window any more.");
    }

    /// The person's word on using their mouse for one press.
    pub fn let_mouse(&self, id: LentId, yes: bool) {
        if let Some(shared) = self.0.get(id) {
            shared.note(|board| board.mouse = Some(yes));
        }
    }

    /// Shows it as it is right now in this window of ours, or not. `place`: where it has room there, and what one sees of
    /// that, in real pixels.
    pub fn shows(&self, id: LentId, into: usize, place: Option<(Room, Room)>) {
        let Some(shared) = self.0.get(id) else { return };
        let mut stages = self.0.stages();
        let stage = stages.entry(id).or_insert_with(|| Stage::new(shared.window, into));
        stage.goes(place);
    }
}

impl Inner {
    fn lent(&self) -> MutexGuard<'_, BTreeMap<LentId, Arc<Shared>>> {
        self.lent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn stages(&self) -> MutexGuard<'_, BTreeMap<LentId, Stage>> {
        self.stages.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, id: LentId) -> Option<Arc<Shared>> {
        self.lent().get(&id).cloned()
    }

    pub fn all(&self) -> Vec<Arc<Shared>> {
        self.lent().values().cloned().collect()
    }

    /// Now and then: what runs too long ends, and a window that is closed is lent no more.
    pub fn beats(self: &Arc<Self>, is_there: impl Fn(WindowId) -> bool) {
        for shared in self.all() {
            shared.beats();
            if !is_there(shared.window) {
                self.end(shared.id, said(End::Gone));
            }
        }
    }

    /// Then nobody could see what an agent does, or stop it.
    pub fn locks(&self) {
        let agents = |shared: &Arc<Shared>| matches!(shared.board().holder, Holder::Agent(_));
        self.all().iter().filter(|it| agents(it)).for_each(|it| _ = it.hold(Holder::Nobody, End::Locked));
    }

    fn hold(self: &Arc<Self>, id: LentId, holder: Holder, end: End) {
        if let Some(shared) = self.get(id) {
            shared.hold(holder, end);
            self.look_again();
        }
    }

    pub fn end(self: &Arc<Self>, id: LentId, why: &str) {
        let shared = self.lent().remove(&id);
        self.stages().remove(&id);
        if let Some(shared) = shared {
            let run = shared.board().run;
            shared.finish(run, End::Gone, why);
            shared.tell(News::Gone(why.into()));
            self.look_again();
        }
    }

    /// Tells the thread that watches what has changed. It is there only while something is lent.
    fn look_again(self: &Arc<Self>) {
        let mut watch = self.watch.lock().unwrap_or_else(PoisonError::into_inner);
        if self.lent().is_empty() {
            *watch = None;
        } else if watch.is_none() {
            *watch = Watch::start(Arc::downgrade(self));
        }
        if let Some(watch) = &*watch {
            watch.look_again();
        }
    }

    /// Whether a press of the person would be heard now.
    fn hears(&self) -> bool {
        let ear = self.watch.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(Watch::ear);
        ear.is_some_and(|ear| ear.hears())
    }
}
