# site-nova (compat folder)

Nothing a visitor reads lives here any more. The site is `../site` (see its README); this folder is what
the hosted build still expects to find.

- `build.mjs`: the compat shim from #387. The hosted Pages build's stored command still runs it; it
  refreshes `public/install.sh` and `public/install.ps1` from the repository root and exits.
- `public/install.sh`, `public/install.ps1`: the installer stubs (each prints the real one-line installer served with the Nova releases on naidx0/nova).
  Nothing here may offer a download until a native build actually ships.
- `public/_headers`, `public/_redirects`: the same files as `../site/public` (a test keeps them equal).
- `public/favicon.*`, `public/apple-touch-icon.png`, `public/sequence-mark*.svg`: mark files the native
  guards pin byte for byte (`native/kit/tests/shared_mark.rs`). No page links to them.
- `tests/build-config.test.mjs`: the static deploy wiring.

`../site/scripts/merge-nova.mjs` copies `public/` into `../site/dist` after the Vite build, never over a
file the landing built. The pages that used to live here (`factory`, `threads`, `pointcast`, `install`,
`join`) are gone: the first three redirect to the front page, and `/install` and `/join` are built by
`../site`. Do not add Pages Functions or `.html` 200 rewrites (pretty URLs would loop).
