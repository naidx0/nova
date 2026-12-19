# Requests and approvals

Inspect the question scene in `desktop/test/capture.mjs`. Check the requested input, answer once, verify the waiting state clears and the original run resumes. Test cancellation separately. A question asking for text is distinct from permission to run a tool.

For a provider approval, run the affected provider, core and shell tests. Exercise Allow, denial, Stop, provider exit, disconnect and a late answer. Verify one resolution, no stale card, no blocked sibling and no new launch after cancellation. For a device question also follow [Pilots](pilots.md).
