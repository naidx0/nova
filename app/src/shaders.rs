//! The first launch. Windows compiles the kit's shaders on the person's computer, which takes 11 to 25 s once. Nova
//! ships them compiled and puts them where the kit keeps its own, so a first launch reads instead.
//!
//! Every entry is named by its source, its settings and the compiler of this computer, as the kit names them. One that
//! no longer matches, after a new kit or for a shader that is not in the pack, is never found and compiles as before.
//! `shaders/pack.mjs` makes the pack.

#[cfg(all(windows, feature = "harness"))]
mod record;

use std::path::PathBuf;

/// Before the graphics card opens: names the kit's folder and fills it the first time.
pub fn prepare() {
    #[cfg(all(windows, feature = "harness"))]
    if let Some(to) = std::env::var_os("NOVA_RECORD_SHADERS") {
        return record::start(to.into());
    }
    let Some(dir) = folder() else { return };
    #[cfg(windows)]
    pack::fill(&dir);
    stencil_ui::gfx::set_shader_cache(dir);
}

/// Nova's own folder for what can be made again, one for each pack.
fn folder() -> Option<PathBuf> {
    let base = std::env::var_os("SEQUENCE_DEBUG_PROFILE").or_else(|| std::env::var_os("LOCALAPPDATA"))?;
    let made_by = if cfg!(windows) { format!("{:016x}", stencil_hash::stable_hash(PACK)) } else { "kit".into() };
    Some(PathBuf::from(base).join("Nova").join("shaders").join(made_by))
}

const PACK: &[u8] = include_bytes!("../shaders/windows.pack");

#[cfg(windows)]
mod pack {
    use std::{
        hash::{Hash, Hasher},
        io::Read,
        os::windows::ffi::OsStringExt,
        path::Path,
    };

    use stencil_hash::StableHasher;

    /// The kit's own: its layout of an entry, and D3DCOMPILE_ENABLE_STRICTNESS.
    const LAYOUT: u32 = 3;
    const FLAGS: u32 = 0x800;

    /// Writes the entries, unless they are there. Whatever fails leaves the kit to compile.
    pub fn fill(dir: &Path) {
        let done = dir.join("filled");
        let Some(compiler) = compiler().filter(|_| !done.exists()) else { return };
        let mut bytes = Vec::new();
        let read =
            ruzstd::decoding::StreamingDecoder::new(super::PACK).is_ok_and(|mut z| z.read_to_end(&mut bytes).is_ok());
        if !read || std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let all = entries(&bytes).all(|[source, entry, profile, code]| {
            let (name, check) = key(source, entry, profile, &compiler);
            std::fs::write(dir.join(format!("{name:016x}.dxbc")), [&check.to_le_bytes(), code].concat()).is_ok()
        });
        if all {
            _ = std::fs::write(done, []);
        }
    }

    /// Source, entry point, profile and bytecode, each after its length.
    pub fn entries(mut bytes: &[u8]) -> impl Iterator<Item = [&[u8]; 4]> {
        let mut part = move || {
            let (len, rest) = bytes.split_first_chunk::<4>()?;
            let (part, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
            bytes = rest;
            Some(part)
        };
        std::iter::from_fn(move || Some([part()?, part()?, part()?, part()?]))
    }

    /// What the kit calls a compiled shader: the name of its file and the number the file starts with.
    fn key(source: &[u8], entry: &[u8], profile: &[u8], compiler: &str) -> (u64, u64) {
        let [source, entry, profile] = [source, entry, profile].map(|b| std::str::from_utf8(b).unwrap_or(""));
        let hash = |seed| {
            let mut hasher = StableHasher::with_seed(seed);
            (LAYOUT, "dxbc", (source, entry, profile, FLAGS, compiler)).hash(&mut hasher);
            hasher.finish()
        };
        (hash(0), hash(1))
    }

    /// What tells this computer's compiler from another: its path, size and date.
    fn compiler() -> Option<String> {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn LoadLibraryExW(name: *const u16, file: isize, flags: u32) -> isize;
            fn GetModuleFileNameW(module: isize, path: *mut u16, len: u32) -> u32;
        }
        const SYSTEM32_ONLY: u32 = 0x800;
        let name: Vec<u16> = "d3dcompiler_47.dll\0".encode_utf16().collect();
        let mut path = [0_u16; 1024];
        // SAFETY: the name ends in a zero, and the second call writes at most as many units as it is told.
        let len = unsafe {
            let module = LoadLibraryExW(name.as_ptr(), 0, SYSTEM32_ONLY);
            if module == 0 {
                return None;
            }
            GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32)
        };
        let path = std::ffi::OsString::from_wide(&path[..len as usize]).into_string().ok()?;
        let meta = std::fs::metadata(&path).ok()?;
        Some(format!("{path} {} {:?}", meta.len(), meta.modified().ok()))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_pack_reads_whole_and_every_entry_is_bytecode() {
            let mut bytes = Vec::new();
            let mut pack = ruzstd::decoding::StreamingDecoder::new(super::super::PACK).unwrap();
            pack.read_to_end(&mut bytes).unwrap();
            let read: usize = entries(&bytes).map(|e| e.iter().map(|p| p.len() + 4).sum::<usize>()).sum();
            assert_eq!(read, bytes.len());
            assert!(entries(&bytes).count() > 20);
            assert!(entries(&bytes).all(|[source, .., code]| !source.is_empty() && code.starts_with(b"DXBC")));
        }

        #[test]
        fn a_pack_cut_short_gives_only_whole_entries() {
            let whole = [&[1, 0, 0, 0, b'a'][..]; 4].concat();
            assert_eq!(entries(&whole).count(), 1);
            assert_eq!(entries(&whole[..whole.len() - 1]).count(), 0);
        }

        #[test]
        fn every_part_of_a_key_counts() {
            let one = key(b"source", b"main", b"ps_5_0", "compiler");
            assert_ne!(one.0, one.1);
            for other in [
                key(b"other", b"main", b"ps_5_0", "compiler"),
                key(b"source", b"other", b"ps_5_0", "compiler"),
                key(b"source", b"main", b"vs_5_0", "compiler"),
                key(b"source", b"main", b"ps_5_0", "another"),
            ] {
                assert_ne!(one.0, other.0);
            }
        }
    }
}
