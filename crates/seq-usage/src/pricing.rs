//! Embedded pricing snapshot (USD per million tokens). Unknown models are reported as unpriced,
//! never as $0. `pricing.json` is generated from a LiteLLM snapshot by `refresh` (see
//! `crates/seq-usage/PRICING.md`); do not edit it by hand.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Per-million rates for one band of prompt size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rates {
    pub input: f64,
    pub output: f64,
    pub cache_write: f64,
    pub cache_read: f64,
}

/// Rates that replace the base rates for the whole request once its prompt (input + cache
/// write + cache read tokens) exceeds `above_tokens`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Tier {
    pub above_tokens: u64,
    #[serde(flatten)]
    pub rates: Rates,
}

/// Price multipliers for the faster (priority) and cheaper (flex) service tiers.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Multipliers {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fast: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cache_write: f64,
    pub cache_read: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<Tier>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub multipliers: Multipliers,
}

fn is_default(m: &Multipliers) -> bool {
    *m == Multipliers::default()
}

impl Price {
    pub fn base(&self) -> Rates {
        Rates {
            input: self.input,
            output: self.output,
            cache_write: self.cache_write,
            cache_read: self.cache_read,
        }
    }
}

/// Service tier a request ran on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Speed {
    #[default]
    Standard,
    Fast,
    Flex,
}

#[derive(Debug, Deserialize)]
pub struct Snapshot {
    pub snapshot: String,
    pub models: BTreeMap<String, Price>,
}

pub fn snapshot() -> &'static Snapshot {
    static S: OnceLock<Snapshot> = OnceLock::new();
    S.get_or_init(|| crate::json_from_str(include_str!("pricing.json")).expect("pricing.json"))
}

/// Resolve common log aliases (provider prefix, `[1m]`, `-latest`, date suffix), then the exact key.
/// Model identity is normalized only; this function never invents a price. A model that only shares a
/// prefix with a known one is unpriced: `gpt-5-mini` ($0.25 in) is not `gpt-5` ($1.25 in), and
/// `claude-sonnet-4-7` is not `claude-sonnet-4`.
pub fn price(model: &str) -> Option<Price> {
    let m = snapshot();
    let mut base = model.rsplit('/').next().unwrap_or(model).trim().to_string();
    if let Some(stripped) = base.strip_suffix("[1m]") {
        base = stripped.trim_end().to_string();
    }
    if let Some((prefix, date)) = base.rsplit_once('-') {
        if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) {
            base = prefix.to_string();
        }
    }
    if let Some(stripped) = base.strip_suffix("-latest") {
        base = stripped.to_string();
    }
    m.models.get(&base).copied()
}

/// Cost on the standard service tier.
pub fn cost(
    model: &str,
    input: u64,
    output: u64,
    cache_write: u64,
    cache_read: u64,
) -> Option<f64> {
    cost_at(
        model,
        input,
        output,
        cache_write,
        cache_read,
        Speed::Standard,
    )
}

/// Cost with the long-prompt tier and the fast/flex multiplier applied. A `Fast` or `Flex`
/// request on a model with no known multiplier is unpriced (`None`), never silently standard.
pub fn cost_at(
    model: &str,
    input: u64,
    output: u64,
    cache_write: u64,
    cache_read: u64,
    speed: Speed,
) -> Option<f64> {
    let p = price(model)?;
    let prompt = input + cache_write + cache_read;
    let r = match p.tier {
        Some(t) if prompt > t.above_tokens => t.rates,
        _ => p.base(),
    };
    let mult = match speed {
        Speed::Standard => 1.0,
        Speed::Fast => p.multipliers.fast?,
        Speed::Flex => p.multipliers.flex?,
    };
    Some(
        mult * (input as f64 * r.input
            + output as f64 * r.output
            + cache_write as f64 * r.cache_write
            + cache_read as f64 * r.cache_read)
            / 1e6,
    )
}

pub mod refresh {
    //! Regenerates `pricing.json` from a LiteLLM `model_prices_and_context_window.json` snapshot.
    //! Pure and offline: the caller supplies the downloaded file.
    use super::*;
    use serde_json::Value;

