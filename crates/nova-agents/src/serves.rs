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

/// By the numbers of its open sockets.
#[cfg(not(any(windows, target_os = "macos")))]
fn linux(id: u32) -> Vec<u16> {
    let read = |name: &str| std::fs::read_to_string(format!("/proc/{id}/net/{name}")).unwrap_or_default();
    let open = std::fs::read_dir(format!("/proc/{id}/fd")).into_iter().flatten().flatten();
    let open: Vec<String> =
        open.filter_map(|it| Some(std::fs::read_link(it.path()).ok()?.display().to_string())).collect();
    let row = |line: &str| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let listens = *words.get(3)? == "0A" && open.contains(&format!("socket:[{}]", words.get(9)?));
        listens.then(|| u16::from_str_radix(words[1].rsplit(':').next()?, 16).ok())?
    };
    [read("tcp"), read("tcp6")].iter().flat_map(|it| it.lines().filter_map(row).collect::<Vec<_>>()).collect()
}

#[cfg(windows)]
pub(crate) mod win {
    use windows_sys::Win32::{
        NetworkManagement::IpHelper::{GetExtendedTcpTable, TCP_TABLE_OWNER_PID_LISTENER},
        Networking::WinSock::{AF_INET, AF_INET6},
    };

    /// Who listens at which TCP port. First how many rows there are; each is so many whole numbers, the program the last.
    pub fn listen() -> Option<Vec<(u32, u16)>> {
        let mut all = vec![];
        for (family, wide, port) in [(AF_INET, 6, 2), (AF_INET6, 14, 5)] {
            let table = table(family.into())?;
            all.extend(
                table[1..]
                    .chunks_exact(wide)
                    .take(table[0] as usize)
                    .map(|row| (row[wide - 1], (row[port] as u16).swap_bytes())),
            );
        }
        Some(all)
    }

    fn table(family: u32) -> Option<Vec<u32>> {
        let mut size = 0;
        // It may have grown since it said how much room it needs.
        for _ in 0..4 {
            let mut room = vec![0u32; size as usize / 4 + 64];
            size = size_of_val(&*room) as u32;
            // SAFETY: the size is that of the room, in bytes.
            let to = room.as_mut_ptr().cast();
            let said = unsafe { GetExtendedTcpTable(to, &mut size, 0, family, TCP_TABLE_OWNER_PID_LISTENER, 0) };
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

    /// Where its own end of the connection stands, the high byte first.
    const PORT: usize = 268 / 4;

    pub fn ports(id: u32) -> Option<Vec<u16>> {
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
                    (got == 792 && says[KIND] == TCP && says[STATE] == LISTENS).then(|| u16::from_be(says[PORT] as u16))
                })
                .collect(),
        )
    }
}
