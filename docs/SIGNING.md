# Signing

What a Nova release signs, what it does not, and the release key.

## What is signed

Each release's `nova.json`: the manifest the updater reads (the version, the notes, and each platform's archive URL,
sha256 and size). `scripts/release.mjs` signs the line `nova-release-manifest-v1` followed by the exact bytes of
`nova.json` with Nova's release key (ed25519), and the release carries the signature as `nova.json.sig` beside it.

The app (`crates/seq-shell/src/update.rs`) checks that signature against the public keys in `RELEASE_KEYS` before it
reads the manifest, then checks the archive against the sha256 in those verified bytes. When a release does not verify,
the check is refused: the Updates card says "Nova found an update it could not verify, so it was not downloaded.",
offers nothing, and withdraws an update already downloaded and waiting for a restart. A start puts in place only an
update the starting build would itself take: signed by a key it lists, and newer than it. A failing release tagged with a whole version before 0.2.3 (`FIRST_SIGNED`), published
before signing began, is dropped without a word; any other tag on a failing release is refused.

## What is not

- The app has no Apple Developer ID or Authenticode signature, so the first open asks once (`docs/INSTALL.md`). The
  Mac bundle is signed ad hoc (`desktop/package.mjs`): packaging changes Electron's bundle, and a bundle whose signature
  no longer matches made macOS ask again about `sequence` and `seq-bridge`. `scripts/install.sh` and the in-app update
  clear the quarantine flag from the app they move in.
- The installers (`scripts/install.sh`, `scripts/install.ps1`) check only a sha256 published in the same place as the
  archive: whoever can change the release can change both.
- A feed can always withhold. Whoever controls it can stop offering updates or keep offering an older signed one, and
  removing `nova.json` from a release withholds it (installs skip such a release, as 0.1.x has none) and installs
  nothing. Signing proves who made an update, not that it is the newest.
- It does not protect a computer that already runs malware.
- `.github/workflows/release.yml` signs nothing and publishes no `nova.json`, so the updater ignores what it publishes.
  `scripts/release-local.sh` builds and packs only; signing, tagging and publishing are the maintainer's.

## The release key

Made once, on the Mac that builds releases:

```
node scripts/release-key.mjs
```

It makes an ed25519 key pair in memory, hands the private key to `/usr/bin/security` on its standard input as the login
keychain item `nova-release-key` (account `nova`, its comment the public key), and prints the public key once the item
carries it (read from the item's attributes, never its secret, so macOS asks nothing). The private key is never a file,
an argument, an environment variable or a line on the terminal. It refuses when the item exists, unless `--replace`.

The public key goes into `RELEASE_KEYS`. A build whose list is empty refuses every update, and the test
`the_production_key_list_is_not_empty` fails until the key is there.

`node scripts/release.mjs <version>` reads the key from the keychain (macOS asks once, the first time, whether
`security` may use it), prints the version and every sha256 it is about to sign, signs, and refuses to go on when the
app it just built would not verify that signature. A release is always tagged `v<version>`, its version three whole
numbers without a leading zero (release.mjs refuses any other): a later `FIRST_SIGNED` makes history only of a tag of that
form.

## Rotation, loss and leaks

A build trusts the keys in `RELEASE_KEYS` and treats a failing release tagged before `FIRST_SIGNED` as history: those
two constants are all that moves.

- Rotation, in two releases (`a_rotation_as_signing_md_gives_it_ends_with_installs_that_update` walks it):
  1. `node scripts/release-key.mjs --item nova-release-key-2` makes the new key beside the old one. Add its public key
     to `RELEASE_KEYS` and publish the next release as usual, signed by the old key: installs take it and trust both.
  2. For the release after, drop the old key, set `FIRST_SIGNED` to this release's version (what the old key signed is
     history to it), and sign with `node scripts/release.mjs <version> --item nova-release-key-2`, as every release
     after it.
  An install that has not taken the first by the time the second is out is refused on every check and updates once with
  the installer, so leave time between the two.
- Lost: no install accepts an update again. Make a new key (`--replace` if the old item is still there), list only it,
  set `FIRST_SIGNED` to the next release's version, and say in its notes that it is installed with the installer; later
  releases update as before.
- Leaked: rotate at once, the second release right after the first. Until an install takes the second, the leaked key
  can still sign an update it accepts. Nearly every install has not taken the first by then: it is refused on every
  check and offered nothing, and updates once with the installer, as after a lost key. Both releases' notes say so (the
  rotation test walks this order too).
