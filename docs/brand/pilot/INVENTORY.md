# Sequence identity replacement inventory

First-party Sequence identity only. Feature icons, vendor logos, pilot-family kit marks, and the four-square agent mascot are out of scope except where a reachable surface was still using them as the product mark.

## Replaced in this PR

| Surface | Was | Now |
|---|---|---|
| Tauri dock/taskbar/installer | Diagonal Fade disc (`scripts/make-icon.py`) | Pilot DEFAULT tile: `app/src-tauri/icons/{32x32,128x128,icon.png,icon.ico,icon.icns}` |
| Native `SequenceNova.app` icon | Pillow frames from Diagonal Fade on 824/1024 | Pilot macOS PNGs via `native/tools/bundle_macos.py` |
| Solid sidebar / empty chat | Four-square mascot idle | `<Pilot>` optical 16 / 32, DEFAULT (navbar stays DEFAULT per package) |
| Solid live thinking row | Four-square `Spin` on `WorkingRow` (`items.tsx`, live app only) | `<Pilot px={16} face="thinking">` |
| Solid live ChatStatus | Text only | Pilot THINKING or SEARCHING from `pilotFace()`; words stay Thinking/Working/Waiting/Paused |
| `site` header, hero, footer, compare, download plate | Elbow BrandMark (Decision 26/28) | Pilot mark / tile through `BrandMark` and `sequence-app-icon.svg` |
| `site` favicon / apple-touch / PWA | Diagonal Fade / elbow SVG | `platform/web/*` |
| `site-nova` header and favicon | Diagonal Fade currentColor | Pilot mark + on-dark `picture` |
| `site/src/nova` Sequence wordmark | `nova-mark.svg` inverted in dark | `NovaMark` optical 16, on-dark file, no invert |

## Thinking / searching runtime (not a prop-only API)

| Face | Solid (this UI) | Native GPUI |
|---|---|---|
| DEFAULT | Sidebar `<Mark px={16} still />`, empty `<Mark px={32} />`, site/nav/dock | Bundle icon only. No Sequence product glyph in GPUI chrome. |
| THINKING | `WorkingRow` (`Item.k === "live"`, live app). `ChatStatus` when `pilotFace` is thinking (`chatStatusState` live / prompt with nothing after it). | Family `live_mark(*m, MarkState::Thinking)` from `pilots_status` / `PilotState::Thinking`. |
| SEARCHING | `ChatStatus` when `pilotFace` is searching: last running step icon `search`/`file`/`globe` (core `Store::work_state` kinds search\|read\|web). Not Ctrl+K chat search. Status word stays "Working". | Family `live_mark(*m, MarkState::Searching)` from `PilotState::Searching`. |

`ChatStatusState` is unchanged (no Searching copy, no new turn machine). `pilotFace` only reads the same items `chatStatusState` already walks.

## Kept on purpose (reachability)

### Four-square mascot / `Spin` / wait

Intentional **agent activity** mark (work/wait/error/idle, teammate heads), not Sequence product identity. Reachable in the live app and kit scenes:

| Path | Role | Why not Pilot |
|---|---|---|
| `app/ui/src/ui.tsx` `Spin` | Kit scenes 01–27: `KIT_MARK` four-square spinner (pixel-parity with kit PNGs). Live: `Mascot state="work"`. Send-busy, `St s="run"` thread-running, buttons. | Generic busy/spinner, not the product logo. Pilot has no work/wait/error faces. |
| `app/ui/src/items.tsx` kit `k === "live"` row | Scene liveline (`<Spin px={14} />`) | Kit screenshot parity. Live thinking is `WorkingRow` (replaced). |
| `app/ui/src/items.tsx` step / group / pill / checklist `Spin` | Running tool rows | Tool activity; the tool icon returns when the step finishes. |
| `app/ui/src/items.tsx` `WaitHead` `Mascot state="wait"` | Waiting-for-you line | Pilot has no wait face. |
| `app/ui/src/screens/Group.tsx` `Mascot state="work"` / `Spin` | Per-member busy next to that agent's `LG` logo | Agent activity beside a vendor/agent mark. |
| `app/ui/src/canvas/TraceTab.tsx` work/error/idle | Trace writing / error / empty | Feature states, including error (Pilot has no angry/fail face). |
| `app/ui/src/mascot.tsx` `MascotSheet` | Scene 45 state table | Design check for the mascot, not product chrome. |
| `app/ui/src/mascot.tsx` + `mateavatar.tsx` | Teammate heads (head shapes) | People/AI teammates, not Sequence. |
| Flows / onboard / Control / Connectors / Voice / Workbench / widgets | Button and scan spinners | Feature busy, not identity. |

Dead as Sequence identity: none of the remaining four-square calls are an unreachable fixture of the old product logo. The old product logo path was `Mark()` / empty / sidebar, already Pilot.

### Native GPUI (active frontend: `sequence` / `SequenceNova.app`)

| Surface | What it draws | Why not Sequence Pilot A/B/C |
|---|---|---|
| App / dock / installer | Pilot DEFAULT `.icns` (this PR) | Product identity. Done. |
| Sidebar workspace switcher | `nova_kit::marks::workspace` tiles | Workspace identity (`MARKS.md`). |
| DM rows, DM header, thinking rows, empty DM hero | `live_mark` Researcher/Scout/Atlas/Iris (or generated `Mark::Pilot`) with `MarkState` Idle/Thinking/Searching/Working | Named pilots. Since #347 every Pilot mark draws the same face (the favicon's three slices with eyes); the stored spec now picks colour and motion phase. Searching is already live here from `pilots_status`. |
| `Mark::Logo` | removed in #347; `marks::workspace` covers workspace tiles | Workspace glyph catalogue, unused as Sequence product identity. |
| Gallery workspace named "Sequence" | Generated green workspace tile in `native/kit/src/marks/export.rs` | Sample workspace in the marks gallery, not the product mark. |

GPUI chrome has no leftover Diagonal Fade / elbow / four-square Sequence logo. Identity is the bundle icon; in-thread state is the shared Pilot face (#347).

### Other retained

| Surface | Why |
|---|---|
| `site/src/nova/Mark.tsx` family SVGs | Pilot characters in the marketing illustration |
| `og/sequence.png`, `og/benchmarks.png` | Product UI screenshots, not a mark |
| Stageshow `BrandMark`, kit spinners | Other products / chrome |
| `native/kit/assets/make_icons.py` | Family marks pipeline |

## Gaps (not in this repo or not shipped here)

- Mac Finder/Dock visual check of `.icns` (Pillow-only so far)
- iOS App Icon catalog / Android adaptive icon (no mobile app in this tree; square sources are in `platform/ios/`)
- Browser stores, GitHub org avatar, social accounts, other repos
- External download mirrors and shipped installers until this PR merges
- Website deploy (explicitly out of scope until merge)
- 24px and 48px optical assets: present, not wired, not owner-reviewed at those sizes
- Tray icon: Tauri uses the bundle icon; no separate tray asset in this app
- `icon.icns` copied for `scripts/package.mjs`; confirm on a Mac packager

## Search leftovers to ignore

`Diagonal Fade` / elbow geometry may still appear in historical reviews (`docs/reviews`, `docs/POLISH-PLAN.md`). Runtime icons and site public files must not.
