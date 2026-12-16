// A QR code for one short link: byte mode, versions 1 to 10, error correction level M (a code with up to 15% of it
// unreadable still reads), drawn as one SVG path. No dependencies, and the same text always draws the same code.
// ISO/IEC 18004, following Project Nayuki's QR Code generator (MIT).

/** Error correction codewords per block and blocks, level M, versions 1 to 10. */
const ECC = [10, 16, 26, 18, 24, 16, 18, 22, 22, 26];
const BLOCKS = [1, 1, 1, 2, 2, 4, 4, 4, 5, 5];
const MASKS: ((x: number, y: number) => boolean)[] = [
  (x, y) => (x + y) % 2 === 0,
  (_, y) => y % 2 === 0,
  (x) => x % 3 === 0,
  (x, y) => (x + y) % 3 === 0,
  (x, y) => (Math.floor(x / 3) + Math.floor(y / 2)) % 2 === 0,
  (x, y) => ((x * y) % 2) + ((x * y) % 3) === 0,
  (x, y) => (((x * y) % 2) + ((x * y) % 3)) % 2 === 0,
  (x, y) => (((x + y) % 2) + ((x * y) % 3)) % 2 === 0,
];

export type Qr = { version: number; size: number; mask: number; dark: boolean[][] };

/** Modules a version has for data and error correction, after every function pattern. */
function rawModules(v: number) {
  let n = (16 * v + 128) * v + 64;
  if (v >= 2) {
    const a = Math.floor(v / 7) + 2;
    n -= (25 * a - 10) * a - 55;
    if (v >= 7) n -= 36;
  }
  return n;
}

const dataCodewords = (v: number) => (rawModules(v) >> 3) - ECC[v - 1] * BLOCKS[v - 1];

/** Product in GF(2^8) over x^8 + x^4 + x^3 + x^2 + 1. */
function mul(x: number, y: number) {
  let z = 0;
  for (let i = 7; i >= 0; i--) {
    z = (z << 1) ^ ((z >>> 7) * 0x11d);
    z ^= ((y >>> i) & 1) * x;
  }
  return z;
}

/** The Reed-Solomon generator polynomial of `degree`, highest power first (its leading 1 left out). */
function divisor(degree: number) {
  const r = new Array<number>(degree).fill(0);
  r[degree - 1] = 1;
  let root = 1;
  for (let i = 0; i < degree; i++) {
    for (let j = 0; j < degree; j++) {
      r[j] = mul(r[j], root);
      if (j + 1 < degree) r[j] ^= r[j + 1];
    }
    root = mul(root, 2);
  }
  return r;
}

function remainder(data: number[], div: number[]) {
  const r = div.map(() => 0);
  for (const b of data) {
    const f = b ^ r.shift()!;
    r.push(0);
    div.forEach((c, i) => (r[i] ^= mul(c, f)));
  }
  return r;
}

/** The final codeword sequence: the text's bits padded to the version, split into blocks, each with its error
 *  correction, interleaved. */
function codewords(bytes: Uint8Array, v: number) {
  const cap = dataCodewords(v) * 8;
  const bits: number[] = [];
  const put = (value: number, length: number) => {
    for (let i = length - 1; i >= 0; i--) bits.push((value >>> i) & 1);
  };
  put(4, 4);
  put(bytes.length, v < 10 ? 8 : 16);
  bytes.forEach((b) => put(b, 8));
  put(0, Math.min(4, cap - bits.length));
  put(0, (8 - (bits.length % 8)) % 8);
  for (let pad = 0xec; bits.length < cap; pad ^= 0xec ^ 0x11) put(pad, 8);
  const data: number[] = [];
  for (let i = 0; i < bits.length; i += 8) data.push(bits.slice(i, i + 8).reduce((a, b) => (a << 1) | b, 0));
  const blocks = BLOCKS[v - 1];
  const ecLen = ECC[v - 1];
  const raw = rawModules(v) >> 3;
  const short = blocks - (raw % blocks);
  const shortLen = Math.floor(raw / blocks);
  const div = divisor(ecLen);
  const all: number[][] = [];
  for (let i = 0, k = 0; i < blocks; i++) {
    const dat = data.slice(k, k + shortLen - ecLen + (i < short ? 0 : 1));
    k += dat.length;
    const ec = remainder(dat, div);
    if (i < short) dat.push(0);
    all.push(dat.concat(ec));
  }
  const out: number[] = [];
  for (let i = 0; i < all[0].length; i++)
    all.forEach((b, j) => {
      if (i !== shortLen - ecLen || j >= short) out.push(b[i]);
    });
  return out;
}

