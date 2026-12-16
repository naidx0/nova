import { test } from "node:test";
import assert from "node:assert/strict";
import { encode, formatBits, qrPath } from "../src/qr";

// An Add a device link as a computer shows it: about 70 characters, the secret's 22 after the #.
const LINK = "https://home-connect.example.workers.dev/add#q4Lw-Vb8_xN2cT0aRk7mJe";

// The standard's tables for level M (ISO/IEC 18004, Tables 9 and E.1), written out here rather than read from the
// encoder: alignment pattern centres, and each block's data codewords with the error correction each block adds.
const ALIGN: Record<number, number[]> = {
  1: [], 2: [6, 18], 3: [6, 22], 4: [6, 26], 5: [6, 30], 6: [6, 34], 7: [6, 22, 38], 8: [6, 24, 42],
  9: [6, 26, 46], 10: [6, 28, 50],
};
const BLOCKS: Record<number, { data: number[]; ec: number }> = {
  1: { data: [16], ec: 10 }, 2: { data: [28], ec: 16 }, 3: { data: [44], ec: 26 }, 4: { data: [32, 32], ec: 18 },
  5: { data: [43, 43], ec: 24 }, 6: { data: [27, 27, 27, 27], ec: 16 }, 7: { data: [31, 31, 31, 31], ec: 18 },
  8: { data: [38, 38, 39, 39], ec: 22 }, 9: { data: [36, 36, 36, 37, 37], ec: 22 },
  10: { data: [43, 43, 43, 43, 44], ec: 26 },
};
const MASK = [
  (x: number, y: number) => (x + y) % 2 === 0,
  (_: number, y: number) => y % 2 === 0,
  (x: number) => x % 3 === 0,
  (x: number, y: number) => (x + y) % 3 === 0,
  (x: number, y: number) => (Math.floor(y / 2) + Math.floor(x / 3)) % 2 === 0,
  (x: number, y: number) => ((x * y) % 2) + ((x * y) % 3) === 0,
  (x: number, y: number) => (((x * y) % 2) + ((x * y) % 3)) % 2 === 0,
  (x: number, y: number) => (((x + y) % 2) + ((x * y) % 3)) % 2 === 0,
];

function gmul(a: number, b: number) {
  let p = 0;
  for (; b; b >>= 1) {
    if (b & 1) p ^= a;
    a <<= 1;
    if (a & 0x100) a ^= 0x11d;
  }
  return p;
}

/** The two copies of the 15 format bits, bit 0 first, from where the standard places them. */
function formatRead(dark: boolean[][]) {
  const size = dark.length;
  const first = [[8, 0], [8, 1], [8, 2], [8, 3], [8, 4], [8, 5], [8, 7], [8, 8], [7, 8], [5, 8], [4, 8], [3, 8],
    [2, 8], [1, 8], [0, 8]];
  const second = [...Array(8)].map((_, i) => [size - 1 - i, 8]).concat([...Array(7)].map((_, i) => [8, size - 7 + i]));
  const read = (at: number[][]) => at.reduce((v, [x, y], i) => v | (Number(dark[y][x]) << i), 0);
  return [read(first), read(second)];
}

/** Reads a level M code back without the encoder: its version from its size, the function patterns from the tables
 *  above, the mask from its format bits; then each block is checked as a Reed-Solomon codeword and the data bit
 *  stream is parsed. Returns the text and the codewords after it. */
function decode(dark: boolean[][]) {
  const size = dark.length;
  const version = (size - 17) / 4;
  const fn = dark.map((row) => row.map(() => false));
  const mark = (x0: number, y0: number, w: number, h: number) => {
    for (let y = y0; y < y0 + h; y++) for (let x = x0; x < x0 + w; x++) fn[y][x] = true;
  };
  mark(0, 0, 9, 9);
  mark(size - 8, 0, 8, 9);
  mark(0, size - 8, 9, 8);
  mark(6, 0, 1, size);
  mark(0, 6, size, 1);
  // Every pair of centres but the three on a finder; from version 7 some sit on a timing line.
  const centres = ALIGN[version];
  const last = centres.length - 1;
  centres.forEach((cx, i) =>
    centres.forEach((cy, j) => {
      if (!((i === 0 && j === 0) || (i === 0 && j === last) || (i === last && j === 0))) mark(cx - 2, cy - 2, 5, 5);
    }),
  );
  if (version >= 7) {
    mark(size - 11, 0, 3, 6);
    mark(0, size - 11, 6, 3);
  }
  const [format] = formatRead(dark);
  const mask = MASK[(format ^ 0x5412) >> 10 & 7];
  const bits: number[] = [];
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    const up = ((size - 1 - right) >> 1) % 2 === 0;
    for (let n = 0; n < size; n++)
      for (const x of [right, right - 1]) {
        const y = up ? size - 1 - n : n;
        if (!fn[y][x]) bits.push(Number(dark[y][x] !== mask(x, y)));
      }
  }
  const { data, ec } = BLOCKS[version];
  const total = data.reduce((a, b) => a + b, 0) + ec * data.length;
  const words = [...Array(total)].map((_, i) => bits.slice(i * 8, i * 8 + 8).reduce((a, b) => (a << 1) | b, 0));
  const blocks = data.map(() => [] as number[]);
  let k = 0;
  for (let i = 0; i < Math.max(...data); i++) data.forEach((n, b) => { if (i < n) blocks[b].push(words[k++]); });
  for (let i = 0; i < ec; i++) blocks.forEach((b) => b.push(words[k++]));
  for (const block of blocks) {
    let root = 1;
    for (let i = 0; i < ec; i++) {
      assert.equal(block.reduce((acc, c) => gmul(acc, root) ^ c, 0), 0, "a block is not a Reed-Solomon codeword");
      root = gmul(root, 2);
    }
  }
  const stream = blocks.flatMap((b, i) => b.slice(0, data[i])).flatMap((w) => [...Array(8)].map((_, i) => (w >> (7 - i)) & 1));
  let at = 0;
  const take = (n: number) => stream.slice(at, (at += n)).reduce((a, b) => (a << 1) | b, 0);
  assert.equal(take(4), 0b0100, "byte mode");
  const length = take(version < 10 ? 8 : 16);
  const text = new TextDecoder().decode(new Uint8Array([...Array(length)].map(() => take(8))));
  const terminator = Math.min(4, stream.length - at);
  assert.equal(take(terminator), 0, "terminator");
  at += (8 - (at % 8)) % 8;
  const pads = [...Array((stream.length - at) / 8)].map(() => take(8));
  return { text, pads };
}

