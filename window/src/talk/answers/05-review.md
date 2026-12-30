**Do not put `server.py` online yet.** Anyone could place orders that cost nothing or less than nothing, and one slow visitor stops the shop for everybody. I tried these against the real code on a temporary local port. I changed nothing.

### Must fix first

**1. No money is taken.** [Line 12](server.py#L12) "charges" by handing out a number, and the customer states their own `wallet`. A real payment provider has to decide whether someone paid.

**2. Orders are not checked.** All of these were accepted:

| Sent | Result |
|---|---|
| -5 cakes, wallet 0 | amount -120.0 |
| 0.001 bread | amount 0.0 |
| 100 cakes, wallet `NaN` | accepted |
| 1e308 cakes, wallet `Infinity` | amount `Infinity`, which is not valid JSON |
| empty order | gets an order number |

**3. One stalled client blocks everyone.** I sent a header promising 100 bytes and then nothing. The next customer got no answer. There is no timeout and no size limit.

**4. Paid orders are lost on restart.** `PAID` is a list in memory, and numbering starts at 1 again. Use SQLite and let it assign the numbers.

### Should fix

**5. Bad requests get no reply.** Invalid JSON, a missing `Content-Length` or an order for butter closes the connection.

**6. Every path takes orders.** `POST /admin` placed one.

### A start on 2, 3, 5 and 6

```python
from http.server import ThreadingHTTPServer

class Shop(BaseHTTPRequestHandler):
    timeout = 10  # a stalled client is dropped

    def do_POST(self):
        if self.path != "/order":
            return self.send_error(404)
        try:
            length = int(self.headers["Content-Length"])
            if not 0 < length <= 10_000:
                raise ValueError("bad size")
            body = json.loads(self.rfile.read(length))
            order = [(item, count) for item, count in body["order"]]
            if not order or any(type(c) is not int or not 0 < c <= 1000 for _, c in order):
                raise ValueError("bad count")
            # pay and save here
        except (KeyError, TypeError, ValueError):
            return self.send_error(400)
```

Start it with `ThreadingHTTPServer`. Once requests run side by side, the order number must come from the database, because `len(PAID) + 1` can give two orders the same one. This sketch is untested.

### Also before going live
- Put HTTPS in front, with a proxy such as Caddy or your host's own.
- Add a limit on how often one address may order.
- Decide how you know who ordered. Nothing records a name or a pickup time.
