# Use Nova from an editor

Open Nova on this computer. In your editor, choose a local agent or a local MCP server and point it at Nova's executable. Use one of these argument lists.

| Connection | Arguments |
| --- | --- |
| ACP agent | `["editor", "acp"]` |
| MCP server | `["editor", "mcp"]` |

Both use standard input and output. If Nova uses a separate data folder, add `"--data"` and its absolute path. With the standalone `nova-host` executable this folder is required. The command connects to the running engine. It never starts an engine or opens a window.

**Answer in Nova.** Each request shows up in the main Nova conversation. Allow it once or decline. An editor cannot answer on your behalf. If the window is closed or there is no answer, nothing is shared. An agent you ask to work still has its usual permissions and asks its own questions in Nova.

Nova sends the answer when the turn finishes. If someone joins the turn with another message or types an answer to the agent, the reply stays in Nova. If the project changes or the session becomes shared, check the session in Nova before asking again.

Cancelling a prompt withdraws the question or the waiting message. If the agent has started, Nova stops only the editor's own turn. A turn you joined continues, and your queued messages still run. If the connection breaks, check the session before retrying. After a restart, Nova withdraws any editor prompt still waiting for delivery.

A team and its workers stay in Nova. Even if you know their session IDs, an editor cannot open them. You can still work in a separate private session in the same project.

A session read includes up to 100 recent messages in the order the agent read and answered them. Nova omits withdrawn messages and private steps. If a restart interrupted a recent answer, open the session in Nova to see where it stopped. If those messages or a prompt answer exceed 128 KiB, open the session in Nova to read the full text. The editor receives an error.

## ACP

Start a session in the editor's project folder or load an existing private session. Nova uses the project's last agent choice, then the one chosen for Nova. If neither is set, choose an agent in Nova. If you move the session, load it again in the new folder.

Wait for a load or prompt to finish before starting another in that session. Write a text prompt to continue the conversation. To search the Inbox, enter `/inbox planning`. To read a page, enter `/pages`, then `/read-page` followed by its ID. These commands ask Nova directly. They add nothing to the session.

If you stop a running prompt in Nova, the editor receives `cancelled`.

## MCP

- `sessions` lists private sessions in stable ID order. Activity between pages does not move a session past the cursor. Pass `cwd` to limit the list to a project, or pass `nextCursor` back as `cursor` for another page. If the session at the cursor is gone, start the list again.
- `new_session` takes a project folder (`cwd`). `read_session` takes a `sessionId` and returns recent messages. `prompt` takes a `sessionId` and `text`.
- `inbox` takes search `words`. Only sources you let agents read are included. Session history stays separate.
- `pages` lists web pages open in Nova. `read_page` takes a `pageId` and returns the visible text. If the tab moves to another address, ask again. Nova removes the browser's title and address line. The editor cannot run a script, click a button or grant sign-in access through this tool.
