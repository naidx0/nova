# Connect shell API

The authenticated desktop bridge and foreground headless listener use the
[Connect wire contract](CORE-API.md#nova-connect). Each bridge owns one in-memory
`account::Login`. No provider credential or registry session is returned to the renderer.

| Rust call | Purpose |
|---|---|
| `login.signin_start(api, provider, email)` | Start GitHub Device Flow, Google Identity Services or an emailed code |
| `login.signin_poll(api, input, attempt, phase)` | Return `Signin::Pending` with the poll interval or GitHub readiness, or `Signin::Complete` with the enrolled account |
| `login.cancel_github(attempt)` | Retire the matching GitHub attempt through preparation |
| `login.registry_change(change)` | Retire any GitHub attempt and serialize sign-out or registry changes with enrollment |
| `account::refresh(api)` | Refresh the account, bind a newly active machine and refresh admitted keys and relay hints |
| `account_allow_linked(key)` | Check that this computer already links the pending key before signing its admission without a typed code |
| `account_admit(key, code)` | Refuse unless `code` is the key's 96-bit fingerprint as typed from the new computer (`account::check_code`), then sign an admission challenge |
| `account_revoke(key)` | Sign a removal challenge, end registry sessions for that key, unlink it and replace the local sealed device channels |
| `peers::connect::info(api, key)` | Measure a sealed round trip and read OS and provider names from the peer |
| `peers::connect::port_forward(api, key, port)` | Return an ephemeral loopback HTTP URL backed by a sealed TCP stream, for a port the other computer announced as a preview |
| `peers::connect::handoff(api, key, thread)` | Copy the text transcript to a continuable thread and return the acknowledged id |

The bridge refreshes active sessions every 30 seconds. A registry error clears Connect permissions.
Both endpoints also check the local signed device circle on every Connect request.
