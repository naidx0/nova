//! Nova: what naga makes of an app's shaders, brought along by the app
//! ([`know`]): the names of both stages' HLSL, by which FXC's output lies on
//! the disk, and the index inputs of the vertex stage. A pipeline needs
//! nothing else of a translation, so what is known is neither parsed nor
//! translated. At every start that took 4 MB, which then stayed.
//!
//! What is not known is translated as ever, and noted ([`translated`]).

use std::sync::OnceLock;

use parking_lot::Mutex;

use super::{
	fxc,
	hlsl::{Hlsl, Registers},
};
use crate::gpu::{
	cache::{Digest, digest},
	shader::NAGA,
};

/// Bumped when [`hlsl`](super::hlsl) writes another HLSL for the same WGSL.
const FORMAT: u32 = 1;

/// The bytes of one in a list: four digests and two places.
pub const ROW: usize = 4 * 16 + 2;

/// What the app brought along.
static BROUGHT: OnceLock<&'static [u8]> = OnceLock::new();

/// What this process translated.
static TRANSLATED: Mutex<Vec<[u8; ROW]>> = Mutex::new(Vec::new());

/// Takes what [`translated`] said in another process for known, in what is
/// made from now on. Only the first call counts.
pub fn know(list: &'static [u8]) {
	let _ = BROUGHT.set(list);
}

/// What this process had to translate, as a list for [`know`].
#[must_use]
pub fn translated() -> Vec<u8> {
	let mut all = TRANSLATED.lock().clone();
	all.sort_unstable();
	all.concat()
}

/// What tells the compiler of this system from another, for the names under
/// which its output lies on the disk. It does not load it.
#[must_use]
pub fn compiler() -> &'static str {
	&fxc::IDENTITY
}

/// Stands for a WGSL source in a list, however its checkout ends the lines.
pub(super) fn source(wgsl: &str) -> Digest {
	let lines: Vec<&str> = wgsl.lines().collect();
	digest(&(FORMAT, NAGA, lines))
}

/// Whether something of `source` is known: then it is valid WGSL.
pub(super) fn knows(source: Digest) -> bool {
	brought().any(|row| row.starts_with(&bytes(&[source])))
}

fn brought() -> impl Iterator<Item = &'static [u8; ROW]> {
	BROUGHT
		.get()
		.into_iter()
		.flat_map(|list| list.as_chunks::<ROW>().0)
}

fn bytes(digests: &[Digest]) -> Vec<u8> {
	digests
		.iter()
		.flatten()
		.flat_map(|half| half.to_le_bytes())
		.collect()
}

/// Everything that decides what comes of both stages of a pipeline.
#[derive(Clone, Copy, Debug)]
pub(super) struct Asked([Digest; 2]);

impl Asked {
	pub fn new(
		source: Digest,
		registers: &Registers,
		vertex: &str,
		fragment: &str,
		constants: &[(String, u64)],
	) -> Self {
		Self([source, digest(&(&registers.entries, vertex, fragment, constants))])
	}

	pub fn known(self) -> Option<Known> {
		let asked = bytes(&self.0);
		brought()
			.find(|row| row.starts_with(&asked))
			.map(|row| Known::read(&row[asked.len()..]))
	}

	pub fn note(self, made: Known) {
		let mut row = bytes(&self.0);
		row.extend(made.write());
		let row = row.try_into().expect("four digests and two places");
		let mut all = TRANSLATED.lock();
		if !all.contains(&row) {
			all.push(row);
		}
	}
}

/// What came of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Known {
	/// The names of their HLSL ([`Hlsl::name`]).
	pub vertex:         Digest,
	pub pixel:          Digest,
	pub vertex_index:   Option<u32>,
	pub instance_index: Option<u32>,
}

impl Known {
	pub fn new(vertex: &Hlsl, pixel: &Hlsl) -> Self {
		Self {
			vertex:         vertex.name(),
			pixel:          pixel.name(),
			vertex_index:   vertex.vertex_index,
			instance_index: vertex.instance_index,
		}
	}

	fn write(self) -> Vec<u8> {
		let mut all = bytes(&[self.vertex, self.pixel]);
		// The locations of a vertex stage are few.
		let place = |at: Option<u32>| at.map_or(0, |at| at as u8 + 1);
		all.extend([place(self.vertex_index), place(self.instance_index)]);
		all
	}

	fn read(from: &[u8]) -> Self {
		let half = |n: usize| {
			let (halves, _) = from.as_chunks::<8>();
			u64::from_le_bytes(halves[n])
		};
		let place = |n: usize| from[from.len() - 2 + n].checked_sub(1).map(u32::from);
		Self {
			vertex:         [half(0), half(1)],
			pixel:          [half(2), half(3)],
			vertex_index:   place(0),
			instance_index: place(1),
		}
	}
}

#[cfg(test)]
pub(super) fn forget_translated() {
	TRANSLATED.lock().clear();
}
