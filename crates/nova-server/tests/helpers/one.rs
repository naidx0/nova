//! One Nova without a window, for the tests that need no second computer.
#![allow(clippy::unwrap_used, dead_code)]

use crate::pretend_store::Bus;
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

const SYSTEMCTL: &str = r#"
case "$2" in
enable) touch enabled ;;
disable) rm -f enabled ;;
is-enabled) test -e enabled ;;
restart) eval "setsid $(sed -n 's/^ExecStart=//p' .config/systemd/user/nova.service) > /dev/null 2>&1 < /dev/null &" ;;
esac
"#;
/// `barred`: this user may not say that something of theirs stays.
const LOGINCTL: &str = r#"
case "$1" in
show-user) cat lingers 2> /dev/null || echo no ;;
enable-linger) test ! -e barred && echo yes > lingers ;;
disable-linger) rm -f lingers ;;
esac
"#;

/// A Nova without a window in a folder of its own, with a bus of its own.
pub struct Try {
    // The engine goes before its bus.
    pub at: TempDir,
    pub bus: Bus,
    /// What only this one is told.
    pub env: Vec<(&'static str, String)>,
    /// As a person has it, in their home folder, and not as a try.
    home: bool,
}

impl Try {
    pub fn new() -> Self {
        let at = tempfile::tempdir().unwrap();
        Self { bus: Bus::new(at.path()), env: vec![], at, home: false }
    }

    /// With a service manager that only pretends: it notes what it is asked in `asked`, and starts what the file says.
    pub fn at_home() -> Self {
        let mut it = Self::new();
        it.home = true;
        let at = it.at.path().to_owned();
        fs::create_dir(at.join("bin")).unwrap();
        for (name, does) in [("systemctl", SYSTEMCTL), ("loginctl", LOGINCTL)] {
            let file = at.join("bin").join(name);
            fs::write(&file, format!("#!/bin/sh\ncd \"$HOME\"; echo \"{name} $*\" >> asked\n{does}")).unwrap();
            fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = std::env::var("PATH").unwrap();
        it.env = vec![
            ("HOME", at.display().to_string()),
            ("PATH", format!("{}/bin:{path}", at.display())),
            ("NOVA_SYSTEMD", at.display().to_string()),
        ];
        it
    }

    pub fn service(&self) -> PathBuf {
        self.at.path().join(".config/systemd/user/nova.service")
    }

    pub fn asked(&self) -> String {
        fs::read_to_string(self.at.path().join("asked")).unwrap_or_default()
    }

    pub fn run(&self, words: &str) -> Command {
        self.runs(Path::new(env!("CARGO_BIN_EXE_nova")), words)
    }

    pub fn runs(&self, program: &Path, words: &str) -> Command {
        let mut run = Command::new(program);
        run.args(words.split(' '));
        if !self.home {
            run.env("NOVA_SETUP_TRY", self.at.path());
        }
        run.env("DBUS_SESSION_BUS_ADDRESS", &self.bus.address);
        run.envs(self.env.iter().map(|it| (it.0, &it.1)));
        run
    }

    /// Its key is made when somebody first wants to connect a computer. There is no relay here, so the code does not come.
    pub fn makes_a_key(&self) {
        let (code, said) = self.nova("pair");
        assert!(code == 1 && said.contains("Couldn't connect"), "{said}");
    }

    /// The exit code, and all that it said.
    pub fn nova(&self, words: &str) -> (i32, String) {
        let done = self.run(words).output().unwrap();
        let said = [done.stdout, done.stderr].map(|it| String::from_utf8(it).unwrap()).concat();
        (done.status.code().unwrap(), said)
    }

    pub fn well(&self, words: &str) -> String {
        let (code, said) = self.nova(words);
        assert_eq!(code, 0, "nova {words}: {said}");
        said
    }

    pub fn data(&self) -> PathBuf {
        self.at.path().join(if self.home { ".local/share/app.trysequence.nova" } else { "app.trysequence.nova" })
    }

    pub fn log(&self) -> String {
        fs::read_to_string(self.data().join("engine.log")).unwrap_or_default()
    }

    /// The program with a note at its end that says which version it is, and what is wrong with it.
    pub fn version(&self, says: &str) -> PathBuf {
        let to = self.at.path().join(says.replace(' ', "-"));
        let note = format!("{:<128}", format!("\nNOVA-TRIAL {says}"));
        // Without what only a debugger reads it is a fifth of it.
        let me = env!("CARGO_BIN_EXE_nova");
        if !Command::new("strip")
            .args(["-o".as_ref(), to.as_os_str(), me.as_ref()])
            .status()
            .is_ok_and(|it| it.success())
        {
            fs::copy(me, &to).unwrap();
        }
        fs::OpenOptions::new().append(true).open(&to).unwrap().write_all(note.as_bytes()).unwrap();
        to
    }

    /// Where the program lies that a service manager starts.
    pub fn door(&self) -> PathBuf {
        self.at.path().join(if self.home { ".local/share/nova-programs/nova" } else { "Programs/Nova/nova" })
    }

    pub fn file(&self) -> PathBuf {
        self.data().join("road/road.keys")
    }
}

impl Drop for Try {
    fn drop(&mut self) {
        self.nova("off --work --quiet");
    }
}
