//! Who came into a job and who has gone from it, as Windows tells it. Nobody has to wait for that: it lies there until it is
//! asked for.

use std::{
    io,
    os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
};

use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::{
        IO::{CreateIoCompletionPort, GetQueuedCompletionStatus},
        JobObjects::{
            JOBOBJECT_ASSOCIATE_COMPLETION_PORT, JobObjectAssociateCompletionPortInformation, SetInformationJobObject,
        },
    },
};

/// `JOB_OBJECT_MSG_NEW_PROCESS`, and the two for one that has ended.
const CAME: u32 = 6;
const WENT: [u32; 2] = [7, 8];

pub struct Joins(OwnedHandle);

impl Joins {
    /// Before the first program is in it.
    pub fn of(job: BorrowedHandle<'_>) -> io::Result<Self> {
        // SAFETY: the port is checked and owned here, the job is open, and the size is that of what is given.
        unsafe {
            let port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, null_mut(), 0, 1);
            if port.is_null() {
                return Err(io::Error::last_os_error());
            }
            let port = OwnedHandle::from_raw_handle(port);
            let to =
                JOBOBJECT_ASSOCIATE_COMPLETION_PORT { CompletionKey: null_mut(), CompletionPort: port.as_raw_handle() };
            let (what, long) = (JobObjectAssociateCompletionPortInformation, size_of_val(&to) as u32);
            if SetInformationJobObject(job.as_raw_handle(), what, (&raw const to).cast(), long) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(port))
        }
    }

    /// Since it was asked last, in order: a number, and whether that one came.
    pub fn news(&self) -> Vec<(u32, bool)> {
        let mut all = vec![];
        loop {
            let (mut what, mut key, mut id) = (0, 0, null_mut());
            // SAFETY: each pointer is to a local. What stands where else a pointer comes back is the number of a program.
            if unsafe { GetQueuedCompletionStatus(self.0.as_raw_handle(), &raw mut what, &raw mut key, &raw mut id, 0) }
                == 0
            {
                return all;
            }
            if what == CAME || WENT.contains(&what) {
                all.push((id as usize as u32, what == CAME));
            }
        }
    }
}

/// Two commands come, and the first has gone by the time that somebody asks.
#[test]
#[allow(clippy::unwrap_used)]
fn a_job_says_who_came_and_who_went() {
    use std::os::windows::{io::AsHandle, process::CommandExt};
    use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
    // SAFETY: the job is owned here.
    let job = unsafe { OwnedHandle::from_raw_handle(CreateJobObjectW(null_mut(), null_mut())) };
    let joins = Joins::of(job.as_handle()).unwrap();
    let begins = || {
        let mut it = std::process::Command::new("cmd");
        it.args(["/c", "pause"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null());
        let it = it.creation_flags(0x0800_0000).spawn().unwrap();
        // SAFETY: both are open.
        assert_ne!(unsafe { AssignProcessToJobObject(job.as_raw_handle(), it.as_raw_handle()) }, 0);
        it
    };
    let (mut first, mut second) = (begins(), begins());
    first.kill().unwrap();
    first.wait().unwrap();
    let mut all = vec![];
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while all.len() < 3 && std::time::Instant::now() < end {
        // What draws the console of each comes, too.
        all.extend(joins.news().into_iter().filter(|it| [first.id(), second.id()].contains(&it.0)));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    second.kill().unwrap();
    second.wait().unwrap();
    assert_eq!(all, [(first.id(), true), (second.id(), true), (first.id(), false)]);
}
