# Pilot marks: soft, friendly bots

This covers the person's notes 11 (Pilot marks) and 9 (relay cards carry the sender's mark and provider logo), and the
"right Pilot mark on each turn" part of note 7. The frontend lane builds from it. Lane V wrote it on the Mac on
Dec 11 2026, on `mac/marks-corners-spec` from `pc/vision-latest` (7c0c51c2). Where it differs from `round-18.html` or
the older specs, the notes win, then this file.

## 1. The complaint and the fix in one line

Today's marks are the ten `BOT_AVATARS` (`native/kit/src/marks/bot_avatar.rs`). Each is a flat polygon at 80 to 88% of
its box with small round eyes (r 5 to 5.5). They are drawn smaller than people: a relay chip is 14 against Round 18's
16, and a Settings row is 28 against 32. Corners are sharp or nearly sharp (octagon and burst have none), the eyes are
dots, and only the eye offset moves. They read as dry, floating shapes.

The fix:

- **Chunky soft bodies.** Every corner is filleted (section 4), and the body fills the person's avatar box (section 5).
- **Pill eyes.** Use open-bot-avatar's two pill eyes at scale 1.3.
- **The existing motion rig.** `bot_motion.rs` is open-bot-avatar's `moodPose` port. It breathes, blinks and hops, and
  is held to the frame budget (section 7).

The "Grokbot feel" means a friendly, slightly toy-like robot head: a rounded solid colour, two tall dark eyes, no mouth,
and life in the eyes and a small bob. It does not mean a copy of any product's art.

## 2. Source: open-bot-avatar

- Repository: <https://github.com/DominikScholz/open-bot-avatar> by Dominik Scholz. The npm package
  `open-bot-avatar` is at 0.5.2 (`packages/core/package.json` on `main`, read Dec 11 2026).
- **Licence: MIT**, "Copyright (c) 2026 Dominik Scholz". The only condition is that the notice travels with copied
  code. Nova already vendors its bodies, its design prompt and a port of its motion under that notice:
  `THIRD_PARTY_NOTICES.md` and `assets/marks/bodies/LICENSE`. Nothing new is vendored here. The shapes below are
  Nova's own polygons, described, not copied. If a lane later copies more upstream code or JSON, the same notice
  covers it.
- **Schema.** Version 1 (`docs/avatar-contract.md` upstream; the kit's `marks::body::validate` follows its
  `validate.ts`). There is no JSON Schema file; the contract is prose:

  | Field | Type | Rule |
  |---|---|---|
  | `version` | number | `1` |
  | `id` | string | slug: 1 to 40 characters, `a-z0-9`, inner `-` |
  | `name` | string | at most 40 printable characters |
  | `body.path` | string | one filled SVG path, nonzero fill. Commands `M L H V C S Q T A Z`, absolute or relative. At most 16 subpaths, 400 segments and 6000 characters. Geometry within 8..92; refused outside 6..94. At least 40 units on the long side, 14 on the short side, 600 units² of fill |
  | `eyes.x`, `eyes.y` | number | centre of the pair |
  | `eyes.spacing` | number | centre to centre, at least 7 × `scale` |
  | `eyes.scale` | number | 0.6 to 1.8. At 1 each eye is a 4 x 11 pill. Each eye keeps 3 units from the outline |

  Unknown fields are refused, and there are no defaults.
- **Shapes upstream.** Upstream has no shape list: a shape is any path, and its design prompt asks for corner radii of
  3 units or more and curves over polygons. The octagon, pentagon, triangle and diamond the person names are therefore
  Nova presets, authored as version 1 definitions.
- **Motion upstream.** States are `idle` (breathes, sways, blinks, looks around), `thinking`, `working` (a quick bob
  with darting eyes), `waiting` (a lean, eyes flattened), `blocked` and `done`. A `happy` mood overlays any state.
  Changes ease from the current pose. Reduced motion follows `prefers-reduced-motion`: ribbons go, marks hold still.
  The kit's `bot_motion.rs` ports `hashString`, `noise`, `blinkAt`, `wanderAt`, the poses and `blendPoses`, and is
  pinned to the JS by `tests/bot_pose_fixture.rs`.

## 3. The shape set

There are ten presets. The ids stay the stored ids, because rows written today must draw the same Pilot tomorrow
(`BOT_PRESETS` in `crates/core/src/pilots.rs`). `pentagon` is new, and three display names change: `prism` shows as
"Triangle", `chevron` as "Shield", and `burst` as "Cog".

