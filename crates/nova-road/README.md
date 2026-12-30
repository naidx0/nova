# Connect a host and a window

## The native window

Use the engine as the single owner of the device. There is no store to open and no endpoint to bind in the window.

```rust,ignore
// In the host branch of main, after consuming "host".
return nova_host::program_with_door(args, nova_road::host);
```

```rust,ignore
// On this computer. Wait for the local engine to start before asking it.
let control = nova_road::Control::of(&data)?;
let offer = control.invite().await?; // Show offer.link() separately from offer.digits().
control.cancel().await?; // When the sheet closes without pairing.
```

```rust,ignore
// On another computer. The digits and link are inputs to the sheet only.
let id = control.pair(link, digits).await?;
let (up, down) = nova_link::connect(control.road(id), "window");
```

Drop the digits promptly. Never save them in window state, logs, URLs or the clipboard. Keep the local connection. Give each outgoing device a separate talk with its own `up` and `down`. Use `peer.id.to_string()` as the stable route. On the next start, get `control.devices().await?` and start the outgoing talks again. A device with only `incoming` may visit us. The reverse needs a separate invitation. To end both directions, call `control.remove(peer.id).await?` and close its talk. Surface an error and offer a retry if the system store cannot save a removal.

Only the local engine listens for these requests. Its control socket or pipe inherits the local account check. The engine starts the network endpoint on first use or when it already has a profile. The profile file names a slot in the system store. The identity and grants live in that store. A fresh `--pretend` engine uses only memory, no IP sockets and public relays. Its pairings last until the engine exits.

On startup the engine asks about each interrupted final write in the background. If a network timeout ends the check, it takes another turn after the other waiting devices. A refusal ends the check. No digits survive or get replayed. A grant appears in the next device list only after that host confirms it. A host that never accepted the proof, or took the window out, requires a fresh invitation.

## Bring your own endpoint

Open one profile per device. The owner of its key store must be the only writer. Ask for the profile off the drawing thread. If the system denies access, report the error. Never substitute an empty store. Keep the resulting device alive across connects.

```rust,ignore
let store = std::sync::Arc::new(nova_road::SystemStore::new("nova.road.v1", profile, folder)?);
let device = nova_road::Identity::open(store)?.online(nova_road::RelayMode::Default).await?;
```

Pass `Some(Box::new(device.door()))` to `nova_host::run_with_door`. That leaves the local door open too. Use `device.invite().await?` when the person asks to add a device. Show `link()` and `digits()` separately. Never log them. Cancel an unused invitation with `device.cancel()?`. A new offer replaces it. A device code lasts ten minutes. A guest code for one thread lasts three minutes. Each works once and allows three tries.

On the window, call `let road = device.pair(link, digits).await?` and immediately hand it to `nova_link::connect(road, "window")`. Drop the digits. On later starts call `device.road(host_id)?`. A window does not grant the host permission to come back the other way. `device.devices()?` lists each peer and both directions. Removing one with `device.remove(id).await?` closes all of its streams. Report a failed store write and retry before closing the host.

The link names an endpoint and an invitation. It does not supply a server to contact. Both ends use their configured relay set, which can be replaced with `RelayMode::custom`. No public address directory gets a new record. The public relay test uses only temporary identities and invented turns. No real agent is needed for any test here.

If an interruption splits the last write in two, call `device.pending()?` on reopening or reconnecting. For each id, `device.resume_pair(id).await` asks that authenticated host to confirm its existing grant. No new grant can result. A pending id alone never opens a road. If the host did not finish, the person may ask for a new invitation. Removing the id also discards the pending request.

For a durable installation, use `Identity::in_folder(store, private_folder)` with a unique private folder for that store. The managed engine does this. A pending removal leaves only an empty stop file named by a public fingerprint until it is written back to the store. An unreadable stop list prevents the engine from accepting devices. Keep reporting a failed removal and offer to retry it. The bare `Identity::open` is suitable where the caller already handles failed writes or the identity is temporary.

## Phone page

Build with `python3 crates/nova-road/phone.py` from the workspace root. It needs the wasm32-unknown-unknown target, clang with WebAssembly support and the wasm-bindgen CLI matching the lockfile. The static output under the Cargo target folder is `road-web`.

Use a trusted secure origin, no third-party scripts and one tab per profile. Enter the invitation link and the six digits separately. Unlocking requires a platform passkey with the WebAuthn PRF extension. The worker saves a protected device profile and the desk's work to IndexedDB. An unsupported or inaccessible key store stops pairing. On reopening use the same origin and passkey. Clearing that site's storage loses its unsent drafts and pairing. Remove the lost device at the host. The page has no remote control interface, no listener and no personal credentials in the test driver.
