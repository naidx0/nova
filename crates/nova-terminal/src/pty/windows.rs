use super::{NOT_OURS, Pty, Shell, ours};
use nova_model::terminal::Size;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs::File,
    io, mem,
    os::windows::{
        ffi::OsStrExt,
        io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{Arc, Mutex, OnceLock, PoisonError},
    thread::sleep,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Console::{COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole, SetConsoleCtrlHandler},
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
        },
        Pipes::CreatePipe,
        Threading::{
            CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
            EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, GetProcessId, INFINITE,
            InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES,
            STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
        },
    },
};

/// The console that Windows draws for the program. Closing it ends everything in it, and the output with it.
struct Console(Mutex<Option<HPCON>>);

impl Console {
    fn close(&self) {
        let console = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(console) = console {
            // SAFETY: it was open, and it was taken out, so this happens once. Older Windows waits in here until the
            // output was read: whoever reads it is another thread.
            unsafe { ClosePseudoConsole(console) };
        }
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct Hold {
    console: Arc<Console>,
    process: Arc<OwnedHandle>,
    _job: Arc<OwnedHandle>,
    /// Who came into the job of a command. What a person starts in a shell is none of it.
    pub joins: Option<Arc<nova_first::Joins>>,
    /// It only starts the shell and waits for it, by this name. And the number of that, once it is there.
    behind: Option<String>,
    shell: OnceLock<u32>,
    /// What runs since before the shell stood at its prompt: `rests`.
    left: Mutex<Vec<u32>>,
}

pub struct Wait {
    console: Arc<Console>,
    process: Arc<OwnedHandle>,
}

impl Wait {
    pub fn done(self) -> Option<i32> {
        let process = self.process.as_raw_handle();
        let mut code = 0;
        // SAFETY: the handle is open as long as `self`, and `code` outlives the call.
        unsafe {
            WaitForSingleObject(process, INFINITE);
            GetExitCodeProcess(process, &raw mut code);
        }
        // The console still draws what came last.
        sleep(Duration::from_millis(50));
        self.console.close();
        Some(code as i32)
    }
}

impl Hold {
    /// The number of the shell.
    pub fn program(&self) -> u32 {
        // SAFETY: the handle is open as long as `self`.
        unsafe { GetProcessId(self.process.as_raw_handle()) }
    }

    /// On Windows the shell name comes from `front` or the configured shell.
    pub fn shell_name(&self) -> Option<String> {
        None
    }

    pub fn resize(&self, size: Size) {
        if let Some(console) = &*self.console.0.lock().unwrap_or_else(PoisonError::into_inner) {
            // SAFETY: it is open as long as it is in there, and the lock is held.
            unsafe { ResizePseudoConsole(*console, coord(size)) };
        }
    }

    pub fn hang_up(&self) {
        let console = self.console.clone();
        // It can wait for the output to be read, and who asks may be the one who lets it be read.
        std::thread::spawn(move || console.close());
    }

    pub fn kill(&self) {
        // SAFETY: the handle is open as long as `self`.
        unsafe { TerminateProcess(self.process.as_raw_handle(), 1) };
    }

    /// The number of the shell that one types in.
    fn shell(&self) -> u32 {
        let me = self.program();
        let Some(name) = &self.behind else { return me };
        if let Some(it) = self.shell.get() {
            return *it;
        }
        let all = nova_first::programs().unwrap_or_default();
        all.into_iter().find(|it| it.1 == me && it.2 == *name).map_or(me, |it| *self.shell.get_or_init(|| it.0))
    }

    /// A command runs in the shell.
    pub fn busy(&self) -> bool {
        let (shell, mut left) = (self.shell(), self.left.lock().unwrap_or_else(PoisonError::into_inner));
        if left.is_empty() {
            return nova_first::started(shell, |_, name| name != "conhost");
        }
        // Once one of them has ended, Windows gives its number to somebody else.
        let mut all = nova_first::programs().unwrap_or_default();
        all.retain(|it| it.1 == shell);
        left.retain(|id| all.iter().any(|it| it.0 == *id));
        all.iter().any(|it| it.2 != "conhost" && !left.contains(&it.0))
    }

    /// The shell stands at its prompt. What still runs there was left by the person's profile, and is no command.
    pub fn rests(&self) {
        let (shell, all) = (self.shell(), nova_first::programs().unwrap_or_default());
        let left = all.into_iter().filter(|it| it.1 == shell).map(|it| it.0).collect();
        *self.left.lock().unwrap_or_else(PoisonError::into_inner) = left;
    }

    pub fn folder(&self) -> Option<PathBuf> {
        None
    }

    pub fn runs(&self) -> Option<String> {
        None
    }
}

/// Windows lets nobody ask another program where it is.
pub fn folder(_: u32) -> Option<PathBuf> {
    None
}

fn coord(size: Size) -> COORD {
    COORD { X: size.cols as i16, Y: size.rows as i16 }
}

fn done(worked: i32) -> io::Result<()> {
    if worked == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// The end to read from and the end to write to.
fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let (mut read, mut write): (HANDLE, HANDLE) = (null_mut(), null_mut());
    // SAFETY: both pointers are to locals; nobody else has the handles that come back.
    unsafe {
        done(CreatePipe(&raw mut read, &raw mut write, null(), 0))?;
        Ok((OwnedHandle::from_raw_handle(read), OwnedHandle::from_raw_handle(write)))
    }
}

pub fn start(shell: &Shell, size: Size) -> io::Result<Pty> {
    let (typed, input) = pipe()?;
    let (output, drawn) = pipe()?;
    let mut console: HPCON = 0;
    // SAFETY: the console makes copies of both handles, and `console` outlives the call.
    let code =
        unsafe { CreatePseudoConsole(coord(size), typed.as_raw_handle(), drawn.as_raw_handle(), 0, &raw mut console) };
    if code != 0 {
        return Err(io::Error::from_raw_os_error(code & 0xffff));
    }
    let console = Arc::new(Console(Mutex::new(Some(console))));
    // Only the console may hold these, or the output would never end.
    drop((typed, drawn));
    let hold = launch(shell, &console)?;
    Ok(Pty {
        output: File::from(output),
        input: File::from(input),
        wait: super::Wait(Wait { console, process: hold.process.clone() }),
        hold,
    })
}

/// So long an interactive shell takes at most until it has found its console.
const BEGINS: Duration = Duration::from_secs(3);

/// Whatever is in it ends with its last handle, so also when Nova is killed. A helper without a console does not hear
/// ConPTY close, and neither does a shell that has not found its console yet: it stayed for good, and the console with it.
/// `lets_go`: a program in it may ask to be in no job, as installers and build servers do for what they leave running.
fn job(lets_go: bool) -> io::Result<OwnedHandle> {
    // SAFETY: the handle is checked and owned here.
    let job = unsafe {
        let job = CreateJobObjectW(null(), null());
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        OwnedHandle::from_raw_handle(job)
    };
    let more = if lets_go { JOB_OBJECT_LIMIT_BREAKAWAY_OK } else { 0 };
    limit(&job, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | more)?;
    Ok(job)
}

fn limit(job: &OwnedHandle, flags: u32) -> io::Result<()> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = flags;
    // SAFETY: the job is open as long as it is borrowed. The size and type match the requested information.
    done(unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )
    })
}

