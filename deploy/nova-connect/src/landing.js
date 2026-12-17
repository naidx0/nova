// The Worker's two pages, each self-contained (no script, font or image from elsewhere) and never cached, framed or
// sniffed:
//   GET /     the page a person lands on after Deploy to Cloudflare. One button hands this Worker's address to the app
//             as sequence://connect/<host>, so nothing is copied or typed; the same button joins each other computer.
//   GET /add  where an Add a device link (https://<host>/add#<invite>) opens on the new computer. The invite rides in
//             the fragment, which a browser never sends: only the page's own script reads it, and hands it to the app
//             as sequence://connect/<host>#<invite>.
const escape = (s) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

const STYLE = `<style>
  body { margin: 0; min-height: 100vh; display: grid; place-items: center; font: 15px/1.5 system-ui, sans-serif;
    background: Canvas; color: CanvasText; }
  main { max-width: 26rem; padding: 2rem; text-align: center; }
  h1 { font-size: 1.25rem; font-weight: 600; margin: 0 0 0.25rem; }
  p { margin: 0 0 1.5rem; opacity: 0.7; overflow-wrap: anywhere; }
  .open { display: inline-block; padding: 0.625rem 1.25rem; border-radius: 0.5rem; text-decoration: none;
    font-weight: 600; background: CanvasText; color: Canvas; }
  .note { margin: 1.5rem 0 0; font-size: 0.8125rem; }
  .copy { display: block; margin: 1.25rem auto 0; padding: 0; border: 0; background: none; color: inherit;
    font: inherit; font-size: 0.8125rem; opacity: 0.6; cursor: pointer; text-decoration: underline; }
  [hidden] { display: none; }
</style>`;

function page(title, body, script) {
  const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light dark">
<title>${title}</title>
${STYLE}
</head>
<body>
<main>
${body}
</main>
<script>
${script}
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

export function landing(url) {
  const host = escape(url.host);
  return page(
    "Nova Connect",
    `  <h1>Your Nova Connect is ready</h1>
  <p id="host">${host}</p>
  <a class="open" href="sequence://connect/${host}">Open in Nova</a>
  <button class="copy" type="button" id="copy">Copy address</button>
  <p class="note">On your other computers, open this page and click Open in Nova there too.</p>`,
    `  document.getElementById("copy").onclick = async (e) => {
    try {
      await navigator.clipboard.writeText(location.origin);
      e.target.textContent = "Copied";
    } catch {}
  };`,
  );
}

// The invite's shape as the app accepts it (desktop/room_links.cjs): URL-safe base64, no padding. Until the script
// finds one, the page says the link is incomplete and offers nothing to open.
export const INVITE = /^[A-Za-z0-9_-]{16,64}$/;

export function addDevice(url) {
  const host = escape(url.host);
  return page(
    "Add a device to Nova",
    `  <h1>Add this device to Nova</h1>
  <p id="host">${host}</p>
  <div id="invite" hidden>
    <a class="open" id="open" href="#">Open in Nova</a>
    <button class="copy" type="button" id="copy">Copy link</button>
  </div>
  <p id="incomplete">This invite link is incomplete. Open Add a device in Nova to make a new one.</p>`,
    `  const token = location.hash.slice(1);
  if (${INVITE}.test(token)) {
    document.getElementById("open").href = "sequence://connect/" + location.host + "#" + token;
    document.getElementById("invite").hidden = false;
    document.getElementById("incomplete").hidden = true;
    document.getElementById("copy").onclick = async (e) => {
      try {
        await navigator.clipboard.writeText(location.origin + "/add#" + token);
        e.target.textContent = "Copied";
      } catch {}
    };
  }`,
  );
}
