# syntect, with two changes

[syntect](https://github.com/trishume/syntect) 5.3.0 (MIT, Tristan Hume and others) as `vendor/syntect` of
[StencilKit](https://github.com/stencil-hq/tern) has it at 17a8e817a (1.0.8), so with the kit's own patch in it. Left out are the
grammars that come ready made: the kit brings its own.

Code gets its colours by the rules of its language, hundreds of patterns, and each is compiled when it is first needed. One
block of TypeScript took 8 MB that way, one block in each of 22 languages 32 MB, and all of it stayed until Nova was closed.

- Most of that were tables of the letters and digits of all alphabets. In a line where nothing beyond ASCII is a letter, a
  digit, an accent or a blank, the same pattern finds the same when its classes know only ASCII, and it weighs a third. So a
  line of that kind has a light pattern, also with dashes, arrows or emoji in it, and the one with all tables is compiled for the
  first line that needs it (`Line`, `Compiled` and `light` in `src/parsing/regex.rs`).
- `rests()` lets go of what every pattern was compiled to with which nobody searched since it was called last
  (`src/parsing/syntax_set.rs`). Nova calls it every five minutes.

All 25,938 patterns of the kit's 244 grammars were compared both ways, over 310 lines of code in many languages and from
several places in each: 15.5 million searches, no difference. With dashes, arrows and emoji in the lines 8 of 17.0 million were
different, all of one pattern that asks for whatever can be printed. Those that do have all tables in such a line.

The changes say `Nova:` where they stand. When the kit moves: copy the folder anew and make them again, or drop the folder and
its lines in `../../Cargo.toml` once somebody else does it. `src/heap.rs` of the window is red without them.
