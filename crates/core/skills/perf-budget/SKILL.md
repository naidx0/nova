---
name: perf-budget
description: Measure binary size, idle memory, startup, bundle size or responsiveness against repository budgets; report platform and build details.
---

# Performance budget

Adapted from `.agents/skills/performance-and-footprint/SKILL.md`.

Use the budgets and latest measurements in `AGENTS.md`; do not repeat values elsewhere where they can go stale. Use `node scripts/check-footprint.mjs` for the size gate after a release build. Use `scripts/measure-footprint.ps1` for full app measurements and `scripts/measure-relay.ps1` for peers. Report WebView2 child processes separately, with OS and build type. Linux or Xvfb figures do not stand in for Windows results.

For dependency changes, measure before and after, default heavy dependencies off and keep them behind a feature when possible. Record both numbers in the commit message and `AGENTS.md`. If a budget is exceeded, revert the change or move the work out of process. Do not change the release profile to improve a benchmark or report a measurement that was not made.
