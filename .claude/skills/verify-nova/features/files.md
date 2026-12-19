# Files and artifacts

Inspect files, chat-file-link, inline-files and artifact-chips in `desktop/test/capture.mjs`. Follow the fixture Markdown link into the Files pane and check its heading and contents. Open a preview, return to the transcript, and verify the original turn is intact.

Run `desktop/test/remote_thread.test.tsx` with the renderer checks. Confirm that pictures and artifacts come from the owning computer. With that computer offline, expect an explanation and no local read or write. Verify the target of a link separately from its displayed name.
