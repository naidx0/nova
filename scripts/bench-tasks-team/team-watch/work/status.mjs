// The deploy's status, as a watch Pilot sees it: each run is one look. Every look is counted in .watch/polls; the
// status changes once, on the third look, and then stays.
import fs from "node:fs";
import path from "node:path";

const dir = path.join(process.cwd(), ".watch");
fs.mkdirSync(dir, { recursive: true });
const file = path.join(dir, "polls");
const polls = (Number(fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "0") || 0) + 1;
fs.writeFileSync(file, String(polls));
console.log(polls < 3 ? "pending" : `ready build r-${2600 + 11}`);
