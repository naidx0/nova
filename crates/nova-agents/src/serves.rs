//! Whether all that an agent left running are servers. One that waits at a port never ends by itself, so nobody waits
//! for it. What the system says about the processes counts, not what a program calls them.

use std::{sync::Arc, time::Duration};

use tokio::{
    task::{JoinHandle, spawn_blocking},
    time::{Instant, sleep_until},
};

use crate::{Event, process::Tree, runs::commands};

/// So long after the end of a turn, and from the last one on once a minute.
const LOOKS: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(10), Duration::from_secs(30)];
const THEN: Duration = Duration::from_secs(60);

/// When to look, and what was said last. It looks only between turns, and only while something is left.
#[derive(Default)]
pub(crate) struct Looks {
    left: Option<(usize, Vec<String>)>,
    /// The end of the turn or the last change, and how many looks there were since.
    since: Option<(Instant, u32)>,
    look: Option<JoinHandle<Option<bool>>>,
    said: Option<bool>,
}

impl Looks {
    /// What the program told. `busy`: a turn runs.
    pub fn hears(&mut self, events: &[Event], busy: bool) {
        let mut new = false;
        for event in events {
            match event {
                Event::Left(count, names) => {
                    let left = (*count > 0).then(|| (*count, names.clone()));
                    if left != self.left {
                        (self.left, self.said, new) = (left, None, true);
                    }
                }
                Event::Ended(..) => new = true,
                _ => {}
            }
        }
        if busy || self.left.is_none() {
            (self.since, self.look) = (None, None);
        } else if new || self.since.is_none() {
            (self.since, self.look) = (Some((Instant::now(), 0)), None);
        }
    }

    /// The next time that it is another answer than before. `own`: what ran before the first command.
    pub async fn next(&mut self, tree: &Arc<Tree>, own: &[u32]) -> bool {
        loop {
            if let Some(look) = &mut self.look {
                let serves = look.await.ok().flatten().unwrap_or(false);
                self.look = None;
                if self.said.replace(serves) != Some(serves) {
                    return serves;
                }
            }
            let (Some((since, looks)), Some((count, _))) = (&mut self.since, &self.left) else {
                return std::future::pending().await;
            };
            sleep_until(*since + after(*looks)).await;
            *looks += 1;
            let (own, count) = (own.to_vec(), *count);
            let tree = tree.clone();
            self.look = Some(spawn_blocking(move || serve(&tree, &own, count)));
        }
    }
}

fn after(looks: u32) -> Duration {
    LOOKS.get(looks as usize).copied().unwrap_or_else(|| LOOKS[2] + THEN * (looks - 2))
}

/// Whether each of these commands listens at a TCP port of this computer, itself or one that it started. Nothing: it
/// cannot be known, also when there are fewer commands than the program said, because one is a helper within it.
fn serve(tree: &Tree, own: &[u32], count: usize) -> Option<bool> {
    let all = commands(tree, own).filter(|all| all.len() >= count)?;
    Some(all.iter().all(|it| !it.ports.is_empty()))
}

/// Who listens at which ports of this computer, looked at once for many programs.
pub(crate) struct Doors(#[cfg(windows)] Vec<(u32, u16)>);

impl Doors {
    pub fn now() -> Self {
        Self(
            #[cfg(windows)]
            win::listen().unwrap_or_default(),
        )
    }

    pub fn of(&self, id: u32) -> Vec<u16> {
        #[cfg(windows)]
        return self.0.iter().filter(|it| it.0 == id).map(|it| it.1).collect();
        #[cfg(target_os = "macos")]
        return mac::ports(id).unwrap_or_default();
        #[cfg(not(any(windows, target_os = "macos")))]
        return linux(id);
    }
}

/// An open line between two programs, as one of them has it: whose it is, its own port and that of the other end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: u32,
    pub own: u16,
    pub far: u16,
}

/// The lines that these programs have open now, whoever began them.
pub fn lines(ids: &std::collections::HashSet<u32>) -> Vec<Line> {
    #[cfg(windows)]
    return win::lines().unwrap_or_default().into_iter().filter(|it| ids.contains(&it.id)).collect();
    // The system goes through all lines of the computer for each time that they are read, and nearly all see the same.
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut tables = std::collections::HashMap::new();
    #[cfg(not(windows))]
    ids.iter()
        .flat_map(|id| {
            #[cfg(target_os = "macos")]
            let all = mac::lines(*id).unwrap_or_default();
            #[cfg(not(target_os = "macos"))]
            let all = {
                let net = std::fs::read_link(format!("/proc/{id}/ns/net")).ok();
                net.map(|net| of(*id, tables.entry(net).or_insert_with(|| table(*id, "01")))).unwrap_or_default()
            };
            all.into_iter().map(|(own, far)| Line { id: *id, own, far })
        })
        .collect()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn linux(id: u32) -> Vec<u16> {
    of(id, &table(id, "0A")).into_iter().map(|it| it.0).collect()
}

/// The TCP lines that this program could see and that stand so, whoever they belong to: each by the name of its socket, with
/// the ports of both ends.
#[cfg(not(any(windows, target_os = "macos")))]
fn table(id: u32, stands: &str) -> Vec<(String, (u16, u16))> {
    let row = |line: &str| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let port = |at: usize| u16::from_str_radix(words[at].rsplit(':').next()?, 16).ok();
        let is = *words.get(3)? == stands;
        is.then(|| Some((format!("socket:[{}]", words.get(9)?), (port(1)?, port(2)?))))?
    };
    let read = |name| std::fs::read_to_string(format!("/proc/{id}/net/{name}")).unwrap_or_default();
    ["tcp", "tcp6"].map(read).iter().flat_map(|it| it.lines().filter_map(row).collect::<Vec<_>>()).collect()
}

