//! How a program knows where it lies, and which version counts. Nothing here knows any kit: both windows use it, each with
//! its own way to be the only one and to show a line.

use std::cell::Cell;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::sleep;
use std::time::Duration;

use nova_model::Ms;
use nova_setup::{Fault, HANDED, Home, Id, No, Only, Places, Source, Start, Trial, Version, get, known_as};

/// The first look for a new version leaves the start alone.
const FIRST: Duration = Duration::from_secs(60);
const AGAIN: Duration = Duration::from_secs(3600);

/// Said by `tools/pack.py`.
const PACKED: bool = option_env!("NOVA_PACKED").is_some();

/// What a window that lies in its place knows about it.
pub struct Here {
    home: Home,
    me: PathBuf,
    /// The version that this window is.
    id: Id,
    args: Vec<OsString>,
}

/// One for the whole program, because the system asks the program and not a window.
static HERE: OnceLock<Here> = OnceLock::new();
/// Why it is not in its place, and what to do.
static OUT: OnceLock<String> = OnceLock::new();
static CHANGES: OnceLock<Vec<OsString>> = OnceLock::new();

/// What the line at the bottom says about versions.
#[derive(Default)]
pub enum Line {
    #[default]
    Nothing,
    /// This one waits. A press and it is the window.
    Ready(Version),
    /// Something was offered and not taken, and why. `long`: for a day by now.
    Refused { why: String, long: bool },
    /// There is no room for it on the disk.
    Full(String),
}

/// How far the look for a newer version is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// None since Nova began.
    #[default]
    Not,
    Looks,
    /// One is there, and on its way here: so much of it, in percent.
    Comes(Version, u8),
    /// Nobody answered.
    Away,
    Looked(Ms),
}

/// What is left to do.
pub enum Begun {
    /// Show the window. With a place, when this program has one.
    Window(Option<&'static Here>),
    /// The person takes it off this computer. Without a question when that was asked already, and then `work` says whether
    /// their work goes too.
    Off { home: Home, quiet: bool, work: bool },
    /// Everything is done already.
    Done(ExitCode),
}

/// Whether a program that was started like this belongs into its place.
pub fn settles(args: &[String]) -> bool {
    (PACKED || Places::is_try()) && !args.iter().any(|a| a == "--portable" || a == "--data")
}

/// Whether another Nova opened this one. It leaves nobody to answer, and starts it from its own place and in its own
/// folder. One that has its work elsewhere starts a Mac's newer copy from anywhere, with the name of that folder.
pub fn is_handed(args: &[String]) -> bool {
    if !super::known::unheard() {
        return false;
    }
    if !settles(args) {
        return cfg!(target_os = "macos");
    }
    let Some(home) = Places::here().map(Home::new) else { return false };
    std::env::current_exe().is_ok_and(|me| std::env::current_dir().is_ok_and(|at| handed(&home, &me, &at)))
}

fn handed(home: &Home, me: &Path, at: &Path) -> bool {
    let real = |it: &Path| nova_model::files::real(it).ok();
    real(at).is_some_and(|at| real(&home.places.root) == Some(at)) && home.is_home(me).unwrap_or(false)
}

/// Before anything else of the window: is this the program that should show it? `only` makes the way to be the only one.
pub fn begin<O: Only>(args: &[String], only: impl Fn(&Places) -> O) -> Result<Begun, String> {
    if !settles(args) {
        return Ok(Begun::Window(None));
    }
    let home = Home::new(Places::here().ok_or("There is no folder for programs on this computer.")?);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    known_as(&home.places);
    if args.first().is_some_and(|a| a == "off") {
        let has = |word: &str| args.iter().any(|a| a == word);
        return Ok(Begun::Off { home, quiet: has("--quiet"), work: has("--work") });
    }
    if args.first().is_some_and(|a| a == "updates") {
        let on = args.get(1).is_none_or(|a| a != "off");
        return home.look_or_not(on).map_err(|e| e.to_string()).map(|()| Begun::Done(ExitCode::SUCCESS));
    }
    let trial = Trial::of(&me);
    let version = trial.map_or_else(built, |t| t.version);
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    #[cfg(windows)]
    let _waits = (!home.is_watched(&me)).then(|| super::waits::says(super::waits::OPENS));
    match home.begin(&me, version, &args, &only(&home.places)) {
        Ok(Start::Here) => {}
        Ok(Start::Gone) => {
            return Ok(Begun::Done(ExitCode::from(HANDED * u8::from(home.is_home(&me).unwrap_or(false)))));
        }
        // Better a window from here than none.
        Err(why) => {
            eprintln!("{why}");
            OUT.get_or_init(|| no_place(&why));
            return Ok(Begun::Window(None));
        }
    }
    match trial.and_then(|t| t.fault) {
        Some(Fault::Ends) => return Ok(Begun::Done(ExitCode::FAILURE)),
        Some(Fault::NoWindow) => sleep(Duration::from_secs(3600)),
        Some(Fault::Dies) | None => {}
    }
    let id = home.now().ok().and_then(|now| now.now).ok_or("Nova is not in its place any more.")?;
    // They took it off with their work, that was cut off, and now they opened it again.
    std::thread::spawn(|| {
        if let Some(places) = Places::here()
            && let Err(why) = Home::new(places).rest_goes(super::off::keys)
        {
            eprintln!("{why}");
        }
    });
    Ok(Begun::Window(Some(HERE.get_or_init(|| Here { home, me, id, args }))))
}

fn no_place(why: &io::Error) -> String {
    if why.kind() == io::ErrorKind::StorageFull {
        return "The disk is too full to install Nova. Make room and open it again".into();
    }
    format!("Nova could not be installed: {}", why.to_string().trim_end_matches('.'))
}

pub fn stays_out() -> Option<&'static str> {
    OUT.get().map(String::as_str)
}