fn launch(shell: &Shell, console: &Arc<Console>) -> io::Result<Hold> {
    let program = find(&shell.program)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "this program is not on this computer"))?;
    let mut line = vec![];
    quote(&mut line, program.as_os_str());
    let command = match shell.args.as_slice() {
        [d, c, command] if shell.program.as_os_str() == "cmd" && d == "/d" && c == "/c" => Some(command),
        _ => None,
    };
    let job = Arc::new(job(command.is_none())?);
    let joins = command.map(|_| nova_first::Joins::of(job.as_handle()).map(Arc::new)).transpose()?;
    if let Some(command) = command {
        // With /s cmd removes just the outer quotes. Leave the command inside exactly as typed.
        line.extend(" /d /s /c \"".encode_utf16());
        line.extend(command.encode_wide());
        line.push(u16::from(b'"'));
    } else {
        for arg in &shell.args {
            line.push(u16::from(b' '));
            quote(&mut line, arg);
        }
    }
    line.push(0);
    let found = program;
    let program = wide(found.as_os_str());
    let folder = shell.folder.as_ref().map(|f| wide(f.as_os_str()));
    let environment = environment(shell.word.as_ref().filter(|_| command.is_some()));

    // SAFETY: plain numbers and pointers, for which zero is a value.
    let mut start: STARTUPINFOEXW = unsafe { mem::zeroed() };
    start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    // Without this the program would write to where the host writes, not to its console.
    start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    start.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
    start.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
    start.StartupInfo.hStdError = INVALID_HANDLE_VALUE;

    let handle = job.as_raw_handle();
    // Windows has a job of its own for all that runs of one program of the Store. Ours, given along with the start, would hold
    // that one: then a second shell is refused, or is in the job of the first. So it begins asleep and joins ours after that.
    let asleep = of_the_store(&found);
    let (count, flags) = if asleep { (1, CREATE_SUSPENDED) } else { (2, 0) };
    let mut size = 0;
    // SAFETY: asks only for the size, which it puts into a local; that it fails is how it answers.
    unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &raw mut size) };
    // In words, so that it lies where pointers may lie.
    let mut list = vec![0usize; size.div_ceil(size_of::<usize>())];
    let list: LPPROC_THREAD_ATTRIBUTE_LIST = list.as_mut_ptr().cast();
    start.lpAttributeList = list;
    let held = console.0.lock().unwrap_or_else(PoisonError::into_inner);
    let pty = held.ok_or(io::ErrorKind::NotConnected)?;
    // SAFETY: plain numbers and pointers.
    let mut made: PROCESS_INFORMATION = unsafe { mem::zeroed() };
    // SAFETY: the list has the size that was asked for and lives until it is deleted; every text ends in a zero and
    // outlives the call; the console is open while its lock is held. The console goes in as the value itself.
    unsafe {
        done(InitializeProcThreadAttributeList(list, count, 0, &raw mut size))?;
        let set = done(UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            pty as *const _,
            size_of::<HPCON>(),
            null_mut(),
            null(),
        ));
        // Whoever started the engine may have told it to pass over Ctrl+C, and a shell would take that from it.
        SetConsoleCtrlHandler(None, 0);
        let started = set.and_then(|()| {
            // Join before the first instruction. Assigning a running process can miss its first child.
            if !asleep {
                done(UpdateProcThreadAttribute(
                    list,
                    0,
                    PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                    (&raw const handle).cast(),
                    size_of::<HANDLE>(),
                    null_mut(),
                    null(),
                ))?;
            }
            done(CreateProcessW(
                program.as_ptr(),
                line.as_mut_ptr(),
                null(),
                null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | flags,
                environment.as_ptr().cast(),
                folder.as_ref().map_or(null(), |f| f.as_ptr()),
                (&raw const start).cast(),
                &raw mut made,
            ))
        });
        DeleteProcThreadAttributeList(list);
        started?;
        nova_first::behind(made.dwProcessId);
        let thread = OwnedHandle::from_raw_handle(made.hThread);
        let process = Arc::new(OwnedHandle::from_raw_handle(made.hProcess));
        if asleep {
            // Only a Nova that is killed before this leaves one behind: Windows has no way to start it that is safe from that.
            done(AssignProcessToJobObject(handle, process.as_raw_handle()))
                .and_then(|()| done(i32::from(ResumeThread(thread.as_raw_handle()) != u32::MAX)))
                .inspect_err(|_| _ = TerminateProcess(process.as_raw_handle(), 1))?;
        }
        if command.is_none() {
            // From then on ConPTY ends the shell, and what the person opens from there is in no job of ours.
            let job = Arc::downgrade(&job);
            std::thread::spawn(move || {
                sleep(BEGINS);
                let free = JOB_OBJECT_LIMIT_BREAKAWAY_OK | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
                job.upgrade().iter().for_each(|job| _ = limit(job, free));
            });
        }
        let (behind, shell, left) = (behind(&found), OnceLock::new(), Mutex::default());
        Ok(Hold { console: console.clone(), process, _job: job, joins, behind, shell, left })
    }
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// As every program takes its line apart: backslashes count only before a quote.
fn quote(line: &mut Vec<u16>, arg: &OsStr) {
    let (quote, slash) = (u16::from(b'"'), u16::from(b'\\'));
    line.push(quote);
    let mut slashes = 0;
    for unit in arg.encode_wide() {
        if unit == quote {
            line.extend(std::iter::repeat_n(slash, slashes + 1));
        }
        slashes = if unit == slash { slashes + 1 } else { 0 };
        line.push(unit);
    }
    line.extend(std::iter::repeat_n(slash, slashes));
    line.push(quote);
}

