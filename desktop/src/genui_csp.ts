// The policies around an inline visual's frame. No imports: vite.config.ts reads this file too, to put the frame
// script's hash in the page's policy at build time.
// The frame's own policy. Its one script is the reviewed renderer, allowed by hash; nothing loads from anywhere.
export const frameCsp = (hash: string) =>
  `default-src 'none'; script-src 'sha256-${hash}'; script-src-attr 'none'; style-src 'unsafe-inline'; ` +
  "img-src 'none'; font-src 'none'; connect-src 'none'; media-src 'none'; object-src 'none'; worker-src 'none'; " +
  "frame-src 'none'; base-uri 'none'; form-action 'none'";
// The page's policy gains the frame script's hash, nothing else. A srcdoc frame needs no frame source: every frame
// that loads a URL stays refused by default-src 'none'.
export const pageCsp = (csp: string, hash: string) => csp.replace("script-src 'self'", `script-src 'self' 'sha256-${hash}'`);
// One spelling of the script on both sides of the hash.
export const frameScript = (src: string) => {
  const text = src.replace(/\r\n?/g, "\n");
  if (/<\/script/i.test(text)) throw new Error("the frame script may not close its own tag");
  return text;
};