/// What this one is. In a try it may say that it is another.
pub fn mine() -> Version {
    here().map_or_else(built, |it| it.id.version)
}

pub fn built() -> Version {
    env!("CARGO_PKG_VERSION").parse().expect("a version with three numbers")
}

impl Here {
    /// For the next window that asks.
    pub fn said(&self) -> Option<String> {
        self.home.said()
    }

    /// For the first window of a newer version.
    pub fn is_new(&self) -> Option<Version> {
        self.home.is_new()
    }

    /// One that showed no window here, and whether these words for the person are about that.
    pub fn is_bad(&self, words: Option<&str>) -> Option<(Version, bool)> {
        let bad = self.home.is_bad()?;
        Some((bad, words == Some(&*nova_setup::went_back(bad, self.id.version))))
    }

    /// The window is there.
    pub fn shown(&self) {
        if let Err(why) = self.home.shown(&self.me) {
            eprintln!("{why}");
        }
    }

    /// The same because the person pressed it at another computer, which counts also where updates are off.
    pub fn take_asked(&self) -> io::Result<()> {
        self.home.clone().asked().take()?;
        self.take()
    }

    /// The version that waits is the one from now on. The window closes next, and `after` opens the other.
    pub fn take(&self) -> io::Result<()> {
        if !self.home.take()? && !self.is_old() {
            return Err(io::Error::other("No update is ready."));
        }
        let args = self.args.iter().map(|it| it.to_string_lossy().into_owned());
        CHANGES.get_or_init(|| crate::lost::words(args).into_iter().map(OsString::from).collect());
        Ok(())
    }

    /// A launch while only the tray remains is a fresh start, including any update waiting on disk.
    pub fn replaces(&self, args: &[String], alone: bool) -> bool {
        if self.is_old() || alone && self.home.take().unwrap_or(false) {
            CHANGES.get_or_init(|| super::known::on(args.to_vec()).into_iter().map(OsString::from).collect());
            return true;
        }
        false
    }

    pub fn data(&self) -> PathBuf {
        self.home.places.data.clone()
    }

    /// What starts the engine. Not the door: that one makes room for the next version, and an engine runs for days.
    pub fn program(&self) -> PathBuf {
        // On a Mac the program is a folder, and only a file runs.
        nova_setup::exe(&self.home.program(self.id))
    }

    /// The one that the list of programs starts as well. It stays where it is when a new version comes.
    fn always(&self) -> PathBuf {
        let door = nova_setup::exe(&self.home.door());
        if door.is_file() { door } else { self.program() }
    }

