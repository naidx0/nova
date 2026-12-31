//! A figure's palette and source text: intrinsic sizing, labels and repair
//! of a source still being streamed.

use std::{borrow::Cow, ops::Range};

use stencil_color::Rgba8;
use stencil_hash::HashMap;
use stencil_math::Size;
use stencil_media::probe;
use stencil_xml::{self as xml, Document, ParsingOptions, XLINK_NS};

// Keep the host's property names and the SVG's inherited names in palette
// order.
macro_rules! tokens {
	($($token:literal),+ $(,)?) => {
		/// Theme tokens a figure colors through (`var(--fg)` …), in [`Palette`]
		/// order: text, quiet text, a raised surface, hairlines, the accent, the
		/// three status colors and six categorical colors.
		pub const TOKENS: [&str; [$($token),+].len()] = [$($token),+];
		pub(super) const FIG_PROPERTIES: [&str; TOKENS.len()] = [$(concat!("--fig-", $token)),+];
		const SVG_PROPERTIES: [&str; TOKENS.len()] = [$(concat!("--", $token)),+];
	};
}

tokens!(
	"fg", "muted", "surface", "border", "accent", "success", "warning", "error", "c1", "c2", "c3",
	"c4", "c5", "c6",
);

/// The colors of [`TOKENS`], in order: what a figure's `var(--token)` and
/// `currentColor` (`fg`) draw in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Palette(pub [Rgba8; TOKENS.len()]);

impl Palette {
	/// The text color (`--fg`, `currentColor`).
	pub const fn fg(&self) -> Rgba8 {
		self.0[0]
	}

	/// The custom properties a drawing's `var(--token)` reads (`--fg` …),
	/// for an SVG parse to inherit (`Options::properties`).
	pub fn properties(&self) -> Vec<(String, String)> {
		SVG_PROPERTIES
			.iter()
			.zip(&self.0)
			.map(|(&name, color)| (name.to_owned(), color.to_string()))
			.collect()
	}
}

/// The intrinsic size in CSS px of a valid figure `svg`.
///
/// Checks it is well-formed XML with an SVG root and a usable size, without
/// laying out its content: whether a finished fence draws as a figure.
pub fn size(svg: &str) -> Option<Size> {
	let svg = normalize(svg);
	parse_figure_xml(&svg)
		.inspect_err(|e| tracing::debug!(error = %e, "an SVG figure is not well-formed"))
		.ok()?;
	probe(svg.as_bytes())
}

/// The intrinsic size in CSS px figure `svg` will have, from its root tag.
///
/// Read from the root start tag and any preceding entity declarations:
/// available as soon as that tag is complete, before any content.
/// `None` before then, for a root that is not `<svg>`, or for an invalid size.
pub fn root_size(svg: &str) -> Option<Size> {
	let (tag, _) = root_tag(svg)?;
	probe(normalize(&svg[..tag.end]).as_bytes())
}

/// What figure `svg` says it shows: its root's `aria-label`, entities
/// decoded, read from the root start tag alone (as [`root_size`]). `None`
/// before that tag is complete, or when it has no label.
pub fn label(svg: &str) -> Option<String> {
	let root = root_only(svg)?;
	let root = normalize(&root);
	let doc = parse_figure_xml(&root).ok()?;
	let label = doc.root_element().attribute("aria-label")?.trim();
	(!label.is_empty()).then(|| label.to_owned())
}

fn parse_figure_xml(svg: &str) -> Result<Document<'_>, xml::Error> {
	Document::parse_with_options(svg, ParsingOptions {
		allow_dtd: true,
		..ParsingOptions::default()
	})
}

/// The prolog and root start tag of `svg`, closed right after that tag.
/// Keep the prolog so entity references in root attributes can resolve.
fn root_only(svg: &str) -> Option<Cow<'_, str>> {
	let (tag, name) = root_tag(svg)?;
	let prefix = &svg[..tag.end];
	Some(if prefix.ends_with("/>") {
		Cow::Borrowed(prefix)
	} else {
		Cow::Owned(format!("{prefix}</{name}>"))
	})
}

