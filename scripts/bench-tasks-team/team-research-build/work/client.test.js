"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { call } = require("./client.js");

test("a 200 comes back as it is", async () => {
  const res = { status: 200, headers: {}, body: "ok" };
  assert.deepEqual(await call(async () => res, { path: "/charges" }, { sleep: async () => {} }), res);
});

test("a 400 is not retried", async () => {
  let sent = 0;
  const res = await call(async () => { sent++; return { status: 400, headers: {}, body: "bad" }; }, {}, { sleep: async () => {} });
  assert.equal(res.status, 400);
  assert.equal(sent, 1);
});
