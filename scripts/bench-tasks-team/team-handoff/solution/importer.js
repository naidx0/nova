"use strict";

/** The fields of one CSV line (RFC 4180: quoted fields may hold commas, `""` is a quote). */
function splitLine(line) {
  const fields = [];
  let cell = "", quoted = false;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (quoted) {
      if (c === '"' && line[i + 1] === '"') { cell += '"'; i++; } else if (c === '"') quoted = false; else cell += c;
    } else if (c === '"') quoted = true;
    else if (c === ",") { fields.push(cell); cell = ""; }
    else cell += c;
  }
  fields.push(cell);
  return fields;
}

/** Customer records from the export's text: a header line, then `id,name,limit` rows. */
function importCsv(text) {
  const lines = text.replace(/\r\n/g, "\n").split("\n").filter((l) => l !== "");
  return lines.slice(1).map((line, i) => {
    const f = splitLine(line);
    if (f.length !== 3) throw new Error(`row ${i + 2}: expected 3 fields, got ${f.length}`);
    return { id: f[0], name: f[1], limit: Number(f[2]) };
  });
}

module.exports = { importCsv, splitLine };
