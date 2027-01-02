//! Small signs that Windows plays over the picture of our window, as `mac/plays.rs` does it on a Mac. Nova draws nothing
//! while they go on.
//!
//! They hang in a tree of the system (DirectComposition) that lies over all of the window. What the kit draws hangs in
//! another one below. A sign is a film: all its pictures beside each other behind a window as wide as one of them, and each
//! step moves the film on by one. Letters with a light in them are put together by the system out of two parts of one
//! picture, for that knows no other way to cut one thing out by another.

use std::cell::{Cell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use windows::Win32::Foundation::{E_INVALIDARG, HWND, POINT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_2DAFFINETRANSFORM_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_BORDER_MODE_HARD,
    D2D1_COMPOSITE_MODE_SOURCE_IN,
};
use windows::Win32::Graphics::Direct3D11::{D3D11_BOX, D3D11_TEXTURE2D_DESC, ID3D11Device, ID3D11Texture2D};
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::Performance::QueryPerformanceFrequency;
use windows::core::{Interface, Result};
use windows_numerics::Matrix3x2;

use crate::{Room, Still};

/// Between two parts of one picture, so that none is seen in the other.
const GAP: usize = 2;
/// So many pictures and films are kept, for the same signs come again and again.
const KEEPS: usize = 48;
/// Three refreshes of a screen with 60 a second.
const AT_MOST: Duration = Duration::from_millis(50);
/// Into so many parts a way is cut that begins slowly, goes fast and ends slowly. Then it is off by a thousandth of a dot.
const PARTS: usize = 16;

/// A try: how a title is put together.
#[cfg(test)]
static HOW: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// What lies over the picture of one window.
pub struct Over {
    device: IDCompositionDevice3,
    _target: IDCompositionTarget,
    all: IDCompositionVisual2,
    /// An empty one in there: signs lie over it, and stills of pictures that are on their way under it, the newest on top.
    between: IDCompositionVisual2,
    known: RefCell<Vec<(u64, IDCompositionSurface)>>,
    /// How often the clock of the system counts in a second.
    beats: f64,
    /// How many changes there were.
    changes: Cell<u64>,
    /// The last of them that left stills there, and up to which one they were taken away.
    stills: Cell<u64>,
    gone: Arc<AtomicU64>,
    one: One,
}

/// One sign. It is seen from `Over::changes` on, and until that takes it away.
pub struct Plays {
    over: Rc<Over>,
    clip: IDCompositionVisual2,
    at: Cell<Room>,
}

/// A sign, and where it lies.
type Hangs = (IDCompositionVisual2, Room);

/// Those that change hands with one picture, for the threads that do it, one after the other.
struct Given {
    device: IDCompositionDevice3,
    all: IDCompositionVisual2,
    between: IDCompositionVisual2,
    come: Vec<Hangs>,
    go: Vec<Hangs>,
    /// Those that go, and that the picture has elsewhere.
    moved: Vec<IDCompositionVisual2>,
    /// Which change it is.
    n: u64,
    gone: Arc<AtomicU64>,
    one: One,
}
// SAFETY: this part of the system can be used from any thread, and `one` lets no two do so at once.
unsafe impl Send for Given {}
// SAFETY: as above.
unsafe impl Sync for Given {}

/// What goes once the picture of its change is on the screen.
type Leaves = Vec<(u64, IDCompositionVisual2)>;
/// Held by who makes signs, and by who shows them or takes them away.
type One = Arc<Mutex<Leaves>>;

/// What is done with a picture right before it goes out.
pub type With = Box<dyn FnOnce(&ID3D11Texture2D) + Send>;
/// What is done right behind it. It is told whether no other change went out with that picture before this one.
pub type Behind = Box<dyn FnOnce(bool) + Send>;
/// What is done once it is on the screen.
pub type Does = Box<dyn FnOnce() + Send>;

/// Until the system has what was told to it. The picture that goes out behind that can be on the screen a refresh before it, and
/// then one sees no sign where one comes and two where one goes. With its screen off the system takes nothing, and who shows the
/// pictures has to go on.
fn until_seen(given: Arc<Given>) {
    let (says, hears) = mpsc::channel();
    let waits = move || {
        // SAFETY: only waits.
        let _ = unsafe { given.device.WaitForCommitCompletion() };
        // Nobody may listen any more.
        let _ = says.send(());
    };
    if std::thread::Builder::new().name("nova-seen".into()).spawn(waits).is_ok() {
        let _ = hears.recv_timeout(AT_MOST);
    }
}

impl Over {
    /// `window`: one of ours. `gpu`: what draws it. None where the system cannot do it.
    pub fn new(window: isize, gpu: &ID3D11Device) -> Option<Rc<Self>> {
        let made = || -> Result<Self> {
            let mut beats = 0;
            // SAFETY: fresh objects for a live window of ours, and a number to write to.
            unsafe {
                QueryPerformanceFrequency(&mut beats)?;
                // It gives the other one only through this one.
                let desk: IDCompositionDesktopDevice = DCompositionCreateDevice3(&gpu.cast::<IDXGIDevice>()?)?;
                let device: IDCompositionDevice3 = desk.cast()?;
                let target = desk.CreateTargetForHwnd(HWND(window as *mut _), true)?;
                let (all, between) = (device.CreateVisual()?, device.CreateVisual()?);
                all.AddVisual(&between, true, None)?;
                target.SetRoot(&all)?;
                device.Commit()?;
                Ok(Self {
                    device,
                    _target: target,
                    all,
                    between,
                    known: RefCell::default(),
                    beats: beats as f64,
                    changes: Cell::default(),
                    stills: Cell::default(),
                    gone: Arc::default(),
                    one: One::default(),
                })
            }
        };
        let over = Rc::new(made().ok()?);
        // Before the first sign goes over it is known that each kind works.
        let dot = Still { wide: 1, high: 1, dots: vec![0; 4] };
        let place = Room { left: 0, top: 0, right: 1, bottom: 1 };
        let tries = Plays::new(&over)?;
        tries.shines(&dot, [0.0, 0.0, 0.0, 1.0], &dot, place, [0.0, 1.0], 0.0, 1.0).then_some(over)
    }

    /// What has to be done with the next picture of the window: before it goes out, right behind it, and once it is on the screen.
    /// That picture has none any more of those that come, and has those again that go. The system takes it up a refresh or some
    /// later than what is told to it here, or earlier, and nobody knows which. So until then each of these places shows a still of
    /// what the picture has there: under a sign that comes, and in place of one that goes. `waits`: until they are seen
    /// (`until_seen`). A hand at work would feel that.
    ///
    /// Those that `moved` go too, and the picture has them elsewhere, for their list goes on. They get no still: it would lie over
    /// the pictures behind this one. They go right behind it, and for a refresh they may be there twice.
    pub fn changes(
        &self,
        come: &[&Plays],
        go: Vec<Plays>,
        moved: Vec<Plays>,
        waits: bool,
    ) -> (Option<With>, Option<Behind>, Option<Does>) {
        let stills = !come.is_empty() || !go.is_empty();
        // What lies there for the picture before goes behind this one. A change that went out with that picture took nothing away,
        // so this is asked of what is gone and not of how many changes there were.
        if !stills && moved.is_empty() && self.gone.load(Relaxed) >= self.stills.get() {
            return (None, None, None);
        }
        self.changes.update(|it| it + 1);
        if stills {
            self.stills.set(self.changes.get());
        }
        let hangs = |it: &Plays| (it.clip.clone(), it.at.get());
        let given = Arc::new(Given {
            device: self.device.clone(),
            all: self.all.clone(),
            between: self.between.clone(),
            come: come.iter().map(|it| hangs(it)).collect(),
            go: go.iter().map(hangs).collect(),
            moved: moved.iter().map(|it| it.clip.clone()).collect(),
            n: self.changes.get(),
            gone: self.gone.clone(),
            one: self.one.clone(),
        });
        let (then, last) = (given.clone(), given.clone());
        // When one of them fails the graphics card was lost, and then all of it is made anew.
        let before = move |picture: &ID3D11Texture2D| {
            if given.change(picture).is_ok() && waits {
                until_seen(given);
            }
        };
        // What the changes before have put there is for the picture before, or for this one when they went out with it.
        let behind = move |first: bool| {
            let _ = then.leave(if first { then.n - 1 } else { 0 }, &then.moved);
        };
        let seen = move || {
            let _ = last.leave(last.n, &[]);
        };
        (
            stills.then(|| Box::new(before) as With),
            Some(Box::new(behind) as Behind),
            stills.then(|| Box::new(seen) as Does),
        )
    }

    fn alone(&self) -> MutexGuard<'_, Leaves> {
        self.one.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// These beside each other, from the left to the right.
    fn film(&self, all: &[Still]) -> Result<IDCompositionSurface> {
        let (wide, high) = (all.first().map_or(0, |it| it.wide), all.first().map_or(0, |it| it.high));
        let whole = wide * all.len();
        let mut dots = vec![0; whole * high * 4];
        for (n, it) in all.iter().enumerate().filter(|(_, it)| (it.wide, it.high) == (wide, high)) {
            for (row, from) in it.dots.chunks_exact(wide * 4).enumerate() {
                let to = &mut dots[(row * whole + n * wide) * 4..][..wide * 4];
                for (to, from) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0) {
                    to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
                }
            }
        }
        self.surface(whole, high, &dots)
    }

    /// A picture that the system has, of these dots: blue, green, red and how much of them.
    fn surface(&self, wide: usize, high: usize, dots: &[u8]) -> Result<IDCompositionSurface> {
        let mut of = DefaultHasher::new();
        (wide, dots).hash(&mut of);
        let of = of.finish();
        let mut known = self.known.borrow_mut();
        if let Some(at) = known.iter().position(|it| it.0 == of) {
            let it = known.remove(at);
            known.insert(0, it);
            return Ok(known[0].1.clone());
        }
        // SAFETY: as many bytes as the numbers say. Each call holds the lock of the card for itself, and nothing else is drawn
        // at this moment: see `Given`.
        let surface = unsafe {
            let (w, h) = (wide as u32, high as u32);
            let surface = self.device.CreateSurface(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)?;
            let mut at = POINT::default();
            let drawn: ID3D11Texture2D = surface.BeginDraw(None, &mut at)?;
            let (left, top) = (at.x as u32, at.y as u32);
            let place = D3D11_BOX { left, top, front: 0, right: left + w, bottom: top + h, back: 1 };
            let context = drawn.GetDevice().and_then(|gpu| gpu.GetImmediateContext());
            if let Ok(context) = &context {
                context.UpdateSubresource(&drawn, 0, Some(&place), dots.as_ptr().cast(), 4 * w, 0);
            }
            surface.EndDraw()?;
            context.map(|_| surface)?
        };
        known.truncate(KEEPS - 1);
        known.insert(0, (of, surface.clone()));
        Ok(surface)
    }

    fn visual(&self, shows: Option<&IDCompositionSurface>, at: [f32; 2]) -> Result<IDCompositionVisual2> {
        // SAFETY: fresh objects of this device.
        unsafe {
            let it = self.device.CreateVisual()?;
            if let Some(shows) = shows {
                it.SetContent(shows)?;
            }
            it.SetOffsetX2(at[0])?;
            it.SetOffsetY2(at[1])?;
            Ok(it)
        }
    }

    /// What goes round and round, by the clock of the system in seconds. It counts from the round that goes on now: after days
    /// a number of them would be too coarse.
    fn round(&self, began: f64, takes: f64) -> Result<IDCompositionAnimation> {
        let now = now(self.beats);
        let began = began + ((now - began) / takes).floor() * takes;
        // SAFETY: a fresh object, and nothing but numbers.
        unsafe {
            let it = self.device.CreateAnimation()?;
            it.SetAbsoluteBeginTime((began * self.beats) as i64)?;
            Ok(it)
        }
    }
}