    /// Nova ends and goes from this computer, and `work` with it. A program of its own does it, because this one ends too.
    pub fn goes(&self, work: bool) -> io::Result<()> {
        let mut run = std::process::Command::new(self.always());
        run.args(["off", "--quiet"]).args(work.then_some("--work")).current_dir(std::env::temp_dir());
        // Without a console on Windows.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut run, 0x0800_0000);
        run.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
        nova_first::alone(|| run.spawn()).map(|_| ())
    }

    /// Whether another version counts now.
    pub fn is_old(&self) -> bool {
        self.home.now().is_ok_and(|now| now.now.is_some_and(|id| id != self.id))
    }
}

/// The last thing this program does. Everything is kept. When it makes room, the version that counts opens now; the old
/// window stays in sight until the new one is there, so nobody looks at an empty place.
pub fn after<O: Only>(only: impl Fn(&Places) -> O) {
    let (Some(here), Some(args)) = (HERE.get(), CHANGES.get()) else { return };
    let only = only(&here.home.places);
    only.release();
    #[cfg(windows)]
    let _waits = super::waits::says(super::waits::CHANGES);
    let open = || -> io::Result<()> {
        if here.home.start(&here.me, args, &only)? == Start::Here {
            only.release();
            // The new one did not work. This program has closed its window already, so the same one starts again.
            here.home.open(args)?;
        }
        Ok(())
    };
    if let Err(why) = open() {
        eprintln!("{why}");
    }
}

/// Where a Nova that has settled down keeps its work, for a program that is started without its window.
pub fn data() -> Option<PathBuf> {
    (PACKED || Places::is_try()).then(Places::here).flatten().map(|places| places.data)
}

/// What another program calls to work with this Nova.
pub fn command() -> PathBuf {
    here().map(Here::always).or_else(|| std::env::current_exe().ok()).unwrap_or_else(|| "nova".into())
}

/// Whether new versions come by themselves. Nothing when there is no place they could come from.
pub fn looks() -> Option<bool> {
    let home = &here()?.home;
    Source::of(home).map(|_| home.looks())
}

pub fn look_or_not() {
    if let (Some(looks), Some(here)) = (looks(), here())
        && let Err(why) = here.home.look_or_not(!looks)
    {
        eprintln!("{why}");
    }
}

/// What the key store calls the passwords for pages. A try has its own and never those of the person.
pub fn sites() -> String {
    let own = Places::is_try().then(Places::here).flatten().map(|places| format!(".{}", places.name));
    format!("nova.sites.v1{}", own.unwrap_or_default())
}

pub fn here() -> Option<&'static Here> {
    HERE.get()
}

<<<<<<< the-base
||||||| ffdb144dc2
/// In a try the folder of the try says it: two lines, the address and the key.
fn source(home: &Home) -> Option<Source> {
    let said = Places::is_try().then(|| std::fs::read_to_string(home.places.data.with_file_name("source")).ok());
    let said = said.flatten().unwrap_or_else(|| format!("{FROM}\n{KEY}"));
    let (from, key) = said.trim_end().split_once('\n')?;
    Some(Source { from: from.into(), key: bytes(key)? })
}

=======
/// In a try the folder of the try says it: two lines, the address and the key.
pub(super) fn source(home: &Home) -> Option<Source> {
    let said = Places::is_try().then(|| std::fs::read_to_string(home.places.data.with_file_name("source")).ok());
    let said = said.flatten().unwrap_or_else(|| format!("{FROM}\n{KEY}"));
    let (from, key) = said.trim_end().split_once('\n')?;
    Some(Source { from: from.into(), key: bytes(key)? })
}

>>>>>>> as-it-was
/// One day of these, and the person hears of it: nothing new came. That the disk is full is said at once.
fn refuses(no: &No) -> bool {
    !matches!(no, No::Away(_) | No::Older(_) | No::Full)
}

impl Line {
    /// What a look brought. What lies ready stays so when the next one goes wrong.
    pub fn takes(&mut self, new: Self) {
        if !matches!((&*self, &new), (Self::Ready(_), Self::Refused { .. } | Self::Full(_))) {
            *self = new;
        }
    }
}

