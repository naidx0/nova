# Your mailbox

Private to naidx0/codeforge. Before any public copy (a Deploy to Cloudflare template repo), review it for secrets
and account IDs.

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/naidx0/sequence-mailbox)

A message to you is never lost while your computer is off. When a friend's message cannot reach your computer, their
app drops it here, sealed for your computer's key. Your app picks it up the next time it starts and stays connected
while it runs, so new mail arrives at once.

It runs on your own Cloudflare account, on the free Workers plan. Nobody else hosts it, and nothing here can read a
message.

## What it can see

- It stores only sealed envelopes. Each one is locked for one computer's key; only that computer can open it.
- It sees which keys drop mail for which key, when, and how big. It never sees a word of a message.
- Only keys you listed can drop mail. Your app signs that list; a stranger's drop is refused.
- Only your computer can take your mail: it signs a fresh challenge each time it connects.
- Mail it keeps is gone after 30 days, and there is a limit on how much it keeps.

If this Worker or Cloudflare were broken into, the intruder would get ciphertext for keys they do not have.

## Set it up

1. Turn on "Keep messages while you're away" in Settings > Devices. It opens this page; press Deploy to Cloudflare above.
2. Sign in to Cloudflare (or make a free account) and connect GitHub when it asks. Cloudflare copies this folder into a
   repository in your GitHub account and deploys it to your account.
3. Copy the address it shows (`https://sequence-mailbox.<you>.workers.dev`) and paste it into the app.

The app checks the address, signs your list of keys, and turns the mailbox on. To stop, press Turn off: the app wipes
your mail and your list here.

## Protocol: `seq-mailbox/1`

Keys are ed25519 public keys as 64 lowercase hex characters. Signatures are ed25519 as 128 lowercase hex characters.
Times are Unix milliseconds. Every request and reply body is JSON; a refusal is `{"error":"<code>"}` with the
status and code the tables name.

| Route | What it does |
|---|---|
| `GET /` | `200 {"proto":"seq-mailbox/1"}` |
| `PUT /m/<owner>/allow` | store the owner's signed list of keys that may drop |
| `POST /m/<owner>/drop` | keep one sealed envelope for the owner |
| `GET /m/<owner>/ws` | the owner's WebSocket: pickup and live push |

One SQLite-backed Durable Object per owner key keeps that owner's list and mail. A second small object keeps who
claimed this Worker.

### What is signed

The signed bytes are UTF-8:

| What | Bytes |
|---|---|
| list | `seq-mailbox/v1/allow\n` + the list text exactly as sent |
| drop | `seq-mailbox/v1/drop\n` + owner + `\n` + id + `\n` + at (decimal) + `\n` + SHA-256 hex of the decoded data |
| pickup | `seq-mailbox/v1/pickup\n` + owner + `\n` + nonce |

### The list

`PUT /m/<owner>/allow` with `{"list":"<text>","sig":"<hex>"}`, signed by `owner`. The text parses as
`{"v":1,"owner":"<hex>","ver":<n>,"keys":["<hex>",...],"owners":["<hex>",...],"at":<ms>}`.

- `keys` may drop mail for this owner (at most 1024).
- `owners` matters only for the key that claimed this Worker: other keys that may keep a mailbox here too (the
  person's other computers, or a team's people), at most 256.
- `ver` must be higher than the stored list's, so an old list cannot come back.
- The first list ever stored claims the Worker for its owner, unless the `OWNER` variable names the owner already.
  After that, a list is stored only for the claimer or a key in the claimer's `owners`.

Replies: `200 {"ver":n}`; `400 bad_request`; `403 bad_sig`; `403 not_owner`; `409 stale`.

### A drop

`POST /m/<owner>/drop` with `{"from":"<hex>","id":"<hex>","at":<ms>,"data":"<base64>","sig":"<hex>"}`, signed by
`from`. `id` is 32 to 64 hex characters, `data` is standard base64 with padding.

Checked in this order:

| Reply | When |
|---|---|
| `404 no_mailbox` | this owner has no list here |
| `400 bad_request` | a field is missing or malformed |
| `403 not_allowed` | `from` is not on the owner's list |
| `403 bad_sig` | the signature does not verify |
| `400 bad_time` | `at` is more than 10 minutes from the Worker's clock |
| `413 too_large` | the decoded data is over 1,114,112 bytes |
| `200 {"kept":true}` | the id is kept already, or was taken in the last 20 minutes (a resend or a replay) |
| `429 slow_down` | `from` dropped more than 120 times in the last minute |
| `429 full` | the box holds 1024 envelopes or 64 MiB, or 256 from `from` |
| `200 {"kept":true}` | kept, and pushed at once to the owner's open connection |

### Pickup

`GET /m/<owner>/ws` with `Upgrade: websocket` (`404 no_mailbox` without a list, `426` without the upgrade).

1. The Worker sends `{"t":"challenge","nonce":"<32 hex>","proto":"seq-mailbox/1"}`.
2. The owner answers within 30 seconds with `{"t":"auth","sig":"<hex>"}`. A nonce is good for one answer: a wrong or
   late answer, or any other message first, gets `{"t":"error","code":"auth"}` and the socket closes.
3. The Worker sends `{"t":"ready"}`, then everything kept, oldest first, as
   `{"t":"mail","items":[{"id","from","at","data"}, ...]}` (at most 64 items or 768 KiB of data a message). New mail
   comes the same way the moment it is dropped.
4. The owner sends `{"t":"ack","ids":[...]}` once it has kept what it took; those are deleted. Mail not acked comes again
   on the next connection.
5. `{"t":"wipe"}` deletes this owner's list and mail and closes the socket.

`{"t":"ping"}` is answered `{"t":"pong"}` without waking the object (WebSocket hibernation), and so are protocol pings.
Nothing in the Worker runs on a timer except one alarm that deletes mail past 30 days.

## Free plan

It fits the Workers Free plan: a drop is one Worker request and one Durable Object request, and an idle connection
costs nothing while the object hibernates. On the Free plan, past a daily limit a call fails until the limit resets;
nothing is billed.

## Test

`npm ci` then `npm test` runs the Worker in workerd (Miniflare, pinned) on this computer: no Cloudflare account, no
network.