    /// Round away the float noise of `per_token * 1e6`.
    fn per_million(v: &Value, key: &str) -> Option<f64> {
        let x = v.get(key)?.as_f64()? * 1e6;
        Some((x * 1e6).round() / 1e6)
    }

    /// `input_cost_per_token_above_200k_tokens` style keys: the token threshold, if present.
    fn tier_threshold(v: &Value) -> Option<u64> {
        v.as_object()?.keys().find_map(|k| {
            let n = k
                .strip_prefix("input_cost_per_token_above_")?
                .strip_suffix("k_tokens")?;
            n.parse::<u64>().ok().map(|n| n * 1000)
        })
    }

    fn model(v: &Value) -> Option<Price> {
        let input = per_million(v, "input_cost_per_token")?;
        let output = per_million(v, "output_cost_per_token")?;
        let cache_write = per_million(v, "cache_creation_input_token_cost").unwrap_or(0.0);
        let cache_read = per_million(v, "cache_read_input_token_cost").unwrap_or(0.0);
        let tier = tier_threshold(v).and_then(|t| {
            let k = t / 1000;
            let key = |base: &str| format!("{base}_above_{k}k_tokens");
            let above = |base: &str, fallback: f64| per_million(v, &key(base)).unwrap_or(fallback);
            Some(Tier {
                above_tokens: t,
                rates: Rates {
                    input: per_million(v, &key("input_cost_per_token"))?,
                    output: above("output_cost_per_token", output),
                    cache_write: above("cache_creation_input_token_cost", cache_write),
                    cache_read: above("cache_read_input_token_cost", cache_read),
                },
            })
        });
        let ratio = |key: &str| {
            let x = v.get(key)?.as_f64()? * 1e6;
            (input > 0.0).then(|| (x / input * 1e6).round() / 1e6)
        };
        Some(Price {
            input,
            output,
            cache_write,
            cache_read,
            tier,
            multipliers: Multipliers {
                fast: ratio("input_cost_per_token_priority"),
                flex: ratio("input_cost_per_token_flex"),
            },
        })
    }

    /// Chat models of the two providers we read logs for, without provider-prefixed duplicates.
    fn wanted(key: &str, v: &Value) -> bool {
        let provider = v.get("litellm_provider").and_then(Value::as_str);
        let mode = v.get("mode").and_then(Value::as_str);
        !key.contains('/')
            && matches!(mode, Some("chat" | "responses"))
            && match provider {
                Some("anthropic") => key.starts_with("claude-"),
                Some("openai") => key.starts_with("gpt-5") || key.starts_with("gpt-6"),
                _ => false,
            }
    }

    /// Keys sorted at every level, so the text does not depend on serde_json's `preserve_order` feature
    /// (another crate in the workspace can switch it on for everyone).
    fn canonical(v: Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut e: Vec<_> = m.into_iter().collect();
                e.sort_by(|a, b| a.0.cmp(&b.0));
                Value::Object(e.into_iter().map(|(k, v)| (k, canonical(v))).collect())
            }
            Value::Array(a) => Value::Array(a.into_iter().map(canonical).collect()),
            v => v,
        }
    }

    /// The `pricing.json` text for a LiteLLM snapshot. `date` labels it (`YYYY-MM-DD`).
    pub fn generate(litellm: &Value, date: &str) -> Result<String, String> {
        let obj = litellm.as_object().ok_or("snapshot is not a JSON object")?;
        let models: BTreeMap<String, Price> = obj
            .iter()
            .filter(|(k, v)| wanted(k, v))
            .filter_map(|(k, v)| Some((k.clone(), model(v)?)))
            .collect();
        if models.is_empty() {
            return Err("no priceable models in the snapshot".into());
        }
        let out = serde_json::json!({
            "snapshot": date,
            "note": "USD per million tokens. Generated from LiteLLM model_prices_and_context_window.json by `cargo run -p seq-usage --bin pricing-refresh`; do not edit by hand.",
            "models": models,
        });
        Ok(crate::json_to_string_pretty(&canonical(out)).map_err(|e| e.to_string())? + "\n")
    }
}
