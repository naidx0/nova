# Payments API v3: integration guide

## Authentication

Every request carries the merchant key in the `Authorization` header. Keys are issued in the dashboard.

## Idempotency

Send an `Idempotency-Key` header on every POST. A repeated key within 24 hours returns the first response.

## Errors

| Status | Meaning |
|---|---|
| 400 | The request is malformed. Do not retry. |
| 401 | The key is missing or revoked. Do not retry. |
| 409 | The idempotency key was reused with a different body. Do not retry. |
| 429 | Too many requests. See "Rate limits". |
| 5xx | A server fault. Retry with your own policy. |

## Rate limits

Version 2 sent a `Retry-After` header in seconds on a 429. **Version 3 no longer sends `Retry-After`.**

In version 3 a 429 response carries `X-RateLimit-Reset-Ms`: the number of milliseconds to wait before the next
attempt. Wait exactly that long, then send the same request again.

A client retries a 429 at most **4 times** (5 attempts in all). If the fifth attempt is still a 429, the client stops
and reports the request as rate limited; it must not keep retrying.

Any other status, success or error, ends the call at once and is returned to the caller as it is.

## Webhooks

Webhook bodies are signed with the endpoint secret; verify the `Signature` header before trusting a body.
