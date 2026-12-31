# Building the ribbons in Nova

For somebody who writes Rust and never spoke with the one who drew this. `final.html` shows how it has to look; this says how to get there. The drawing's own files are in `src/`, the pictures to lay beside yours in `pictures/`.

What was measured and what was not stands at the end. The Rust in `src/ribbon.rs` is compiled and tested. The pieces that touch the kit are sketches: they were written from reading it and never compiled.

## 1. What a ribbon is, and where it may lie

A ribbon is not a picture. It is 14 rows of 4 numbers and one program for the graphics card. The class of a thing says which of four hands draws it, always the same for the same class.

| Class | Hand | Why | Members |
|---|---|---|---|
| Nova itself | silk | Large and seldom: the one place for the richest hand | start, looks |
| What works | stroke | A pull of a brush is something being done | agents, skills, routines, files |
| What connects | lines | Many lines that run from here to somewhere else | web, computers, services, letters |
| What is kept | light | Secret or silent: it shows that something is there, not what | passwords, memory |

A new kind of thing first gets a class, by the "why" in this table. Then it gets a member with its own numbers in that hand.

**It lies in three kinds of place:**

1. in the head of a page
2. in the one card that invites, or whose turn it is
3. behind a sign on a ground of 64 px or more

**It never lies** behind a row, behind a table, or in several cards at once. One page has one ribbon. Below 64 px there is no ground at all: the sign stands alone, 20 px in a row.

| Place | Member |
|---|---|
| First start | start |
| Set up this computer: only the card whose turn it is | web, passwords, services or computers |
| Settings, General | looks |
| Connections | services |
| Library | files |
| An empty page | the member of what is missing |

### Measures, in logical px

| | Size | Corner | Sign | Words begin above the lower edge |
|---|---|---|---|---|
| Ground of a sign | 64 or 96 | 26% of the edge | 46% of the edge, in the middle | |
| Card | about 232 x 148 | 16 | 40, its middle at 73% of the width, 22 from the top | 52 |
| Card that invites | 712 x 260 | 20 | 72, its middle at 73% of the width, 52 from the top | 76 |
| Head | full width x 148 | 16 | none | on the left; narrower than 520: 64 |
| First start | full width x 320, 220 in a narrow window | none | none | below it |

- **Ground:** `#0b0b0c` in every look, also in Dusk. Only the first start lies on the page itself: there the ground is `--page`, and a gradient from 46% to 97% of the height takes it over into the page.
- **Edge:** 1 px inside, white at 8%. Under the pointer 22%. The card whose turn it is: 1.5 px at 50%.
- **The sign floats.** It is `#f5f5f5` with three shadows, by its own size `s`:

```css
filter: drop-shadow(0 0 calc(var(--s) * .12) rgb(0 0 0/60%))
        drop-shadow(0 calc(var(--s) * .026) calc(var(--s) * .026) rgb(0 0 0/55%))
        drop-shadow(0 calc(var(--s) * .13) calc(var(--s) * .15) rgb(0 0 0/60%));
```

The first shadow is not decoration. Without it a white sign on the brightest silk stands out along only 60% of its edge, with it along 84%.

## 2. The numbers

`src/ribbon.rs` has all twelve members and `record()`, which makes the 14 rows. It needs nothing from the kit, so it can be taken as it is. `src/rows.json` has the rows for 60 cases, and its test compares them:

```sh
rustc --edition 2024 --test ribbon.rs && ./ribbon
```

What each row holds stands at the top of `src/ribbon.wgsl`. What the numbers of a member mean to the eye:

| Number | What it does |
|---|---|
| `turn`, `at` | direction in degrees; where its middle lies, from the middle of the box, 1 is half the height |
| `bow` | how much its way bends. Below 0 it runs from right to left |
| `width` | half its width, 1 is half the height of the box |
| `lie`, `twist`, `sway` | how it is turned about its own length, how fast that changes along it, how unevenly |
| `bend`, `fold`, `bands`, `phase` | the curve of its cut, the depth of the folds in it, how many, where they begin |
| `roll` | how fast the folds wander along it |
| `feather` | silk: how soft its one edge is |
| `hairs`, `grain`, `light` | how clear the hairs are, the grain over all, how strong the gloss is |
| `many` | lines: how many. Small ones get fewer |
| `from`, `to`, `dry` | where the pull begins and ends, and from which part of it on it runs dry |
| `long` | how much longer it gets in a wide box |
| `paints` | deep, body, second, light |