impl Given {
    fn change(&self, picture: &ID3D11Texture2D) -> Result<()> {
        let mut leaves = self.one.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: objects of this device.
        unsafe {
            for (sign, _) in &self.come {
                self.all.AddVisual(sign, true, &self.between)?;
            }
            for (sign, at) in &self.go {
                match self.still(picture, *at) {
                    Ok(still) => {
                        self.all.RemoveVisual(sign)?;
                        self.all.AddVisual(&still, false, &self.between)?;
                        leaves.push((self.n, still));
                    }
                    // Twice for a moment is better than not at all.
                    Err(_) => leaves.push((self.n, sign.clone())),
                }
            }
            for still in self.come.iter().filter_map(|it| self.still(picture, it.1).ok()) {
                self.all.AddVisual(&still, false, &self.between)?;
                leaves.push((self.n, still));
            }
            self.device.Commit()
        }
    }

    /// What was there for this picture goes, and for those before it: none of them can come any more. And so do these.
    fn leave(&self, picture: u64, moved: &[IDCompositionVisual2]) -> Result<()> {
        let mut leaves = self.one.lock().unwrap_or_else(PoisonError::into_inner);
        // Also when it fails: then the card was lost, and nobody is to ask for this with each picture.
        self.gone.fetch_max(picture, Relaxed);
        // SAFETY: as above.
        unsafe {
            moved.iter().try_for_each(|it| self.all.RemoveVisual(it))?;
            leaves.extract_if(.., |it| it.0 <= picture).try_for_each(|it| self.all.RemoveVisual(&it.1))?;
            self.device.Commit()
        }
    }

