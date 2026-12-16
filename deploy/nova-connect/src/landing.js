// GET /: the page a person lands on after Deploy to Cloudflare. One button hands this Worker's address to the app as
// sequence://connect/<host>, so nothing is copied or typed. Self-contained: no script, font or image from elsewhere.
const escape = (s) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

export function landing(url) {
  const host = escape(url.host);
  const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light dark">
<title>Nova Connect</title>
<style>
  body { margin: 0; min-height: 100vh; display: grid; place-items: center; font: 15px/1.5 system-ui, sans-serif;
    background: Canvas; color: CanvasText; }
  main { max-width: 26rem; padding: 2rem; text-align: center; }
  h1 { font-size: 1.25rem; font-weight: 600; margin: 0 0 0.25rem; }
  p { margin: 0 0 1.5rem; opacity: 0.7; overflow-wrap: anywhere; }
  .open { display: inline-block; padding: 0.625rem 1.25rem; border-radius: 0.5rem; text-decoration: none;
    font-weight: 600; background: CanvasText; color: Canvas; }
  .copy { display: block; margin: 1.25rem auto 0; padding: 0; border: 0; background: none; color: inherit;
    font: inherit; font-size: 0.8125rem; opacity: 0.6; cursor: pointer; text-decoration: underline; }
</style>
</head>
<body>
<main>
  <h1>Your Nova Connect is ready</h1>
  <p id="host">${host}</p>
  <a class="open" href="sequence://connect/${host}">Open in Nova</a>
  <button class="copy" type="button" id="copy">Copy address</button>
</main>
<script>
  document.getElementById("copy").onclick = async (e) => {
    try {
      await navigator.clipboard.writeText("https://" + document.getElementById("host").textContent);
      e.target.textContent = "Copied";
    } catch {}
  };
</script>
</body>
</html>
`;
  return new Response(html, {
    headers: {
      "content-type": "text/html; charset=utf-8",
      "referrer-policy": "no-referrer",
      "cache-control": "no-store",
      "x-content-type-options": "nosniff",
      "content-security-policy":
        "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
    },
  });
}
