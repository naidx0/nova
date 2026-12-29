# Putting a price list on a web page

A plain HTML file is enough for a price list. You need no framework or database.

## Steps

1. Create a file called `prices.html`.
2. Add a heading and a table with your items and prices.
3. Save it, then preview it with `python -m http.server 8000` and visit `localhost:8000/prices.html`.
4. Upload the file to your web host.

## The HTML

```html
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Price list</title>
<h1>Price list</h1>
<table>
  <tr><th>Item</th><th>Price</th></tr>
  <tr><td>Coffee</td><td>€2.50</td></tr>
  <tr><td>Tea</td><td>€2.00</td></tr>
</table>
</html>
```

## Example prices

| Item | Size | Price |
|---|---|---|
| Coffee | Small | €2.50 |
| Tea | Pot | €3.00 |
| Cake | Slice | €3.50 |

These prices are made up, so replace them with yours. To style the page, add a `<style>` element or link a file such as `style.css`.

## Links

You could link to your [opening hours](https://example.com/hours) and your [contact page](https://example.com/contact).

> Keep the prices as real text, not as a picture of a menu. Text is readable on phones, works with screen readers and is quick to change.