    /// What the picture has there. Nothing of it is clear: nobody is to see what lies under it.
    fn still(&self, picture: &ID3D11Texture2D, at: Room) -> Result<IDCompositionVisual2> {
        let mut whole = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: it only writes that.
        unsafe { picture.GetDesc(&mut whole) };
        let inside = |it: i32, most: u32| it.clamp(0, most.cast_signed()).cast_unsigned();
        let [left, right] = [at.left, at.right].map(|it| inside(it, whole.Width));
        let [top, bottom] = [at.top, at.bottom].map(|it| inside(it, whole.Height));
        if left >= right || top >= bottom || whole.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: fresh objects of this device, and a part of the picture that it has. The card does one after the other.
        unsafe {
            let (wide, high) = (right - left, bottom - top);
            let surface = self.device.CreateSurface(wide, high, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE)?;
            let its = picture.GetDevice()?;
            let mut to = POINT::default();
            let drawn: ID3D11Texture2D = surface.BeginDraw(None, &mut to)?;
            let (x, y) = (to.x.cast_unsigned(), to.y.cast_unsigned());
            let part = D3D11_BOX { left, top, front: 0, right, bottom, back: 1 };
            // Another card cannot read it.
            let card = drawn.GetDevice().ok().filter(|it| *it == its).ok_or_else(|| E_INVALIDARG.into());
            let context = card.and_then(|it| it.GetImmediateContext());
            if let Ok(context) = &context {
                context.CopySubresourceRegion(&drawn, 0, x, y, 0, picture, 0, Some(&part));
            }
            surface.EndDraw()?;
            context?;
            let still = self.device.CreateVisual()?;
            still.SetContent(&surface)?;
            still.SetOffsetX2(left as f32)?;
            still.SetOffsetY2(top as f32)?;
            Ok(still)
        }
    }
}

