**The release did not go out.** The build is fine, but 2 of 148 tests fail, and the script stops there. The shop still runs the version of yesterday, so nobody sees anything of it.

```
$ npm run release

> shop@4.12.0 release
> npm test && npm run build && node scripts/ship.mjs

 ✓ src/orders/find.test.ts (12 tests) 84ms
 ✓ src/checkout/form.test.tsx (31 tests) 412ms
 ✗ src/mail/thanks.test.tsx (6 tests | 2 failed) 5038ms
   ✓ says the number of the order 11ms
   ✗ has a link that is good for 30 days 5002ms
     → Test timed out in 5000ms.
   ✗ writes to the address in small letters 9ms
     → expected 'You@Example.com' to be 'you@example.com' // Object.is equality

 FAIL  src/mail/thanks.test.tsx > writes to the address in small letters
AssertionError: expected 'You@Example.com' to be 'you@example.com' // Object.is equality
 ❯ src/mail/thanks.test.tsx:58:27
     56|   const letter = await thanks(order({ mail: "You@Example.com" }))
     57|
     58|   expect(letter.to).toBe("you@example.com")
       |                          ^

 Test Files  1 failed | 22 passed (23)
      Tests  2 failed | 146 passed (148)
   Duration  9.71s

npm error Lifecycle script `release` failed with error:
npm error code 1
```

**Why**

1. **The link** asks the clock of a server on the internet, and there is none in the test. It waits 5 s and gives up.
2. **The address** is made small when an order is looked for, but not when the letter is sent. This one is a real fault: a customer who types "You@..." would get a link that does not open.

I can mend both in `src/mail/thanks.tsx`, about 6 lines. Then I run all tests again and start the release once more. Shall I?
