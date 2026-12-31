//! What the person of this Mac let Nova do, and the way to where they say so.

use std::process::{Command, Stdio};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU8, Ordering};

use block2::{Block, RcBlock};
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSString, NSURL};

use super::{act, see};
use crate::{Messages, Right};

/// What both answer when nobody was asked yet, and when the person said yes.
const NEVER: isize = 0;
const YES: isize = 3;

/// Without the reason that a packed Nova gives in its own words the system ends a program that asks for these.
fn says_why() -> bool {
    let why = |key: &str| NSBundle::mainBundle().objectForInfoDictionaryKey(&NSString::from_str(key)).is_some();
    why("NSMicrophoneUsageDescription") && why("NSSpeechRecognitionUsageDescription")
}

/// They are there when somebody wants to speak, and cost nobody else a moment.
pub(super) fn class(framework: &str, name: &std::ffi::CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name).or_else(|| {
        let path = NSString::from_str(&format!("/System/Library/Frameworks/{framework}.framework"));
        // SAFETY: a part of the system itself.
        unsafe { NSBundle::bundleWithPath(&path)?.load() }.then(|| AnyClass::get(name))?
    })
}

/// What the system calls the two kinds of devices.
const SOUND: &str = "soun";
const PICTURE: &str = "vide";

fn device(kind: &str) -> isize {
    let kind = NSString::from_str(kind);
    // SAFETY: a question about a kind of device that the system knows.
    class("AVFoundation", c"AVCaptureDevice")
        .map_or(NEVER, |it| unsafe { msg_send![it, authorizationStatusForMediaType: &*kind] })
}

/// The person said no, or whoever looks after this Mac did. Nobody is asked again.
pub fn shut(what: Right) -> bool {
    let is = match what {
        Right::Listen => device(SOUND),
        Right::Camera => device(PICTURE),
        Right::See | Right::Press => return false,
    };
    is != NEVER && is != YES
}

fn speech() -> isize {
    // SAFETY: a question.
    class("Speech", c"SFSpeechRecognizer").map_or(NEVER, |it| unsafe { msg_send![it, authorizationStatus] })
}

/// Nothing is shown for this question.
pub fn allowed(what: Right) -> bool {
    match what {
        Right::See => see::may_see(),
        Right::Press => act::may(false),
        Right::Listen => says_why() && device(SOUND) == YES && speech() == YES,
        Right::Camera => device(PICTURE) == YES,
    }
}

/// Why the system would not even ask, in one sentence.
pub fn cannot_ask(what: Right) -> Option<&'static str> {
    (what == Right::Listen && !says_why())
        .then_some("This copy of Nova was made without the words that your Mac needs to ask you.")
}

/// Whether a Nova that starts now may do it. A program that runs hears of a yes for the screen only when it starts again.
pub fn allowed_anew(what: Right) -> bool {
    let new = || {
        let mut new = Command::new(std::env::current_exe().ok()?);
        nova_first::status(new.arg(crate::MAY_SEE).stdin(Stdio::null()).stderr(Stdio::null())).ok()
    };
    if what == Right::See { new().is_some_and(|it| it.success()) } else { allowed(what) }
}

/// What the system calls it, and nothing for a program without a name of its own: then it would forget those of all others.
fn forgets(id: Option<&str>, what: Right) -> Option<Vec<[String; 3]>> {
    let id = id.filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)))?;
    let services: &[&str] = match what {
        Right::See => &["ScreenCapture"],
        Right::Press => &["Accessibility"],
        Right::Listen => &["Microphone", "SpeechRecognition"],
        Right::Camera => &["Camera"],
    };
    Some(services.iter().map(|it| ["reset".into(), (*it).into(), id.into()]).collect())
}

/// The person pressed. A yes that was given to an older copy can stand there and not hold: the system forgets what it knows of
/// Nova alone, and asks anew.
pub fn asks_again(what: Right) -> Result<(), String> {
    let id = NSBundle::mainBundle().bundleIdentifier().map(|it| it.to_string());
    let all = forgets(id.as_deref(), what)
        .ok_or("Your Mac does not know this copy of Nova by a name, so it cannot be asked again.")?;
    for words in all {
        let done = nova_first::output(Command::new("/usr/bin/tccutil").args(words)).map_err(|why| why.to_string())?;
        if !done.status.success() {
            return Err("Your Mac did not forget the old answer. Take Nova out of the list in System Settings and add it again.".into());
        }
    }
    ASKED.fetch_and(!(1 << what as u8), Ordering::Relaxed);
    asks_for(what);
    Ok(())
}

static ASKED: AtomicU8 = AtomicU8::new(0);

