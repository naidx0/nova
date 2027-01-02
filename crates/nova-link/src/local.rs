use crate::{Door, Later, Road, Stream};
use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::sleep;

/// So long until the next try when nobody could be let in, as when the system has no number left for one more line.
const AGAIN: Duration = Duration::from_millis(100);

/// The way to the host that owns a data folder on this computer. Only the person who runs it gets in, and only a host
/// that this same person runs is trusted.
#[derive(Clone, Debug)]
pub struct Local(PathBuf);

impl Local {
    pub fn of(folder: &Path) -> io::Result<Self> {
        std::path::absolute(folder).map(Self)
    }

    /// The number of the program that opened it.
    pub async fn host(&self) -> Option<u32> {
        system::host(&self.0).await
    }

    /// Opens the door. The host must hold the data folder's lock first.
    pub fn listen(&self) -> io::Result<LocalDoor> {
        system::listen(&self.0).map(LocalDoor)
    }
}

impl Road for Local {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(system::dial(&self.0))
    }
}

pub struct LocalDoor(system::Listener);

/// It is open as long as it is there. What goes wrong is between it and one who came, and says nothing about the next.
impl Door for LocalDoor {
    fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            loop {
                match system::next(&mut self.0).await {
                    Err(_) => sleep(AGAIN).await,
                    came => return came,
                }
            }
        })
    }
}

/// A Unix socket in the data folder. The folder is only for its owner; both ends also ask the system who the other is.
#[cfg(unix)]
mod system {
    use crate::Stream;
    use std::{
        fs, io,
        os::unix::fs::{MetadataExt, PermissionsExt},
        path::Path,
    };
    use tokio::net::{UnixListener, UnixStream};

    pub struct Listener(pub(super) UnixListener, pub(super) u32);

    pub fn listen(folder: &Path) -> io::Result<Listener> {
        let place = &folder.join("host.sock");
        // One that a dead host left; the lock on the folder says it is not in use.
        fs::remove_file(place).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })?;
        let door = UnixListener::bind(place)?;
        fs::set_permissions(place, fs::Permissions::from_mode(0o600))?;
        let me = fs::metadata(place)?.uid();
        Ok(Listener(door, me))
    }

    pub async fn next(door: &mut Listener) -> io::Result<Box<dyn Stream>> {
        loop {
            let (stream, _) = door.0.accept().await?;
            // Of who has left before this, a Mac says no name.
            if stream.peer_cred().is_ok_and(|it| it.uid() == door.1) {
                return Ok(Box::new(stream));
            }
        }
    }

    pub async fn host(folder: &Path) -> Option<u32> {
        let stream = UnixStream::connect(folder.join("host.sock")).await.ok()?;
        stream.peer_cred().ok()?.pid().map(|it| it as u32)
    }

    pub async fn dial(folder: &Path) -> io::Result<Box<dyn Stream>> {
        let stream = UnixStream::connect(folder.join("host.sock")).await?;
        if stream.peer_cred()?.uid() != fs::metadata(folder)?.uid() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(Box::new(stream))
    }
}