/// As it is, sorted without regard to capitals as Windows wants it, with our own names in it.
fn environment(word: Option<&(&'static str, String)>) -> Vec<u16> {
    let mut all: BTreeMap<OsString, (OsString, OsString)> =
        std::env::vars_os().map(|(name, value)| (name.to_ascii_uppercase(), (name, value))).collect();
    NOT_OURS.iter().for_each(|name| _ = all.remove(&OsStr::new(name).to_ascii_uppercase()));
    for (name, value) in ours().into_iter().chain(word.map(|(name, value)| (*name, &**value))) {
        all.insert(name.into(), (name.into(), value.into()));
    }
    let mut out = vec![];
    for (name, value) in all.into_values() {
        out.extend(name.encode_wide().chain([u16::from(b'=')]).chain(value.encode_wide()).chain([0]));
    }
    out.push(0);
    out
}

/// Git's `bin/bash.exe` is a small program that has the real one under it, `usr/bin/bash.exe`.
fn behind(program: &std::path::Path) -> Option<String> {
    let folder = program.parent().filter(|it| it.file_name().is_some_and(|it| it.eq_ignore_ascii_case("bin")))?;
    let real = folder.parent()?.join("usr/bin").join(program.file_name()?);
    real.is_file().then(|| program.file_stem().map(|it| it.to_string_lossy().to_lowercase()))?
}

fn find(program: &std::path::Path) -> Option<PathBuf> {
    let named = if program.extension().is_some() { program.to_owned() } else { program.with_extension("exe") };
    if named.components().count() > 1 {
        return [named, program.to_owned()].into_iter().find(|p| p.is_file());
    }
    let path = std::env::var_os("PATH")?;
    let on_path = std::env::split_paths(&path).map(|folder| folder.join(&named)).find(|p| p.is_file());
    // Git is on the path of most people with its tools, but not its shell. And Windows has a `bash` that is Linux.
    let git = || {
        let bash = named.file_stem()?.eq_ignore_ascii_case("bash");
        let folder = PathBuf::from(std::env::var_os("ProgramFiles")?).join("Git/bin/bash.exe");
        (bash && folder.is_file()).then_some(folder)
    };
    git().or(on_path)
}

/// What Windows puts on the path for it is a file with nothing in it. The program itself lies in the folder of its package,
/// whose name ends with the maker after `__`: `WindowsApps/Microsoft.PowerShell_7.7.1.0_x64__8wekyb3d8bbwe/pwsh.exe`.
fn of_the_store(program: &std::path::Path) -> bool {
    let mut folders = program.iter().skip_while(|it| !it.eq_ignore_ascii_case("WindowsApps")).skip(1);
    folders.next().is_some_and(|it| it.to_string_lossy().contains("__"))
        || std::fs::symlink_metadata(program).is_ok_and(|it| it.len() == 0)
}

/// What Windows' own terminal starts: PowerShell, the newer one if it is there.
pub fn usual() -> PathBuf {
    ["pwsh", "powershell"]
        .iter()
        .find_map(|name| find(name.as_ref()))
        .or_else(|| std::env::var_os("COMSPEC").map(PathBuf::from))
        .unwrap_or_else(|| "cmd.exe".into())
}

#[cfg(test)]
mod tests;
