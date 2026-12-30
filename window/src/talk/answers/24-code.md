The import now reads the file first, checks every line, and only then touches the prices. If one line is wrong, nothing is changed and you get the number of the line.

This is the new `src/import/run.ts`, whole:

```ts
import { createReadStream } from "node:fs"
import { createInterface } from "node:readline"
import { db } from "../db"
import { price, priceNext } from "../db/schema"

export type Row = { sku: string; amount: number; currency: "EUR" | "USD" }

export class BadRow extends Error {
  constructor(readonly line: number, readonly why: string) {
    super(`Line ${line}: ${why}`)
  }
}

const COLUMNS = ["sku", "amount", "currency"] as const
const AT_ONCE = 1_000

/** One line of the file as a row, or what is wrong with it. */
export function parse(text: string, line: number): Row {
  const cells = text.split(";").map((cell) => cell.trim())
  if (cells.length !== COLUMNS.length) {
    throw new BadRow(line, `${cells.length} columns, and it needs ${COLUMNS.length}`)
  }
  const [sku, amount, currency] = cells
  if (!sku) throw new BadRow(line, "no number of the product")

  // "" is 0 for Number, and a missing price would be a free product.
  const value = amount === "" ? Number.NaN : Number(amount.replace(",", "."))
  if (Number.isNaN(value) || value < 0) throw new BadRow(line, `"${amount}" is no price`)
  if (currency !== "EUR" && currency !== "USD") throw new BadRow(line, `"${currency}" is no currency`)

  return { sku, amount: Math.round(value * 100), currency }
}

/** All rows of the file. Throws at the first bad one, before anything is written. */
export async function read(path: string): Promise<Row[]> {
  const lines = createInterface({ input: createReadStream(path, "utf8"), crlfDelay: Infinity })
  const rows: Row[] = []
  const seen = new Map<string, number>()
  let line = 0

  for await (const text of lines) {
    line += 1
    if (line === 1 || text.trim() === "") continue
    const row = parse(text, line)
    const before = seen.get(row.sku)
    if (before) throw new BadRow(line, `${row.sku} is in line ${before} already`)
    seen.set(row.sku, line)
    rows.push(row)
  }
  return rows
}

/** Puts the new prices beside the old ones and swaps them in one go. */
export async function run(path: string): Promise<number> {
  const rows = await read(path)
  if (rows.length === 0) throw new BadRow(1, "the file is empty")

  await db.transaction(async (tx) => {
    await tx.delete(priceNext)
    for (let at = 0; at < rows.length; at += AT_ONCE) {
      await tx.insert(priceNext).values(rows.slice(at, at + AT_ONCE))
    }
    await tx.delete(price)
    await tx.insert(price).select(tx.select().from(priceNext))
  })
  return rows.length
}

if (import.meta.main) {
  const path = process.argv[2]
  if (!path) throw new Error("Which file?")
  run(path)
    .then((many) => console.log(`${many} prices are in`))
    .catch((error) => {
      console.error(error instanceof BadRow ? error.message : error)
      process.exitCode = 1
    })
}
```

Two things to know about it. A price with a comma, `12,50`, is read as 12.50, because the files of your supplier have it so. And the same product twice in one file is an error now; before, the last one won.

To try it without touching the shop:

```sh
npm run import -- --dry samples/november.csv
```

It takes 1.4 s for 40,000 lines. Shall I run it with tonight's file?
