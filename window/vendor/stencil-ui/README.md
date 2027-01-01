# stencil-ui

`lib/ui` of [StencilKit](https://github.com/stencil-hq/tern) (MIT, Stencil Labs, Inc.) at b95936d41, without its examples and its
`tests` folder. `src`, `locales` and `build.rs` are as they are there. `Cargo.toml` names its dependencies itself, because it is no
part of the kit's workspace here. `LICENSE` and `rustfmt.toml` are those of the kit.

Its tests read letters, pages and pictures from all over the kit, so they run in a copy of the kit at that commit: put this `src` in
place of its `lib/ui/src`, then `cargo nextest run -p stencil-ui --all-features`.

When the kit moves: copy the folder anew and make the changes again, or drop the folder and its line in `../../Cargo.toml` once the
kit does it itself.
