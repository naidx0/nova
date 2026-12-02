//! Who may read and who may write each side of the memory: the person's Personal notes and each workspace's. A Pilot
//! (a teammate) reads and writes a side unless the person turned that off for it there. Auto, the default, is no row:
//! every Pilot reads and writes. The setting is enforced where a Pilot's turn is given notes, where its tools search
//! them and where its notes are kept, never only drawn on the Memory page.
use super::*;

/// The scope key of the Personal side; a workspace's is its id.
const PERSONAL: &str = "";

/// What a Pilot may do on one side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    pub read: bool,
    pub write: bool,
}

/// Auto: the Pilot reads and writes.
pub const AUTO: Access = Access {
    read: true,
    write: true,
};

/// One Pilot's setting on one side that is not Auto; `workspace` `None` is Personal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessRow {
    pub workspace: Option<String>,
    pub pilot: String,
    #[serde(flatten)]
    pub access: Access,
}

fn key(workspace: Option<&str>) -> &str {
    workspace.unwrap_or(PERSONAL)
}

impl Store {
    /// What `pilot` may do on a side (`workspace` `None`: Personal). Auto when the person set nothing.
    pub fn mem_access(&self, workspace: Option<&str>, pilot: &str) -> Result<Access, String> {
        self.conn
            .query_row(
                "SELECT can_read, can_write FROM mem_access WHERE scope=?1 AND pilot=?2",
                params![key(workspace), pilot],
                |r| {
                    Ok(Access {
                        read: r.get::<_, i64>(0)? != 0,
                        write: r.get::<_, i64>(1)? != 0,
                    })
                },
            )
            .optional()
            .map(|a| a.unwrap_or(AUTO))
            .map_err(db)
    }

    /// Set what `pilot` may do on a side; reading and writing both on is Auto again (the row goes).
    pub fn mem_access_set(
        &self,
        workspace: Option<&str>,
        pilot: &str,
        a: Access,
    ) -> Result<(), String> {
        if pilot.trim().is_empty() {
            return Err("Name the Pilot.".into());
        }
        if a == AUTO {
            self.conn
                .execute(
                    "DELETE FROM mem_access WHERE scope=?1 AND pilot=?2",
                    params![key(workspace), pilot],
                )
                .map_err(db)?;
        } else {
            self.conn
                .execute(
                    "INSERT INTO mem_access(scope,pilot,can_read,can_write) VALUES(?1,?2,?3,?4)
                     ON CONFLICT(scope,pilot) DO UPDATE SET can_read=excluded.can_read, can_write=excluded.can_write",
                    params![key(workspace), pilot, a.read as i64, a.write as i64],
                )
                .map_err(db)?;
        }
        Ok(())
    }

    /// Every setting that is not Auto, for the Memory page.
    pub fn mem_access_all(&self) -> Result<Vec<AccessRow>, String> {
        let mut st = self
            .conn
            .prepare(
                "SELECT scope, pilot, can_read, can_write FROM mem_access ORDER BY scope, pilot",
            )
            .map_err(db)?;
        let rows = st
            .query_map([], |r| {
                let scope: String = r.get(0)?;
                Ok(AccessRow {
                    workspace: (scope != PERSONAL).then_some(scope),
                    pilot: r.get(1)?,
                    access: Access {
                        read: r.get::<_, i64>(2)? != 0,
                        write: r.get::<_, i64>(3)? != 0,
                    },
                })
            })
            .map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    /// The side a note at `layer` homed in `home` lives on: the workspace, or `None` for Personal (a person's own layer
    /// and anything homed in the Personal workspace or nowhere).
    pub fn mem_side(&self, layer: Layer, home: Option<&str>) -> Option<String> {
        let personal = self.personal_workspace().ok();
        home.filter(|h| layer != Layer::Person && Some(*h) != personal.as_deref())
            .map(str::to_string)
    }

    /// The Pilot a thread's turns run as: its direct messages' Pilot, or the Pilot whose marker the thread carries.
    pub fn mem_pilot_of_thread(&self, thread: i64) -> Option<String> {
        self.dm_teammate(thread)
            .ok()
            .flatten()
            .or_else(|| self.session_pilot(thread))
            .filter(|p| !p.is_empty())
    }

    /// Whether `pilot` (none: the person) may read `e`.
    pub fn mem_pilot_reads(&self, pilot: Option<&str>, e: &MemEntry) -> bool {
        let Some(p) = pilot else { return true };
        let side = self.mem_side(e.layer, e.home.as_deref());
        self.mem_access(side.as_deref(), p).is_ok_and(|a| a.read)
    }

    /// `found` without what `pilot` may not read.
    pub fn mem_readable<T>(
        &self,
        pilot: Option<&str>,
        found: Vec<T>,
        entry: impl Fn(&T) -> &MemEntry,
    ) -> Vec<T> {
        if pilot.is_none() {
            return found;
        }
        found
            .into_iter()
            .filter(|x| self.mem_pilot_reads(pilot, entry(x)))
            .collect()
    }

    /// [`Store::mem_search`] as a run of `thread` may see it: without the sides its Pilot may not read.
    pub fn mem_search_in(
        &self,
        thread: i64,
        who: &Who,
        place: &Place,
        query: &str,
    ) -> Result<Vec<(MemEntry, bool)>, String> {
        let pilot = self.mem_pilot_of_thread(thread);
        let asker = super::Asker::of(who, pilot.as_deref());
        let found = self.mem_search_as(
            &asker,
            Some(thread),
            who,
            place,
            query,
            |e| self.mem_pilot_reads(pilot.as_deref(), e),
            usize::MAX,
        )?;
        Ok(self.mem_readable(pilot.as_deref(), found, |(e, _)| e))
    }

    /// Refused when `pilot` may not write on the side `workspace` names (`None`: Personal), saying so plainly.
    pub fn mem_may_write(
        &self,
        pilot: Option<&str>,
        workspace: Option<&str>,
    ) -> Result<(), String> {
        let Some(p) = pilot else { return Ok(()) };
        if self.mem_access(workspace, p)?.write {
            return Ok(());
        }
        Err(match workspace {
            None => format!("{p} may not add to your personal memory: you turned that off on the Memory page."),
            Some(_) => format!("{p} may not add to this workspace's memory: you turned that off on the Memory page."),
        })
    }

    /// [`Store::mem_may_write`] for a write a run of `thread` makes at `layer` in `place`.
    pub fn mem_may_write_in(&self, thread: i64, layer: Layer, place: &Place) -> Result<(), String> {
        let Some(p) = self.mem_pilot_of_thread(thread) else {
            return Ok(());
        };
        let (who, _) = self.mem_brain_seat(thread);
        let home = self.target(&who, place, layer).ok().and_then(|(_, h)| h);
        self.mem_may_write(Some(&p), self.mem_side(layer, home.as_deref()).as_deref())
    }
}
