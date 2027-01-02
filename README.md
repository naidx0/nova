# The same turn in 0.0.10 and in 0.0.14

Made with `talk::film_tests::film_of_chapters` in both (620 by 860, look "black", two dots to a point). For number 182, issue 755, part 5. Only for builders: the model in the pictures is a stand-in.

- `a.png`, `b.png`, `c.png`: the same seconds of both, 0.0.10 above, 0.0.14 below.
- `0.0.10/`, `0.0.14/`: the film, and one line of JSON for each of its pictures: when, what came from the engine, which lines stood where.
- `python3 reads.py 0.0.10/chapters-black.jsonl 0.0.14/chapters-black.jsonl`: how many words are in sight and how many come new, second by second, and which lines are gone within a second.
- `python3 moves.py <film.jsonl> [from ms] [to ms]`: what moves from picture to picture.

A film of your own: from the folder `window`, `NOVA_PICTURES=<folder> CARGO_MANIFEST_DIR=$PWD <program> --exact talk::film_tests::film_of_chapters --include-ignored --nocapture`.

## Part 5 as it is now

`before/` is the code that this part began at (`d82b8dca1`), `after/` is `naid/watch-it-work`. Both are the test
`films_of_what_one_watches`, 860 by 620, two dots to a point, looks "black" and "night".

- `chapters-*`: the turn that is measured. `forty-*`: one with forty steps.
- `*-opened.png`: the same turn opened after it is over. `*-opened-part.png`: and its second part as well.
- Made with `NOVA_PICTURES=<folder>` and `--include-ignored`, counted with `reads.py`.
- The numbers of these films hold what the two presses at the end bring into sight as well.
Two more turns lie beside it, so that nobody has to build 0.0.10 again: `work-claude` (`film_of_work_claude`) and `forty-black` (`film_of_forty_steps`, black).

| turn | new words 0.0.10 | new words 0.0.14 | lines gone within a second 0.0.10 | the same 0.0.14 |
|---|---|---|---|---|
| chapters | 189 | 422 | 45 | 86 |
| work-claude | 425 | 368 | 81 | 123 |
| forty-black | 320 | 439 | 23 | 30 |

## Messages between sessions (#756, part 3)

`messages/`: the test `pictures_of_a_message_that_came_and_of_one_that_was_sent`, 1440 and 480, black. `came`: shut. `open`: after a press. `sent`: no answer yet. `answered`: with its answer under it. The agents are stand-ins with the real logos.
