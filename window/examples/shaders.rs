//! Writes down what the kit gives to the shader compiler of Windows and what that makes of it, for `src/brought.rs`:
//!
//!   cargo run --example shaders -- src/shaders.bin
//!
//! Without a Windows of one's own: `Look: windows:window:test(the_finished_shaders_written_anew)` in a commit, see `CLOUD.md`.
//!
//! Once after each change of the kit or of the ribbon; tests in `shaders.rs` and `brought.rs` say when it is time. Takes a minute. The kit tells nobody what
//! it compiles, so here, and only here, the first bytes of the system's `D3DCompile` in this process lead to `listens`.

#![allow(clippy::unwrap_used, reason = "by hand, and it says where it stopped")]

#[cfg(windows)]
#[path = "../src/brought.rs"]
#[allow(dead_code, reason = "only the window reads them")]
mod brought;
#[cfg(windows)]
#[path = "../src/ribbon/mod.rs"]
#[allow(dead_code, reason = "only the window draws them")]
mod ribbon;

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    hears::main();
}

#[cfg(windows)]
mod hears {
    use std::ffi::{CStr, c_void};
    use std::sync::{Mutex, OnceLock};

    use stencil_ui::gfx::{self, Gpu, GpuChoice, GpuOptions};
    use windows::Win32::Graphics::Direct3D::ID3DBlob;
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW, LoadLibraryW,
    };
    use windows::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS, VirtualProtect};
    use windows::core::{HSTRING, Interface, PCSTR, s, w};

    use super::brought::{One, kit, packed};

    type Compile = unsafe extern "system" fn(
        *const c_void,
        usize,
        PCSTR,
        *const c_void,
        *mut c_void,
        PCSTR,
        PCSTR,
        u32,
        u32,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> i32;

    static REAL: OnceLock<Compile> = OnceLock::new();
    static SEEN: Mutex<Vec<One>> = Mutex::new(vec![]);

    #[allow(clippy::too_many_arguments)]
    unsafe extern "system" fn listens(
        source: *const c_void,
        long: usize,
        name: PCSTR,
        defines: *const c_void,
        include: *mut c_void,
        entry: PCSTR,
        target: PCSTR,
        flags: u32,
        more: u32,
        code: *mut *mut c_void,
        errors: *mut *mut c_void,
    ) -> i32 {
        let real = REAL.get().expect("set before anybody can come here");
        // SAFETY: the same call that the kit made, with its own places for the answers.
        unsafe {
            let said = real(source, long, name, defines, include, entry, target, flags, more, code, errors);
            if said >= 0
                && let Some(blob) = ID3DBlob::from_raw_borrowed(&*code)
            {
                let text = |it: PCSTR| CStr::from_ptr(it.0.cast()).to_string_lossy().into_owned();
                let bytes = |at: *const u8, long| std::slice::from_raw_parts(at, long).to_vec();
                SEEN.lock().unwrap().push(One {
                    source: String::from_utf8(bytes(source.cast(), long)).unwrap(),
                    entry: text(entry),
                    profile: text(target),
                    flags,
                    code: bytes(blob.GetBufferPointer().cast(), blob.GetBufferSize()),
                });
            }
            said
        }
    }

    pub fn main() {
        let to = std::env::args().nth(1).expect("where to write it");
        let room = std::env::temp_dir().join(format!("nova-shaders-{}", std::process::id()));
        std::fs::create_dir_all(&room).unwrap();
        let system = std::env::var("SystemRoot").unwrap() + r"\System32\d3dcompiler_47.dll";
        let copy = room.join("copy.dll");
        std::fs::copy(system, &copy).unwrap();
        // SAFETY: both files are the system's own compiler, `D3DCompile` has this signature in d3dcompiler.h, and nobody calls
        // it yet while its first twelve bytes become `mov rax, listens; jmp rax`.
        unsafe {
            let real =
                GetProcAddress(LoadLibraryW(&HSTRING::from(copy.as_os_str())).unwrap(), s!("D3DCompile")).unwrap();
            REAL.set(std::mem::transmute::<unsafe extern "system" fn() -> isize, Compile>(real)).unwrap();
            let its = LoadLibraryExW(w!("d3dcompiler_47.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).unwrap();
            let at = GetProcAddress(its, s!("D3DCompile")).unwrap() as *mut u8;
            VirtualProtect(at.cast(), 12, PAGE_EXECUTE_READWRITE, &mut PAGE_PROTECTION_FLAGS::default()).unwrap();
            at.copy_from([0x48, 0xb8].as_ptr(), 2);
            at.add(2).copy_from((listens as *const () as usize).to_le_bytes().as_ptr(), 8);
            at.add(10).copy_from([0xff, 0xe0].as_ptr(), 2);
        }
        // As the window does: what rolls the numbers has some of its own.
        <stencil_effects::Effects as stencil_ui::Plugin>::register();
        // Not beside, as the window has it: here somebody waits for it, for one sample and for several.
        gfx::register_paint(super::ribbon::program());
        gfx::set_shader_cache(room.join("kept"));
        // What a card can do decides some of them. The one that Windows draws without a card stands for the others.
        for choice in [GpuChoice::Auto { avoid: vec![] }, GpuChoice::Cpu] {
            let gpu = Gpu::with_options(GpuOptions { choice, ..GpuOptions::default() }).unwrap();
            gpu.warm();
            gpu.warm_background();
            println!("{}: {} so far", gpu.info.name, SEEN.lock().unwrap().len());
        }
        let all = std::mem::take(&mut *SEEN.lock().unwrap());
        let (small, whole) = all.into_iter().partition(One::is_small);
        let to = std::path::Path::new(&to);
        for (to, all) in [(to.to_path_buf(), whole), (to.with_file_name("shaders-small.bin"), small)] {
            let bytes = packed(all);
            std::fs::write(&to, &bytes).unwrap();
            println!("{}: {} bytes", to.display(), bytes.len());
        }
        // Which of them belong to which shader of the kit: nobody told it here, so it translated them all.
        std::fs::write(to.with_file_name("shaders-known.bin"), gfx::gpu::d3d11::known::translated()).unwrap();
        std::fs::write(to.with_extension("from"), kit()).unwrap();
        let _ = std::fs::remove_dir_all(room);
    }
}