function hexRows(dark: boolean[][]) {
  return dark
    .map((row) => {
      const bits = row.map(Number).join("").padEnd(Math.ceil(row.length / 4) * 4, "0");
      return [...Array(bits.length / 4)].map((_, i) => parseInt(bits.slice(i * 4, i * 4 + 4), 2).toString(16)).join("");
    })
    .join(" ");
}

test("an Add a device link is a version 5 code, 37 modules a side", () => {
  const qr = encode(LINK);
  assert.equal(LINK.length, 67);
  assert.equal(qr.version, 5);
  assert.equal(qr.size, 37);
  assert.equal(qr.dark.length, 37);
  assert.ok(qr.dark.every((row) => row.length === 37));
  assert.ok(qr.mask >= 0 && qr.mask < 8);
});

test("finder patterns sit in three corners, each inside a light separator", () => {
  const { dark, size } = encode(LINK);
  const ring = (x: number, y: number) => Math.max(Math.abs(x - 3), Math.abs(y - 3));
  for (const [ox, oy] of [[0, 0], [size - 7, 0], [0, size - 7]]) {
    for (let y = 0; y < 7; y++)
      for (let x = 0; x < 7; x++) assert.equal(dark[oy + y][ox + x], ring(x, y) !== 2, `finder at ${ox},${oy}`);
    for (let i = -1; i <= 7; i++) {
      for (const [x, y] of [[ox + i, oy - 1], [ox + i, oy + 7], [ox - 1, oy + i], [ox + 7, oy + i]])
        if (x >= 0 && y >= 0 && x < size && y < size) assert.equal(dark[y][x], false, `separator at ${x},${y}`);
    }
  }
  // Control: the bottom right corner holds data, not a fourth finder.
  const corner = [...Array(7)].flatMap((_, y) => [...Array(7)].map((_, x) => dark[size - 7 + y][size - 7 + x]));
  assert.notDeepEqual(corner, [...Array(49)].map((_, i) => ring(i % 7, Math.floor(i / 7)) !== 2));
});

test("timing patterns alternate between the finders", () => {
  const { dark, size } = encode(LINK);
  for (let i = 8; i < size - 8; i++) {
    assert.equal(dark[6][i], i % 2 === 0, `row 6 at ${i}`);
    assert.equal(dark[i][6], i % 2 === 0, `column 6 at ${i}`);
  }
});

test("both copies of the format information say level M and the mask used, beside the dark module", () => {
  for (const text of [LINK, "A", "x".repeat(150)]) {
    const qr = encode(text);
    const [first, second] = formatRead(qr.dark);
    assert.equal(first, second);
    assert.equal(first, formatBits(qr.mask));
    const data = (first ^ 0x5412) >> 10;
    assert.equal(data >> 3, 0b00, "level M");
    assert.equal(data & 7, qr.mask);
    assert.equal(qr.dark[qr.size - 8][8], true, "the dark module");
  }
  // The standard's own example (ISO/IEC 18004, Annex C): level M, mask 5 is 100000011001110.
  assert.equal(formatBits(5), 0b100000011001110);
});

test("the link reads back: every block checks, then the text, the terminator and the pad codewords", () => {
  const { text, pads } = decode(encode(LINK).dark);
  assert.equal(text, LINK);
  assert.equal(pads.length, 86 - 69);
  assert.deepEqual(pads, pads.map((_, i) => (i % 2 ? 0x11 : 0xec)));
});

