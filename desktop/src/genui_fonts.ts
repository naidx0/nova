// The two packaged faces, as bytes an inline visual's frame can load without fetching anything. Loaded the first time
// a visual mounts, decoded once; each frame gets its own copy.
import geist from "./fonts/Geist.ttf?inline";
import mono from "./fonts/GeistMono.ttf?inline";
const bytes = (url: string) => Uint8Array.from(atob(url.slice(url.indexOf(",") + 1)), (c) => c.charCodeAt(0)).buffer;
export const fonts = [
  { family: "Geist", data: bytes(geist) },
  { family: "Geist Mono", data: bytes(mono) },
];
