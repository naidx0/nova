# stencil-trace, with one change

`lib/trace` of [StencilKit](https://github.com/stencil-hq/tern) (MIT, Stencil Labs, Inc.) at b95936d41, without its tests that stand in a folder of their own.

The thread that writes the log looked once a second whether there was something to write, as long as the window was open: 3,600
times an hour, more often than all the rest of a window that is put away. Now it sleeps until somebody says something. What is said
is written within a second, as before, and a warning at once.

The change is marked `Nova:` in `src/file.rs`. `Cargo.toml` names its dependencies itself, because it is no part of the kit's
workspace here. When the kit moves: copy the folder anew and make the change again, or drop the folder and its lines in
`../../Cargo.toml` once the kit does it itself.
