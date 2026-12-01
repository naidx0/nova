# slugify

Implement `slugify(text)` in `slug.js` and export it with `module.exports = { slugify }`.

- Lower-case ASCII letters and digits are kept.
- Upper-case letters are lower-cased.
- Every run of any other characters becomes one `-`.
- No leading or trailing `-`.
- An input with nothing to keep gives `""`.

Examples: `slugify("Hello, World!")` is `"hello-world"`, `slugify("  A  b  ")` is `"a-b"`, `slugify("---")` is `""`.
