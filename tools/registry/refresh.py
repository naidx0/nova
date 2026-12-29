"""Rebuild Nova's reviewed HTTP catalog. Only --refresh reads the public registry."""
import argparse
import gzip
import http.client
import io
import json
import re
import tempfile
import time
from collections import Counter
from datetime import date, datetime, timezone
from pathlib import Path
from typing import NamedTuple
from urllib.parse import urlencode, urlsplit

HERE = Path(__file__).resolve().parent
OUTPUT = HERE.parents[1] / "crates/nova-model/src/registry.json"
REVIEWED = date(2026, 12, 29)
HOST = "registry.modelcontextprotocol.io"
OFFICIAL = "io.modelcontextprotocol.registry/official"
AUTH = {"Bearer": "bearer", "X-API-Key": "header", "No auth": "none", "Public": "none", "OAuth": "oauth"}
# Public and OAuth come from reviewed publisher docs, never a missing headers array.
DOCS = {"Public", "OAuth"}


class Contract(NamedTuple):
    source: str
    published: str
    url: str
    wire: str
    homepage: str
    id: str
    name: str
    description: str


def contracts():
    lines = (HERE / "contracts-v1.tsv").read_text(encoding="utf-8").splitlines()
    if len(lines) < 2 or lines[0].split("\t") != list(Contract._fields):
        raise ValueError("Invalid contract table")
    return [Contract(*line.split("\t")) for line in lines[1:]]


def public_host(url):
    if not isinstance(url, str) or len(url) > 250:
        return ""
    match = re.fullmatch(r"https://((?:[a-z0-9](?:[a-z0-9-]{0,46}[a-z0-9])?\.)+[a-z]{2,16})"
                         r"(?:/[a-z0-9_-]{1,30}){0,6}/?", url)
    if not match:
        return ""
    host = match[1]
    blocked = ("localhost", "local", "internal", "localdomain", "lan", "home", "corp", "private",
               "test", "example", "invalid", "onion", "arpa", "example.com", "example.net", "example.org",
               "nip.io", "sslip.io", "xip.io", "lvh.me", "localtest.me", "localhost.direct", "traefik.me")
    if (re.search(r"(?:^|\.)(?:(?:your-|xn--)|(?:localhost|tenant|demo|preview|staging|local|test)\.)", host)
            or re.search(r"/(?:key|token|secret|reset|invite|auth|oauth|password)(?:/|$)", url)
            or any(host == s or host.endswith("." + s) for s in blocked)):
        return ""
    return host


def safe_url(url):
    host = public_host(url)
    if not host:
        return False
    path = urlsplit(url).path.rstrip("/")
    if not path:
        return host.startswith("mcp.")
    return bool(re.fullmatch(r"/(?:(?:api|docs)/)?(?:v[1-9]/)?mcp(?:/v1)?", path))


def publisher(name, url):
    domain = ".".join(reversed(name.partition("/")[0].split(".")))
    host = public_host(url)
    return "." in domain and (host == domain or host.endswith("." + domain))


def eligible(row, day):
    age = (day - date.fromisoformat(row.published)).days
    return 0 <= age and (age <= 180 or row.wire in DOCS)


def validate(row):
    # Labels are written here, not copied into the UI from a network response.
    if not (re.fullmatch(r"[a-z0-9.-]+/[\w.-]+@\d+(?:\.\d+){1,3}", row.source, re.ASCII)
            and re.fullmatch(r"[a-z0-9]+(?:-[a-z0-9]+)*", row.id) and len(row.id) <= 32
            and row.wire in AUTH and eligible(row, REVIEWED)
            and 2 <= len(row.name) <= 42 and 20 <= len(row.description) <= 88
            and all(t.isprintable() and t == t.strip() and not re.search(r"[<>{}\x60\\\u00b7\u2013\u2014]|://", t)
                    for t in (row.name, row.description))
            and safe_url(row.url) and publisher(row.source, row.url)):
        raise ValueError("Invalid service contract")
    if row.homepage == "-" and row.wire not in DOCS:
        return
    # Todoist documents the .net MCP host on its .com developer site.
    todoist = row.source.startswith("net.todoist/mcp@") and row.homepage == "https://developer.todoist.com/api/v1/"
    if not (todoist or publisher(row.source, row.homepage)) or row.homepage.rstrip("/") == row.url.rstrip("/"):
        raise ValueError(f"Invalid homepage for {row.id}")


