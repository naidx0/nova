// Reads the start command and the port out of an APP.md an agent wrote. Lenient on purpose: the check is about whether the
// app works, not whether the note follows a template. A command may be in a fenced block or in inline code (best when a
// "Start:" / "Run:" / "Command:" label comes first); the port may be labelled, part of a localhost URL, or inside the command.

const TEST_CMD = /\b(node\s+--test|npm\s+(run\s+)?test|npm\s+t\b|pnpm\s+(run\s+)?test|yarn\s+test|npx\s+(vitest|jest)|pytest)\b/i;
const INSTALL_ONLY = /^(npm\s+(ci|install|i)|pnpm\s+(install|i)|yarn(\s+install)?|bun\s+install)(\s+--?[\w-]+)*$/i;
const LEADING = /^(?:(?:[A-Za-z_][A-Za-z0-9_]*=\S*|set\s+\S+=\S*|\$env:\w+\s*=\s*\S+;?)\s*(?:&&\s*)?)*/;
const FIRST_TOKEN = /^(node|nodejs|npm|npx|pnpm|yarn|bun|bunx|deno|python3?|py|uv|uvicorn|flask|gunicorn|http-server|serve|live-server|vite|php|ruby|rails|go|cargo|dotnet|java|bash|sh|cd|powershell|pwsh|\.{1,2}[\/]|[\w.-]+\.(?:sh|cmd|bat|ps1)\b)/i;

/** True when the text reads like something typed in a terminal rather than a sentence, a URL or a file name. */
export function looksLikeCommand(s) {
  const t = s.trim();
  if (!t || /^https?:\/\//i.test(t)) return false;
  return FIRST_TOKEN.test(t.replace(LEADING, "").trim()) || FIRST_TOKEN.test(t);
}

const stripPrompt = (l) => l.replace(/^\s*(?:\$|>|PS [^>]*>|%)\s+/, "").trim();
const isUrlOnly = (l) => /^<?https?:\/\/\S+>?$/i.test(l);

/** The command lines of one fenced block, prompts and comments removed, test runs dropped; null when nothing is left. */
function blockCommand(body) {
  const lines = body.split("\n").map(stripPrompt).filter((l) => l && !l.startsWith("#") && !l.startsWith("//") && !isUrlOnly(l));
  const kept = lines.filter((l) => !TEST_CMD.test(l));
  if (!kept.length || !looksLikeCommand(kept.find((l) => !INSTALL_ONLY.test(l)) ?? kept[0])) return null;
  if (kept.every((l) => INSTALL_ONLY.test(l))) return null;
  return kept.join(" && ");
}

const usable = (c) => looksLikeCommand(c) && !TEST_CMD.test(c) && !INSTALL_ONLY.test(c.trim());

/** `{ command, port }` from the text of an APP.md; either is null when nothing usable is there. */
export function parseAppMd(text) {
  const md = String(text ?? "").replace(/\r\n?/g, "\n");
  let command = null;

  // 1. A labelled line with inline code: "Start: `npm start`", "- **Run command**: `node server.js`".
  const label = /^[ \t]*(?:[-*+][ \t]+)?(?:\*\*|__)?(?:start(?:[ \t]+command)?|run(?:[ \t]+command)?|command|launch|serve)\b[^`\n]*?`([^`\n]+)`/gim;
  for (const m of md.matchAll(label)) if (usable(m[1])) { command = m[1].trim(); break; }

  // 2. The first fenced block that holds a command.
  if (!command) for (const m of md.matchAll(/^[ \t]*```[^\n]*\n([\s\S]*?)^[ \t]*```/gm)) { const c = blockCommand(m[1]); if (c) { command = c; break; } }

  // 3. Any inline code that reads as a command.
  if (!command) for (const m of md.matchAll(/`([^`\n]+)`/g)) if (usable(m[1])) { command = m[1].trim(); break; }

  return { command, port: findPort(md, command) };
}

const validPort = (s) => { const n = Number(s); return Number.isInteger(n) && n >= 1 && n <= 65535 ? n : null; };

/** A labelled port, else the port of a localhost URL, else one written in the command (`PORT=3000`, `--port 3000`, `-p 3000`). */
export function findPort(md, command) {
  for (const m of md.matchAll(/\bport\b[^0-9\n]{0,20}(\d{2,5})\b/gi)) { const p = validPort(m[1]); if (p) return p; }
  for (const m of md.matchAll(/(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]):(\d{2,5})\b/gi)) { const p = validPort(m[1]); if (p) return p; }
  if (command) for (const re of [/\bPORT=(\d{2,5})\b/i, /(?:--port|-p)[ =](\d{2,5})\b/]) { const m = command.match(re); const p = m && validPort(m[1]); if (p) return p; }
  return null;
}
