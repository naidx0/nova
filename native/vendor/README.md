# Vendored crates

## gpui-pre-windows 0.3.11 (patched)

Upstream: `gpui-pre-windows` 0.3.11 on crates.io, Zed's `gpui_windows` at zed@f816e1f (Apache-2.0,
`gpui-pre-windows/LICENSE-APACHE`). Used through `[patch.crates-io]` in `native/Cargo.toml`. The published
files are kept as they are (minus the registry's `Cargo.lock`), with the changes below.

**What changes.** Frames on demand. Upstream's `VSyncProvider` thread invalidates every window on every
compositor tick (144 a second on a 144 Hz display), so the UI thread wakes 144 times a second to handle a
`WM_PAINT` even when nothing changed. With this patch each window has a `FrameDemand` flag:

- `vsync.rs`: `FrameDemand` (a window's request for a frame on the next vsync) and `VSyncWake` (wakes the
  vsync thread when it is parked).
- `window.rs`: the window implements GPUI's `frame_waker` (a view became dirty) and `schedule_frame` (an
  animation wants the next frame, or a paced frame was deferred) by setting its demand.
- `platform.rs`: the vsync thread invalidates only windows that asked, and parks while none did (checking
  the device once a second). A new window and a stopped vsync thread wake it.
- `direct_manipulation.rs`, `events.rs`: while a touchpad gesture or its inertia runs, each frame asks for the
  next one, so Direct Manipulation keeps being polled.

**Why.** Idle CPU, the owner's first metric. Release build on this PC, window at rest, real data copy,
60 s: 1.68 % (Home) and 1.70 % (a 2,229-message thread) of one core before, 0.05 % after; an input burst
still draws every frame (61 frames for 60 pointer moves and 12 wheel notches) and settles back to 0.1 %.
Cold start unchanged (289.5 against 287.0 ms median of 10 interleaved pairs). A bare Win32 window
invalidated on every vsync costs 1.15 % + 0.41 %, so nothing above the platform can fix this.

**Dropping it.** Remove the `[patch.crates-io]` entry and this folder once GPUI's Windows platform
implements `frame_waker` itself (check `gpui_windows/src/platform.rs`, `begin_vsync_thread`). The patch is
the one commit after the vendoring: `git log -p -- native/vendor/gpui-pre-windows/src`.

### Paths antialiased by supersampling

**What changes.** `directx_renderer.rs`, `shaders.hlsl`: paths (captain marks, charts) rasterize into a
texture twice the window's size on each axis and are sampled down 2:1 as they are copied to the window (a
2x2 grid per pixel), instead of into a 4x MSAA texture that is resolved. The texture takes the same memory
as the MSAA one did; a window too large for it on the device's feature level draws its paths at 1x. The
path vertex shader passes the window position for gradients, since `SV_Position` is now in the larger
texture's pixels.

