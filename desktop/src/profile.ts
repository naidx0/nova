// The person's own name and picture, kept on this computer only (Settings > General > Profile; `profile` in
// `settings.save`, docs/CORE-API.md). Only what the launch chunk draws lives here; Settings cleans a name and shrinks a
// photo (pages.tsx), and the bridge checks the same rules (crates/seq-bridge/src/views.rs).
export type Profile = { name?: string; photo?: string; portrait?: "purple" | "black" };

export const isPortrait = (value: unknown): value is NonNullable<Profile["portrait"]> =>
  value === "purple" || value === "black";

// The photo is kept as a data URL of at most 32 KB.
export const PHOTO_MAX = 32 * 1024;

// Only a raster picture held inline as whole base64 quanta: never SVG, which can carry script, and never a URL, which
// would load from the network.
const PHOTO = /^data:image\/(png|jpeg|webp);base64,[A-Za-z0-9+/]+={0,2}$/;
export const isPhoto = (s: unknown): s is string =>
  typeof s === "string" && s.length <= PHOTO_MAX && PHOTO.test(s) && (s.length - s.indexOf(",") - 1) % 4 === 0;

// The first character a reader sees, so an emoji or an accented letter is never cut in half.
export function initialOf(name: string) {
  const first = new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(name.trim())[Symbol.iterator]().next();
  return first.done ? "" : first.value.segment.toLocaleUpperCase();
}
