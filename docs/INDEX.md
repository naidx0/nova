# Docs index

The code and its tests are the source of truth. These docs explain it; when one disagrees with the code, the code wins
and the doc gets fixed.

## Start here

| File | What it is |
|---|---|
| [README.md](../README.md) | what Nova is, install, build from source |
| [INSTALL.md](INSTALL.md) | install, update, start over and uninstall, for people using Nova |
| [CONTRIBUTING.md](../CONTRIBUTING.md) | how a change gets made, gated and merged |
| [AGENTS.md](../AGENTS.md) | the repo map, commands and hard rules for you and your coding agent |
| [RUN.md](../RUN.md) | build and run on macOS, Windows and Linux |
| [MISSION.md](MISSION.md), [PRODUCT.md](PRODUCT.md) | the goal, who Nova is for, the scope edge |

## The system

| File | What it is |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | layout, event protocol, approvals, data model |
| [ARCH-permissions-and-memory.md](ARCH-permissions-and-memory.md) | Ask / Auto / Skip and memory scoping, with known gaps |
| [CORE-API.md](CORE-API.md) | the JSON contract between core, `seqd` and the app; compiled into core tests |
| [redesign/SHELL-API.md](redesign/SHELL-API.md) | what a front end calls; a seq-shell test checks it against the code |
| [CODEMAP.md](CODEMAP.md) | where each crate, module and script lives; generated (`node scripts/codemap.mjs --update`) |
| [PEER-BLOB-STORE.md](PEER-BLOB-STORE.md), [self-host-iroh-relay.md](self-host-iroh-relay.md) | peer storage, and running your own relay |
| [TRACE.md](TRACE.md) | the proof and trace model |
| [AUTHORING.md](AUTHORING.md) | writing plugins and skills |
| [UI-RULES.md](UI-RULES.md) | rules for anything that draws a pixel |
| [brand/concepts/good-company/BRAND.md](brand/concepts/good-company/BRAND.md), [tokens.json](brand/concepts/good-company/tokens.json) | the brand: type, colour, spacing, icons |
| [SIGNING.md](SIGNING.md) | the state of build signing |
| [formal/README.md](formal/README.md) | model checks of three state machines |
| [release-notes/](release-notes/) | what each release changed |

Naming: the product calls an agent a Pilot. Older names still work for one release (`crates/core/src/legacy.rs`).