def render(rows):
    if not rows:
        raise ValueError("Empty catalog")
    seen = set()
    lines = []
    for row in sorted(rows, key=lambda r: r.name.casefold()):
        validate(row)
        keys = {("name", row.name.casefold()), ("id", row.id), ("host", public_host(row.url)),
                ("publisher", row.source.split("/")[0]), ("description", row.description.casefold())}
        if seen.intersection(keys):
            raise ValueError(f"Duplicate service: {row.id}")
        seen.update(keys)
        entry = dict(id=row.id, name=row.name, url=row.url, description=row.description, auth=AUTH[row.wire])
        if entry["auth"] == "header":
            entry["header"] = row.wire
        if row.homepage != "-":
            entry["homepage"] = row.homepage
        lines.append(json.dumps(entry, separators=(",", ":"), ensure_ascii=False))
    return ("[\n" + ",\n".join(lines) + "\n]\n").encode()


def candidate(item, docs=None):
    server = item["server"]
    info = item.get("_meta", {}).get(OFFICIAL, {})
    if info.get("isLatest") is not True or info.get("status") != "active":
        return None
    # The registry drops trailing fractional zeros. Python 3.10 can only parse 3 or 6 digits.
    stamp = info.get("publishedAt")
    if not isinstance(stamp, str) or not re.fullmatch(
        r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,9})?(?:Z|\+00:00)", stamp, re.ASCII
    ):
        return None
    try:
        datetime.fromisoformat(stamp[:19])
    except ValueError:
        return None
    text = server.get("description", "")
    if not text or re.search(
        r"\b(deprecated|retired|discontinued|inactive|offline|unavailable|shut down|coming soon|"
        r"waitlist|no longer|not accepting|private development|demo|experimental|testnet|"
        r"private beta|invite[- ]only|local (?:server )?only|moved to|sunset)\b", text, re.I
    ):
        return None
    remotes = [r for r in server.get("remotes", []) if r.get("type") == "streamable-http"]
    if len(remotes) != 1:
        return None
    remote = remotes[0]
    if (remote.keys() - {"url", "type", "headers"} or not safe_url(remote.get("url"))
            or not publisher(server["name"], remote["url"])):
        return None
    headers = remote.get("headers", [])
    if headers == []:
        if docs == "OAuth":
            text = re.sub(r"\bno api[- ]?key (?:needed|required)\b", "", text, flags=re.I)
            if re.search(r"\b(no (?:oauth|auth(?:entication)?)|api[- ]?key|x-api-key|"
                         r"registration disabled|basic auth|bearer token only)\b", text, re.I):
                return None
            return docs
        rest = re.sub(r"\bno auth(?:entication)?(?: required| needed)?(?:[.,;!)]| and no PII|$)", "", text, flags=re.I)
        if re.search(r"\b(auth(?:entication)?|authorization|oauth|token|key|log(?:ged)?[- ]?in|sign(?:ed)?[- ]?in|"
                     r"paid|signup|trial|invite|x402)\b", rest, re.I):
            return None
        if docs == "Public":
            return docs
        if rest != text:
            return "No auth"
        return None
    if not isinstance(headers, list) or len(headers) != 1:
        return None
    h = headers[0]
    if (h.keys() - {"name", "description", "isRequired", "isSecret", "format"}
            or h.get("isRequired") is not True or h.get("isSecret") is not True
            or h.get("format", "string") != "string"):
        return None
    name = h["name"].lower()
    about = h.get("description", "")
    # The service description can contradict a well-formed header, or the other way round.
    if re.search(r"\b(oauth(?:2(?:\.0)?)?|no auth(?:entication)?|without auth(?:entication)?|"
                 r"no (?:api[- ]?)?key|not (?:a )?bearer|basic auth)\b", text, re.I):
        return None
    if re.search(r"\b(optional|without|instead|or|oauth|jwt|basic|base64|password|cookie|trial|demo|"
                 r"anonymous|private|invite|waitlist|x402|raw)\b|no (?:auth|key|prefix|bearer)|"
                 r"not (?:required|needed|necessary|(?:a )?bearer)|omit|"
                 r"(?:never|do not|don't) (?:prefix|include|add|use|send|supply|type|enter|pass)\b", about, re.I):
        return None
    bearer = re.search(r"\bbearer\b", about, re.I)
    if name == "authorization" and bearer:
        return "Bearer"
    if name == "x-api-key" and not bearer and not re.search(r"\bauthorization\b", about, re.I):
        return "X-API-Key"
    return None


