//! A window as it is right now, in a place of one of ours. The system records this one window for Nova, only while its place
//! can be seen, and hands over a picture when something in it has changed. It lies on our window as a layer of the system, so
//! Nova draws nothing again for it.
//!
//! `Live` is one small picture. `Stage` is the large one of a lent window, with the pointer of the agent in it, and looking
//! closer at where that works.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send, sel};
use objc2_app_kit::{NSWindow, NSWindowDidChangeOcclusionStateNotification, NSWindowOcclusionState};
use objc2_core_foundation::CGRect;
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_foundation::{
    NSArray, NSDictionary, NSError, NSNotification, NSNotificationCenter, NSNumber, NSObject, NSPoint, NSRect, NSSize,
    NSString,
};
use objc2_quartz_core::CALayer;
use objc2_screen_capture_kit::{
    SCContentFilter, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate,
    SCStreamFrameInfoContentRect, SCStreamFrameInfoContentScale, SCStreamFrameInfoScaleFactor, SCStreamFrameInfoStatus,
    SCStreamOutput, SCStreamOutputType, SCWindow,
};

use super::see;
use super::show::{GLIDES, glides, hand};
use crate::eye::Eye;
use crate::motion::At;
use crate::{Room, WindowId};

/// Pictures in a second at most: of the large one, and of a small one. While nothing changes there are none.
const RATES: [i32; 2] = [60, 10];
/// The person said no, or stopped it in the menu bar. Anything else can be over in a moment.
const SAID_NO: [isize; 2] = [-3801, -3817];
const AGAIN: Duration = Duration::from_secs(1);
/// One looks, and does not chase: as `eye` has it.
const FOLLOWS: f64 = 0.5;

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMSampleBufferGetSampleAttachmentsArray(it: &CMSampleBuffer, make: u8) -> *mut NSArray<About>;
    fn CMSampleBufferGetImageBuffer(it: &CMSampleBuffer) -> *mut c_void;
    fn CVPixelBufferGetIOSurface(it: *mut c_void) -> *mut AnyObject;
    fn CVPixelBufferGetWidth(it: *mut c_void) -> usize;
    fn CVPixelBufferGetHeight(it: *mut c_void) -> usize;
    fn CGRectMakeWithDictionaryRepresentation(it: &AnyObject, to: *mut CGRect) -> bool;
}

type About = NSDictionary<NSString, AnyObject>;

thread_local! {
    /// They live on the first thread, like all that one sees.
    static ALL: RefCell<BTreeMap<u64, Shown>> = RefCell::default();
}

/// Those that the system stopped showing.
static SHUT: Mutex<BTreeSet<WindowId>> = Mutex::new(BTreeSet::new());

fn shut<T>(does: impl FnOnce(&mut BTreeSet<WindowId>) -> T) -> T {
    does(&mut SHUT.lock().unwrap_or_else(PoisonError::into_inner))
}

pub fn is_shut(it: WindowId) -> bool {
    shut(|all| all.contains(&it))
}

fn with(n: u64, does: impl FnOnce(&mut Shown)) {
    ALL.with_borrow_mut(|all| _ = all.get_mut(&n).map(does));
}

/// The agent is at this place of the window, in points from its corner, or nowhere any more.
pub fn works(of: WindowId, at: Option<At>) {
    ALL.with_borrow_mut(|all| {
        for it in all.values_mut().filter(|it| it.of == of && it.eye.is_some()) {
            it.work = at;
            it.lies(true);
        }
    });
}

/// What this Mac lets Nova see is different now.
pub fn looks(of: WindowId) {
    DispatchQueue::main().exec_async(move || {
        ALL.with_borrow_mut(|all| all.values_mut().filter(|it| it.of == of).for_each(Shown::runs));
    });
}

enum Runs {
    No,
    /// The system looks for the window. The number tells this start from others.
    Soon(u64),
    Yes(Retained<SCStream>, Retained<Hears>),
    /// The system stopped it. It is asked again when the place comes anew.
    Shut,
}

struct Shown {
    n: u64,
    of: WindowId,
    /// Nobody has to allow a look at a window of our own.
    ours: bool,
    into: Retained<NSWindow>,
    /// Tells when our window is seen again.
    sees: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    clip: Retained<CALayer>,
    picture: Retained<CALayer>,
    hand: Retained<CALayer>,
    /// Only a stage looks closer.
    eye: Option<Eye>,
    work: Option<At>,
    place: Option<(Room, Room)>,
    /// Of the window, in points.
    size: (f64, f64),
    /// Where all of it lies: left, top, width and height in real pixels.
    at: [f64; 4],
    runs: Runs,
    /// Width, height and rate that the system was asked for.
    asked: (usize, usize, i32),
}

