// What a notice says, in plain words. A message's preview is raw Markdown cut mid-line; a toast or an OS notification
// reads it as one clean line, without the sender its title already names.

/** `text` as one plain line: Markdown marks, tags, line breaks and invisible characters gone, and at most `max`
 *  characters, cut at a word with an ellipsis. */
export function plain(text: string, max = Infinity) {
  const line = text
    .replace(/```[^\n]*/g, " ")
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/<(https?:\/\/[^>\s]+)>/g, "$1")
    .replace(/<\/?[a-z][^>]*>/gi, " ")
    .replace(/^\s*([-*_])(?:\s*\1){2,}\s*$/gm, " ")
    .replace(/^\s*(?:#{1,6}\s+|>\s?|(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?)/gm, "")
    .replace(/(^|[^\w*~])(\*{1,3}|_{1,3}|~~)(?=\S)([^]*?\S)\2(?![\w*~])/g, "$1$3")
    .replace(/`+([^`]*)`+/g, "$1")
    .replace(/[\u0000-\u001f\u007f\u200b-\u200f\u2028\u2029\ufeff]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (line.length <= max) return line;
  const cut = line.slice(0, max - 1);
  const word = /\s/.test(line[max - 1]) ? cut.length : cut.lastIndexOf(" ");
  return (word > 0 ? cut.slice(0, word) : cut).trimEnd() + "\u2026";
}

export type OsNotice = { title: string; body: string; page: string; thread: string };

/** The OS notification for a piece of news: its title and note as plain lines, the note without a leading
 *  `Title: ` its title already says. */
export function osNotice(n: { title: string; note: string; page: string; thread: string }): OsNotice {
  const title = plain(n.title, 64);
  const note = plain(n.note);
  const body = note.toLowerCase().startsWith(title.toLowerCase() + ": ") ? note.slice(title.length + 2) : note;
  return { title, body: plain(body, 160), page: n.page, thread: n.thread };
}
