```python
#!/usr/bin/env python3
"""Keep a bakery's stock in a JSON file."""
import argparse
import json
import os
import sys
from pathlib import Path

STOCK_FILE = Path("stock.json")


def load():
    if not STOCK_FILE.exists():
        return {}
    return json.loads(STOCK_FILE.read_text(encoding="utf-8"))


def save(stock):
    tmp = STOCK_FILE.with_suffix(".tmp")
    tmp.write_text(json.dumps(stock, indent=2, sort_keys=True), encoding="utf-8")
    os.replace(tmp, STOCK_FILE)


def positive(text):
    number = int(text)
    if number <= 0:
        raise argparse.ArgumentTypeError("must be above zero")
    return number


def main():
    parser = argparse.ArgumentParser(description="Bakery stock")
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("add", "sell"):
        sub = commands.add_parser(name)
        sub.add_argument("item")
        sub.add_argument("count", type=positive)
    commands.add_parser("list")
    args = parser.parse_args()

    stock = load()
    if args.command == "list":
        for item, count in sorted(stock.items()):
            print(f"{item:20}{count:>5}")
        return
    item = args.item.strip().lower()
    change = args.count if args.command == "add" else -args.count
    left = stock.get(item, 0) + change
    if left < 0:
        sys.exit(f"Only {stock.get(item, 0)} of {item} in stock")
    stock[item] = left
    save(stock)
    print(f"{item}: {left}")


if __name__ == "__main__":
    main()
```

Save this as `bakery.py`; it adds, sells and lists items, and refuses to sell more than you have. The stock lives in `stock.json` in the folder you run it from, and each save replaces the file in one step so an interrupted write doesn't leave it half finished.

```bash
python bakery.py add croissant 24
python bakery.py add "rye bread" 10
python bakery.py sell croissant 5
python bakery.py list
```

Starting with no `stock.json`, the last command shows 19 croissants and 10 loaves of rye bread.
