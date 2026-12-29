The tests are green again. The cause was butter: `prices.csv` has a line for it with no price, and reading that empty field crashed the price list, so **no order at all** could be priced.

**What I changed**, in `orders.py`:
- A line with an empty price is skipped when the list is read.
- An order for something without a price is now refused with `no price for butter`. This had to go with the first change: the old code charged 0 for anything it did not know, so butter would have been free. It also covers misspelled items.

**Tested:** I added one test for unpriced and unknown items. Before the change, all price tests that existed failed with the crash; after it, `python3 tests/test_orders.py` passes all 3 (exit 0).

Committed as `13b8a40` on a new branch, `fix-butter-price`. There is no push, and `main` is untouched.

**Still open**
- **What does butter cost?** Put the price in `prices.csv` and it sells. Until then it is not for sale.
- A negative count is accepted: -5 loaves gives a total of -16.00. I would refuse anything but whole numbers above zero.
- Over HTTP, a refused order gets no reply; the connection just closes. I tested the refusal in the code, not through the server.
