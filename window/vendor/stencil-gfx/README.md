# stencil-gfx

`lib/gfx` of [StencilKit](https://github.com/stencil-hq/tern) (MIT, Stencil Labs, Inc.) at b95936d41, without its examples
and its `tests` folder, but for the one file there that the unit tests need. `locales` and `build.rs` are as they are there.
`Cargo.toml` names its dependencies itself, because it is no part of the kit's workspace here.

`src` is theirs with these changes of ours. Each is a commit of its own with a test, and says `Nova:` where it stands, so that
it can go to a newer kit, or to them.

- A window at rest keeps the surface on the screen and lets go of the others after five seconds (`gpu/metal/pool.rs`, on a Mac).
- What measures when a frame was shown does not keep its surface (`Watch` in `gpu/metal/pool.rs`, on a Mac).
- Textures of a quarter of a megabyte and more that nothing uses go after four pictures or a second, also in a window that draws only now and then (`LARGE` in `canvas.rs`). After one picture alone nobody asked before five seconds were over, and on a Mac that kept the second surface too (`REST` in `renderer.rs`).
- The picture of a window that stands still, and a part that shows whole, are as large as what they hold (`frame_dims` in `canvas.rs`, `window_of` in `canvas/fragments.rs`).
- Glass weighs its colours on the small picture that the blur leaves (`flush_backdrops` in `plan/effects.rs`).
- Glass on an opaque page is drawn once, too, when its brightness and saturation are a matrix of colours, as CSS says them
  (`opaque_backdrop` there). Theirs takes that part of the page out first, with a second draw.
- The rim of a box says how its pixels are laid on also where it covers nothing, and a letter that stands still is read in the middle of its own dots (`shaders/prim.wgsl`). On Windows without a graphics card a ring lost its foot on an odd row, and a digit changed beside one that rolled.
- Round dots around a box stand three widths apart, not one (`shaders/prim.wgsl`), so one sees each of them.
- A window draws into the very surface that it shows, and has no picture of its own beside that (`canvas/onto.rs`, on a Mac and on
  Direct3D 11). What that one lacks is drawn on a Mac, for a copy makes the driver hold memory for copies, and copied on Windows
  from the picture shown last, which the swapchain keeps (`Chain::holds` in `gpu/d3d11/surface.rs`). A frame that is drawn and waits
  holds that chain, so a window that changes its size then gets a new one, and one that nothing composes has none until the next
  frame, for Windows gives it no second one (`configure` there). A window through which nothing comes has a picture made opaque that
  is not so by itself (`FrameTimings::opaque`), and goes on from it. So the first one after that is drawn whole, or the hole for a
  page would stay shut. What a window draws into is BGRA on both (`TARGET_FORMAT`). What a node of others renders stays RGBA
  (`RENDER_FORMAT` in `node.rs`), for `stencil-model` knows no other. On Windows each program that drew into both was translated
  twice without a graphics card.
- Windows hears which part of a picture is new (`present` in `gpu/d3d11/surface.rs`), as OpenGL does in theirs. On a desktop that
  nobody sees another stands in for the calls that show a picture (`window/src/pages/unseen.rs`), and has to know each of them.
- What lies over a window changes together with a picture of it (`gpu/d3d11/beside.rs`, on Windows).
- What draws with more than one sample for a point is not built ahead for a program that never does (`never_msaa` in `lib.rs`).
- The names of Windows' letters go by the tones that those know, and go with their page, as the kit does it itself from 94792a0ae on
  (`subpixel` in `atlas.rs`). They went by the exact colour, and stayed. `Memory` says how many letters and names there are.
- The textures for letters grow with them on Direct3D 11 too, where they had their full size from the first letter on (`Sheet::new` in `atlas.rs`).
- A paint that becomes known while windows are open can be built beside their frames, once for all of them on a card, as the kit does
  it for a filter (`register_paint_beside` and `paint_ready` in `custom.rs`, `Warm::builds` and `sync_paints` in `renderer.rs`).
  Theirs builds each paint in the next frame of each window, and only on Direct3D 11 once for all.
- A part without letters is not drawn again on Windows when it is stretched, or shows as it is once more (`has_letters` in `scene.rs`).
  Theirs draws each anew, for ClearType.
- Letters can be grey on a full ground too (`set_subpixel_letters` in `lib.rs`, on Windows). Theirs have the colours of the
  screen's stripes there, and everywhere else they are grey.
- A canvas has room for the frames that it draws (`FIRST_CAPS` in `canvas.rs`). Theirs begins with room for a thousand boxes, 220 KB
  for each, and a sign of 14 by 14 points is a canvas.
- The store for the outlines that more than one picture draws begins with half a megabyte, and a full one is followed by one twice as
  large (`STORE_FIRST` in `path.rs`). Theirs takes 4 MB from the first picture on, and all pages of Nova together use 0.2.
- Windows without a graphics card draws with the small programs that theirs keeps for llvmpipe and Adreno (`is_warp` in `gpu/types.rs`),
  also into a window of another order of the colours, and with the small one of a registered paint. It translates each program at its
  first draw and keeps that: 129 pieces of 64 KB for the large one. Three more are small now, for what Nova draws: an edge in a
  gradient, a line, and a path within another (`ClippedPath`, `SolidStroke` in `renderer.rs`). Two are of the program that has all
  filters in it: what goes over a part before that is drawn anew, and what measures a backdrop (`one_color`, `how_bright` there). For
  them it was translated four times, 160 pieces. All shadows have one program and not three (`push_prim` in `plan/prims.rs`),
  and words with a gradient over them or with letters that move have small ones too (`glyph_run` in `plan/content.rs`).
  `nova_small_tests.rs` draws each small one beside its large one. And it is given a program when something is first drawn with it
  (`PipelineInner::shaders` in `gpu/d3d11/pipeline.rs`).
- What the compiler made of a program is held until a pipeline has it, where the disk keeps it (`bytecode` in `gpu/d3d11/fxc.rs`, on
  Windows), and without a graphics card that of one that nobody draws with is not held either (`Waits` there). Theirs holds all of
  them, 3 MB.
- What naga makes of the shaders can be brought along (`gpu/d3d11/known.rs`, on Windows), as what the compiler makes of that can. Theirs
  parses and translates each at every start, only to learn under what name the finished one lies on the disk, and keeps the 4 MB. So
  that file is named by a digest of its source here, and not by the source.
- The compiler of Windows is loaded when something is compiled, and not for its name alone (`IDENTITY` in `gpu/d3d11/fxc.rs`): it is a
  library of 5 MB. And what makes a solid window opaque is kept on the disk as all others are (`gpu/d3d11/seal.rs`). Theirs compiles
  it at every start.

Its unit tests run with `cargo test --lib --features custom-gpu` in this folder, and on GitHub with
`Test: windows:kit:test(name)`; without that feature the nodes of others are
left out, and so are their tests. One of theirs counts what the whole program sends to the graphics
(`readback_only_target_reads_without_submitting_a_blit_buffer`), and can be red beside others and green alone.
Two of theirs wait a minute for shaders, and here five (`PATIENCE`): a Windows without a graphics card needs longer.
One of the two holds all threads that could help it, so it has the machine to itself (`.config/nextest.toml`).
