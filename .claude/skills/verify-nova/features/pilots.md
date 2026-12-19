# Pilots

Inspect the pilots shots in `desktop/test/capture.mjs`. Follow the editor through creation, changing the provider and deletion. Verify the saved identity in the home response. Check live phase changes with `desktop/test/pilot_live.test.tsx`. A provider label alone cannot establish which computer ran a turn.

For machine placement run the Rust and Connect proof in the skill. In `crates/seq-shell/src/peers/devices.rs` check that a placed Pilot sends its turn to the linked computer and that an unlinked computer refuses delegation without running locally. Inspect the route against `crates/core/src/sandboxes.rs`. A permission restriction that the host cannot enforce must refuse the run.

Check both `a_question_that_cannot_be_shown_is_denied_at_once` and `an_answer_that_cannot_leave_keeps_its_question`. Verify that a lost link cannot turn a late answer into a new approval. To claim desktop remote approval support, demonstrate opening and answering a device question in the renderer and observing the owning run resume. A successful engine test alone leaves that UI path unverified.
