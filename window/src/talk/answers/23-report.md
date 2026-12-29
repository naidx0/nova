# Why the shop got slow in November

**The search is the cause, not the server.** Since 4 November every search reads all 184,200 products, because the index is no longer used. With the index back, a page is there in 0.3 s instead of 2.9 s. I tried that on a copy; nothing on the real shop has changed.

## What I looked at

I read the logs of six weeks, the 31 changes since the end of October, and I timed the five pages people open most. The server itself is at 22% of its processor and has never been above 40%, so a larger one would change nothing.

| Page | Opened a day | Before | Now | With the index |
|---|---:|---:|---:|---:|
| First page | 12,480 | 0.41 s | 0.44 s | 0.44 s |
| Search | 8,214 | 0.29 s | 2.94 s | 0.31 s |
| Product | 31,077 | 0.38 s | 0.52 s | 0.37 s |
| Basket | 2,950 | 0.22 s | 0.25 s | 0.25 s |
| Orders of a customer | 640 | 0.61 s | 1.80 s | 0.58 s |

## What went wrong

### The index is there, but nobody asks it

The change of 4 November made the search ignore capital letters. It wraps the name in `lower()`, and an index on `name` cannot answer a question about `lower(name)`. The database then reads the whole table, which takes 2.6 s.

### Why nobody saw it

- The tests search in 40 products, where reading all of them takes 1 ms
- The alarm looks at the whole server and not at one page
  - it is set to 80% of the processor
  - the search only got it to 22%
- Two customers wrote about it, on 9 and 17 November
  1. The first letter was answered with "please try again"
  2. The second one is still open

## What I would do

1. **Make the index on `lower(name)`.** It takes about four minutes, and people can buy meanwhile.
2. **Give the search a test with 200,000 products**, so that this cannot come back unseen.
3. **Move the alarm to the pages**: more than 1 s for ten minutes, and you get a message.

### What I would leave alone

A larger server costs 90 a month more and would make the search 0.2 s faster. A search service of its own is worth it from about two million products on.

## Still open

- Your yes to the index
- An answer to the customer of 17 November