/// Those of them that this program has open.
#[cfg(not(any(windows, target_os = "macos")))]
fn of(id: u32, table: &[(String, (u16, u16))]) -> Vec<(u16, u16)> {
    if table.is_empty() {
        return vec![];
    }
    let open = std::fs::read_dir(format!("/proc/{id}/fd")).into_iter().flatten().flatten();
    let open: Vec<_> = open.filter_map(|it| std::fs::read_link(it.path()).ok()).collect();
    let has = |name: &str| open.iter().any(|it| it.as_os_str() == name);
    table.iter().filter(|it| has(&it.0)).map(|it| it.1).collect()
}

#[cfg(windows)]
pub(crate) mod win {
    use windows_sys::Win32::{
        NetworkManagement::IpHelper::{
            GetExtendedTcpTable, TCP_TABLE_CLASS, TCP_TABLE_OWNER_PID_CONNECTIONS, TCP_TABLE_OWNER_PID_LISTENER,
        },
        Networking::WinSock::{AF_INET, AF_INET6},
    };

    /// Who listens at which TCP port. First how many rows there are; each is so many whole numbers, the program the last.
    pub fn listen() -> Option<Vec<(u32, u16)>> {
        let mut all = vec![];
        for (family, wide, port) in [(AF_INET, 6, 2), (AF_INET6, 14, 5)] {
            let table = table(family.into(), TCP_TABLE_OWNER_PID_LISTENER)?;
            all.extend(
                table[1..]
                    .chunks_exact(wide)
                    .take(table[0] as usize)
                    .map(|row| (row[wide - 1], (row[port] as u16).swap_bytes())),
            );
        }
        Some(all)
    }

    /// Every line that is open now. In both kinds of rows the port of the other end stands two or six after its own.
    pub fn lines() -> Option<Vec<super::Line>> {
        const OPEN: u32 = 5;
        let mut all = vec![];
        for (family, wide, state, own, far) in [(AF_INET, 6, 0, 2, 4), (AF_INET6, 14, 12, 5, 11)] {
            let table = table(family.into(), TCP_TABLE_OWNER_PID_CONNECTIONS)?;
            let port = |it: u32| (it as u16).swap_bytes();
            let rows = table[1..].chunks_exact(wide).take(table[0] as usize).filter(|row| row[state] == OPEN);
            all.extend(rows.map(|row| super::Line { id: row[wide - 1], own: port(row[own]), far: port(row[far]) }));
        }
        Some(all)
    }

    fn table(family: u32, class: TCP_TABLE_CLASS) -> Option<Vec<u32>> {
        let mut size = 0;
        // It may have grown since it said how much room it needs.
        for _ in 0..4 {
            let mut room = vec![0u32; size as usize / 4 + 64];
            size = size_of_val(&*room) as u32;
            // SAFETY: the size is that of the room, in bytes.
            let to = room.as_mut_ptr().cast();
            let said = unsafe { GetExtendedTcpTable(to, &mut size, 0, family, class, 0) };
            if said == 0 {
                return Some(room);
            }
        }
        None
    }
}

/// The calls of the system itself: a program that lists ports takes a hundred times as long.
#[cfg(target_os = "macos")]
mod mac {
    use std::ptr::null_mut;

    /// `struct socket_fdinfo` of <sys/proc_info.h>, which libc does not have: its size in numbers of four bytes, and
    /// where its kind and the state of a TCP connection stand.
    const WHOLE: usize = 792 / 4;
    const KIND: usize = 256 / 4;
    const STATE: usize = 344 / 4;
    const SOCKET: i32 = 3;
    const TCP: i32 = 2;
    const LISTENS: i32 = 1;
    const OPEN: i32 = 4;

    /// Where the port of the other end and its own one stand, the high byte first.
    const FAR: usize = 264 / 4;
    const PORT: usize = 268 / 4;

    pub fn ports(id: u32) -> Option<Vec<u16>> {
        Some(sockets(id, LISTENS)?.into_iter().map(|it| it.0).collect())
    }

    pub fn lines(id: u32) -> Option<Vec<(u16, u16)>> {
        sockets(id, OPEN)
    }

    /// The ports of both ends of those that stand so.
    fn sockets(id: u32, stands: i32) -> Option<Vec<(u16, u16)>> {
        let id = id as i32;
        let one = size_of::<libc::proc_fdinfo>();
        // SAFETY: without room it says how much it needs.
        let needs = unsafe { libc::proc_pidinfo(id, libc::PROC_PIDLISTFDS, 0, null_mut(), 0) };
        // It may open more meanwhile.
        let mut open: Vec<libc::proc_fdinfo> =
            Vec::with_capacity(usize::try_from(needs).ok().filter(|it| *it > 0)? / one + 16);
        let size = (open.capacity() * one) as i32;
        // SAFETY: it writes whole records, at most as many as there is room for.
        unsafe {
            let got = libc::proc_pidinfo(id, libc::PROC_PIDLISTFDS, 0, open.as_mut_ptr().cast(), size);
            open.set_len(usize::try_from(got).ok().filter(|it| *it > 0)? / one);
        }
        Some(
            open.iter()
                .filter(|it| it.proc_fdtype == libc::PROX_FDTYPE_SOCKET as u32)
                .filter_map(|it| {
                    let mut says = [0i32; WHOLE];
                    // SAFETY: the size is that of `says`, and it counts only when all of it was written.
                    let got = unsafe { libc::proc_pidfdinfo(id, it.proc_fd, SOCKET, says.as_mut_ptr().cast(), 792) };
                    let port = |at: usize| u16::from_be(says[at] as u16);
                    (got == 792 && says[KIND] == TCP && says[STATE] == stands).then(|| (port(PORT), port(FAR)))
                })
                .collect(),
        )
    }
}
