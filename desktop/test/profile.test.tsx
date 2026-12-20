import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";

// The pages import stylesheets and logo files, which only the bundler reads: here each is an empty module.
register(
  "data:text/javascript," +
    encodeURIComponent(
      'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; return next(url, context); }',
    ),
);
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
g.nova = { call: async () => null, listen: () => () => {}, folder: async () => undefined, preview: async () => {} };

const profile = await import("../src/profile");
const { Avatar } = await import("../src/icons");
const pages = await import("../src/pages");

// A real 1x1 PNG, so the accepted case is a picture and not only a string of the right shape.
const PNG =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";

test("a display name is one trimmed line of at most 64 characters, with nothing hidden in it", () => {
  assert.equal(pages.profileName("  Ada   Lovelace \n"), "Ada Lovelace");
  assert.equal(pages.profileName("Ada\u202e\u200bLovelace"), "AdaLovelace", "no direction overrides or zero widths");
  assert.equal(pages.profileName("Ada\tB\u0007"), "Ada B");
  assert.equal(pages.profileName("   "), "", "blank clears the name");
  const long = pages.profileName("x".repeat(200));
  assert.equal(long.length, pages.NAME_MAX);
  assert.equal(pages.NAME_MAX, 64);
  // Counted in characters, not UTF-16 units: an emoji name is not cut in half.
  assert.equal(Array.from(pages.profileName("\u{1F600}".repeat(80))).length, 64);
  // The bridge stores a name as sent and refuses one that is not already clean, so what leaves here is trimmed, one
  // line, and free of Unicode line and paragraph separators.
  assert.equal(pages.profileName("\nAda\n"), "Ada");
  assert.equal(pages.profileName(" ".repeat(100_000) + "A"), "A");
  assert.equal(pages.profileName("Ada\u2028Lovelace\u2029"), "Ada Lovelace");
});

test("a photo is an inline PNG, JPEG or WebP under 32 KB, never SVG, a URL or markup", () => {
  assert.ok(profile.isPhoto(PNG));
  assert.ok(profile.isPhoto("data:image/jpeg;base64,/9j/4AAQSkZJRg=="));
  assert.ok(profile.isPhoto("data:image/webp;base64,UklGRhoAAABXRUJQ"));
  for (const bad of [
    "data:image/svg+xml;base64,PHN2ZyBvbmxvYWQ9YWxlcnQoMSk+",
    'data:image/svg+xml,<svg onload="alert(1)"/>',
    "https://example.test/me.png",
    "javascript:alert(1)",
    "data:image/png;base64,abc\"><img src=x onerror=alert(1)>",
    "data:image/gif;base64,R0lGODlhAQABAAAAACw=",
    "data:text/html;base64,PGgxPmhpPC9oMT4=",
    // Whole base64 quanta only.
    "data:image/png;base64,AAAAA",
    "data:image/webp;base64,AAA",
    "data:image/jpeg;base64,AAAAAA=",
    " " + PNG,
    "",
    undefined,
    42,
  ]) {
    assert.ok(!profile.isPhoto(bad), String(bad));
  }
  assert.equal(profile.PHOTO_MAX, 32 * 1024);
  const head = "data:image/webp;base64,";
  // The most whole quanta that fit under the cap; one more quantum goes over it.
  const fits = head + "A".repeat(Math.floor((profile.PHOTO_MAX - head.length) / 4) * 4);
  assert.ok(fits.length <= profile.PHOTO_MAX && fits.length + 4 > profile.PHOTO_MAX);
  assert.ok(profile.isPhoto(fits), "the largest photo under the cap");
  assert.ok(!profile.isPhoto(fits + "AAAA"), "one quantum over the cap");
});

test("only a PNG, JPEG or WebP file is read for a photo: an SVG is refused before it is decoded", async () => {
  await assert.rejects(
    pages.shrinkPhoto(new Blob(['<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)"/>'], { type: "image/svg+xml" })),
    /PNG, JPEG or WebP/,
  );
  await assert.rejects(pages.shrinkPhoto(new Blob(["GIF89a"], { type: "image/gif" })), /PNG, JPEG or WebP/);
});

// Node has no image decoder or canvas: these stand in for them while a test runs.
function fakeCanvas(t: { after: (fn: () => void) => void }, decode: () => Promise<unknown>, pen: object, url = "") {
  g.createImageBitmap = decode;
  g.document = { createElement: () => ({ getContext: () => pen, toDataURL: () => url }) };
  t.after(() => {
    delete g.createImageBitmap;
    delete g.document;
  });
}

