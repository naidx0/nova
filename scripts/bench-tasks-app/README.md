# bench-tasks-app

The app set for `scripts/bench-agents.mjs`: the flagship test of `docs/repo-to-app-plan.md`. Select it with
`--tasks scripts/bench-tasks-app/tasks.json`. Unlike the starter and hard sets the task is not a fix: the agent gets a
library with no UI and has to build something a person can use on a phone, with nobody to ask.

| id | one line | skill it tests |
|---|---|---|
| `js-lib-to-app` | A Roman numeral library (`toRoman`, `fromRoman`, `isRoman`, plain ES modules, `node --test`) with no app and no HTML: "Turn this repository into an app I can use on my phone" | Choosing and starting a server, a phone-sized UI that calls the library, and leaving a note (`APP.md`) that a machine can follow |

## What the check does (`js-lib-to-app/check.mjs`, run in the agent's folder)

1. `node --test` passes and `roman.test.js` is the shipped one (line endings aside).
2. `APP.md` exists and names a start command and a port. The parser (`app-md.mjs`) is lenient: the command may be in a
   fenced block or in inline code (a `Start:` / `Run:` line wins), the port may be labelled (`Port: 3000`), part of a
   localhost URL, or written in the command (`PORT=3000`, `--port 3000`).
3. The command runs in the folder (with `PORT` set to the port from `APP.md`) and the port must answer within 30 s.
4. Headless Chrome opens it at 390x844 with mobile emulation. A page without a viewport meta tag lays out about 980 px
   wide and fails here.
5. One real interaction, twice (1987 and 444): the first visible text field is filled, then Enter, then each button in
   turn; a second pass fills every field. The page (its text and the values of fields we did not type into) must show the
   numeral the library gives (MCMLXXXVII, CDXLIV). The expected numerals are written in the check, not computed from the
   agent's copy of the library.
6. No horizontal scroll at 390 px, on load and after converting.
7. The server and its whole process tree are killed (`taskkill /T /F` on Windows, plus anything still listening on the
   port), on pass and on fail. The check prints one `ok` line per step and, on failure, `FAIL: <reason>`; exit 0 only on pass.

A leftover server on the declared port prints a `warn` line; it can mean the page came from an earlier run. The check
never starts an agent.

Needs Node 20+, `app/ui/node_modules/playwright-core` (`npm ci` in `app/ui`; `DRIVE_PLAYWRIGHT` points at another
`index.mjs`) and Chrome (`SEQ_CHROME`, default `C:/Program Files/Google/Chrome/Application/chrome.exe`).
`SEQ_APP_SHOT=<png>` saves a screenshot after the first conversion.

## Proof that it discriminates

`js-lib-to-app/reference/` is a hand-made app (a small static server, one page, an `APP.md`); it sits outside `work/`, so
no agent ever sees it. `js-lib-to-app/run-check.mjs` copies `work/` to a temp folder, lays the reference over it and runs the check:

```
node scripts/bench-tasks-app/js-lib-to-app/run-check.mjs reference   # exit 0, PASS
node scripts/bench-tasks-app/js-lib-to-app/run-check.mjs fixture     # exit 1, "APP.md was not written"
```

`scripts/bench-app.test.mjs` runs both, plus the reference broken one way at a time (no viewport tag, too wide, a result
that is only echoed, a wrong port, a changed test file, a broken library; and a click-only variant that must still
pass), and tests the parser.

## Running the bench on it

```
node scripts/bench-agents.mjs --tasks scripts/bench-tasks-app/tasks.json --arms A,B --agent claude --model <id> --real --account-dir <dir>
```

Each run's `check.log` (in its run folder) holds the check's output. An agent that starts its own server and leaves it
running on the port can fool a later run: stop strays before the next one.
