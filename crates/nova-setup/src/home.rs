use crate::{
    Id, Places, Version,
    now::{Now, patient, summed, taken, whole},
    system,
    trial::step,
};
use std::{
    ffi::OsString,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

/// What a window ends with when another one of the same name took over what it was started for.
pub const HANDED: u8 = 77;
/// Said by the one that stays, when both have the same version.
pub const OLDER: &str = "The Nova you opened is an older one, so the newer one stays.";
/// How often a new version may fail to show a window.
const TRIES: u32 = 2;
/// How a program that was fetched is asked to make what the graphics card needs, before anybody opens it. The first window
/// ever makes what its first picture needs beside its own start. One that has nothing to make ends at once.
pub const SHADERS: &str = "shaders";
/// It opens without that too, only later. It is not ended: a Mac could not use then what it was writing.
const READY: Duration = Duration::from_secs(180);
/// How long the window before this one may take to be gone.
const LEAVES: Duration = Duration::from_secs(10);

/// The folder with every version of Nova on this computer, and what stands around it.
#[derive(Clone, Debug)]
pub struct Home {
    pub places: Places,
    /// The person pressed Update, here or at another computer of theirs: see [`Self::asked`].
    pub(crate) asked: bool,
}

/// Who asks: which of the programs in this folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Own {
    Door,
    Version(Id),
    /// A file that was opened somewhere else.
    Stranger,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Brought {
    New(Id),
    Same(Id),
    /// Nothing was changed: this newer one is there already.
    Older(Id),
}

/// Which window is the one that everybody is sent to.
pub trait Only {
    /// False when another one is it already; then that one was told that somebody wants to see it.
    fn claim(&self) -> bool;
    fn release(&self);
}

#[derive(Debug, PartialEq, Eq)]
pub enum Start {
    /// This very program is the one that counts, so it shows the window itself.
    Here,
    /// Another one was started. This one is done.
    Gone,
}

/// What a Nova without a window is to do, see [`Home::counts_for`].
#[derive(Debug)]
pub enum Counts {
    /// This very program is the one that counts.
    Here,
    /// This one is, and it is known to run.
    Other(PathBuf),
    /// A new one, which runs already and has said so. Whoever holds this waits for its end.
    Tries(Child),
}

fn name(version: Version, sum: [u8; 32]) -> Id {
    let [a, b, c, d, ..] = sum;
    Id { version, sum: [a, b, c, d] }
}

/// How a program comes to its place.
enum By {
    /// It lies in [`Home::comes`] already.
    Name,
    /// Somebody else has it, and keeps it.
    Copy,
    /// Nova fetched it.
    Move,
}

/// What [`Home::said`] has when a new one showed no window.
pub fn went_back(bad: Version, now: Version) -> String {
    format!("Nova {bad} did not open, so this is {now} again.")
}

impl Home {
    pub fn new(places: Places) -> Self {
        Self { places, asked: false }
    }

    /// The same for one press of the person. It goes also where updates do not come by themselves, and tries one again that
    /// did not open. The switch stays as it is.
    pub fn asked(self) -> Self {
        Self { asked: true, ..self }
    }

    pub fn door(&self) -> PathBuf {
        self.places.door.join(system::PROGRAM)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.places.root.join(name)
    }

    fn versions(&self) -> PathBuf {
        self.file("versions")
    }

    /// One that comes and has no name yet.
    fn comes(&self) -> PathBuf {
        self.versions().join("comes")
    }

    /// The program of a version. When it is there, it is whole.
    pub fn program(&self, id: Id) -> PathBuf {
        self.versions().join(id.to_string()).join(system::PROGRAM)
    }

    fn own(&self, me: &Path) -> Own {
        let is = |program: PathBuf| fs::canonicalize(system::exe(&program)).is_ok_and(|p| p == me);
        if is(self.door()) {
            return Own::Door;
        }
        let name = me.strip_prefix(fs::canonicalize(self.versions()).unwrap_or_default()).ok();
        let id = name.and_then(|n| n.iter().next()?.to_str()?.parse().ok());
        id.filter(|id| is(self.program(*id))).map_or(Own::Stranger, Own::Version)
    }

    /// Whether this program was started from Nova's own place.
    pub fn is_home(&self, me: &Path) -> io::Result<bool> {
        Ok(self.own(&fs::canonicalize(me)?) != Own::Stranger)
    }

    /// Whoever started this program waits for its window, and says so to the person.
    pub fn is_watched(&self, me: &Path) -> bool {
        let id = self.now().ok().filter(|now| now.tried.is_some()).and_then(|now| now.now);
        id.is_some_and(|id| fs::canonicalize(me).is_ok_and(|me| self.own(&me) == Own::Version(id)))
    }

    /// Somebody put another Nova where the door was, as one does on a Mac, and opened that.
    fn is_another(&self, me: &Path) -> io::Result<bool> {
        let made = |program: PathBuf| system::made(&system::exe(&program));
        let changed = |id| made(self.program(id)) != made(self.door());
        Ok(cfg!(target_os = "macos")
            && self.own(&fs::canonicalize(me)?) == Own::Door
            && self.now()?.door.is_some_and(changed))
    }

    /// It was in its place, and somebody took it from there, as one does on a Mac with a program one does not want any more.
    pub fn is_thrown_away(&self) -> bool {
        self.now().is_ok_and(|now| now.door.is_some()) && !self.has_door()
    }

    /// One program at a time changes something here. Free again when it ends, however it ends.
    pub(crate) fn lock(&self, name: &str) -> io::Result<File> {
        let until = Instant::now() + Duration::from_secs(2);
        let lock = loop {
            match patient(|| fs::create_dir_all(&self.places.root).and_then(|()| File::create(self.file(name)))) {
                // What clears away after an earlier Nova takes the empty folder along, and that can be at any moment here.
                Err(e)
                    if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::AlreadyExists)
                        && Instant::now() < until =>
                {
                    sleep(Duration::from_millis(1));
                }
                made => break made?,
            }
        };
        lock.lock()?;
        Ok(lock)
    }

    /// Everything between "a person opened this file" and "a window": `me` is the file, wherever it lies.
    pub fn begin(&self, me: &Path, version: Version, args: &[OsString], only: &impl Only) -> io::Result<Start> {
        if (!self.is_home(me)? || self.now()?.now.is_none() || self.is_another(me)?)
            && let Brought::Older(there) = self.bring(me, version)?
        {
            let there = there.version;
            self.say(&if there == version {
                OLDER.into()
            } else {
                format!("The file you opened is Nova {version}. This is {there}, which is newer, so it stays.")
            })?;
        }
        // One that runs already looks for itself whether another version counts now.
        if !only.claim() {
            return Ok(Start::Gone);
        }
        // Nobody has a window open, so this is the moment for one that waits.
        self.take()?;
        self.start(me, args, only)
    }

    /// Which version counts. When what the text names is not there, the best that is.
    pub fn now(&self) -> io::Result<Now> {
        let mut now = Now::read(&self.file("now"))?;
        let there = |id: &Id| system::exe(&self.program(*id)).is_file();
        now.before = now.before.filter(there);
        now.ready = now.ready.filter(there);
        if now.now.is_none_or(|id| !there(&id)) {
            let mut all: Vec<Id> = self.all().into_iter().filter(there).collect();
            all.sort_by_key(|id| id.version);
            now.now = now.before.take().or(all.pop());
            now.tried = None;
        }
        Ok(now)
    }

    pub(crate) fn write(&self, now: &Now) -> io::Result<()> {
        step();
        now.write(&self.file("now"))
    }

    pub(crate) fn all(&self) -> Vec<Id> {
        let all = fs::read_dir(self.versions()).into_iter().flatten().flatten();
        all.filter_map(|entry| entry.file_name().to_str()?.parse().ok()).collect()
    }

    /// Takes a program in, whole or not at all, and makes it the one that counts, unless a newer one is there.
    pub fn bring(&self, program: &Path, version: Version) -> io::Result<Brought> {
        let program = &system::program(program);
        let door = self.own(&fs::canonicalize(system::exe(program))?) == Own::Door;
        if !door {
            self.is_free()?;
        }
        let _lock = self.lock("lock")?;
        let mut now = self.now()?;
        let was = now.door;
        if door && cfg!(target_os = "macos") {
            now.door = None;
        }
        // Two of the same version: the one that was made later.
        let made = |program: &Path| system::made(&system::exe(program)).map(|it| it.1);
        let later = |id: Id| made(&self.program(id)).zip(made(program)).is_some_and(|(there, new)| there > new);
        if let Some(newer) = now.now.filter(|id| id.version > version || id.version == version && later(*id)) {
            if now.door != was {
                self.write(&now)?;
            }
            return Ok(Brought::Older(newer));
        }
        // Of another version, so it is surely new, and somebody waits.
        let (sum, by) = if cfg!(windows) && now.now.is_none_or(|id| id.version != version) {
            fs::create_dir_all(self.versions())?;
            (taken(File::open(program)?, &self.comes())?, By::Name)
        } else {
            (summed(&system::exe(program))?, By::Copy)
        };
        let id = name(version, sum);
        if door && cfg!(target_os = "macos") {
            now.door = Some(id);
        }
        if now.now == Some(id) {
            if now.door != was {
                self.write(&now)?;
            }
            return Ok(Brought::Same(id));
        }
        self.put(id, program, &by)?;
        self.change(&mut now, id)?;
        Ok(Brought::New(id))
    }

    /// Puts a program that was fetched beside the one that runs. It counts from the next start on, or when the person
    /// says so. False when another window cleared it away meanwhile: nobody knew of it yet.
    pub(crate) fn keep(&self, version: Version, program: &Path) -> io::Result<bool> {
        let id = name(version, summed(&system::exe(program))?);
        let older = |now: &Now| now.now.is_some_and(|id| id.version < version);
        {
            let _lock = self.lock("lock")?;
            if !older(&self.now()?) || !self.looks() {
                return Ok(true);
            }
            self.put(id, program, &By::Move)?;
        }
        // It takes long, and until then any window may open and change something here.
        self.ready(id);
        let _lock = self.lock("lock")?;
        let mut now = self.now()?;
        if !older(&now) || !self.looks() {
            return Ok(true);
        }
        if !system::exe(&self.program(id)).is_file() {
            return Ok(false);
        }
        now.ready = Some(id);
        self.write(&now)?;
        Ok(true)
    }

    /// The version that waits counts now. False when none does.
    pub fn take(&self) -> io::Result<bool> {
        let _lock = self.lock("lock")?;
        let mut now = self.now()?;
        let Some(id) = now.ready.take().filter(|_| self.looks()) else { return Ok(false) };
        if now.now.is_some_and(|now| now.version >= id.version) {
            self.write(&now)?;
            return Ok(false);
        }
        self.change(&mut now, id)?;
        Ok(true)
    }

    /// From here on `id` counts. The one step that everything else leads up to.
    fn change(&self, now: &mut Now, id: Id) -> io::Result<()> {
        // One that never showed a window is nothing to go back to.
        if now.tried.is_none() {
            now.before = now.now;
        }
        now.before = now.before.filter(|before| *before != id);
        now.now = Some(id);
        now.ready = now.ready.filter(|ready| ready.version > id.version);
        now.tried = now.before.map(|_| 0);
        now.bad = now.bad.filter(|bad| *bad != id);
        self.write(now)
    }

    /// Another program with a folder or app of the same name is left alone.
    fn is_free(&self) -> io::Result<()> {
        self.door_is_free()?;
        let mut inside = match fs::read_dir(&self.places.root) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            inside => inside?,
        };
        // One of these is there from the first moment to the last.
        if inside.next().is_none() || ["lock", "versions", system::GOES].iter().any(|ours| self.file(ours).exists()) {
            return Ok(());
        }
        let words = format!("Another program lies in {}, so Nova cannot go there.", self.places.root.display());
        Err(io::Error::new(io::ErrorKind::AlreadyExists, words))
    }

    fn has_door(&self) -> bool {
        system::exe(&self.door()).is_file() && !self.foreign_door()
    }

    pub(crate) fn foreign_door(&self) -> bool {
        let door = self.door();
        !door.starts_with(&self.places.root) && door.exists() && !system::ours(&door)
    }

    fn door_is_free(&self) -> io::Result<()> {
        if !self.foreign_door() {
            return Ok(());
        }
        let words = format!("Another program lies in {}, so Nova cannot go there.", self.door().display());
        Err(io::Error::new(io::ErrorKind::AlreadyExists, words))
    }

    /// Lets a version make what its first window needs, before the time that it has for one begins. Whatever
    /// goes wrong here, the window comes all the same.
    fn ready(&self, id: Id) {
        let mut run = Command::new(system::exe(&self.program(id)));
        run.arg(SHADERS).current_dir(&self.places.root);
        run.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        system::behind(&mut run);
        let Ok(mut child) = nova_first::alone(|| run.spawn()) else { return };
        let began = Instant::now();
        while matches!(child.try_wait(), Ok(None)) && began.elapsed() < READY {
            sleep(Duration::from_millis(20));
        }
    }

    fn put(&self, id: Id, program: &Path, by: &By) -> io::Result<()> {
        let to = self.program(id);
        if system::exe(&to).is_file() {
            return Ok(());
        }
        fs::create_dir_all(to.parent().unwrap_or(&to))?;
        step();
        // The licence of the letters asks to go along with them.
        fs::write(to.with_file_name("Geist-OFL.txt"), include_str!("../../../assets/fonts/Geist-OFL.txt"))?;
        fs::write(to.with_file_name("Excalifont-OFL.txt"), include_str!("../../../licenses/Excalifont-OFL.txt"))?;
        match by {
            By::Name => patient(|| fs::rename(self.comes(), &to)),
            By::Copy => system::copy(program, &to),
            By::Move => system::moves(program, &to),
        }
    }

    /// Starts the version that counts, or says that `me` is it. A new one is watched until its window is there; when it
    /// ends without one, or shows none twice, the one before it counts again.
    pub fn start(&self, me: &Path, args: &[OsString], only: &impl Only) -> io::Result<Start> {
        let own = self.own(&fs::canonicalize(me)?);
        loop {
            let now = self.now()?;
            let Some(id) = now.now else { return Ok(Start::Here) };
            if own == Own::Version(id) || own == Own::Door && now.door == Some(id) && now.tried.is_none() {
                return Ok(Start::Here);
            }
            only.release();
            if now.tried.is_none() {
                // On a Mac the Dock keeps the place of what runs, so that is the one that stays.
                let stays =
                    cfg!(target_os = "macos") && (now.door == Some(id) && self.has_door() || self.settle(id).is_ok());
                let program = if stays { self.door() } else { self.program(id) };
                return match self.begins(&program, args) {
                    Ok(_) => Ok(Start::Gone),
                    // The door is a whole Nova too.
                    Err(_) if own == Own::Door && only.claim() => Ok(Start::Here),
                    Err(e) => Err(e),
                };
            }
            // One at a time tries a new version. Whoever waited here looks again how it went.
            let _turn = self.lock("starting")?;
            if self.now()? == now && self.attempt(id, args, &|| false)?.is_some() {
                return Ok(Start::Gone);
            }
        }
    }

    /// The same for a program that nobody looks at. `told`: whether that one is to end, whatever is tried.
    pub fn counts_for(&self, me: &Path, args: &[OsString], told: impl Fn() -> bool) -> io::Result<Counts> {
        let own = self.own(&fs::canonicalize(me)?);
        loop {
            let now = self.now()?;
            let id = now.now.ok_or(io::ErrorKind::NotFound)?;
            if own == Own::Version(id) {
                return Ok(Counts::Here);
            }
            if now.tried.is_none() {
                return Ok(Counts::Other(system::exe(&self.program(id))));
            }
            let _turn = self.lock("starting")?;
            if self.now()? == now
                && let Some(child) = self.attempt(id, args, &told)?
            {
                return Ok(Counts::Tries(child));
            }
        }
    }

    /// One start of a version that has not shown a window yet. It gives that program when somebody has a window now.
    fn attempt(&self, id: Id, args: &[OsString], told: &dyn Fn() -> bool) -> io::Result<Option<Child>> {
        let count = |by: fn(u32) -> u32| -> io::Result<Option<u32>> {
            let _lock = self.lock("lock")?;
            let mut now = self.now()?;
            let Some(tried) = now.tried.filter(|_| now.now == Some(id)).map(by) else { return Ok(None) };
            if tried > TRIES {
                self.back(now, id, went_back)?;
                return Ok(None);
            }
            now.tried = Some(tried);
            self.write(&now)?;
            Ok(Some(tried))
        };
        let Some(tried) = count(|n| n + 1)? else { return Ok(None) };
        let Ok(mut child) = self.run(id, args) else { return Ok(None) };
        // Somebody waits, so the second time it has half as long.
        let until = Instant::now() + self.places.shows / tried;
        loop {
            let ended = child.try_wait()?;
            let now = self.now()?;
<<<<<<< the-base
            if now.now != Some(id) || now.tried.is_none() {
                return Ok(Some(child));
||||||| b5c282f18e
            if now.now != Some(id) || now.tried.is_none() {
                return Ok(true);
=======
            // It writes `Some(0)` itself, see `stands`.
            if now.now != Some(id) || now.tried.is_none_or(|tried| tried == 0) {
                return Ok(true);
>>>>>>> as-it-was
            }
            if ended.is_some_and(|how| how.code() == Some(i32::from(HANDED))) {
                count(|n| n.saturating_sub(1))?;
                return Ok(Some(child));
            }
            let late = Instant::now() > until;
            // The person or the system wants it to end, and that says nothing about this version.
            if (ended.is_some() || late) && told() {
                child.kill()?;
                count(|n| n.saturating_sub(1))?;
                return Ok(Some(child));
            }
            if ended.is_some() {
                count(|_| TRIES + 1)?;
                return Ok(None);
            }
            if late {
                child.kill()?;
                child.wait()?;
                return Ok(None);
            }
            sleep(Duration::from_millis(20));
        }
    }

    /// This one was there and did not last, so the one before it counts again. False when there is none, or another one counts.
    pub fn gives_up(&self, id: Id, words: fn(Version, Version) -> String) -> io::Result<bool> {
        let _lock = self.lock("lock")?;
        let now = self.now()?;
        if now.now != Some(id) || now.before.is_none() {
            return Ok(false);
        }
        self.back(now, id, words).map(|()| true)
    }

    fn back(&self, mut now: Now, id: Id, words: fn(Version, Version) -> String) -> io::Result<()> {
        now.now = now.before.take().or(now.now);
        now.tried = None;
        now.bad = Some(id);
        if let Some(back) = now.now {
            self.say(&words(id.version, back.version))?;
        }
        self.write(&now)
    }

    /// Starts the version that counts, from a window that made room for it.
    pub fn open(&self, args: &[OsString]) -> io::Result<()> {
        let id = self.now()?.now.ok_or(io::ErrorKind::NotFound)?;
        self.run(id, args).map(|_| ())
    }

    pub(crate) fn run(&self, id: Id, args: &[OsString]) -> io::Result<Child> {
        self.begins(&self.program(id), args)
    }

    fn begins(&self, program: &Path, args: &[OsString]) -> io::Result<Child> {
        let mut run = Command::new(system::exe(program));
        // Not where the file was opened: that may be a stick that somebody wants to pull out.
        run.args(args).current_dir(&self.places.root);
        run.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        nova_first::alone(|| nova_first::lean(&mut run).spawn())
    }

    /// The window of this version is there. From now on it is the one that ran well, and everything around it follows:
    /// the door, the shortcut, the entry in the list of programs. Takes a while, so not on the window's own thread.
    pub fn shown(&self, me: &Path) -> io::Result<()> {
        let me = &fs::canonicalize(me)?;
        let id = {
            let _lock = self.lock("lock")?;
            let mut now = self.now()?;
            let id = match self.own(me) {
                Own::Version(id) => id,
                Own::Door => now.door.or(now.now).ok_or(io::ErrorKind::NotFound)?,
                Own::Stranger => return Ok(()),
            };
            if now.now != Some(id) {
                return Ok(());
            }
            if now.tried.take().is_some() {
                self.write(&now)?;
            }
            id
        };
        // The window before this one may have been the door itself, and still be on its way out.
        let until = Instant::now() + LEAVES;
        while let Err(e) = self.settle(id) {
            if Instant::now() > until {
                return Err(e);
            }
            sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    /// It runs in the tray, where no window ever comes by itself. Whoever watches is done, and the first window it shows is
    /// watched like the first of any other.
    pub fn stands(&self, me: &Path) -> io::Result<()> {
        let own = self.own(&fs::canonicalize(me)?);
        let _lock = self.lock("lock")?;
        let mut now = self.now()?;
        if now.tried.is_some() && now.now.is_some_and(|id| own == Own::Version(id)) {
            now.tried = Some(0);
            self.write(&now)?;
        }
        Ok(())
    }

    fn settle(&self, id: Id) -> io::Result<()> {
        let _lock = self.lock("lock")?;
        let mut now = self.now()?;
        if now.now != Some(id) {
            return Ok(());
        }
        if now.door != Some(id) || !self.has_door() {
            // Written first: whoever opened it again has not thrown it away.
            if now.door.take().is_some() {
                self.write(&now)?;
            }
            self.door_is_free()?;
            step();
            system::same(&self.program(id), &self.door())?;
            now.door = Some(id);
            self.write(&now)?;
        }
        if now.placed != Some(id) {
            step();
            system::place(&self.places, &self.door(), id.version, now.placed.is_none())?;
            now.placed = Some(id);
            self.write(&now)?;
        }
        if let Some(before) =
            self.places.before.as_ref().map(|it| it.join(system::PROGRAM)).filter(|it| system::ours(it))
        {
            system::remove(&before)?;
        }
        self.sweep(&now);
        Ok(())
    }

    /// Versions that nobody can come back to go, except one that still runs: the engine changes later than the window.
    pub(crate) fn sweep(&self, now: &Now) {
        let _ = (fs::remove_file(self.file(system::GOES)), fs::remove_file(self.comes()));
        self.tidies();
        let mut runs = None;
        for id in self.all() {
            if [now.now, now.before, now.ready].contains(&Some(id)) {
                continue;
            }
            let folder = self.versions().join(id.to_string());
            let real = fs::canonicalize(&folder).unwrap_or_default();
            let runs = runs.get_or_insert_with(|| system::running(&self.places.root));
            if runs.iter().all(|(_, exe)| !exe.starts_with(&real)) {
                step();
                // The program first: a folder without it is no version.
                let _ = system::remove(&folder.join(system::PROGRAM)).and_then(|()| fs::remove_dir_all(&folder));
            }
        }
    }

    /// Words for the person, for the next window that asks.
    pub fn say(&self, words: &str) -> io::Result<()> {
        whole(&self.file("said"), words.as_bytes())
    }

    pub fn said(&self) -> Option<String> {
        let words = fs::read_to_string(self.file("said")).ok()?;
        patient(|| fs::remove_file(self.file("said"))).ok()?;
        Some(words)
    }

    /// One that is newer than the one that counts and showed no window here.
    pub fn is_bad(&self) -> Option<Version> {
        let now = self.now().ok()?;
        now.bad.zip(now.now).filter(|(bad, now)| bad.version > now.version).map(|(bad, _)| bad.version)
    }

    /// The version that counts, once, when the person had an older one before.
    pub fn is_new(&self) -> Option<Version> {
        let (now, file) = (self.now().ok()?, self.file("seen"));
        let version = now.now?.version;
        let seen = fs::read_to_string(&file).ok().and_then(|it| it.parse().ok());
        if seen == Some(version) {
            return None;
        }
        whole(&file, version.whole().as_bytes()).ok()?;
        seen.or(now.before.map(|it| it.version)).filter(|before| *before < version).map(|_| version)
    }
}