Each preset is a convex polygon on the 100 grid, inside the brand band 8..92. Its corners are filleted with the radius
in section 4, and its eyes sit on its widest flat part.

| id | Name | Polygon (100 grid) | Eye y | Note |
|---|---|---|---|---|
| `orb` | Orb | circle, centre 50 50, r 42 | 50 | no corners |
| `block` | Block | square 10..90 | 50 | the friendliest default, Grok-like |
| `octagon` | Octagon | regular, apothem 42, a flat side up | 50 | |
| `hexagon` | Hexagon | regular, circumradius 42, a point up | 50 | |
| `pentagon` | Pentagon | regular, circumradius 44.2, centre 50 54.2, a point up | 56 | **new**: add to `BOT_PRESETS` and `BOT_AVATARS` |
| `diamond` | Diamond | 50 8, 92 50, 50 92, 8 50 | 50 | |
| `prism` | Triangle | 50 10, 92 84, 8 84 | 60 | eyes low, where it is wide |
| `capsule` | Capsule | stadium 8..92 by 26..74 | 50 | no corners |
| `chevron` | Shield | 10 10, 90 10, 90 56, 50 90, 10 56 | 40 | eyes high |
| `lozenge` | Lozenge | 50 8, 86 34, 86 66, 50 92, 14 66, 14 34 | 50 | |

`burst` (the 16-point star) stays drawable for stored rows: every point is filleted at 4, so it reads as a cog. It is
no longer offered in the picker or by `bot_avatar_for_seed`, because a spiky star is not friendly. Seeds pick from the
other nine plus `pentagon`, the ten above.

`docs/design/v2/src/pilot_shapes18.py` already draws Round 18's silhouettes as rounded polygons resampled to 180 points
at one area (5,800 units²). Extend it with the table above so Round 18 and the kit share one geometry. Then the kit's
`BOT_AVATARS.body_path` strings come from that script's output, not from hand-written paths.

## 4. Corner softening

Use `nova_kit::marks::bot_avatar::soften(poly, r, steps)` (added on this branch). It fillets every corner of a polygon
with radius `r` and takes the same `edge / 2.2` cap as `pilot_shapes18.py`. Draw with 16 steps per corner at 40 px and
up, and 8 below.

**Radius per shape, in grid units:**

| block | octagon | hexagon | pentagon | diamond | triangle | shield | lozenge | cog (burst) |
|---|---|---|---|---|---|---|---|---|
| 18 | 9 | 10 | 12 | 12 | 14 | 10 | 10 | 4 |

The rule: sharper corners take a larger radius, so every shape reads equally soft. At 20 px each corner is at least
2 px round.

**Radius per drawn size, in px.** The mark draws the grid's 4..96 into its box (section 5), so 1 grid unit is
`size / 92` px. A corner never drops under 1.5 px, so it does not alias back to a point at small sizes. An asterisk
marks that floor.

| shape | 16 | 20 | 24 | 26 | 30 | 40 | 56 | 88 |
|---|---|---|---|---|---|---|---|---|
| block | 3.1 | 3.9 | 4.7 | 5.1 | 5.9 | 7.8 | 11.0 | 17.2 |
| octagon | 1.6 | 2.0 | 2.3 | 2.5 | 2.9 | 3.9 | 5.5 | 8.6 |
| hexagon, shield, lozenge | 1.7 | 2.2 | 2.6 | 2.8 | 3.3 | 4.3 | 6.1 | 9.6 |
| pentagon, diamond | 2.1 | 2.6 | 3.1 | 3.4 | 3.9 | 5.2 | 7.3 | 11.5 |
| triangle | 2.4 | 3.0 | 3.7 | 4.0 | 4.6 | 6.1 | 8.5 | 13.4 |
| cog | 1.5* | 1.5* | 1.5* | 1.5* | 1.5* | 1.7 | 2.4 | 3.8 |

**Proof.** `marks::bot_avatar_tests::soft_corners_stay_inside_their_shape_at_full_radius_with_room_for_the_eyes`
checks four things for every polygon above:

- each radius in the table is drawn at full size, with no corner clamped by a short edge;
- the softened outline never leaves the hard polygon or the 8..92 band;
- the outline keeps more than 80% of the polygon's area;
- both 1.3-scale pills keep open-bot-avatar's 3 units of clearance at the eye y in section 3.

It fails when a radius is too large for its edges (triangle at 40) and when an eye is moved off the widest part
(triangle eyes at y 30). Both negative controls were run. `soften_refuses_nothing_and_keeps_a_concave_shape_closed`
plants a concave fillet the inside check must catch.

