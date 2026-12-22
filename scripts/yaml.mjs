// A YAML file as data, read by PyYAML: on Windows the python on PATH has it, on macOS and Linux sh scripts/setup-dev.sh puts it
// in .venv-dev. For the tests that check the workflows.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";

const PY = "import sys, json, yaml\nprint(json.dumps(yaml.safe_load(open(sys.argv[1], encoding='utf-8')), default=str))";
export function load(file, python = process.platform === "win32" ? "python" : "python3") {
  const r = spawnSync(python, ["-I", "-c", PY, file], { encoding: "utf8", windowsHide: true });
  const fix = process.platform === "win32" ? "python -m pip install pyyaml" : "run sh scripts/setup-dev.sh, then . .venv-dev/bin/activate in this shell";
  assert.equal(r.status, 0, `${file} must parse as YAML, which needs PyYAML (${fix}): ${r.stderr}`);
  const doc = JSON.parse(r.stdout);
  if ("true" in doc && !("on" in doc)) { doc.on = doc.true; delete doc.true; } // YAML 1.1 reads the key `on` as true
  return doc;
}
