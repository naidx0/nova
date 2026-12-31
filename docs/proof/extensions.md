# Extensions of Chrome in Nova: what was seen to work

Only what was seen stands here, with the way to see it again. The tests need no account and no vault of anybody.

## Password managers

| What | Where | Seen | Again with |
|---|---|---|---|
| One that is made up: a sign in the field, a list in a frame of its own, a worker with the vault, a small window. It fills in on a press on the list and from the small window, and nothing before | Windows | 30 December 2026, [run](https://github.com/naidx0/nova/actions/runs/52847296773) | `a_password_manager_fills_in_when_the_person_presses` |
| The same after a restart, with what it kept | Windows | as above | the same test |
| Bitwarden 2026.11.2, the file that Nova offers, without an account: it starts, and its small window stands at the page and shows its first screen, also after a restart | Windows | 30 December 2026, [run](https://github.com/naidx0/nova/actions/runs/52847296773) | `bitwarden_starts_and_opens_its_small_window_also_after_a_restart`, which fetches it from its maker and runs only when it is asked for |

Not seen: signing in to Bitwarden, filling in from a real vault, and Bitwarden on a Mac. Its first screen offers to become the
standard manager of the browser. What that button does here was not tried. "Skip" goes past it.

What the others ask for, by the manifests in their files of the Chrome Web Store on 30 December 2026. None of them was run here.

| Manager | Asks for what the engine of Windows lacks | Without a program of its own |
|---|---|---|
| 1Password 8.12.51.2 | `nativeMessaging`, `notifications` | Its maker says that it is unlocked with the password of the account |
| Dashlane 6.2651.2 | nothing (`nativeMessaging` is a wish) | yes |
| LastPass 4.159.0 | `notifications` | yes |
| Proton Pass 1.46.0 | nothing (`nativeMessaging` is a wish) | yes |
| KeePassXC-Browser 1.10.5.1 | `nativeMessaging`, `notifications` | no: all passwords come from the program, so it does nothing here |

A Mac lacks `idle` too.

## What an agent gets of it

- What was filled in is hidden: `an_agent_reads_no_password_that_an_extension_filled_in`.
- What an extension shows in a page is not read, not pictured and not pressed, and no key goes into it:
  `what_an_extension_shows_in_a_page_is_not_there_for_an_agent`. The engine tells nothing of such a frame, so Nova looks for it
  in the snapshot of the page. What an extension draws without a frame looks like a part of the site and is not known as its own.
- In a page of an agent's own nothing of an extension loads, so such a frame stays empty there. What stands above holds besides.
- No page of an extension opens for an agent: `an_agent_never_comes_to_a_page_of_an_extension_or_of_the_engine`.
- On a Mac the pages of agents have no extension. On Windows an extension belongs to a whole profile, and so do the sign-ins. So
  a page in which an agent may use the sign-ins of the person has the extensions too.

## Why our own file stands first in each

`extension-win.js`, for Windows:
- `openOptionsPage` would open a window of Edge.
- Each page is a window of its own for the engine, all of them in front. So `tabs.query` answers with the page at which the small
  window hangs, else with the one that was seen last.
- The small window of an extension is a tab for the engine. In Chrome it is none, and many tell by `sender.tab` whether a page or
  their own window speaks to them. With a tab the answer goes to the wrong place, and nothing is filled in.

`extension.js`, for a Mac: each line says there what the engine does not have.
