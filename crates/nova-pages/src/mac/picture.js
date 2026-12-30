(x, y, zoom) => {
  const seen = visualViewport, by = zoom * seen.scale;
  const all = document.elementsFromPoint(x / by + seen.offsetLeft, y / by + seen.offsetTop);
  const it = all.find((it) => /^(img|picture|svg|canvas|video|image)$/i.test(it.tagName));
  if (!it) return null;
  const { left, top, width, height } = it.getBoundingClientRect();
  return [(left - seen.offsetLeft) * by, (top - seen.offsetTop) * by, width * by, height * by];
}
