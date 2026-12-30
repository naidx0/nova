# stencil-text, with one change

`lib/text` of [StencilKit](https://github.com/stencil-hq/tern) (MIT, Stencil Labs, Inc.) at b95936d41, without its tests.

An emoji in the text of a diagram or an SVG asked the font for an outline. Apple Color Emoji is pictures and has hardly any,
but to find out the kit copied the whole font, 192 MB, and kept it. CoreText says it now, one glyph at a time.

The change is marked `Nova:` in `src/outline.rs` and `src/backend/coretext/mod.rs`. `Cargo.toml` names its dependencies
itself, because it is no part of the kit's workspace here. When the kit moves: copy the folder anew and make the change
again, or drop the folder and its lines in `../../Cargo.toml` once the kit does it itself.
