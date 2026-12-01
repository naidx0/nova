//! Windows ConPTY backend for pasted-code sign-in. Raw terminal output stays inside this module;
//! only the state machine's derived steps leave it.
#![cfg(windows)]

use super::{windows_command_line, windows_environment_block};
use std::path::Path;
use std::sync::Arc;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::Console::{ClosePseudoConsole, CreatePseudoConsole, COORD, HPCON};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject, CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
    STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

pub struct ChildExit {
    pub success: bool,
    pub display: String,
}

struct OwnedHandle(HANDLE);
impl OwnedHandle {
    fn raw(&self) -> HANDLE {
        self.0
    }
}
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
unsafe impl Send for OwnedHandle {}
unsafe impl Sync for OwnedHandle {}

struct OwnedPseudoConsole(HPCON);
impl Drop for OwnedPseudoConsole {
    fn drop(&mut self) {
        unsafe { ClosePseudoConsole(self.0) }
    }
}

pub struct Pty {
    process: Arc<OwnedHandle>,
    input_write: OwnedHandle,
    _console: OwnedPseudoConsole,
    pub output: async_channel::Receiver<Vec<u8>>,
    exit: async_channel::Receiver<ChildExit>,
}

impl Pty {
    pub fn write_input(&self, bytes: &[u8]) -> std::io::Result<()> {
        let mut written = 0u32;
        unsafe {
            WriteFile(
                self.input_write.raw(),
                Some(bytes),
                Some(&mut written),
                None,
            )
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        }
        if written as usize == bytes.len() {
            Ok(())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "the terminal took only part of the input",
            ))
        }
    }

    pub fn start_kill(&self) {
        unsafe {
            let _ = TerminateProcess(self.process.raw(), 1);
        }
    }

    pub async fn wait(&self) -> std::io::Result<ChildExit> {
        self.exit
            .recv()
            .await
            .map_err(|_| std::io::Error::other("the process waiter ended"))
    }
}

pub fn spawn(program: &Path, args: &[String], env: &[(String, String)]) -> std::io::Result<Pty> {
    unsafe {
        let mut input_read = HANDLE::default();
        let mut input_write = HANDLE::default();
        let mut output_read = HANDLE::default();
        let mut output_write = HANDLE::default();
        CreatePipe(&mut input_read, &mut input_write, None, 0)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        let input_read = OwnedHandle(input_read);
        let input_write = OwnedHandle(input_write);
        CreatePipe(&mut output_read, &mut output_write, None, 0)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        let output_read = OwnedHandle(output_read);
        let output_write = OwnedHandle(output_write);
        let console = OwnedPseudoConsole(
            CreatePseudoConsole(
                COORD { X: 1000, Y: 24 },
                input_read.raw(),
                output_write.raw(),
                0,
            )
            .map_err(|e| std::io::Error::other(e.to_string()))?,
        );

        let mut bytes = 0usize;
        let _ = InitializeProcThreadAttributeList(None, 1, None, &mut bytes);
        if bytes == 0 {
            return Err(std::io::Error::other(
                "the process attribute list size was not reported",
            ));
        }
        let mut backing = vec![0u8; bytes];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(backing.as_mut_ptr().cast());
        InitializeProcThreadAttributeList(Some(list), 1, None, &mut bytes)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        let attribute_result: std::io::Result<PROCESS_INFORMATION> = (|| {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                // PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE takes the HPCON handle value itself
                // (HPCON(pub isize) in windows 0.62), not a pointer to the local HPCON slot.
                Some(console.0 .0 as *const std::ffi::c_void),
                std::mem::size_of::<HPCON>(),
                None,
                None,
            )
            .map_err(|e| std::io::Error::other(e.to_string()))?;
            let mut startup = STARTUPINFOEXW::default();
            startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            // Clear inherited stdio when the parent has redirected pipes so the child binds to ConPTY.
            startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            startup.lpAttributeList = list;
            let mut command = windows_command_line(program, args);
            let environment = windows_environment_block(env);
            let mut info = PROCESS_INFORMATION::default();
            CreateProcessW(
                None,
                Some(windows::core::PWSTR(command.as_mut_ptr())),
                None,
                None,
                false,
                // PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE already attaches a headless ConPTY; adding
                // CREATE_NO_WINDOW prevents console attachment so ConPTY reads 0 bytes.
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                Some(environment.as_ptr().cast()),
                None,
                &startup.StartupInfo,
                &mut info,
            )
            .map_err(|e| std::io::Error::other(e.to_string()))?;
            Ok(info)
        })();
        DeleteProcThreadAttributeList(list);
        let info = attribute_result?;
        let _thread = OwnedHandle(info.hThread);
        drop(input_read);
        drop(output_write);
        let process = Arc::new(OwnedHandle(info.hProcess));

        let (out_tx, out_rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            let output_read = output_read;
            let mut buf = [0u8; 8192];
            loop {
                let mut read = 0u32;
                let ok = ReadFile(output_read.raw(), Some(&mut buf), Some(&mut read), None);
                if ok.is_err() || read == 0 {
                    break;
                }
                if out_tx.try_send(buf[..read as usize].to_vec()).is_err() {
                    break;
                }
            }
        });
        let (exit_tx, exit_rx) = async_channel::bounded(1);
        let wait_process = Arc::clone(&process);
        std::thread::spawn(move || {
            let event = WaitForSingleObject(wait_process.raw(), u32::MAX);
            let mut code = 1u32;
            let _ = GetExitCodeProcess(wait_process.raw(), &mut code);
            let _ = exit_tx.try_send(ChildExit {
                success: event == WAIT_OBJECT_0 && code == 0,
                display: format!("exit code {code}"),
            });
        });
        Ok(Pty {
            process,
            input_write,
            _console: console,
            output: out_rx,
            exit: exit_rx,
        })
    }
}
