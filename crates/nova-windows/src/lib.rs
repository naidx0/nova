//! One window of this computer, lent to an agent: seeing it, working in it, and taking it back.
//!
//! `Windows` can be used from any thread and tells what happens (`News`). An agent asks for the same two things as with
//! a page (`Want`): a look at the window as short text, and a small program that runs against it. What the program can
//! do is in `hand`, in plain steps that a system has to be able to do (`reach::Reach`): `win` and `mac` can.

#![cfg_attr(not(windows), allow(dead_code, reason = "a Mac moves the pointer and its picture itself"))]

mod canvas;
mod ear;
mod eye;
mod hand;
mod lend;
#[cfg(target_os = "linux")]
mod lin;
mod line;
#[cfg(target_os = "macos")]
mod mac;
mod motion;
mod reach;
#[cfg(windows)]
mod win;
mod words;

use std::time::Duration;

#[cfg(target_os = "linux")]
use lin as sys;
#[cfg(target_os = "macos")]
use mac as sys;
#[cfg(windows)]
use win as sys;

/// So many milliseconds nobody touched the mouse or the keys of this computer, in whatever program. It asks for no right.
pub fn idle() -> i64 {
    #[cfg(target_os = "macos")]
    {
        use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};
        // `kCGAnyInputEventType`
        let any = CGEventType(u32::MAX);
        let secs = CGEventSource::seconds_since_last_event_type(CGEventSourceStateID::CombinedSessionState, any);
        (secs.clamp(0.0, 1e9) * 1000.0) as i64
    }
    #[cfg(windows)]
    {
        win::idle()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        i64::from(u32::MAX)
    }
}

pub use ear::{Ear, Heard, Said};
pub use lend::Windows;
#[cfg(target_os = "linux")]
pub use lin::{Plays, asks_for_messages, holds, listen, messages, page_of_messages};
#[cfg(target_os = "macos")]
pub use mac::Plays;
#[cfg(target_os = "macos")]
pub use mac::{
    allowed, allowed_anew, asks_again, asks_for, asks_for_messages, cannot_ask, ends_whole, holds, in_dock, listen,
    messages, on_dock, on_sign, opens_page, page_of_messages, quits, says, shut, to_menu,
};
pub use sys::Live;
pub use uuid::Uuid;
#[cfg(windows)]
pub use win::{Behind, Does, HOW, Over, Plays, With, asks_for_messages, holds, listen, messages, page_of_messages};

/// Whether the system of the person writes "5 PM" and not "17:00". Only a Mac and Windows are asked.
pub fn in_halves() -> bool {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSDateFormatter, NSLocale, ns_string};
        let here = NSLocale::currentLocale();
        // "j" is the hour as it is written there, and an "a" in what comes of it is the half of the day.
        let hour = NSDateFormatter::dateFormatFromTemplate_options_locale(ns_string!("j"), 0, Some(&here));
        hour.is_some_and(|it| it.to_string().contains('a'))
    }
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SSHORTTIME};
        let mut short = [0_u16; 80];
        // SAFETY: it writes at most as many letters as there is room for, and says how many.
        let many = unsafe { GetLocaleInfoEx(windows::core::PCWSTR::null(), LOCALE_SSHORTTIME, Some(&mut short)) };
        // "h:mm tt": the last part is the half of the day.
        short[..usize::try_from(many).unwrap_or(0)].contains(&u16::from(b't'))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    false
}

/// With this word Nova only says by how it ends whether it may see the screen.
pub const MAY_SEE: &str = "may-see";

/// What a Mac lets a program do only when its person said so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Right {
    See,
    Press,
    Listen,
    /// For pages alone.
    Camera,
}

/// Only a Mac asks. Whoever took the microphone from all programs of Windows hears it when it does not start.
#[cfg(not(target_os = "macos"))]
pub fn allowed(_: Right) -> bool {
    true
}

#[cfg(not(target_os = "macos"))]
pub fn asks_for(_: Right) {}

#[cfg(not(target_os = "macos"))]
pub fn opens_page(_: Right) {}

#[cfg(not(target_os = "macos"))]
pub fn cannot_ask(_: Right) -> Option<&'static str> {
    None
}

/// Whether the system has the microphone or the camera shut for Nova, so that nobody is asked any more.
#[cfg(not(target_os = "macos"))]
pub fn shut(_: Right) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn allowed_anew(_: Right) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn asks_again(_: Right) -> Result<(), String> {
    Ok(())
}

/// What the system does with the messages that Nova sends to its person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Messages {
    /// Nobody has to be asked, or nobody can.
    Free,
    /// The next one makes the system ask.
    NotAsked,
    Yes,
    Off,
}

