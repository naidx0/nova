---
name: design-review
description: Review a screen or component for layout, spacing, type, colour, states and accessibility before it ships. Use when asked to review UI, a design, a screenshot or a front-end change.
---

# Design review

1. Look at the real thing: build it and take screenshots in light and dark at the window sizes people use. A diff alone is not a review.
2. Alignment and spacing: icons centred with their labels, equal padding inside every pill and button, one icon size per context, everything on the spacing grid.
3. Type: one scale, readable sizes, numbers in tabular figures, no text that overflows, clips or wraps where it should not.
4. Every state: empty, loading, error, very long text, a narrow window, keyboard focus, reduced motion.
5. Contrast meets WCAG AA in both themes, and every control has an accessible name.
6. Report each finding with where it is, what is wrong and the smallest fix. Lead with what blocks shipping.
