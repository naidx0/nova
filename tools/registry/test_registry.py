"""Offline tests. The registry and the HTTP services are both pretend."""
import gzip
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock
from urllib.request import Request
from urllib.parse import parse_qs, urlsplit

import refresh


def listed():
    # Remote publication format: modelcontextprotocol.io/registry/remote-servers
    return {
        "server": {
            "name": "com.orchard/fruit",
            "version": "1.0.0",
            "description": "Look up varieties of apples by growing region.",
            "remotes": [{
                "type": "streamable-http",
                "url": "https://api.orchard.com/mcp",
                "headers": [{"name": "X-API-Key", "isRequired": True, "isSecret": True}],
            }],
        },
        "_meta": {
            "io.modelcontextprotocol.registry/official": {
                "isLatest": True, "status": "active", "publishedAt": "2026-12-01T09:00:00Z",
            }
        },
    }


class Registry(unittest.TestCase):
    def test_pages(self):
        pages = [
            {"servers": [listed()], "metadata": {"count": 1, "nextCursor": ":next&redirect=bad"}},
            {"servers": [listed()], "metadata": {"count": 1}},
        ]

        def get(url):
            parts = urlsplit(url)
            self.assertEqual((parts.scheme, parts.netloc, parts.path),
                             ("https", "registry.modelcontextprotocol.io", "/v0.1/servers"))
            query = {"version": ["latest"], "limit": ["100"]}
            if len(pages) == 1:
                query["cursor"] = [":next&redirect=bad"]
            self.assertEqual(parse_qs(parts.query), query)
            return pages.pop(0)

        self.assertEqual(list(refresh.registry(get)), [listed(), listed()])
        self.assertEqual(pages, [])

    def test_incomplete_pages_abort(self):
        for page in (
            {}, {"servers": [], "metadata": {}},
            {"servers": [], "metadata": {"count": 1}},
            {"servers": [listed()], "metadata": {"count": True}},
            {"servers": [listed()], "metadata": {"count": 1, "nextCursor": []}},
            {"servers": [listed()], "metadata": {"count": 1, "nextCursor": "loop"}},
        ):
            calls = []

            def get(url):
                calls.append(url)
                self.assertLessEqual(len(calls), 2)
                return page

            with self.assertRaises(ValueError):
                list(refresh.registry(get))

    def test_only_public_fixed_https(self):
        self.assertTrue(refresh.safe_url("https://api.orchard.com/v1/mcp"))
        for address in (
            "http://api.orchard.com/mcp", "https://localhost/mcp", "https://test.local/mcp",
            "https://orchard.internal/mcp", "https://orchard.com:8443/mcp", "https://[::1]/mcp",
            "https://127.0.0.1/mcp", "https://0x7f000001/mcp", "https://127.0.0.1.nip.io/mcp",
            "https://example.com/mcp", "https://user@orchard.com/mcp", "https://orchard.com/mcp?",
            "https://orchard.com/mcp?auth=", "https://orchard.com/mcp#fragment",
            "https://{tenant}.orchard.com/mcp", "https://orchard.com/%7Btenant%7D",
            "https://orchard.com/a/../mcp", "https://orchard.com/../", "https://orchard.com//mcp",
            "https://orchard.com\\@internal/mcp", "https://orchard.com/\n", "https://orchard.com/token/mcp",
            "https://orchard.com/" + "a" * 48, "https://orchard.com/your-key/mcp",
        ):
            with self.subTest(address=address):
                self.assertFalse(refresh.safe_url(address))

    def test_documentation_service_and_placeholders(self):
        self.assertTrue(refresh.safe_url("https://www.mintlify.com/docs/mcp"))
        for url in (
            "https://tenant.orchard.com/mcp", "https://your-subdomain.orchard.com/mcp",
            "https://localhost.orchard.com/mcp", "https://demo.orchard.com/mcp",
            "https://preview.orchard.com/mcp", "https://staging.orchard.com/mcp",
            "https://api.orchard.com/reset/abc", "https://api.orchard.com/invite/abc",
            "https://api.orchard.com/key/abc", "https://api.orchard.com/oauth/authorize",
        ):
            with self.subTest(address=url):
                self.assertFalse(refresh.public_host(url))

    def test_explicit_documentation_cannot_mask_a_contradiction(self):
        item = listed()
        del item["server"]["remotes"][0]["headers"]
        for wire in ("Public", "OAuth"):
            self.assertEqual(refresh.candidate(item, wire), wire)
        item["server"]["description"] = "Authentication required. Access only via API key."
        self.assertFalse(refresh.candidate(item, "Public"))
        item["server"]["description"] = "Private beta. Invite only."
        self.assertFalse(refresh.candidate(item, "OAuth"))
        item["server"]["description"] = "No auth. Local server only."
        self.assertFalse(refresh.candidate(item))
        item["server"]["description"] = "No auth. Not accepting new users."
        self.assertFalse(refresh.candidate(item))

    def test_active_current_only(self):
        item = listed()
        self.assertTrue(refresh.candidate(item))
        info = item["_meta"]["io.modelcontextprotocol.registry/official"]
        for change in ({"isLatest": False}, {"isLatest": 1}, {"status": "deprecated"},
                       {"status": "deleted"}, {"status": ""}, {"publishedAt": "invalid"}):
            before = info.copy()
            info.update(change)
            self.assertFalse(refresh.candidate(item))
            info.update(before)
        del item["_meta"]
        self.assertFalse(refresh.candidate(item))

    def test_publication_day_is_utc_with_optional_fractional_seconds(self):
        item = listed()
        info = item["_meta"]["io.modelcontextprotocol.registry/official"]
        for suffix in ("Z", ".1234Z", ".12345Z", ".123456Z", ".010+00:00"):
            info["publishedAt"] = "2026-12-01T09:00:00" + suffix
            self.assertEqual(refresh.candidate(item), "X-API-Key")
        for time in ("2026-12-01X09:00:00Z", "2026-12-01T09:00:00+09:00",
                     "2026-12-01T09:00:00", "2026-02-29T09:00:00Z", "2026-12-01T25:00:00Z"):
            info["publishedAt"] = time
            with self.subTest(time=time):
                self.assertFalse(refresh.candidate(item))

    def test_unusable_transport_and_ambiguous_credentials(self):
        for change in (
            {"type": "sse"}, {"variables": {"tenant": {}}}, {"url": "https://orchard.invalid/mcp"},
            {"url": "https://orchard.com.elsewhere.com/mcp"}, {"url": "https://api.orchard.com/sse"},
            {"headers": []}, {"headers": [{"name": "Authorization", "isSecret": True, "isRequired": True}]},
            {"headers": [{"name": "Cookie", "isSecret": True, "isRequired": True}]},
            {"headers": [{"name": "X-API-Key", "isRequired": False, "isSecret": True}]},
            {"headers": [{"name": "X-API-Key", "isRequired": True, "isSecret": False}]},
            {"headers": [{"name": "X-API-Key", "isRequired": True, "isSecret": True, "default": "x"}]},
            {"headers": [{"name": "X-API-Key", "isRequired": True, "isSecret": True}] * 2},
        ):
            item = listed()
            item["server"]["remotes"][0].update(change)
            with self.subTest(change=change):
                self.assertFalse(refresh.candidate(item))
        for remotes in ([], [listed()["server"]["remotes"][0]] * 2):
            item = listed()
            item["server"]["remotes"] = remotes
            self.assertFalse(refresh.candidate(item))

    def test_documented_auth(self):
        item = listed()
        remote = item["server"]["remotes"][0]
        self.assertEqual(refresh.candidate(item), "X-API-Key")
        header = remote["headers"][0]
        header.update(name="Authorization", description="Use a Bearer token")
        self.assertEqual(refresh.candidate(item), "Bearer")
        for text in ("API key", "Not Bearer", "Bearer or Basic", "Bearer optional", "Use OAuth"):
            header["description"] = text
            self.assertFalse(refresh.candidate(item))
        del remote["headers"]
        for text in ("No API key", "No auth to read", "No auth for demo", "OAuth", "Public directory"):
            item["server"]["description"] = text
            self.assertFalse(refresh.candidate(item))
        item["server"]["description"] = "Fruit varieties. No authentication required."
        self.assertEqual(refresh.candidate(item), "No auth")
        item["server"]["description"] = "Fruit varieties. No auth. Service discontinued."
        self.assertFalse(refresh.candidate(item))

    def test_conflicting_auth_directions(self):
        item = listed()
        remote = item["server"]["remotes"][0]
        for name, text in (("Authorization", "Not a Bearer token"), ("Authorization", "Omit Bearer"),
                           ("X-API-Key", "Use the Authorization header")):
            remote["headers"][0].update(name=name, description=text)
            with self.subTest(text=text):
                self.assertFalse(refresh.candidate(item))
        del remote["headers"]
        for text in ("No auth. Authentication required.", "No auth. Requires sign-in.", "No auth. Requires auth."):
            item["server"]["description"] = text
            with self.subTest(text=text):
                self.assertFalse(refresh.candidate(item))
        item["server"]["description"] = "No auth."
        self.assertFalse(refresh.candidate(item, "OAuth"))

    def test_usage_and_privacy_notes_do_not_reverse_the_sign_in(self):
        item = listed()
        remote = item["server"]["remotes"][0]
        for text in ("Use Bearer. Never share this value.", "Supply Bearer. Never publish this.",
                     "Bearer followed by the account key. Do not put it in the URL.",
                     "Bearer followed by the account key. The service never approves changes."):
            with self.subTest(text=text):
                remote["headers"][0].update(name="Authorization", description=text)
                self.assertEqual(refresh.candidate(item), "Bearer")
        del remote["headers"]
        item["server"]["description"] = "Hosted service. No API key needed."
        self.assertEqual(refresh.candidate(item, "OAuth"), "OAuth")

    def test_sign_in_instructions_must_agree_with_the_declared_field(self):
        for wire, text, header in [
            ("OAuth", "Authentication required. Access only via API key.", None),
            ("OAuth", "Sign in with an API key.", None),
            ("OAuth", "API-key access is required.", None),
            ("No auth", "No auth. You must log in before using this service.", None),
            ("Public", "Log-in required.", None),
            ("X-API-Key", "Only available via OAuth.", ""),
            ("X-API-Key", "No authentication required.", ""),
            ("Bearer", "Fruit varieties.", "Do not use the Bearer prefix."),
            ("Bearer", "Fruit varieties.", "Never send a Bearer token."),
            ("Bearer", "Use a raw header, not Bearer.", "Use a Bearer token"),
        ]:
            with self.subTest(wire=wire, text=text, header=header):
                item = listed()
                item["server"]["description"] = text
                remote = item["server"]["remotes"][0]
                if header is None:
                    del remote["headers"]
                elif wire == "Bearer":
                    remote["headers"][0].update(name="Authorization", description=header)
                self.assertIsNone(refresh.candidate(item, wire))
                row = refresh.Contract("com.orchard/fruit@1.0.0", "2026-12-01", remote["url"],
                                       wire, "-", "orchard", "Orchard", "Find apple varieties by region")
                with self.assertRaisesRegex(ValueError, "orchard"):
                    refresh.confirm([row], [item])

    def test_refresh_rejects_changes_to_a_reviewed_service(self):
        row = refresh.Contract("com.orchard/fruit@1.0.0", "2026-12-01", "https://api.orchard.com/mcp",
                               "X-API-Key", "-", "orchard", "Orchard", "Find apple varieties by region")
        self.assertEqual(refresh.confirm([row], [listed()]), 1)
        for path, value in [
            (("version",), "2.0.0"), (("name",), "net.orchard/fruit"),
            (("remotes", 0, "url"), "https://other.orchard.com/mcp"),
            (("remotes", 0, "headers", 0, "name"), "Authorization"),
            (("remotes", 0, "headers", 0, "isRequired"), False),
        ]:
            item = listed()
            part = item["server"]
            for key in path[:-1]:
                part = part[key]
            part[path[-1]] = value
            with self.assertRaises(ValueError):
                refresh.confirm([row], [item])
        with self.assertRaises(ValueError):
            refresh.confirm([row], [])
        with self.assertRaises(ValueError):
            refresh.confirm([row], [listed(), listed()])
        with self.assertRaises(ValueError):
            refresh.confirm([row._replace(published="2024-04-03")], [listed()])

    def test_report_every_service_that_needs_review(self):
        first, second, *_ = refresh.contracts()
        items = []
        for row in (first, second):
            changed = listed()
            changed["server"]["name"] = row.source.split("@")[0]
            items.append(changed)
        with self.assertRaises(ValueError) as review:
            refresh.confirm([first, second], items)
        self.assertIn(first.id, str(review.exception))
        self.assertIn(second.id, str(review.exception))

    def test_refresh_reads_only_the_registry(self):
        answer = mock.Mock(status=200)
        answer.getheader.return_value = "gzip"
        answer.read.return_value = gzip.compress(json.dumps({
            "servers": [listed()], "metadata": {"count": 1},
        }).encode())
        with mock.patch.object(refresh.http.client, "HTTPSConnection") as connect:
            client = connect.return_value
            client.getresponse.return_value = answer
            self.assertEqual(list(refresh.live()), [listed()])
            connect.assert_called_once_with("registry.modelcontextprotocol.io", timeout=30)
            client.request.assert_called_once_with("GET", "/v0.1/servers?version=latest&limit=100",
                                                   headers={"Accept": "application/json", "Accept-Encoding": "gzip"})
            client.close.assert_called_once()
            answer.status = 302
            with self.assertRaises(ValueError):
                list(refresh.live())
            self.assertEqual(client.request.call_count, 2)

    def test_failed_refresh_never_writes(self):
        with mock.patch.object(refresh, "live", return_value=iter([listed()])), \
             mock.patch.object(refresh, "OUTPUT") as output, \
             mock.patch("sys.argv", ["refresh.py", "--refresh"]):
            with self.assertRaises(ValueError):
                refresh.main()
            self.assertEqual(output.mock_calls, [])

    def test_replace_uses_its_own_file(self):
        with tempfile.TemporaryDirectory(dir=refresh.HERE) as folder:
            output = Path(folder) / "registry.json"
            other = Path(folder) / "registry.json.new"
            other.write_bytes(b"somebody else's draft")
            with mock.patch.object(refresh, "OUTPUT", output), mock.patch("sys.argv", ["refresh.py", "--write"]), \
                    mock.patch("builtins.print"):
                refresh.main()
            self.assertEqual(output.read_bytes(), refresh.render(refresh.contracts()))
            self.assertEqual(other.read_bytes(), b"somebody else's draft")

    def test_reviewed_snapshot(self):
        rows = refresh.contracts()
        self.assertGreaterEqual(len(rows), 300)
        expected = refresh.render(rows)
        self.assertEqual(expected, refresh.render(list(reversed(rows))))
        self.assertEqual(expected, refresh.OUTPUT.read_bytes())
        self.assertNotIn(b"\r", expected)
        data = json.loads(expected)
        self.assertEqual(len(data), len(rows))
        self.assertEqual([x["name"] for x in data], sorted((x["name"] for x in data), key=str.casefold))
        self.assertEqual({x["auth"] for x in data}, {"oauth", "none", "bearer", "header"})
        for column in ("name", "id", "url", "description"):
            self.assertEqual(len({s[column].casefold().rstrip("/") for s in data}), len(rows))
        for entry in data:
            required = {"id", "name", "url", "description", "auth"}
            self.assertTrue(required <= entry.keys() <= required | {"header", "homepage"})
            self.assertEqual("header" in entry, entry["auth"] == "header")
            self.assertRegex(entry["id"], r"^[a-z0-9-]{1,32}$")
            self.assertTrue(20 <= len(entry["description"]) <= 88)
            self.assertTrue(refresh.safe_url(entry["url"]))

    def test_corrupted_snapshot_is_not_published(self):
        a, b, *_ = refresh.contracts()
        for broken in (
            b._replace(id=a.id), b._replace(name=a.name.upper()), b._replace(url=a.url + "/"),
            b._replace(source=a.source), b._replace(wire="Cookie"), b._replace(id="bad id"),
            b._replace(homepage="https://unrelated.invalid"), b._replace(name="Bad\u202etext"),
            b._replace(description="Read <script>hello()</script>"), b._replace(wire="unknown"),
            b._replace(published="2020-01-01"), b._replace(published="2100-01-01"),
        ):
            with self.assertRaises(ValueError):
                refresh.render([a, broken])