function alignment(v: number) {
  if (v === 1) return [];
  const n = Math.floor(v / 7) + 2;
  const step = Math.ceil((v * 4 + 4) / (n * 2 - 2)) * 2;
  const out = [6];
  for (let p = v * 4 + 10; out.length < n; p -= step) out.splice(1, 0, p);
  return out;
}

/** 15 format bits for level M and `mask`: BCH(15, 5), then XORed with 101010000010010. */
export function formatBits(mask: number) {
  let rem = mask;
  for (let i = 0; i < 10; i++) rem = (rem << 1) ^ ((rem >>> 9) * 0x537);
  return ((mask << 10) | rem) ^ 0x5412;
}

/** Finder patterns in a run history: a light run, then dark, light, dark three times as long, light, dark. */
function finderLike(h: number[]) {
  const n = h[1];
  const core = n > 0 && h[2] === n && h[3] === n * 3 && h[4] === n && h[5] === n;
  return (core && h[0] >= n * 4 && h[6] >= n ? 1 : 0) + (core && h[6] >= n * 4 && h[0] >= n ? 1 : 0);
}

/** The standard's mask penalty: long runs, 2 by 2 blocks, finder look-alikes and the dark-light balance. */
function penalty(dark: boolean[][]) {
  const size = dark.length;
  let score = 0;
  const add = (run: number, h: number[]) => {
    h.pop();
    h.unshift(h[0] === 0 ? run + size : run);
  };
  for (const at of [(i: number, j: number) => dark[i][j], (i: number, j: number) => dark[j][i]]) {
    for (let i = 0; i < size; i++) {
      let color = false;
      let run = 0;
      const h = [0, 0, 0, 0, 0, 0, 0];
      for (let j = 0; j < size; j++) {
        if (at(i, j) === color) {
          run++;
          if (run === 5) score += 3;
          else if (run > 5) score++;
        } else {
          add(run, h);
          if (!color) score += finderLike(h) * 40;
          color = at(i, j);
          run = 1;
        }
      }
      if (color) {
        add(run, h);
        run = 0;
      }
      add(run + size, h);
      score += finderLike(h) * 40;
    }
  }
  let count = 0;
  for (let y = 0; y < size; y++)
    for (let x = 0; x < size; x++) {
      if (dark[y][x]) count++;
      const c = dark[y][x];
      if (x < size - 1 && y < size - 1 && c === dark[y][x + 1] && c === dark[y + 1][x] && c === dark[y + 1][x + 1])
        score += 3;
    }
  const total = size * size;
  return score + (Math.ceil(Math.abs(count * 20 - total * 10) / total) - 1) * 10;
}

/** The QR code of `text` at the smallest version that holds it, with the mask the standard's penalty prefers (or
 *  `forceMask`). */
