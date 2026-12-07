//! What a `ReadDirectoryChangesW` completion status asks the watcher to do. Kept pure (no Win32 types) and
//! out of `windows.rs` so the decision is unit-tested on hosts where the Win32 path cannot run (Sequence
//! patch: upstream dropped every error but `ERROR_OPERATION_ABORTED` without telling the event handler, so
//! Nova's `on_dead` never fired and account changes stopped silently).

// The status values `completion` decides on, as `windows_sys::Win32::Foundation` names them; literals so
// this file compiles and tests without windows-sys.
pub const ERROR_SUCCESS: u32 = 0;
pub const ERROR_ACCESS_DENIED: u32 = 5;
pub const ERROR_NOTIFY_ENUM_DIR: u32 = 0x4FE;
pub const ERROR_OPERATION_ABORTED: u32 = 995;

/// What `handle_event` does with a `ReadDirectoryChangesW` completion status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    /// The watch was dropped or the server stopped: free the request, say nothing.
    Abort,
    /// The read finished: parse the buffer and deliver the events.
    Events,
    /// The watched directory is gone: drop the watch, say nothing.
    Gone,
    /// The change buffer overflowed and events were lost: flag a rescan to the handler, keep watching.
    Rescan,
    /// The read failed: deliver the error to the handler, then drop the watch.
    Failed(u32),
}

/// `dir_exists` is asked for lazily (the `ERROR_ACCESS_DENIED` branch only).
pub fn completion(error_code: u32, dir_exists: impl Fn() -> bool) -> Completion {
    match error_code {
        ERROR_SUCCESS => Completion::Events,
        ERROR_OPERATION_ABORTED => Completion::Abort,
        ERROR_ACCESS_DENIED if !dir_exists() => Completion::Gone,
        ERROR_ACCESS_DENIED => Completion::Events,
        ERROR_NOTIFY_ENUM_DIR => Completion::Rescan,
        other => Completion::Failed(other),
    }
}