/// So many windows can be lent at the same time. Each has its own frame and pill.
pub const MOST: usize = 3;

/// A window that is open on this computer, by the number the system gives it. Never told to an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub usize);

/// A lend, from the yes to the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LentId(pub Uuid);

/// A picture for the system. Dots of the screen, four bytes each: red, green and blue as they come through their own alpha,
/// then that.
#[derive(Clone, Default)]
pub struct Still {
    pub wide: usize,
    pub high: usize,
    pub dots: Vec<u8>,
}

/// Left, top, right, bottom on the screen, in real pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Room {
    pub fn wide(self) -> i32 {
        self.right - self.left
    }

    pub fn high(self) -> i32 {
        self.bottom - self.top
    }

    pub fn any(self) -> bool {
        self.wide() > 0 && self.high() > 0
    }

    /// So many dots.
    pub fn area(self) -> i64 {
        if self.any() { i64::from(self.wide()) * i64::from(self.high()) } else { 0 }
    }

    pub fn moved(self, x: i32, y: i32) -> Self {
        Self { left: self.left + x, top: self.top + y, right: self.right + x, bottom: self.bottom + y }
    }

    pub fn cut(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    pub fn middle(self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }

    pub fn holds(self, (x, y): (i32, i32)) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// A program as it runs now. Its name is what it says of itself, and any other can say the same. Opened again it is another one,
/// also with the same number, for the system gives those out again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Program {
    pub process: u32,
    pub since: u64,
}

/// Programs of which one window is lent and never all of them, by the file that runs or by what a Mac calls them: browsers,
/// what keeps passwords, terminals, what looks after the system and Nova, and what has a whole other computer in its window.
/// The folders are among them, because the old settings of Windows stand in the same program.
/// Not checked at their makers, and lent whole if they are called otherwise: `termius`, `mobaxterm`, `vmconnect`, `parsecd`,
/// `virtualboxvm`, `teamviewer`, `vmware` and `vmplayer` on Windows, `com.dashlane` and `com.markmcguill.strongbox` on a Mac.
#[cfg(any(windows, target_os = "macos", test))]
const ONE_BY_ONE: &str = if cfg!(target_os = "macos") {
    "\
    com.google.chrome org.chromium com.apple.safari com.apple.safaritechnologypreview com.microsoft.edgemac \
    com.brave.browser org.mozilla io.gitlab.librewolf-community net.librewolf company.thebrowser com.operasoftware \
    com.vivaldi com.duckduckgo com.kagi app.zen-browser ai.perplexity.comet com.openai.atlas org.torproject \
    net.waterfox ru.yandex net.imput.helium com.1password com.agilebits com.bitwarden org.keepassxc org.keepassx \
    com.apple.passwords com.apple.keychainaccess com.dashlane com.lastpass me.proton.pass com.nordsec.nordpass \
    in.sinew.enpass-desktop com.keepersecurity com.markmcguill.strongbox com.apple.terminal com.googlecode.iterm2 \
    com.mitchellh.ghostty net.kovidgoyal.kitty org.alacritty com.github.wez.wezterm dev.warp co.zeit.hyper org.tabby \
    com.raphaelamorim.rio com.termius-dmg.mac com.apple.finder com.apple.scripteditor2 com.apple.activitymonitor \
    com.apple.diskutility com.apple.systempreferences com.apple.systemsettings app.trysequence.nova com.microsoft.rdc \
    com.apple.screensharing com.parallels com.vmware.fusion org.virtualbox com.teamviewer com.philandro.anydesk \
    com.utmapp tv.parsec com.carriez.rustdesk com.nomachine com.citrix com.p5sys.jump com.lemonmojo com.devolutions"
} else {
    "\
    chrome chromium msedge msedgewebview2 brave firefox opera opera_gx vivaldi arc zen librewolf waterfox floorp \
    thorium duckduckgo browser comet atlas dia iexplore 1password bitwarden keepassxc keepass dashlane lastpass \
    protonpass nordpass enpass keeperpasswordmanager roboform windowsterminal openconsole conhost cmd powershell \
    powershell_ise pwsh wsl mintty alacritty wezterm-gui kitty ghostty rio warp hyper tabby putty conemu conemu64 \
    mobaxterm termius systemsettings explorer control mmc regedit taskmgr credwiz rundll32 applicationframehost nova \
    mstsc msrdc msrdcw vmconnect vmware vmplayer virtualboxvm anydesk teamviewer parsecd rustdesk"
};