/// Goes to the first thread and is used only there, or is thrown away.
struct Goes<T>(T);
// SAFETY: windows and errors of the recorder do not change, and may be let go on any thread.
unsafe impl<T> Send for Goes<T> {}

impl Shown {
    fn lies(&mut self, glide: bool) {
        self.runs();
        let Some((place, port)) = self.place else { return glides(None, || self.clip.setHidden(true)) };
        let dots = self.into.backingScaleFactor();
        let (wide, high) = (self.size.0 * dots, self.size.1 * dots);
        let work = self.work.map(|(x, y)| (x * dots, y * dots));
        let mut at = [place.left, place.top, place.wide(), place.high()].map(f64::from);
        if let Some(eye) = &mut self.eye {
            let all = Room { left: 0, top: 0, right: wide as i32, bottom: high as i32 };
            // Where it goes. The system takes it there.
            eye.aims(all, place, work, true);
            at = eye.sees_all(all, place);
        }
        let follows = std::mem::replace(&mut self.at, at) != at;
        let seen = place.cut(port);
        let [left, top, w, h] = [seen.left, seen.top, seen.wide(), seen.high()].map(|it| f64::from(it) / dots);
        let root = self.into.contentView();
        let from_above = root.as_ref().is_some_and(|it| it.isFlipped());
        let whole = root.map_or(0.0, |it| it.bounds().size.height);
        let y = if from_above { top } else { whole - top - h };
        let hand = work.zip(self.eye.as_ref()).map(|(work, eye)| eye.sees(work, place));
        glides(glide.then_some(if follows { FOLLOWS } else { GLIDES }), || {
            self.clip.setHidden(!seen.any());
            self.clip.setFrame(NSRect::new(NSPoint::new(left, y), NSSize::new(w, h)));
            // A layer counts from below.
            let [x, y, wide, high] = at.map(|it| it / dots);
            let corner = NSPoint::new(x - left, h - (y - top) - high);
            self.picture.setFrame(NSRect::new(corner, NSSize::new(wide, high)));
            self.hand.setHidden(hand.is_none());
            if let Some((x, y)) = hand {
                self.hand.setPosition(NSPoint::new(x / dots - left, h - (y / dots - top)));
            }
        });
        self.runs();
    }

    /// It is recorded while one can see it, as large as it is shown. Never without the word of the person: the system would
    /// ask them now.
    fn runs(&mut self) {
        let may = self.ours || see::may_see();
        if !may {
            // SAFETY: nothing is shown there any more.
            glides(None, || unsafe { self.picture.setContents(None) });
        }
        let seen = may && self.place.is_some_and(|(place, port)| place.cut(port).any());
        let seen = seen && self.into.occlusionState().contains(NSWindowOcclusionState::Visible);
        match &self.runs {
            _ if !seen => {
                if let Runs::Yes(stream, _) = std::mem::replace(&mut self.runs, Runs::No) {
                    // SAFETY: nobody waits for its end.
                    unsafe { stream.stopCaptureWithCompletionHandler(None) };
                }
            }
            Runs::No => self.begins(),
            Runs::Yes(stream, _) => {
                let how = self.wants();
                if how != self.asked {
                    // SAFETY: when it fails the pictures stay as they were.
                    unsafe { stream.updateConfiguration_completionHandler(&config(how), None) };
                    self.asked = how;
                }
            }
            Runs::Soon(_) | Runs::Shut => {}
        }
    }

    fn wants(&self) -> (usize, usize, i32) {
        let dots = self.into.backingScaleFactor();
        let most = |shown: f64, is: f64| shown.min(is * dots).round().max(2.0) as usize;
        (most(self.at[2], self.size.0), most(self.at[3], self.size.1), RATES[usize::from(self.eye.is_none())])
    }