export function encode(text: string, forceMask?: number): Qr {
  const bytes = new TextEncoder().encode(text);
  let v = 1;
  while (v <= 10 && dataCodewords(v) * 8 < 4 + (v < 10 ? 8 : 16) + bytes.length * 8) v++;
  if (v > 10) throw new RangeError("Too long for a QR code");
  const size = v * 4 + 17;
  const grid = () => Array.from({ length: size }, () => new Array<boolean>(size).fill(false));
  const dark = grid();
  const fixed = grid();
  const set = (x: number, y: number, on: boolean) => {
    dark[y][x] = on;
    fixed[y][x] = true;
  };
  const format = (mask: number) => {
    const bits = formatBits(mask);
    const bit = (i: number) => ((bits >>> i) & 1) === 1;
    for (let i = 0; i <= 5; i++) set(8, i, bit(i));
    set(8, 7, bit(6));
    set(8, 8, bit(7));
    set(7, 8, bit(8));
    for (let i = 9; i < 15; i++) set(14 - i, 8, bit(i));
    for (let i = 0; i < 8; i++) set(size - 1 - i, 8, bit(i));
    for (let i = 8; i < 15; i++) set(8, size - 15 + i, bit(i));
    set(8, size - 8, true);
  };
  for (let i = 0; i < size; i++) {
    set(6, i, i % 2 === 0);
    set(i, 6, i % 2 === 0);
  }
  for (const [cx, cy] of [[3, 3], [size - 4, 3], [3, size - 4]])
    for (let dy = -4; dy <= 4; dy++)
      for (let dx = -4; dx <= 4; dx++) {
        const d = Math.max(Math.abs(dx), Math.abs(dy));
        const [x, y] = [cx + dx, cy + dy];
        if (x >= 0 && x < size && y >= 0 && y < size) set(x, y, d !== 2 && d !== 4);
      }
  const pos = alignment(v);
  const last = pos.length - 1;
  pos.forEach((ax, i) =>
    pos.forEach((ay, j) => {
      if ((i === 0 && j === 0) || (i === 0 && j === last) || (i === last && j === 0)) return;
      for (let dy = -2; dy <= 2; dy++)
        for (let dx = -2; dx <= 2; dx++) set(ax + dx, ay + dy, Math.max(Math.abs(dx), Math.abs(dy)) !== 1);
    }),
  );
  format(0);
  if (v >= 7) {
    let rem = v;
    for (let i = 0; i < 12; i++) rem = (rem << 1) ^ ((rem >>> 11) * 0x1f25);
    const bits = (v << 12) | rem;
    for (let i = 0; i < 18; i++) {
      const on = ((bits >>> i) & 1) === 1;
      const [a, b] = [size - 11 + (i % 3), Math.floor(i / 3)];
      set(a, b, on);
      set(b, a, on);
    }
  }
  const words = codewords(bytes, v);
  let i = 0;
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    for (let n = 0; n < size; n++)
      for (let j = 0; j < 2; j++) {
        const x = right - j;
        const y = ((right + 1) & 2) === 0 ? size - 1 - n : n;
        if (!fixed[y][x] && i < words.length * 8) {
          dark[y][x] = ((words[i >>> 3] >>> (7 - (i & 7))) & 1) === 1;
          i++;
        }
      }
  }
  const apply = (mask: number) => {
    for (let y = 0; y < size; y++)
      for (let x = 0; x < size; x++) if (!fixed[y][x] && MASKS[mask](x, y)) dark[y][x] = !dark[y][x];
  };
  let mask = forceMask ?? 0;
  if (forceMask === undefined) {
    let best = Infinity;
    for (let m = 0; m < 8; m++) {
      apply(m);
      format(m);
      const score = penalty(dark);
      if (score < best) [best, mask] = [score, m];
      apply(m);
    }
  }
  apply(mask);
  format(mask);
  return { version: v, size, mask, dark };
}

/** `text`'s code as one SVG path in a square of `size` modules, the four-module quiet zone included: a light tile
 *  behind it and the path in the dark colour. */
export function qrPath(text: string) {
  const { dark, size } = encode(text);
  let path = "";
  dark.forEach((row, y) => {
    for (let x = 0; x < size; ) {
      if (!row[x]) {
        x++;
        continue;
      }
      let end = x;
      while (end < size && row[end]) end++;
      path += `M${x + 4} ${y + 4}h${end - x}v1h${x - end}z`;
      x = end;
    }
  });
  return { size: size + 8, path };
}
