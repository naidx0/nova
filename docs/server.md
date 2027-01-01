# Nova without a window

For a Linux server, or a spare computer that stays on, with an x86 or an arm processor of 64 bits. The agents work there, and you sit at Nova on your own Mac or Windows computer: you start sessions, watch them live, answer what they ask and get the work back. They go on while your own computer sleeps.

## Put it there

As an ordinary user of that computer, never as root:

```sh
curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install-server.sh | sh
```

Then connect it:

```sh
nova pair
```

It shows a link and six digits. In Nova on your own computer open Connections, press "Add a computer", then "I have words or a link", and put both in. They work once, for ten minutes, and for three tries. After that, choose this computer when you start a session.

If the shell does not find `nova`, the line before said the whole way to it.

An agent needs its own program and its own sign-in on that computer, as it does without Nova.

## The commands

| | |
|---|---|
| `nova start` | Starts it, and again with each start of the computer |
| `nova stop` | Stops it, until you start it |
| `nova status` | How it is, what works in it, and where its things lie. The exit code is 0 when it runs and 3 when not |
| `nova pair` | Connects another computer |
| `nova computers`, `nova forget <computer>` | Who may use it, and who may not any more |
| `nova log` | What it wrote down |
| `nova update`, `nova updates on` or `off` | Looks for a newer Nova now, or whether that happens by itself |
| `nova off` | Takes it off. Your work and its keys stay. With `--work` they go too |

## What to know

**Questions wait.** What an agent asks goes to your own computers. When nobody answers, it waits. Nothing on the server ever says yes for you.

**A newer Nova** comes by itself. You can also bring it from your own computer: Settings, This Nova. That names what still works on the server and cuts nothing off unless you press "Finish now".

**No port is open.** The server calls out to a relay, and so does your computer. What goes between them is encrypted from one to the other, so the relay cannot read it. No firewall has to change. The server needs to reach the internet by HTTPS.

**The keys** by which computers know each other lie in the key store of the system when that user has one. Most servers have none. Then they lie in a file that only this user can read, and Nova says so. When there is a key store and it is shut, Nova does not start: open it, or choose the file with `nova start --keys-in-file`. From an open key store the keys go along into the file, and your computers stay connected. From a shut one they cannot, and your computers have to be connected again. After a start of the computer Nova waits until somebody opens the key store.

**Whoever is paired can do there what that user can.** Make a user for Nova that has only what the agents need. If one of your computers is lost, say `nova forget` on the server. That ends its connection at once.

**Starting with the computer** needs systemd. `nova start` sets up a service of that user, without a password. Where that does not work, it says so, and you start it after each start of the computer yourself. Until then a second, small Nova stays beside it there and begins it again when it ends by itself. When another program has a service of the name nova there, Nova leaves it alone.

**A newer Nova** is taken only when it is signed with our key. It waits until no session works. When it does not run, or dies early three times, the one before comes back.

**When the power goes or Nova breaks down in the middle of work** and it is there again within an hour, each session goes on by itself, once. Its agent hears that it was cut off and which step had no answer yet, and looks what is done before it does that again, so nothing is done twice. What stood at a question to you stands there again and waits for your answer, and with several questions for all of them. A Stop ends all of that for good. When it takes longer than an hour, or Nova ends again in the same turn, the session says that it was cut off and rests, and its helpers rest with it. What you had written behind that turn still goes by itself. Only a message of which nobody knows whether it arrived asks you before it goes again. What you end yourself, with `nova stop` or a restart of the computer, is cut off the same way and rests.

**What it takes.** The program is one file of 26 MB. At rest it has about 23 MB of memory, and as much with 200 sessions. The agents take what they take.
