The amount is decided in one function, `total`, from the price list.

1. **The prices:** [prices.csv](prices.csv#L2-L5). Butter has none, so it cannot be ordered.
2. **Reading them:** [orders.py, `prices`](orders.py#L8-L11). Lines with an empty price are left out.
3. **The sum:** [orders.py, lines 16 to 21](orders.py#L16-L21). An unknown item is refused; otherwise price times count.
4. **The discount:** [orders.py, lines 22 to 23](orders.py#L22-L23). Over 50, the whole order is 10% cheaper. Line [24](orders.py#L24) rounds to cents.
5. **The charge:** [orders.py, `pay`](orders.py#L27-L33) takes that total, checks it against the wallet and charges it once.
6. **Where the order comes in:** [server.py, lines 11 to 12](server.py#L11-L12). The items and the wallet both come from the request.

Two things that change what a customer pays:

- The discount starts above 50, not at 50. An order of 50.00 costs 50.00, while one of 50.40 costs 45.36. Is that what you want?
- No real money moves. The "charge" in [server.py, line 12](server.py#L12) only hands out the next number.
