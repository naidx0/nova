# payments-client

A thin client for the vendor's payments API. `call(send, request, { sleep })` hands the request to `send` (the
transport) and returns the response, `{ status, headers, body }`, with header names in lower case. `sleep(ms)` is
injected so tests never wait on a real timer.

The vendor's documentation is in `docs/vendor/`. When the API asks the client to slow down, the client must do what
the vendor documents, and nothing else.

Run the tests with `node --test`.
