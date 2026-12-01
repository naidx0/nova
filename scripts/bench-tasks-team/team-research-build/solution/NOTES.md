# Rate limits (docs/vendor/payments-api.md)

- v3 sends `X-RateLimit-Reset-Ms` on a 429: milliseconds to wait. `Retry-After` is no longer sent.
- Retry a 429 at most 4 times (5 attempts), then report the request as rate limited.
- Any other status ends the call and is returned as it is.
