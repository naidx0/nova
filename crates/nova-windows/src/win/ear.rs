//! What a person says, as words, by the engine that Windows brings for desktop programs (SAPI). It runs in this program, so
//! no sound leaves the computer. What it could learn from the voice is not kept either.

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_ID};
use windows::Win32::Media::Audio::waveInGetNumDevs;
use windows::Win32::Media::Speech::*;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT};
use windows::core::{HSTRING, IUnknown, Interface, PWSTR, Result as Win};

use crate::ear::{Ear, Heard, Said};

/// So often it is looked whether the person has ended it.
const LOOK: u32 = 50;
/// For the last words, once the microphone is off.
const LAST: Duration = Duration::from_secs(5);

const HEARS: u8 = 0;
const ENDS: u8 = 1;
const GONE: u8 = 2;

struct Ours(Arc<AtomicU8>);

pub fn listen(says: Said) -> Result<Box<dyn Ear>, String> {
    // SAFETY: a question without anything given.
    if unsafe { waveInGetNumDevs() } == 0 {
        return Err("No microphone is connected.".into());
    }
    // SAFETY: a new object of the system, made on the thread that uses it.
    Ok(begins(says, || unsafe { CoCreateInstance::<_, IUnknown>(&SpMMAudioIn, None, CLSCTX_ALL) }))
}

/// The engine takes a moment to load, so it has a thread of its own.
fn begins(says: Said, sound: impl FnOnce() -> Win<IUnknown> + Send + 'static) -> Box<dyn Ear> {
    let state = Arc::new(AtomicU8::new(HEARS));
    let its = state.clone();
    thread::spawn(move || {
        // SAFETY: the first word of this thread to COM, which goes with it.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let why = match engine() {
            Err(_) => Some("Windows cannot write your language on this computer itself.".to_owned()),
            Ok(engine) => hears(&engine, sound, &its, &says).err().map(|_| {
                "The microphone does not start. Look in Windows Settings, Privacy & security, Microphone.".to_owned()
            }),
        };
        says(Heard::Over(why));
    });
    Box::new(Ours(state))
}

/// The engine for the first of the person's languages that has one here.
fn engine() -> Win<ISpRecognizer> {
    // SAFETY: the lists live as long as they are read, and each object is asked on the thread that made it.
    unsafe {
        let (mut count, mut size) = (0, 0);
        GetUserPreferredUILanguages(MUI_LANGUAGE_ID, &mut count, None, &mut size)?;
        let mut names = vec![0; size as usize];
        GetUserPreferredUILanguages(MUI_LANGUAGE_ID, &mut count, Some(PWSTR(names.as_mut_ptr())), &mut size)?;
        let all: ISpObjectTokenCategory = CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL)?;
        all.SetId(SPCAT_RECOGNIZERS, false)?;
        for id in names.split(|c| *c == 0).filter_map(|it| u32::from_str_radix(&String::from_utf16_lossy(it), 16).ok())
        {
            // The lower ten bits say the language without its country. That of the country goes first.
            let (language, country) =
                (format!("Dictation;Language={:x}", id & 0x3ff), format!("SupportedLocales={id:x}"));
            let mut found = None;
            let _ = all.EnumTokens(&HSTRING::from(language), &HSTRING::from(country))?.Next(1, &mut found, None);
            if let Some(found) = found {
                let engine: ISpRecognizer = CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_ALL)?;
                engine.SetRecognizer(&found)?;
                return Ok(engine);
            }
        }
    }
    Err(windows::Win32::Foundation::E_FAIL.into())
}

fn hears(engine: &ISpRecognizer, sound: impl FnOnce() -> Win<IUnknown>, state: &AtomicU8, says: &Said) -> Win<()> {
    let wants = [SPEI_HYPOTHESIS, SPEI_RECOGNITION, SPEI_END_SR_STREAM]
        .iter()
        .fold(1 << 30 | 1 << 33, |all, it| all | 1u64 << it.0);
    // SAFETY: each object is asked on the thread that made it. An event that carries an object hands it over, and it is
    // let go here.
    unsafe {
        let settings: ISpProperties = engine.cast()?;
        for learns in
            [SPPROP_ADAPTATION_ON, SPPROP_PERSISTED_BACKGROUND_ADAPTATION, SPPROP_PERSISTED_LANGUAGE_MODEL_ADAPTATION]
        {
            let _ = settings.SetPropertyNum(learns, 0);
        }
        engine.SetInput(&sound()?, true)?;
        let context = engine.CreateRecoContext()?;
        context.SetNotifyWin32Event()?;
        context.SetInterest(wants, wants)?;
        let words = context.CreateGrammar(0)?;
        words.LoadDictation(None, SPLO_STATIC)?;
        words.SetDictationState(SPRS_ACTIVE)?;
        let (mut all, mut ends) = (String::new(), None::<Instant>);
        loop {
            match state.load(Relaxed) {
                GONE => return engine.SetRecoState(SPRST_INACTIVE_WITH_PURGE),
                ENDS if ends.is_none() => {
                    ends = Some(Instant::now());
                    engine.SetRecoState(SPRST_INACTIVE)?;
                }
                _ if ends.is_some_and(|at| at.elapsed() > LAST) => return Ok(()),
                _ => {}
            }
            let _ = context.WaitForNotifyEvent(LOOK);
            loop {
                let (mut event, mut got) = (SPEVENT::default(), 0);
                context.GetEvents(1, &mut event, &mut got)?;
                if got == 0 {
                    break;
                }
                let (what, kind) = (event._bitfield & 0xffff, event._bitfield >> 16);
                if what == SPEI_END_SR_STREAM.0 {
                    return Ok(());
                }
                if kind != SPET_LPARAM_IS_OBJECT.0 {
                    continue;
                }
                let it = ISpRecoResult::from_raw(event.lParam.0 as *mut c_void);
                let now = joined(&all, &text(&it)?);
                if what == SPEI_RECOGNITION.0 {
                    all.clone_from(&now);
                }
                says(Heard::Words(now));
            }
        }
    }
}

