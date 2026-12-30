use crate::{Home, now::patient, system, trial::step};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

impl Home {
    /// Takes away what `bring` and `shown` made. The person's work goes only with `work`, before all else: `keys` gets the
    /// folder and takes away what lies outside of it. The entry in the list of programs goes last, so a person can press it
    /// again when something stood in the way.
    pub fn off(&self, work: bool, keys: impl Fn(&Path) -> io::Result<()>) -> io::Result<()> {
        let root = &self.places.root;
        let (door, foreign) = (self.door(), self.foreign_door());
        // The Mac window in Applications can restart the engine as soon as it stops.
        if !door.starts_with(root) && !foreign {
            system::end(&door, Duration::from_secs(5));
        }
        system::end(root, Duration::from_secs(5));
        if work {
            self.work_goes(&keys)?;
        }
        // Also what an earlier time did not get done.
        self.rest_goes(keys)?;
        step();
        for name in ["versions", "fetch"] {
            patient(|| gone(fs::remove_dir_all(root.join(name))))?;
        }
        for name in ["now", "now.part", "said", "said.part", "seen", "seen.part", "stay", "refused", "starting", "lock"]
        {
            step();
            patient(|| gone(fs::remove_file(root.join(name))))?;
        }
        // Half of one that was being written when Nova was ended.
        for it in fs::read_dir(root).into_iter().flatten().flatten() {
            let name = it.file_name().to_string_lossy().into_owned();
            if [".now.", ".said.", ".seen."].iter().any(|it| name.starts_with(it)) && name.ends_with(".part") {
                patient(|| gone(fs::remove_file(it.path())))?;
            }
        }
        if foreign {
            return fs::remove_dir(root);
        }
        system::remove(&door.with_extension("part"))?;
        step();
        system::displace(&self.places, &door)?;
        system::last(&door, root)
    }

    /// Takes away what is left of a Nova that somebody has thrown away. Whoever opens it again in this moment waits at the
    /// lock and brings it back. False when it is still in its place.
    pub fn clears(&self, keys: impl Fn(&Path) -> io::Result<()>) -> io::Result<bool> {
        let _lock = self.lock("lock")?;
        if !self.is_thrown_away() {
            return Ok(false);
        }
        self.off(false, keys).map(|()| true)
    }
}

impl Home {
    fn going(&self) -> PathBuf {
        self.places.data.with_extension("goes")
    }

    /// Under its new name nobody takes it for the work any more, so there is never half of it. That is one step.
    fn work_goes(&self, keys: impl Fn(&Path) -> io::Result<()>) -> io::Result<()> {
        self.rest_goes(keys)?;
        step();
        // The programs that show pages and run commands end a moment after the engine.
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            match gone(patient(|| fs::rename(&self.places.data, self.going()))) {
                Err(_) if Instant::now() < until => {}
                done => return done,
            }
        }
    }

    /// Finishes what was cut off in the middle, also when Nova is opened again after that.
    pub fn rest_goes(&self, keys: impl Fn(&Path) -> io::Result<()>) -> io::Result<()> {
        let going = self.going();
        if !going.is_dir() {
            return Ok(());
        }
        // Once only: a Nova that came back may have keys of its own by now.
        let without_keys = going.join("without-keys");
        if !without_keys.exists() {
            step();
            keys(&going)?;
            fs::write(&without_keys, "")?;
        }
        for it in fs::read_dir(&going)? {
            let it = it?;
            if it.path() == without_keys {
                continue;
            }
            step();
            // Of a link only the link.
            if it.file_type()?.is_dir() {
                patient(|| gone(fs::remove_dir_all(it.path())))?;
            } else {
                patient(|| gone(fs::remove_file(it.path()).or_else(|_| fs::remove_dir(it.path()))))?;
            }
        }
        step();
        patient(|| gone(fs::remove_dir_all(&going)))
    }
}

fn gone(done: io::Result<()>) -> io::Result<()> {
    done.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}
