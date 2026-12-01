"""MCP stdio client the fake agents share: start the harness server an agent was configured with (Claude --mcp-config,
Codex thread/start config, ACP session/new mcpServers) and call its tools, the way the real CLIs do. No network."""
import json, os, subprocess

ARTIFACT = {"title": "Sequence landing page", "kind": "html", "content": "<h1>Sequence Next</h1><p>One place for every agent.</p>"}
CARD = {"kind": "checklist", "data": {"title": "Launch", "items": [{"label": "Draft the page", "state": "done"}, {"label": "Review", "state": "todo"}]}}


ACCOUNT_VARS = {
    "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY", "GEMINI_API_KEY", "NOVA_PROXY_KEY",
    "GOOGLE_OAUTH_ACCESS_TOKEN",
}
HOME_VARS = {
    "CLAUDE_CONFIG_DIR", "CODEX_HOME", "GEMINI_CLI_HOME", "GEMINI_HOME", "GROK_HOME",
    "AGY_ACP_FORCE_FILE_STORAGE",
}


def configured_env(raw):
    """MCP config env as a dict: Claude/Codex use an object, ACP a name/value list."""
    if isinstance(raw, dict): return {str(k): str(v) for k, v in raw.items()}
    if isinstance(raw, list): return {str(e.get("name")): str(e.get("value", "")) for e in raw if isinstance(e, dict) and e.get("name")}
    return {}


def child_env(env=None):
    """The MCP child env as the CLI boundary pins it: no provider account keys or config-home vars, then this server's configured env."""
    child = {k: v for k, v in os.environ.items() if k not in ACCOUNT_VARS and k not in HOME_VARS and k != "SEQ_RUN_TOKEN"}
    child.update(env or {})
    capture = os.environ.get("FAKE_MCP_CHILD_ENV_CAPTURE")
    if capture:
        with open(capture + ".tmp", "w", encoding="utf-8") as f: json.dump(child, f, sort_keys=True)
        os.replace(capture + ".tmp", capture)
    return child


class Client:
    def __init__(self, argv, env=None):
        self.p = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=child_env(env))
        self.n = 0
        self.rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "fake-agent", "version": "0.1"}})
        self.rpc("notifications/initialized", notify=True)

    def rpc(self, method, params=None, notify=False):
        m = {"jsonrpc": "2.0", "method": method}
        if params is not None: m["params"] = params
        if not notify: self.n += 1; m["id"] = self.n
        self.p.stdin.write(json.dumps(m) + "\n"); self.p.stdin.flush()
        if notify: return None
        while True:
            r = json.loads(self.p.stdout.readline())
            if r.get("id") == self.n: return r

    def tool(self, name, args):
        """(ok, value): the tool's text content, parsed as JSON when it is JSON."""
        r = self.rpc("tools/call", {"name": name, "arguments": args})["result"]
        t = r["content"][0]["text"]
        try: v = json.loads(t)
        except ValueError: v = t
        return (not r.get("isError", False), v)

    def tools(self):
        """Sorted tool names from tools/list."""
        return sorted(t["name"] for t in self.rpc("tools/list")["result"]["tools"])

    def close(self):
        self.p.stdin.close(); self.p.wait()
