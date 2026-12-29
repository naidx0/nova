// What xterm.js, the terminal of VS Code, makes of the same bytes. `tests/judge.rs` compares.
//   npm install @xterm/headless@6.0.0      in a folder of its own, then
//   NODE=<that folder>/node_modules node judge.mjs cases.txt > expected.txt
//   ... node judge.mjs --storm <seed> <count> <file>      cases by chance
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
const { Terminal } = createRequire(path.join(process.env.NODE, 'x'))('@xterm/headless');

const names = [['isBold', 'b'], ['isDim', 'd'], ['isItalic', 'i'], ['isUnderline', 'u'], ['isInverse', 'r'], ['isInvisible', 'h'], ['isStrikethrough', 's']];
const color = (cell, side) => cell[`is${side}Default`]() ? '-' : cell[`is${side}RGB`]() ? '#' + cell[`get${side}Color`]().toString(16).padStart(6, '0') : String(cell[`get${side}Color`]());

/** Every row: its letters, then what does not look plain. Then the cursor. */
function dump(term, all) {
  const buffer = term.buffer.active;
  const out = [];
  for (let y = all ? 0 : buffer.baseY; y < buffer.baseY + term.rows; y++) {
    const line = buffer.getLine(y);
    let text = '', runs = [], blank = 0;
    for (let x = 0; x < term.cols; x++) {
      const cell = line.getCell(x);
      if (cell.getWidth() === 0) continue;
      const letter = cell.getChars() || ' ';
      const flags = names.filter(([is]) => cell[is]()).map(([, name]) => name).join('');
      let look = `${flags || '-'},${color(cell, 'Fg')},${color(cell, 'Bg')}`;
      if (letter === ' ') {
        // Of a blank one sees only the ground and lines.
        const ground = flags.includes('r') ? color(cell, 'Fg') + 'r' : color(cell, 'Bg');
        look = `${/[us]/.test(flags) ? flags.replace(/[^us]/g, '') : '-'},-,${ground}`;
      }
      text += letter;
      const plain = look === '-,-,-';
      if (letter !== ' ' || !plain) blank = text.length;
      const last = runs.at(-1);
      if (last && last.look === look && last.to === x) last.to = x + cell.getWidth();
      else if (!plain) runs.push({ look, from: x, to: x + cell.getWidth() });
    }
    out.push(text.slice(0, blank) + (runs.length ? '\t' + runs.map(r => `${r.from}-${r.to}:${r.look}`).join(' ') : ''));
  }
  while (out.length && out.at(-1) === '') out.pop();
  return [...out, `@${Math.min(buffer.cursorX, term.cols - 1)},${buffer.cursorY}`];
}

async function judge(cols, rows, bytes, all) {
  const term = new Terminal({ cols, rows, scrollback: 5000, allowProposedApi: true });
  // It falls over a few sequences itself.
  const fell = await new Promise(done => {
    process.once('uncaughtException', () => done(true));
    term.write(bytes, () => done(false));
  });
  process.removeAllListeners('uncaughtException');
  if (fell) return ['fell over'];
  const out = dump(term, all);
  term.dispose();
  return out;
}

const plain = words => Buffer.concat(words.split(/(\\(?:x[0-9a-f]{2}|.))/).map(part => {
  if (part[0] !== '\\') return Buffer.from(part);
  return part[1] === 'x' ? Buffer.from(part.slice(2), 'hex') : Buffer.from({ e: '\x1b', n: '\n', r: '\r', t: '\t', b: '\b' }[part[1]] ?? part[1]);
}));

function* storm(seed, count) {
  const next = below => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; seed >>>= 0; return seed % below; };
  const n = () => next(12), one = (...all) => all[next(all.length)];
  // Without what terminals do not agree on: half of a wide letter, a cursor brought back that nobody saved.
  const words = ['a', 'bc ', 'word', 'é', 'ñ', '─┼', '    ', 'long line that wraps', '0123456789'];
  const piece = () => one(
    () => one(...words), () => one(...words), () => one(...words), () => one(...words),
    () => one('\\n', '\\r\\n', '\\r\\n', '\\r', '\\t', '\\b'),
    () => `\\e[${next(9)};${next(26)}H`,
    () => `\\e[${n()}${one('A', 'B', 'C', 'D', 'E', 'F', 'G', 'd', '`', 'a', 'e')}`,
    () => `\\e[${next(3)}J`, () => `\\e[${next(3)}K`,
    () => `\\e[${n()}${one('L', 'M', '@', 'P', 'X', 'S', 'T')}`,
    () => { const top = 1 + next(5); return `\\e[${top};${top + 1 + next(4)}r`; },
    () => '\\e[r', () => one('\\eD', '\\eM', '\\eE'), () => `\\e7\\e[${1 + next(8)};${1 + next(20)}H${one(...words)}\\e8`,
    () => `\\e[${one(0, 1, 2, 3, 4, 7, 8, 9, 22, 23, 24, 27, 28, 29, 31, 42, 39, 49, 95, 103, '38;5;200', '48;5;17', '38;2;1;2;3', '48;2;200;100;50')}m`,
    () => `\\e[?${one('6h', '6l', '7l', '7h', '7h', '7h')}`,
    () => `\\e[4${one('h', 'l', 'l')}`, () => one('\\eH', '\\e[g', '\\e[I', '\\e[Z'),
    () => one('\\e(0lqqk\\e(B', 'z\\e[2b', `\\e[?1049h${one(...words)}\\r\\n${one(...words)}\\e[?1049l`),
  )();
  for (let i = 0; i < count; i++) yield [`storm-${i}*`, 24, 8, Array.from({ length: 4 + next(40) }, piece).join('')];
}

const args = process.argv.slice(2);
if (args[0] === '--storm') {
  const [, seed, count, file] = args;
  const cases = [...storm(Number(seed), Number(count))];
  fs.writeFileSync(file, cases.map(([name, cols, rows, words]) => `${name} ${cols}x${rows} ${words}\n`).join(''));
  args[0] = file;
}
for (const line of fs.readFileSync(args[0], 'utf8').split('\n')) {
  const parts = /^(\S+) (\d+)x(\d+) (.*)$/.exec(line);
  if (!parts) continue;
  const [, name, cols, rows, words] = parts;
  const file = words.startsWith('file:') && path.join(path.dirname(args[0]), words.slice(5));
  const out = await judge(Number(cols), Number(rows), file ? fs.readFileSync(file) : plain(words), !name.endsWith('*'));
  console.log(`= ${name}\n${out.join('\n')}`);
}