# Based on the MCP 2025-11-25 Streamable HTTP and lifecycle specifications.
# A Request is only a container. Deliver it directly to this object, never urlopen.
PROTOCOL = "2025-11-25"


class PretendServer:
    def __init__(self, row):
        self.url = row.url
        self.wire = row.wire
        self.marker = str(id(self))
        self.steps = []

    def post(self, request):
        if request.full_url != self.url or request.get_method() != "POST":
            return 404, {}
        headers = {k.lower(): v for k, v in request.header_items()}
        if (headers.pop("content-type", "") != "application/json"
                or headers.pop("accept", "") != "application/json, text/event-stream"
                or headers.pop("mcp-protocol-version", "") != PROTOCOL):
            return 400, {}
        expected = {}
        if self.wire in ("OAuth", "Bearer"):
            expected = {"authorization": "Bearer " + self.marker}
        if self.wire == "X-API-Key":
            expected = {"x-api-key": self.marker}
        if headers != expected:
            if self.wire == "OAuth" and not headers:
                return 401, {"WWW-Authenticate": "Bearer"}
            return 403, {}
        message = json.loads(request.data)
        method = message["method"]
        if message["jsonrpc"] != "2.0" or method != (
                "initialize", "notifications/initialized", "tools/list")[len(self.steps)]:
            return 400, {}
        self.steps.append(method)
        if method == "notifications/initialized":
            return 202, {}
        if method == "initialize":
            if message["params"]["protocolVersion"] != PROTOCOL:
                return 400, {}
            result = {"protocolVersion": PROTOCOL, "capabilities": {"tools": {}},
                      "serverInfo": {"name": "pretend", "version": "1"}}
        else:
            result = {"tools": []}
        return 200, {"jsonrpc": "2.0", "id": message["id"], "result": result}