## 3. The program for the graphics card

**WGSL:** `src/ribbon.wgsl`, complete. It is one paint for all four hands. It gives `paint_main(pr: Prim, p: vec2f, fp: vec2f) -> vec4f`, which is what the kit asks of a registered paint, and uses only `Prim` and `data` from the kit. All its names begin with `rb_`.

**HLSL:** nothing is written by hand. On Windows the kit puts its own `PRIM_SOURCE` before the paint, translates the whole with naga, and compiles it with the system's compiler (`ps_5_0`, strict). I did the same outside the kit, with its own `hlsl.rs`: it compiles without errors.

**One trap:** naga 30 fails on a vector of plain numbers that is a `let` inside `rb_light` (`ExpressionAlreadyInScope`). So the direction of the light is a `const` outside the function. Leave it there.

**Metal:** nothing has to change. The kit's own way from WGSL was not tried with this paint.

### Registering it

The full example to follow is `lib/effects/src/gpu/intro.rs` in the kit. Sketch, not compiled:

```rust
static KIND: LazyLock<gfx::PaintKind> = LazyLock::new(|| {
    gfx::register_paint(gfx::PaintDesc {
        label: "nova ribbon",
        wgsl: Cow::Borrowed(include_str!("ribbon.wgsl")),
        encode: Some(encode),
    })
});

fn encode(it: &mut gfx::PaintRecord<'_>) -> gfx::PaintFill {
    let Some(d) = it.data.first_chunk::<56>() else { return gfx::PaintFill::Nothing };
    let mut rows: [[f32; 4]; 14] = std::array::from_fn(|n| [d[n * 4], d[n * 4 + 1], d[n * 4 + 2], d[n * 4 + 3]]);
    rows[0][2] = it.scale; // the kit knows how many device px one px has
    it.push(&rows);
    gfx::PaintFill::Record
}
```

In a sheet it is one line. The kit takes strings here and no bare words after the name (`lib/css/src/values.rs`, `paint_arg`):

```css
background-image: paint(ribbon, "looks", "beside");
```

`register_paint_source("ribbon", ...)` makes the name known. It has to be called before the first sheet that uses it is read. Its function reads the strings, takes the size from `cx.content`, makes the 56 numbers with `record()`, and fills that box with the paint, untiled. `ui/tests/registered_function.rs` in the kit shows one.

**Two registrations, at two times.** The name for the sheets costs nothing and comes at the start. The paint itself (`KIND`) makes the kit build a pipeline, and when that happens differs:

- **Mac:** at the next frame, in the thread that draws, and it waits (`sync_paints` in `renderer.rs`). So touch `KIND` only when the first ribbon is painted. Registered at the start it would cost every start.
- **Windows:** what is registered before `warm_background` is built beside the window that already shows, and is adopted when it is ready. What is registered later is built in the thread that draws, and it waits. So register it before `warm_background` there, and show the plain ground until it is ready.

**On Windows the finished shader has to come along in the same change.** Not finished, it takes the system's compiler 11.2 s. The kit's own of that kind takes 5.6 s on the same computer. Registered late and not finished, that would be a window that stands still for as long. So:

1. The window, `window/examples/shaders.rs` and the test in `shaders.rs` all register the ribbon through the same function, before anything is warmed. Today the example and the test only know what `stencil_effects` registers.
2. On Windows, in `window/`: `cargo run --example shaders -- src/shaders.bin`. It writes `src/shaders.from` too. On a Mac the example does nothing.
3. The test has to draw a ribbon and find its colours in the picture, and nothing new may have been compiled. Looking only at the files is not enough: it also passes when nobody registered the ribbon.
4. Control: take the ribbon's shader out of the folder. Then the test has to see that it is made again.

The shader is 188 KB, and 34 KB packed with zlib. `shaders.bin` is 1.0 MB today.

## 4. How it is kept, and when it is thrown away

A ribbon is drawn once and then kept as a finished layer. The kit has this: `PaintCx::retained(key, version, bounds, paint)` in `ui/src/paint/mod.rs`. One that is there costs two lookups and one command per frame.

