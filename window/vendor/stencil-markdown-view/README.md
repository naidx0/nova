# stencil-markdown-view, with two changes

`lib/markdown-view` of [StencilKit](https://github.com/stencil-hq/tern) (MIT, Stencil Labs, Inc.) at b95936d41, without its
tests.

The kit gives each number, name, bracket and sign in a line of code an element of its own. In an answer Nova draws nearly
all of them like the line that they stand in: 1,020 of 1,140 in 60 lines. They were most of what an answer took to come, to
be laid out and to go, and that is what one waited for in a long talk.

Now whoever shows code says with `alike` which kinds look like their line where that line stands. Those stay plain text.

The kit also writes down each time that it begins to colour code, 784 bytes, and strikes out those that are over only where
somebody waits for all of them. Code that is being written begins anew with each word. So they are struck out as soon as none
is under way that one would wait for.

What puts the colours in is `lib/highlight/src/fill.rs` of the kit. It lies here as `src/fill.rs`, because that crate brings
grammars under licences that this repository takes none of. Left out is what follows a change of the grammars: Nova has
none. The changes are marked `Nova:` in `src/fill.rs` and `src/lib.rs`. `Cargo.toml` names its dependencies itself, because it
is no part of the kit's workspace here. When the kit moves: copy the folder anew and make the change again, or drop the
folder and its lines in `../../Cargo.toml` once the kit can do it itself.
