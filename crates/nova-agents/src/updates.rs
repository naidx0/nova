//! Programs that Nova keeps up to date. The new one is made beside the one that is there and tried there. Then two names
//! change, and nothing is ever written into a program that somebody may start in that moment. What a power cut leaves is put
//! right by whoever looks next.

use serde_json::Value;
use std::{
    fs::{self, File},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    thread::sleep,
    time::Duration,
};

/// A bad or poisoned release is mostly found and withdrawn within a day.
const RESTS: i64 = 24 * 3_600_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// Since when anybody can have it. Without that it is never taken.
    pub at: Option<i64>,
    /// Its maker tells people to leave it.
    pub withdrawn: bool,
}

/// Whether the first is a later one than the second.
pub fn later(this: &str, than: &str) -> bool {
    number(this).zip(number(than)).is_some_and(|(this, than)| this > than)
}

/// 1.20.3, and nothing for one that is only for trying: 1.21.0-beta.
fn number(version: &str) -> Option<[u64; 3]> {
    let (version, build) = version.split_once('+').unwrap_or((version, "0"));
    if build.is_empty() || !build.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)) {
        return None;
    }
    let mut parts = version.split('.').map(|it| it.parse().ok());
    let all = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(all)
}

/// A plain one, and not one for trying.
pub fn is_version(it: &str) -> bool {
    number(it).is_some()
}

/// The newest one that may be taken instead of `has`, and none beyond what the maker offers. `bad`: this one was tried and
/// did not work, so only a later one counts. `needed`: a model asks for a newer program, and then none has to rest first.
pub fn pick<'a>(
    all: &'a [Release],
    offers: &str,
    has: &str,
    bad: Option<&str>,
    now: i64,
    needed: bool,
) -> Option<&'a str> {
    let least = number(has)?.max(bad.and_then(number).unwrap_or_default());
    let most = number(offers)?;
    let at_once = needed || all.iter().any(|it| it.version == has && it.withdrawn);
    let rested = |it: &&Release| it.at.is_some_and(|at| at <= now && (at_once || now - at >= RESTS));
    let fit = all.iter().filter(|it| !it.withdrawn).filter(rested);
    let fit = fit.filter_map(|it| Some((number(&it.version)?, &*it.version))).filter(|(n, _)| *n > least && *n <= most);
    fit.max().map(|it| it.1)
}

/// As packages are called. Others can be a folder that somebody made, and a name can stand in a command that an
/// administrator runs.
pub fn is_name(it: &str) -> bool {
    !it.starts_with('-') && !it.is_empty() && it.bytes().all(|b| b.is_ascii_alphanumeric() || b"@._-~+".contains(&b))
}

/// What came of it.
#[derive(Debug, PartialEq)]
pub enum Took {
    New,
    /// Somebody works with it, or another Nova is at it. Nothing has changed, and what was made waits.
    Busy,
    /// It did not work, and the one before is there again.
    Bad(String),
    /// Nothing has changed: this needs the rights of an administrator.
    NoRights,
    NoRoom,
    /// Nothing has changed, and it is worth another try: the network was away, say.
    Failed(String),
}

impl From<io::Error> for Took {
    fn from(why: io::Error) -> Self {
        match why.kind() {
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Self::NoRights,
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::NoRoom,
            _ => Self::Failed(why.to_string()),
        }
    }
}

/// One package below a `node_modules` that is for all projects. All that it needs lies in its own folder.
pub struct Package {
    folder: PathBuf,
    /// Beside it on the same disk, under a name that npm leaves alone.
    room: PathBuf,
    name: String,
}

impl Package {
    /// The program of this name in the package that lies here.
    pub fn program(folder: &Path, name: &str) -> Option<PathBuf> {
        let about = about(folder)?;
        let file = about["bin"].as_str().or_else(|| about["bin"][name].as_str())?;
        Some(folder.join(file))
    }

