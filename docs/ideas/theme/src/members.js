/* The class of a thing says which hand draws it, always the same for the same class. */
const CLASSES = {
  own:      { hand: 'silk',   name: 'Nova itself',   why: 'Large and seldom: the one place for the richest hand' },
  works:    { hand: 'stroke', name: 'What works',    why: 'A pull of a brush is something being done' },
  connects: { hand: 'lines',  name: 'What connects', why: 'Many lines that run from here to somewhere else' },
  quiet:    { hand: 'light',  name: 'What is kept',  why: 'Secret or silent: it shows that something is there, not what' },
}
/* A member is a row of numbers and four paints: deep, body, second, light. The words are in BUILD.md. */
const USUAL = { lie: 0, twist: 0, sway: .35, bend: .5, fold: .1, bands: 3, phase: 0, roll: .6, feather: .36, hairs: .24, light: 1, grain: .03, many: 96, from: -1.9, to: 2.1, dry: .5, long: 0 }
const MEMBERS = Object.fromEntries(Object.entries({
  start:     { of: 'own', seed: 5, turn: 46, bow: -.4, at: [.3, -.1], width: 1, lie: -30, twist: 1, fold: .16, bands: 4, from: -2.6, to: 3, dry: .6, long: .9, paints: ['#4d1160', '#d8702a', '#ffb26c', '#ffeeda'] },
  looks:     { of: 'own', seed: 7, turn: 24, bow: -.55, at: [.25, -.1], width: 1, lie: 100, twist: .9, fold: .14, from: -2.2, to: 2.2, paints: ['#5a1070', '#f04a9c', '#ffa254', '#ffe9b0'] },
  agents:    { of: 'works', seed: 5, turn: 222, bow: .42, at: [.35, 0], width: .62, from: -1.6, to: 1.35, dry: .35, paints: ['#4d1160', '#d8702a', '#ffb26c', '#ffeeda'] },
  skills:    { of: 'works', seed: 3, turn: 60, bow: .3, at: [.42, -.1], width: .55, from: -1.7, to: 1.35, dry: .4, paints: ['#4a1a30', '#b5821a', '#e9c466', '#fff0cf'] },
  routines:  { of: 'works', seed: 6, turn: -34, bow: .7, at: [.32, .05], width: .52, from: -1.5, to: 1.7, dry: .4, paints: ['#2f0c72', '#a03ad6', '#ff93d8', '#ffe0d6'] },
  files:     { of: 'works', seed: 2, turn: 158, bow: .28, at: [.35, -.2], width: .6, from: -1.7, to: 1.5, dry: .4, paints: ['#13206e', '#0e8794', '#7fe0cf', '#fff2c9'] },
  web:       { of: 'connects', seed: 1, turn: 34, bow: .25, at: [.25, -.15], width: .95, lie: 28, twist: .75, fold: .16, bands: 3.4, paints: ['#1c0f7a', '#4f35ea', '#c18cff', '#ffcdb0'] },
  computers: { of: 'connects', seed: 4, turn: 12, bow: .15, at: [.2, -.25], width: .85, lie: 80, twist: .75, fold: .18, bands: 3.6, phase: 2, paints: ['#23285c', '#6a7699', '#c2cbe2', '#ffffff'] },
  services:  { of: 'connects', seed: 9, turn: 40, bow: -.3, at: [.3, -.1], width: 1, lie: -30, twist: 1, fold: .16, bands: 4, paints: ['#43104f', '#b04a86', '#f2a0b4', '#ffe6da'] },
  letters:   { of: 'connects', seed: 8, turn: -28, bow: .3, at: [.2, -.2], width: .9, lie: 120, twist: 1, fold: .14, bands: 3.5, paints: ['#4b1c58', '#bb8088', '#f5cfb6', '#fffaf0'] },
  passwords: { of: 'quiet', seed: 3, turn: 40, bow: .2, at: [.4, -.05], width: .9, lie: 60, twist: 1.1, fold: .14, paints: ['#1a1a1c', '#6e6e72', '#c9c9cc', '#ffffff'] },
  memory:    { of: 'quiet', seed: 6, turn: -28, bow: .35, at: [.3, -.2], width: .9, lie: 130, twist: .9, fold: .12, light: 1.2, paints: ['#1a1a1c', '#6e6e72', '#c9c9cc', '#ffffff'] },
}).map(([k, m]) => [k, { ...USUAL, ...m }]))
