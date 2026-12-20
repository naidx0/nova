# New thread

Start the capture in an isolated profile. Inspect new, mentions, models, picker and permissions in `desktop/test/capture.mjs`. Check the selected provider, project and permission mode before the first send. Read the first user turn and verify there is only one new conversation in the selected project.

For first run, use `makeWorld` with `firstRun: true` and no seeded accounts or projects. Check that an empty
history scan leaves `first_run.done` false until Add provider or Skip. Open Add without importing a project.
On a second fresh profile, skip, reload and add two fake providers through Settings. Check both themes.

For cold-start regressions, hold detail loading and check the send counts in `desktop/test/first_frame.test.tsx`. A preconfigured fake project does not cover choosing a folder on a fresh install.
