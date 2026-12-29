# Putting the bakery server on a fresh Ubuntu machine

The server runs as a systemd service. systemd starts it at boot and restarts it if it crashes. I added the service file as `deploy/bakery.service` in the project, and the steps below use it.

Do step 0 first. Right now the price file has a butter row with no price, so the server would start and then answer no orders.

## 0. Fix the price file, then test on your Mac

Give butter a price in `prices.csv`, or delete the row. Then, in the project folder:

```
python3 -m unittest discover -s tests
```

Only copy the project once this passes.

## 1. Install Python on the Ubuntu machine

```
sudo apt update
sudo apt install -y python3
python3 --version
```

You need Python 3.8 or newer. Ubuntu 22.04 and 24.04 both ship a newer one. The server uses only the standard library, so there is nothing to `pip install`.

## 2. Create a user for the service

The server should not run as your login user or as root.

```
sudo useradd --system --no-create-home --home-dir /opt/bakery --shell /usr/sbin/nologin bakery
```

## 3. Copy the project to /opt/bakery

From your Mac, in the project folder (replace `you@bakery-box` with your login and the machine's address):

```
rsync -av --exclude .git --exclude __pycache__ ./ you@bakery-box:bakery/
```

On the Ubuntu machine:

```
sudo mkdir -p /opt/bakery
sudo cp -r ~/bakery/. /opt/bakery/
sudo chown -R root:root /opt/bakery
```

The files belong to root, so the service can read them but cannot change them. If you keep the project in git and have pushed it, `git clone` into `/opt/bakery` does the same job.

## 4. Run the tests on the new machine

```
cd /opt/bakery && python3 -B -m unittest discover -s tests
```

## 5. Install and start the service

```
sudo cp /opt/bakery/deploy/bakery.service /etc/systemd/system/bakery.service
sudo systemd-analyze verify /etc/systemd/system/bakery.service
sudo systemctl daemon-reload
sudo systemctl enable --now bakery
```

`enable` makes it start at every boot. `--now` starts it straight away.

## 6. Check that it works

```
systemctl status bakery --no-pager
curl -X POST http://127.0.0.1:8123/ \
  -H 'Content-Type: application/json' \
  -d '{"order": [["bread", 2]], "wallet": 10}'
```

The status should say `active (running)`. The curl should answer `{"amount": 6.4, "number": 1}`.

## 7. Check that it comes back after a reboot

```
sudo reboot
```

When the machine is back up, run `systemctl is-active bakery`. It should print `active`.

## Logs

```
journalctl -u bakery -n 50 --no-pager
journalctl -u bakery -f
```

## Later changes

- **Code changes:** copy the files again (step 3), then `sudo systemctl restart bakery`.
- **Price changes:** copy the new `prices.csv` to `/opt/bakery`. There is no restart needed, because the price file is read again on every order.

## Things to know

- **The server listens on `127.0.0.1` only.** Nothing outside the machine can reach it, so you need no firewall rule. To serve other machines you would have to change the address in `server.py` and open port 8123. The server has no login, so only do that on a network you trust.
- **I could not run the service here.** This Mac has no systemd. I checked that the unit file parses, and step 5 runs `systemd-analyze verify` on the real machine. The steps have not been run on Ubuntu yet.
- **The payment numbers restart when the service restarts.** That is a bug in the code, not in the setup, and it is covered in the project overview.