## 5. Sizes per place

**The rule:** a Pilot's mark box is never smaller than a person's avatar box in the same place. A person is a full
disc filling its box, so the mark also draws large inside its box: the grid's 4..96 maps onto the box, which puts the
8..92 body at 91% of the box. Idle motion may overhang the box by up to 1 px (lift and squash). Do not clip it; rows
already have that much padding.

Round 18 was measured in Chromium with `docs/design/v2/src/marks18_sizes.cjs`, every `v2-*` scene in dark at 2x; the
raw boxes are in `.audit/lane-v/marks18-sizes.json`. GPUI sizes are read from the scenes at 7c0c51c2.

| Place | Person in R18 | Pilot in R18 | GPUI today | **Spec** |
|---|---|---|---|---|
| Sidebar row, Workspace (`.wr`, DMs and Pilots) | 30 | 30 | 30 (`workspace.rs` `FACE`) | **30** |
| Turn header, coding thread (`.m-oth`, `face(k, 24)`) | 24 | a letter tile `.am` 24 in the Threads rail (`face16`) | none: no Pilot mark on a turn | **24** mark, never a letter (note 7) |
| Turn header, workspace chat (`.cm`) | 30 | 30 | 30 (`FACE`), 24 head (`HEAD_FACE`) | **30** in the stream, **24** in the chat head |
| Drawer header (`.dx18-hd`) | 40 | 40 | 40 (`DETAILS_FACE`) | **40** |
| Drawer member rows (`.dx18-r`, "Pilots called in") | 20 | 20 | 20 (`ROW_FACE`) | **20** |
| Relay card name chip (`.rl18-who`, `.ho18-n`) | 14 to 16 | 14 (an agent shape); 16 in a handoff | 14 (`thread.rs` `ICON_SM`) | **16** inside the 20 chip |
| Relay reply head (`.rl18-rh`) | | 12 | 14 | **14** |
| Workspace member list (room dialog `.rm-r`) | 26 | 26 | | **26** |
| Picker (new DM, Route to, invite: `.menu-r`) | 20 | 20 | | **20** |
| Settings, Pilots list (`.pil-r`) | | 32 | 28 (`settings_sheet.rs` `PILOT_MARK`) | **32** |
| Settings, a Pilot's page (`.pd-h`) | | 56 | | **56** |
| Create or edit preview | 88 | 88 | 88 (`PREVIEW_MARK`) | **88** |
| PR review (`.pv18-rv`), code note (`.pv18-note`), PR chip | 18 (author) | 28, 20, 16 | per `pr.rs` caller | **28, 20, 16** |
| Command Center row (`.c16-qm`) | | 14 | | **16**: a mark under 16 cannot show eyes and corners |
| Customize routine owner (`.cu-i`) | | 18 | 18 (`LEAD`) | **20**, the row's person size |

Put the sizes in one kit table, not scattered literals: `nova_kit::units::mark::{CHIP 16, ROW 20, HEAD 24, MEMBER 26,
STREAM 30, SETTINGS_ROW 32, DRAWER 40, PAGE 56, PREVIEW 88}`. Use it for people and Pilots alike, so the two cannot
drift apart again.

## 6. Colour

All colours come from tokens. There are no raw values in a screen.

- **Body.** `marks::palette::swatch(mark.colour).ink(mode)`. Light mode uses `ink_light` (at least 3:1 on white) and
  dark mode uses `ink_dark` (at least 3:1 on `#1c1c1e`). Default new Pilots to the `BRIGHT` row: Round 18's cast
  colours are bright, and bright reads friendly. The person can pick any swatch.
- **Eyes.** `paint::eye_tint(ink, surface)` as today: near-black on a light body, the surface colour on a dark one.
  Round 18 draws eyes `#0e0e0e`; the kit's tint keeps 3:1 on paler bodies.
- **Paper-coloured or ink-coloured bodies** (BRAND 7). A white or near-white swatch on light, or a near-black one on
  dark, sits on a `t.fill` disc of the mark's box with no border, so the body never vanishes into the page.
- **No dither, gradient, outline or shadow** on a Pilot (BRAND 7). Depth comes only from the motion.
- **Needs you** is a still violet cue, `t.plan`, on a 6 px dot at the mark's top right with a 1.5 px `t.bg` ring. The
  dot shows at 20 px and up; under 20 the row's own Needs-you glyph carries the state. The body keeps its own colour.

