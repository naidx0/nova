**Done: a guest can order without an account.** 7 files, 214 lines more and 96 fewer. All 148 tests pass, 9 of them new.

**What changed**

- `src/checkout/guest.ts` (new, 88 lines): makes an order from an address for mail and a street, and nothing else
- `src/checkout/form.tsx` (+61 −54): the password is gone, and "Make an account" is a tick at the end
- `src/orders/find.ts` (+24 −3): an order is found by its number and the address for mail together
- `src/mail/thanks.tsx` (+12 −9): the letter has a link to the order, good for 30 days
- `src/account/join.ts` (+17 −30): who makes an account later gets their old orders into it

**What stays as it was**

Orders with an account, the invoices, and the export for the tax office. `src/orders/export.ts` was not touched.

The line that matters most is in `src/orders/find.ts:31`:

```diff
@@ -28,7 +28,9 @@ export async function find(number: string, mail: string) {
   const order = await db.query.orders.findFirst({
-    where: eq(orders.number, number),
+    where: and(eq(orders.number, number), eq(orders.mail, mail.toLowerCase())),
   })
-  return order
+  // The same answer for "no such order" and "not yours".
+  return order ?? null
 }
```

**Not checked**

- A real letter: the test only looks at what would be sent
- The old app for phones, which I do not have here

**Next:** try one order yourself at http://localhost:3000/checkout, then I open the pull request.
