# Docs index

The code and its tests are the source of truth. These docs explain it. When one disagrees with the code, the code wins
and the doc gets fixed.

## Using Nova

| File | What it is |
|---|---|
| [README.md](../README.md) | What Nova is, install, build from source |
| [INSTALL.md](INSTALL.md) | Install, update, start over and uninstall |
| [USING.md](USING.md) | How to use Nova, screen by screen |
| [TEAM-FILE.md](TEAM-FILE.md) | What a team file holds, what it never holds, and what import refuses |
| [release-notes/](release-notes/) | What each release changed |

## Contributing

| File | What it is |
|---|---|
| [CONTRIBUTING.md](../CONTRIBUTING.md) | How a change is made, checked and merged |
| [AGENTS.md](../AGENTS.md) | The repo map, commands and hard rules, for you and your coding agent |
| [CODE_OF_CONDUCT.md](../CODE_OF_CONDUCT.md) | How we treat each other |
| [SECURITY.md](../SECURITY.md) | How to report a vulnerability privately |
| [SIGNING.md](SIGNING.md) | What a release signs, what it does not, and the release key |
| [pre-review skill](../.claude/skills/pre-review/SKILL.md) | The checklist a builder runs on its own diff before every push: the bugs reviews kept finding |
| [verify-nova skill](../.claude/skills/verify-nova/SKILL.md) | Drive the real app from a throwaway profile and keep the proof |
| [bench/PERF-REPORT.md](bench/PERF-REPORT.md) | One command for the app's size, speed, memory and lines of code, before and after a change |

Reference for contributors, checked by tests: [CORE-API.md](CORE-API.md) (the JSON contract between the core, `seqd` and
the app), [CODEMAP.md](CODEMAP.md) (one line per crate, module and script) and [design/TOKENS.md](design/TOKENS.md)
(every design token: its name, its value and what it is for).

Naming: the product calls an agent a Pilot. Older names still work for one release (`crates/core/src/legacy.rs`).
