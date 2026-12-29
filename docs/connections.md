# Connect a service

Open **Settings**, then **Connections**. Type the service name or paste its MCP link. Check the name on the Connect button and press it once. Nova opens the service's own sign-in when it needs your permission. A public service can be ready without a sign-in. If it needs a key, check the destination in the password field before entering it.

In a talk, type `Connect Microsoft Learn` or use another service's full name. Check the destination and press **Connect** above the message. You can leave the message unsent. If a service stops answering, **Try again** uses the saved connection. If the service rejects a key, you can replace it without losing the name you gave the connection.

The suggestions from other apps are names. Nova checks the user-level MCP lists of Cursor, VS Code, GitHub Copilot, Kiro, Cline, Antigravity, Windsurf and Devin. Choosing a familiar name uses the address shipped with Nova. For a name Nova doesn't know, paste a link or command yourself. The other app's address, command and key never come with the suggestion.

If your [Intercom](https://developers.intercom.com/docs/guides/mcp) or [Webflow](https://developers.webflow.com/mcp/reference/getting-started) workspace is in the EU, paste the EU server link from the service's guide. Connecting by name uses the default server. Nova keeps the address of each existing connection.

A project link for Sentry or Vercel connects that project. If you decline an offer in a talk, Nova can still offer a different project at the same service.

You can also paste a local server's command or MCP configuration. Read the preview before starting a program. Keep credentials out of arguments and chat. Stored keys go in the system credential store. To replace a key, open the service's row in Connections.

## What agents can use

Open the row to see which tools are available and choose the projects where they can be used. Nova starts with tools the service marks as read-only. A tool marked as destructive doesn't qualify. A reply you send from the Inbox is a separate permission from allowing agents to make changes. A general switch can't let agents write to Stripe, PayPal or Square, or send mail from a Nova mailbox.

When an ACP agent asks to use a connected tool, **Always allow this** covers the specific operation Nova can identify. Allowing a search does not approve a purchase. Short tool names can change when a service updates its list. For those names and any other request Nova cannot match to one local operation, you decide for that call only.

Connecting a server gives agents tools. Only services with an Inbox reader can bring in new items without an agent asking. For example, Linear can bring assignments and comments, Notion can bring discussions, Sentry can bring new errors and Vercel can bring failed deployments. Available actions depend on the tools the server offers. If Nova cannot identify a discussion it won't offer a reply to that discussion.

## Add an agent

Choose **Add an agent** in Connections. Pick an installed ACP program or enter the command its maker gives for ACP. Check the command before pressing **Add**. The command belongs to this computer. Choose the agent in a session after Nova has checked that it speaks ACP. Models and usage depend on what the agent reports.

Nova looks on the program search path for names starting with `acp-` or ending in `-acp`. It knows the launch arguments for 30 installed programs, including GitHub Copilot, Cline, Cursor, Gemini CLI, Goose, Kimi CLI and OpenCode. These are local programs. Listing them runs nothing and downloads nothing. Check the full path and arguments in the picker before adding one.

You can [include the new agent in a team](teams.md) alongside the model you already use. To go in the other direction, [use Nova from an editor](editor.md).

## For contributors

The [featured descriptions](../crates/nova-model/src/servers/services.json) pair a service ID with its name, description, endpoint, sign-in method and optional Inbox and permission rules. A service ID also selects an installed sign. The optional `alternates` map gives each published regional or earlier MCP endpoint its own display name. These addresses share permission rules. Each connection keeps its own sign-in. The Inbox reader describes the shape of the feed. The description supplies the allowed tool names and identifies the reply destination, text and thread fields. Adding a service using the same shape needs no new branch for its name. A new shape needs a reader and tests for incomplete answers, identity and replies.

The launch arguments in [the ACP driver](../crates/nova-agents/src/acp.rs) come from [these pinned ACP Registry manifests](https://github.com/agentclientprotocol/registry/tree/cf9d156e5553f3d46f2806a2d222fafdf78dcb0a). For entries distributed by npm, check the program name in the package's `bin` field as well as its arguments.

The larger [registry catalog](../crates/nova-model/src/registry.json) is built from [reviewed contracts](../tools/registry/README.md). Search uses the installed copy. Searching never contacts any service. Only the publisher can establish that a remote service is up and available to a particular account.

## Check the connections

From the native project, run the [offline registry checks](../tools/registry/README.md) and the following tests. They use temporary projects, local servers and pretend agents.

```sh
cargo nextest run --locked -p nova-mcp --test discovery --no-capture
cargo nextest run --locked -p nova-agents --test drivers
cargo nextest run --locked -p nova-host --test all -E 'test(asks::acp::) | test(editor::) | test(swarm_board_three_saved) | test(swarm_board_two_attempts_stop) | test(swarm_board_the_editor_and) | test(permissions::) | test(a_service_reads_and_edits_only)'
```

The driver tests include three commands added by a person. The host tests connect them to a pretend shop, change what they may do and check that an editor still needs permission. In the team test each command must identify itself on the board and edit only its own copy. The second and third commands take a measured result from another agent. A second run ends at two attempts, before the third agent can spend one. Another worker uses a connected shop and its board through the same connection while an editor loads a separate conversation. The shop sees no purchase on refusal and one on approval.

On Windows or macOS, run the window tests from `native/window` with its pinned Rust toolchain.

```sh
cargo nextest run --locked -E 'test(control::tests::catalogue::) | test(server_names::tests::) | test(control::acp::tests::)' --no-capture
```

The timer starts at the connection field and stops when the saved row works and says **Connected**. It includes a local consent page and callback or a generated key where needed. It excludes app startup and opening Settings. After timing, a pretend agent opens a new talk and uses one read at each server. The test checks the individual calls. Human input and a remote service can take longer.