/// A named pipe. By default anyone on the computer could read from one, so it is made with a list of its own that names
/// one person. Names are shared by everyone on the computer, so each start takes a new one that nobody can know before,
/// and writes it into the folder. The window also checks whose pipe it is.
#[cfg(windows)]
mod system {
    use crate::Stream;
    use std::{io, os::windows::io::AsRawHandle, path::Path, ptr::null_mut, time::Duration};
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
    use uuid::Uuid;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_PIPE_BUSY, HANDLE, LocalFree},
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
                SE_KERNEL_OBJECT,
            },
            GetTokenInformation, OWNER_SECURITY_INFORMATION, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
            TokenUser,
        },
        System::{
            Pipes::GetNamedPipeServerProcessId,
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    };

    pub struct Listener(String, NamedPipeServer);

    /// In the folder: the name of the last start's pipe.
    const DOOR: &str = "host.door";

    fn name(id: Uuid) -> String {
        format!(r"\\.\pipe\nova-{}", id.simple())
    }

    pub fn listen(folder: &Path) -> io::Result<Listener> {
        let id = Uuid::now_v7();
        let door = Listener(name(id), make(&name(id), true)?);
        std::fs::write(folder.join(DOOR), id.to_string())?;
        Ok(door)
    }

    pub async fn next(door: &mut Listener) -> io::Result<Box<dyn Stream>> {
        door.1.connect().await?;
        let next = make(&door.0, false)?;
        Ok(Box::new(std::mem::replace(&mut door.1, next)))
    }

    pub async fn host(folder: &Path) -> Option<u32> {
        let id = std::fs::read_to_string(folder.join(DOOR)).ok()?;
        let pipe = ClientOptions::new().open(name(id.parse().ok()?)).ok()?;
        if owner(pipe.as_raw_handle()).ok()? != me().ok()? {
            return None;
        }
        let mut host = 0;
        // SAFETY: the pipe is open, and the number outlives the call.
        (unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut host) } != 0).then_some(host)
    }

    pub async fn dial(folder: &Path) -> io::Result<Box<dyn Stream>> {
        let id = std::fs::read_to_string(folder.join(DOOR))?;
        let name = name(id.parse().map_err(|_| io::ErrorKind::NotFound)?);
        // Busy only for the moment between one window and the next.
        let mut tries = 0;
        let pipe = loop {
            match ClientOptions::new().open(&name) {
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && tries < 100 => tries += 1,
                other => break other?,
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        if owner(pipe.as_raw_handle())? != me()? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(Box::new(pipe))
    }

    fn make(name: &str, first: bool) -> io::Result<NamedPipeServer> {
        let me = me()?;
        // Owner, and a protected list with one entry: everything for this person, nothing for anyone else.
        let rights: Vec<u16> = format!("O:{me}D:P(A;;GA;;;{me})\0").encode_utf16().collect();
        let mut list = null_mut();
        // SAFETY: `rights` ends with a zero; `list` is given back below, after its last use.
        unsafe {
            check(ConvertStringSecurityDescriptorToSecurityDescriptorW(rights.as_ptr(), 1, &mut list, null_mut()))?;
            let mut attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: list,
                bInheritHandle: 0,
            };
            let mut options = ServerOptions::new();
            options.first_pipe_instance(first).reject_remote_clients(true);
            let pipe = options.create_with_security_attributes_raw(name, (&raw mut attributes).cast());
            LocalFree(list);
            pipe
        }
    }

    /// The person this program runs as, as the system writes them down.
    fn me() -> io::Result<String> {
        let mut token: HANDLE = null_mut();
        // Room for the struct and the longest id behind it, aligned.
        let mut user = [0u64; 16];
        // SAFETY: the token is closed once; `user` is big enough or the call says no.
        unsafe {
            check(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token))?;
            let mut length = 0;
            let size = size_of_val(&user) as u32;
            let got = check(GetTokenInformation(token, TokenUser, user.as_mut_ptr().cast(), size, &mut length));
            CloseHandle(token);
            got?;
            text((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid)
        }
    }

    fn owner(pipe: HANDLE) -> io::Result<String> {
        let (mut sid, mut list): (PSID, _) = (null_mut(), null_mut());
        // SAFETY: `sid` points into `list`, which is given back after its last use.
        unsafe {
            let (kind, what) = (SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION);
            let error = GetSecurityInfo(pipe, kind, what, &mut sid, null_mut(), null_mut(), null_mut(), &mut list);
            if error != 0 {
                return Err(io::Error::from_raw_os_error(error as i32));
            }
            let owner = text(sid);
            LocalFree(list);
            owner
        }
    }

    /// # Safety
    /// `sid` must be a valid id.
    unsafe fn text(sid: PSID) -> io::Result<String> {
        let mut text = null_mut();
        // SAFETY: the system gives a text that ends with a zero, given back after it is read.
        unsafe {
            check(ConvertSidToStringSidW(sid, &mut text))?;
            let length = (0..).take_while(|i| *text.add(*i) != 0).count();
            let all = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
            LocalFree(text.cast());
            Ok(all)
        }
    }

    fn check(ok: i32) -> io::Result<()> {
        if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::fd::AsFd, os::unix::fs::MetadataExt};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{UnixListener, UnixSocket, UnixStream},
        time::timeout,
    };

    /// As when it has no number left for one more line. Here it refuses because nobody listens at the place yet; a Mac only
    /// waits then.
    #[tokio::test]
    async fn who_comes_after_the_system_refused_for_a_while_gets_in() {
        let folder = tempfile::tempdir().unwrap();
        let place = &folder.path().join("host.sock");
        let socket = UnixSocket::new_stream().unwrap();
        socket.bind(place).unwrap();
        let same = std::os::unix::net::UnixListener::from(socket.as_fd().try_clone_to_owned().unwrap());
        let me = fs::metadata(place).unwrap().uid();
        let mut door = LocalDoor(system::Listener(UnixListener::from_std(same).unwrap(), me));
        #[cfg(target_os = "linux")]
        assert!(system::next(&mut door.0).await.is_err(), "the specimen");
        let said = timeout(Duration::from_millis(300), door.next()).await;
        assert!(said.is_err(), "the door is done: {:?}", said.map(|it| it.err()));

        let _listens = socket.listen(8).unwrap();
        let mut stays = UnixStream::connect(place).await.unwrap();
        let mut came = timeout(Duration::from_secs(20), door.next()).await.unwrap().unwrap();
        stays.write_all(b"here").await.unwrap();
        let mut words = [0; 4];
        came.read_exact(&mut words).await.unwrap();
        assert_eq!(&words, b"here");
    }
}
