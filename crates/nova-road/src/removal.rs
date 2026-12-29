//! Remember a removal even if the credential store is locked. These files can only deny access.
use crate::{Identity, keys::KeyStore};
use iroh::EndpointId;
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) fn name(id: EndpointId) -> String {
    Sha256::digest(id.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Identity {
    /// Open a native engine with one private folder per store. Finish any removal before listening.
    pub fn in_folder(store: Arc<dyn KeyStore>, folder: &Path) -> io::Result<Self> {
        let mut who = Self::open(store)?;
        let dir = folder.join("removed");
        fs::create_dir_all(&dir)?;
        let mut holds = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let file = entry.file_name();
            let tag = file.to_str().ok_or(io::ErrorKind::InvalidData)?;
            if !entry.file_type()?.is_file()
                || entry.metadata()?.len() != 0
                || tag.len() != 64
                || !tag.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            who.record.forget(|id| name(id) == tag);
            holds.push(entry.path());
        }
        if !holds.is_empty() {
            who.record.save(who.store.as_ref())?;
            for file in holds {
                finish(file)?;
            }
        }
        who.removed = Some(dir);
        Ok(who)
    }
}

pub(crate) fn hold(dir: &Path, id: EndpointId) -> io::Result<PathBuf> {
    let file = dir.join(name(id));
    match fs::File::create_new(&file) {
        Ok(out) => out.sync_all()?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    Ok(file)
}

pub(crate) fn finish(file: PathBuf) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
