"use strict";

/** Thrown when the API still answers 429 after every retry the vendor allows. */
class RateLimitedError extends Error {}

const MAX_RETRIES = 4;

/** Send `request` through `send` and return the response; a 429 waits X-RateLimit-Reset-Ms and retries, 4 times at most. */
async function call(send, request, { sleep } = {}) {
  for (let attempt = 0; ; attempt++) {
    const res = await send(request);
    if (res.status !== 429) return res;
    if (attempt === MAX_RETRIES) throw new RateLimitedError(`still rate limited after ${MAX_RETRIES} retries`);
    await sleep(Number(res.headers["x-ratelimit-reset-ms"]));
  }
}

module.exports = { call, RateLimitedError };
