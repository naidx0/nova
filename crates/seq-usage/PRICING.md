# Pricing refresh

`src/pricing.json` is generated. Do not edit it by hand.

- Input: `data/litellm-snapshot.json`, a LiteLLM `model_prices_and_context_window.json` snapshot. The
  checked-in copy is a curated subset in the same format (the claude, gpt-5 and gpt-6 chat models plus a
  few non-matching entries that the generator must skip). Records for models newer than the last full
  LiteLLM download are written from the vendors' own price pages (platform.claude.com/docs/en/about-claude/pricing
  and developers.openai.com/api/docs/pricing, read 2026-10-22; `gpt-5-mini`, `gpt-5-nano` and `gpt-5-pro` with their
  Fast and Flex rates where the page lists them; the page lists no cached-input rate for `gpt-5-pro`, so its record
  prices cached tokens at the input rate, an upper bound and never $0) in the LiteLLM keys, so the generator stays
  the only writer of `pricing.json`. To refresh, download the full file from the
  LiteLLM repository and save it over the snapshot, or pass any path.
- Script: a Rust bin, `pricing-refresh`. Offline; it never fetches.

```
cargo run -p seq-usage --bin pricing-refresh -- crates/seq-usage/data/litellm-snapshot.json 2026-10-21
```

The arguments are the input file, the snapshot date, and an optional output path (default
`src/pricing.json`). Commit the new snapshot and the new `pricing.json` together; the test
`pricing_json_is_the_generated_snapshot` fails when they disagree.

## What is selected

Entries with `mode` of `chat` or `responses`, provider `anthropic` (key `claude-*`) or `openai`
(key `gpt-5*` or `gpt-6*`), and no `/` in the key. Prices are USD per million tokens. To add another model
family when its published price is known, extend `wanted` in `src/pricing.rs` to accept that
provider/key family, add the model's official LiteLLM record to `data/litellm-snapshot.json`,
regenerate `src/pricing.json` with the command above, and add its independent expected rates to
`tests/fixtures/usage/pricing-expected.json`. Keep unknown or unverified models absent; the usage
summary reports their token volume separately rather than treating it as a zero-cost model.

## Tiers and multipliers

- `tier`: from `input_cost_per_token_above_<N>k_tokens` and its output and cache siblings. When the
  prompt (input + cache write + cache read tokens) of one request is above `above_tokens`, the whole
  request is priced at the tier rates.
- `multipliers.fast` / `multipliers.flex`: `input_cost_per_token_priority` and
  `input_cost_per_token_flex` divided by `input_cost_per_token`. Use `pricing::cost_at(.., Speed::Fast)`.
  A model with no multiplier returns `None` (unpriced) for that speed.
- The usage logs do not say which service tier a request used, so log ingest prices at `Standard`.

## Matching log ids

`price()` strips the provider prefix, `[1m]`, `-latest` and a date suffix, then looks for the exact
key, and only that. A model that shares a prefix with a known one is its own model: `gpt-5-mini`
($0.25 in) is not `gpt-5` ($1.25 in), `gpt-5-codex-mini` (not on the vendor page) is not `gpt-5-codex`,
`gpt-5.7-sol` is not `gpt-5` and `claude-sonnet-4-7` is not `claude-sonnet-4`. Until its own price is
added it is unpriced.
