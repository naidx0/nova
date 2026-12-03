# Security

## Report a vulnerability

Please don't open a public issue. Report it privately through GitHub: open this repository's **Security** tab and
choose **Report a vulnerability**. Only the maintainers see the report.

Include what you found, how to reproduce it, and the Nova version (Settings > General > Updates) and OS. We reply as
soon as we can, keep you posted while it's fixed, and credit you in the release notes if you want.

## Supported versions

Only the latest release gets fixes. Nova updates itself, so keep **Check automatically** on.

## What Nova promises

- Your secrets stay in your OS credential store, never in a file.
- Nova never reads an agent CLI's credential files or tokens; each CLI signs in with its own login.
- New Pilots start at full autonomy (Full access) and act without asking. A Pilot on Ask first asks before anything
  but a read, a team workspace's admin policy caps every Pilot in it, and when Nova can't ask you, the answer is no.
- An update installs only when Nova's release key signed its manifest and the archive matches the SHA-256 in it. The
  installers check a SHA-256 published beside the archive ([docs/SIGNING.md](docs/SIGNING.md)).
