# SQLite, for now

Use SQLite. You can move to Postgres later if the shop outgrows it, and the change is small if the SQL stays plain.

## Why SQLite fits this shop

- **One process on one machine.** The server runs on one box and only listens on localhost. Nothing else needs to connect to the data.
- **The data is tiny.** A price list and a payment log. SQLite holds that without any tuning.
- **Nothing to install or keep running.** It ships with Python (`sqlite3` is in the standard library), so the systemd service does not need a second service next to it. Postgres would need its own install, its own updates and its own backups.
- **A backup is one file.** You copy `bakery.db`, or use `sqlite3 bakery.db ".backup copy.db"` for a clean copy while the server is running.
- **It fits the server as written.** The server handles one request at a time, and SQLite allows one writer at a time, so they do not fight.

I checked on this Mac: the Python here has SQLite 3.54.0. On the Ubuntu box, run `python3 -c "import sqlite3; print(sqlite3.sqlite_version)"` to confirm the same, since I could not run that there.

## Set it up properly

- **Money as whole cents**, for example `amount_cents INTEGER`. Floats give rounding errors in money.
- **Payment numbers from the database**, with `number INTEGER PRIMARY KEY AUTOINCREMENT`. I checked that the numbers keep counting after the file is closed and opened again, which fixes the current restart bug.
- **Write-ahead log mode**, `PRAGMA journal_mode=WAL`. It keeps reads and writes from blocking each other, and it costs nothing here.
- **A folder the service can write to.** Keep the file in `/var/lib/bakery`, not in `/opt/bakery`. The systemd unit makes `/opt/bakery` read-only.

## When to switch to Postgres

Switch when one of these becomes true:

- More than one server process needs to write, for example a second box or a website that writes orders directly.
- Other people or programs need to connect to the data over the network, with their own logins.
- Orders come in fast enough that a single writer becomes the bottleneck. At a bakery's volume that is far off.
- You want reporting tools that expect Postgres.

If you do switch, the data is small enough that you can export it and load it again in an afternoon.