/// The person pressed. The system asks them the first time, and what it does not ask is on its page, which opens.
pub fn asks_for(what: Right) {
    let first = ASKED.fetch_or(1 << what as u8, Ordering::Relaxed) & (1 << what as u8) == 0;
    let page = match what {
        Right::See => {
            see::asks_to_see();
            "Privacy_ScreenCapture"
        }
        Right::Press => {
            act::may(first);
            "Privacy_Accessibility"
        }
        Right::Listen if !says_why() => return,
        // A page asks for it first, and then the system asks the person.
        Right::Camera => "Privacy_Camera",
        Right::Listen => match (device(SOUND), speech()) {
            (NEVER, _) if first => return asks_to_hear(),
            (YES, NEVER) if first => return asks_to_write(),
            (YES, _) => "Privacy_SpeechRecognition",
            _ => "Privacy_Microphone",
        },
    };
    opens(page);
}

/// The page where the person says yes to any program. It only opens: nothing is asked and nothing changes.
pub fn opens_page(what: Right) {
    opens(match what {
        Right::See => "Privacy_ScreenCapture",
        Right::Press => "Privacy_Accessibility",
        Right::Listen => "Privacy_Microphone",
        Right::Camera => "Privacy_Camera",
    });
}

fn opens(page: &str) {
    let page = format!("x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?{page}");
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(&page)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// Two questions of the system, and the second one only after a yes.
fn asks_to_hear() {
    let Some(it) = class("AVFoundation", c"AVCaptureDevice") else { return };
    let then = RcBlock::new(|yes: Bool| {
        if yes.as_bool() {
            asks_to_write()
        }
    });
    let then: &Block<dyn Fn(Bool)> = &then;
    // SAFETY: the block takes what the system gives, holds nothing, and may run on any thread.
    unsafe { msg_send![it, requestAccessForMediaType: &*NSString::from_str(SOUND), completionHandler: then] }
}

fn asks_to_write() {
    let Some(it) = class("Speech", c"SFSpeechRecognizer") else { return };
    let then = RcBlock::new(|_: isize| ());
    let then: &Block<dyn Fn(isize)> = &then;
    // SAFETY: as above.
    unsafe { msg_send![it, requestAuthorization: then] }
}

/// There is none for a program that is not packed, and to ask for it would end that.
fn center() -> Option<Retained<AnyObject>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    let it = class("UserNotifications", c"UNUserNotificationCenter")?;
    // SAFETY: a packed program has one, for as long as it runs.
    unsafe { msg_send![it, currentNotificationCenter] }
}

/// Asks nobody.
pub fn messages(_: &str, then: impl Fn(Messages) + Send + 'static) {
    let Some(center) = center() else { return then(Messages::Free) };
    let then = RcBlock::new(move |it: NonNull<AnyObject>| {
        // SAFETY: the system gives its settings, which have this number.
        let is: isize = unsafe { msg_send![it.as_ref(), authorizationStatus] };
        then(match is {
            0 => Messages::NotAsked,
            1 => Messages::Off,
            _ => Messages::Yes,
        });
    });
    let then: &Block<dyn Fn(NonNull<AnyObject>)> = &then;
    // SAFETY: the system keeps the block until it has answered, on a thread of its own. What is in it goes to any thread.
    unsafe { msg_send![&*center, getNotificationSettingsWithCompletionHandler: then] }
}

/// The system asks the person, once for all time. Then it says how it stands.
pub fn asks_for_messages(id: &str, then: impl Fn(Messages) + Clone + Send + 'static) {
    let Some(center) = center() else { return then(Messages::Free) };
    let id = id.to_owned();
    let then = RcBlock::new(move |_: Bool, _: *mut AnyObject| messages(&id, then.clone()));
    let then: &Block<dyn Fn(Bool, *mut AnyObject)> = &then;
    // The words themselves, and a sound, as the kit asks with its first message.
    let what: usize = 1 << 1 | 1 << 2;
    // SAFETY: as above.
    unsafe { msg_send![&*center, requestAuthorizationWithOptions: what, completionHandler: then] }
}

/// Where the person lets a program read the files of others.
pub const PAGE_OF_FILES: &str =
    "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_AllFiles";

/// Where the person lets Nova send them.
pub fn page_of_messages(id: &str) -> String {
    format!("x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={id}")
}

#[test]
fn only_what_is_known_of_nova_itself_is_forgotten() {
    let of = |id, what| forgets(id, what).map(|all| all.iter().map(|it| it.join(" ")).collect::<Vec<_>>());
    assert_eq!(of(Some("app.trysequence.nova"), Right::See).unwrap(), ["reset ScreenCapture app.trysequence.nova"]);
    assert_eq!(
        of(Some("app.a.b"), Right::Listen).unwrap(),
        ["reset Microphone app.a.b", "reset SpeechRecognition app.a.b"]
    );
    assert_eq!(of(Some("app.trysequence.nova"), Right::Camera).unwrap(), ["reset Camera app.trysequence.nova"]);
    // Without a name it would be the answers for every program.
    for id in [None, Some(""), Some(" "), Some("nova work")] {
        assert_eq!(of(id, Right::Press), None, "{id:?}");
    }
}
