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

## Signing on Windows

On a Windows PC, `scripts/release.mjs` reads the same key from Windows Credential Manager: the generic credential
`nova-release-key` (user `nova`), whose password is the seed's 64 hex characters. `scripts/release-cred.ps1` reads it
with `CredReadW` and hands it to release.mjs on a pipe, never as a file, an argument or a line on the terminal. Nothing
in CI holds it.

Store it once, at the PC itself:

1. On the Mac, show the seed (macOS asks whether `security` may use the item):
   `security find-generic-password -s nova-release-key -a nova -w`
2. On the PC, in PowerShell, run `cmdkey /generic:nova-release-key /user:nova /pass` with no value after `/pass`. It
   asks for the password: type the 64 characters, then Enter. `/pass:<seed>` would put the seed in the shell's
   history and the process list. Do not move the seed through a file, a message or a synced clipboard.
3. Clear the Mac's terminal and close its window.
4. Check that the PC holds it without showing it: `cmdkey /list:nova-release-key` names `nova-release-key`, type
   Generic, user `nova`.

A wrong character is caught before anything is signed: release.mjs refuses a password that is not 64 hex characters,
and a key that is not in `RELEASE_KEYS`. For a rotation, store the new key's seed the same way as
`nova-release-key-2`, then sign with `--item nova-release-key-2`.

Then, at the PC's own desktop and in PowerShell:

```
node scripts/release.mjs <version> --mac-dir <dir> --win-dir <dir>
```

`--mac-dir` names a folder holding `Nova-aarch64-apple-darwin.zip` (and any other Mac archives), and `--win-dir` one
holding `Nova-x86_64-pc-windows-msvc.zip`. Take them from the Mac's `dist-release/` or from a `release.yml` run.
release.mjs refuses to run on Windows without `--mac-dir`, because only a Mac builds those archives. It writes
`dist-release/` as on the Mac, with `SHA256SUMS` and each `.sha256` written as `<sha256>  <name>` lines with LF line
endings, the same bytes as on the Mac. It then signs, and prints the publish command for PowerShell: the draft is made
public (`if ($LASTEXITCODE -eq 0)`) only when every file is up.

A session over ssh signed in with a key has no credential store. There, release.mjs refuses with error 1312: run it
at the computer itself.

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

### Windows-only builds

For a release with no Mac build, use a fresh output directory and a Windows archive built from the release commit.

    node scripts/release.mjs <version> --windows-only --win-dir <archives> --out <empty-directory>

Only the Windows archive goes into the signed manifest. Keep the printed `--latest=false` when publishing.
The desktop updater reads the releases list by platform. The shared latest links must still serve all installers.
Pin `NOVA_VERSION` in the Windows installation instructions for this release.
