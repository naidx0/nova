# order states

`order.js` exports `createOrder(id)`, `apply(order, event, at)` and `InvalidTransition`. An order is
`{ id, state, history, deliveredAt }`; `at` is a millisecond timestamp.

States: `new`, `paid`, `shipped`, `delivered`, `cancelled`, `refunded`.

Events:

| event     | from      | to          | note                                                    |
|-----------|-----------|-------------|---------------------------------------------------------|
| `pay`     | new       | paid        |                                                         |
| `ship`    | paid      | shipped     |                                                         |
| `deliver` | shipped   | delivered   | records `deliveredAt = at`                              |
| `cancel`  | new       | cancelled   |                                                         |
| `cancel`  | paid      | refunded    | the payment goes back, so the order ends up refunded    |
| `refund`  | delivered | refunded    | only within 30 days of delivery (`at - deliveredAt <= 30 days`) |

Any other combination is invalid: `apply` throws `InvalidTransition` (a subclass of `Error`) whose message is
`cannot <event> from <state>`, and the order is left exactly as it was. A refund asked for too late is invalid in the
same way.

Every applied event is appended to `order.history` as `{ event, from, to, at }`. `apply` returns the order.

Run `node --test` for the tests.
