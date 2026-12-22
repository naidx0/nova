//! Writes down every shader Windows compiles in this process, for `shaders/pack.mjs`. Never in a released build.
//!
//! The kit keeps the bytecode but not the source it came from, and the source is part of its key. So the entry point
//! of the system's `D3DCompile` is pointed here, in this process only, and the call goes on to `D3DCompile2`.

use std::{
    ffi::{CStr, c_char, c_void},
    fs::File,
    io::Write,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

type Pointer = *const c_void;
type Compile2 = unsafe extern "system" fn(
    Pointer,
    usize,
    *const c_char,
    Pointer,
    Pointer,
    *const c_char,
    *const c_char,
    u32,
    u32,
    u32,
    Pointer,
    usize,
    *mut *mut Blob,
    *mut *mut Blob,
) -> i32;

/// The start of an `ID3DBlob`: its table of functions, of which two are read.
#[repr(C)]
struct Blob {
    table: *const [Pointer; 5],
}

static TO: OnceLock<(Mutex<File>, Compile2)> = OnceLock::new();

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: isize, flags: u32) -> isize;
    fn GetProcAddress(module: isize, name: *const c_char) -> *mut u8;
    fn VirtualProtect(at: *mut u8, len: usize, to: u32, was: *mut u32) -> i32;
}

pub fn start(to: PathBuf) {
    let name: Vec<u16> = "d3dcompiler_47.dll\0".encode_utf16().collect();
    let file = Mutex::new(File::create(to).expect("the file to record into"));
    // SAFETY: a development tool, run before anything else uses the compiler. Both functions stay loaded, have the
    // signatures of d3dcompiler.h, and the twelve bytes written are `mov rax, compile; jmp rax`.
    unsafe {
        let module = LoadLibraryExW(name.as_ptr(), 0, 0x800);
        let (one, two) =
            (GetProcAddress(module, c"D3DCompile".as_ptr()), GetProcAddress(module, c"D3DCompile2".as_ptr()));
        assert!(!one.is_null() && !two.is_null(), "no compiler to record");
        assert!(TO.set((file, std::mem::transmute::<*mut u8, Compile2>(two))).is_ok());
        let mut was = 0;
        assert_ne!(VirtualProtect(one, 12, 0x40, &raw mut was), 0);
        let mut jump = [0x48, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xe0];
        jump[2..10].copy_from_slice(&(compile as *const () as u64).to_le_bytes());
        std::ptr::copy_nonoverlapping(jump.as_ptr(), one, jump.len());
        VirtualProtect(one, 12, was, &raw mut was);
    }
}

// The signature is the one Windows calls.
#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn compile(
    source: Pointer,
    len: usize,
    name: *const c_char,
    defines: Pointer,
    include: Pointer,
    entry: *const c_char,
    target: *const c_char,
    flags: u32,
    flags2: u32,
    code: *mut *mut Blob,
    errors: *mut *mut Blob,
) -> i32 {
    let (file, compile2) = TO.get().expect("set before the jump");
    // SAFETY: the caller's own arguments, passed on; what it gets back is a blob with the functions of `ID3DBlob`.
    unsafe {
        let result = compile2(
            source,
            len,
            name,
            defines,
            include,
            entry,
            target,
            flags,
            flags2,
            0,
            std::ptr::null(),
            0,
            code,
            errors,
        );
        if result >= 0 && !(*code).is_null() {
            let blob = *code;
            let [.., data, size] = *(*blob).table;
            let data = std::mem::transmute::<Pointer, unsafe extern "system" fn(*mut Blob) -> *const u8>(data)(blob);
            let size = std::mem::transmute::<Pointer, unsafe extern "system" fn(*mut Blob) -> usize>(size)(blob);
            let parts = [
                std::slice::from_raw_parts(source.cast::<u8>(), len),
                CStr::from_ptr(entry).to_bytes(),
                CStr::from_ptr(target).to_bytes(),
                std::slice::from_raw_parts(data, size),
            ];
            let entry: Vec<u8> = parts.iter().flat_map(|p| [&(p.len() as u32).to_le_bytes(), *p].concat()).collect();
            file.lock().expect("one writer at a time").write_all(&entry).expect("the recording");
        }
        result
    }
}
