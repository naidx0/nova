# Authoring plugins and skills for Nova

How to extend Nova: a plugin is a folder with a `plugin.json` that installs as an MCP stdio
connector; a skill is a `SKILL.md` in a folder the agents read. Every claim below names the code
or doc it comes from (`path:line`).

## 1. What a plugin is

A plugin is a folder already on the machine: a `plugin.json` manifest beside the files it lists.
Nothing is fetched (`crates/seq-mcp/src/plugins.rs:1-5`). Install parses the manifest, reads every
listed file and checks its sha256, copies only those files plus `plugin.json` under
`<data>/plugins/<id>/<version>/`, then registers the `entry` file as a stdio connector
(`crates/seq-mcp/src/plugins.rs:57-71, 169-206`). `<data>` is `SEQUENCE_DATA`, else `~/.sequence`
(`crates/seq-shell/src/live.rs:608-613`, `crates/core/src/fakeguard.rs:105-129`).

Because it lands as an ordinary connector, the plugin gets the connector path unchanged: launch
through `seqd connector-run`, approval asks per `tools/call`, secrets scrubbed from output
(`crates/core/src/connectors.rs:8-19`). Agents see its tools as `mcp__seqc_<slug>__<tool>`
(`crates/core/src/connectors.rs:45-46`).

## 2. The manifest: `plugin.json`

`PluginManifest` parses with `deny_unknown_fields`: a key the schema does not know is an error
(`crates/seq-mcp/src/lib.rs:44-55`). Required means the key must be present.