/// Seconds of the clock by which the system shows its pictures.
fn now(beats: f64) -> f64 {
    let mut now = 0;
    // SAFETY: it only writes that number.
    let _ = unsafe { windows::Win32::System::Performance::QueryPerformanceCounter(&mut now) };
    now as f64 / beats
}

impl Plays {
    pub fn new(over: &Rc<Over>) -> Option<Self> {
        let _one = over.alone();
        Some(Self { over: over.clone(), clip: over.visual(None, [0.0; 2]).ok()?, at: Cell::default() })
    }

    /// Whether the system can play it. So with all of these.
    pub fn turns(&self, all: &[Still], times: &[f64], at: Room, began: f64, light: f32) -> bool {
        let _one = self.over.alone();
        self.film(all, times, at, began, light).is_ok()
    }

    pub fn passes(&self, still: &Still, at: Room, began: f64, takes: f64, every: f64, light: f32) -> bool {
        let _one = self.over.alone();
        self.way(still, at, began, takes, every, light).is_ok()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn shines(
        &self,
        covers: &Still,
        calm: [f64; 4],
        lights: &Still,
        at: Room,
        way: [f64; 2],
        began: f64,
        takes: f64,
    ) -> bool {
        let _one = self.over.alone();
        self.lit(covers, calm, lights, at, way, began, takes).is_ok()
    }

    /// These one after the other, round and round. `times`: when each of them comes, in seconds, and last when the first one
    /// comes again. `at`: where, in dots of the window. `began`: when the first one was there, by the clock of the system.
    /// `light`: how much of it shows.
    fn film(&self, all: &[Still], times: &[f64], at: Room, began: f64, light: f32) -> Result<()> {
        let whole = times.last().copied().unwrap_or_default();
        if all.is_empty() || times.len() != all.len() + 1 || whole <= 0.0 {
            return Err(E_INVALIDARG.into());
        }
        let film = self.over.visual(Some(&self.over.film(all)?), [0.0; 2])?;
        let goes = self.over.round(began, whole)?;
        // SAFETY: objects of this device, and numbers.
        unsafe {
            for (n, from) in times[..all.len()].iter().enumerate() {
                goes.AddCubic(*from, -((n * all[0].wide) as f32), 0.0, 0.0, 0.0)?;
            }
            goes.AddRepeat(whole, whole)?;
            film.SetOffsetX(&goes)?;
            film.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR)?;
        }
        self.dims(&film, light)?;
        self.lies(at, &film)
    }