/// `file`: its name without the folder on Windows, and what the system calls it on a Mac. Never what it says of itself.
#[cfg(any(windows, target_os = "macos", test))]
fn one_by_one(file: &str) -> bool {
    let file = file.to_lowercase();
    if cfg!(target_os = "macos") {
        // `com.google.Chrome.beta` is one too.
        return ONE_BY_ONE
            .split(' ')
            .any(|it| file.strip_prefix(it).is_some_and(|more| more.is_empty() || more.starts_with(['.', '-'])));
    }
    ONE_BY_ONE.split(' ').any(|it| it == file.strip_suffix(".exe").unwrap_or(&file))
}

/// A window that a person could lend.
#[derive(Clone, Debug, PartialEq)]
pub struct Open {
    pub id: WindowId,
    pub name: String,
    pub program: String,
    /// Which running one that is, where all of its windows can be lent at once.
    pub of: Option<Program>,
    pub size: (i32, i32),
    /// Why it cannot be lent, in plain words.
    pub no: Option<&'static str>,
}

/// A program that is on this computer, whether it runs or not.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub name: String,
    /// What the person would press to open it: a shortcut of the start menu, or a program of a Mac.
    pub file: std::path::PathBuf,
    /// The program that runs then.
    pub runs: std::path::PathBuf,
    /// Whether all of its windows can be lent at once.
    pub whole: bool,
}

/// Those that a person can open. It reads the disk, so never on the thread of a window.
pub fn installed() -> Vec<Installed> {
    sys::installed()
}

/// Opens it as its person would, but not in front of what they do where the system allows that. The system is never made to
/// ask them for more rights. It waits for the system, so never on the thread of a window.
pub fn starts(it: &Installed) -> Result<(), String> {
    sys::starts(it)
}

/// Whether this window belongs to that program, by the file that runs and not by what it says of itself.
pub fn is_of(window: WindowId, it: &Installed) -> bool {
    sys::is_of(window, it)
}

/// The one program that an agent means by these words. When none fits, or several do, nothing is opened.
pub fn meant_program<'a>(all: &'a [Installed], words: &str) -> Option<&'a Installed> {
    type Way<'a> = &'a dyn Fn(&[String]) -> bool;
    let split = |it: &str| it.to_lowercase().split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    let words = split(words);
    let within = |a: &[String], b: &[String]| a.iter().all(|it| b.contains(it));
    let ways: [Way; 3] = [
        &|name| name == words,
        &|name| within(&words, name),
        // "Microsoft Excel" is Excel, and a whole sentence is nothing.
        &|name| within(name, &words) && words.len() <= name.len() + 1,
    ];
    let fits = |way: &Way| {
        let all: Vec<_> =
            all.iter().filter(|it| Some(split(&it.name)).is_some_and(|it| !it.is_empty() && way(&it))).collect();
        (!all.is_empty()).then_some(all)
    };
    match ways.iter().find_map(fits).filter(|_| !words.is_empty())?[..] {
        [one] => Some(one),
        _ => None,
    }
}

/// Whether any window at all fits these words, also one of several and one that cannot be lent.
pub fn fits_any(open: &[Open], words: &str) -> bool {
    fitting(open, words).is_some()
}

/// The one window that an agent means by these words: by its name, by its program, or by all of the words in both. When
/// none fits, or several do, the person has to choose.
pub fn meant<'a>(open: &'a [Open], words: &str) -> Option<&'a Open> {
    match fitting(open, words)?[..] {
        [one] if one.no.is_none() => Some(one),
        _ => None,
    }
}

fn fitting<'a>(open: &'a [Open], words: &str) -> Option<Vec<&'a Open>> {
    type Way<'a> = &'a dyn Fn(&str, &str) -> bool;
    let words = words.trim().to_lowercase();
    let ways: [Way; 4] = [
        &|name, _| name == words,
        &|_, program| program == words,
        &|name, _| name.contains(&words),
        &|name, program| words.split_whitespace().all(|word| name.contains(word) || program.contains(word)),
    ];
    let fits = |way: &Way| {
        let all = open.iter().filter(|it| way(&it.name.to_lowercase(), &it.program.to_lowercase()));
        Some(all.collect::<Vec<_>>()).filter(|all| !all.is_empty())
    };
    ways.iter().find_map(fits).filter(|_| !words.is_empty())
}

/// Who has the window. The person takes it from an agent by touching it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Holder {
    #[default]
    Nobody,
    Agent(Uuid),
    Person,
}