def registry(get):
    query = {"version": "latest", "limit": 100}
    seen = set()
    while True:
        page = get(f"https://{HOST}/v0.1/servers?" + urlencode(query))
        servers = page.get("servers")
        info = page.get("metadata", {})
        count = info.get("count")
        if type(count) is not int or not isinstance(servers, list) or count != len(servers) or count > 100:
            raise ValueError("Incomplete registry page")
        yield from servers
        cursor = info.get("nextCursor")
        if cursor is None or cursor == "":
            return
        if not servers or not isinstance(cursor, str) or len(cursor) > 1024 or cursor in seen:
            raise ValueError("Invalid registry cursor")
        seen.add(cursor)
        query["cursor"] = cursor


def confirm(rows, items, day=REVIEWED):
    wanted = {r.source.split("@")[0]: r for r in rows}
    found, changed = set(), set()
    total = 0
    for item in items:
        total += 1
        server = item["server"]
        row = wanted.get(server["name"])
        if row is None:
            continue
        if (row.id in found or server["version"] != row.source.split("@")[1] or not eligible(row, day)
                or candidate(item, row.wire) != row.wire
                or item["_meta"][OFFICIAL]["publishedAt"][:10] != row.published
                or not any(r["type"] == "streamable-http" and r["url"] == row.url for r in server["remotes"])
                or (row.wire not in DOCS and row.homepage != "-" and server.get("websiteUrl") != row.homepage)):
            changed.add(row.id)
        found.add(row.id)
    review = changed | ({r.id for r in rows} - found)
    if review:
        raise ValueError("Review changed, missing, duplicate or stale services: " + ", ".join(sorted(review)))
    return total


def live():
    # Only the registry is contacted, never a URL from its contents. No redirects.
    connection = http.client.HTTPSConnection(HOST, timeout=30)
    limit = 8 * 1024 * 1024

    def get(url):
        for attempt in range(4):
            try:
                connection.request("GET", url.removeprefix("https://" + HOST),
                                   headers={"Accept": "application/json", "Accept-Encoding": "gzip"})
                reply = connection.getresponse()
                if reply.status == 200:
                    raw = reply.read(limit + 1)
                    if len(raw) > limit:
                        raise ValueError("Oversized registry page")
                    if reply.getheader("Content-Encoding") == "gzip":
                        raw = gzip.GzipFile(fileobj=io.BytesIO(raw)).read(limit + 1)
                    if len(raw) > limit:
                        raise ValueError("Oversized registry page")
                    return json.loads(raw)
                if reply.status not in (429, 500, 502, 503, 504):
                    raise ValueError(f"Registry HTTP {reply.status}")
            except (http.client.HTTPException, OSError):
                pass
            connection.close()
            if attempt < 3:
                time.sleep(2 ** (attempt + 1))
        raise ValueError("Registry unavailable")

    try:
        yield from registry(get)
    finally:
        connection.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--refresh", action="store_true", help="confirm the reviewed releases online and rebuild")
    mode.add_argument("--write", action="store_true", help="rebuild from the reviewed snapshot offline")
    args = parser.parse_args()
    rows = contracts()
    data = render(rows)
    if args.refresh:
        total = confirm(rows, live(), datetime.now(timezone.utc).date())
        print(f"Checked against {total} registry records")
    if args.refresh or args.write:
        with tempfile.TemporaryDirectory(dir=HERE) as folder:
            pending = Path(folder) / "registry.json"
            pending.write_bytes(data)
            pending.replace(OUTPUT)
    elif OUTPUT.read_bytes() != data:
        raise ValueError("Catalog does not match the reviewed snapshot")
    print(f"{len(rows)} services, {len(data)} bytes", dict(sorted(Counter(AUTH[r.wire] for r in rows).items())))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, AttributeError, KeyError, TypeError, OSError) as exc:
        # Do not echo an untrusted response body into a build log.
        raise SystemExit(str(exc) if type(exc) is ValueError else f"Catalog error: {type(exc).__name__}") from None
