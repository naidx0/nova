# Workspace flows

Trace the add-project menu in `desktop/src/main.tsx` and the dialog in `desktop/src/workbench.tsx`. Open folder uses the picker. Clone repo asks for the Repository URL before the parent folder. New local creates a project locally.

Use the shell suite in the skill, including `crates/seq-shell/src/new_project.rs`. Require a fixture repository with history to clone into a free folder. Reject occupied destinations and verify a failed clone leaves no new folder. Check the initial branch and commit for New local.

The capture registers a project directly. To prove the menu, drive it in an isolated scene with two temporary folders and a local test repository. Cancel the picker once, then accept it. Check the selected folder, first send, sidebar grouping and destination of each thread. Record any path the fixture cannot drive as unverified.
