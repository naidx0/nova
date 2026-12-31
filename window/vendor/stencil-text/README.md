# stencil-text, with two changes

`lib/text` of [StencilKit](https://github.com/stencil-hq/tern) (MIT, Stencil Labs, Inc.) at 17a8e817a (1.0.8), without its tests.

An emoji in the text of a diagram or an SVG asked the font for an outline. Apple Color Emoji is pictures and has hardly any,
but to find out the kit copied the whole font, 192 MB, and kept it. CoreText says it now, one glyph at a time.

Words that were set in letters once are kept for the next time, up to 16 MB of them. A paragraph that an agent writes is
another text with each piece that comes, and each stands there until all of that is full. Now it is 2 MB.

The changes are marked `Nova:` in `src/outline.rs`, `src/backend/coretext/mod.rs` and `src/shape.rs`. `Cargo.toml` names
its dependencies itself, because it is no part of the kit's workspace here. When the kit moves: copy the folder anew and
make the changes again, or drop the folder and its lines in `../../Cargo.toml` once the kit does it itself.
