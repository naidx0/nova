// nova-bench (scripts/bench/nova.mjs): the percentile rule, the regression check, and the CLI's exit code against a
// planted baseline, so `--check` can fail.
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { BUDGETS, busy, ledgerRow, overBudget, pct, regressions } from "./bench/nova.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

test("pct is nearest rank and ignores non-numbers", () => {
  assert.equal(pct([5, 1, 3, 2, 4], 50), 3);
  assert.equal(pct([1, 2, 3, 4], 50), 2);
  assert.equal(pct([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 95), 10);
  assert.equal(pct([NaN, 7], 50), 7);
  assert.equal(pct([], 50), null);
});

test("regressions flag only what is worse beyond tolerance", () => {
  const base = {
    metrics: {
      t: { value: 100, unit: "ms" },
      b: { value: 1000, unit: "bytes" },
      c: { value: 1, unit: "calls" },
      k: { value: 2000, unit: "kbps", higher: true },
      gone: { value: 5, unit: "ms" },
      env: { value: 100, unit: "tokens", info: true },
    },
  };
  const ok = { metrics: { t: { value: 131 }, b: { value: 1050 }, c: { value: 1 }, k: { value: 1500 }, env: { value: 900 } } };
  assert.deepEqual(regressions(base, ok), []);
  const bad = { metrics: { t: { value: 133 }, b: { value: 1051 }, c: { value: 2 }, k: { value: 1399 } } };
  assert.deepEqual(regressions(base, bad).map((r) => r.metric).sort(), ["b", "c", "k", "t"]);
  // On a busy machine only bytes, tokens and calls are judged.
  assert.deepEqual(regressions(base, bad, false).map((r) => r.metric).sort(), ["b", "c"]);
  assert.equal(busy(9.6, 10), true);
  assert.equal(busy(4, 10), false);
  // Faster or smaller is never a regression; a missing value is not compared.
  assert.deepEqual(regressions(base, { metrics: { t: { value: 1 }, b: { value: 1 }, gone: { value: null } } }), []);
});

test("--check exits 1 on a planted worse baseline and 0 on its own run", () => {
  // `size` only reads file bytes, so any file stands in for seqd and nothing is started.
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "nova-bench-test-"));
  const env = { ...process.env, SEQUENCE_DATA: path.join(dir, "data") };
  const cli = (...a) =>
    spawnSync(process.execPath, [path.join(ROOT, "scripts", "bench", "nova.mjs"), "--only", "size", "--seqd", process.execPath, "--out", dir, ...a], { encoding: "utf8", env, windowsHide: true });
  try {
    const base = path.join(dir, "base.json");
    fs.writeFileSync(base, JSON.stringify({ metrics: { "seqd.kept": { value: 1, unit: "ms" }, "size.stale": { value: 1, unit: "bytes" } } }));
    assert.equal(cli("--write-baseline", base).status, 0);
    const merged = JSON.parse(fs.readFileSync(base, "utf8")).metrics;
    assert.ok(merged["seqd.kept"], "a section that did not run keeps its baseline");
    assert.ok(!merged["size.stale"] && merged["size.seqd"], "the section that ran replaces its metrics");
    assert.equal(cli("--check", base).status, 0);
    const j = JSON.parse(fs.readFileSync(base, "utf8"));
    j.metrics["size.seqd"].value = Math.floor(j.metrics["size.seqd"].value / 2);
    fs.writeFileSync(base, JSON.stringify(j));
    const r = cli("--check", base);
    assert.equal(r.status, 1);
    assert.match(r.stdout, /size\.seqd/);
    const ledger = path.join(dir, "ledger.jsonl");
    assert.equal(cli("--append-ledger", ledger).status, 0);
    const lines = fs.readFileSync(ledger, "utf8").trim().split("\n").map((l) => JSON.parse(l));
    assert.equal(lines.length, 1);
    assert.equal(lines[0].v, 3);
    assert.equal(lines[0].exe_kind, "native-gpui-release");
    assert.equal(typeof lines[0].seqd_bytes, "number");
    const row = ledgerRow({
      at: "2026-11-21T00:00:00.000Z",
      commit: "abc1234",
      host: "darwin arm64",
      cores: 10,
      metrics: {
        "size.app": { value: 17000000, unit: "bytes" },
        "app.first_frame.cold": { value: 580, unit: "ms" },
        "app.first_frame.median": { value: 112, unit: "ms" },
        "app.chat_open_2000.median": { value: 130, unit: "ms" },
        "app.idle_rss.median": { value: 101.9, unit: "mb" },
        "app.idle_cpu": { value: 0, unit: "pct" },
        "app.sidebar_frame.p50": { value: 0.4, unit: "ms" },
      },
    }, { branch: "main" });
    assert.equal(row.chat_rows, 2000);
    assert.equal(row.chat_open_ms, 130);
    assert.equal(row.sidebar_frame_p50_ms, 0.4);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("overBudget fails idle CPU, wakeups and RSS over their ceilings and passes what is under", () => {
  const at = (k, d) => ({ value: BUDGETS[k].max + d, unit: BUDGETS[k].unit });
  const keys = ["app.idle_cpu", "app.shown_wakeups", "app.hidden_cpu", "app.hidden_wakeups", "app.idle_rss.median"];
  // Control: each one just over its ceiling is named, nothing else.
  const over = Object.fromEntries(keys.map((k) => [k, at(k, 0.01)]));
  assert.deepEqual(overBudget({ metrics: over }).map((b) => b.metric).sort(), [...keys].sort());
  // At or under the ceiling passes; a metric that did not run is not judged.
  const ok = Object.fromEntries(keys.map((k) => [k, at(k, 0)]));
  assert.deepEqual(overBudget({ metrics: ok }), []);
  assert.deepEqual(overBudget({ metrics: {} }), []);
  assert.deepEqual(overBudget({ metrics: { "app.idle_cpu": { value: null, unit: "pct" } } }), []);
});
