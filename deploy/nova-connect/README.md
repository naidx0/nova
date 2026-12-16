# Nova Connect on Cloudflare

One Worker that runs both halves of Nova Connect on a free Cloudflare account:

- **The account server** (`seq-idd`): sign-in, machine attestation, admit, revoke and sign-out, with its tables in
  D1. Same calls, JSON and status codes as `crates/seq-idd`, so the app's Account server setting works with it unchanged.
- **The relay** (`seq-relay/1`): the WebSocket relay of `crates/seq-relay`, as one Durable Object with hibernating
  sockets. It forwards sealed envelopes it cannot read, and holds a capped, expiring blind mailbox for keys that are
  offline.

It stores persons, hashed session tokens, hashed nonces and public machine keys. It never stores a private key, a
message in the clear or a provider credential.

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/naidx0/nova/tree/main/deploy/nova-connect)

## Set it up

1. **Deploy.** Click the button above and follow Cloudflare's steps. It creates the Worker, the Durable Object and
   the D1 database. The Worker creates its own tables on its first request.
2. **Turn on GitHub sign-in.** On GitHub, open Settings > Developer settings > OAuth Apps > New OAuth App. Any homepage
   and callback URL will do. Then select **Enable Device Flow** and copy the app's **Client ID**. In the Cloudflare
   dashboard, open your Worker > Settings > Variables and Secrets. Add `GITHUB_CLIENT_ID` with that value. The client
   ID is not a secret, and the device flow needs no client secret.
3. **Use it.** In Nova, open Nova Connect > Account server. Enter `https://nova-connect.<your-subdomain>.workers.dev`,
   then select Save and sign in with GitHub.

To check it, open `https://nova-connect.<your-subdomain>.workers.dev/health`. The answer is
`{"ok":true,"service":"nova-connect"}`.

## Settings

| Variable | What it turns on |
|---|---|
| `GITHUB_CLIENT_ID` | GitHub sign-in (device flow). Without it, the GitHub calls answer "GitHub sign-in is not set up on this registry". |
| `GOOGLE_CLIENT_ID` | Google sign-in: `POST /v1/signin/google` checks Google ID tokens issued for this OAuth client ID. |

Emailed sign-in codes need a mail server, which a Worker does not have. On this Worker, those two calls answer "Email
sign-in is not set up on this registry". To use emailed codes, run `seq-idd` instead.

## Routes

| Route | What answers |
|---|---|
| `GET /health` | `{"ok":true,"service":"nova-connect"}` |
| `/v1/...` | the account server (`src/idd.js`) |
| WebSocket upgrade on any path | the relay (`src/relay.js`). Connect as `wss://nova-connect.<your-subdomain>.workers.dev`. |

The relay speaks `seq-relay/1`, the protocol of `seq_peer::ws` (see `crates/seq-relay/src/proto.rs`). The app's
peer-chat relay setting takes iroh relays, a different protocol, so do not enter this address there.

## Limits

These are the same as the Rust servers. The relay allows 1024 rooms, 64 peers in a room and 4096 connections. A frame
can be up to 1.5 MiB, and each connection can send 200 frames a second (bursts of 400). A connection must say hello
within 10 s and is closed after 120 s with no frames. The mailbox holds 64 envelopes for each key and 2048 for each
room, for up to 7 days. Each client can start 20 provider sign-ins a minute.

## Develop

```
npm test                 # node --test on in-memory D1 and Durable Object fakes; no network, no account
npx wrangler dev         # run it locally
npm run deploy           # deploy from this folder with your own Cloudflare login
```

When you change a call or a frame in `crates/seq-idd`, `crates/seq-id` or `crates/seq-relay`, make the same change
here.
