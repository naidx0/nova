# The list at the side, as decided

Open `final.html`. It is one file and needs no net.

- **One line:** one line and a card.
- **Two lines:** rows that breathe. This is what one begins with.
- **Three lines:** three lines and the same card.

No answer stands in the list: a press on a row leads to where one answers. A row keeps its place, and a new one comes on top.

The switches at the top choose lines, how many sessions there are, how wide the list and the window are, and the look. "Next" takes one session through its whole life. "Cellar goes away" does that to a computer.

- `BUILD.md`: all one needs to build it.
- `pictures/`: `one-`, `two-` and `three-each-state` show each row, `card-each-state` each card, `…-one-session` a whole life, `…-window-…` the window, `all-…` the three beside each other.
- `src/`: what the page is made of.

```
NOVA=<folder of Nova> node src/build.mjs
PLAYWRIGHT=<folder of playwright> node src/check.cjs
PLAYWRIGHT=<folder of playwright> node src/shoot.cjs
```

All people, projects and sessions in it are made up. The look comes from the sheets of Nova at `3bcce8e7`.
