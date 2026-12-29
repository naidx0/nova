# HTTP services, version 1

The app ships `crates/nova-model/src/registry.json`. It never needs to download the catalog.
The file is a UTF-8 array sorted by display name, one object per line. IDs stay fixed when copy changes.
Only `header` entries carry a header name. A missing homepage means there was no separate link to show.

Run from `native` with Python 3.10 or newer. The first two commands work offline.

```sh
python -B tools/registry/test_registry.py -v
python -B tools/registry/refresh.py
python -B tools/registry/refresh.py --refresh
```

The default checks the shipped bytes. `--write` rebuilds them offline from [the reviewed contracts](contracts-v1.tsv).
`--refresh` first checks the contracts against the [official MCP Registry](https://registry.modelcontextprotocol.io/v0.1/servers?version=latest&limit=100).
It follows the registry cursor and never follows redirects or contacts a listed service. A missing, changed, stale
or duplicate record stops replacement and lists the IDs to review. A failed download leaves the catalog intact.

## Reviewing a service

The first column identifies a [public registry release](https://modelcontextprotocol.io/registry/registry-aggregators).
For example, [API Ninjas 1.0.0](https://registry.modelcontextprotocol.io/v0.1/servers/com.api-ninjas%2Fmcp/versions/1.0.0)
is `com.api-ninjas/mcp@1.0.0`. Use the publication day in UTC. Registry metadata is
[dedicated to the public domain](https://modelcontextprotocol.io/registry/terms-of-service).

Choose the latest active release, with one fixed HTTPS Streamable HTTP address in the publisher's DNS namespace.
The [registry verifies the namespace](https://modelcontextprotocol.io/registry/remote-servers), not the URL.
Keep one entry per publisher and host. Check Nova's featured services for duplicates. Leave out redirects,
retired services, placeholders, local addresses, URLs with credentials, commands and unclear sign-in requirements.

| Wire contract | Evidence | App authentication |
| --- | --- | --- |
| Bearer | One required secret Authorization header explicitly describes Bearer | `bearer` |
| X-API-Key | One required secret API key header with that name, ignoring case | `header` |
| No auth | The publisher explicitly states this in the registry description | `none` |
| Public | The linked publisher guide describes unauthenticated access at this address | `none` |
| OAuth | The linked publisher guide describes browser sign-in for remote MCP clients | `oauth` |

Registry-only evidence expires after 180 days. For Public and OAuth, recheck the linked documentation even
when the registry version stays the same. Never infer either from an empty headers list. Examples include
[Microsoft Learn](https://learn.microsoft.com/training/support/mcp) and
[GitLab](https://docs.gitlab.com/user/model_context_protocol/mcp_server/).
[Ship24](https://docs.ship24.com/integrate-with-ai) and [API Ninjas](https://api-ninjas.com/mcp) document the two key formats.
The chosen sign-in is for using the service. [CleanVector](https://cleanvector.ai/mcp) and
[DeepInquiry](https://www.deepinquiry.ai/docs/mcp) allow discovery without a key.

Write a short name and a concrete description. Keep the rows ordered by registry name. Update `REVIEWED`
in `refresh.py` to the review date and run `--refresh`, then the offline checks. Review the diff before shipping.
Never save a raw page, a header value or a credential. The generator copies no remote prose or code into the app.

## What the proof covers

Every contract drives an in-memory pretend server. Tests send [Streamable HTTP](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports)
request objects for initialization, the initialized notification and tool discovery. They check the exact address,
the selected sign-in and rejection controls. The pretend servers require the chosen headers throughout, even if
a provider permits anonymous discovery. They simulate an OAuth challenge and a completed sign-in.
The [Rust discovery test](../../crates/nova-mcp/tests/discovery.rs) also uses the real HTTP client against a
loopback server for every pinned path and authentication method. It sends a read after discovery and checks the
headers, arguments and reply. This read is synthetic. The [native window tests](../../window/src/control/tests/catalogue.rs)
start with no connections. They exercise the Connect button, the local consent page, the callback and both key formats.
A new talk then uses the services and checks the call at each listener.
Neither suite contacts publishers or establishes uptime, account eligibility or the contents of a live account.

The window tests cover every featured remote MCP service that uses standard HTTP sign-in or public access.
The examples below use the publisher's address and a representative read. The local service
also offers an unrelated write to check that connecting it does not permit changes.

| Example | Read operation |
| --- | --- |
| [Linear](https://linear.app/docs/mcp) | `list_issues` |
| [Notion](https://developers.notion.com/guides/mcp/mcp-supported-tools) | `notion-search` |
| [Sentry](https://mcp.sentry.dev/) | `find_organizations` |
| [Vercel](https://vercel.com/docs/agent-resources/vercel-mcp/tools) | `list_teams` |
| [Figma](https://developers.figma.com/docs/figma-mcp-server/tools-and-prompts/) | `get_design_context` |
| [Stripe](https://docs.stripe.com/mcp) | `list_customers` |
| [Supabase](https://supabase.com/docs/guides/ai-tools/mcp) | `list_projects` |
| [Context7](https://github.com/upstash/context7/tree/master/packages/mcp) | `resolve-library-id` |
| [DeepWiki](https://docs.devin.ai/work-with-devin/deepwiki-mcp) | `read_wiki_structure` |
| [Hugging Face](https://github.com/huggingface/hf-mcp-server) | `hub_repo_search` |
| [Granola](https://docs.granola.ai/help-center/sharing/integrations/mcp) | `search_meetings` |
| [Wispr Flow](https://docs.wisprflow.ai/articles/9551372685-connect-an-mcp-client-to-wispr-flow-remote-mcp-server) | [`get_meeting`](https://claude.com/marketplace/plugins/wispr-flow) |
| [Canva](https://github.com/canva-sdks/canva-skills) | [`read_design`](https://www.canva.com/en_au/help/mcp-canva-usage/) |
| [Airtable](https://support.airtable.com/articles/9897799762-using-the-airtable-mcp-server) | `list_workspaces` |
| [Cloudflare](https://developers.cloudflare.com/agents/model-context-protocol/cloudflare/servers-for-cloudflare/) | `whoami` |
| [PayPal](https://developer.paypal.com/ai-tools/mcp-server/) | [`list_invoices`](https://developer.paypal.com/ai-tools/agent-tools) |
| [Intercom](https://developers.intercom.com/docs/guides/mcp) | `search_conversations` |
| [Netlify](https://docs.netlify.com/build/build-with-ai/agent-setup-guides/agent-setup-overview/) | [`get-netlify-coding-context`](https://github.com/netlify/netlify-mcp/blob/main/SPIKE_FINDINGS.md) |
| [PostHog](https://posthog.com/docs/model-context-protocol/tools) | `projects-get` |
| [ClickUp](https://developer.clickup.com/docs/connect-an-ai-assistant-to-clickups-mcp-server) | [`clickup_get_task`](https://developer.clickup.com/docs/mcp-tools) |
| [monday.com](https://developer.monday.com/api-reference/docs/integrate-with-monday-mcp) | [`get_user_context`](https://developer.monday.com/api-reference/docs/platform-mcp-tools) |
| [Neon](https://neon.com/docs/ai/neon-mcp-server) | `list_projects` |
| [Webflow](https://developers.webflow.com/mcp/reference/getting-started) | [`data_sites_read_tool`](https://developers.webflow.com/mcp/tools/data-tools) |
| [Square](https://developer.squareup.com/docs/mcp) | [`get_service_info`](https://github.com/square/square-mcp-server/issues/27) |
| [Zapier](https://docs.zapier.com/mcp/get-started/connect/claude-code) | [`list_zapier_skills`](https://docs.zapier.com/mcp/overview/how-tools-work) |

The [earlier Cloudflare server](https://github.com/cloudflare/mcp-server-cloudflare/blob/main/apps/workers-bindings/README.md)
covered Workers Bindings. New Cloudflare connections use the API server. Check the access shown by Cloudflare
before approving. Netlify also recommends its new address. PayPal documents the `/http` path for Streamable HTTP.
The tests preserve explicit older addresses. They do not check whether the provider still accepts them.
