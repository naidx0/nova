//! Profile discovery. The file identifies a generation. Only local IPC can deliver its in-memory bearer.
use crate::boot::Paths;
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use tokio::io::AsyncWriteExt;

pub fn nonce<const N: usize>() -> io::Result<String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub struct Endpoint {
    path: PathBuf,
    pub hello: Value,
    task: tokio::task::JoinHandle<()>,
}

impl Endpoint {
    // Only the holder of the store and data directory locks may replace a stale endpoint.
    pub fn publish(paths: &Paths, port: u16, credential: &str) -> io::Result<Self> {
        let generation = nonce::<16>()?;
        let pid = std::process::id();
        let hello = json!({"host_generation":generation,"pid":pid});
        let profile = std::env::var_os("SEQUENCE_DEBUG_PROFILE")
            .filter(|s| !s.is_empty())
            .map(std::path::absolute)
            .transpose()?;
        let descriptor = json!({"host_generation":generation,"pid":pid,"port":port,"profile":profile,"version":env!("CARGO_PKG_VERSION")});
        let data = std::path::absolute(&paths.data)?;
        let secret = format!(
            "{}\n",
            json!({"host_generation":generation,"pid":pid,"port":port,"credential":credential,"data":data,"profile":profile})
        );
        let path = paths.data.join("host.json");
        let tmp = paths.data.join(format!("host-{generation}.tmp"));
        let mut file = private_file(&tmp)?;
        let result = (|| {
            file.write_all(descriptor.to_string().as_bytes())?;
            drop(file);
            let task = serve(&paths.data, &generation, secret)?;
            let endpoint = Self { path, hello, task };
            fs::rename(&tmp, &endpoint.path)?;
            Ok(endpoint)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.task.abort();
        let _ = fs::remove_file(&self.path);
        #[cfg(unix)]
        let _ = fs::remove_file(self.path.with_file_name("host.sock"));
    }
}

#[cfg(unix)]
fn private_file(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)
}

#[cfg(unix)]
fn serve(data: &Path, _: &str, secret: String) -> io::Result<tokio::task::JoinHandle<()>> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
    let path = data.join("host.sock");
    let uid = unsafe { libc::geteuid() };
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if !meta.file_type().is_socket() || meta.uid() != uid {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        fs::remove_file(&path)?;
    }
    let listener = tokio::net::UnixListener::bind(&path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            if stream.peer_cred().is_ok_and(|peer| peer.uid() == uid) {
                let _ = stream.write_all(secret.as_bytes()).await;
            }
        }
    }))
}

#[cfg(windows)]
use windows::Win32::Security::SECURITY_ATTRIBUTES;

#[cfg(windows)]
fn owner_only<T>(create: impl FnOnce(&mut SECURITY_ATTRIBUTES) -> io::Result<T>) -> io::Result<T> {
    use windows::Win32::{
        Foundation::{LocalFree, HLOCAL},
        Security::{
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
            PSECURITY_DESCRIPTOR,
        },
    };
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // Protected DACL. Only the object's owner, with no grants inherited from the parent.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            windows::core::w!("D:P(A;;FA;;;OW)"),
            1,
            &mut descriptor,
            None,
        )
        .map_err(io::Error::other)?;
    }
    let result = create(&mut SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    });
    unsafe {
        let _ = LocalFree(Some(HLOCAL(descriptor.0)));
    }
    result
}

#[cfg(windows)]
fn private_file(path: &Path) -> io::Result<fs::File> {
    use std::os::windows::{ffi::OsStrExt, io::FromRawHandle};
    use windows::Win32::Storage::FileSystem::*;
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    owner_only(|attrs| unsafe {
        let h = CreateFileW(
            windows::core::PCWSTR(path.as_ptr()),
            FILE_GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            Some(attrs),
            CREATE_NEW,
            FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
        .map_err(io::Error::other)?;
        Ok(fs::File::from_raw_handle(h.0))
    })
}

#[cfg(windows)]
fn serve(_: &Path, generation: &str, secret: String) -> io::Result<tokio::task::JoinHandle<()>> {
    use tokio::{io::AsyncReadExt, net::windows::named_pipe::ServerOptions};
    let name = format!(r"\\.\pipe\nova-{generation}");
    let create = move |first| {
        owner_only(|attrs| unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(&name, std::ptr::from_mut(attrs).cast())
        })
    };
    let mut listener = create(true)?;
    Ok(tokio::spawn(async move {
        while listener.connect().await.is_ok() {
            let Ok(next) = create(false) else { break };
            let mut pipe = std::mem::replace(&mut listener, next);
            // Keep the instance until the reader closes. Disconnecting discards unread bytes.
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), async {
                pipe.write_all(secret.as_bytes()).await?;
                pipe.read_u8().await
            })
            .await;
            let _ = pipe.disconnect();
        }
    }))
}
