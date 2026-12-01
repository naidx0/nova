"use strict";

/** Thrown when the API still answers 429 after every retry the vendor allows. */
class RateLimitedError extends Error {}

/** Send `request` through `send` and return the response. */
async function call(send, request, { sleep } = {}) {
  return send(request);
}

module.exports = { call, RateLimitedError };
