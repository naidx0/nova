export function imageFiles(data: DataTransfer) {
  const files = Array.from(data.files).filter((f) => f.type.startsWith("image/"));
  // Chromium can expose the same clipboard file through two different wrappers.
  const items = Array.from(data.items).flatMap((item) => {
    const file = item.kind === "file" && item.type.startsWith("image/") && item.getAsFile();
    return file ? [file] : [];
  });
  return files.length >= items.length ? files : items;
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
