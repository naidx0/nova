# Nova Connect on Cloudflare

One Worker that runs both halves of Nova Connect on a free Cloudflare account:

- **The account server** (`seq-idd`): sign-in, machine attestation, admit, revoke and sign-out, with its tables in
  D1. Same calls, JSON and status codes as `crates/seq-idd`, so the app's Nova Connect setting works with it unchanged.
- **The relay** (`seq-relay/1`): the WebSocket relay of `crates/seq-relay`, as one Durable Object with hibernating
  sockets. It forwards sealed envelopes it cannot read, and holds a capped, expiring blind mailbox for keys that are
  offline.

It stores persons, hashed session tokens, hashed nonces and public machine keys. It never stores a private key, a
message in the clear or a provider credential.

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/naidx0/nova/tree/main/deploy/nova-connect)

## Set it up

1. **Deploy.** In Nova, open Nova Connect and select **Set up Nova Connect**, or click the button above. Follow
   Cloudflare's steps. It creates the Worker, the Durable Object and the D1 database. The Worker creates its own tables
   on its first request.
2. **Open your Worker's page.** When Cloudflare finishes, click **Visit** (top right) on the Worker's page in the
   dashboard. It opens `https://nova-connect.<your-subdomain>.workers.dev`.
3. **Click Open in Nova.** Nova asks whether to use this Nova Connect, checks it, and starts GitHub sign-in. Nothing is
   copied or typed. Until `GITHUB_CLIENT_ID` is set (below), Nova shows that one step and **Check again** instead.

**Your other computers join this same Worker. Never deploy a second one for them.** On a computer already signed in,
open Settings > Computers & Mesh > Add a device and click Copy link. On the new computer, open Nova Connect and paste
the link (or just enter the address, or the workers.dev subdomain alone), then sign in with the same account. Opening
this Worker's page on the new computer and clicking Open in Nova works too. If Cloudflare's deploy says the name
already exists, Nova Connect is already set up on your account: connect to it instead of renaming it.

The first person to sign in owns the Worker. Anyone else who tries is told "This Nova Connect belongs to someone else",
with a hint for the owner's own computers: sign in with the same account as on the first one.
Friends' chats still pass through the relay. To let a team sign in to one Worker, set `OPEN_SIGNUP` to `1`.

GitHub sign-in needs `GITHUB_CLIENT_ID`. Until it ships in `wrangler.toml`, set it yourself: on GitHub, open Settings >
Developer settings > OAuth Apps > New OAuth App. Any homepage and callback URL will do. Then select **Enable Device
Flow** and copy the app's **Client ID**. In the Cloudflare dashboard, open your Worker > Settings > Variables and
Secrets. Add `GITHUB_CLIENT_ID` with that value. The client ID is not a secret, and the device flow needs no client
secret.

To enter the address by hand instead, type it (or only the subdomain) in Nova Connect's field; Nova checks it first. To check the Worker, open
`https://nova-connect.<your-subdomain>.workers.dev/health`. The answer is `{"ok":true,"service":"nova-connect","auth":[...]}`,
where `auth` names the sign-ins set up: `"github"` once `GITHUB_CLIENT_ID` is set, `"google"` once `GOOGLE_CLIENT_ID` is.
Nova offers only those.

## Settings

| Variable | What it turns on |
|---|---|
| `GITHUB_CLIENT_ID` | GitHub sign-in (device flow). Without it, the GitHub calls answer "GitHub sign-in is not set up on this registry". |
| `GOOGLE_CLIENT_ID` | Google sign-in: `POST /v1/signin/google` checks Google ID tokens issued for this OAuth client ID. |
| `OPEN_SIGNUP` | `1` lets more than one person sign in. Otherwise the first person to sign in owns the Worker, and any other sign-in answers 403 "This Nova Connect belongs to someone else. If it is yours, sign in with the account you used on your first computer." |

A Google sign-in finds its account by Google's account ID (`sub`), which never changes. The first time, it joins the
account with the same email only when Google owns the address: Gmail, or a Workspace domain the token names in `hd`.
Any other address can pass to someone else while Google still calls it verified, so that sign-in gets an account of
its own, shown as `google:<id>`. `seq-idd` links by email alone.

Emailed sign-in codes need a mail server, which a Worker does not have. On this Worker, those two calls answer "Email
sign-in is not set up on this registry". To use emailed codes, run `seq-idd` instead.

## Routes

| Route | What answers |
|---|---|
| `GET /` | a page with one button, **Open in Nova**, that opens `sequence://connect/<host>` |
| `GET /add` | where an Add a device link (`/add#<invite>`) opens: **Open in Nova** hands the app `sequence://connect/<host>#<invite>`, and **Copy link** copies the link for Join. The invite stays in the fragment, which the browser never sends |
| `GET /health` | `{"ok":true,"service":"nova-connect"}` |
| `/v1/...` | the account server (`src/idd.js`) |
| WebSocket upgrade on any path | the relay (`src/relay.js`). Connect as `wss://nova-connect.<your-subdomain>.workers.dev`. |

The relay speaks `seq-relay/1`, the protocol of `seq_peer::ws` (see `crates/seq-relay/src/proto.rs`). The app's
peer-chat relay setting takes iroh relays, a different protocol, so do not enter this address there.

## Limits

These match the Rust servers except where noted. The relay allows 1024 rooms, 64 peers in a room and 4096 connections. A frame
can be up to 1.5 MiB, and each connection can send 200 frames and 4 MiB a second (bursts of twice that). Frames over
that budget are dropped, not answered. A connection must say hello
within 10 s and is closed after 120 s with no frames. The mailbox holds 64 envelopes and 8 MiB for each key, and 2048
envelopes and 64 MiB for each room, for up to 7 days. On join it pays out at most 16 envelopes or 1 MiB, then sends
the next batch 100 ms later. The byte caps, the byte rate and the paced payout are this Worker's own. `seq-relay`
keeps its mailbox in memory and caps only counts. Each client can start 20 provider
sign-ins a minute, and ask for 20 nonces a minute without signing in.

## Develop

```
npm test                 # node --test on in-memory D1 and Durable Object fakes; no network, no account
npx wrangler dev         # run it locally
npm run deploy           # deploy from this folder with your own Cloudflare login
```

When you change a call or a frame in `crates/seq-idd`, `crates/seq-id` or `crates/seq-relay`, make the same change
here.
