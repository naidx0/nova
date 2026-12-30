It is **not running**. Port 80 was refused:

```
PermissionError: [Errno 13] Permission denied
```

I tried once, on `127.0.0.1:80`, the address the server uses now. It exited with code 1. I saw nothing else listening on port 80, so this is the system's rule: an ordinary user may not take a port below 1024 on that address. Since it did not work, I did not try starting two. Nothing is left running, and `server.py` is unchanged.

Your options:
- **Stay on 8123** (`python3 server.py`). Best for trying it on this machine.
- **For real visitors, put a web server such as Caddy in front.** It takes ports 80 and 443, handles HTTPS and passes requests on to 8123. This is what I would do.
- **Run it with `sudo`.** It would work, but then the whole shop runs with full rights over the machine. I would not.

macOS normally lets an ordinary user take port 80 on all addresses (`0.0.0.0`). I did not try that, because it would open the unprotected shop to your network.
