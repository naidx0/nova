# Side threads

Check the thread header count and disclosure in `desktop/test/ui.test.tsx`. Select one child from a parent with two. Verify the follow-up targets that child's thread ID and current model. During a run check the steering action. After completion check the follow-up action. Return to the parent and verify neither its draft nor the other child's messages changed.

The component tests cover the controls. Require a bridge trace for delivery and an isolated capture for panel layout.