| Field | Type | Required | Rules |
|---|---|---|---|
| `id` | string | yes | nonempty (`lib.rs:85`); a plain name: no `/` or `\`, never `.` or `..` (`plugins.rs:21-23, 63-64`). It becomes the install dir. |
| `name` | string | yes | nonempty (`lib.rs:85`); becomes the connector name: 1 to 40 chars, unique case-insensitively against every connector (`crates/core/src/connectors.rs:49, 259-267`). The connector's own id is a `c-<slug>` made from `name`, not from `id` (`connectors.rs:305-312`). |
| `version` | string | yes | nonempty (`lib.rs:85`); plain, same rule as `id` (`plugins.rs:63-64`). Any string; ordering is not compared, `"2"` vs `"10"` means nothing (`plugins.rs:223-225` only compares equality). |
| `tools` | array | yes | may be empty; each entry a `PluginTool` below. Names nonempty, descriptions nonempty, names unique (`lib.rs:88-93`). |
| `secrets` | array of strings | yes | may be empty; names nonempty and unique (`lib.rs:95-99`). Names only, never values. |
| `entry` | string | yes | must equal one `files[].path` exactly (`lib.rs:121-123`). The one listed file that runs as an MCP stdio server (`lib.rs:52-53`). |
| `files` | array | yes | every file the plugin ships; each entry a `PluginFile` below. |

`PluginTool` (`lib.rs:57-67`, also `deny_unknown_fields`):

| Field | Type | Required | Rules |
|---|---|---|---|
| `name` | string | yes | nonempty, unique (`lib.rs:88-93`) |
| `description` | string | yes | nonempty (`lib.rs:90-91`) |
| `input_schema` | JSON object | yes | an object, not null/array/string (`lib.rs:62`; rejected shapes tested at `crates/seq-mcp/tests/plugin_manifest.rs:98-102`) |
| `risk` | string | yes | one of `"ask"`, `"auto"`, `"skip"` (`approval::Mode`, snake_case: `crates/core/src/approval.rs:27-38`; bad values tested at `plugin_manifest.rs:103-107`). Stored with the manifest; today only `scope` and the connector grant gate a call. `risk_mode()` has no caller outside tests (`lib.rs:76-80`). |
| `scope` | string | no | one of `"read"`, `"draft"`, `"write"`, `"send"` (`Scope`, lowercase: `connectors.rs:366-373`). Absent means `write`, which a read-only grant refuses (`lib.rs:64-66`). |

`PluginFile` (`lib.rs:69-74`, `deny_unknown_fields`):

| Field | Type | Required | Rules |
|---|---|---|---|
| `path` | string | yes | relative path: no `\`, no `x:` drive letter, no empty, `.` or `..` segments, unique in `files` (`lib.rs:101-111`) |
| `sha256` | string | yes | exactly 64 lowercase hex chars of the file's bytes (`lib.rs:112-119`) |

## 3. Scopes per tool, and what the person sees first

A tool's scope is what a call may do: `read`, `draft`, `write` or `send`
(`crates/core/src/connectors.rs:366-373`). Before anyone installs, `Api::plugin_preview(dir)`
returns a `Preview { id, name, version, secrets, tools[] }` where each `PreviewTool` carries
`name`, `description`, `scope` and `undeclared` (`crates/seq-mcp/src/plugins.rs:126-144, 149-167`;
`crates/seq-shell/src/receipt.rs:26-31`). A tool whose manifest named no `scope` previews as
`write` with `undeclared: true` (`plugins.rs:159-162`).

The preview runs the same checks install runs (manifest, listed files, hashes), so a folder that
would not install errors at preview instead of promising (`plugins.rs:146-155`): a refusal-shaped
message, one sentence on what went wrong then one on what to fix.

The app shows this as a card: plugin name and version, one row per tool with its scope word
(Read / Draft / Write / Send), an extra "No scope declared, runs as Write" tag when `undeclared`,
then one masked field per declared secret and the Install button
(`native/scenes/src/pages/settings/plugins.rs:171-202`). A bad folder is an error toast
(`native/.../plugins.rs:95-98`).

After install the effective scope of a call is decided by `scope_of`: a built-in table for the
catalogue servers first; then any tool whose name contains "send" is `send` whatever the manifest
declared; then the manifest's declared scope; then, for a vetted server only, its `readOnlyHint`;
anything else is `write` (`crates/core/src/connectors.rs:573-591`; tested at
`crates/seq-mcp/tests/plugins.rs:399-411`). A new connector's grant is read-only
(`connectors.rs:353, 380-384`), so a plugin's `write`/`send` tools are refused with a message
naming the scope to turn on in Tools (`connectors.rs:595-597, 630-635`) until the person grants it.

## 4. Secrets

The manifest declares secret *names* in `secrets` (`lib.rs:51`). Install needs a value for
exactly those names: a missing one fails "the plugin needs the secret X", an extra one fails
"the plugin does not use the secret X" (`plugins.rs:107-115, 180-182`). The API takes them as
`SecretValue { key, value, place }` with `place` `"env"` or `"header"`, default `"env"`
(`connectors.rs:163-170`); the install sheet always sends `"env"` and blocks while any field is
empty (`native/.../plugins.rs:112-118`).

Values go straight to the OS credential store under `Sequence connector/<connector id>/<key>`;
the connector profile keeps only the names (`connectors.rs:1-7, 336-342, 717-736`). At launch the
wrapper reads them into the server's environment (stdio) or headers (http): never an argument,
config, prompt or log (`connectors.rs:8-12`). Connector validation caps apply at install: at most
16 secrets; each key 1-64 chars of letters, digits, `-`, `_`; nonempty value; no case-insensitive
duplicate; `"Authorization-refresh"` is reserved; a stdio plugin cannot take `place: "header"`
(`connectors.rs:50, 211-217, 275-303, 738-742`).

On upgrade only the names the new version adds need values; secrets already held are kept
(`plugins.rs:226-234`). Rollback refuses when a secret the old version needs is gone
(`plugins.rs:316-322`). Uninstall deletes every secret, including the kept rollback version's
(`plugins.rs:365-370`).

## 5. Install, upgrade, rollback, uninstall

App surface (`Api`, `crates/seq-shell/src/receipt.rs`):

- `plugin_preview(dir) -> Preview` (`receipt.rs:29-31`): checks, installs nothing.
- `plugin_install(dir, secrets?) -> Connector`, async (`receipt.rs:36-53`): refuses when the id is
  already installed or its dir exists (`plugins.rs:177-179`); writes
  `<data>/plugins/<id>/<version>/<listed files>` plus `plugin.json`, marks `entry` executable
  (`plugins.rs:73-95`); registers a stdio connector (`command` = the entry path, no args
  `plugins.rs:185-191`) with `extra.plugin = {id, version}` and `tool_scopes` from the manifest
  (`plugins.rs:193-195`), enabled for no agent (`connectors.rs:343-345`). Any error removes the
  whole dir (`plugins.rs:202-205`; receipt doc "Errors leave nothing behind", `receipt.rs:35`).
- `plugin_uninstall(id) -> {removed, unremoved_secrets}` (`receipt.rs:57-78`): forgets the hub's approvals, deletes the
  connector row and its saved-approval rules (`connectors.rs:699-712, 757-766`), deletes every
  secret and `<data>/plugins/<id>`; `removed` is false when not installed, and a secret the keychain refuses is named in `unremoved_secrets` while the plugin still goes (`plugins.rs:356-410`).

Core only, no `Api` or UI wrapper today (verified: `receipt.rs` and
`native/scenes/.../plugins.rs` expose only the three calls above):

- `seq_mcp::plugins::upgrade(src, data, store, vault, secrets)` (`plugins.rs:211-294`): moves an
  installed plugin to the new folder's version. Refuses not-installed, same-version and a version
  already on disk (`plugins.rs:219-238`). Keeps the version it leaves recorded as `previous`;
  `secrets` carries values only for names the new version adds (`plugins.rs:226-234, 269-272`).
  The version before `previous` is dropped with any secret only it used (`plugins.rs:282-292`).
- `seq_mcp::plugins::rollback(id, data, store, vault)` (`plugins.rs:297-351`): returns to
  `previous`; refuses when there is none (`plugins.rs:306-311`) or a needed secret is gone
  (`plugins.rs:316-322`); drops the version it leaves and secrets only it used
  (`plugins.rs:344-350`). One step only: after a rollback there is no further `previous`.
- `seq_mcp::plugins::list(store) -> Vec<(id, version, previous)>` (`plugins.rs:378-393`).

## 6. Skills: layout and discovery

A skill is a folder `<root>/.claude/skills/<dir>/SKILL.md`, where `<root>` is the project folder
or the user's home (`crates/core/src/skills.rs:1-4`). Listing reads only the first 64 KiB of each
`SKILL.md` header: `name` and `description` from the YAML front matter (plain, quoted and folded
values), with the first non-path body line standing in for a missing description, capped at 600
chars (`skills.rs:25-93, 161-170`). No other file in a skill folder is opened (`skills.rs:2-3`).
A folder is skipped when its name starts with `.`, is not a directory, or has no readable
`SKILL.md` (`skills.rs:194-200`). Folders under `.claude/skills-off` are the switched-off skills no
agent reads (`skills.rs:22-23`).

Agents and the `/` menu see `list_skills`: enabled skills only, project first then user, each
group sorted by name (`skills.rs:419-434`). Nova also lists `.agents/skills` and `~/.codex/skills`
folders as import candidates, never as live skills (`skills.rs:525-540, 544-580`). A Pilot
profile names skill dirs; a brief inlines each named skill's `SKILL.md` text (up to 64 KiB) into
the prompt, else names and paths (`crates/seq-providers/src/brief.rs:38-83`).

Writing one: a plain folder name (no leading `.`, no `/`, `\`, `:`, no control chars;
`skills.rs:328-337`), conventionally the slug form: lowercase letters, digits and single dashes,
at most 64 chars (`skills.rs:460-476`). `skill_create` writes
`---\nname: <slug>\ndescription: "<yaml-escaped>"\n---\n\n# <name>` (`skills.rs:480-511`). The
repo's own guard requires `name` equal to the folder and a one-line description, mirrored
byte-for-byte between `.claude/skills` and `.agents/skills`
(`crates/seq-guards/tests/skills.rs:1-14`). Sequence ships eight embedded skills under
`crates/core/skills`, listed read-only as scope `"sequence"` until copied in
(`skills.rs:213-243`); importing a foreign skill copies regular files only, at most 200 files and
8 MiB, refusing links, hard links and credential-named files (`skills.rs:582-583, 589-660`).

