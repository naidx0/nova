//! What runs on this computer, asked of Windows in one question.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

use windows_sys::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation};
use windows_sys::Win32::Foundation::{STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING};

/// One program as it is now.
pub struct Seen {
    pub id: u32,
    pub parent: u32,
    /// Tenths of a microsecond since 1601.
    pub born: i64,
    /// Without its end.
    pub name: String,
    /// Time of processors that it had until now.
    pub time: Duration,
    /// What belongs to it alone, as the Task Manager counts it.
    pub bytes: u64,
}

/// The beginning of what the system says of each: the headers of Windows name only a few of these.
#[repr(C)]
struct One {
    next: u32,
    threads: u32,
    /// What belongs to it alone, as the Task Manager counts it.
    private: i64,
    faults: [u32; 2],
    cycles: u64,
    born: i64,
    user: i64,
    kernel: i64,
    name: UNICODE_STRING,
    priority: i32,
    id: usize,
    parent: usize,
}

/// So much room the last answer took. The system goes through all of them before it says that there is too little.
static ROOM: AtomicUsize = AtomicUsize::new(128 << 10);

/// One question for all of them, so that no program is opened.
pub fn seen() -> Vec<Seen> {
    let mut room = vec![0u64; ROOM.load(Relaxed)];
    for _ in 0..6 {
        let (bytes, mut needs) = (size_of_val(&*room) as u32, 0);
        // SAFETY: the size is that of the room, in bytes.
        let said = unsafe {
            NtQuerySystemInformation(SystemProcessInformation, room.as_mut_ptr().cast(), bytes, &raw mut needs)
        };
        match said {
            0 => return read(&room),
            STATUS_INFO_LENGTH_MISMATCH => {
                room = vec![0; (needs.max(bytes) as usize / 8) * 5 / 4];
                ROOM.store(room.len(), Relaxed);
            }
            _ => break,
        }
    }
    vec![]
}

fn read(room: &[u64]) -> Vec<Seen> {
    let (mut all, mut at) = (vec![], 0);
    while at + size_of::<One>() <= size_of_val(room) {
        // SAFETY: it lies whole in the room, where the system wrote one, and each begins at a multiple of eight.
        let it = unsafe { &*room.as_ptr().byte_add(at).cast::<One>() };
        // The first one is no program: it has the time in which nobody did anything. One without a thread has ended, and somebody
        // still holds it.
        if it.id != 0 && it.threads != 0 {
            let name = if it.name.Buffer.is_null() {
                String::new()
            } else {
                // SAFETY: the name lies in the same room, as long as it says.
                String::from_utf16_lossy(unsafe {
                    std::slice::from_raw_parts(it.name.Buffer, usize::from(it.name.Length) / 2)
                })
            };
            let bare = name
                .len()
                .checked_sub(4)
                .filter(|end| name.is_char_boundary(*end) && name[*end..].eq_ignore_ascii_case(".exe"));
            all.push(Seen {
                id: it.id as u32,
                parent: it.parent as u32,
                born: it.born,
                name: bare.map_or(name.as_str(), |end| &name[..end]).into(),
                time: Duration::from_nanos((it.user + it.kernel).max(0) as u64 * 100),
                bytes: it.private.max(0) as u64,
            });
        }
        if it.next == 0 {
            break;
        }
        at += it.next as usize;
    }
    all
}
