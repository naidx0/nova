// Stock helpers. A stock is a plain object sku -> count. Nothing here mutates its input: each helper returns the new stock.
function reserve(stock, sku, qty) {
  if (!Number.isInteger(qty) || qty <= 0) throw new RangeError(`bad quantity ${qty} for ${sku}`);
  const have = stock[sku] ?? 0;
  if (have < qty) throw new Error(`insufficient stock for ${sku}: have ${have}, need ${qty}`);
  return { ...stock, [sku]: have - qty };
}

function release(stock, sku, qty) {
  if (!Number.isInteger(qty) || qty <= 0) throw new RangeError(`bad quantity ${qty} for ${sku}`);
  return { ...stock, [sku]: (stock[sku] ?? 0) + qty };
}

function available(stock, sku) {
  return stock[sku] ?? 0;
}

module.exports = { reserve, release, available };
