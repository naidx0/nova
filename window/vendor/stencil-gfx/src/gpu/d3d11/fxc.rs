//! FXC, the system's HLSL compiler (`D3DCompile` of `d3dcompiler_47.dll`),
//! with its output kept in memory for the process and on disk between
//! launches ([`cache::key`]).
//!
//! The library comes from the system folder only: another program's
//! compiler on `PATH` is never loaded (a `dxcompiler.dll` found that way
//! crashed the process under wgpu).

use std::{
	ffi::{CString, c_void},
	hash::Hash,
	sync::{Arc, LazyLock, OnceLock},
};

use parking_lot::Mutex;
use stencil_hash::HashMap;
use windows::{
	Win32::{
		Graphics::Direct3D::{Fxc::D3DCOMPILE_ENABLE_STRICTNESS, ID3DBlob},
		System::{
			LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
			SystemInformation::GetSystemDirectoryW,
		},
	},
	core::{HRESULT, PCSTR, s, w},
};

use super::{cache, hlsl::Hlsl};
use crate::gpu::cache::{Digest, Key};

/// `D3DCompile`, with the include handler and macros it is never given as
/// plain pointers.
type D3DCompile = unsafe extern "system" fn(
	source: *const c_void,
	len: usize,
	name: PCSTR,
	defines: *const c_void,
	include: *mut c_void,
	entry: PCSTR,
	target: PCSTR,
	flags1: u32,
	flags2: u32,
	code: *mut Option<ID3DBlob>,
	errors: *mut Option<ID3DBlob>,
) -> HRESULT;

/// What FXC compiles with: the flags wgpu-hal used.
const FLAGS: u32 = D3DCOMPILE_ENABLE_STRICTNESS;

/// The loaded compiler.
#[derive(Debug)]
struct Fxc {
	compile: D3DCompile,
}

impl Fxc {
	/// `D3DCompile` of the system's `d3dcompiler_47.dll`.
	fn load() -> Result<Self, String> {
		// SAFETY: a plain library load restricted to the system folder; the
		// module stays loaded for the process (it is never freed).
		let module =
			unsafe { LoadLibraryExW(w!("d3dcompiler_47.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
				.map_err(|e| format!("d3dcompiler_47.dll: {e}"))?;
		// SAFETY: `module` is loaded and the name is a static C string.
		let proc = unsafe { GetProcAddress(module, s!("D3DCompile")) }
			.ok_or_else(|| "d3dcompiler_47.dll has no D3DCompile".to_owned())?;
		// SAFETY: `D3DCompile` has this signature (d3dcompiler.h); the
		// blob out-parameters are nullable interface pointers, which
		// `Option<ID3DBlob>` is.
		let compile =
			unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, D3DCompile>(proc) };
		Ok(Self { compile })
	}

	/// The DXBC of `entry` in `source`, for `profile`.
	fn compile(&self, source: &str, entry: &str, profile: &str) -> Result<Arc<[u8]>, String> {
		let entry = CString::new(entry).map_err(|e| e.to_string())?;
		let profile = CString::new(profile).map_err(|e| e.to_string())?;
		let mut code = None;
		let mut errors = None;
		// SAFETY: the source, entry and profile outlive the call, which
		// reads `len` bytes of the source; no macros or include handler;
		// the out-parameters are valid `Option<ID3DBlob>` slots.
		let result = unsafe {
			(self.compile)(
				source.as_ptr().cast(),
				source.len(),
				PCSTR::null(),
				std::ptr::null(),
				std::ptr::null_mut(),
				PCSTR(entry.as_ptr().cast()),
				PCSTR(profile.as_ptr().cast()),
				FLAGS,
				0,
				&raw mut code,
				&raw mut errors,
			)
		};
		match (result.ok(), code) {
			(Ok(()), Some(code)) => Ok(Arc::from(bytes(&code))),
			(result, _) => {
				let message = errors.as_ref().map_or_else(String::new, |errors| {
					format_errors(&String::from_utf8_lossy(bytes(errors)))
				});
				let code = result.err().map_or_else(String::new, |e| e.to_string());
				Err(format!("FXC: {code} {message}"))
			},
		}
	}
}

/// Keeps every line of FXC's diagnostic blob on one log line, error lines
/// before warnings so a line-oriented log reader sees the failing error even
/// when FXC emitted warnings earlier in the shader.
fn format_errors(raw: &str) -> String {
	let lines: Vec<&str> = raw
		.trim_end_matches('\0')
		.lines()
		.map(str::trim)
		.filter(|line| !line.is_empty())
		.collect();
	let mut ordered = Vec::with_capacity(lines.len());
	for &line in &lines {
		if line.contains(": error ") {
			ordered.push(line);
		}
	}
	for &line in &lines {
		if !line.contains(": error ") {
			ordered.push(line);
		}
	}
	ordered.join(" | ")
}

/// The bytes `blob` holds.
fn bytes(blob: &ID3DBlob) -> &[u8] {
	// SAFETY: a blob owns `GetBufferSize` bytes at `GetBufferPointer` for
	// as long as it lives, which the borrow ties the slice to.
	unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()) }
}

