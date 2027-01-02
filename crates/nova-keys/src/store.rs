//! Credential Manager.

use std::path::Path;

use keyring::v1::{Entry, Error};
use zeroize::Zeroizing;

use crate::{Keys, NO_ANSWER, NO_ROOM};

/// Everything below one name.
pub struct SystemKeys(String);

fn there<T>(read: Result<T, Error>) -> Result<Option<T>, String> {
    match read {
        Ok(it) => Ok(Some(it)),
        Err(Error::NoEntry) => Ok(None),
        Err(_) => Err(NO_ANSWER.into()),
    }
}

impl SystemKeys {
    /// `folder`: the other systems have a file there.
    pub fn new(name: &str, _folder: &Path) -> Self {
        Self(name.into())
    }

    fn entry(&self, of: &str) -> Result<Entry, String> {
        Entry::new(&self.0, of).map_err(|_| NO_ANSWER.into())
    }

    /// Words the way this system keeps them: Windows takes two bytes for each letter.
    pub fn words(&self, of: &str) -> Result<Option<String>, String> {
        there(self.entry(of)?.get_password())
    }

    pub fn put_words(&self, of: &str, words: &str) -> Result<(), String> {
        self.entry(of)?.set_password(words).map_err(|_| NO_ROOM.into())
    }

    /// The names that begin like this. The system finds them by their beginning alone, and hands over nothing else of it here.
    pub fn names(&self, begin: &str) -> Result<Vec<String>, String> {
        use windows_sys::Win32::{
            Foundation::{ERROR_NOT_FOUND, GetLastError},
            Security::Credentials::{CREDENTIALW, CredEnumerateW, CredFree},
        };
        let wants: Vec<u16> = format!("{begin}*\0").encode_utf16().collect();
        let (mut many, mut all) = (0, std::ptr::null_mut::<*mut CREDENTIALW>());
        // SAFETY: a text that ends with a zero; the list is read before it is given back, once, and each name in it ends
        // with a zero as well.
        unsafe {
            if CredEnumerateW(wants.as_ptr(), 0, &mut many, &mut all) == 0 {
                return if GetLastError() == ERROR_NOT_FOUND { Ok(vec![]) } else { Err(NO_ANSWER.into()) };
            }
            let end = format!(".{}", self.0);
            let names = std::slice::from_raw_parts(all, many as usize).iter().filter_map(|it| {
                let name = (**it).TargetName;
                let long = (0..).take_while(|n| *name.add(*n) != 0).count();
                let name = String::from_utf16(std::slice::from_raw_parts(name, long)).ok()?;
                name.strip_suffix(&*end).map(str::to_owned)
            });
            let names = names.collect();
            CredFree(all.cast());
            Ok(names)
        }
    }

    /// See the Mac's.
    pub fn asks(&self, _of: &str) -> Result<(), String> {
        Ok(())
    }
}

impl Keys for SystemKeys {
    fn room(&self) -> usize {
        windows_sys::Win32::Security::Credentials::CRED_MAX_CREDENTIAL_BLOB_SIZE as usize
    }

    fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        Ok(there(self.entry(of)?.get_secret())?.map(Zeroizing::new))
    }

    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        self.entry(of)?.set_secret(bytes).map_err(|_| NO_ROOM.into())
    }

    fn remove(&self, of: &str) -> Result<(), String> {
        there(self.entry(of)?.delete_credential()).map(|_| ())
    }
}
