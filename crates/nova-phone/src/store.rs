//! One atomic replacement per desk piece, in the app's protected profile.
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

pub fn open(root: &Path) -> io::Result<Vec<(String, Vec<u8>)>> {
    fs::create_dir_all(root)?;
    let mut pieces = Vec::new();
    for file in fs::read_dir(root)? {
        let file = file?;
        let Some(name) = file.file_name().to_str().map(str::to_string) else { continue };
        if file.file_type()?.is_file() && !name.starts_with('.') {
            pieces.push((name, fs::read(file.path())?));
        }
    }
    Ok(pieces)
}

pub fn keep(root: &Path, name: &str, bytes: Option<&[u8]>, urgent: bool) -> io::Result<()> {
    if name.starts_with('.') || Path::new(name).file_name() != Some(name.as_ref()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let path = root.join(name);
    if let Some(bytes) = bytes {
        let stage = root.join(".writing");
        let mut file = fs::File::create(&stage)?;
        file.write_all(bytes)?;
        if urgent {
            file.sync_all()?;
        }
        fs::rename(stage, path)?;
    } else if let Err(e) = fs::remove_file(path)
        && e.kind() != io::ErrorKind::NotFound
    {
        return Err(e);
    }
    if urgent {
        fs::File::open(root)?.sync_all()?;
    }
    Ok(())
}
