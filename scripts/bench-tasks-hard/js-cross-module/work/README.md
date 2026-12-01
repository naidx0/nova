# warehouse

Two modules:

- `inventory.js`: pure helpers over a stock object (`sku -> count`). They never mutate the stock they are given; they
  return a new one. `reserve` throws when the stock cannot cover the quantity.
- `orders.js`: `Warehouse` keeps the stock and the list of placed orders. `placeOrder(id, lines)` reserves every line
  (`{ sku, qty }`), records the order and returns the order. It is all-or-nothing: when any line cannot be reserved it
  throws, and the stock and the order list are exactly as they were.

Run `node --test` for the tests.
