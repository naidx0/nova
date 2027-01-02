# Nova without a window

For a Linux server, or a spare computer that stays on, with a 64-bit x86 or ARM processor. The agents run there, and you use Nova on your own Mac or Windows computer: you start sessions, watch them live, answer their questions and get the results. They keep working while your own computer sleeps.

## Install it

As a regular user on that computer, never as root:

```sh
curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install-server.sh | sh
```

Then connect it:

```sh
nova pair
```

It shows a link and a six-digit code. In Nova on your own computer, open Connections, click "Add a computer", then "I have a code", and enter both. They work once, for ten minutes, with up to three attempts. After that, choose this computer when you start a session.

If the shell can't find `nova`, use the full path that the installer printed.

Each agent needs its own app and its own sign-in on that computer, as it does without Nova.

## The commands

| | |
|---|---|
| `nova start` | Starts Nova, now and whenever the computer starts |
| `nova stop` | Stops Nova until you start it again |
| `nova status` | Shows its status, running sessions and where it stores data. The exit code is 0 if it is running, 3 if not |
| `nova pair` | Connects another computer |
| `nova computers`, `nova forget <computer>` | Lists the computers that have access, and removes one |
| `nova log` | Shows the log. It also says when a connection to another computer came or ended, and why |
| `nova update`, `nova updates on` or `off` | Checks for updates now, or turns automatic updates on or off |
| `nova off` | Uninstalls Nova. Your data and keys stay. With `--work` they are deleted too |

## What to know

**Questions wait.** An agent's questions appear on your own computers. If nobody answers, it waits. Nothing on the server ever says yes for you.

**Updates install automatically.** You can also update the server from your own computer: Settings, General, Computers. Nova shows what is still running on the server and interrupts nothing unless you click "Update now".

**No open ports.** The server connects out to a relay, and so does your computer. Traffic between them is end-to-end encrypted, so the relay can't read it. You don't need to change your firewall. The server needs HTTPS access to the internet.

**The keys** your computers identify each other with are stored in the system's credential store if that user has one. Most servers don't. Then they are stored in a file that only this user can read, and Nova tells you so. If there is a credential store and it is locked, Nova doesn't start: unlock it, or use the file with `nova start --keys-in-file`. If the credential store is unlocked, the keys move to the file and your computers stay connected. If it is locked they can't, and you have to connect your computers again. After a restart of the computer, Nova waits until the credential store is unlocked.

**Anyone who is paired can do what that user can do there.** Create a user for Nova that only has access to what the agents need. If you lose one of your computers, run `nova forget` on the server. That ends its connection immediately.

**Starting with the computer** needs systemd. `nova start` sets up a service for that user, without a password. If that doesn't work, Nova tells you, and you have to start it yourself after each restart of the computer. Until then, a second small Nova process restarts it if it stops unexpectedly. If another program already has a service called nova, Nova leaves it alone.

**An update** is only installed if it is signed with our key. It waits until no session is running. If the new version doesn't start, or crashes early three times, the previous version is restored.

**If the power fails or Nova crashes while agents are working** and it is back within an hour, each session continues automatically, once. Its agent is told that it was interrupted and which step had no result yet, and checks what is already done before it repeats anything, so nothing is done twice. A question that was waiting for you is asked again, and if there were several, all of them are. If you click Stop, none of this continues. If it takes longer than an hour, or Nova stops again in the same turn, the session says that it was interrupted and waits for you, and so do its helpers. Messages you had queued are still sent automatically. Only if it isn't clear whether a message arrived does Nova ask you before sending it again. If you stop Nova yourself, with `nova stop` or by restarting the computer, sessions are interrupted in the same way and wait for you.

**What it uses.** The program is one 26 MB file. When idle it uses about 23 MB of memory, even with 200 sessions. The agents need their own memory on top.
