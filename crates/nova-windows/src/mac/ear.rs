//! What a person says, as words, by what a Mac brings. It is worked out on this computer and nothing goes out: where the
//! Mac cannot do that for a language, there are no words.

use std::cell::RefCell;

use block2::{Block, RcBlock};
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2_app_kit::{NSEvent, NSEventModifierFlags as Held};
use objc2_foundation::{NSArray, NSError, NSLocale, NSString};

use super::rights::{allowed, class};
use crate::Right;
use crate::ear::{Ear, Heard, Said, joins};

type It = Retained<AnyObject>;

struct Mac {
    engine: It,
    into: It,
    asks: It,
    task: It,
    over: bool,
}

/// The first of the person's languages that this Mac can write by itself.
fn asks() -> Result<It, String> {
    let kind = class("Speech", c"SFSpeechRecognizer").ok_or("This Mac cannot write what you say.")?;
    let all: Retained<NSArray<NSString>> = NSLocale::preferredLanguages();
    for name in all.iter() {
        let locale = NSLocale::localeWithLocaleIdentifier(&name);
        // SAFETY: a new one from a language, or none when the system does not know that.
        let it: Option<It> = unsafe {
            let it: objc2::rc::Allocated<AnyObject> = msg_send![kind, alloc];
            msg_send![it, initWithLocale: &*locale]
        };
        // SAFETY: two questions to it.
        let can = |it: &It| unsafe {
            let (here, now): (Bool, Bool) = (msg_send![it, supportsOnDeviceRecognition], msg_send![it, isAvailable]);
            here.as_bool() && now.as_bool()
        };
        if let Some(it) = it.filter(can) {
            return Ok(it);
        }
    }
    Err("Your Mac has your language not on the computer itself yet. Switch on Dictation in System Settings, Keyboard, and it loads it.".into())
}

pub fn listen(says: Said) -> Result<Box<dyn Ear>, String> {
    if !allowed(Right::Listen) {
        return Err("Your Mac does not let Nova listen yet.".into());
    }
    let none = || "This Mac cannot write what you say.".to_owned();
    let asks = asks()?;
    let sound = class("AVFAudio", c"AVAudioEngine").ok_or_else(none)?;
    let request = class("Speech", c"SFSpeechAudioBufferRecognitionRequest").ok_or_else(none)?;
    // SAFETY: each is asked only for what its header says it has. The tap is set once, on a line that has a sound, and what it
    // is given goes to the one that takes just that. The blocks own what they use.
    unsafe {
        let engine: It = msg_send![sound, new];
        let microphone: It = msg_send![&engine, inputNode];
        let format: It = msg_send![&microphone, outputFormatForBus: 0usize];
        let rate: f64 = msg_send![&format, sampleRate];
        if rate <= 0.0 {
            return Err("No microphone is connected.".into());
        }
        let into: It = msg_send![request, new];
        let _: () = msg_send![&into, setRequiresOnDeviceRecognition: Bool::YES];
        let _: () = msg_send![&into, setShouldReportPartialResults: Bool::YES];
        let _: () = msg_send![&into, setAddsPunctuation: Bool::YES];
        let whole = RefCell::new((String::new(), String::new()));
        let heard = RcBlock::new(move |it: *mut AnyObject, why: *mut NSError| {
            let Some(it) = it.as_ref() else {
                // What was said so far stands already, so silence is no fault.
                let quiet = why.as_ref().is_none_or(|why| matches!(why.code(), 216 | 301 | 1110));
                let why = why.as_ref().filter(|_| !quiet).map(|why| why.localizedDescription().to_string());
                return says(Heard::Over(why));
            };
            let best: It = msg_send![it, bestTranscription];
            let words: Retained<NSString> = msg_send![&best, formattedString];
            says(Heard::Words(joins(&mut whole.borrow_mut(), &words.to_string())));
            let last: Bool = msg_send![it, isFinal];
            if last.as_bool() {
                says(Heard::Over(None));
            }
        });
        let heard: &Block<dyn Fn(*mut AnyObject, *mut NSError)> = &heard;
        let task: It = msg_send![&asks, recognitionTaskWithRequest: &*into, resultHandler: heard];
        let to = into.clone();
        let tap = RcBlock::new(move |sound: *mut AnyObject, _: *mut AnyObject| {
            let _: () = msg_send![&to, appendAudioPCMBuffer: sound];
        });
        let tap: &Block<dyn Fn(*mut AnyObject, *mut AnyObject)> = &tap;
        let _: () = msg_send![&microphone, installTapOnBus: 0usize, bufferSize: 1024u32, format: &*format, block: tap];
        let it = Mac { engine, into, asks, task, over: false };
        let _: () = msg_send![&it.engine, prepare];
        let began: Result<(), Retained<NSError>> = msg_send![&it.engine, startAndReturnError: _];
        began.map_err(|why| format!("The microphone does not start. {}", why.localizedDescription()))?;
        Ok(Box::new(it))
    }
}

