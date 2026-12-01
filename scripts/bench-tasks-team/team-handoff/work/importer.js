"use strict";

/** The fields of one CSV line. */
function splitLine(line) {
  return line.split(",");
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
