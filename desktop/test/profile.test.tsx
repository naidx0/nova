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
    " " + PNG,
    "",
    undefined,
    42,
  ]) {
    assert.ok(!profile.isPhoto(bad), String(bad));
  }
  assert.equal(profile.PHOTO_MAX, 32 * 1024);
  const head = "data:image/webp;base64,";
  const fits = head + "A".repeat(profile.PHOTO_MAX - head.length);
  assert.ok(profile.isPhoto(fits), "exactly at the cap");
  assert.ok(!profile.isPhoto(fits + "AAAA"), "one block over the cap");
});

test("only a PNG, JPEG or WebP file is read for a photo: an SVG is refused before it is decoded", async () => {
  await assert.rejects(
    pages.shrinkPhoto(new Blob(['<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)"/>'], { type: "image/svg+xml" })),
    /PNG, JPEG or WebP/,
  );
  await assert.rejects(pages.shrinkPhoto(new Blob(["GIF89a"], { type: "image/gif" })), /PNG, JPEG or WebP/);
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
