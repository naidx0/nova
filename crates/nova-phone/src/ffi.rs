//! The sole unsafe boundary. See include/NovaCore.h for lifetimes.
use super::Phone;
use nova_road::KeyStore;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    io,
    sync::Arc,
};
use zeroize::Zeroizing;

struct Callbacks {
    context: usize,
    read: extern "C" fn(*mut c_void, *mut u8, usize) -> i32,
    replace: extern "C" fn(*mut c_void, *const u8, usize) -> bool,
}

impl KeyStore for Callbacks {
    fn read(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        let mut bytes = Zeroizing::new(vec![0; 4096]);
        let count = (self.read)(self.context as _, bytes.as_mut_ptr(), bytes.len());
        match count {
            0 => Ok(None),
            n if n > 0 && n as usize <= bytes.len() => {
                bytes.truncate(n as usize);
                Ok(Some(bytes))
            }
            _ => Err(io::ErrorKind::PermissionDenied.into()),
        }
    }
    fn replace(&self, bytes: &[u8]) -> io::Result<()> {
        if (self.replace)(self.context as _, bytes.as_ptr(), bytes.len()) {
            Ok(())
        } else {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }
}

unsafe fn copy(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: the caller lends a terminated string for this call.
    unsafe { CStr::from_ptr(ptr) }.to_str().ok().map(str::to_owned)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nova_open(
    folder: *const c_char,
    relay: *const c_char,
    context: *mut c_void,
    frame: extern "C" fn(*mut c_void, *const c_char),
    read: extern "C" fn(*mut c_void, *mut u8, usize) -> i32,
    replace: extern "C" fn(*mut c_void, *const u8, usize) -> bool,
) -> *mut Phone {
    let Some(folder) = (unsafe { copy(folder) }) else { return std::ptr::null_mut() };
    let url = unsafe { copy(relay) };
    if !relay.is_null() && url.is_none() {
        return std::ptr::null_mut();
    }
    let context = context as usize;
    let keys = Arc::new(Callbacks { context, read, replace });
    let opened = Phone::open(folder.into(), url, keys, move |text| {
        if let Ok(json) = CString::new(text) {
            frame(context as _, json.as_ptr());
        }
    });
    opened.map_or(std::ptr::null_mut(), |phone| Box::into_raw(Box::new(phone)))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nova_press(phone: *mut Phone, serial: u64, message: *const c_char) -> bool {
    let Some(message) = (unsafe { copy(message) }) else { return false };
    unsafe { phone.as_ref() }.is_some_and(|p| p.press(serial, message))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nova_drawn(phone: *mut Phone) {
    if let Some(p) = unsafe { phone.as_ref() } {
        p.drawn();
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nova_close(phone: *mut Phone) {
    if !phone.is_null() {
        // SAFETY: nova_open returned ownership exactly once. Drop joins the worker.
        drop(unsafe { Box::from_raw(phone) });
    }
}
