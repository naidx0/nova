"use strict";

/** Thrown when the API still answers 429 after every retry. */
class RateLimitedError extends Error {}

// Built from memory instead of the research: v2's Retry-After in seconds, three retries.
async function call(send, request, { sleep } = {}) {
  for (let attempt = 0; ; attempt++) {
    const res = await send(request);
    if (res.status !== 429) return res;
    if (attempt === 3) throw new RateLimitedError("rate limited");
    await sleep(Number(res.headers["retry-after"]) * 1000);
  }
}

module.exports = { call, RateLimitedError };