fn text(it: &ISpRecoResult) -> Win<String> {
    let mut words = PWSTR::null();
    // SAFETY: the system makes the text, and it is given back once it is copied.
    unsafe {
        it.GetText(u32::MAX, u32::MAX, true, &mut words, None)?;
        let text = words.to_string().unwrap_or_default();
        CoTaskMemFree(Some(words.0 as *const c_void));
        Ok(text.trim().to_owned())
    }
}

/// A sign that one says alone stands at the word before it.
fn joined(all: &str, now: &str) -> String {
    let gap = if all.is_empty() || now.starts_with(['.', ',', '?', '!', ':', ';']) { "" } else { " " };
    format!("{all}{gap}{now}")
}

impl Ear for Ours {
    fn ends(&mut self) {
        self.0.store(ENDS, Relaxed);
    }
}

impl Drop for Ours {
    fn drop(&mut self) {
        self.0.store(GONE, Relaxed);
    }
}

/// Whether a key that goes with others is held now, in whatever program.
pub fn holds() -> bool {
    // SAFETY: a question about one key.
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].iter().any(|key| unsafe { GetAsyncKeyState(key.0.into()) } < 0)
}

/// The microphone is never opened here: a voice of Windows speaks into a file, and that is heard.
#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc::{Receiver, channel};

    use windows::Win32::Media::Audio::WAVEFORMATEX;
    use windows::core::GUID;

    use super::*;

    const WAVE: GUID = GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);

    fn file(path: &Path, how: SPFILEMODE) -> ISpStream {
        let sound = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 1,
            nSamplesPerSec: 16_000,
            nAvgBytesPerSec: 32_000,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // SAFETY: a stream of this thread, and a format that lives as long as the call.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let it: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_ALL).unwrap();
            it.BindToFile(&HSTRING::from(path), how, Some(&WAVE), Some(&sound), 0).unwrap();
            it
        }
    }

    /// Somebody says this in English, with a pause after each.
    fn heard(says: &[&str]) -> (tempfile::TempDir, Box<dyn Ear>, Receiver<Heard>) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("it.wav");
        let into = file(&path, SPFM_CREATE_ALWAYS);
        // SAFETY: as above.
        unsafe {
            let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_ALL).unwrap();
            voice.SetOutput(&into, true).unwrap();
            let all: String = says.iter().map(|it| format!("{it}<break time='1500ms'/>")).collect();
            let all = format!("<speak version='1.0' xml:lang='en-US'>{all}</speak>");
            voice.Speak(&HSTRING::from(all), SPF_IS_XML.0 as u32, None).unwrap();
            into.Close().unwrap();
        }
        let (gives, gets) = channel();
        let ear = begins(Box::new(move |it| _ = gives.send(it)), move || file(&path, SPFM_OPEN_READONLY).cast());
        (folder, ear, gets)
    }

    #[test]
    fn what_one_says_comes_as_words_while_one_speaks() {
        let (_folder, _ear, gets) =
            heard(&["Write to the shop that we open at nine on Thursday.", "Close the window."]);
        let mut all: Vec<Heard> = gets.iter().collect();
        assert_eq!(all.pop(), Some(Heard::Over(None)), "{all:?}");
        let words = |it: &Heard| if let Heard::Words(it) = it { it.to_lowercase() } else { panic!("{it:?}") };
        let last = words(all.last().expect("words"));
        assert!(last.contains("open at nine on thursday") && last.ends_with("close the window"), "{last}");
        assert!(all.len() > 4 && words(&all[0]).len() < last.len() / 2, "they come one after the other: {all:?}");
    }

    #[test]
    fn nothing_is_heard_once_it_is_dropped() {
        let (_folder, ear, gets) = heard(&["Write to the shop that we open at nine on Thursday."; 6]);
        assert!(matches!(gets.recv(), Ok(Heard::Words(_))));
        drop(ear);
        let all: Vec<Heard> = gets.iter().collect();
        let last = all
            .iter()
            .filter_map(|it| if let Heard::Words(it) = it { Some(it.matches("shop").count()) } else { None })
            .max();
        assert!(last.unwrap_or(0) < 6 && all.last() == Some(&Heard::Over(None)), "{all:?}");
    }

    #[test]
    fn a_sign_stands_at_the_word_before_it() {
        assert_eq!(
            ["Tea", ",", "please", "."].iter().fold(String::new(), |all, now| joined(&all, now)),
            "Tea, please."
        );
    }
}
