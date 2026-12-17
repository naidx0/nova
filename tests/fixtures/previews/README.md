# File previews fixture

One small file of each type the desktop's file previews open, for the engine's type checks
(`crates/core/src/envapi/thread/tests.rs`) and the real-app proof (`desktop/test/previews.mjs`).

| File | What it holds |
|---|---|
| `photo.png`, `photo.webp`, `photo.avif` | a 96 by 64 picture with a transparent corner |
| `photo.jpg`, `photo.bmp`, `icon.ico`, `anim.gif` | the same picture without transparency, an icon and four frames |
| `drawing.svg` | a drawing with a `<script>` and a far `<image>` in it: neither may run or load |
| `report.pdf` | two pages, written by hand |
| `clip.mp4`, `clip.mov`, `clip.webm` | one second of ffmpeg's `testsrc2`, H.264 and VP9 |
| `tone.mp3`, `tone.wav`, `tone.ogg`, `tone.m4a` | 0.6 s of a 440 Hz tone |
| `cities.csv`, `cities.tsv` | a header and five rows; the CSV quotes a comma, a quote and a line break |
| `package.json`, `events.jsonl` | an object to fold, and four events one a line |
| `analysis.ipynb` | Markdown, code, a stream, a result, a picture, HTML with a script in it, and an error |
| `bundle.zip` | a file no preview opens |

Made with Pillow 12 and ffmpeg's `lavfi` sources; every file is a few kilobytes.
