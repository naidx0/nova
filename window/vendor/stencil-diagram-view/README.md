# stencil-diagram-view, with one change

`lib/diagram-view` of [StencilKit](https://github.com/stencil-hq/tern) (MIT, Stencil Labs, Inc.) at 17a8e817a (1.0.8), without its tests.

Each diagram that was drawn once is kept, with all outlines of its letters, 100 to 400 KB. The kit lets go of one only when more
than 32 others came after it, so after a day 8 MB of drawings from talks that were closed long ago stood there until Nova was
closed. `rests()` lets go of those that nobody shows and that nobody asked for since it was called last. Nova calls it every
five minutes. Whoever opens such a talk again waits for the drawing as at the first time.

The change is marked `Nova:` in `src/diagram.rs`. `Cargo.toml` names its dependencies itself, because it is no part of the kit's
workspace here. When the kit moves: copy the folder anew and make the change again, or drop the folder and its lines in
`../../Cargo.toml` once the kit does it itself. `src/heap.rs` of the window is red without it.