/// Declares `XLink` for figures that use its prefix without a root declaration.
pub(super) fn normalize(svg: &str) -> Cow<'_, str> {
	if svg.contains("xlink:")
		&& let Some((tag, name)) = root_tag(svg)
		&& !declares_xlink(&svg[tag.clone()])
	{
		let at = tag.start + 1 + name.len();
		Cow::Owned(format!("{} xmlns:xlink=\"{XLINK_NS}\"{}", &svg[..at], &svg[at..]))
	} else {
		Cow::Borrowed(svg)
	}
}

/// Whether start tag `tag` binds the `XLink` prefix.
fn declares_xlink(tag: &str) -> bool {
	let body = tag
		.trim_start_matches('<')
		.trim_end_matches('>')
		.trim_end_matches('/');
	let b = body.as_bytes();
	// Skip the element name.
	let mut at = b
		.iter()
		.position(|c| c.is_ascii_whitespace())
		.unwrap_or(b.len());
	while at < b.len() {
		while at < b.len() && b[at].is_ascii_whitespace() {
			at += 1;
		}
		let start = at;
		while at < b.len() && !b[at].is_ascii_whitespace() && b[at] != b'=' {
			at += 1;
		}
		if &body[start..at] == "xmlns:xlink" {
			return true;
		}
		while at < b.len() && b[at].is_ascii_whitespace() {
			at += 1;
		}
		if at < b.len() && b[at] == b'=' {
			at += 1;
			while at < b.len() && b[at].is_ascii_whitespace() {
				at += 1;
			}
			if let Some(&quote @ (b'"' | b'\'')) = b.get(at) {
				at += 1;
				while at < b.len() && b[at] != quote {
					at += 1;
				}
				at += 1;
			} else {
				while at < b.len() && !b[at].is_ascii_whitespace() {
					at += 1;
				}
			}
		} else if at == start {
			at += 1;
		}
	}
	false
}

