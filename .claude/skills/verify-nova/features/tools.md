# Workbench tools and connectors

Inspect browser, traces, files, terminal-find-pty, review and connectors in `desktop/test/capture.mjs`. Open and close each pane. Confirm the same conversation stays selected and keyboard focus returns. For Review compare the running, failed, offline and completed states. Preserve the first timeout and failure image if cleanup also fails.

Exercise the connector form with `desktop/test/connector_sheets.test.tsx` and a fake endpoint. Check cancel, invalid input and a successful save. Never authorize a real service during verification.