## 7. Motion

Map the Pilot's live state to the rig's moods, extending `mood_of` in `v2_spaces/workspace.rs` (the kit's
`bot_motion::mood_of` maps the older `marks::states::State`):

| State | Mood |
|---|---|
| `PilotState::{Thinking, Searching, Reading, Writing, Working, HandingOff}` | `Working` (or `Thinking` while the model streams no tool) |
| `Waiting`, `Error` | `Waiting` |
| otherwise | `Idle` |

`Offline` is the idle rest pose with the eyes half shut (`lid` 0.5), still.

**Timing.** Kit tokens are in `nova_kit::motion`; rig constants are in `marks::bot_motion`.

| State | What moves | Timing | Curve |
|---|---|---|---|
| Idle, 40 px and up (drawer, page, preview) | breathes (scale y ±2%), sways (roll ±2.4°), wanders its gaze, blinks, and sometimes hops (`bot_pose` Idle) | breath 3.4 s, sway 5.3 s, gaze slot 1.9 s eased over 160 ms, blink every ~4.2 s slot with a 190 ms close, perk hop 0.5 s in about one 6.3 s slot of three | sine (the rig's own waves); gaze `smoothstep` |
| Idle, under 40 px (rows, chips, headers) | **blinks only**. Use `next_blink_ms` to schedule one wake per blink and draw frames only during it | `motion::BLINK` 180 ms close and open, on the seed's ~4.2 s rhythm | the rig's sine blink |
| Working | quick bob (lift 2.8 units, squash 7%), eyes dart left and right, lids at 0.22 (`mood_pose`) | bob 620 ms, eye step 550 ms eased over 120 ms | linear loop, the bob a half-sine (active loops are linear, PHILOSOPHY) |
| Thinking | leans back, one eye narrowed, slow sway | sway 4.1 s, lean 7.3 s | sine |
| Needs you (`Waiting`) | **still**: the waiting pose's tilt (roll 6°) and round eyes looking up, held, plus the violet dot | none | none. Nothing that waits on a person animates (nova-design 3) |
| A state change | blends from the current pose | `bot_motion::MOOD_MS` 420 ms. An eye-shape change swaps inside a blink | `motion::Curve::Soft` (cubic-bezier .22, 1, .36, 1) |
| Happy (one beat after a good result) | two hops with arc eyes, then holds | `HAPPY_MS` 1840 ms | the rig's hop |

**Budget.** A working mark is an animated spinner for the "at most 3 animated at once" rule, and it shares that budget
with the rings and shimmers. A fourth working Pilot in view draws the still `Working` rest pose (lids 0.22, no bob). An
idle mark under 40 px costs frames only during its blinks, which is a handful of 16 ms frames every few seconds per
mark. Marks stop when the window is behind or hidden (`motion::is_low_power_cadence`), and on WARP they step at 20 Hz.

**Reduced motion.** `BotPose::rest(state)` holds the rest pose and shows the state by eye shape alone: pill for idle
and working, round for waiting, arcs for happy. There is no bob, sway, hop or blink. The state change is a colour and
shape cross-fade capped at `motion::REDUCED_FADE`. Working keeps its lids at 0.22 so it still differs from idle.

## 8. Relay cards mid-chat (note 9)

Every relay and handoff line names its sender with the mark **and** the provider logo. Round 18 shows only an agent
shape at 14 and no logo; the note overrides it.

```
[mark 16] Scout  [logo 12]  ->  [mark 16] Writer                 2:41 pm  Replied
          Asked Writer to check the release notes against the diff.
   [mark 14] Writer  [logo 12]  2:43 pm
             Done, two fixes pushed.
```

- **The name chip** (`.rl18-who`, `thread.rs` `party`) is 20 tall with 4 padding at the sides, the `radius18::SMALL`
  (6) hover wash, a 4 gap and 11.5/500 `t.text2` type. It holds the sender's mark at `mark::CHIP` 16, then the name,
  then the provider logo.
- **The logo** is `nova_kit::logos::logo(provider, 12, t)`, monochrome in `t.text3`. Use the brand tint only on hover,
  as the logo kit already does. Its tooltip is "Model Effort" (for example "Opus 5.5 High") through
  `motion::TooltipGroup`. The provider is the CLI the sender ran on: `claude`, `codex`, a Gemini or ACP agent.
- **The recipient chip** has the mark at 16 and the name, with no logo: the logo marks who spoke.
- **A subagent** that is not a Pilot keeps its agent shape (ring, square or circle) at 14 in a 16 slot, plus the
  provider logo of the model it ran.
- **A person** shows their sphere at 16 and no logo.
- **The reply head** (`.rl18-rh`) shows the replier's mark at 14, the name at 500 weight, and the logo at 12.
- **The handoff strip** (`.ho18`) shows the receiving Pilot's mark at 16, then its name and logo.
- **Data.** Each relay row needs `from.kind` (pilot, person or agent), `from.id`, `from.provider` and `from.model`.
  The thread view reads them from the conversation's relay records (bridge data, note 15), never from staged text. A
  relay whose sender has no known provider shows no logo; it does not guess one.
- **Missing marks today.** Every chip routes through one `party()` call that always draws a mark: the Pilot's own,
  else `bot_avatar_for_seed(name)`, never an empty slot.

## 9. Storage: what Nova keeps, mapped to `BotBody`

`Mark.bot: Option<BotBody>` stays the one field. Its meaning is pinned to version 1:

| open-bot-avatar v1 | `BotBody` | Rule |
|---|---|---|
| a Nova preset (no JSON stored) | `preset: Some(id)`, `body_path: None`, `eyes: []` | `id` is one of `BOT_PRESETS`. Add `pentagon` to `crates/core/src/pilots.rs` `BOT_PRESETS`, `nova_kit::marks::BOT_AVATARS` and `docs/CORE-API.md` in the same commit (AGENTS 8) |
| `body.path` | `body_path: Some(d)` | Normalized on import to absolute `M L C Q Z`, which `bot_problem` and the kit parser accept: `H`/`V` become `L`, `S`/`T` are expanded, `A` becomes cubics, relative becomes absolute. Stays within `BOT_PATH_MAX` 2048 bytes and the 100 grid. An import that cannot normalize is refused, never trimmed |
| `eyes {x, y, spacing, scale}` | `eyes: [[x - spacing/2, y, r], [x + spacing/2, y, r]]` with `r = 2 * scale` | Both eyes share `y` and `r`. On export `x` is the mean, `spacing` the distance and `scale = r / 2`. The kit draws them as pills of `4r x 11r / 2`, the upstream pill, not circles |
| `id`, `name` | not stored | The Pilot's own name and id stand for them |
| `version` | not stored | Always 1. A future version needs a new field, not a reinterpretation |
| (state) | `mood: Option<String>` | The resting mood (`BOT_MOODS`). The live mood comes from `PilotState`, never from storage |

A Pilot with `bot: None` (older rows) draws `bot_avatar_for_seed(seed)`, as today. `ascii_preset` stays readable
for rows that have it and is no longer offered.

**The kit change, in brief, for the frontend lane:**

1. Regenerate `BOT_AVATARS` from `pilot_shapes18.py` with the section 3 polygons and section 4 radii. Add `pentagon`.
2. Eyes become pills at scale 1.3 (`body::EYE_W` 4 by `EYE_H` 11, times 1.3).
3. `bot_avatar_view` maps grid 4..96 onto the box and takes a `BotPose` from `bot_motion` instead of a fixed
   `eye_offset`.
4. Every Pilot call site passes its size from the `mark::*` table.

`BotMood` maps onto `BotState`: `Idle` to `Idle`, `Working` to `Working`, `NeedsYou` to `Waiting` held still, and
`Offline` to `Idle` at rest with lids 0.5.

## 10. Verification the frontend lane owes

- Unit: the soft-corner test above stays green when `BOT_AVATARS` is regenerated. Add one more test that every preset's
  outline spans at least 84 of the 100 grid on its long side, so marks are never drawn small again.
- Shots: `v2-threads`, `v2-agent-comms`, `v2-workspace`, `v2-settings` and `v2-pr`, light and dark, side by side with
  people's avatars in the same rows. Look at each mark at 16, 20, 24, 30 and 40 px.
- Motion: record the drawer header idle and a working row for 10 s. With 4 Pilots working, count animated marks (at
  most 3). Then turn on reduced motion and check that nothing moves.
- Footprint: idle CPU with 10 idle Pilots in view stays at frames-on-demand (only blink frames).

## 11. Upstream facts not confirmed

The upstream README gives no exact durations ("every few seconds"). The timings above are the kit's port, which
`tests/bot_pose_fixture.rs` pins to upstream's JS. `packages/core/src` was not re-read on Dec 11, so the port's fixture
is the authority. A second repository with the same name (`wle8300/open-bot-avatar`, 0 stars) is not this one.
