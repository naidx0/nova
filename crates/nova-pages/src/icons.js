// Where the icons of this page are, the best one for this many dots first. What comes is measured, so a wrong word about a
// size costs one more question and no sharpness.
((side) => {
  const web = (l) => /^(https?|data):/i.test(l.href);
  const every = [...document.querySelectorAll("link[rel~=icon i], link[rel^=apple-touch-icon i]")].filter(web);
  const meant = every.filter((l) => !l.media || matchMedia(l.media).matches);
  const all = (meant.length ? meant : every).map((l, at) => {
    const touch = !/(^|\s)icon(\s|$)/i.test(l.rel);
    const drawn = /svg/i.test(l.type) || /^data:image\/svg|\.svg([?#]|$)/i.test(l.href);
    const size = Math.max(0, ...[...l.sizes].map((it) => parseInt(it) || 0));
    // Drawn, large enough, of a size that nobody says, for a phone, too small.
    const kind = drawn ? 0 : touch ? 3 : !size ? 2 : size >= side ? 1 : 4;
    // The smallest that is not smaller, else the largest. Of equal ones the last, as the standard says.
    return { href: l.href, order: [kind, size >= side ? size : 1e6 - size, -at] };
  });
  all.sort((a, b) => a.order.map((n, i) => n - b.order[i]).find((n) => n) || 0);
  const its = all.map((it) => it.href);
  if (/^http/.test(location.protocol)) its.push(location.origin + "/favicon.ico");
  return [...new Set(its)].slice(0, 6);
})
