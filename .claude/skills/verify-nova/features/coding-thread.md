# Coding thread

Use the coding shot and the submit cases in `desktop/test/first_frame.test.tsx`. Open an existing thread while its detail is pending. Submit once, release the delay, and count bridge sends. Expect one message in that thread. Repeat with a draft edit, navigation, archive, Escape, or disconnection during the delay. Expect zero stale sends. Two deliberate submissions with identical text must remain possible.

Check that the final reply occurs once and that the composer is usable after Stop. Include the bridge and provider logs to distinguish an extra launch from a duplicated display row.
