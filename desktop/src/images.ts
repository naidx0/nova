export const imageWarning = "Choose PNG, JPEG, WebP or GIF images up to 25 MB each.";
export const invalidImages = (files: File[]) =>
  files.some((file) => file.size > 25 * 1024 * 1024 || !/^image\/(png|jpeg|webp|gif)$/.test(file.type));

export function imageFiles(data: DataTransfer) {
  const files = Array.from(data.files).filter((f) => f.type.startsWith("image/"));
  // Chromium can expose the same clipboard file through two different wrappers.
  const unmatched = files.slice();
  for (const item of Array.from(data.items)) {
    const file = item.kind === "file" && item.type.startsWith("image/") && item.getAsFile();
    if (!file) continue;
    const index = unmatched.findIndex((f) => f.name === file.name && f.type === file.type && f.size === file.size);
    if (index < 0) files.push(file);
    else unmatched.splice(index, 1);
  }
  return files;
}

export function pasteImages(data: DataTransfer, native: () => Promise<Uint8Array<ArrayBuffer> | null>) {
  const files = imageFiles(data);
  if (files.length) return files;
  return native().then((bytes) => bytes ? [new File([bytes], "Screenshot.png", { type: "image/png" })] : []);
}

export async function imagePrompt(text: string, files: File[], save: (bytes: Uint8Array) => Promise<string>) {
  const parts = text ? [text] : [];
  for (const file of files) {
    const path = await save(new Uint8Array(await file.arrayBuffer()));
    parts.push("@" + (/\s/.test(path) ? JSON.stringify(path) : path));
  }
  return parts.join("\n");
}
