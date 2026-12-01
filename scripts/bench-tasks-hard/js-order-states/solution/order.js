// Order lifecycle (see README.md).
const DAY = 24 * 60 * 60 * 1000;

class InvalidTransition extends Error {}

const TRANSITIONS = {
  pay: { new: "paid" },
  ship: { paid: "shipped" },
  deliver: { shipped: "delivered" },
  cancel: { new: "cancelled", paid: "refunded" },
  refund: { delivered: "refunded" },
};

function createOrder(id) {
  return { id, state: "new", history: [], deliveredAt: null };
}

function apply(order, event, at) {
  const from = order.state;
  const to = TRANSITIONS[event]?.[from];
  const late = event === "refund" && from === "delivered" && at - order.deliveredAt > 30 * DAY;
  if (!to || late) throw new InvalidTransition(`cannot ${event} from ${from}`);
  if (event === "deliver") order.deliveredAt = at;
  order.state = to;
  order.history.push({ event, from, to, at });
  return order;
}

module.exports = { createOrder, apply, InvalidTransition };
