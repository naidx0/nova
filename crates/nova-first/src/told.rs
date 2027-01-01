//! What a program was told when it began, asked of Windows.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ};

/// Where a program has the record of its start, in there what it was told, and how many bytes that is. No header names them,
/// and they are where they were since Windows Vista.
const RECORD: usize = 0x20;
const CONSOLE: usize = 0x10;
const TOLD: usize = 0x80;
const FLAGS: usize = 0xa4;
const LONG: usize = 0x3f0;
/// More than that nobody reads.
const MOST: usize = 1 << 20;
/// `ProcessConsoleHostProcess`.
const HOST: i32 = 49;

/// How a program was started.
pub struct Start {
    /// The number that whoever started it had. It may be somebody else's by now.
    pub by: u32,
    /// What stands for the word in its environment.
    pub told: Option<String>,
    /// It was to get a console of its own, and has not got it yet.
    pub opens_a_console: bool,
    /// Whoever started it said where its words go.
    pub heard: bool,
    /// The program that draws its console, once there is one.
    pub console: Option<u32>,
}

/// What stands for this word in the environment that the program began with.
pub fn told(id: u32, word: &str) -> Option<String> {
    start(id, word)?.told
}

/// Nothing: Windows does not let Nova read it.
pub fn start(id: u32, word: &str) -> Option<Start> {
    // SAFETY: the handle is checked, and closed when it goes.
    let it = unsafe {
        let it = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, id);
        (!it.is_null()).then(|| OwnedHandle::from_raw_handle(it))?
    };
    // Its end, its own block, and four more words.
    let about = asks::<6>(&it, ProcessBasicInformation)?;
    let word_at = |at: usize| read::<usize>(&it, at, 1).map(|it| it[0]);
    let there = |at: usize| word_at(at).filter(|it| *it != 0);
    let record = there(Some(about[1]).filter(|it| *it != 0)? + RECORD)?;
    let (from, long) = (there(record + TOLD)?, there(record + LONG)?);
    let all = read::<u16>(&it, from, long.min(MOST) / 2)?;
    let told = all.split(|c| *c == 0).map(String::from_utf16_lossy).find_map(|line| {
        let (name, value) = line.split_once('=')?;
        name.eq_ignore_ascii_case(word).then(|| value.to_owned())
    });
    // The two lowest bits say something else.
    let console = asks::<1>(&it, HOST).map(|it| (it[0] & !3) as u32).filter(|it| *it != 0);
    Some(Start {
        by: about[5] as u32,
        told,
        // `CONSOLE_NEW_CONSOLE`.
        opens_a_console: word_at(record + CONSOLE)? == -2_isize as usize,
        // `STARTF_USESTDHANDLES`.
        heard: read::<u32>(&it, record + FLAGS, 1)?[0] & 0x100 != 0,
        console,
    })
}

fn asks<const MANY: usize>(it: &OwnedHandle, what: i32) -> Option<[usize; MANY]> {
    let mut room = [0usize; MANY];
    // SAFETY: the handle is open, and the size is that of the room.
    let said = unsafe {
        let long = size_of_val(&room) as u32;
        NtQueryInformationProcess(it.as_raw_handle(), what, room.as_mut_ptr().cast(), long, std::ptr::null_mut())
    };
    (said >= 0).then_some(room)
}

fn read<T: Default + Copy>(it: &OwnedHandle, at: usize, many: usize) -> Option<Vec<T>> {
    let mut room = vec![T::default(); many];
    let (bytes, mut got) = (size_of_val(&*room), 0);
    // SAFETY: the handle is open, the size is that of the room, and what comes is plain numbers. The other program's address is
    // only looked up by the system.
    let read =
        unsafe { ReadProcessMemory(it.as_raw_handle(), at as *const _, room.as_mut_ptr().cast(), bytes, &raw mut got) };
    (read != 0 && got == bytes).then_some(room)
}