    /// The package that this file belongs to.
    pub fn of(file: &Path) -> Option<Self> {
        let parts: Vec<_> = file.components().collect();
        let at = parts.iter().position(|it| it.as_os_str() == "node_modules")? + 1;
        let first = parts.get(at)?.as_os_str().to_str()?;
        let long = if first.starts_with('@') { 2 } else { 1 };
        let all = parts[at..].iter().take(long).map(|it| it.as_os_str().to_str()).collect::<Option<Vec<_>>>()?;
        let below: PathBuf = parts[..at].iter().collect();
        let folder = all.iter().fold(below.clone(), |to, it| to.join(it));
        (all.len() == long && parts.len() > at + long && all.iter().all(|it| is_name(it))).then(|| Self {
            folder,
            room: below.join(format!(".nova-{}", all.join("-").trim_start_matches('@'))),
            name: all.join("/"),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn version(&self) -> Option<String> {
        Self::says(&self.folder)
    }

    /// The version that the package in this folder says it is.
    pub fn says(folder: &Path) -> Option<String> {
        Some(about(folder)?["version"].as_str()?.to_owned())
    }

    /// Gets this version ready beside the one that is there, which goes on as before. `makes`: puts it whole into an empty
    /// folder, and says where in it the package lies. `works`: whether the one in this folder can be used.
    pub fn make(
        &self,
        version: &str,
        makes: impl FnOnce(&Path) -> Result<PathBuf, Took>,
        works: impl Fn(&Path) -> bool,
    ) -> Took {
        self.makes(version, makes, works).unwrap_or_else(Into::into)
    }

    fn makes(
        &self,
        version: &str,
        makes: impl FnOnce(&Path) -> Result<PathBuf, Took>,
        works: impl Fn(&Path) -> bool,
    ) -> io::Result<Took> {
        fs::create_dir_all(&self.room)?;
        let Some(_lock) = self.alone() else { return Ok(Took::Busy) };
        let new = self.room.join("new");
        if about(&new).is_none_or(|it| it["version"] != version) {
            gone(&new)?;
            let stage = self.room.join("stage");
            gone(&stage)?;
            fs::create_dir(&stage)?;
            let made = match makes(&stage) {
                Ok(made) => made,
                Err(why) => {
                    let _ = gone(&stage);
                    return Ok(why);
                }
            };
            let why = match (about(&self.folder), about(&made)) {
                (_, None) => Some("The installer didn't install anything."),
                (_, Some(it)) if it["version"] != version => Some("The installer installed a different version."),
                // What stands on the way of a shell leads to a file in it.
                (was, Some(it)) if was.as_ref().is_some_and(|was| was["bin"] != it["bin"]) => {
                    Some("It is started in another way than before.")
                }
                _ if !works(&made) => Some("It didn't start."),
                _ => None,
            };
            if let Some(why) = why {
                let _ = gone(&stage);
                return Ok(Took::Bad(why.into()));
            }
            // From here on it is whole, and that name says so.
            patient(|| fs::rename(&made, &new))?;
            let _ = gone(&stage);
        }
        Ok(Took::New)
    }

    /// The one that is ready takes the place of the one that is there. It takes a moment. Whether it works there, and whether
    /// somebody uses the one that is there, whoever calls this has to see.
    pub fn swap(&self, version: &str) -> Took {
        self.swaps(version).unwrap_or_else(Into::into)
    }

    fn swaps(&self, version: &str) -> io::Result<Took> {
        let Some(_lock) = self.alone() else { return Ok(Took::Busy) };
        // Another Nova was quicker.
        if self.version().as_deref() == Some(version) {
            return Ok(Took::New);
        }
        // Another Nova was cut off between the two names, and what it kept is all there is.
        if !self.folder.is_dir() {
            return Ok(Took::Busy);
        }
        let old = self.room.join("old");
        gone(&old)?;
        // Windows moves none of which a file is open.
        if fs::rename(&self.folder, &old).is_err() {
            return Ok(Took::Busy);
        }
        if let Err(why) = patient(|| fs::rename(self.room.join("new"), &self.folder)) {
            patient(|| fs::rename(&old, &self.folder))?;
            return Err(why);
        }
        Ok(Took::New)
    }

    /// It was tried in earnest, and the one before is not needed any more.
    pub fn proven(&self) {
        if let Some(_lock) = self.alone() {
            ["old", "new", "bad"].iter().for_each(|it| _ = gone(&self.room.join(it)));
        }
    }

    fn alone(&self) -> Option<File> {
        File::create(self.room.join("lock")).ok().filter(|it| it.try_lock().is_ok())
    }

    /// The one before is there again, when there is one: the new one does not work, or a power cut left the place empty.
    pub fn back(&self) -> io::Result<()> {
        let (old, bad) = (self.room.join("old"), self.room.join("bad"));
        if !old.is_dir() {
            return Ok(());
        }
        let _lock = self.alone().ok_or(ErrorKind::WouldBlock)?;
        gone(&bad)?;
        if self.folder.exists() {
            patient(|| fs::rename(&self.folder, &bad))?;
        }
        patient(|| fs::rename(&old, &self.folder))?;
        let _ = gone(&bad);
        Ok(())
    }
}

fn about(folder: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(folder.join("package.json")).ok()?).ok()
}

fn gone(folder: &Path) -> io::Result<()> {
    patient(|| match fs::remove_dir_all(folder) {
        Err(why) if why.kind() == ErrorKind::NotFound => Ok(()),
        done => done,
    })
}

/// Whatever looks for viruses holds a new file for a moment.
fn patient<T>(mut act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..40 {
        match act() {
            Err(why) if cfg!(windows) && matches!(why.raw_os_error(), Some(5 | 32)) => sleep(Duration::from_millis(25)),
            done => return done,
        }
    }
    act()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        process::Program,
        runs::{self, Who},
    };
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;

    const DAY: i64 = RESTS;
    const NOW: i64 = 100 * DAY;

    fn all(of: &[(&str, i64)]) -> Vec<Release> {
        of.iter()
            .map(|(version, hours)| Release {
                version: (*version).into(),
                at: Some(NOW - hours * 3_600_000),
                withdrawn: false,
            })
            .collect()
    }

    #[test]
    fn a_release_has_to_rest_a_day_first() {
        let there = all(&[("1.0.0", 900), ("1.9.0", 30), ("1.10.0", 25), ("1.11.0", 1), ("2.0.0-beta.1", 90)]);
        assert_eq!(pick(&there, "1.11.0", "1.0.0", None, NOW, false), Some("1.10.0"));
        assert_eq!(pick(&there, "1.11.0", "1.10.0", None, NOW, false), None, "one of an hour is left");
        assert_eq!(pick(&there, "1.11.0", "1.10.0", None, NOW, true), Some("1.11.0"), "a model needs it");
        assert_eq!(
            pick(&there, "1.9.0", "1.0.0", None, NOW, false),
            Some("1.9.0"),
            "none beyond what the maker offers"
        );
        assert_eq!(pick(&there, "1.0.0", "1.9.0", None, NOW, false), None, "and never an older one");
    }

    /// Both can stand in a command that an administrator runs.
    #[test]
    fn a_version_or_a_name_that_is_more_than_that_is_none() {
        for (version, is) in
            [("1.1.0+build.7", true), ("1.1.0+x'; calc; '", false), ("1.1.0+$(id)", false), ("1.1.0+", false)]
        {
            let there = all(&[(version, 90)]);
            assert_eq!(pick(&there, "1.1.0", "1.0.0", None, NOW, false), is.then_some(version), "{version}");
        }
        for (name, is) in
            [("@made/up", true), ("made-up_2.js", true), ("made';calc;'", false), ("made up", false), ("-g", false)]
        {
            let file = Path::new("/lib/node_modules").join(name).join("bin/run.js");
            assert_eq!(Package::of(&file).map(|it| it.name), is.then(|| name.to_owned()), "{name}");
        }
    }

    #[test]
    fn one_that_was_bad_or_withdrawn_is_not_taken() {
        let mut there = all(&[("1.0.0", 900), ("1.1.0", 90), ("1.2.0", 60), ("1.3.0", 2)]);
        assert_eq!(pick(&there, "1.3.0", "1.0.0", Some("1.2.0"), NOW, false), None);
        assert_eq!(
            pick(&there, "1.3.0", "1.0.0", Some("1.2.0"), NOW + DAY, false),
            Some("1.3.0"),
            "until there is a newer one"
        );
        there[2].withdrawn = true;
        assert_eq!(pick(&there, "1.3.0", "1.0.0", None, NOW, false), Some("1.1.0"));
        there[0].withdrawn = true;
        assert_eq!(
            pick(&there, "1.3.0", "1.0.0", None, NOW, false),
            Some("1.3.0"),
            "away from a withdrawn one at once"
        );
        there[3].at = None;
        assert_eq!(pick(&there, "1.3.0", "1.0.0", None, NOW, false), Some("1.1.0"), "nobody knows since when");
    }

    struct There {
        _home: tempfile::TempDir,
        it: Package,
    }

    /// A program of this version in this folder: a script, or here a copy of this very test.
    fn made(folder: &Path, version: &str) {
        fs::create_dir_all(folder.join("bin")).unwrap();
        fs::write(
            folder.join("package.json"),
            format!(r#"{{"name":"@made/up","version":"{version}","bin":{{"made":"bin/run.js"}}}}"#),
        )
        .unwrap();
        fs::write(folder.join("bin/run.js"), "").unwrap();
    }

    fn there() -> There {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("node_modules/@made/up");
        made(&folder, "1.0.0");
        There { it: Package::of(&folder.join("bin/run.js")).unwrap(), _home: home }
    }

    impl Package {
        fn take(
            &self,
            version: &str,
            makes: impl FnOnce(&Path) -> Result<PathBuf, Took>,
            works: impl Fn(&Path) -> bool,
        ) -> Took {
            match self.make(version, makes, works) {
                Took::New => self.swap(version),
                why => why,
            }
        }
    }

    impl There {
        fn version(&self) -> String {
            self.it.version().unwrap_or_default()
        }

        fn takes(&self, version: &str) -> Took {
            self.it.take(version, |stage| makes(stage, version), |_| true)
        }

        fn room(&self) -> PathBuf {
            self.it.room.clone()
        }
    }

    fn makes(stage: &Path, version: &str) -> Result<PathBuf, Took> {
        let made_in = stage.join("node_modules/@made/up");
        made(&made_in, version);
        Ok(made_in)
    }

    fn never(_: &Path) -> Result<PathBuf, Took> {
        panic!("it is there already")
    }

    #[test]
    fn a_package_is_found_by_one_of_its_files() {
        let it = there().it;
        assert_eq!(it.name(), "@made/up");
        assert!(it.room.ends_with("node_modules/.nova-made-up"), "{:?}", it.room);
        let plain = Package::of(Path::new("/x/node_modules/one/node_modules/two/a.js")).unwrap();
        assert_eq!((plain.name(), plain.folder()), ("one", Path::new("/x/node_modules/one")));
        assert!(Package::of(Path::new("/x/bin/one")).is_none());
    }

    #[test]
    fn a_newer_one_is_taken_while_nobody_uses_it() {
        let there = there();
        assert_eq!(there.takes("1.1.0"), Took::New);
        assert_eq!(there.version(), "1.1.0");
        there.it.back().unwrap();
        assert_eq!(there.version(), "1.0.0", "the one before is kept until it is proven");
        assert_eq!(there.takes("1.1.0"), Took::New);
        there.it.proven();
        assert_eq!(fs::read_dir(there.room()).unwrap().count(), 1, "only the lock stays");
    }

    struct Runs(Child);

    impl Drop for Runs {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn a_run_from_outside_is_seen() {
        let there = there();
        // A shell that waits, with the script in its line. It holds no file of it open, so only its line gives it away.
        let script = there.it.folder().join("bin/run.js");
        // It starts nothing: until that has become itself, it has the line of the shell, also when the shell is gone.
        let (shell, say) = if cfg!(windows) { ("cmd", "/d|/q|/k|rem") } else { ("sh", "-c|read _; true") };
        let mut run = Command::new(shell);
        run.args(say.split('|')).arg(&script).stdin(Stdio::piped()).stdout(Stdio::null());
        let run = Runs(run.spawn().unwrap());
        // Whoever runs these tests may be an agent of Nova. Then nothing that they start comes from outside: it goes on for the
        // session of that agent.
        let session = std::env::var(runs::SESSION).ok().and_then(|it| it.parse().ok()).filter(|_| cfg!(unix));
        let seen = Who { left: Vec::from_iter(session), others: session.is_none(), ..Who::default() };
        // On a busy computer its line is not there the moment it began.
        let end = Instant::now() + Duration::from_secs(15);
        while runs::who(there.it.folder()) != seen {
            assert!(Instant::now() < end, "nobody saw it");
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(run);
        assert_eq!(runs::who(there.it.folder()), Who::default());
    }

    /// Nova asks a program that waits for another one behind it. What is seen while both run, and once whoever wanted to know
    /// went away.
    async fn asked_meanwhile() -> [Who; 2] {
        let there = there();
        // The path of the file stands in the line of both.
        let (name, does) = if cfg!(windows) {
            ("ask.cmd", "@cmd /d /c \"echo.> \"%~f0.began\" & ping -n 60 127.0.0.1 > nul\"\r\n")
        } else {
            ("ask", "#!/bin/sh\nsh -c 'echo > \"$0.began\"; sleep 60; true' \"$0\" &\nwait\n")
        };
        let bin = there.it.folder().join("bin");
        let (file, began) = (bin.join(name), bin.join(format!("{name}.began")));
        fs::write(&file, does).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let it = Program::of(file).unwrap();
        let looks = async {
            while !began.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            runs::who(there.it.folder())
        };
        let meanwhile = tokio::select! {
            said = it.prints(&[], &bin, &[], Duration::from_secs(60)) => panic!("it said {said:?}"),
            who = looks => who,
        };
        runs::gone().await;
        [meanwhile, runs::who(there.it.folder())]
    }

    /// It was taken for the work of somebody else, who had to end it before an update.
    #[tokio::test]
    async fn what_nova_itself_asks_a_program_is_nobodys_work() {
        assert_eq!(asked_meanwhile().await[0], Who::default());
    }

    /// Only the one in front was ended. The one behind it stayed, and nobody could change that program any more.
    #[tokio::test]
    async fn a_question_that_nobody_waits_for_ends_with_all_that_it_started() {
        assert_eq!(asked_meanwhile().await[1], Who::default());
    }

    #[test]
    fn one_that_does_not_work_never_comes_or_goes_again() {
        let there = there();
        let took = there.it.take("1.1.0", |stage| makes(stage, "1.1.0"), |_| false);
        assert!(matches!(took, Took::Bad(_)), "{took:?}");
        assert_eq!(there.version(), "1.0.0");
        let took = there.it.take("1.1.0", |stage| makes(stage, "1.0.9"), |_| true);
        assert!(matches!(took, Took::Bad(_)), "{took:?}");
    }

    #[test]
    fn a_power_cut_in_the_middle_is_put_right() {
        // The place is empty.
        let there = there();
        fs::create_dir_all(there.room()).unwrap();
        fs::rename(there.it.folder(), there.room().join("old")).unwrap();
        assert_eq!(there.takes("1.1.0"), Took::Busy, "what was kept is all there is");
        there.it.back().unwrap();
        assert_eq!(there.version(), "1.0.0");
        // What was made for it is still good.
        assert_eq!(there.it.take("1.1.0", never, |_| true), Took::New);
        there.it.proven();
        // Half of it was made. Nobody takes that for whole.
        made(&there.room().join("stage/node_modules/@made/up"), "1.2.0");
        assert_eq!(there.takes("1.2.0"), Took::New);
        assert_eq!(there.version(), "1.2.0");
    }

    #[test]
    fn two_at_once_do_it_one_after_the_other() {
        let there = there();
        let took = there.it.take(
            "1.1.0",
            |stage| {
                assert_eq!(there.takes("1.1.0"), Took::Busy);
                makes(stage, "1.1.0")
            },
            |_| true,
        );
        assert_eq!((took, there.takes("1.1.0")), (Took::New, Took::New));
    }

    #[test]
    fn without_the_network_or_room_nothing_changes() {
        let there = there();
        for why in [Took::Failed("no network".into()), Took::NoRoom] {
            assert_eq!(
                there.it.take(
                    "1.1.0",
                    |_| Err(if why == Took::NoRoom { Took::NoRoom } else { Took::Failed("no network".into()) }),
                    |_| true
                ),
                why
            );
            assert_eq!(there.version(), "1.0.0");
        }
    }

    #[cfg(unix)]
    #[test]
    fn without_rights_nothing_changes() {
        use std::os::unix::fs::PermissionsExt;
        let there = there();
        let below = there.room().parent().unwrap().to_owned();
        fs::set_permissions(&below, fs::Permissions::from_mode(0o555)).unwrap();
        let took = there.takes("1.1.0");
        fs::set_permissions(&below, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!((took, there.version()), (Took::NoRights, "1.0.0".into()));
    }
}
