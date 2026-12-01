# cart: the total of a basket

`total(items, coupon)` in `cart.js`:

- `items` is a list of `{ price, qty }`: `price` a non-negative number of dollars, `qty` a whole number of 1 or more.
  A `qty` below 1 or not whole throws a `RangeError`.
- The subtotal is the sum of `price * qty`.
- `coupon` is optional: `{ percent }` takes that percentage off the subtotal (0 to 100; anything else throws a
  `RangeError`).
- The result is in dollars, rounded to whole cents **half up on the decimal value**: 1.005 is 1.01, 2.675 is 2.68,
  1.004 is 1.00. All rounding goes through `roundCents` in `money.js`, which every module of the shop shares.
- An empty basket totals 0.
