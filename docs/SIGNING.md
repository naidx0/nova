# Signing

What a Nova release signs, what it does not, and the release key.

## What is signed

Each release's `nova.json`: the manifest the updater reads (the version, the notes, and each platform's archive URL,
sha256 and size). `scripts/release.mjs` signs the line `nova-release-manifest-v1` followed by the exact bytes of
`nova.json` with Nova's release key (ed25519), and the release carries the signature as `nova.json.sig` beside it.

The app (`crates/seq-shell/src/update.rs`) checks that signature against the public keys in `RELEASE_KEYS` before it
reads the manifest, then checks the archive against the sha256 in those verified bytes. When a release does not verify,
the check is refused: the Updates card says "Nova found an update it could not verify, so it was not downloaded.",
offers nothing, and withdraws an update already downloaded and waiting for a restart. Releases tagged before 0.2.3
(`FIRST_SIGNED`) were published unsigned; they are dropped without a word.

## What is not

- The app is not code signed (no Apple Developer ID, no Authenticode), so the first open asks once (`docs/INSTALL.md`).
- The installers (`scripts/install.sh`, `scripts/install.ps1`) check only a sha256 published in the same place as the
  archive: whoever can change the release can change both.
- A feed can always withhold. Whoever controls it can stop offering updates or keep offering an older signed one;
  signing proves who made an update, not that it is the newest.
- It does not protect a computer that already runs malware.
- `.github/workflows/release.yml` signs nothing and publishes no `nova.json`, so the updater ignores what it publishes.
  `scripts/release-local.sh` builds and packs only; signing, tagging and publishing are the maintainer's.

## The release key

Made once, on the Mac that builds releases:

```
node scripts/release-key.mjs
```

It makes an ed25519 key pair in memory, hands the private key to `/usr/bin/security` on its standard input as the login
keychain item `nova-release-key` (account `nova`), and prints the public key. The private key is never a file, an
argument, an environment variable or a line on the terminal. It refuses when the item exists, unless `--replace`.

The public key goes into `RELEASE_KEYS`. A build whose list is empty refuses every update, and the test
`the_production_key_list_is_not_empty` fails until the key is there.

`node scripts/release.mjs <version>` reads the key from the keychain (macOS asks once, the first time, whether
`security` may use it), prints the version and every sha256 it is about to sign, signs, and refuses to go on when the
app it just built would not verify that signature.

## Rotation, loss and leaks

- The app accepts a manifest signed by any key in `RELEASE_KEYS`. To rotate, publish one release signed by the old key
  that lists both keys; sign the next ones with the new key and drop the old one from the list. `release-key.mjs` keeps
  one keychain item, so keeping two keys at once is left for the first rotation.
- Lost: no installed Nova accepts an update again, and people update with the installer. Make a new key with
  `--replace`, list it, and say so in the release notes.
- Leaked: whoever holds it can sign an update every installed Nova accepts. Publish at once a release signed by it that
  lists only a new key, and ask everyone to update; until they do, the leaked key still works for them.
