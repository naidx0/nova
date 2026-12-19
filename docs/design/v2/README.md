# Nova v2 design

Interactive studies for Nova v2. `round-18.html` is the locked desktop reference. It is one self-contained page (fonts, icons and script inlined); open it in a browser. Study lists the feedback and
what changed, App is the clickable app, Kit has the rules. `brand-book.html` is the specimen library, synced to round 18 and
framing it live; the brand book to read and share is `docs/brand/v2/book/index.html`. `review-index.html` links both.

How it is built, from `docs/design/v2`:

- `python src/build18.py` writes `round-18.html` from `src/base17.html` (round 17 exactly as verified, frozen so round
  17 and its build chain could be deleted) plus `src/app18.js`, `src/app18.css` and the real product logos in
  `src/brand_logos18.json` (simple-icons, CC0).
- `python src/build_brand.py` writes `brand-book.html` and the mark's files from `src/brand-book.src.html` and
  `brand/orbital-aperture.svg`. The book's specimens (spheres, Pilot silhouettes, the Ultracode fill) run the app's own code, cut from `src/app18.js`.
- `node src/itest18.cjs` drives both pages in Playwright, dark and light; `node src/shoot18.cjs` and
  `node src/shoot_brand.cjs` shoot them into `.audit/r18shots/`. Set `PW=<playwright package>` if `playwright` does not
  resolve.

The desktop implementation lives in `desktop/`. The rules live in
`.claude/skills/nova-design/SKILL.md` and `PHILOSOPHY.md`; `GUIDE.md` is the older round 9 to 12 guide, kept for its
reasoning.