**Why.** On this PC's RTX 2060 SUPER the MSAA target covered each pixel all or nothing: the resolved path
texture held only alpha 0 and 255 (WARP on the same build: 5 levels), with 2, 4 or 8 samples, either sample
pattern and with or without clip distances, so every mark had stepped edges (scene 102: 5 distinct colours
around Scout's mark; 27 after). Locked by `app/tests/path_antialiasing.rs` (`--features shot`).

**Dropping it.** Keep it while the owner's GPU resolves MSAA this way; upstream's MSAA path is the only
other change to undo (`git log -p -- native/vendor/gpui-pre-windows/src/shaders.hlsl`).

### The path texture covers the paths, not the window

**What changes.** `path_texture.rs` (new, no Direct3D in it), `directx_renderer.rs`, `shaders.hlsl`: the supersampled
path texture is made by the first batch of paths and sized to the largest batch since, in 256-texel steps, capped at the
window supersampled; a window made smaller drops one it no longer fits. A batch draws from its top left (`PathParams`,
register b2: its origin, size and texture coordinates per pixel), clears only its own texels (`ClearView`, or the whole
texture when the batch fills it), and a batch with nothing on screen allocates and draws nothing. Every pixel samples
the same 2x2 texels as before, shifted by whole texels. The Metal renderer's `ensure_path_textures` does the same.

**Why.** The texture was twice the window on each axis from the first frame until a resize: 33.2 MB at 1080p, 132.7 MB
at 4K, all of it cleared for every batch of paths. A 24 px mark at 4K now takes 256 KB. Locked by
`app/tests/path_texture_footprint.rs` (sizes, growth, clipping, and the shader's coordinates at 1x, 1.5x and 2x).

**Dropping it.** With the supersampling above, or when upstream sizes its path texture to the paths.

### The composition tree behind child windows

**What changes.** `directx_renderer.rs`: `CreateTargetForHwnd(hwnd, false)` instead of `true`. With `true` GPUI's
DirectComposition visual tree is composed on top of the window's child windows, so the lazy child webview (WebView2) was
created and loaded but hidden under GPUI's drawing: the preview pane showed the black fill its area paints (T87). Nothing
else in the app is a child window. Guard: `gpuis_composition_sits_behind_the_child_webview` in
`native/scenes/src/pages/surfaces/preview.rs`.

### Nothing takes the app from a nested message loop

**What changes.** `platform.rs`: while the app is borrowed (`gpui::app_is_borrowed`, below), the platform window keeps
the messages it answers by calling into the app (queued foreground tasks, a dock menu action, a keyboard layout or
display change) and the power broadcasts' callbacks (sleep, wake, battery saver) in `Deferred`, and the main loop runs
them, in order, before it waits for the next message (`run_deferred`). `events.rs`: the size-move timer runs the queued
tasks only when the app is free.

**Why.** The app closed by itself three times on Dec 2 2026 (crash.log, 0.2.2): "RefCell already borrowed: attempted
mutable App borrow at async_context.rs:178; existing mutable borrow group began at window.rs:2073". The Preview makes its
WebView2 child as a frame draws, and WebView2's creation runs a message loop of its own: that loop dispatched the
platform's "a task is queued" message, and the task took the app the draw held. A COM call or a modal loop does the
same, and every message above panicked the same way. Locked by `native/app/tests/nested_pump.rs` (eight cases, one per
path, each fails without this change; `webview_in_draw` is the crash itself, with the real WebView2).

**Dropping it.** When upstream's Windows platform defers app work from nested loops: the test still has to pass.

## gpui-pre 0.3.11 (patched)

Upstream: `gpui-pre` 0.3.11 on crates.io, Zed's `gpui` at zed@f816e1f (Apache-2.0,
`gpui-pre/LICENSE-APACHE`). Used through `[patch.crates-io]` in `native/Cargo.toml`. The published
files are kept as they are (minus the registry's `Cargo.lock` and the `examples/` tree, which the
repo's `.gitignore` drops and a library dependency never builds); only `Cargo.toml` changes, plus
`src/gestures.rs` where upstream comments wrote multiplication as U+00B7 - normalized to `*` for
the no-middle-dot guard (rule 6), and one test accessor in `src/app/test_context.rs` (below).

**What changes.** The `image` dependency's feature list drops every codec gpui itself never decodes
(kept: `bmp`, `gif`, `png`, `rayon`, `webp`), and `resvg` loses `raster-images` (its gif,
image-webp and zune-jpeg rasters for images embedded in SVGs). Measured on Windows: sequence.exe
22,187,008 B to 21,091,840 B (-1,095,168 B, about 1.04 MiB).

**Why.** Ticket 276: the shipped decode paths are PNG (kit previews, screenshot-to-chat) and, since
ticket 1059, JPEG (the Files pane's image view): the app asks for `jpeg` itself on the workspace
`image` dependency in `native/Cargo.toml`, so these manifests still leave it out. gif and
webp stay only off macOS (`[target.'cfg(not(target_os = "macos"))'.dependencies.image]`, see "GIF and WebP
through ImageIO on macOS" below), and bmp stays only on the Windows tables because the
clipboard's CF_DIB read (gpui-pre-windows) produces a BMP the app must decode. On macOS and iOS no code
path can hand the decoder a BMP (a non-png-family input fails closed, like tiff and exr), so gpui-pre
moves `bmp` to an additive `[target.'cfg(windows)'.dependencies.image]` table and the macOS crates drop
it; that keeps its decoder tables out of the app binary. A tiff, exr and friends now fail closed at decode time
(`image::ImageError::Unsupported`); an SVG with an embedded raster renders its vectors and logs a
warning, which is resvg's own `raster-images`-off path.

**Dropping it.** Remove the `[patch.crates-io]` entry and this folder to go back to upstream. The
trim is one section in `Cargo.toml` (`git log -p -- native/vendor/gpui-pre/Cargo.toml`), locked by
`crates/seq-guards/tests/native_image_codecs.rs`.

### Every debug selector a test frame drew

**What changes.** `src/app/test_context.rs`: `VisualTestContext::debug_selectors()` lists every debug
selector the last frame drew with its bounds, a name drawn more than once listed each time (the frame's
`debug_bounds_records`, made `pub(crate)` in `src/window.rs`); upstream only looks one up by name
(`debug_bounds`, the last one drawn). Test support only.

**Why.** Ticket 613: a layout test checks every named element of a page (no element past the window
unless the page scrolls to it) without a hand list of names that misses the next element added, and
without missing the second of two switches that share a name.

**Dropping it.** Delete the method and its callers' loops (`native/scenes/tests/menu_anchor.rs`).

### Whether anything was drawn over a hitbox

**What changes.** `src/window.rs`: `Hitbox::is_covered(window)` says whether, in the last frame drawn, the
hitbox was missing, cut by its content mask, or under part of a hitbox inserted after it that blocks the
mouse (`occlude`: a toast, a sheet's scrim, a menu and its click-away catcher), or under the window's
tooltip (`Window::tooltip_bounds`). The kit's tooltip does not block the mouse, so a click just under the
pointer still reaches the control showing it, but what it hides counts as covered (PR 861 round 3). Upstream
only answers for one point (`is_hovered_at`), and keeps the frame's hitbox list `pub(crate)`.

Both checks are made in device pixels, as the frame painted them: the hitbox's edges round to the nearest
device pixel (`snap_bounds`, as a quad is painted) and every content mask widens to whole device pixels
(`cover_bounds`, as the renderer clips). Compared in logical pixels, a card's raw 0.5 px border inset its
mask by a fraction of a device pixel more than layout inset the row, so at 1.25x to 3x a whole row read as
cut on every frame and its Allow never settled (PR 861 review). An occluder whose visible part is empty
covers nothing.

**Why.** Ticket 849: a linked computer's Allow counts only once it has been in view for 500 ms. A row
drawn under an overlay kept its clock running, so the click just after the overlay left could answer a
question the person could not see. The check covers the whole row, not sampled points, and any overlay,
not a list of them.

**Dropping it.** Delete the method and its caller (`Placed::uncover` in
`native/scenes/src/pages/home/waiting.rs`), or replace it with an upstream equivalent.

### Whether typed text has a taker

**What changes.** `src/window.rs`: `Window::has_focused_text_input()`, true when the last frame registered an input
handler for the focused element (upstream already keeps that id for the platform's text services).

**Why.** Walk 1739 K1: the app hands a printable key nobody took to the chat box, but only when nothing was focused.
A click on a button (the plus, Details, a pane tab) focuses it, and a hidden pane keeps its focus, so the keys after
those were lost. The rule is now "no focused text input", which this tells. Locked by
`native/scenes/tests/chat_box.rs` (`typing_reaches_the_box_after_each_surface_opens_and_closes`).

**Dropping it.** When upstream exposes the focused text input itself.

### Element bounds by selector in a real window

**What changes.** `src/window.rs`: `Window::debug_bounds(selector)`, behind `test-support`, the bounds the last frame
recorded for a `debug_selector` (what `VisualTestContext::debug_bounds` reads in tests).

**Why.** The app's `SEQUENCE_SCRIPT` (a debug profile's scripted run, `native/app/src/script.rs`) clicks elements by
their selector in the real window, never with the OS pointer. Shipped builds have no `test-support`, so no such method.

**Dropping it.** When upstream exposes the rendered frame's debug bounds on `Window`.

`Window::debug_selector_names()`, behind `test-support` too, names every selector the last frame recorded.

**Why.** A paired verify-nova run links two apps by code: the script's `note` step reads the value a handle carries
after its prefix (the pairing code, `pairing-code:<code>`) so the second run can type it, and a lookup by exact name
cannot find a handle whose value is not known yet. Guarded by `native/app/src/script.rs`'s
`a_code_shown_on_one_run_is_typed_on_another` (what `note` reads) and `native/scenes/src/pages/settings/where_.rs`'s
`link_a_server_shows_the_line_to_paste_with_a_fresh_code` (the handle the code draws).

### Where each picture painted

**What changes.** `src/window.rs`: `Window::painted_images()`, behind `test-support`, the bounds and corner radii of
every image (polychrome sprite) in the last frame's scene, beside `painted_quads`.

**Why.** Your own photo drew as a square where every face is a circle: a rounded parent does not clip an image, only the
image's own corner radii do. `native/scenes/src/chat/own_picture_tests.rs` checks the photo paints in the
initials' circle at their bounds in each place it shows. Shipped builds have no `test-support`, so no such method.

**Dropping it.** When upstream exposes the rendered frame's sprites on `Window`.

### A gradient's stops as painted

**What changes.** `src/color.rs`: `Background::gradient_stops()`, the two stops of a linear gradient (none for a solid
fill), each carrying the opacity its element was drawn under; upstream keeps them private.

**Why.** A cut popover's fold band is a gradient; `native/kit/src/overlays/layer.rs`
(`a_cut_popovers_fold_band_fades_and_scales_with_it`) reads its painted quad to check it fades with the popover.

**Dropping it.** When upstream exposes a gradient's stops.

### A deferred draw inside another paints over it

**What changes.** `src/window.rs`: while the deferred draws prepaint, `Window::defer_draw` gives a draw deferred inside
one at least that one's priority. Upstream paints all deferred draws by priority alone, so a nested one at the default
priority 0 painted under a parent deferred at a higher one.

**Why.** FL-2: the overlay layer is now a deferred draw at `overlays::PRIORITY`, over every popover a page
defers (hover cards, reaction pickers, held tooltips). A menu's submenu is deferred inside it and must still paint over
the menu. Locked by `the_layer_paints_over_the_pages_own_popovers_and_tells_the_page_it_opens` in
`native/kit/src/overlays/layer.rs`.

**Dropping it.** When upstream orders nested deferred draws over their parent, or give every nested draw its parent's
priority by hand.

### A tooltip draws only while its control is uncovered

**What changes.** `src/window.rs` and `src/elements/div.rs`: a tooltip request names the hitbox of the control it
belongs to that frame (`Window::set_tooltip_owner`), and `prepaint_tooltip` skips it while that hitbox is not hovered at
the pointer in the frame being drawn (an overlay opened over the control). It stays active and draws again once the
control is uncovered. Upstream keeps a tooltip while the pointer is inside its control's bounds, covered or not, and
draws it over everything.

**Why.** FL-2: a tooltip showing as a dialog, the search palette or a menu opened stood over the overlay until
the pointer left its control. Locked by `a_tooltip_goes_as_an_overlay_opens_over_it` in
`native/kit/src/overlays/tooltip.rs`.

**Dropping it.** When upstream tooltips respect what covers their control.

### No regex: the emoji presentation table

**What changes.** `src/svg_renderer.rs`: `is_emoji_presentation` looks the character up in `EMOJI_PRESENTATION`,
80 sorted ranges, instead of matching `\p{Emoji_Presentation}` with the `regex` crate, and `Cargo.toml` drops the
`regex` dependency. The table is exactly what regex 1.13.1 matched: it was generated by testing every code point
`0..=0x10FFFF` against that regex and merging the hits into ranges (to regenerate after a Unicode update, run the same
loop with the newer regex and paste its output).

**Why.** It was gpui-pre's only use of `regex`, and it linked the whole engine (meta, Unicode tables, aho-corasick)
into the app. Without it LTO also drops the terminal's use of `regex-automata`. It restores the 17 MiB macOS
release cap (`scripts/check-footprint.mjs`). Locked by
`crates/seq-guards/tests/native_emoji_table.rs`.

**Dropping it.** Restore the regex function and the `[dependencies.regex]` table from git history.

### GIF and WebP through ImageIO on macOS

**What changes.** `src/system_image.rs` (macOS only): `decode_with_system`, every frame of a picture as straight-alpha
sRGB RGBA with its GIF or WebP delay, through ImageIO (`CGImageSource`) and a Core Graphics bitmap context, turned
upright by its EXIF orientation; `decode_first_with_system`, the first frame alone, for a still. ImageIO draws each GIF
frame on the whole canvas, so an animation keeps only the frames that fit in 512 MiB together (the `image` crate's
default allocation limit): a 3 KB GIF of 110 1 x 1 frames on a 1500 x 1500 canvas would otherwise ask for 1.2 GB. A
0 ms frame delay plays at 100 ms (ImageIO's clamped time, as browsers play it; the `image` decoder keeps 0).
`src/platform.rs` (`Image::to_image_data`, a pasted or in-memory image) and `src/elements/img.rs` (the image loader
behind `img(path)`) send GIF and WebP there on macOS and keep the `image` crate's decoders elsewhere; `Cargo.toml` moves
`gif` and `webp` to a `cfg(not(target_os = "macos"))` table. The app's own decodes (attachments, screenshots, the
browser's frames, the Files pane) go through `native/scenes/src/pictures.rs`, which takes the first frame alone.

**Why.** A person or an agent can attach or paste a GIF or WebP, a peer's picture may be WebP, and the Files pane opens
both, so both must keep working; macOS ships decoders for both, so the app need not carry its own. The macOS app was
carrying about 0.28 MB of them (linker map: `image_webp` 227 KB, `image::codecs::webp` 22 KB, `gif` 21 KB,
`image::codecs::gif` 12 KB, `weezl` 4 KB). A pasted animated WebP now keeps its frames on macOS (the `image` path
decoded it as a still). Windows is unchanged: WIC's WebP codec is an optional Store extension, so the Rust decoders
stay there. Locked by `native/scenes/tests/picture_formats.rs` (every format decodes to its pixels, animated ones keep
frames and delays, a 0 ms delay plays at 100 ms, a still WebP stands by its EXIF orientation, a many-frame GIF stays
within its memory), `crates/seq-guards/tests/native_image_codecs.rs` and
`native_release_features.rs` (no `gif` or `webp` in the resolved macOS tree).

**Dropping it.** Delete `system_image.rs` and its `cfg(target_os = "macos")` arms, and move `gif` and `webp` back to
`[dependencies.image]`; update the two guards.

### Whether the app is borrowed

**What changes.** `src/app.rs`: `app_is_borrowed()` (doc-hidden), true while an `AppRef` or `AppRefMut` is live on this
thread, counted as `AppCell` hands them out and as they drop. `src/window.rs`: a window's display change is handled as
a foreground task, as its appearance change already was, instead of taking the app in the platform's callback.

**Why.** The Windows platform asks it before it lets a nested message loop run a task or an app callback (see "Nothing
takes the app from a nested message loop" above); a display change sent to a window during that loop panicked on its
own. Locked by `native/app/tests/nested_pump.rs` (`window_display_change`).

**Dropping it.** With the Windows patch above.

### An Infer list lays its rows out once a frame

**What changes.** `src/elements/list.rs`: in `ListSizingBehavior::Infer`, `request_layout` skips its `layout_items` pass
when the rows measured last frame, in the same window size and text size, overflow the height the list had then, so the
layout had clamped it. Rows waiting to be measured again (`remeasure`, `remeasure_items`) count only by their measured
part (`measured_height`), never by their old height kept as a hint. When the pass runs, it measures the rows at the
width they were drawn at last frame, not unwrapped (max content), so a frame that skips it and one that runs it size the
list alike; a new window size still measures at max content and asks for the next frame. A skipped frame whose rows
come out shorter than the list (they changed with nothing invalidated, or the list's width changed) asks for the next
frame too. `infer_width` keeps the widest row of the last pass. Locked by `native/kit/tests/infer_list.rs`.

**Why.** Plan A1: the chat's list is Infer (a short thread reads from the top, a long one fills the body), so every
frame built each visible row twice, once to size the list and once to paint it, and a streaming reply paid that per
token. A short thread still runs both passes, so its height follows its rows. Locked by
`native/scenes/src/chat/perf_tests.rs` (`a_streaming_frame_builds_each_drawn_row_once`) and the chat view's short and
long thread tests.

**Dropping it.** When upstream's Infer list stops laying out in `request_layout`, or the chat leaves Infer.

## gpui-pre-scheduler 0.3.11 (patched)

Upstream: `gpui-pre-scheduler` 0.3.11 on crates.io, Zed's `scheduler` at zed@f816e1f (Apache-2.0,
`gpui-pre-scheduler/LICENSE-APACHE`). Used through `[patch.crates-io]` in `native/Cargo.toml`. The published
files are kept as they are (minus the registry's `Cargo.lock`), with the one change below.

**What changes.** `src/test_scheduler.rs`, `TestScheduler::block_until`: with a timeout it reads the tick range
under the state lock and then draws from the rng, instead of locking the rng and taking the state lock inside
that call. Test builds only; the app's scheduler is not this one.

**Why.** Ticket 760: a full native run on a Mac hung for an hour on real_glue's
`links_in_a_stored_thread_open_its_own_surfaces_and_threads`. Every other path takes state, then rng (a thread
that schedules a task, `schedule_local` and `schedule_background_with_priority`), so `cx.quit()`
(`App::shutdown` blocks with a timeout) deadlocked against a tokio worker that finished the side thread's pane
read and woke the app at that moment (in 2 of 3 traced runs that read ends inside `cx.quit()`). `sample` of the
deadlock, reproduced in seconds by the test below: the test thread parked in `block_until` on the state lock, the
other thread parked in `schedule_background_with_priority` on the rng lock. Zed's main still takes them in the
inverted order. Locked by `native/scenes/tests/quit_while_woken.rs`.

**Dropping it.** Remove the `[patch.crates-io]` entry and this folder once upstream takes state before rng in
`block_until` (`git log -p -- native/vendor/gpui-pre-scheduler/src`).

## gpui-pre-apple and gpui-pre-macos 0.3.11 (patched)

Upstream: `gpui-pre-apple` and `gpui-pre-macos` 0.3.11 on crates.io, Zed's `gpui_apple` / `gpui_macos` at
zed@f816e1f (Apache-2.0, `LICENSE-APACHE` in each folder). Used through `[patch.crates-io]` in
`native/Cargo.toml`. The published files are kept as they are (minus the registry's `Cargo.lock`), with
the changes below.

**What changes.** `Cargo.toml`: the `image` feature list is cut to `png` and `rayon` (gpui-pre's set minus `bmp`, and
minus `gif` and `webp`, which macOS decodes with ImageIO); both crates only build an `RgbaImage`. `gpui-pre-macos/src/keyboard.rs`: the Spanish-ISO
layout's middle dot is written `'\u{b7}'` instead of the literal character, for the no-middle-dot guard
(same char, no behaviour change).

**Why.** Ticket 1059: features are additive, so the two macOS crates re-enabled every codec ticket 276
dropped (jpeg, tiff, exr, dds, hdr, qoi, tga, ff, pnm, ico) and the macOS app was 16.38 MiB against its
then 15 MiB budget (the cap is now 17 MiB, see AGENTS.md). Measurements are in the ticket's PR. A tiff now fails closed at decode time on
macOS, as it already did on Windows; PNG and JPEG decode on both (the app's own `image` features).

**Dropping it.** Remove the two `[patch.crates-io]` entries and these folders. Locked by
`crates/seq-guards/tests/native_image_codecs.rs`.

### The runtime shader source ships minified

**What changes.** `build.rs` and `minify_metal.rs`: with `runtime_shaders` (how the app builds, so no Xcode Metal
toolchain is needed), the stitched shader source embedded in the binary is written without comments, indentation,
runs of spaces or blank lines. It takes the C preprocessor's first steps in order, so each directive keeps its
meaning: `\` continuations are joined, then each comment becomes one space, then each line is squeezed.
`src/metal_renderer.rs`: `shader_source()`, the embedded text, for the test.

**Why.** The source is text in the binary (about 68 KB stitched), and the Metal compiler ignores what is cut. A
precompiled metallib was not taken: the build machines have no `metal` tool (`xcrun metal` is missing on this Mac;
Xcode 26 ships it as a separate download, which the macOS CI image would also need), so its size and start time could
not be measured against the source here. Locked by `native/kit/tests/metal_shaders.rs` (the minifier's own cases, the embedded text is minified, and it compiles on the
machine's real Metal device into every pipeline the renderer builds).

**Dropping it.** Remove the `minify` call from `build.rs`.

### A variable font draws each weight

**What changes.** `gpui-pre-apple/src/text_system.rs`: a family of one face that carries a `wght` axis (the
embedded Inter, Cascadia Mono) gets one CoreText instance per requested weight (`weight_instance`: a copy of the
face with `kCTFontVariationAttribute`, built once per face and weight, features and fallbacks kept). The weight
snaps to steps of 25 and clamps to the axis (`variable_weight`, public only for its test), so at most 33 instances
of Inter exist per feature set; a weight or an axis that is not a number draws the face as it is. A shaped run
keeps the id of the font its text was set in when the run's font is that one (same PostScript name and `wght`);
other runs (fallbacks) are found by PostScript name plus `wght`, since instances share one PostScript name.
Families with a face per weight (the system font) match as before.

**Why.** Upstream loads the file as its default instance and matches the weight among named faces, so every
weight of Inter drew at 400 and nothing in the app was bold. Locked by `native/kit/tests/inter_weights.rs`
(`cargo test --manifest-path native/Cargo.toml -p nova-kit --test inter_weights`, 9 tests; a workspace member's
test, so the gate's native step runs it. This crate is not a member: its own tests are not in any gate).

**Dropping it.** When upstream's `gpui_apple` instantiates variation axes itself: the test still has to pass.

### Path textures cover the paths, not the window

**What changes.** `gpui-pre-apple/src/metal_renderer.rs` and `shaders.metal`: each path batch rasterizes into a texture
placed at the batch's on-screen rect (`path_window`: the union of its clipped bounds, out to whole pixels). The vertices
are shifted by the rect's origin, and `path_sprite_vertex` samples at `(screen - origin) / texture size`, which it reads
from a float4 in the `AtlasTextureSize` slot. The texture (and its memoryless MSAA twin) grows in 256 px steps as
needed (`ensure_path_textures`). A resize drops it. A frame with no paths on screen allocates none.

**Why.** Upstream allocates a full-window BGRA texture at the first resize and keeps it: 2808 x 1728 at 2x is 19.4 MB,
for a usage ring a few dozen pixels wide. Each path batch also cleared that whole texture. Onboarded release app at rest:
 physical footprint went from 83.4 to 63.8 MB, and "Owned physical footprint (unmapped) (graphics)" from
22 MB to 2.2 MB. All 606 scene shots (303 per theme) match the old renderer pixel for pixel. Locked by
`native/app/tests/path_texture_footprint.rs` (the real app at rest, read through `footprint`; it fails at 22,528 KB
without this change).

**Dropping it.** When upstream sizes path textures to their content: the test still has to pass.

### A click gives GPUI's view the keys back

**What changes.** `gpui-pre-macos/src/window.rs`: the `GPUIView` class answers `acceptsFirstResponder` with YES, so a
click in it makes it the window's first responder again.

**Why.** Walk 1739 K1: after a click in the Preview's page (a WKWebView child), the page kept macOS first responder.
GPUI still drew the caret in the chat box and Cmd-V still worked (key equivalents walk the whole view tree), but plain
keys went to the page, or, once the page was hidden or closed, to the window itself, which beeps at every key. Upstream's
view never takes first responder back on a click. The page's own side (`native/surfaces/src/webview.rs`) hands the keys
back when it is hidden or dropped. Locked by `native/app/tests/webview_keys.rs` (a real window and web view, events
sent to that window only; it fails without either change).

**Dropping it.** When upstream's view accepts first responder: the test still has to pass.

## Per-run font size (inline code at 13 in a 15 line)

**What changes.** `TextRun`, `HighlightStyle`, `FontRun` and `ShapedRun` gain `font_size: Option<Pixels>` (`None` is
the line's size). `StyledText` carries a highlight's size onto its run; font runs merge only at equal size, so the
layout cache keys on it. The macOS `layout_line` shapes a sized run with a CTFont at that size and records it on the
shaped run; DirectWrite sets the range's size and records the glyph run's em size when it differs from the line's.
The line is as tall as its runs at their sizes (a smaller run does not move the baseline). `paint_line` rasterizes
each run's glyphs at its own size. Wrapping and hit testing already read shaped glyph positions, so they follow.

**Why.** BRAND sets inline code in mono 13 inside message text at 15; GPUI had one size per line, so
inline code drew at 15. `nova_kit::markdown::inline` sets the code highlight's size (`inline_code_size`). Locked by
`native/kit/tests/inline_code_size.rs` (shape, baseline, ink height, wrap, selection, macOS) and
`a_run_with_its_own_size_shapes_at_it_on_the_lines_baseline` in `gpui-pre-windows/src/direct_write.rs`.

**Dropping it.** When upstream gives text runs their own size: both tests still have to pass.

## notify 8.2.0 (patched)

Upstream: `notify` 8.2.0 on crates.io (CC0-1.0, `notify/LICENSE-CC0`). Used through `[patch.crates-io]` in
`native/Cargo.toml`, so the app's usage tail (`seq-usage`) and git watch (`seq-shell`) both get it. The published
files are kept as they are (minus the registry's `Cargo.lock`), with the change below.

**What changes.** `src/windows.rs`: the `ReadDirectoryChangesW` loop waits on its wakeup semaphore with no timeout
(`INFINITE`) instead of 100 ms, still alertable so the completion routines fire. Every command already releases the
semaphore except `configure`, which now does too (it waits for the loop's answer, so without the wake it would block).

`src/windows.rs` + `src/w32_status.rs`: a read completion that fails used to unwatch the directory silently (the
handler never heard an `Err`), and a buffer overflow (`ERROR_NOTIFY_ENUM_DIR`) killed the watch the same way. Now
the completion status goes through `w32_status::completion` — a pure function so the decision is tested off Windows:
an overflow flags a rescan event and keeps watching; any other read error is delivered to the handler before the
unwatch, so Nova's dead-watcher fallback runs instead of going deaf.

**Why.** Idle wakeups. Release app at rest on a throwaway profile, on Windows: the `notify-rs windows loop`
thread woke 9.97 times a second, the app's largest waker after the GPU driver's own thread. Locked by
`native/app/tests/idle_watcher.rs` (the loop's thread spends no cycles over 500 ms at rest; it fails on the
unpatched crate).

**Dropping it.** Remove the `[patch.crates-io]` entry and this folder once upstream's Windows loop no longer polls
(check `src/windows.rs`, `ReadDirectoryChangesServer::run`).

### Continuous corners

**What changes.** `gpui-pre-apple/src/shaders.metal` and `gpui-pre-windows/src/shaders.hlsl`: the quad fragment and
`quad_sdf` (rounded images, shadow clips) draw each rounded corner as Apple's continuous corner (a squircle) instead of
a circular arc: the curve runs `(1 + s)` radii along each edge as a superellipse whose middle meets the arc's middle,
with Figma's corner smoothing `s` = 60%, cut back as a corner nears half its shape (`min(half) / r - 1`), so circles and
capsules stay exactly round. Dashed borders and the shadow's own blur keep the arc.

**Why.** Apple doesn't use regular rounding: the curve isn't a regular curve. In the
shader every card, menu, chat box, button and tile takes it with no extra draw call or path; only corner pixels pay a
few `pow`s. Guard: `native/kit/tests/continuous_corners.rs`.

**Dropping it.** Revert the two shader hunks (`git log -p -- native/vendor/*/src/shaders.*`).
