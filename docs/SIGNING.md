# Signing the Windows build

Status, Oct 26 2026: **nothing is signed and nothing has been bought.** This page lists the options and recommends one.

## What the CI does today (all local, no secrets)

- `.github/workflows/ci.yml` runs rustfmt, clippy, `cargo test --workspace` and `npm test` on each OS. It has no signing step
  and no signing secrets.
- `app/src-tauri/tauri.windows.conf.json` builds an NSIS installer (`bundle.targets: ["nsis"]`, WebView2 by download
  bootstrapper). It has no `certificateThumbprint`, `signCommand` or `timestampUrl`, so `tauri build` leaves the exe, the
  `seqd` sidecar and the installer unsigned.
- The checks against the release exe (`scripts/verify.mjs real`, `scripts/measure-footprint.ps1`) run it unsigned.

## Options

| Option | Cost | What users see | Notes |
|---|---|---|---|
| Unsigned, earn SmartScreen reputation | $0 | "Windows protected your PC", then *More info → Run anyway*. The prompt fades only as a file hash gets enough downloads, and it starts over with every new build. | Fine for testers. Each release resets reputation, so the public keeps seeing the warning. |
| **SignPath Foundation (free for OSS)** | $0 | Signed by "SignPath Foundation", an OV certificate. SmartScreen reputation builds on the certificate across releases. | The repo must be public under an OSI license (Cargo.toml says MIT; add a LICENSE file), with no proprietary parts, actively maintained and already released. MFA on the repo, a published code-signing policy, and one manual approval per release in SignPath. A GitHub Actions connector exists. The publisher name is SignPath Foundation, not ours. |
| Azure Artifact Signing (formerly Trusted Signing) | Basic $9.99/month (5,000 signatures, then $0.005 each); Premium $99.99/month. Billed for the full month from account creation. | Signed with our own verified name. Certificates last 3 days and renew automatically. SmartScreen reputation follows the verified identity. | Needs identity validation (an organization, or an individual in the eligible countries). Integrates through `signtool` and the `Azure.CodeSigning.Dlib` client, which Tauri can call with `bundle.windows.signCommand`. |
| Self-signed certificate | $0 | Still "Unknown publisher" and SmartScreen on every other machine. Trusted only where we import the certificate into Trusted Root / Trusted Publishers. | Useful only for our own machines or a managed fleet (for example installing an MSIX locally). It does not help the public. |
| Classic OV/EV certificate from a CA | Roughly $200 to $600 a year, on a hardware token or cloud HSM | Signed with our name. Since 2024, EV no longer skips SmartScreen; reputation still builds. | More cost and key handling than Artifact Signing, for no gain here. |

## Recommendation

1. **Now:** ship unsigned to testers, and say in the download notes that SmartScreen will warn ("More info → Run anyway").
2. **For a public release:** apply to the **SignPath Foundation** if the repo goes public under MIT. It is free, the key stays
   on their HSM, and reputation carries across releases. If the code stays private, or the publisher has to read as our own
   name, use **Azure Artifact Signing Basic** ($9.99/month).
3. Skip self-signed except for internal machines.

## When we turn it on (not done; it needs the owner's yes and, for Azure, a purchase)

- Add `bundle.windows.signCommand` to `tauri.windows.conf.json`. Tauri signs the app exe, the sidecar and the NSIS installer
  through it, for example `signtool sign /fd SHA256 /tr http://timestamp.acs.microsoft.com /td SHA256 /dlib <Azure.CodeSigning.Dlib.dll> /dmdf metadata.json %1`
  for Azure, or the SignPath GitHub action on the built artifacts.
- Add a release-only job to CI. The pull-request jobs above stay unsigned and need no secrets.

## Free signing options, checked Oct 26 2026

Searched Oct 26 2026. "Verified" means a Microsoft or SignPath page said it; "unverified" means a third party said it or I could not open the official page.

| Option | Cost | Checked |
|---|---|---|
| SignPath Foundation | $0 | Verified from SignPath's open source page: OSI license with no commercial dual licensing, no proprietary parts, actively maintained, already released, an automated build with origin verification, and a code signing policy on the project home page. The publisher reads "SignPath Foundation". Unverified: the current application form (https://signpath.org/apply.html did not open from here). Pages: https://signpath.org/terms, https://docs.signpath.io/origin-verification |
| Microsoft Store (MSIX) | $0 for an individual | Verified from the Windows developer blog (Sep 10 2025): individual registration has no fee and needs no card, only a Microsoft account and ID with a selfie. Company accounts pay $99 once. Microsoft hosts, signs and updates an MSIX app for free. https://blogs.windows.com/windowsdeveloper/2025/09/10/free-developer-registration-for-individual-developers-on-microsoft-store/ . Unverified: our Tauri build makes an NSIS installer, not an MSIX, and I did not check Tauri's MSIX support or Store review rules for an agent that runs CLIs. |
| Azure Artifact Signing | $9.99 a month | Not free. Price from Microsoft's product page, region list from the quickstart (https://learn.microsoft.com/azure/artifact-signing/quickstart). Unverified: a third party says individuals qualify only in the US and Canada. |
| Unsigned | $0 | Works today; SmartScreen warns on every new build. |

Recommendation for a solo owner paying nothing:

1. Keep shipping unsigned to testers until the repo is public.
2. Make the repo public under MIT, add a `LICENSE` file and a code signing policy page, then apply to SignPath Foundation. This is the only free path that keeps the NSIS installer.
3. Try the Microsoft Store only if we want an MSIX; it is a second packaging target and I have not checked it.

Next step for the owner: decide whether the repo may be public, and whether "SignPath Foundation" as the publisher name is acceptable. If yes, the repo needs `LICENSE`, a policy page, MFA on the GitHub account, and a CI job on a GitHub-hosted runner that builds the release and uploads it to SignPath.
