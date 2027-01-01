//! What is open on a Mac, and a picture of one window of it. That a program is in front the system tells anybody. For the
//! name of its window and for a picture it wants the word of the person.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::process::Command;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSRunningApplication;
use objc2_core_foundation::CFArray;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};

use super::act;
use crate::canvas::Canvas;
use crate::line::Step;
use crate::{Open, Program, Room, Uuid, WindowId, one_by_one};

type About = NSDictionary<NSString, AnyObject>;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCopyWindowInfo(which: u32, of: u32) -> *mut NSArray<About>;
    fn CGWindowListCreateDescriptionFromArray(these: &CFArray) -> *mut NSArray<About>;
    safe fn CGPreflightScreenCaptureAccess() -> bool;
    safe fn CGRequestScreenCaptureAccess() -> bool;
}

/// Those on the screen, and nothing that belongs to the desk itself.
const SHOWN: u32 = 1 | 16;
/// Smaller ones are no windows that a person would call open.
const LEAST: i32 = 80;

/// Whether the person lets Nova see other programs. Nothing is shown for this question.
pub fn may_see() -> bool {
    CGPreflightScreenCaptureAccess()
}

/// The system asks them. It does so once; later only its settings change it.
pub fn asks_to_see() {
    CGRequestScreenCaptureAccess();
}

/// A window as the system lists it.
pub struct Seen {
    pub id: WindowId,
    pub process: i32,
    pub(super) layer: i32,
    /// On the desk that the person is at.
    pub shown: bool,
    /// In points of the screen, from its upper left.
    pub room: Room,
    pub name: String,
    pub program: String,
}

impl Seen {
    pub fn ours(&self) -> bool {
        self.process == std::process::id() as i32
    }
}

/// In the order in which they lie on each other, without Nova's own.
pub fn open() -> Vec<Open> {
    // SAFETY: a question, and what comes is ours to let go.
    let mut all = unsafe { all(CGWindowListCopyWindowInfo(SHOWN, 0)) };
    all.retain(|it| !it.ours() && it.layer == 0 && it.room.wide() >= LEAST && it.room.high() >= LEAST);
    if !may_see() {
        names(&mut all, act::titles);
    }
    let size = |it: &Seen| (it.room.wide(), it.room.high());
    all.into_iter()
        .map(|it| Open {
            size: size(&it),
            of: runs(it.process),
            id: it.id,
            name: it.name,
            program: it.program,
            no: None,
        })
        .collect()
}

fn runs(process: i32) -> Option<Program> {
    let it = NSRunningApplication::runningApplicationWithProcessIdentifier(process)?;
    if it.bundleIdentifier().is_none_or(|it| one_by_one(&it.to_string())) {
        return None;
    }
    let began = it.launchDate()?;
    Some(Program { process: process as u32, since: began.timeIntervalSince1970().to_bits() })
}

/// Without the word of the person the system tells no names. Their programs do when Nova may work in them, and else those
/// of one program are counted from the front.
pub(super) fn names(all: &mut [Seen], titles: impl Fn(i32) -> Vec<(WindowId, String)>) {
    let (mut told, mut many) = (BTreeMap::new(), BTreeMap::<i32, usize>::new());
    all.iter().for_each(|it| *many.entry(it.process).or_default() += 1);
    let mut nth = BTreeMap::<i32, usize>::new();
    for it in all {
        let n = nth.entry(it.process).and_modify(|n| *n += 1).or_insert(1);
        let its = told.entry(it.process).or_insert_with(|| titles(it.process));
        match its.iter().find(|(id, name)| *id == it.id && !name.is_empty()) {
            Some((_, name)) => it.name = name.clone(),
            None if many[&it.process] > 1 => it.name = format!("{}, {n} from the front", it.program),
            None => {}
        }
    }
}

/// This one, wherever it is: also in the Dock and on another desktop.
pub fn one(id: WindowId) -> Option<Seen> {
    // SAFETY: the system wants a list of bare numbers, which nobody holds or lets go. What comes is ours to let go.
    unsafe {
        let these = CFArray::new(None, &mut (id.0 as *const c_void), 1, std::ptr::null())?;
        all(CGWindowListCreateDescriptionFromArray(&these)).into_iter().find(|it| it.id == id)
    }
}

/// # Safety
/// What the system has just handed over, or nothing.
unsafe fn all(them: *mut NSArray<About>) -> Vec<Seen> {
    // SAFETY: as said above.
    let all = unsafe { Retained::from_raw(them) };
    all.map_or(vec![], |all| all.iter().filter_map(|it| about(&it)).collect())
}

fn about(it: &About) -> Option<Seen> {
    let get = |it: &About, key: &str| it.objectForKey(&NSString::from_str(key));
    let number = |it: &About, key: &str| Some(get(it, key)?.downcast::<NSNumber>().ok()?.as_f64() as i32);
    let words = |key: &str| Some(get(it, key)?.downcast::<NSString>().ok()?.to_string()).filter(|it| !it.is_empty());
    let room = get(it, "kCGWindowBounds")?.downcast::<NSDictionary>().ok()?;
    // SAFETY: its keys are words, and `number` looks at what stands there before it takes it.
    let room: Retained<About> = unsafe { Retained::cast_unchecked(room) };
    let [left, top, wide, high] = ["X", "Y", "Width", "Height"].map(|key| number(&room, key));
    let (left, top, program) = (left?, top?, words("kCGWindowOwnerName")?);
    Some(Seen {
        id: WindowId(number(it, "kCGWindowNumber")? as usize),
        process: number(it, "kCGWindowOwnerPID")?,
        layer: number(it, "kCGWindowLayer")?,
        shown: number(it, "kCGWindowIsOnscreen") == Some(1),
        room: Room { left, top, right: left + wide?, bottom: top + high? },
        name: words("kCGWindowName").unwrap_or_else(|| program.clone()),
        program,
    })
}

pub(super) fn capture_access(allowed: bool, locked: bool) -> Step<()> {
    if locked {
        return Err("The screen is locked. Unlock this Mac and try again.".into());
    }
    if !allowed {
        return Err("This Mac does not allow screen recording. In System Settings > Privacy & Security > \
            Screen & System Audio Recording, turn on Nova or the app that started it. Reopen that app and try again."
            .into());
    }
    Ok(())
}

/// This window alone, also when others lie over it. The system's own program takes it, for whoever may see.
pub fn picture(it: WindowId) -> Step<Canvas> {
    capture_access(may_see(), super::is_locked())?;
    let to = std::env::temp_dir().join(format!("nova-{}.png", Uuid::now_v7()));
    let took = nova_first::status(
        Command::new("/usr/sbin/screencapture").args(["-x", "-o", "-t", "png", "-l", &it.0.to_string()]).arg(&to),
    );
    let png = std::fs::read(&to);
    let _ = std::fs::remove_file(&to);
    match (took, png) {
        (Ok(how), Ok(png)) if how.success() => Canvas::read(&png).ok_or("The picture could not be read.".into()),
        _ => Err("The window could not be pictured. It may be closed.".into()),
    }
}
