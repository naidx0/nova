import assert from "node:assert/strict";
import test from "node:test";
import { imageFiles, imagePrompt, pasteImages } from "../src/images";

const png = new File(["png"], "shot.png", { type: "image/png" });
const jpg = new File(["jpg"], "photo.jpg", { type: "image/jpeg" });
function transfer(items: File[], files: File[]) {
  return {
    items: items.map((file) => ({ kind: "file", type: file.type, getAsFile: () => file })),
    files,
  } as unknown as DataTransfer;
}

test("paste and drop read either list without duplicating the same image", () => {
  assert.deepEqual(imageFiles(transfer([png], [])), [png]);
  assert.deepEqual(imageFiles(transfer([], [jpg])), [jpg]);
  assert.deepEqual(imageFiles(transfer([png], [png, jpg])), [png, jpg]);
  assert.deepEqual(imageFiles(transfer([jpg], [png])), [png, jpg]);
  assert.deepEqual(imageFiles(transfer([], [new File([], "notes.txt")])), []);
});

test("only missing images need the native PNG fallback", async () => {
  const native = async () => new Uint8Array([1, 2, 3]);
  const empty = transfer([], []);
  const [shot] = await pasteImages(empty, native);
  assert.equal(shot.type, "image/png");
  assert.deepEqual([...new Uint8Array(await shot.arrayBuffer())], [1, 2, 3]);
  assert.deepEqual(await pasteImages(empty, async () => null), []);
  assert.deepEqual(await pasteImages(transfer([png], []), async () => assert.fail()), [png]);
});

test("send names just the remaining images, including an image-only turn", async () => {
  const save = async (bytes: Uint8Array) => "/test folder/" + new TextDecoder().decode(bytes);
  assert.equal(await imagePrompt("", [png], save), '@"/test folder/png"');
  assert.equal(await imagePrompt("Look", [png, jpg], save), 'Look\n@"/test folder/png"\n@"/test folder/jpg"');
  assert.equal(await imagePrompt("plain", [], save), "plain");
});
