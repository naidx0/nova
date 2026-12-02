<!-- Title: `type(scope): what changes, in plain words`, for example `fix(chat): tool groups stay put while a run streams`.
type is fix, feat, perf, test, ci, docs, refactor or chore; scope is the area (app, chat, files, sync, core, ci, ...).
Fill in every section. Problem and Cause are required for fix and perf. No attribution footer. scripts/pr-shape.mjs
checks the title and the sections. -->

## TL;DR

<!-- One or two sentences: what changes for the person using Nova. -->

## Problem

<!-- What the person saw: the report, the steps, the screen. -->

## Cause

<!-- The why you proved: the line, the state, the order of events. -->

## Change

<!-- What this does about it, one bullet per change. -->

## Scope

<!-- What it touches, and what it leaves alone on purpose. -->

## Before and after

<!-- Show the change, whichever fits:
- UI: screenshots before and after, the same screen at the same window size, light and dark. CI makes them: name
  what to shoot in a fenced block marked `shots`, outside this comment, one per line. A line is a scene id (what
  `sequence --scene` takes) or the path of a real-app script (a .txt of native/app/src/script.rs steps). CI renders
  each at the base and at your head and posts one comment with the tables. For example:

  ```shots
  101
  tests/fixtures/shots/home.txt
  ```
- Speed: the number before and after, how you measured it, on which machine.
- Behaviour: the steps, then what happened before and what happens now. -->

| Before | After |
| --- | --- |
|  |  |

## Verification

<!-- The test that failed before this change and passes after it. The commands you ran and their exit codes. What you
did not verify. -->
