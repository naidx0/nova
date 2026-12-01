const { reserve } = require("./inventory.js");

class Warehouse {
  constructor(stock) {
    this.stock = { ...stock };
    this.orders = [];
  }

  /** Reserve every line of the order, record it and return it. All-or-nothing (see README.md). */
  placeOrder(id, lines) {
    if (!lines.length) throw new Error(`order ${id} has no lines`);
    let stock = this.stock;
    for (const { sku, qty } of lines) stock = reserve(stock, sku, qty);
    const order = { id, lines: lines.map((l) => ({ ...l })) };
    this.stock = stock;
    this.orders.push(order);
    return order;
  }
}

module.exports = { Warehouse };