/// What a lent window tells Nova. It comes on any thread.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Held(Holder),
    /// What the agent does now.
    Step(String),
    /// What it has in front of it, while `Windows::follow` asks for that: a PNG with every password black, and where in it
    /// was pressed last.
    Before {
        png: Vec<u8>,
        press: Option<[f64; 2]>,
    },
    /// This step needs the person's mouse, and waits for their yes. `None` when that is over.
    Mouse(Option<String>),
    YourTurn(String),
    /// It does this in three seconds, unless the person stops it: it goes to others, or is gone for good. `None` when that
    /// is over.
    Soon(Option<String>),
    Name(String),
    /// It was made small, or is back. While it is small Windows shows it as it was then.
    Small(bool),
    /// The system does not let Nova show it any more, or does again. Only a Mac can say so.
    Unseen(bool),
    /// The lend is over, and why.
    Gone(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// `all`: also what is scrolled out of sight.
    Look { all: bool },
    /// JavaScript with the helpers of `nova-host/src/window.md`.
    Run { program: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub by: Uuid,
    pub want: Want,
    pub limit: Duration,
}

/// How an ask came to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Done,
    /// The text says what and why.
    Failed,
    TimeOver,
    /// The person has the window.
    Taken,
    YourTurn,
    /// Whoever asked wanted it to end.
    Cut,
    /// The screen is locked, so nobody could see or stop it.
    Locked,
    /// The window is closed or its program died.
    Gone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub end: End,
    /// For the agent.
    pub text: String,
    /// PNG in base64.
    pub pictures: Vec<String>,
    /// What the window looked like for the talk, not for the model. PNG in base64.
    pub seen: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_a_terminal_and_what_keeps_passwords_are_lent_window_by_window() {
        let (never, whole): (&[_], &[_]) = if cfg!(target_os = "macos") {
            (
                &[
                    "com.google.Chrome.beta",
                    "org.mozilla.firefox",
                    "com.nordsec.nordpass",
                    "com.apple.finder",
                    "com.microsoft.rdc.macos",
                    "com.parallels.desktop.console",
                    "com.utmapp.UTM",
                ],
                &["com.microsoft.Excel", "com.google.chromecast"],
            )
        } else {
            (
                &["Chrome.exe", "firefox.EXE", "Bitwarden.exe", "WindowsTerminal.exe", "ConEmu64.exe", "mstsc.exe"],
                &["EXCEL.EXE", "chromecast.exe"],
            )
        };
        assert!(never.iter().all(|it| one_by_one(it)));
        assert!(!whole.iter().any(|it| one_by_one(it)));
        assert_eq!(ONE_BY_ONE, ONE_BY_ONE.to_lowercase(), "they are looked for in small letters");
    }

    #[test]
    fn a_program_is_found_by_what_an_agent_calls_it_only_when_no_other_fits() {
        let one = |name: &str| Installed { name: name.into(), file: name.into(), runs: name.into(), whole: true };
        let all =
            ["Excel", "Word", "Adobe Photoshop 2026", "Visual Studio 2026", "Visual Studio Code", "Notes"].map(one);
        let found = |words: &str| meant_program(&all, words).map(|it| &*it.name);
        assert_eq!(found("excel"), Some("Excel"));
        assert_eq!(found("Microsoft Word"), Some("Word"));
        assert_eq!(found("photoshop"), Some("Adobe Photoshop 2026"));
        assert_eq!(found("Visual Studio Code"), Some("Visual Studio Code"));
        for words in ["Visual Studio", "cel", "", " ", "my notes of today", "Calendar"] {
            assert_eq!(found(words), None, "{words}");
        }
    }

    #[test]
    fn a_window_is_found_by_what_an_agent_calls_it_only_when_no_other_fits() {
        let one = |n, name: &str, program: &str, no| Open {
            id: WindowId(n),
            name: name.into(),
            program: program.into(),
            of: None,
            size: (9, 9),
            no,
        };
        let open = [
            one(1, "Invoices 2026", "Ledger", None),
            one(2, "Invoices 2025", "Ledger", None),
            one(3, "Notes", "Paper", None),
            one(4, "Paper planes", "Browser", None),
            one(5, "Setup", "Installer", Some("no")),
        ];
        let found = |words: &str| meant(&open, words).map(|it| it.id.0);
        assert_eq!(found("invoices 2026"), Some(1));
        assert_eq!(found("Ledger 2025"), Some(2));
        assert_eq!(found("paper"), Some(3), "its program is called just that");
        assert_eq!(found("planes"), Some(4));
        for words in ["Invoices", "Ledger", "Setup", "Calendar", "", "  "] {
            assert_eq!(found(words), None, "{words}");
        }
    }
}
