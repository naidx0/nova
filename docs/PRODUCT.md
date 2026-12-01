# Product: who Nova is for, and what makes it work

This is the product contract. `docs/MISSION.md` says what Nova is; this file says who it serves and what the platform must hold for them. Status never lives here.

## One sentence

Nova is one free, open-source workspace. Teams, solo operators and solo builders work in it with people and AI Pilots, in one simple workflow, across all their devices, with no paid server and no account.

## Surfaces

The four surfaces are Channel, Coding thread, Pilot chat, and People DMs/group chats.

## The platform is the product

What sets Nova apart is the layer under the surfaces. Every row must work for one person on two devices and for a team of hundreds, free.

| Layer | End state | Where it lives |
|---|---|---|
| Device to device | link your own computers with a code; chats, memory and settings follow you; one device can act for another | `seq-peer` devices, `seq-sync` op log |
| Builds and files across devices | a build, artifact or file made on one device can be saved, opened and run from any of your devices or by a teammate who was given it, checked by hash | `seq-peer` blob store (PEER-BLOB-STORE.md) |
| Team workspace | workspaces, roles (Viewer, Member, Admin), invites by link or code, a team relay or an always-on member host the team owns | `core/src/workspaces.rs`, `members.rs`, `seq-relay` |
| Team brain | person, workspace, project, chat and Pilot memory, plus one company corpus with citations and grants, the same answer on every device | `memlayers.rs`, `memembed.rs`, corpus (#1409) |
| Teammates on your stuff | a teammate can message your Pilot or run a prompt on your machine or project, under your approval rules and the workspace policy, and every such run is attributed and receipted | approval hub, member host, run receipt |
| Integrations | connectors, your own subscription connectors, plugins and skills: install, scope per tool, upgrade, roll back, admin allow list | `connectors.rs`, `seq-mcp/src/plugins.rs`, `skills.rs` |
| Agents | every CLI and ACP agent the person is signed into, updated to latest | `seq-providers`, `seq-clis` |
| Permissions | Ask, Auto or Skip per person; computer use always asks; admin policies set ceilings per workspace | `core/src/approval.rs` |
| Metrics | a receipt per run; per workspace: spend per member and Pilot, runs, completion, approvals held | `receipt.rs`, `seq-usage` |
| Free and open | no paid Nova server or account; the code is editable and extendable by anyone | the repo |

## Metrics

A workspace's Metrics read shows spend per member and per Pilot, runs, completion and approvals held over a window. `core/src/workspace_metrics.rs` owns the contract; a run receipt and `seq-usage` supply the underlying records.

## Scope edge (out)

A paid Nova server or account, a hosted marketplace, token resale or reading vendor credentials, team billing, matching any competitor's pixels, separate views or modes per customer. The relay and the always-on host belong to the person or the team; deploying one is the owner's yes.