## 7. A complete minimal plugin

`seq-hello/` — verified end to end through `preview`, the secret refusal, `install`, `list`,
`upgrade`, `rollback` and `uninstall` on Nov 15 2026 (throwaway harness outside the repo, run
against `crates/seq-mcp` at this revision).

`plugin.json`:

```json
{
  "id": "seq-hello",
  "name": "Seq Hello",
  "version": "1",
  "entry": "bin/seq-hello",
  "secrets": ["HELLO_TOKEN"],
  "tools": [
    {
      "name": "greet",
      "description": "Say hello to a name.",
      "input_schema": {"type": "object", "properties": {"who": {"type": "string"}}, "required": ["who"]},
      "risk": "ask",
      "scope": "read"
    }
  ],
  "files": [
    {"path": "bin/seq-hello", "sha256": "b04c4c74e6fe8c29c04e479fd1b5815552568cda39a85de2e0f18c2cc1a958ca"}
  ]
}
```

`bin/seq-hello` (the sha256 above is of exactly these bytes; MCP over stdio is one JSON-RPC
object per line, `connectors.rs:1066-1070, 1938-1947`):

```python
#!/usr/bin/env python3
import json, os, sys

TOOLS = [{
    "name": "greet",
    "description": "Say hello to a name.",
    "inputSchema": {"type": "object", "properties": {"who": {"type": "string"}}, "required": ["who"]},
}]

def reply(i, result):
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": i, "result": result}) + "\n")
    sys.stdout.flush()

def err(i, code, msg):
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": i, "error": {"code": code, "message": msg}}) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        req = json.loads(line)
    except ValueError:
        continue
    method, i = req.get("method"), req.get("id")
    if method == "initialize":
        reply(i, {"protocolVersion": req["params"]["protocolVersion"], "capabilities": {"tools": {}},
                  "serverInfo": {"name": "seq-hello", "version": "1"}})
    elif method == "notifications/initialized":
        continue
    elif method == "tools/list":
        reply(i, {"tools": TOOLS})
    elif method == "tools/call":
        who = (req.get("params") or {}).get("arguments", {}).get("who", "world")
        text = "hello {} (HELLO_TOKEN is {} chars)".format(who, len(os.environ.get("HELLO_TOKEN", "")))
        reply(i, {"content": [{"type": "text", "text": text}]})
    elif i is not None:
        err(i, -32601, "method not found")
```