- **`key`:** one number for the ribbon of this node.
- **`version`:** a hash of member, own name, words, ground, `turned` and samples. Everything that changes the picture has to be in it.
- **Drawn anew by itself** when the size, the scale of the screen or the place within a device pixel changes.
- **Thrown away by itself** when the node goes. **Not** when only the `background-image` goes and the node stays: the kit looks for keys that nobody asks for only after a node's own painter ran (`ui/src/paint/emit.rs`), not after a background. So the ribbon gets a node of its own, which goes with it. Test: switch the ribbon off while its card stays, and its layer has to be gone.
- **Hidden ones** the kit keeps for up to 30 s, and for each window up to 64 MB, or as much as the visible ones hold if that is more.
- **When a window is pulled larger** it is drawn anew for each new size. Use 2 samples while that lasts and 3 when it rests.

Do not keep pictures on the disk. They would need one for each size, scale and look.

## 5. Movement

| | |
|---|---|
| Under the pointer | `turned` goes from 0 to 1 in 420 ms with `1 - (1 - t)^4`, and stays. When the pointer has left it goes back the same way, to the very same dots |
| What turns | the card that invites and the card whose turn it is. A head does not, there is nothing to press |
| How | a sheet turns by 11 degrees; a stroke is pulled a little further. Both are in `record()` |
| Samples along each edge of a dot | 2 while it moves, 3 when it rests, so 4 and 9 for each dot |
| A head comes | once, when the page opens: it is drawn whole and then uncovered from the left in 700 ms with a soft edge. No frame draws it again. If the kit cannot move a mask, fade it in within 240 ms |
| Reduced motion | neither of the two. Only the edge gets lighter under the pointer |

At rest nothing moves and no frame is asked for.

## 6. Budgets

Measured is the drawing's program (WebGL) with the final numbers, 2 device px per px, while both computers did other work. The time is that of the whole box, in ms, with 3 samples along each edge of a dot and with 2.

| Box | M5: silk | stroke | lines | light | RTX 2060 Super: silk | stroke | lines | light |
|---|---|---|---|---|---|---|---|---|
| 96 x 96 | 0.9 / 0.4 | 0.1 / 0.1 | 0.5 / 0.2 | 0.5 / 0.2 | 0.4 / 0.2 | 0.1 / 0.0 | 0.3 / 0.1 | 0.2 / 0.1 |
| 232 x 148 | 1.6 / 0.6 | 0.6 / 0.2 | 1.3 / 0.6 | 1.4 / 0.6 | 1.1 / 0.4 | 0.3 / 0.1 | 0.7 / 0.3 | 0.7 / 0.3 |
| 712 x 260 | 6.8 / 3.1 | 2.3 / 0.9 | 5.2 / 2.4 | 6.6 / 2.8 | 3.6 / 1.7 | 1.1 / 0.5 | 2.9 / 1.3 | 3.1 / 1.4 |
| 764 x 148 | 4.4 / 2.0 | 0.9 / 0.4 | 3.4 / 1.7 | 3.9 / 1.8 | 2.3 / 1.0 | 0.5 / 0.2 | 1.6 / 0.7 | 1.9 / 0.9 |
| 1160 x 320 | 13.3 / 6.2 | 3.6 / 1.7 | 10.0 / 4.6 | 12.1 / 5.7 | 6.9 / 3.7 | 2.0 / 0.9 | 4.8 / 2.2 | 6.4 / 2.9 |

| Budget | |
|---|---|
| One ribbon, drawn once | 16 ms. Without a graphics card 25 ms |
| One frame while it turns | 4 ms |
| At rest | 0 frames, 0 ms |
| Memory of one, kept | card 0.5 MB, head 1.8 MB, card that invites 3.0 MB, first start 5.9 MB. Worked out, 4 bytes a dot, and the least it can be: the kit rounds its textures up and keeps spare ones |
| Memory of all that are seen | 8 MB, since a page has one. Measure in piece 2 what the kit really holds, also while the window is pulled larger |
| A start without a ribbon on its first page | not one ms more than today |

## 7. A computer without a graphics card

Windows then draws in software (WARP), with the same program. Measured there, 1 device px per px, with 1, 2 and 3 samples along each edge of a dot:

