# Port 8123

The server runs on port **8123**. It is set in `server.py`, on this line:

```python
HTTPServer(("127.0.0.1", 8123), Shop).serve_forever()
```

The README says the same.

Two things to know about it:

- **It only answers on the same machine.** The address is `127.0.0.1`, the loopback address, so only programs on that machine can connect. I checked this by starting the server and looking at its socket: it listens on `127.0.0.1:8123` and nowhere else.
- **A second copy cannot start on the same port.** If something else already holds 8123, the server stops with `OSError: [Errno 48] Address already in use`. I checked this by starting a second copy while the first was running.

To use a different port, change the number in `server.py`. Nothing reads it from an environment variable. Any client on the same machine then has to use the new number, for example `http://127.0.0.1:8123/` becomes `http://127.0.0.1:<new port>/`.

Remember that a request that fails on the server gets an empty reply, not an error code. Right now every order fails until the butter row has a price, so you will see that empty reply from any client.