/// What tells this compiler from another: its file's path, size and date. Part
/// of every cache key.
///
/// Nova: asked of the file, and not of the loaded library. That is 5 MB, and
/// whoever finds everything on the disk needs no more of it.
pub(super) static IDENTITY: LazyLock<String> = LazyLock::new(|| {
	let mut path = [0_u16; 1024];
	// SAFETY: the call writes at most `path.len()` UTF-16 units and returns how
	// many.
	let len = unsafe { GetSystemDirectoryW(Some(&mut path)) } as usize;
	let folder = String::from_utf16_lossy(&path[..len.min(path.len())]);
	let path = format!("{folder}\\d3dcompiler_47.dll");
	match std::fs::metadata(&path) {
		Ok(meta) => format!("{path} {} {:?}", meta.len(), meta.modified().ok()),
		Err(_) => path,
	}
});

/// One computation that every caller asking for its key while it runs
/// shares, settled with its outcome.
pub(super) type Flight<T> = Arc<OnceLock<Result<T, String>>>;

/// `init`'s outcome for `key`, run once for every caller asking at the same
/// time: a success stays in `flights` for later calls; a failure reaches the
/// callers that shared it and leaves `flights`, so the next call tries again.
pub(super) fn single_flight<K: Eq + Hash, T: Clone>(
	flights: &Mutex<HashMap<K, Flight<T>>>,
	key: K,
	init: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
	let flight = Arc::clone(flights.lock().entry(key).or_default());
	let result = flight.get_or_init(init).clone();
	if result.is_err() {
		flights
			.lock()
			.retain(|_, cached| !Arc::ptr_eq(cached, &flight));
	}
	result
}

static FXC: LazyLock<Result<Fxc, String>> = LazyLock::new(Fxc::load);

/// Calls the system compiler even when a cached result is available.
pub(super) fn compile(source: &str, entry: &str, profile: &str) -> Result<Arc<[u8]>, String> {
	FXC.as_ref()
		.map_err(Clone::clone)?
		.compile(source, entry, profile)
}

/// Stages' DXBC by their [`cache::key`], each compiled once.
type Dxbc = Mutex<HashMap<Key, Flight<Arc<[u8]>>>>;

/// Every stage's DXBC by its [`cache::key`], shared by every pipeline using it.
static COMPILED: LazyLock<Dxbc> = LazyLock::new(Mutex::default);