| Box | silk | stroke | lines | light |
|---|---|---|---|---|
| 764 x 148 | 6 / 21 / 45 ms | 1 / 3 / 6 ms | 5 / 18 / 39 ms | 6 / 19 / 42 ms |
| 1160 x 320 | 16 / 58 / 129 ms | 4 / 11 / 22 ms | 13 / 47 / 105 ms | 16 / 53 / 115 ms |

So there it shows the same ribbon with **1 sample**, drawn once, and it never moves: no turning, no uncovering. Its edges are a little rough, everything else is the same. That is 16 ms at the most. On a screen with 2 device px per px it is four times as much, worked out: about 25 ms for a head, once, which may be. The first start would take 64 ms, so there it shows its plain page.

**How the ribbon learns of it:** a paint cannot see the graphics card. The kit tells it to `GpuPolicy::opened(&GpuInfo)`, and `GpuInfo::software` is the answer. Nova's `Lost` in `window/src/lost.rs` is that policy and does not take `opened` yet. Let it keep the answer where the ribbon's function can read it.

If the program cannot be built at all, the place shows its ground `#0b0b0c` with its edge, its sign and its words. Nothing else changes, since no word depends on the ribbon.

## 8. Contrast

- **Words:** 4.5 to 1 or more at the worst single dot behind them, at rest and under the pointer. The drawing has 7.21 in Dusk and 8.07 in the other three looks.
- **Signs:** 3 to 1 or more along at least 80% of the sign's edge, its shadow included. The drawing has 84%.
- **Colours that mean something:** none of the twelve may look like the colour of "needs you" or "done". Of the lit dots none is near those two. Up to 0.8% of the two silks is near the red of "failed", spread through the orange.

How a test measures the words:

1. Render the place with the words hidden (`visibility: hidden`), with `turned` 0 and then 1.
2. Take the box of each line of words, at the device's dots.
3. For every dot in it work out the contrast with the colour of the words. The lowest one counts, not the mean.
4. Do that at 480, 860 and 1440 wide and in all four looks.

`src/check.cjs` does this for the drawing, the signs too.

**Controls for that test:** with `Words::Nowhere` in a card it has to fail. On a plain ground it has to give 17 or more for white words.

## 9. Pieces that can each be joined alone

1. **The numbers.** `ribbon.rs`, `rows.json` and the test. Nobody sees anything yet.
2. **The paint.** `ribbon.wgsl`, `KIND`, the source for the sheets, the kept layer, the way without a graphics card, and the new `shaders.bin` and `shaders.from`. Test: render the 36 of `pictures/members/` at scale 1 on `#0b0b0c` with 3 samples, and compare. Lay them beside each other and look. How far a dot may differ is to be found on a Mac and on Windows, once: my two programs differ by 1 of 255 at most, but on the same graphics card. On another one single lines may be lighter or end elsewhere, since their numbers come from `sin` of something large. A second test, in the same window: an unchanged frame that is forced does not draw the ribbon anew, and the ribbon asks for no frame while it rests.
3. **The head of the settings.** The first place where a person sees it, with the contrast test.
4. **The heads of Connections and Library.** Only sheets and words.
5. **The card that invites**, with the sign that floats and with `turned`. Tests: it comes back to the same dots, and with reduced motion it does not move.
6. **First start and set up.** Last, since the start is where time counts most: measure it before and after.

After 3, look at it on a real Windows computer before going on.

## 10. The pictures

- `pictures/members/`: the ribbon alone, no sign and no words, scale 1. For the test of piece 2.
- `pictures/classes-<look>.jpg`: the whole table. `pictures/<place>-<width>-<look>.jpg`: the real places at scale 2. `black` is Ultra black, `ultra` is Black.
- `pictures/*-under-the-pointer.jpg`: `turned` 1.

`src/build.mjs` makes `final.html`, `src/shoot.cjs` the pictures, `src/check.cjs` checks both.

Here lie all members and eighteen of the places. The other looks and widths are in `final.html`, and `src/shoot.cjs` makes them.

## 11. Not measured, not tried

- The paint inside the kit itself: neither compiled there nor drawn. WGSL was drawn through WebGPU on a Mac, and HLSL only compiled.
- What the kit's textures really hold in memory.
- The time a graphics driver on Windows takes for the finished shader at its first use, beside the compiler's 11.2 s.
- Linux, and any graphics card built into a processor on Windows. The slowest one measured is an RTX 2060 Super. On an older one the first start is the place to look at first.
