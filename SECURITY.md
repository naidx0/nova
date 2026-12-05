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
- New Pilots start at full autonomy (Full access) and act without asking: each agent runs on its own permissions, and
  Nova offers no mode to pick. A Read only Pilot only reads, every step of a friend's run asks you first, and when Nova
  can't ask you, the answer is no.
- An update installs only when Nova's release key signed its manifest and the archive matches the SHA-256 in it. The
  installers check a SHA-256 published beside the archive ([docs/SIGNING.md](docs/SIGNING.md)).

## Linking your computers by your GitHub account

Your computers signed in to the same GitHub account link to each other with nothing typed. Every other computer says
that one joined, with **Remove**. A computer you removed does not link by the account again on its own: the person at
it asks again by signing in to GitHub there, and that ask waits for a yes on another of your computers. The removal is
written on the account's list too, so a computer that never heard of it holds that computer out as well.

What it costs: whoever can sign in to the GitHub account, or holds its sign-in on any computer, can add a computer that
reads memory and runs agents on the others, with no click, until it is removed and the app's access is revoked on
GitHub. Hostile code holding the sign-in can list a new key; nothing short of a yes tells it from a new laptop. The
defence is the line with Remove on every computer. Whoever holds the sign-in can also clear the account's list of
removals. A removed computer keeps the sign-in until the app's access is revoked on GitHub, and with it can also mark
its own removal answered or write a removal of another computer: `yes` is a plain field anyone on the account can
write.