    fn begins(&mut self) {
        static STARTS: AtomicU64 = AtomicU64::new(0);
        shut(|all| all.remove(&self.of));
        let (n, of, start) = (self.n, self.of, STARTS.fetch_add(1, Relaxed));
        self.runs = Runs::Soon(start);
        let found = RcBlock::new(move |all: *mut SCShareableContent, _: *mut NSError| {
            // SAFETY: what is open now, or nothing.
            let all = unsafe { all.as_ref().map(|it| it.windows()) };
            // SAFETY: a question.
            let one = all.and_then(|all| all.iter().find(|it| unsafe { it.windowID() } == of.0 as u32)).map(Goes);
            DispatchQueue::main().exec_async(move || {
                let one = one;
                with(n, |it| {
                    if matches!(it.runs, Runs::Soon(this) if this == start) {
                        it.runs = one.and_then(|one| it.records(&one.0)).unwrap_or(Runs::Shut);
                    }
                });
            });
        });
        // SAFETY: a question that is answered once.
        unsafe {
            if self.ours {
                SCShareableContent::getCurrentProcessShareableContentWithCompletionHandler(&found);
            } else {
                SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
                    true, false, &found,
                );
            }
        }
    }

    fn records(&mut self, one: &SCWindow) -> Option<Runs> {
        self.asked = self.wants();
        let (n, hears) = (self.n, Hears::alloc().set_ivars(self.n));
        // SAFETY: what is made here lives as long as the recorder, and all of it is told on the first thread.
        unsafe {
            let hears: Retained<Hears> = msg_send![super(hears), init];
            let filter = SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), one);
            let (delegate, config) = (ProtocolObject::from_ref(&*hears), config(self.asked));
            let stream =
                SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, &config, Some(delegate));
            let (output, first) = (ProtocolObject::from_ref(&*hears), DispatchQueue::main());
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(output, SCStreamOutputType::Screen, Some(first))
                .ok()?;
            stream.startCaptureWithCompletionHandler(Some(&RcBlock::new(move |no: *mut NSError| {
                // SAFETY: what went wrong, or nothing.
                if let Some(no) = no.as_ref() {
                    ends(n, no.code());
                }
            })));
            Some(Runs::Yes(stream, hears))
        }
    }

    fn comes(&mut self, it: &CMSampleBuffer) {
        // SAFETY: they belong to the picture, which is there for this whole call.
        let (about, image) = unsafe {
            let all = CMSampleBufferGetSampleAttachmentsArray(it, 0).as_ref();
            (all.and_then(|all| all.firstObject()), CMSampleBufferGetImageBuffer(it))
        };
        let number = |key: &NSString| Some(about.as_ref()?.objectForKey(key)?.downcast::<NSNumber>().ok()?.as_f64());
        // SAFETY: names of the system.
        let [status, near, dots] =
            unsafe { [SCStreamFrameInfoStatus, SCStreamFrameInfoContentScale, SCStreamFrameInfoScaleFactor] }
                .map(number);
        if status != Some(0.0) || image.is_null() {
            return;
        }
        let mut room = CGRect::default();
        // SAFETY: as above. What is no room leaves it as it is.
        let (surface, size) = unsafe {
            let there = about.and_then(|it| it.objectForKey(SCStreamFrameInfoContentRect));
            let _ = there.is_some_and(|it| CGRectMakeWithDictionaryRepresentation(&it, &mut room));
            let size = (CVPixelBufferGetWidth(image) as f64, CVPixelBufferGetHeight(image) as f64);
            (CVPixelBufferGetIOSurface(image).as_ref(), size)
        };
        let (near, dots) = (near.unwrap_or(1.0).max(0.001), dots.unwrap_or(1.0));
        let part = NSRect::new(
            NSPoint::new(room.origin.x * dots / size.0, room.origin.y * dots / size.1),
            NSSize::new(room.size.width * dots / size.0, room.size.height * dots / size.1),
        );
        glides(None, || {
            // SAFETY: a layer takes such a memory as what it shows.
            unsafe { self.picture.setContents(surface) };
            self.picture.setContentsRect(part);
        });
        let is = (room.size.width / near, room.size.height / near);
        let other = (is.0 - self.size.0).abs() > 1.0 || (is.1 - self.size.1).abs() > 1.0;
        if other && is.0 > 1.0 && is.1 > 1.0 {
            self.size = is;
            self.lies(false);
        }
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.place = None;
        self.runs();
        // SAFETY: what was given for this.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver((*self.sees).as_ref()) };
        self.clip.removeFromSuperlayer();
    }
}

/// The system ended it.
fn ends(n: u64, why: isize) {
    DispatchQueue::main().exec_async(move || {
        with(n, |it| {
            it.runs = Runs::Shut;
            if SAID_NO.contains(&why) {
                shut(|all| all.insert(it.of));
                // SAFETY: nothing is shown there any more.
                return glides(None, || unsafe { it.picture.setContents(None) });
            }
            let again = move || {
                with(n, |it| {
                    if matches!(it.runs, Runs::Shut) {
                        it.runs = Runs::No;
                        it.runs();
                    }
                })
            };
            let _ = DispatchTime::try_from(AGAIN).map(|then| DispatchQueue::main().after(then, again));
        });
    });
}

