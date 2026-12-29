An order goes through five places now, and it is charged in one of them only.

## How an order goes

```mermaid
flowchart LR
  A[Shop] -->|order| B[Queue]
  B --> C{Paid once?}
  C -->|yes| D[Oven]
  C -->|no| E[Money back]
  D --> F[Shelf]
  F --> G[Rider]
  G --> H[Door of the customer]
```

The queue is new. Before, `src/checkout/pay.ts` and `src/orders/retry.ts` both went to the bank by themselves, so a slow answer was charged twice.

## Who talks to whom

```mermaid
sequenceDiagram
  participant S as Shop
  participant Q as Queue
  participant B as Bank
  participant K as Kitchen
  participant R as Rider
  S->>Q: order 1042
  Q->>B: charge once, key 1042
  B-->>Q: paid
  Q->>K: bake it
  K->>R: ready at the shelf
  R-->>S: delivered
```

**Still open**

- The rider's phone does not hear of an order that was taken back
- `retry.ts` can be deleted once the last old order is through
