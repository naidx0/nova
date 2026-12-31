# Set up this computer: the box behind a sign, and two ways

Drawings, not the app, in the look "Ultra black" with the colours of `window/src/tokens.css` and the signs of `window/icons`. They are there to choose from. A was built, and `built` shows it. Issue #740.

- `boxes.png` The small box in its eight colours, in the four looks, clear and quiet
- `beside.png` Today, A and B beside each other
- `places.png` The same box at the `+`, in Connections and in Settings
- `passwords.png` How passwords come over
- `a-1-menu`, `a-2-passwords`, `a-3-done` **A, a menu with boxes**, each at 1440 and 480
- `b-1-browser`, `b-2-passwords`, `b-3-file`, `b-4-done` **B, a small page**, each at 1440 and 480

- `built/` A as it is in Nova now: each picture has 0.0.10 at the left and now at the right, in Night and Ultra black, 1440 and 480 wide, `the-way-*` has every step of it, and the films show the whole way with a made-up Chrome and Edge. An orange and a blue square stand there for their signs

**Stand-ins:** the round C and E stand where the signs of Chrome and Edge would be. Nova reads those from the installed program, and they never go into this repository. All numbers are made up. The key, the half circle and the bell are drawn for this in `set-up.js`.

`node draw.js` reads the signs into `signs.js` and makes all pictures again, `node draw.js boxes` one. It needs Playwright, and says when a line of a tile is cut. The letters are Geist: put its `GeistVariable.ttf` beside it (it is in the package `geist`), else the browser takes another one.
