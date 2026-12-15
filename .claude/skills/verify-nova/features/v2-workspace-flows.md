# Workspace flows in the v2 workbench

What a person does: starts a new thread, picks where it works from the Project pill, opens a folder from disk,
clones a repository into a new folder, sees their folders side by side in the sidebar, and sends a thread in one.

Preconditions: `connect claude`. A fixture folder with a plain folder, a bare repository and a place for the clone,
made before the run (the app only reads it), and git on the run's `PATH` (the helper's `PATH` has only the fakes,
Python and the system folders):

```sh
F="$PWD/target/verify-nova/v2-flows-fixture"; rm -rf "$F"; mkdir -p "$F/notes" "$F/code" "$F/src"
git -C "$F/src" -c init.defaultBranch=main init -q && echo "# atlas" > "$F/src/README.md"
git -C "$F/src" add README.md && git -C "$F/src" -c user.name=Test -c user.email=test@example.com commit -q -m "Start atlas"
git clone -q --bare "$F/src" "$F/atlas.git"
sed "s|\$FIXTURE|$F|g" .claude/skills/verify-nova/scripts/v2-workspace-flows.txt > "$F/script.txt"
node .claude/skills/verify-nova/verify-nova.mjs run "$F/script.txt" --run v2-flows --env "PATH=<world bin>;<python>;<system folders>;<git's folder>"
```

Check in the shots (light and dark): the cockpit is Round 18's (the mark on its lines, three filled pills, the box,
three starters, no foot line); the Project menu hangs under its pill with the default folder, then Open a folder and
Clone a repository; after Open a folder the sidebar is By project with a `notes` section; the clone card refuses an
empty address in words; after Clone the sidebar has `notes` and `atlas`, and the pill reads `atlas` with New worktree.

Check in `store.json`: the last thread's `project` is the clone's folder. Check on disk: `code/atlas/README.md`.

`scripts/v2-workspace.txt` runs these journeys with no setup by hand: a script that names `$FIXTURE` gets the folders,
the bare repository (carrying the fake gh's `.fake-gh/` rows) and `code/` made in the run's temp, the fake `gh` and
git on the app's `PATH`, and git holding a clone 3 s so the Cloning step is drawn (CI's `v2-journeys` runs it).
`store.json` carries each thread's `worktree` and `worktree_repo`.