def request(entry, method="initialize", marker=None):
    headers = {"Content-Type": "application/json", "Accept": "application/json, text/event-stream",
               "MCP-Protocol-Version": PROTOCOL}
    if marker is not None:
        if entry["auth"] == "header":
            headers[entry["header"]] = marker
        elif entry["auth"] in ("bearer", "oauth"):
            headers["Authorization"] = "Bearer " + marker
    message = {"jsonrpc": "2.0", "method": method, "params": {}}
    if method == "initialize":
        message.update(id=1, params={"protocolVersion": PROTOCOL, "capabilities": {},
                                     "clientInfo": {"name": "pretend", "version": "1"}})
    if method == "tools/list":
        message["id"] = 2
    return Request(entry["url"], json.dumps(message).encode(), headers)


class Services(unittest.TestCase):
    def test_every_service_against_its_published_wire_contract(self):
        expected = {r.id: r for r in refresh.contracts()}
        entries = json.loads(refresh.OUTPUT.read_bytes())
        self.assertCountEqual(expected.keys(), [s["id"] for s in entries])
        for entry in entries:
            with self.subTest(service=entry["id"]):
                server = PretendServer(expected[entry["id"]])
                mark = server.marker
                wrong = dict(entry, url=entry["url"] + "/wrong")
                self.assertEqual(server.post(request(wrong, marker=mark))[0], 404)
                wrong = dict(entry, auth="header", header="X-Wrong")
                self.assertEqual(server.post(request(wrong, marker=mark))[0], 403)
                if entry["auth"] == "oauth":
                    self.assertEqual(server.post(request(entry)), (401, {"WWW-Authenticate": "Bearer"}))
                elif entry["auth"] != "none":
                    self.assertEqual(server.post(request(entry))[0], 403)
                status, reply = server.post(request(entry, marker=mark))
                self.assertEqual(status, 200)
                self.assertEqual(reply["result"]["protocolVersion"], PROTOCOL)
                self.assertEqual(server.post(request(entry, "notifications/initialized", mark)), (202, {}))
                self.assertEqual(server.post(request(entry, "tools/list", mark)),
                                 (200, {"jsonrpc": "2.0", "id": 2, "result": {"tools": []}}))
                self.assertEqual(server.steps, ["initialize", "notifications/initialized", "tools/list"])


if __name__ == "__main__":
    unittest.main()