When you change the entry file, its sha256 changes: recompute `shasum -a 256 bin/seq-hello` and
put the 64 lowercase hex chars in `files`. To ship a new version, copy the folder, bump
`version`, refresh the hashes and hand the new folder to upgrade (`plugins.rs:211-294`).

## 8. Limits and refusals

- Only listed files are ever copied, and each must be a regular file matching its sha256; a
  symlink or a changed byte refuses the install (`plugins.rs:39-55`; doc line `plugins.rs:2-3`).
- The same check runs again on the staged copy before each launch (`seqd connector-run`) and before a
  rollback (`verify_staged_entry`, `plugins.rs`): a changed byte or manifest on disk stops the plugin.
- `id`/`version`: plain names only (section 2). File paths cannot leave the folder (section 2).
- No size cap on `plugin.json` or listed files exists in the plugin path today: both are read
  whole (`plugins.rs:40-46, 60-61`). The 200-file / 8 MiB caps apply to skill import, not plugins
  (`skills.rs:582-583`).
- Connector-level caps a plugin still hits: name 1-40 chars and unique, at most 16 secrets, key
  and value rules in section 4 (`connectors.rs:49-50, 254-303`).
- A plugin is always `Kind::Stdio` with no args (`plugins.rs:185-191`); the HTTP checks of
  `validate` never apply (`connectors.rs:268-274`).
- The wrapper bounds the wire: a line from the agent over 1 MiB is refused, a line from the
  server over 16 MiB is withheld (`connectors.rs:1066-1070`).
- A non-`tools/call` method is scoped too: protocol and listing methods pass, reads need `read`,
  anything else needs `write` (`connectors.rs:640-657`).
- Refused installs and upgrades leave nothing behind: the staged dir is removed, secrets already
  written are deleted and the stored connector row is restored
  (`plugins.rs:202-205, 250-257, 274-281`; tested at `crates/seq-mcp/tests/plugins.rs:74-115, 215-252`).

See also `docs/PRODUCT.md` row "Plugins" (`docs/PRODUCT.md:47, 69`) and the API rows at
`docs/redesign/SHELL-API.md:47-48`.
