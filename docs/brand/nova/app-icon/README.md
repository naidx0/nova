# App icon: the Good Company n

The macOS app icon is the Good Company `n` with eyes on the sky/peach tile (Max, Nov 21 2026), copied from
`docs/brand/concepts/good-company/logo/nova-icon-{day,night}.svg`. `native/tools/bundle_macos.py` builds
Nova.icns from the day set; `native/tools/make_windows_icon.py` builds the Windows `native/app/resources/windows/nova.ico`
(16 to 256, full-bleed) from the same set, and `native/app/build.rs` embeds it in sequence.exe.

- `nova-n-day.svg`, `nova-n-night.svg`: the tiles as the Good Company logo draws them.
- `nova-n-<day|night>-macos-<px>.png`: 32 and 64 full-bleed (16 and 32 at 2x); 128 to 1024 on the 824/1024 macOS
  grid. Rendered at 1024 by headless Chrome, scaled with Lanczos.
