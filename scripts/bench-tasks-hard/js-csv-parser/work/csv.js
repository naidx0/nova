// CSV reader (RFC 4180, see README.md).
function parseCsv(text, { delimiter = "," } = {}) {
  const rows = [];
  const lines = text.split(/\r?\n/);
  if (lines.length && lines[lines.length - 1] === "") lines.pop();
  for (const line of lines) {
    const fields = [];
    let field = "";
    let quoted = false;
    for (const ch of line) {
      if (ch === '"') {
        quoted = !quoted;
      } else if (ch === delimiter && !quoted) {
        fields.push(field);
        field = "";
      } else {
        field += ch;
      }
    }
    fields.push(field);
    rows.push(fields);
  }
  return rows;
}
module.exports = { parseCsv };