/// A window opened during a download gets its result. One opened later starts a fresh check.
pub fn look<T>(here: &Here, windows: Receiver<(T, bool)>, show: impl Fn(&T, Look, Option<Line>)) {
    let Some(source) = Source::of(&here.home) else { return };
    let Ok((mut window, check)) = windows.recv() else { return };
    if !check
        && !Places::is_try()
        && let Ok((newer, _)) = windows.recv_timeout(FIRST)
    {
        window = newer;
    }
    loop {
        if here.home.looks() {
            show(&window, Look::Looks, None);
        }
        let was = Cell::new(None);
        let comes = |version, part| {
            if was.replace(Some(part)) != Some(part) {
                show(&window, Look::Comes(version, part), None);
            }
        };
        let looked = source.watch(&here.home, &get, &sleep, &comes);
        // Nobody who answered does not end a day in which nothing could be taken.
        let refuses = looked.as_ref().is_err_and(refuses);
        let long = !matches!(looked, Err(No::Away(_))) && here.home.refused(refuses, std::time::SystemTime::now());
        if let Err(why) = &looked {
            eprintln!("{why}");
        }
        let at = crate::nova::now();
        let (how, line) = match looked {
            Ok(Some(version)) => (Look::Looked(at), Some(Line::Ready(version))),
            // An older one is not taken, and that is nothing to tell anybody.
            Ok(None) | Err(No::Older(_)) => (Look::Looked(at), Some(Line::Nothing)),
            // Nobody has to do anything about a line that is down, and what waits here already goes on waiting.
            Err(No::Away(_)) => (Look::Away, None),
            Err(no @ No::Full) => (Look::Looked(at), Some(Line::Full(no.to_string()))),
            Err(no) => (Look::Looked(at), Some(Line::Refused { why: no.to_string(), long })),
        };
        // An explicit check can arrive while a previous one is finishing with updates off.
        let mut again = false;
        for (newer, check) in windows.try_iter() {
            window = newer;
            again |= check;
        }
        if again {
            continue;
        }
        show(&window, how, line);
        match windows.recv_timeout(AGAIN) {
            Ok((newer, _)) => window = newer,
            Err(RecvTimeoutError::Timeout) => (),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::super::{Said, shown};
    use super::*;

    /// This window has a place, and new versions could come to it. Nobody is asked: no look begins.
    pub fn here_for_a_test(s: &crate::tests::Screen) {
        let folder = s.folder().join("place");
        // SAFETY: each test is a program of its own.
        unsafe { std::env::set_var("NOVA_SETUP_TRY", &folder) };
        let home = Home::new(Places::here().unwrap());
        std::fs::create_dir_all(&home.places.root).unwrap();
        std::fs::write(folder.join("source"), format!("http://127.0.0.1:9/\n{}\n", "00".repeat(32))).unwrap();
        let id = Id { version: built(), sum: [0; 4] };
        HERE.get_or_init(|| Here { home, me: PathBuf::new(), id, args: Vec::new() });
    }

    #[test]
    fn why_it_is_not_in_its_place_is_said_with_what_to_do() {
        let full = no_place(&io::ErrorKind::StorageFull.into());
        assert_eq!(full, "The disk is too full to install Nova. Make room and open it again");
        let other = no_place(&io::Error::other("Another program lies in there, so Nova cannot go there."));
        assert_eq!(other, "Nova could not be installed: Another program lies in there, so Nova cannot go there");
    }

    #[test]
    fn a_day_counts_all_that_hinders_an_update_and_what_lies_ready_outlasts_it() {
        for no in [No::Signature, No::Garbled, No::Endless, No::Later, No::Other, No::Disk("no right to".into())] {
            assert!(refuses(&no), "{no}");
        }
        for no in [No::Away("nobody".into()), No::Older(built()), No::Full] {
            assert!(!refuses(&no), "{no}");
        }
        let refused = || Line::Refused { why: "x".into(), long: false };
        let mut line = Line::Ready(built());
        line.takes(refused());
        line.takes(Line::Full("x".into()));
        assert!(matches!(line, Line::Ready(_)), "it is still on the disk");
        line.takes(Line::Nothing);
        line.takes(refused());
        assert!(matches!(line, Line::Refused { .. }));
    }

    /// Not only while a version is new: an older file that somebody opens later hands its words on as well.
    #[test]
    fn only_a_nova_that_another_one_opened_goes_on_with_the_words_of_that_one() {
        let folder = tempfile::tempdir().unwrap();
        // SAFETY: each test is a program of its own.
        unsafe { std::env::set_var("NOVA_SETUP_TRY", folder.path()) };
        let home = Home::new(Places::here().unwrap());
        let mine = nova_setup::exe(&home.program(Id { version: built(), sum: [0; 4] }));
        let other = folder.path().join("downloaded");
        std::fs::create_dir_all(mine.parent().unwrap()).unwrap();
        std::fs::write(&mine, "").unwrap();
        std::fs::write(&other, "").unwrap();
        let mine = nova_model::files::real(mine).unwrap();
        assert!(handed(&home, &mine, &home.places.root));
        assert!(!handed(&home, &mine, folder.path()), "somebody typed it, though an update may have stopped halfway");
        assert!(!handed(&home, &other, &home.places.root), "it was never put there");
    }

    #[test]
    fn enabling_updates_wakes_the_check_in_the_open_window() {
        use std::io::{Read, Write};
        let folder = tempfile::tempdir().unwrap();
        // SAFETY: each test is a program of its own.
        unsafe { std::env::set_var("NOVA_SETUP_TRY", folder.path()) };
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let home = Home::new(Places::here().unwrap());
        std::fs::create_dir_all(&home.places.root).unwrap();
        let source = format!("http://{}/\n{}\n", server.local_addr().unwrap(), "00".repeat(32));
        std::fs::write(folder.path().join("source"), source).unwrap();
        home.look_or_not(false).unwrap();
        let mut s = crate::tests::Screen::new();
        let id = Id { version: built(), sum: [0; 4] };
        HERE.get_or_init(|| Here { home, me: std::env::current_exe().unwrap(), id, args: Vec::new() });
        // Wait for the first pass while off, so a slow first check cannot pass for a wake.
        let state = s.window.nova.my::<Said>();
        state.shown = false;
        state.line = Line::Refused { why: "first pass".into(), long: false };
        shown(&mut s.window.nova);
        s.until("first check finished", |s| matches!(s.window.nova.see::<Said>().line, Line::Nothing));
        assert_eq!(server.accept().unwrap_err().kind(), io::ErrorKind::WouldBlock);
        s.press("#settings");
        s.window.ui.scroll_into_view(s.one("#newer"), stencil_ui::ScrollBlock::Center);
        s.run(350.0);
        s.press("#newer");
        assert_eq!(looks(), Some(true));
        let away = |s: &crate::tests::Screen| {
            let Ok((mut stream, _)) = server.accept() else { return false };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut line = [0; 16];
            stream.read_exact(&mut line).unwrap();
            assert_eq!(&line, b"GET /latest.txt ");
            assert_eq!(s.window.nova.see::<Said>().look, Look::Looks, "one sees that it looks");
            stream.write_all(b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n").unwrap();
            true
        };
        s.until("a check without reopening Nova", away);
        s.until("that nobody answered", |s| s.text().contains("No connection. Nova tries again by itself"));

        // What waits here already goes on waiting when the line is down.
        s.press("#newer-look");
        s.window.nova.my::<Said>().line = Line::Ready(Version(9, 0, 1));
        s.until("the next check", away);
        s.until("its end", |s| s.window.nova.see::<Said>().look == Look::Away);
        s.run(48.0);
        assert_eq!((s.says("#ready"), s.says("#newer-opens")), ("Update".into(), "Update".into()));
        assert!(s.says(".foot-news").starts_with("Nova 9.0.1 is ready"));
        s.window.nova.my::<Said>().line = Line::Nothing;
        s.window.nova.my::<Said>().look = Look::Looked(crate::nova::now());
        s.run(48.0);
        assert_eq!(s.says(".update-stands"), "You have the newest versionChecked just now");
        s.shots("updates", &[(1440.0, 900.0), (480.0, 800.0)], 300.0);
    }

    /// The list that people get lags behind a version that somebody has already. Both said that as if it was a fault.
    #[test]
    fn a_list_that_is_older_than_this_nova_is_no_news() {
        use std::io::{Read, Write};
        let folder = tempfile::tempdir().unwrap();
        // SAFETY: each test is a program of its own.
        unsafe { std::env::set_var("NOVA_SETUP_TRY", folder.path()) };
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let home = Home::new(Places::here().unwrap());
        let id = Id { version: built(), sum: [0; 4] };
        let program = nova_setup::exe(&home.program(id));
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(program, "").unwrap();
        let key = [7; 32];
        let public: String = nova_setup::public(&key).iter().map(|b| format!("{b:02x}")).collect();
        let source = format!("http://{}/\n{public}\n", server.local_addr().unwrap());
        std::fs::write(folder.path().join("source"), source).unwrap();
        let list = nova_setup::signed(br#"{"version":"0.0.1","made":0,"files":[]}"#, &key);
        let (asked, asks) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for stream in server.incoming() {
                let (mut stream, mut heard) = (stream.unwrap(), vec![]);
                while !heard.ends_with(b"\r\n\r\n") {
                    let mut one = [0];
                    stream.read_exact(&mut one).unwrap();
                    heard.push(one[0]);
                }
                let _ = asked.send(String::from_utf8(heard).unwrap().lines().next().unwrap().to_owned());
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", list.len())
                    .unwrap();
                stream.write_all(&list).unwrap();
            }
        });
        let mut s = crate::tests::Screen::new();
        HERE.get_or_init(|| Here { home, me: std::env::current_exe().unwrap(), id, args: Vec::new() });
        s.window.nova.my::<Said>().shown = false;
        shown(&mut s.window.nova);
        s.until("the look", |s| matches!(s.window.nova.see::<Said>().look, Look::Looked(_)));
        s.run(48.0);
        assert!(s.all(".foot-news").is_empty(), "{}", s.says(".foot-news"));
        s.press("#settings");
        s.until("the settings", |s| !s.all("#newer-look").is_empty());
        assert_eq!(s.says(".update-stands"), "You have the newest versionChecked just now");
        assert!(asks.try_iter().all(|it| it.starts_with("GET /latest.txt ")), "nothing is fetched");
    }

    #[test]
    fn whether_it_looks_for_new_versions_is_a_switch_where_they_can_come_from() {
        let folder = tempfile::tempdir().unwrap();
        // SAFETY: each test is a program of its own.
        unsafe { std::env::set_var("NOVA_SETUP_TRY", folder.path()) };
        let mut s = crate::tests::Screen::new();
        s.press("#settings");
        s.until("the settings", |s| s.text().contains("Your work is kept in"));
        assert!(s.all("#newer").is_empty(), "this one has no place, so nothing can come");
        assert!(s.text().contains("This copy does not update itself") && s.all("#newer-look").is_empty());
        assert_eq!(s.says("#newer-gets"), "Get the newest");
        assert!(s.text().contains(concat!("Nova ", env!("CARGO_PKG_VERSION"))));

        let home = Home::new(Places::here().unwrap());
        std::fs::create_dir_all(&home.places.root).unwrap();
        std::fs::write(folder.path().join("source"), format!("http://127.0.0.1:9/\n{}\n", "00".repeat(32))).unwrap();
        let id = Id { version: built(), sum: [0; 4] };
        HERE.get_or_init(|| Here { home, me: PathBuf::new(), id, args: Vec::new() });
        s.window.nova.my::<Said>();
        s.until("the switch", |s| !s.all("#newer").is_empty());
        s.window.ui.scroll_into_view(s.one("#newer"), stencil_ui::ScrollBlock::Center);
        s.window.nova.my::<Said>().line = Line::Ready(built());
        s.run(500.0);
        assert!(!s.all("#ready").is_empty());
        s.shot("update-ready");
        for on in [false, true] {
            s.press("#newer");
            assert_eq!(looks(), Some(on));
            assert!(s.all("#ready").is_empty(), "a stale offer must not close the window");
            if !on {
                s.shot("update-off")
            }
            let it = s.one("#newer");
            assert_eq!(
                s.window.ui.attr(it, "aria-checked").and_then(|it| it.text()).as_deref(),
                Some(if on { "true" } else { "false" })
            );
        }
    }

    /// The work goes only when that was chosen, and the button says so before it is pressed.
    #[test]
    fn with_the_switch_the_button_says_that_the_work_goes_too() {
        let folder = tempfile::tempdir().unwrap();
        // SAFETY: each test is a program of its own.
        unsafe { std::env::set_var("NOVA_SETUP_TRY", folder.path()) };
        let id = Id { version: built(), sum: [0; 4] };
        HERE.get_or_init(|| Here {
            home: Home::new(Places::here().unwrap()),
            me: PathBuf::new(),
            id,
            args: Vec::new(),
        });
        let mut s = crate::tests::Screen::new();
        s.press("#settings");
        s.until("the settings", |s| !s.all("#take-off").is_empty());
        s.window.ui.scroll_into_view(s.one("#take-off"), stencil_ui::ScrollBlock::Center);
        s.run(500.0);
        s.press("#take-off");
        s.until("what goes", |s| s.says(".settings-goes").starts_with("Your work stays ("));
        s.run(500.0);
        assert_eq!(s.says("#takes-off"), "Take Nova off", "off, until somebody wants it");
        let (page, last) = (s.rect(s.one(".set-page")), s.rect(s.one("#takes-off")));
        assert!(last[1] + last[3] <= page[1] + page[3], "whoever presses sees what goes: {last:?} in {page:?}");
        let warns = "No undo";
        assert!(!s.says(".set-page").contains(warns));
        for (says, work) in [("Take Nova off and delete my work", "goes"), ("Take Nova off", "stays")] {
            s.press("#take-work");
            s.run(200.0);
            assert_eq!(s.says("#takes-off"), says);
            assert!(s.says(".settings-goes").contains(&format!("Your work {work} (")), "{}", s.says(".settings-goes"));
            assert_eq!(
                s.says(".set-page").contains(warns),
                work == "goes",
                "what is lost stands there when it would be"
            );
            let (page, last) = (s.rect(s.one(".set-page")), s.rect(s.one("#takes-off")));
            assert!(last[1] + last[3] <= page[1] + page[3], "{last:?} in {page:?}");
        }
        // A screen reader presses what lies out of sight as well, and that counts once.
        s.window.ui.scroll_into_view(s.one("[aria-label='Tab finishes the word']"), stencil_ui::ScrollBlock::Center);
        s.run(500.0);
        let (page, it) = (s.rect(s.one(".set-page")), s.rect(s.one("#take-work")));
        assert!(it[1] > page[1] + page[3], "{it:?} in {page:?}");
        use stencil_ui::a11y::{
            self,
            accesskit::{Action, ActionRequest, TreeId},
        };
        let it = a11y::node_id(s.one("#take-work"));
        s.window.ui.accessibility_action(&ActionRequest {
            target_tree: TreeId::ROOT,
            target_node: it,
            action: Action::Click,
            data: None,
        });
        s.run(200.0);
        assert_eq!(s.says("#takes-off"), "Take Nova off and delete my work");
    }

    /// `NOVA_PICTURES=<folder>`: Nova taken off in the settings, without and with the work.
    #[test]
    #[ignore = "pictures to look at"]
    fn pictures_of_taking_it_off() {
        let folder = tempfile::tempdir().unwrap();
        // SAFETY: each test is a program of its own.
        unsafe { std::env::set_var("NOVA_SETUP_TRY", folder.path()) };
        let id = Id { version: built(), sum: [0; 4] };
        HERE.get_or_init(|| Here {
            home: Home::new(Places::here().unwrap()),
            me: PathBuf::new(),
            id,
            args: Vec::new(),
        });
        for wide in [1000.0, 1440.0] {
            let mut s = crate::tests::Screen::new();
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.press("#settings");
            s.until("the settings", |s| !s.all("#take-off").is_empty());
            s.window.ui.scroll_into_view(s.one("#take-off"), stencil_ui::ScrollBlock::Center);
            s.run(500.0);
            s.press("#take-off");
            s.until("what goes", |s| !s.all("#takes-off").is_empty());
            s.run(600.0);
            s.still(&format!("take-off-{wide}"));
            s.press("#take-work");
            s.run(600.0);
            s.still(&format!("take-off-with-the-work-{wide}"));
        }
    }

    /// The first day was kept in another folder then, and was gone the next time.
    #[test]
    fn a_nova_that_could_not_be_installed_keeps_the_work_where_it_will_look_for_it() {
        let folder = tempfile::tempdir().unwrap();
        // SAFETY: each test is a program of its own.
        unsafe { std::env::set_var("NOVA_SETUP_TRY", folder.path()) };
        let words = |all: &[&str]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(crate::start::folder(&[]), data());
        assert_eq!(crate::start::folder(&words(&["--data", "/a"])), Some("/a".into()));
        assert_ne!(crate::start::folder(&words(&["--portable"])), data());
    }
}
