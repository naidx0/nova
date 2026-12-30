These prices and times are from memory, not looked up today, so check them before you pay. One thing matters for every row: the server keeps paid orders **only in memory**. No host copies those for you, and any restart loses them.

| Way | Price per month | Time until it runs | Copies of the data | When it dies | What you would not like |
|---|---|---|---|---|---|
| A computer in the bakery, with a tunnel (Cloudflare Tunnel) | $0 plus power | 1 to 2 hours | None unless you make them | Down until someone there restarts it | Power cuts, updates, your internet line |
| Small virtual server (Hetzner, DigitalOcean) | about $4 to $7 | 1 to 3 hours | Snapshots or backups for about 20% extra | Restarts itself if you set up a service; a dead machine you rebuild | You do updates, HTTPS and security |
| Render | free (sleeps when idle), about $7 always on | 15 to 30 minutes | Code is in git; a disk or database costs extra | Restarted automatically | Free tier is slow to wake; files vanish without a paid disk |
| Fly.io | about $2 to $6 | 30 to 60 minutes | Volume snapshots; one volume lives on one machine | Restarted automatically | Command-line setup, usage-based bill |
| Railway | about $5 and up | 15 to 30 minutes | Volume or database, backups depend on plan | Restarted automatically | Bill grows with use |
| Serverless (AWS Lambda, Google Cloud Run) | about $0 at bakery traffic | half a day | Only what you put in their database | A new copy starts on the next request | Needs changes to the code; many settings |

**My advice:** Render's paid instance, about $7. It is the least work, it gives you HTTPS, and it restarts by itself.

**Do not put it online yet, anywhere.** It needs orders saved to disk or a database, a check of what customers send, and a real payment step. It also listens only on `127.0.0.1:8123`, so each of these hosts, apart from the tunnel, needs that line changed.