/// One markup construct of a scan.
enum Mark<'s> {
	/// A start tag; `true` when self-closing.
	Start(&'s str, bool),
	/// An end tag.
	End(&'s str),
	/// A comment, CDATA section, processing instruction or declaration.
	Other,
}

/// The construct starting with the `<` at `at` of `src`, and the offset
/// just past it; `None` when it does not end in `src`.
fn mark(src: &str, at: usize) -> Option<(Mark<'_>, usize)> {
	let rest = &src[at..];
	let past = |end: &str, from: usize| rest[from..].find(end).map(|e| at + from + e + end.len());
	if rest.starts_with("<!--") {
		return Some((Mark::Other, past("-->", 4)?));
	}
	if rest.starts_with("<![CDATA[") {
		return Some((Mark::Other, past("]]>", 9)?));
	}
	if rest.starts_with("<?") {
		return Some((Mark::Other, past("?>", 2)?));
	}
	let declaration = rest.starts_with("<!");
	// A tag or declaration ends at the first `>` outside quotes (and, in a
	// declaration, outside its `[…]` internal subset).
	let (mut quote, mut depth) = (None, 0_usize);
	let bytes = rest.as_bytes();
	let mut end = 1;
	loop {
		let b = *bytes.get(end)?;
		match (quote, b) {
			(Some(q), _) if b == q => quote = None,
			(Some(_), _) => {},
			(None, b'"' | b'\'') => quote = Some(b),
			(None, b'[') if declaration => depth += 1,
			(None, b']') if declaration => depth = depth.saturating_sub(1),
			(None, b'<') if depth != 0 => {
				let subset = &rest[end..];
				if let Some(comment) = subset.strip_prefix("<!--") {
					end += 4 + comment.find("-->")? + 3;
					continue;
				}
				if let Some(instruction) = subset.strip_prefix("<?") {
					end += 2 + instruction.find("?>")? + 2;
					continue;
				}
			},
			(None, b'>') if depth == 0 => break,
			_ => {},
		}
		end += 1;
	}
	let past = at + end + 1;
	if declaration {
		return Some((Mark::Other, past));
	}
	let tag = &rest[..=end];
	let closing = tag.starts_with("</");
	let name_start = if closing { 2 } else { 1 };
	let name_len = tag[name_start..]
		.find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
		.unwrap_or(tag.len() - name_start);
	let name = &tag[name_start..name_start + name_len];
	Some((
		if closing {
			Mark::End(name)
		} else {
			Mark::Start(name, tag.ends_with("/>"))
		},
		past,
	))
}

/// The byte range of the root element's start tag (`<svg …>`) and its
/// name, once that tag is complete; `None` before then or when the first
/// element is not `svg`.
fn root_tag(src: &str) -> Option<(Range<usize>, &str)> {
	let mut at = 0;
	while let Some(lt) = src[at..].find('<') {
		let start = at + lt;
		let (mark, past) = mark(src, start)?;
		match mark {
			Mark::Start(name, _) => {
				let local = name.rsplit(':').next().unwrap_or(name);
				return (local == "svg").then_some((start..past, name));
			},
			Mark::End(_) => return None,
			Mark::Other => at = past,
		}
	}
	None
}

/// The source of a figure still being written, made a well-formed document
/// that draws what has arrived; `None` until its root `<svg …>` start tag is
/// complete (or when the root is not `svg`).
///
/// A trailing construct that has not ended yet is cut (a comment, CDATA
/// section, processing instruction or declaration; a start or end tag
/// without its `>`, quoted attribute values holding `>` included; an entity
/// reference without its `;`), every element still open is closed,
/// innermost first, and an end tag with nothing open to close is dropped.
/// Content after the root's end tag is dropped.
pub fn repair(partial: &str) -> Option<String> {
	let mut open: Vec<&str> = Vec::new();
	// A well-nested stream needs only the stack. Index it on the first
	// mismatch so stray end tags never rescan the same open elements.
	let mut counts: Option<HashMap<&str, usize>> = None;
	let mut dropped: Vec<Range<usize>> = Vec::new();
	let mut rooted = false;
	let mut cut = partial.len();
	let mut at = 0;
	while at < partial.len() {
		let Some(lt) = partial[at..].find('<') else {
			// Trailing text: an entity reference left open is cut.
			let text = &partial[at..];
			if let Some(amp) = text.rfind('&')
				&& !text[amp..].contains(';')
			{
				cut = at + amp;
			}
			break;
		};
		let start = at + lt;
		let Some((mark, past)) = mark(partial, start) else {
			cut = start;
			break;
		};
		match mark {
			Mark::Start(name, closed) => {
				if !rooted {
					if name.rsplit(':').next() != Some("svg") {
						return None;
					}
					rooted = true;
				}
				if !closed {
					open.push(name);
					if let Some(counts) = &mut counts {
						*counts.entry(name).or_default() += 1;
					}
				}
			},
			Mark::End(name) if counts.is_none() && open.last() == Some(&name) => {
				open.pop();
			},
			Mark::End(name) => {
				let counts = counts.get_or_insert_with(|| {
					let mut counts = HashMap::default();
					for &tag in &open {
						*counts.entry(tag).or_default() += 1;
					}
					counts
				});
				if counts.contains_key(name) {
					// Close through the nearest matching element, counting each
					// intervening element out of the index as well.
					while let Some(tag) = open.pop() {
						let count = counts.get_mut(tag).expect("open tag counted");
						*count -= 1;
						if *count == 0 {
							counts.remove(tag);
						}
						if tag == name {
							break;
						}
					}
				} else {
					dropped.push(start..past);
				}
			},
			Mark::Other => {},
		}
		at = past;
		if rooted && open.is_empty() {
			cut = past;
			break;
		}
	}
	if !rooted {
		return None;
	}
	let mut out = String::with_capacity(cut + open.iter().map(|n| n.len() + 3).sum::<usize>());
	let mut copied = 0;
	for range in dropped {
		out.push_str(&partial[copied..range.start]);
		copied = range.end;
	}
	out.push_str(&partial[copied..cut]);
	for name in open.iter().rev() {
		out.push_str("</");
		out.push_str(name);
		out.push('>');
	}
	Some(out)
}