    /// One that goes through its place from the left to the right, slow, fast and slow again, and does so `every` so many
    /// seconds. In between nothing is seen.
    fn way(&self, still: &Still, at: Room, began: f64, takes: f64, every: f64, light: f32) -> Result<()> {
        let shows = self.over.visual(Some(&self.over.film(std::slice::from_ref(still))?), [0.0; 2])?;
        let goes = self.over.round(began, every)?;
        let (from, way) = (-(still.wide as f64), f64::from(at.wide()) + still.wide as f64);
        let long = takes / PARTS as f64;
        // SAFETY: as above.
        unsafe {
            for n in 0..PARTS {
                let [(a, up), (b, on)] = [n, n + 1].map(|n| soft(n as f64 / PARTS as f64));
                // From here to there, as fast at both ends as the way itself is there.
                let (up, on, far) = (up / PARTS as f64, on / PARTS as f64, b - a);
                let [one, two, three] = [up, 3.0 * far - 2.0 * up - on, up + on - 2.0 * far];
                goes.AddCubic(
                    n as f64 * long,
                    (from + a * way) as f32,
                    (one * way / long) as f32,
                    (two * way / long.powi(2)) as f32,
                    (three * way / long.powi(3)) as f32,
                )?;
            }
            goes.AddCubic(takes, (from + way) as f32, 0.0, 0.0, 0.0)?;
            goes.AddRepeat(every, every)?;
            shows.SetOffsetX(&goes)?;
        }
        self.dims(&shows, light)?;
        self.lies(at, &shows)
    }