/// The DXBC of `hlsl` for `profile`, shared across devices. Concurrent
/// requests for the same stage wait for one disk read or compile; a failed
/// compile is not kept, so a later request compiles again.
///
/// Nova: what the disk keeps is not kept here as well, 3 MB for all stages of
/// a window: who asks after that reads the file.
pub(super) fn bytecode(hlsl: &Hlsl, profile: &str) -> Result<Arc<[u8]>, String> {
	let key = cache::key(hlsl.name(), profile, FLAGS, &IDENTITY);
	let dir = crate::gpu::cache::dir();
	let code = single_flight(&COMPILED, key, || {
		if let Some(code) = dir.and_then(|dir| cache::load(key, dir)) {
			return Ok(code.into());
		}
		let _span = tracing::debug_span!("fxc", entry = %hlsl.entry, profile).entered();
		let code = compile(&hlsl.source, &hlsl.entry, profile)?;
		if let Some(dir) = dir {
			key.store(dir, &code);
		}
		Ok(code)
	});
	if dir.is_some_and(|dir| key.path(dir).is_file()) {
		COMPILED.lock().remove(&key);
	}
	code
}

/// Nova: the DXBC of a stage that nobody draws with yet. What lies on the
/// disk waits there, in a file that stays open: so it is still there when
/// somebody has emptied the folder.
#[derive(Debug)]
pub(super) enum Waits {
	There(std::fs::File),
	Here(Arc<[u8]>),
}

impl Waits {
	/// Less than this is no matter, and costs no open file.
	const SMALL: usize = 16 << 10;

	/// What the disk keeps of the HLSL of this `name`.
	pub fn kept(name: Digest, profile: &str) -> Option<Self> {
		let dir = crate::gpu::cache::dir()?;
		let (file, long) = cache::open(cache::key(name, profile, FLAGS, &IDENTITY), dir)?;
		if long < Self::SMALL {
			return Key::content(&file).ok().map(|code| Self::Here(code.into()));
		}
		Some(Self::There(file))
	}

	/// On the disk, where that keeps it, which is the HLSL of this `name`.
	pub fn rest(self, name: Digest, profile: &str) -> Self {
		match self {
			Self::Here(code) if code.len() >= Self::SMALL => {
				Self::kept(name, profile).unwrap_or(Self::Here(code))
			},
			other => other,
		}
	}

	pub fn read(&self) -> std::io::Result<Arc<[u8]>> {
		match self {
			Self::There(file) => Key::content(file).map(Arc::from),
			Self::Here(code) => Ok(Arc::clone(code)),
		}
	}

	/// What it keeps in memory.
	#[cfg(test)]
	pub fn holds(&self) -> usize {
		match self {
			Self::There(_) => 0,
			Self::Here(code) => code.len(),
		}
	}
}

#[cfg(test)]
mod tests {
	use std::sync::Arc;

	use super::{Hlsl, bytecode, format_errors};

	#[test]
	fn nova_what_the_disk_keeps_is_not_kept_here_as_well() {
		let dir = std::env::temp_dir().join(format!("nova-dxbc-{}", std::process::id()));
		crate::set_shader_cache(dir.clone());
		let hlsl = Hlsl {
			source:         "float4 main() : SV_Target { return float4(1, 1, 1, 1); }".into(),
			entry:          "main".into(),
			vertex_index:   None,
			instance_index: None,
		};
		let code = bytecode(&hlsl, "ps_5_0").unwrap();
		assert_eq!(Arc::strong_count(&code), 1);
		assert_eq!(bytecode(&hlsl, "ps_5_0").unwrap(), code);
		let _ = std::fs::remove_dir_all(dir);
	}

	#[test]
	fn fxc_errors_precede_warnings_on_one_line() {
		let blob = concat!(
			"Shader(48,19-31): warning X3556: integer divides may be much slower.\r\n",
			"Shader(130,5-48): error X3500: array reference cannot be used as an l-value\r\n\0"
		);
		let formatted = format_errors(blob);
		assert!(!formatted.contains('\n'));
		assert!(formatted.starts_with("Shader(130,5-48): error X3500:"));
		assert!(formatted.contains("warning X3556:"));
	}
}
