"""How long a new version takes to come, over a pretend line.

  python3 bench.py --file <Nova.exe> [--mb 16] [--line 100,20,0] [--ways today,stream] [--times 5] [--cut <byte>]

--mb: only the start of the file, for slow lines. What one megabyte costs is the same for each.
Needs: cargo build --release here, and `sign` of nova-setup in <repo>/target/release. Writes one line of JSON for each way.
"""
import argparse, ast, gzip, hashlib, json, os, pathlib, shutil, ssl, statistics, subprocess, tempfile, time, urllib.request

HERE = pathlib.Path(__file__).resolve().parent
BIN = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", HERE / "target")) / "release"
SIGN = HERE.parents[1] / "target/release/sign"
KEY = "07" * 32  # Of nobody. Only for the pretend server.

words = argparse.ArgumentParser()
words.add_argument("--file", type=pathlib.Path, required=True)
words.add_argument("--mb", type=int)
words.add_argument("--line", default="100,20,0")
words.add_argument("--ways", default="today,norest,stream,gz")
words.add_argument("--times", type=int, default=5)
words.add_argument("--cut", default="0")
words.add_argument("--port", type=int, default=18443)
it = words.parse_args()

room = pathlib.Path(tempfile.mkdtemp(prefix="hunt-"))
served = room / "served"
served.mkdir()
cert, key = room / "cert.pem", room / "key.pem"
subprocess.run(["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", "2",
                "-subj", "/CN=localhost", "-addext", "subjectAltName=DNS:localhost", "-keyout", key, "-out", cert],
               check=True, capture_output=True)
raw = it.file.read_bytes()
if it.mb:
    raw = raw[: it.mb << 20]
packed = gzip.compress(raw, 6, mtime=0)
files = []
for name, system, bytes_ in (("Nova.exe", "linux", raw), ("Nova.exe.gz", "linux-gz", packed)):
    (served / name).write_bytes(bytes_)
    files.append({"system": system, "name": name, "size": len(bytes_), "sha256": hashlib.sha256(bytes_).hexdigest()})
list_ = json.dumps({"version": "9.0.0", "made": int(time.time()) - 60, "files": files}).encode()
own = {**os.environ, "NOVA_SIGN": KEY}
(served / "latest.txt").write_bytes(subprocess.run([SIGN], input=list_, env=own, capture_output=True, check=True).stdout)
public = subprocess.run([SIGN, "public"], env=own, capture_output=True, check=True, text=True).stdout.strip()

port, seen = it.port, f"https://localhost:{it.port + 1}"
server = subprocess.Popen(["python3", HERE / "serve.py", served, str(port), cert, key, seen])
trust = ssl.create_default_context(cafile=cert)
near = urllib.request.build_opener(urllib.request.ProxyHandler({}), urllib.request.HTTPSHandler(context=trust))


def asked():
    for _ in range(100):
        try:
            return ast.literal_eval(near.open(f"https://localhost:{port}/asked/x").read().decode())
        except OSError:
            time.sleep(0.05)
    raise SystemExit("the server does not answer")


asked()
client_env = {**os.environ, "SSL_CERT_FILE": str(cert), "NO_PROXY": "localhost", "no_proxy": "localhost", "FILE": str(served / "Nova.exe")}
try:
    for way in it.ways.split(","):
        all_ = []
        for n in range(it.times):
            line = subprocess.Popen([BIN / "line", f"127.0.0.1:{port + 1}", f"127.0.0.1:{port}", *it.line.split(","), it.cut],
                                    stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env={**os.environ, "SEED": str(n + 1)})
            time.sleep(0.05)
            before, home = asked(), room / f"home{n}"
            done = subprocess.run([BIN / "client", way, f"{seen}/latest/", public, home], env=client_env, capture_output=True, text=True)
            if not done.stdout:
                raise SystemExit(done.stderr)
            after = asked()
            told = json.loads(line.communicate("x")[0])
            all_.append({**json.loads(done.stdout), **told, "requests": sum(after.values()) - sum(before.values())})
            shutil.rmtree(home)
        out = {"way": way, "line": it.line, "bytes": len(packed if way == "gz" else raw), "times": it.times}
        for name in all_[0]:
            values = [one.get(name) for one in all_]
            if all(isinstance(v, (int, float)) for v in values):
                out[name] = [statistics.median(values), min(values), max(values)]
            else:
                out[name] = values
        print(json.dumps(out), flush=True)
finally:
    server.kill()
    shutil.rmtree(room)
