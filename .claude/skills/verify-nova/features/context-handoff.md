# Context handoff

Switch the model within an existing conversation. Use the picker and the send assertions in `desktop/test/ui.test.tsx`. Verify that choosing the model is enough and a second confirmation does not appear. Check the model and thread in the outgoing request, then the next reply. A picker screenshot cannot prove the new provider received context.

For a computer handoff, follow the separate handoff contract in `desktop/test/pages_v2.test.tsx`. Check both the peer key and the original thread identifier. Verify the destination before sending another prompt.
