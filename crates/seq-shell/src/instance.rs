//! One app on a store at a time. Opening a store settles the runs the last close left working and takes its
//! `approvals.sock`, so a second app on the same store would end the first one's live runs and answer its agents. The
//! Tauri app guards the person's own store with its single-instance plugin (a named mutex on Windows, a socket in /tmp
//! on macOS); a shell that opens that store takes or checks the same guard, and every shell holds a lock file in the
//! store folder for as long as it runs.
use std::fs::{File, OpenOptions};
use std::path::Path;

/// Held while the app has the store open; dropping it lets the next app in.
pub struct Instance {
    _lock: File,
    #[cfg(windows)]
    _guard: Option<win::Guard>,
}

#[cfg(unix)]
impl Drop for Instance {
    fn drop(&mut self) {
        // Closing this file alone leaves the lock held while a duplicate descriptor is open.
        let _ = fs2::FileExt::unlock(&self._lock);
    }
}

/// Claims `store_dir` for this process: `Ok(None)` when another app has it open. `guard_id` is the Tauri app's
/// identifier when `store_dir` is the store that app opens (its guard is checked, and held on Windows so the Tauri app
/// does not start on top of this one); `None` for any other store.
pub fn claim(store_dir: &Path, guard_id: Option<&str>) -> std::io::Result<Option<Instance>> {
    #[cfg(windows)]
    let guard = match guard_id.map(win::Guard::take).transpose()? {
        Some(None) => return Ok(None),
        g => g.flatten(),
    };
    #[cfg(target_os = "macos")]
    if guard_id.is_some_and(mac::app_running) {
        return Ok(None);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = guard_id;
    std::fs::create_dir_all(store_dir)?;
    let lock = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(store_dir.join("instance.lock"))?;
    use fs2::FileExt;
    if let Err(e) = lock.try_lock_exclusive() {
        // Windows reports a held lock as ERROR_LOCK_VIOLATION, not WouldBlock.
        let held = e.kind() == std::io::ErrorKind::WouldBlock
            || e.raw_os_error() == fs2::lock_contended_error().raw_os_error();
        return if held { Ok(None) } else { Err(e) };
    }
    Ok(Some(Instance {
        _lock: lock,
        #[cfg(windows)]
        _guard: guard,
    }))
}

/// The Tauri plugin's mutex, `<identifier>-sim` (tauri-plugin-single-instance, platform_impl/windows.rs).
#[cfg(windows)]
pub mod win {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, HANDLE,
    };
    use windows::Win32::System::Threading::CreateMutexW;

    pub struct Guard(HANDLE);

    // A handle is a process-wide token; it is only closed on drop.
    unsafe impl Send for Guard {}
    unsafe impl Sync for Guard {}

    impl Guard {
        /// Creates the mutex the Tauri app creates on start (`initial_owner` as it passes it), or `None` when one
        /// exists: that app, or another copy of this one on the same store, is running.
        pub fn create(id: &str, initial_owner: bool) -> std::io::Result<Option<Guard>> {
            let name: Vec<u16> = format!("{id}-sim").encode_utf16().chain([0]).collect();
            match unsafe { CreateMutexW(None, initial_owner, PCWSTR(name.as_ptr())) } {
                Ok(h) if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS => {
                    let _ = unsafe { CloseHandle(h) };
                    Ok(None)
                }
                Ok(h) => Ok(Some(Guard(h))),
                // Made by an elevated copy: it exists.
                Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => Ok(None),
                Err(e) => Err(std::io::Error::other(e)),
            }
        }

        pub fn take(id: &str) -> std::io::Result<Option<Guard>> {
            Self::create(id, false)
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// The Tauri plugin's socket, `/tmp/<identifier with . and - as _>_si.sock` (platform_impl/macos.rs): it accepts while
/// that app runs.
#[cfg(target_os = "macos")]
pub mod mac {
    pub fn socket(id: &str) -> std::path::PathBuf {
        format!("/tmp/{}_si.sock", id.replace(['.', '-'], "_")).into()
    }

    pub fn app_running(id: &str) -> bool {
        std::os::unix::net::UnixStream::connect(socket(id)).is_ok()
    }
}

#[cfg(all(test, unix))]
#[test]
fn dropping_an_instance_releases_the_lock_while_a_duplicate_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let take = || claim(dir.path(), None).unwrap();
    let first = take().unwrap();
    let duplicate = first._lock.try_clone().unwrap();
    assert!(take().is_none(), "must exclude a second open while live");
    drop(first);
    let second = take().expect("must reopen on drop even with a duplicate");
    drop(duplicate);
    assert!(
        take().is_none(),
        "closing the old descriptor must leave the new lock held"
    );
    drop(second);
    assert!(take().is_some());
}
