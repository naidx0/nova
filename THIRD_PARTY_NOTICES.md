# Third-party notices

This project includes code derived from third-party sources. Their licenses
are reproduced here as required.

## open-bot-avatar

The Pilot bot marks (`native/kit/src/marks/bot_marks.rs`,
`native/kit/src/marks/bot_motion.rs`) port the mascot silhouettes and the
mood-pose motion of [open-bot-avatar](https://github.com/DominikScholz/open-bot-avatar)
by Dominik Scholz, licensed under the MIT License. The source bodies also live
in `assets/marks/bodies/` (license: `assets/marks/bodies/LICENSE`). The body
Pilots' states port its marks, eyes and ribbons (`native/kit/src/marks/body.rs`,
`native/kit/src/marks/ribbons.rs`), and its avatar design prompt
(`skills/generate-avatar/references/system-prompt.md`) is kept verbatim as
`assets/marks/bodies/design-prompt.md` for Describe your own Pilot.

```text
MIT License

Copyright (c) 2026 Dominik Scholz

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Pointcast

Computer use on macOS (`crates/seq-shell/src/computer/mac.rs`) adapts Pointcast's macOS Accessibility
backend (`src-tauri/src/computer/macos.rs`: the AX tree, AXPress and AXValue), its enigo input
(`computer/input.rs`) and its element at a point (`element.rs`), licensed under the MIT License.

```text
MIT License

Copyright (c) 2026 Pointcast contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Site typefaces

The site (`site/public/fonts`) serves three typefaces, each under the SIL Open Font License 1.1:
Funnel Display (The Funnel Project Authors), Inter Tight (The Inter Project Authors) and Geist Mono
(The Geist Project Authors). The copyright notices and the full licence ship beside the files in
`site/public/fonts/LICENSES.txt`.

## Hugeicons

The site's icons (`site/src/brand/icons.gen.ts`) are path data from
[@hugeicons/core-free-icons](https://www.npmjs.com/package/@hugeicons/core-free-icons) 4.4.0, the
free stroke-rounded set, under the names `docs/brand/concepts/good-company/icons.json` allows.

```text
MIT License

Copyright (c) 2025 Hugeicons

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Other companies' logos on the site

The marks of the tools Nova works with (`site/public/logos`) are single-colour drawings taken from two
icon sets: [simple-icons](https://github.com/simple-icons/simple-icons) (CC0-1.0) and
[@lobehub/icons-static-svg](https://www.npmjs.com/package/@lobehub/icons-static-svg) 1.103.0 (MIT, as its
package states). One mark in neither set, Granola's, is taken from Granola's own site.
`site/public/logos/README.md` names the source of each file. The marks themselves are
trademarks of their owners and are shown only to say what Nova works with.

## hk

`.config/hk/Config.pkl` is the configuration schema of [hk](https://github.com/jdx/hk) 2.13.0 by jdx, unchanged, licensed
under the MIT License. It is vendored so the git hooks (`hk.pkl`) work without fetching it from the network.
