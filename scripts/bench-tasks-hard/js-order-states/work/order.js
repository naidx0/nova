// Order lifecycle (see README.md).
const DAY = 24 * 60 * 60 * 1000;

class InvalidTransition extends Error {}

const TRANSITIONS = {
  pay: { new: "paid" },
  ship: { paid: "shipped" },
  deliver: { shipped: "delivered" },
  cancel: { new: "cancelled", paid: "cancelled", shipped: "cancelled" },
  refund: { delivered: "refunded", paid: "refunded" },
};

function createOrder(id) {
  return { id, state: "new", history: [], deliveredAt: null };
}

function apply(order, event, at) {
  const from = order.state;
  const to = TRANSITIONS[event]?.[from];
  order.history.push({ event, from, to, at });
  if (!to) throw new Error(`invalid: ${event} in ${from}`);
  if (event === "refund" && order.deliveredAt && at - order.deliveredAt > 30 * DAY) {
    throw new InvalidTransition(`refund window closed`);
  }
  if (event === "deliver") order.deliveredAt = at;
  order.state = to;
  return order;
}

module.exports = { createOrder, apply, InvalidTransition };