    /// Words in the colour `calm`, with a light that goes over them again and again. `covers`: how much of each dot their
    /// letters cover, by its alpha. `lights`: one row of dots that goes over them, or as many as there are of the letters. It
    /// begins `from` dots beside them and goes `way` dots to the right in each round.
    #[allow(clippy::too_many_arguments)]
    fn lit(
        &self,
        covers: &Still,
        calm: [f64; 4],
        lights: &Still,
        at: Room,
        [from, way]: [f64; 2],
        began: f64,
        takes: f64,
    ) -> Result<()> {
        let (over, one) = (&self.over, std::slice::from_ref);
        let rows = if lights.high == covers.high { 1 } else { covers.high };
        let rows = Still { wide: lights.wide, high: lights.high * rows, dots: lights.dots.repeat(rows) };
        let (wide, high, under) = (at.wide() as f32, at.high() as f32, (covers.high + GAP) as f32);
        #[cfg(test)]
        let how = HOW.load(Relaxed);
        #[cfg(not(test))]
        let how = 9;
        let turned = how == 1 || how == 3;
        if how == 6 {
            let calm = [calm[2], calm[1], calm[0], 1.0].map(|it| (it * 255.0).round() as u8);
            let ground = over.visual(Some(&over.surface(1, 1, &calm)?), [0.0; 2])?;
            let light = over.visual(Some(&over.film(&[rows])?), [0.0; 2])?;
            let goes = over.round(began, takes)?;
            let around = |it: &[u8; 4]| {
                let rest = 255 - u32::from(it[3]);
                let tone = (rest * 38 + 127) / 255;
                [tone as u8, tone as u8, tone as u8, rest as u8]
            };
            let dots = covers.dots.as_chunks::<4>().0.iter().flat_map(around).collect();
            let around = Still { wide: covers.wide, high: covers.high, dots };
            let around = over.visual(Some(&over.film(one(&around))?), [0.0; 2])?;
            let all = over.visual(None, [0.0; 2])?;
            // SAFETY: as below.
            unsafe {
                let large = Matrix3x2 { M11: wide, M12: 0.0, M21: 0.0, M22: high, M31: 0.0, M32: 0.0 };
                ground.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR)?;
                ground.SetTransform2(&large)?;
                goes.AddCubic(0.0, from as f32, (way / takes) as f32, 0.0, 0.0)?;
                goes.AddRepeat(takes, takes)?;
                light.SetOffsetX(&goes)?;
                all.AddVisual(&ground, true, None)?;
                all.AddVisual(&light, true, &ground)?;
                all.AddVisual(&around, true, &light)?;
            }
            return self.lies(at, &all);
        }
        // The letters, and below them, where nobody sees it, what is to be seen in them.
        let both = over.visual(None, [0.0; 2])?;
        let letters = over.visual(Some(&over.film(one(covers))?), [0.0, if turned { under } else { 0.0 }])?;
        let shown = over.visual(None, [0.0, if turned { 0.0 } else { under }])?;
        let ground = over.visual(None, [0.0; 2])?;
        let light = over.visual(Some(&over.film(&[rows])?), [0.0; 2])?;
        let goes = over.round(began, takes)?;
        // SAFETY: objects of this device, and numbers.
        unsafe {
            if calm[3] > 0.0 {
                let [r, g, b, a] = [calm[0] * calm[3], calm[1] * calm[3], calm[2] * calm[3], calm[3]]
                    .map(|it| (it * 255.0).round() as u8);
                let large = Matrix3x2 { M11: wide, M12: 0.0, M21: 0.0, M22: high, M31: 0.0, M32: 0.0 };
                ground.SetContent(&over.surface(1, 1, &[b, g, r, a])?)?;
                ground.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR)?;
                ground.SetTransform2(&large)?;
            }
            goes.AddCubic(0.0, from as f32, (way / takes) as f32, 0.0, 0.0)?;
            goes.AddRepeat(takes, takes)?;
            light.SetOffsetX(&goes)?;
            shown.SetClip2(&D2D_RECT_F { left: 0.0, top: 0.0, right: wide, bottom: high })?;
            shown.AddVisual(&ground, true, None)?;
            shown.AddVisual(&light, true, &ground)?;
            both.AddVisual(&letters, true, None)?;
            both.AddVisual(&shown, true, &letters)?;
            let up = over.device.CreateAffineTransform2DEffect()?;
            up.SetInterpolationMode(D2D1_2DAFFINETRANSFORM_INTERPOLATION_MODE_NEAREST_NEIGHBOR)?;
            up.SetBorderMode(D2D1_BORDER_MODE_HARD)?;
            up.SetTransformMatrix(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: -under })?;
            let within = over.device.CreateCompositeEffect()?;
            within.SetMode(if turned {
                windows::Win32::Graphics::Direct2D::Common::D2D1_COMPOSITE_MODE_DESTINATION_IN
            } else {
                D2D1_COMPOSITE_MODE_SOURCE_IN
            })?;
            // Nothing for an input means what hangs at this place itself.
            up.SetInput(0, None, 0)?;
            within.SetInput(0, None, 0)?;
            within.SetInput(1, &up, 0)?;
            both.SetEffect(&within)?;
            if how == 5 {
                let dot = over.visual(Some(&over.surface(1, 1, &[0, 0, 0, 0])?), [0.0; 2])?;
                let large = Matrix3x2 { M11: 512.0, M12: 0.0, M21: 0.0, M22: 64.0, M31: 0.0, M32: 0.0 };
                dot.SetTransform2(&large)?;
                both.AddVisual(&dot, false, &letters)?;
            }
            // How long the light is over them in each round.
            let crosses = f64::from(wide) - from;
            let crosses = crosses / (way / takes);
            if how == 7 || how == 8 {
                letters.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR)?;
                let beats = over.round(began, takes)?;
                beats.AddCubic(0.0, 0.0, 0.001, 0.0, 0.0)?;
                if how == 8 {
                    beats.AddCubic(crosses, 0.0, 0.0, 0.0, 0.0)?;
                }
                beats.AddRepeat(takes, takes)?;
                letters.SetOffsetX(&beats)?;
            }
            if how == 9 {
                let dot = over.visual(Some(&over.surface(1, 1, &[1, 1, 1, 1])?), [0.0; 2])?;
                let large = Matrix3x2 { M11: wide, M12: 0.0, M21: 0.0, M22: high, M31: 0.0, M32: 0.0 };
                dot.SetTransform2(&large)?;
                let beats = over.round(began, takes)?;
                beats.AddCubic(0.0, 0.0, 0.001, 0.0, 0.0)?;
                beats.AddCubic(crosses, 0.0, 0.0, 0.0, 0.0)?;
                beats.AddRepeat(takes, takes)?;
                dot.SetOffsetX(&beats)?;
                both.AddVisual(&dot, true, &shown)?;
            }
            if how == 4 {
                // Something of its size that moves by nothing one sees as long as the light does.
                let dot = over.visual(Some(&over.surface(1, 1, &[1, 1, 1, 1])?), [0.0; 2])?;
                let large = Matrix3x2 { M11: wide, M12: 0.0, M21: 0.0, M22: high, M31: 0.0, M32: 0.0 };
                dot.SetTransform2(&large)?;
                let beats = over.round(began, takes)?;
                beats.AddCubic(0.0, 0.0, 0.001, 0.0, 0.0)?;
                beats.AddRepeat(takes, takes)?;
                dot.SetOffsetX(&beats)?;
                both.AddVisual(&dot, true, &shown)?;
            }
        }
        self.lies(at, &both)?;
        if how == 5 {
            // SAFETY: as above.
            unsafe { self.clip.SetClip2(&D2D_RECT_F { left: 0.0, top: 0.0, right: 512.0, bottom: 64.0 })? };
        }
        if how == 2 || how == 3 {
            // SAFETY: as above.
            unsafe { self.clip.SetClip2(&D2D_RECT_F { left: 0.0, top: 0.0, right: wide, bottom: under + high })? };
        }
        Ok(())
    }

    fn dims(&self, it: &IDCompositionVisual2, light: f32) -> Result<()> {
        if light >= 1.0 {
            return Ok(());
        }
        // SAFETY: objects of this device.
        unsafe {
            let dims = self.over.device.CreateEffectGroup()?;
            dims.SetOpacity2(light)?;
            it.SetEffect(&dims)
        }
    }

    /// Nothing of it is seen beside its place.
    fn lies(&self, at: Room, shows: &IDCompositionVisual2) -> Result<()> {
        self.at.set(at);
        // SAFETY: objects of this device.
        unsafe {
            self.clip.SetOffsetX2(at.left as f32)?;
            self.clip.SetOffsetY2(at.top as f32)?;
            let (right, bottom) = (at.wide() as f32, at.high() as f32);
            self.clip.SetClip2(&D2D_RECT_F { left: 0.0, top: 0.0, right, bottom })?;
            self.clip.AddVisual(shows, true, None)
        }
    }
}

/// How far it is at this part of its time, and how fast there: `cubic-bezier(0.37, 0, 0.63, 1)`.
fn soft(at: f64) -> (f64, f64) {
    let way = |u: f64, a: f64, b: f64| 3.0 * a * u * (1.0 - u).powi(2) + 3.0 * b * u.powi(2) * (1.0 - u) + u.powi(3);
    let fast = |u: f64, a: f64, b: f64| {
        3.0 * a * (1.0 - u).powi(2) + 6.0 * (b - a) * u * (1.0 - u) + 3.0 * (1.0 - b) * u.powi(2)
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..50 {
        let u = (low + high) / 2.0;
        *(if way(u, 0.37, 0.63) < at { &mut low } else { &mut high }) = u;
    }
    let u = (low + high) / 2.0;
    (way(u, 0.0, 1.0), fast(u, 0.0, 1.0) / fast(u, 0.37, 0.63))
}

#[cfg(test)]
mod tests;