impl Ear for Mac {
    fn ends(&mut self) {
        if !std::mem::replace(&mut self.over, true) {
            // SAFETY: it runs, and the tap is ours.
            unsafe {
                let _: () = msg_send![&self.engine, stop];
                let microphone: It = msg_send![&self.engine, inputNode];
                let _: () = msg_send![&microphone, removeTapOnBus: 0usize];
                let _: () = msg_send![&self.into, endAudio];
            }
        }
    }
}

impl Drop for Mac {
    fn drop(&mut self) {
        self.ends();
        let _ = &self.asks;
        // SAFETY: one that is over takes no notice.
        unsafe { msg_send![&self.task, cancel] }
    }
}

/// Whether a key that goes with others is held now, in whatever program.
pub fn holds() -> bool {
    NSEvent::modifierFlags_class().intersects(Held::Command | Held::Control | Held::Option | Held::Shift)
}

#[cfg(test)]
mod tests {
    use objc2::sel;

    use super::*;

    type One<'a> = &'a AnyObject;
    type Does<'a> = &'a Block<dyn Fn()>;

    /// Each question that is put to the system is one that it knows, with just these kinds. None is really put: that would ask
    /// the person of this Mac, or switch on their microphone.
    #[test]
    fn the_system_knows_all_that_the_ear_asks_of_it() {
        let speech = |name| class("Speech", name).unwrap();
        let sound = |name| class("AVFAudio", name).unwrap();
        let asks = speech(c"SFSpeechRecognizer");
        asks.metaclass().verify_sel::<(), isize>(sel!(authorizationStatus)).unwrap();
        asks.metaclass().verify_sel::<(Does,), ()>(sel!(requestAuthorization:)).unwrap();
        asks.verify_sel::<(One,), *mut AnyObject>(sel!(initWithLocale:)).unwrap();
        asks.verify_sel::<(), Bool>(sel!(supportsOnDeviceRecognition)).unwrap();
        asks.verify_sel::<(), Bool>(sel!(isAvailable)).unwrap();
        asks.verify_sel::<(One, Does), *mut AnyObject>(sel!(recognitionTaskWithRequest:resultHandler:)).unwrap();
        let into = speech(c"SFSpeechAudioBufferRecognitionRequest");
        for set in
            [sel!(setRequiresOnDeviceRecognition:), sel!(setShouldReportPartialResults:), sel!(setAddsPunctuation:)]
        {
            into.verify_sel::<(Bool,), ()>(set).unwrap();
        }
        into.verify_sel::<(One,), ()>(sel!(appendAudioPCMBuffer:)).unwrap();
        into.verify_sel::<(), ()>(sel!(endAudio)).unwrap();
        speech(c"SFSpeechRecognitionTask").verify_sel::<(), ()>(sel!(cancel)).unwrap();
        let result = speech(c"SFSpeechRecognitionResult");
        result.verify_sel::<(), *mut AnyObject>(sel!(bestTranscription)).unwrap();
        result.verify_sel::<(), Bool>(sel!(isFinal)).unwrap();
        speech(c"SFTranscription").verify_sel::<(), *mut AnyObject>(sel!(formattedString)).unwrap();
        let engine = sound(c"AVAudioEngine");
        engine.verify_sel::<(), *mut AnyObject>(sel!(inputNode)).unwrap();
        engine.verify_sel::<(), ()>(sel!(prepare)).unwrap();
        engine.verify_sel::<(), ()>(sel!(stop)).unwrap();
        engine.verify_sel::<(*mut *mut NSError,), Bool>(sel!(startAndReturnError:)).unwrap();
        let node = sound(c"AVAudioInputNode");
        node.verify_sel::<(usize,), *mut AnyObject>(sel!(outputFormatForBus:)).unwrap();
        node.verify_sel::<(usize, u32, One, Does), ()>(sel!(installTapOnBus:bufferSize:format:block:)).unwrap();
        node.verify_sel::<(usize,), ()>(sel!(removeTapOnBus:)).unwrap();
        sound(c"AVAudioFormat").verify_sel::<(), f64>(sel!(sampleRate)).unwrap();
        let device = class("AVFoundation", c"AVCaptureDevice").unwrap().metaclass();
        device.verify_sel::<(One,), isize>(sel!(authorizationStatusForMediaType:)).unwrap();
        device.verify_sel::<(One, Does), ()>(sel!(requestAccessForMediaType:completionHandler:)).unwrap();
    }

    /// A program without the words that a Mac shows with its question would be ended by the system for asking.
    #[test]
    fn a_program_that_is_not_packed_neither_asks_nor_listens() {
        assert!(!allowed(Right::Listen));
        super::super::rights::asks_for(Right::Listen);
        assert!(listen(Box::new(|_| ())).is_err());
    }
}
