# A calm list at the side: three ways, drawn

Drawings, not the app: the same made-up people and sessions in the list of today and in three new ones, in the look "Ultra black". They are there to choose from and to measure by. Nothing here is built into Nova.

- `1-beside.png` All four beside each other, with what is settled open
- `2-today.png` Today, in the whole window
- `3-a-one-line-each.png` A: the order of today, one line for each
- `4-b-your-turn-first.png` B: what waits for the person lies together on top
- `5-c-by-project.png` C: each project once, with its colour
- `6-signs.png` What else becomes a sign, today beside new

What holds in all three: a computer is its sign and stands only where it is another one than this. A second line is there only for a question or a fault, in B also for what is done. The dot of one at rest has the colour of its project, in C its head has it. The time of a session is on its card.

`ways.html` reads the sheets of Nova as they are (`tokens.css`, `looks.css`, `left.css` and others), so "today" is drawn by the rules of the app, and `ways.css` has only what is new. `?way=today`, `a`, `b` or `c` is one window, `?see=beside` the four lists, `?see=signs` the signs.

`node pictures.js` draws them all anew and needs Playwright. `node icons.js` takes the signs from `window/icons` again.