test("a photo file over 16 MB is refused before it is decoded, and a decoded picture is always closed", async (t) => {
  let decoded = 0,
    closed = 0;
  const decode = async () => (decoded++, { width: 300, height: 200, close: () => closed++ });
  fakeCanvas(t, decode, { drawImage: () => { throw new Error("the canvas was lost"); } });
  const huge = { type: "image/png", size: 16 * 1024 * 1024 + 1 } as unknown as Blob;
  await assert.rejects(pages.shrinkPhoto(huge), /under 16 MB/);
  assert.equal(decoded, 0, "never decoded");
  await assert.rejects(pages.shrinkPhoto(new Blob(["x"], { type: "image/png" })), /the canvas was lost/);
  assert.deepEqual([decoded, closed], [1, 1], "closed even when drawing fails");
});

test("a photo that finishes shrinking keeps the name saved meanwhile, and only a photo is ever saved", async (t) => {
  let finish = () => {};
  const decode = () => new Promise((done) => (finish = () => done({ width: 300, height: 200, close() {} })));
  fakeCanvas(t, decode, { drawImage() {} }, "data:image/webp;base64,AAAA");
  const saved: unknown[] = [];
  const live = { current: { profile: { name: "Ada" }, save: (p: unknown) => saved.push(["first", p]) } };
  const picking = pages.choosePhoto(new Blob(["x"], { type: "image/png" }), live);
  live.current = { profile: { name: "Ada Lovelace" }, save: (p: unknown) => saved.push(["latest", p]) };
  finish();
  await picking;
  assert.deepEqual(saved, [["latest", { name: "Ada Lovelace", photo: "data:image/webp;base64,AAAA" }]]);

  assert.deepEqual(pages.savedProfile({ name: "", photo: "javascript:alert(1)" }), {});
  assert.deepEqual(pages.savedProfile({ name: "Ada", photo: PNG }), { name: "Ada", photo: PNG });
  assert.deepEqual(pages.savedProfile({ name: "Ada", photo: "data:image/svg+xml,<svg/>" }), { name: "Ada" });
});

test("the initial is the name's first letter, as one whole character", () => {
  assert.equal(profile.initialOf("  ada lovelace"), "A");
  assert.equal(profile.initialOf("\u00e9mile"), "\u00c9");
  assert.equal(profile.initialOf("\u{1F469}\u200d\u{1F4BB} dev"), "\u{1F469}\u200d\u{1F4BB}");
  assert.equal(profile.initialOf(""), "");
});

test("the face is the photo, else the name's initial, else the pixel portrait", () => {
  const photo = renderToStaticMarkup(<Avatar profile={{ name: "Ada", photo: PNG }} />);
  assert.match(photo, /<img[^>]*class="avatar"/);
  assert.ok(photo.includes('src="' + PNG + '"'));
  assert.match(photo, /alt=""/, "the name beside it says who it is");

  const initial = renderToStaticMarkup(<Avatar profile={{ name: "ada" }} />);
  assert.doesNotMatch(initial, /<img/);
  assert.match(initial, /class="avatar initial"[^>]*>A</);

  const refused = renderToStaticMarkup(<Avatar profile={{ name: "ada", photo: 'data:image/svg+xml,<svg onload="x"/>' }} />);
  assert.doesNotMatch(refused, /<img|svg\+xml/, "a stored value that is not a photo is never drawn");
  assert.match(refused, />A</);

  for (const empty of [undefined, {}, { name: "  " }]) {
    const pixel = renderToStaticMarkup(<Avatar profile={empty} />);
    assert.match(pixel, /<svg class="avatar"/);
  }
});

test("Settings, General: a Profile section to upload or remove a photo and set the display name", () => {
  const draw = (p?: { name?: string; photo?: string }) =>
    renderToStaticMarkup(<pages.ProfileFields profile={p} save={() => {}} />);
  const empty = draw();
  assert.match(empty, /Upload photo/);
  assert.doesNotMatch(empty, /Remove photo/, "nothing to remove");
  assert.match(empty, /accept="image\/png,image\/jpeg,image\/webp"/);
  assert.match(empty, /aria-label="Display name"[^>]*maxLength="64"|maxLength="64"[^>]*aria-label="Display name"/i);
  const set = draw({ name: "Ada", photo: PNG });
  assert.match(set, /Change photo/);
  assert.match(set, /Remove photo/);
  assert.match(set, /value="Ada"/);
  assert.ok(set.includes(PNG));

  const settings = readFileSync(new URL("../src/pages.tsx", import.meta.url), "utf8");
  const general = settings.slice(settings.indexOf('tab === "General"'), settings.indexOf('tab === "Appearance"'));
  assert.match(general, /<h3>Profile<\/h3>[\s\S]*<ProfileFields[\s\S]*<h3>Workspace<\/h3>/, "Profile leads General");
});

