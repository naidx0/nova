# Native front end (GPUI)

The new Sequence Nova front end, built on GPUI (`gpui-pre 0.3.11`, a crates.io snapshot of Zed's GPUI).
It is its own cargo workspace, so the backend gates never compile GPUI. The visual source of truth is the Good Company
brand book (`docs/brand/concepts/good-company/`); the kit reads its values (`kit/src/theme.rs`, `typeface.rs`, `units.rs`).

## Crates

| Crate | Path | What it holds |
|---|---|---|
| `nova-kit` | `kit/` | Since Nov 5 (chat lane, kit maintainer): `controls::TextArea` (multi-line editor on GPUI's input handler, IME, Enter submits, Shift+Enter breaks, grows to 6 lines then scrolls), `controls::Composer` (the working pill composer: @ mentions, / commands with /btw first, Add menu with the file dialog, model menu, recording bar, attachment chips), `controls::ModelMenu`, `menu_row`, `file_badge`, `select_hover`, `Segmented::counts`; `keys::shortcut("cmd-n")` draws Ctrl+N off macOS and the glyphs on it, use it for every hint; `icons::live_mark` draws a pilot in its live state through `marks::pilot`; `build.rs` embeds every SVG in `assets/icons` and `assets/marks`, and `icon(name, 12 or 14)` picks the sharp `.12`/`.14` master. Tokens (light, dark), type scale with Inter (`cv11`, `zero`) and the mono face embedded, units and radii, the motion module (timed, interruptible tweens with the 001 curves; reduced motion keeps colour only), icons and pilot marks from the icon lane (repo `assets/icons`, `assets/marks`, docs/redesign/ICONS.md; `icons::path` is the one lookup, `kit/assets` holds only the stand-ins the lane has not drawn), the optical centring helper (`center`), and the controls: buttons, chip, pill tag, select, toggle, slider, segmented control, underline tabs, text input, the pill composer shell, list row, settings row, card, popover surface, tooltip. |
| `nova-shell` | `shell/` | Window chrome (macOS traffic lights placed by AppKit; Windows caption buttons drawn with Segoe Fluent Icons and hit-tested as the native ones, so snap layouts work), the sidebar (workspace header, nav rows with counts and shortcuts, collapsible channel sections, Direct list with pilot marks and status lines, footer with settings), the page header, the frame. |
| `nova-scenes` | `scenes/` | The root view (`Nova`): routes and pages on fixture data (New thread, Home, Automations, Factory, Settings, channels, DMs, Design tokens), and the scene registry mapping reference ids to a route, theme, chrome and canvas. |
| `nova-surfaces` | `surfaces/` | The coding surfaces' heavy back ends, each behind a feature: `terminal` (a live shell through alacritty_terminal, ConPTY on Windows) and `webview` (the lazy wry child webview for video, PDF and live previews). The app turns both on by default; `--no-default-features` builds without them. The surfaces themselves (201-216) are `scenes/src/pages/surfaces`, reading files from `scenes/fixtures/nova`. |
| `nova-data` | `data/` | The app's data: `boot` opens the Tauri app's store and folders (`Paths::app`: the OS app-data folder `app.sequence.next`, `SEQUENCE_DATA` or `~/.sequence`; `SEQUENCE_DEBUG_PROFILE` moves both into a throwaway profile) and builds seq-shell's `Api` as the Tauri setup does; `install` keeps it in the `Data` global and pumps `channel_events()` onto the foreground as `AppEvent`s on the `Bus` (subscribe for `pilots://status`, `thread://unread`, ...). Each screen area's one `source(cx)` matches `nova_data::source(cx)`: `Sample` (scenes, tests), `Empty` (`SEQUENCE_EMPTY=1`) or `Real(api)` (the app). |
| `sequence` | `app/` | The binary: opens the window, or renders scenes offscreen (`--features shot`). |

## Build and run (Windows)

Take a heavy slot first (`C:/Users/pcuser/Projects/sequence/workspaces/.heavy/slotN`), then:

```
set CARGO_TARGET_DIR=C:/dev/target-native-kit
cmd /c start /belownormal /wait cargo build -j 6 --release -p sequence            # the app
C:/dev/target-native-kit/release/sequence.exe                                      # opens on New thread
cmd /c start /belownormal /wait cargo build -j 6 -p sequence --features shot      # scene renderer (debug is fine)
cmd /c start /belownormal /wait cargo test -j 6 -p nova-kit -p nova-scenes        # motion, centring, registry
```

The release profile is the workspace's: `opt-level = "s"`, fat LTO, one codegen unit, strip, `panic = "abort"`.

## Build and bundle (macOS)

On a Mac with Rust and Xcode's command line tools, from the repo root (needs Pillow for the icon,
`python3 -m pip install pillow`):

```
sh scripts/release-local.sh            # release builds (macOS 12 floor), Nova.app bundled in a temp dir and zipped
sh scripts/install-local.sh            # checked install into ~/Applications; names any other Nova copy; prints the commit
```

`bundle_macos.py` writes `Nova.app` only into a temp dir (CI excepted): a copy anywhere else is one macOS may open in
place of the installed app. `sequence --version` prints the commit a release build was made from.

The bundle is unsigned: the binary, `Info.plist` (`app.sequence.next`, the Tauri app's id and so its data folder;
high resolution; macOS 12 or later) and `Nova.icns` from the approved Pilot macOS PNGs
(`docs/brand/pilot/platform/macos`: 16/32/64 full-bleed optical, 128–1024 on the 824/1024 grid).
Pillow writes the `.icns`; it has not been opened on a Mac. `python3 native/tools/bundle_macos_test.py`
locks that layout on any OS. A downloaded copy is
quarantined: `xattr -dr com.apple.quarantine Nova.app` before the first open (signing needs the owner,
docs/SIGNING.md). CI: `.github/workflows/native-macos.yml` (run by hand) builds, bundles and uploads the zipped app.

## Render scenes

```
cargo build --profile render -p sequence --features shot   # optimised, no fat LTO: about 10x faster renders
sequence --scene 102 --theme dark --chrome win --shot out/102-win-dark.png
sequence --scenes all --out C:/dev/fid/kit --jobs 4   # every variant, each in its own process, 4 at a time
sequence --scenes 101,102 --out C:/dev/fid/kit
sequence --scene 209                                   # no --shot: opens the live app on that screen
```

Every scene renders from a clean state: `--scenes` starts one child process per variant, so nothing a
scene leaves behind (an open popover in the App-wide overlay layer, a page's state global) reaches the next
(`app/tests/scene_isolation.rs` locks it). Renders draw a neutral signed-in person ("Jordan Lee"), the
12-hour clock of the reference, and never read the person's local UI settings.

A render is the window interior at 2x (2808 x 1728 for standard pages, 2808 x 5428 for 001). No frame,
backdrop or traffic lights are drawn: the app fills the real OS window. On a 1x display the kit's zoom
(`units::u`) draws each CSS pixel as 2 logical pixels and the canvas is cut into window-sized tiles stitched on
whole device pixels. Text is grey-scale in renders (the reference is a 2x grey-scale render); the app keeps the
platform's native text rendering. Score with the fidelity harness (advisory, owner Nov 5):

```
<fidelity>/tools/fidelity/.venv/Scripts/python <fidelity>/tools/fidelity/score.py C:/dev/fid/kit --scenes 101,102
```

## Overlays (`nova_kit::overlays`)

One layer over the app (the root view draws `overlays::layer(cx)` last, inside the canvas). One popover
or sheet is open at a time; opening it takes focus, Escape closes it, keys go to its handler first, and
closing returns focus. Positions are CSS px in the layer (the app content), so scenes and the window agree.

- Popover: `overlays::open(Overlay::popover(id, anchor, Placement::new(Side::Bottom, Align::Start), |w, cx| content), w, cx)`.
  The layer draws the surface (radius 12, raised, 0.5 px outline, popover shadow) and measures the content,
  then `place` flips to the other side when the preferred one has no room and shifts it a margin inside.
  `.gap`, `.shift`, `.margin` tune it; `.on_key(|ev, w, cx| -> bool)` and `.on_close(..)` are optional.
- Anchor: put `slot.probe()` inside a `relative` trigger (`let slot = AnchorSlot::new()`), then
  `slot.rect(cx)` in its click handler.
- Sheet (modal over the scrim, 006): `Overlay::sheet(id, top, width, content)`.
- Menu: `Menu::new(id, width, entries)` in an `Entity`, `menu::render(&m, w, cx)` as the content and
  `menu::handle_key(&m, ..)` as the key handler (arrows, enter, right/left for a submenu beside the menu).
- Toast: `overlays::toast(Toast::done("Merged").action("View", None, |w, cx| ..), cx)`; kinds done, warn,
  error (stays until acted on or clicked), info; done and info stay 5 s, warnings 8 s; newest at the bottom.
- Tooltip: `div().id("x").tooltip(Tooltip::text("Search"))` (hairline, no shadow, GPUI's hover delay).
- A page's own popovers (hover cards, reaction pickers, held tooltips): `overlays::on_open(cx, |v, cx| ..)` runs as
  each overlay opens, before it draws; close them there, fading out on their close curve. The layer paints over
  anything a page defers in any case (`overlays::PRIORITY`).
- Each frame: `overlays::each_frame(weak, w, |t, w| ..)` runs as each next frame of `w` starts to draw (the
  layer draws on every frame, cached views or not), with the last frame still on the window; a control that must
  not be pressed unseen checks its own hitbox there with `Hitbox::is_covered(w)` (`vendor/README.md`, 849).
- `overlays::glyph(name, size, colour)` draws a kit icon or a stand-in for one the kit lacks;
  `GlyphButton` is the kit button with such a glyph. `controls::empty_state(glyph, text, action, cx)`.

The foundations screens (002 to 013) use these in `scenes/src/pages/foundations/`. In the app: Ctrl+K
(Cmd+K) toggles the palette, the sidebar search icon opens search, the workspace header opens the switcher,
Ctrl/Cmd+1..3 switch workspace, the palette reaches notifications, onboarding, light or dark and the spec
sheets, and onboarding runs on first launch (`ui-settings.json` in `SEQUENCE_DATA` or `~/.sequence`). The
composer's "+" opens `foundations::composer::open_add_menu(variant, plus_rect, mac, w, cx)` once the chat
lane wires its button.

## Platform words, catalogue, focus and text (kit)

- `nova_kit::platform`: `this_device()` ("This PC" / "This Mac"), `computer()`, `biometric()`, `key_store()`,
  `shortcut()`, `me()` (the OS account's display name and initials), `clock(h, m)` (the system's 12 or 24 hour
  style), `stamp(Day, h, m)` ("Today 14:05"), `ago(min)` ("2m ago"), `duration(secs)`. Screens never spell these.
- `nova_kit::catalog`: the one model list (`MODELS`, short names) and `Provider` with its one mark treatment
  (`provider_icon`: Anthropic coral, Google blue, the rest text-1). Brand marks are `assets/icons/brand-*.svg`.
- Focus: `controls::FocusRing` (`.focus_ring(&t)`) makes a clickable a Tab stop with the keyboard ring; Button,
  GlyphButton, chips, list rows, toggles (Space), sliders and segmented controls (arrows) have it. The root view
  handles Tab and Shift+Tab (`controls::focus::tab_keys`); app shortcuts run in the capture phase. A Button
  without `on_click` draws inert; `Button::disabled()` dims it.
- Text: a control that keeps its own text registers `controls::text_sink` (or `Overlay::on_text`) so IME commits
  and Unicode input arrive; its key handler leaves printable keys alone (`text_sink::is_typing`).
- Menus and selects: `overlays::open_menu` / `overlays::open_select` (Escape, arrows, Enter, focus return);
  never an ad-hoc `deferred(anchored())`.
- Frames: the window draws only when something changed. Decorative loops (live marks, the spinner
  `controls::spinner`, the shimmer, the recording waveform) redraw 30 times a second by timer while they are
  on screen (`motion::decorative_frame_in` from paint, or `motion::decorative_probe()` inside an element built
  in render), never while scrolled out of view, off the window or in a background window; never call
  `motion::decorative_frame` from render for a new loop. User-driven tweens keep `request_animation_frame`.
  `kit/tests/frames.rs` locks a page at rest at zero frame requests. On Windows the vendored GPUI platform
  (`vendor/README.md`) wakes the UI thread only for a frame some view asked for, so a window at rest costs
  about 0.1 % of one core.

## Local UI settings (`ui-settings.json`)

One flat JSON map in `SEQUENCE_DATA` (else `~/.sequence`), read and written through
`pages::foundations::settings::{get, set, flag}`; only the app proper enables it (tests and renders never touch
the person's file). Keys: `onboarded` (bool), `settings.theme` (Light, Dark, System), `settings.text_size`
(Small, Default, Large, Larger: the kit zoom at launch), `settings.compact_sidebar`, `settings.show_marks`
("true" / "false"), `settings.accent` ("#rrggbb", the theme's primary), `settings.restore_last` and
`nav.last_route` (`channel:<name>`, `dm:<name>`, `thread:<channel>/<thread>`, `home`, ...), `marks.<slug>`
(`MarkSpec::stored()`: "family,lines,angle,seed,colour[,pattern,weight]"), `settings.<key>` and
`settings.<workspace>.<key>` (Settings pages), `thread.icon.<row key>` (the icon the person gave a sidebar row, a name
from `sidebar_menu::ICON_CHOICES`; empty for the kind's own), `import.done` ("true" once Import everything worked: the first New
thread stops offering it), `run_card.minimized` ("true" while a coding thread's run card is put away to its rail),
`panel.<thread key>` (the work pane a thread last showed from the header's +: `changes`, `files`, `code`, `browser`,
`preview`, or `none` when shut), `people.joined` (a JSON list of people's keys, you as "me", in the order this machine
first saw them: each person's default colour is allocated in that order, `people::first_seen`), `profile.colour` (the
palette index of the colour you picked for your disc, one of the twelve; unset for the one your key gives you). Your
picture is the file `profile/picture.png` in the same folder (a 256 px square cropped from the photo you chose; removed
when you go back to your initials), never anywhere else.

## Rules the code follows

- Values come from `TOKENS.md`, `COMPONENTS.md` or a measurement on the PNGs; anything unmeasured is a `TODO`.
- Hover is 150 ms ease-out everywhere (`controls::hover`); every clickable shows the pointing hand.
- Labels and icons are centred with `center::centered`: GPUI centres a line's ascent-to-descent band in its line
  box, which for Inter (typo metrics, `USE_TYPO_METRICS`) puts the cap band exactly on the box centre; the
  tests in `kit/src/center.rs` lock that against the embedded font files.
- No gradients anywhere: GPUI dithers gradient fills, which reads as grain.
- Owner overrides: the goal tray is neutral (surface, hairline and text tokens, no tint, no shadow) and sits
  low and tight above the composer; the running shimmer is a 1400 ms linear loop with a 30 % band.

## Mono font

The reference's mono face is unidentified (TOKENS 2). Measured on the 102 timestamps ("10:31", "10:50") and the
001 spec column against the faces on this PC, scored by normalised cross-correlation of the 2x crops:
Cascadia Mono 0.62 to 0.65, Consolas 0.61 to 0.67, JetBrains Mono 0.60 to 0.62, Lucida Console 0.59 to 0.62.
None separates from the others, and all of them draw a foot on the "1" that the reference does not, which
points to a face not installed here (Geist Mono or SF Mono fit that shape; IBM Plex Mono, Geist Mono and SF Mono
are not on this PC and were not downloaded). Brand edition 3 "Sky" names the face: Geist Mono (OFL), embedded
from vercel/geist-font v1.9.2.

## Footprint (Windows 11, this PC, release profile, Nov 5)

Measured with `spike/measure.ps1` from the gpui-spike worktree (Win32_Process working set and private bytes,
median of three samples; first frame from process creation via GetProcessTimes), window shown on the second
display without focus, while the owner's game was running.

| Binary | Size | First frame (median of 5) | Idle working set | Idle private bytes |
|---|---|---|---|---|
| `sequence.exe` at 821bc4438 | 7,379,968 B (7.04 MiB) | 627 ms | 59.5 MB | 97.7 MB |

## macOS

The mac paths are behind `cfg`: macOS draws the traffic lights (`TitlebarOptions::traffic_light_position`, placed
from the reference; the frame-to-glyph offset is AppKit's, TODO verify on a Mac) and the shaders are compiled at
run time (`runtime_shaders`), so a build needs no Xcode shader step. Text needs gpui's `font-kit` (Core Text), on
only for macOS in `app/Cargo.toml` (without it the Mac platform draws no text; `app/src/mac.rs` locks it).
`app/src/mac.rs` also sets the menu bar (app menu with Hide and Quit, Edit, Window). On this Windows PC,
`cargo check --target aarch64-apple-darwin -p sequence` stops at the first C build script, `objc2-exception-helper`
(wry's webview needs it; no darwin C compiler here). With a stand-in compiler every native crate checks clean; the
`sequence` binary then stops in `gpui-pre-apple`, whose build script gates its shader step on the host OS, so it
only assembles on a Mac host.
