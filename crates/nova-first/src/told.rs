//! What a program was told when it began, asked of Windows.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ};

/// Where a program has the record of its start, in there what it was told, and how many bytes that is. No header names them,
/// and they are where they were since Windows Vista.
const RECORD: usize = 0x20;
const TOLD: usize = 0x80;
const LONG: usize = 0x3f0;
/// More than that nobody reads.
const MOST: usize = 1 << 20;

/// What stands for this word in the environment that the program began with.
pub fn told(id: u32, word: &str) -> Option<String> {
    // SAFETY: the handle is checked, and closed when it goes.
    let it = unsafe {
        let it = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, id);
        (!it.is_null()).then(|| OwnedHandle::from_raw_handle(it))?
    };
    // Its end, its own block, and four more words.
    let mut about = [0usize; 6];
    // SAFETY: the handle is open, and the size is that of the room.
    let said = unsafe {
        let long = size_of_val(&about) as u32;
        let to = about.as_mut_ptr().cast();
        NtQueryInformationProcess(it.as_raw_handle(), ProcessBasicInformation, to, long, std::ptr::null_mut())
    };
    if said < 0 || about[1] == 0 {
        return None;
    }
    let word_at = |at: usize| read::<usize>(&it, at, 1).map(|it| it[0]).filter(|it| *it != 0);
    let record = word_at(about[1] + RECORD)?;
    let (from, long) = (word_at(record + TOLD)?, word_at(record + LONG)?);
    let all = read::<u16>(&it, from, long.min(MOST) / 2)?;
    all.split(|c| *c == 0).map(String::from_utf16_lossy).find_map(|line| {
        let (name, value) = line.split_once('=')?;
        name.eq_ignore_ascii_case(word).then(|| value.to_owned())
    })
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
