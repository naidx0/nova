# Bakery: what each part does

This is a very small order server for a bakery. It takes an order over HTTP, prices it from a CSV file, and sends back the amount and a payment number. There is no database, no login and no real payment. It uses only the Python standard library, so there is nothing to install beyond Python 3.

## The parts

- **`server.py`** is the HTTP server. It listens on `127.0.0.1:8123` and answers POST requests on any path. It reads a JSON body with `order` (a list of `[item, count]` pairs) and `wallet` (a number), calls `pay()`, adds the result to an in-memory list called `PAID`, and sends back JSON.
- **`orders.py`** holds the logic. `prices()` reads `prices.csv` on every call. `total()` adds up the order and takes 10% off when the subtotal is more than 50. Exactly 50 is not discounted. `pay()` refuses when the wallet is smaller than the total. Otherwise it calls `charge()` and returns `amount` and `number`.
- **`prices.csv`** has two columns, `item` and `price`. It has four rows: bread, roll, cake and butter.
- **`tests/test_orders.py`** has two tests of `total()`, for bread and for cake. They read the real `prices.csv`.
- **`README.md`** is one line that says what the thing is and which port it uses.

## How to run it

Start it from the project folder:

```
python3 server.py
```

Then send an order from the same machine:

```
curl -X POST http://127.0.0.1:8123/ \
  -H 'Content-Type: application/json' \
  -d '{"order": [["bread", 2]], "wallet": 10}'
```

A good order answers `{"amount": 6.4, "number": 1}`. Stop the server with Ctrl+C.

To run the tests:

```
python3 -m unittest discover -s tests
```

## The state it is in today

Do not treat it as working yet. `butter` has no price in `prices.csv`. The price reader turns every price into a number, so that one empty cell makes every call to `total()` fail. Both tests fail with that error, and every order fails too. I checked this by running the server and sending an order: curl got an empty reply, because the server sends nothing back when a request raises an error.

If you only do one thing this week, fix the price file and run the tests.

## Watch out for

1. **The empty butter price** stops every order. Decide whether butter is for sale, then give it a price or delete the row. I did not guess a price.
2. **An unknown item costs nothing.** `total()` looks up each item with a default of 0, so a typo such as `bred` prices at 0. I checked this: two of them come to 0. An order can walk out with free goods.
3. **Payment numbers start again after a restart.** The number is `len(PAID) + 1`, and `PAID` lives only in memory. I checked on a copy of the project: after two payments and a restart, the next payment was number 1 again.
4. **Nothing is really paid.** `charge` in `server.py` is a stub that only returns a number. The `wallet` comes from the caller and is never reduced, so anyone can send any wallet size. Treat the server as a demo until that changes.
5. **Failures give no answer.** Bad JSON, a missing `Content-Length` header, or a wallet that is too small makes the handler raise an error. The client gets an empty reply, not a 400 with a message the customer could read.
6. **Money is floating point.** Totals are floats, rounded at the end. When this moves to a database, store cents as whole numbers.
7. **It handles one request at a time.** `HTTPServer` is single-threaded. That is fine for a few orders, but a slow request holds up the others.
8. **Only this machine can reach it.** The address is fixed to `127.0.0.1` and the port is fixed to 8123 in `server.py`. Nothing reads an environment variable.
9. **The tests read the live price list.** If the prices change, the tests can fail even when the code is right.
