// The fixture project's one script: each package.json script and .nova/actions.json command runs a part of it, so the
// Actions menu shows a dev server that keeps running, tests that pass, a lint that fails and a project's own command.
// No dependency, no network, nothing written outside its own folder.
const task = process.argv[2];
const green = (s) => "\x1b[32m" + s + "\x1b[39m";
const red = (s) => "\x1b[31m" + s + "\x1b[39m";
const say = (lines, then) => lines.forEach((line, i) => setTimeout(() => console.log(line), 120 * i)) || setTimeout(then, 120 * lines.length);
if (task === "serve") {
  say(["  VITE ready in 312 ms", "", "  Local:   http://localhost:4173/", "  press h + enter to show help"], () => setInterval(() => {}, 1000));
} else if (task === "test") {
  say([" RUN  tasks.test.js", green(" PASS ") + " navigation keeps the section first", green(" PASS ") + " empty sections fall back to Studio", "", " Tests  2 passed (2)"], () => process.exit(0));
} else if (task === "lint") {
  say(["tasks.js", "  12:7  " + red("error") + "  'unused' is assigned a value but never used  no-unused-vars", "", red("1 problem (1 error, 0 warnings)")], () => process.exit(1));
} else if (task === "build") {
  say(["building for production...", "dist/index.html  0.41 kB", green("built in 0.31s")], () => process.exit(0));
} else if (task === "seed" || task === "prepare") {
  say([task === "seed" ? "Seeding 3 sample rows" : "Preparing the worktree", "done"], () => process.exit(0));
} else {
  console.error("unknown task " + task);
  process.exit(2);
}