test("the rail's badge and the profile menu wear the profile, and Edit profile opens it in Settings", () => {
  const main = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  const me = main.slice(main.indexOf('className="me"'), main.indexOf("</Menu>", main.indexOf('className="profileMenu"')));
  assert.equal(me.match(/<Avatar profile=\{prefs\.profile\} \/>/g)?.length, 2, "the rail badge and the menu header");
  assert.match(me, /prefs\.profile\?\.name/, "the menu names the person by their display name");
  assert.match(me, /label="Edit profile"[\s\S]*?onClick=\{\(\) => openSettings\("General"\)\}/);
  assert.match(main, /<Settings[\s\S]*?start: settingsAt/, "Settings opens on the tab it was asked for");
  assert.equal(main.match(/menu\("Settings"\)/g)?.length, 1, "every way into Settings goes through openSettings");
  assert.match(main, /function openSettings\(tab = "Appearance"\) \{\s*settingsTab\(tab\);\s*menu\("Settings"\);/);
});

test("Profile previews each selected palette and defaults to Purple", () => {
  for (const portrait of [undefined, ...profile.colors] as const) {
    const active = portrait ?? "purple";
    const form = renderToStaticMarkup(<pages.ProfileFields profile={{ portrait }} save={() => {}} />);
    assert.match(form, /role="group" aria-label="Pixel portrait"/);
    // Art style buttons preview the active color; Color segments select the palette independently.
    assert.match(form, new RegExp(`aria-pressed="true"><svg class="avatar" data-art="planet" data-portrait="${active}"[^]*?</svg>Planet</button>`));
    for (const color of ["Purple", "Black", "Azure", "Mint", "Amber", "Coral", "Rose", "Silver"]) {
      const selected = active === color.toLowerCase();
      assert.match(form, new RegExp(`aria-pressed="${selected}">${color}</button>`));
    }
  }
});

test("a chosen portrait survives name and photo edits, and the photo takes precedence", () => {
  for (const portrait of ["purple", "black"] as const) {
    const chosen = { name: "Ada", portrait };
    const withPhoto = { ...chosen, photo: PNG };
    assert.deepEqual(pages.savedProfile(withPhoto), withPhoto);
    assert.match(renderToStaticMarkup(<Avatar profile={withPhoto} />), /<img[^>]*class="avatar"/);
    const removed = pages.savedProfile({ ...withPhoto, photo: undefined });
    assert.deepEqual(removed, chosen);
    const face = renderToStaticMarkup(<Avatar profile={removed} />);
    assert.match(face, /<svg class="avatar"/);
    assert.ok(face.includes(`data-portrait="${portrait}"`));
  }
  const invalid = { portrait: "red" } as any;
  assert.deepEqual(pages.savedProfile(invalid), {});
  assert.equal(renderToStaticMarkup(<Avatar profile={invalid} />), renderToStaticMarkup(<Avatar />));
});

test("art and color persist independently beneath a photo and render distinct motifs", () => {
  for (const portrait of ["purple", "black", "azure", "mint", "amber", "coral", "rose", "silver"] as const) {
    const paths = new Set<string>();
    for (const art of ["planet", "triple", "galaxy", "ringed", "crescent", "comet", "eclipse", "nebula", "initial"] as const) {
      const profile = { name: "Ada", art, portrait };
      const saved = pages.savedProfile({ ...profile, photo: PNG });
      assert.deepEqual(saved, { ...profile, photo: PNG });
      assert.match(renderToStaticMarkup(<Avatar profile={saved} />), /<img/);
      const face = renderToStaticMarkup(<Avatar profile={profile} />);
      assert.ok(face.includes(`data-portrait="${portrait}"`));
      if (art === "initial") assert.match(face, />A</);
      else {
        const layers = [...face.matchAll(/<path d="([^"]+)"/g)];
        assert.equal(layers.length, 2);
        paths.add(layers[0][1]);
      }
    }
    assert.equal(paths.size, 8);
  }
  assert.deepEqual(pages.savedProfile({ art: "unknown" } as any), {});
  const form = renderToStaticMarkup(<pages.ProfileFields profile={{ name: "Ada" }} save={() => {}} />);
  assert.match(form, /aria-label="Art style"/);
  for (const label of ["Planet", "Triple planets", "Galaxy", "Ringed", "Crescent", "Comet", "Eclipse", "Nebula", "Initial"]) assert.ok(form.includes(label));
});