fn config((wide, high, rate): (usize, usize, i32)) -> Retained<SCStreamConfiguration> {
    // SAFETY: plain numbers. The shadow can be left out since macOS 14, before that it is there.
    unsafe {
        let it = SCStreamConfiguration::new();
        it.setWidth(wide);
        it.setHeight(high);
        it.setMinimumFrameInterval(CMTime::new(1, rate));
        it.setPixelFormat(u32::from_be_bytes(*b"BGRA"));
        it.setShowsCursor(false);
        if it.respondsToSelector(sel!(setIgnoreShadowsSingleWindow:)) {
            it.setIgnoreShadowsSingleWindow(true);
        }
        it
    }
}

define_class!(
    // SAFETY: a plain object that holds a number.
    #[unsafe(super(NSObject))]
    #[ivars = u64]
    struct Hears;

    unsafe impl NSObjectProtocol for Hears {}

    unsafe impl SCStreamOutput for Hears {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn comes(&self, _: &SCStream, it: &CMSampleBuffer, _: SCStreamOutputType) {
            with(*self.ivars(), |shown| shown.comes(it));
        }
    }

    unsafe impl SCStreamDelegate for Hears {
        #[unsafe(method(stream:didStopWithError:))]
        fn stops(&self, _: &SCStream, why: &NSError) {
            ends(*self.ivars(), why.code());
        }
    }
);

pub struct Live(u64);

impl Live {
    /// `into`: the window of ours that it is shown in. Nothing is seen before it has a place.
    pub fn new(of: WindowId, into: usize) -> Option<Self> {
        Self::of(of, into, None)
    }

    fn of(of: WindowId, into: usize, eye: Option<Eye>) -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        MainThreadMarker::new()?;
        // SAFETY: a window of ours, asked for on this thread a moment ago.
        let into = unsafe { Retained::retain(into as *mut NSWindow) }?;
        let (n, it, root) = (NEXT.fetch_add(1, Relaxed), see::one(of)?, into.contentView()?);
        root.setWantsLayer(true);
        let [clip, picture, hand] = [CALayer::new(), CALayer::new(), hand()];
        clip.setMasksToBounds(true);
        clip.setHidden(true);
        // Over what Nova draws.
        clip.setZPosition(1.0);
        clip.addSublayer(&picture);
        clip.addSublayer(&hand);
        root.layer()?.addSublayer(&clip);
        let again = RcBlock::new(move |_: NonNull<NSNotification>| with(n, Shown::runs));
        // SAFETY: a name of the system, and it is told on the thread of the window.
        let sees = unsafe {
            let name = Some(NSWindowDidChangeOcclusionStateNotification);
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                name,
                Some(&into),
                None,
                &again,
            )
        };
        let (ours, size) = (it.ours(), (it.room.wide().into(), it.room.high().into()));
        let (work, place, at, runs, asked) = (None, None, [0.0; 4], Runs::No, (0, 0, 0));
        let shown = Shown { n, of, ours, into, sees, clip, picture, hand, eye, work, place, size, at, runs, asked };
        ALL.with_borrow_mut(|all| all.insert(n, shown));
        Some(Self(n))
    }

    /// How large the window is, for its shape.
    pub fn size(&self) -> Option<(i32, i32)> {
        let mut size = None;
        with(self.0, |it| size = Some((it.size.0 as i32, it.size.1 as i32)));
        size
    }

    /// `whole`: where all of it lies in our window, in real pixels. `seen`: only what lies in there shows.
    pub fn place(&self, whole: Room, seen: Room) {
        self.goes(Some((whole, seen)));
    }

    pub fn hide(&self) {
        self.goes(None);
    }

    fn goes(&self, place: Option<(Room, Room)>) {
        with(self.0, |it| {
            it.place = place;
            it.lies(false);
        });
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let n = self.0;
        DispatchQueue::main().exec_async(move || {
            // After the borrow: it stops what it had running.
            let gone = ALL.with_borrow_mut(|all| all.remove(&n));
            drop(gone);
        });
    }
}

/// The place of Nova's window where a lent window is shown.
pub struct Stage(Option<Live>);

impl Stage {
    pub fn new(window: WindowId, into: usize) -> Self {
        Self(Live::of(window, into, Some(Eye::default())))
    }

    /// Another place, or none.
    pub fn goes(&mut self, place: Option<(Room, Room)>) {
        self.0.iter().for_each(|it| it.goes(place));
    }
}
