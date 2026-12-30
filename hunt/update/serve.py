"""Gives a folder out as the project's releases page does: two redirects, then the file, over TLS, a connection for each.
serve.py <folder> <port> <cert.pem> <key.pem> <address that clients see>   The time each step thinks was measured there."""
import http.server, os, re, ssl, sys, threading, time

folder, port, cert, key, seen = sys.argv[1:]
THINKS = {"latest": 0.120, "download": 0.135, "file": 0.014}
asked = {it: 0 for it in THINKS}
lock = threading.Lock()


class One(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        kind, name = self.path[1:].split("/", 1)
        if kind == "asked":
            return self.words(200, str(asked).encode())
        with lock:
            asked[kind] += 1
        time.sleep(THINKS[kind])
        after = {"latest": "download", "download": "file"}.get(kind)
        if after:
            return self.words(302, b"", ("Location", f"{seen}/{after}/{name}"))
        path = os.path.join(folder, os.path.basename(name))
        if not os.path.exists(path):
            return self.words(404, b"")
        size = os.path.getsize(path)
        part = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
        first, last = (int(part[1]), min(int(part[2] or size), size - 1)) if part else (0, size - 1)
        self.send_response(206 if part else 200)
        if part:
            self.send_header("Content-Range", f"bytes {first}-{last}/{size}")
        self.send_header("Content-Length", str(last + 1 - first))
        self.end_headers()
        with open(path, "rb") as file:
            file.seek(first)
            left = last + 1 - first
            while left:
                some = file.read(min(left, 1 << 16))
                self.wfile.write(some)
                left -= len(some)

    def words(self, status, words, *more):
        self.send_response(status)
        for name, value in more:
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(words)))
        self.end_headers()
        self.wfile.write(words)

    def log_message(self, *_):
        pass


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert, key)

    def finish_request(self, request, client):
        try:
            super().finish_request(self.context.wrap_socket(request, server_side=True), client)
        except OSError:
            pass

    def handle_error(self, *_):
        pass


Server(("127.0.0.1", int(port)), One).serve_forever()