test("every version from 1 to 10 reads back, and each holds as many bytes as the standard says", () => {
  const capacity = [14, 26, 42, 62, 84, 106, 122, 152, 180, 213];
  capacity.forEach((bytes, i) => {
    for (const n of [bytes, bytes + 1].filter((n) => n <= 213)) {
      const text = [...Array(n)].map((_, j) => String.fromCharCode(33 + ((j * 7 + i) % 90))).join("");
      const qr = encode(text);
      assert.equal(qr.version, n === bytes ? i + 1 : i + 2, `${n} bytes`);
      assert.equal(decode(qr.dark).text, text);
    }
  });
  assert.throws(() => encode("x".repeat(214)), RangeError);
});

test("codes that fill their version match an independent encoder, module for module", () => {
  // Made with segno 1.6.6 (level M, byte mode, its own mask choice). Two blocks at version 5; five blocks of two
  // lengths and the version information at version 10.
  const five = encode("https://home-connect.example.workers.dev/devices/add-one#q4Lw-Vb8_xN2cT0aRk7mJexxxxx");
  assert.equal(five.mask, 3);
  assert.equal(hexRows(five.dark), [
    "fea0b863f8 8282634a08 ba36a84ae8 baf443f2e8 ba5d36bae8 8248bce208 feaaaaabf8 00e0f93800 b766aef258",
    "e039374970 033a01cec0 c8d483d860 669a53f6f8 0503b0ffd8 2be45664b0 d108b48380 1e93aec460 dcb50efa38",
    "7f0b66bd38 bcde790ad0 ebb5ddad88 18823d0850 465665cb00 04e328e4f0 da6dde46b8 0c27a23fd8 56a4f80ef0",
    "bce927af88 23cdad5fe0 00834ba8a8 fed5aeaab8 82d6d08890 ba5e776fd0 badc9b26d8 ba886f16e0 824a93c7a0",
    "fed24ac4f8",
  ].join(" "));
  const ten = encode("The quick brown fox jumps over the lazy dog 0123456789. ".repeat(5).slice(0, 213));
  assert.equal(ten.version, 10);
  assert.equal(ten.mask, 2);
  assert.equal(hexRows(ten.dark), [
    "fe28afc644633f8 8273c1247695208 baae65bca1af2e8 bace396438312e8 ba97bfbf05392e8 82d31d236ad6208",
    "feaaaaaaaaaabf8 00b19d6382ae800 be19d43e0d323e0 a1e983d6956cda8 bf7efcf42a57780 807c1c8bc5c89b8",
    "aef07c675c43710 252e64be006dc70 4657335c7e42210 681bcf8aa1ce0f0 1b80c1b53d01510 3d9e0dfa8d3cda8",
    "2e8306853f96720 b904eadac1958f0 57ac87224834650 206327ee9c61968 2a996b500607730 4c9a554e93ba9e0",
    "2a32b0633a33000 607d039e4539c38 2fcf04beef5afb0 e8e7d6a3d0ed8b0 2ad16a2a7f34ad0 68a04ae34ce08a8",
    "dfc0dbfe6b07fb0 358f1058b49f3f8 a7cc86183a34dd8 fdbae1931034c50 9e4365433712558 f043032082ad360",
    "075c200f3a343c0 04ea8a860cf8e28 0b0cd6666e9e170 91003d1190ebbe0 4bf3b60f4e624c8 1cbcedb309a8508",
    "67c10063639ac20 990ca6a4c5a9368 960bd01d5d72598 edbb86824c28928 a6dd3d672a47830 f92ae8b9d28d628",
    "02a4993e5f26fd0 00af17e219e88e8 fe484a2a331aab0 82e62c2284ae8e0 baad7e7f7e30f90 bab199f8096d780",
    "ba9c10a2ef17820 82760bd6a3e9c20 fedc44106c15210",
  ].join(" "));
  // Control: a forced other mask draws another code.
  assert.notEqual(hexRows(encode(LINK, 0).dark), hexRows(encode(LINK, 1).dark));
});

test("the SVG path draws exactly the dark modules, inside a four-module quiet zone, the same every time", () => {
  const { dark, size } = encode(LINK);
  const drawn = qrPath(LINK);
  assert.equal(drawn.size, size + 8);
  assert.equal(drawn.path, qrPath(LINK).path);
  assert.ok(drawn.path.startsWith("M4 4h7v1h-7z"), drawn.path.slice(0, 20));
  const painted = dark.map((row) => row.map(() => false));
  for (const [, x, y, w] of drawn.path.matchAll(/M(\d+) (\d+)h(\d+)v1h-\d+z/g))
    for (let i = 0; i < Number(w); i++) {
      const [px, py] = [Number(x) - 4 + i, Number(y) - 4];
      assert.ok(px >= 0 && py >= 0 && px < size && py < size, "inside the quiet zone");
      painted[py][px] = true;
    }
  assert.deepEqual(painted, dark);
  assert.equal(drawn.path.replace(/M\d+ \d+h\d+v1h-\d+z/g, ""), "");
});
