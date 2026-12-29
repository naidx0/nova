People who press Pay twice are **charged once** now. I pressed it 12 times in a row in the test shop, and there is one payment.

## What was wrong

The button sent the order again while the first one was still on its way. Each press asked for its own key, so the payment service took them for two different orders. The check stood in `src/checkout/button.tsx`, but the phone page never went through there.

## What is different

- **The button** waits until the answer is there and says "Paying..." meanwhile
- **The key** is made once, when the page opens, in `src/checkout/pay.ts:41`, and goes with every press
- **A second order** with the same key gets the answer of the first one, for 24 hours
- **The phone page** uses the same function, its own copy is gone

## Who paid too much

| Day | Orders | Paid twice | To give back |
|---|---:|---:|---:|
| Monday | 214 | 2 | 118.00 |
| Tuesday | 198 | 0 | 0.00 |
| Wednesday | 1,206 | 11 | 1,042.50 |

All 13 are in `reports/paid-twice.csv`, with the number of the order and the address. I have not sent any money back.

Shall I give the money back, or do you want to look at the list first?
=====
I read the whole pull request, 14 files. It does what it says, but I would not merge it yet: **the first two can lose data**.

1. **The old rows are deleted before the new ones are written.** `src/import/run.ts:88` empties the table and then reads the file. When the file is broken, the shop has no prices.
   - It happened on my copy with a file that ends in the middle of a line
   - Writing into a second table and swapping them at the end takes about the same time
2. **Two imports can run at once.** Nothing stops a second press on Import while the first one works, and then each writes half of the other's rows.
3. **An empty price becomes 0.** `Number("")` is `0`, so a missing price is a free product:

   ```ts
   const price = Number(row.price)
   if (Number.isNaN(price)) throw new BadRow(line, "no price")
   ```

4. **The test never fails.** `import.test.ts` waits for a promise nobody returns, so it is green when the import breaks.

Smaller things, in no order:

- `parseRow` and `readRow` do the same, one of them can go
- The message "Something went wrong" could say which line of the file it was
- `papaparse` is new, 45 KB, for a format that has no quotes in it

> Imports run at night and nobody watches them.

That sentence from the description is why I would take 1 and 2 seriously. I can mend all four in this branch, about 60 lines.
=====
For your shop I would take **Postgres on the server you have**. It costs nothing more, and with 40,000 orders a year none of the others is faster.

| | Postgres, own server | Neon | Supabase | PlanetScale | SQLite |
|---|---|---|---|---|---|
| Per month | 0 | 19 | 25 | 39 | 0 |
| Copies every night | You set it up, one line | Yes, 7 days back | Yes, 7 days back | Yes, 2 days back | A file you copy yourself |
| When the server dies | Down until it is back | Goes on | Goes on | Goes on | Down until it is back |
| Moving there | Half a day | Half a day | One day, with sign-in | Three days, the queries change | One day |
| What I do not like | You mind the updates | Sleeps after 5 minutes, then the first page takes 1.2 s | More than you need | No foreign keys by default | One writer at a time |

### Why not the cheapest one

SQLite would do for the orders. But the import writes for four minutes each night, and in that time nobody could buy anything.

### What it would cost to change your mind

Nothing you do now closes a door. Neon and Supabase both take a normal Postgres dump, so you could move in an afternoon:

- today 40,000 orders, 1.1 GB
- in two years perhaps 120,000 orders, 4 GB
- the limit of your server is about 60 GB

If you say yes, I set up the nightly copy first and move the orders after that. It needs you once, for the password of the server.
=====
The page is slow because it asks the database once **for every product**. One question for all of them is enough.

### 1. Ask once

In `src/shop/list.ts`:

```ts
export async function products(shop: ShopId): Promise<Product[]> {
  const rows = await db
    .select({ id: product.id, name: product.name, price: price.amount, currency: price.currency })
    .from(product)
    .leftJoin(price, eq(price.product, product.id))
    .where(and(eq(product.shop, shop), isNull(product.gone)))
    .orderBy(product.place)

  return rows.map((row) => ({ ...row, price: row.price ?? null }))
}
```

### 2. Give the database an index

Without it the join reads all 180,000 prices each time.

```sql
create index concurrently price_by_product on price (product) where until is null;
```

### 3. Look whether it helped

```bash
npm run bench -- --page /shop --times 50
```

It said this here, before and after:

```
before   p50 1,840 ms   p95 2,610 ms   181 questions
after    p50    96 ms   p95   140 ms     1 question
```

And this is what goes away in `src/shop/page.tsx`:

```diff
-  const all = await Promise.all(ids.map((id) => product(id)))
+  const all = await products(shop)
```

The index takes about a minute on the real database, and people can buy meanwhile. Run it with `npm run migrate`, or say "go" and I do it.
=====
# The new shop: what it takes

I looked at the old shop, its orders of the last year and the three wishes in your note. This is what I would do, in which order, and what I would leave out. The short version: **six weeks, in four steps, and after each one the shop is better than before**.

## What people do today

Of 100 people who open a product, 7 buy it. Most of the others leave at the same place, the address form: it has 14 fields, and on a phone the keyboard hides the button. People who come back do not find what they looked at the last time, because nothing is kept without an account.

Three numbers I would keep an eye on:

1. How many who open the form send it (now 38 of 100)
2. How long a page takes until one can read it (now 3.4 s on a phone)
3. How many write to you because of an order (now 21 a week)

## What I would do

### Step 1: The form

Ask for the street, and fill in the rest from it. Everything that is not needed to send a parcel goes: the second phone number, the title, the birthday.

- **What changes:** 14 fields become 5
- **What stays:** the orders look the same to your program for the invoices
- **Risk:** small, one can switch it off in `config/shop.toml`

### Step 2: Speed

The pictures are 4 MB each. Made smaller once when you upload them, and sent in the size the phone needs, a page is there in under a second. I would use [sharp](https://sharp.pixelplumbing.com), which is already in the project, and not a service.

### Step 3: What one looked at

A row "You looked at these" on the first page, kept in the browser. No account, no banner, nothing on the server.

### Step 4: Where is my parcel

Two of three letters to you ask this. The page of an order would say it, with the number from `carrier.track(order)`:

- ordered
- packed, with the time
- on its way
  - with a link to the carrier
  - with the day it should come
- there

---

## What I would leave out

- *An app.* Nobody asked for it in 412 letters.
- *Points for regulars.* It is a lot of work, and people who come back do so without.
- ~~Chat on every page~~ You said that you do not want to answer at night.

## Before I begin

- [x] A copy of the shop to try things in
- [x] The numbers of the last year
- [ ] Your yes to the five fields
- [ ] The sign-in of the carrier, which only you have

The first step takes about four days. You could try it on Thursday, on your own phone, before anybody else sees it.
