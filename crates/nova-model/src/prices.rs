//! What tokens cost at the list prices of the makers. The list is the public one of LiteLLM, cut to the makers themselves:
//! what somebody else asks for the same model is not its price. A copy ships with Nova, and a newer one may lie beside it.

use crate::health::Tokens;
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{MapAccess, Visitor},
};
use serde_json::Value;
use std::{collections::BTreeMap, fmt, io::Read};

/// The names that LiteLLM has for the makers.
const MAKERS: [&str; 11] = [
    "anthropic",
    "openai",
    "gemini",
    "vertex_ai-language-models",
    "xai",
    "deepseek",
    "mistral",
    "moonshot",
    "zai",
    "minimax",
    "meta",
];
const INPUT: &str = "input_cost_per_token";
const WROTE: &str = "output_cost_per_token";
const CACHED: &str = "cache_read_input_token_cost";
const KEPT: &str = "cache_creation_input_token_cost";
const HOUR: &str = "cache_creation_input_token_cost_above_1hr";
/// So many times the price for who asks for a fast answer, where it has no prices of its own.
const FAST: &str = "fast";

/// Who made a model, whichever program asked it and on whichever way. Empty when nobody knows.
pub fn maker(model: &str) -> &'static str {
    const NAMES: [(&str, &str); 22] = [
        ("claude", "Anthropic"),
        ("gpt", "OpenAI"),
        ("codex", "OpenAI"),
        ("chatgpt", "OpenAI"),
        ("o1", "OpenAI"),
        ("o3", "OpenAI"),
        ("o4", "OpenAI"),
        ("gemini", "Google"),
        ("gemma", "Google"),
        ("grok", "xAI"),
        ("swe-", "Cognition"),
        ("deepseek", "DeepSeek"),
        ("qwen", "Alibaba"),
        ("qwq", "Alibaba"),
        ("kimi", "Moonshot"),
        ("glm", "Z.ai"),
        ("minimax", "MiniMax"),
        ("llama", "Meta"),
        ("muse", "Meta"),
        ("mistral", "Mistral"),
        ("devstral", "Mistral"),
        ("codestral", "Mistral"),
    ];
    let name = model.rsplit('/').next().unwrap_or_default().trim().to_lowercase();
    NAMES.iter().find(|(begins, _)| name.starts_with(begins)).map_or("", |it| it.1)
}

/// By model, in dollars for a token, under the names of the list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Prices(BTreeMap<String, BTreeMap<String, f64>>);

/// What each kind costs.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Each {
    input: f64,
    kept: f64,
    hour: f64,
    cached: f64,
    wrote: f64,
}

/// Of one model, by how fast it is to answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Price {
    usual: [Option<Each>; 3],
    /// Who sends more than so many tokens at once pays this for all of them. The highest one is the first.
    long: Vec<(u64, [Option<Each>; 3])>,
}

impl Prices {
    /// The copy that ships with Nova.
    pub fn shipped() -> Self {
        serde_json::from_str(include_str!("prices.json")).unwrap_or_default()
    }

    /// Of the whole list as it lies on the web. Nothing when it is something else.
    pub fn of_list(list: impl Read) -> Option<Self> {
        let List(all) = serde_json::from_reader(list).ok()?;
        (!all.0.is_empty()).then_some(all)
    }

    /// These, and of the models that are not in them those of the older ones.
    pub fn over(self, mut older: Self) -> Self {
        older.0.extend(self.0);
        older
    }

    /// As the program of an agent calls the model.
    pub fn of(&self, model: &str) -> Option<Price> {
        let name = model.trim().to_lowercase();
        // "[1m]" says how much of a talk it may hold.
        let name = name.split('[').next().unwrap_or_default();
        let name = match name.rsplit_once('/') {
            Some((maker, name)) if MAKERS.contains(&maker) => name,
            Some(_) => return None,
            None => name,
        };
        Price::of(self.0.get(name)?)
    }
}

impl Price {
    fn of(all: &BTreeMap<String, f64>) -> Option<Self> {
        let speeds = |it: Each, end: &str| {
            let times = |by: f64| Each {
                input: it.input * by,
                kept: it.kept * by,
                hour: it.hour * by,
                cached: it.cached * by,
                wrote: it.wrote * by,
            };
            let other = |speed: &str| Each::of(all, &format!("{end}{speed}"), Some(&it), None);
            [Some(it), all.get(FAST).map(|by| times(*by)).or_else(|| other("_priority")), other("_ultrafast")]
        };
        let usual = Each::of(all, "", None, None)?;
        let mut long: Vec<u64> = all.keys().filter_map(|it| above(it.strip_prefix(INPUT)?)).collect();
        long.sort_unstable_by(|a, b| b.cmp(a));
        long.dedup();
        let long = long.into_iter().map(|n| {
            let end = format!("_above_{n}k_tokens");
            (n * 1_000, speeds(Each::of(all, &end, Some(&usual), Some(usual.wrote)).unwrap_or(usual), &end))
        });
        Some(Self { usual: speeds(usual, ""), long: long.collect() })
    }

    /// In dollars, for a million tokens that a model reads and for as many that it writes.
    pub fn million(&self) -> (f64, f64) {
        self.usual[0].map_or((0.0, 0.0), |it| (it.input * 1e6, it.wrote * 1e6))
    }

    /// In dollars, of one answer: how much was sent at once decides what each token costs. `Tokens::thought` is in what it
    /// wrote, and does not cost twice.
    pub fn dollars(&self, it: &Tokens, speed: u8) -> f64 {
        let sent = it.input + it.kept + it.cached;
        let long = self.long.iter().find(|(above, _)| sent > *above).map(|it| &it.1);
        self.at(long, it, speed)
    }

    /// Of many answers together, when nobody knows how much was sent at once.
    pub fn dollars_of_many(&self, it: &Tokens) -> f64 {
        self.at(None, it, 0)
    }

    fn at(&self, long: Option<&[Option<Each>; 3]>, it: &Tokens, speed: u8) -> f64 {
        let of = |all: &[Option<Each>; 3]| all.get(usize::from(speed)).copied().flatten();
        let each = long.and_then(of).or_else(|| of(&self.usual)).or_else(|| long?[0]).or(self.usual[0]);
        let Some(each) = each else { return 0.0 };
        let hour = it.hour.min(it.kept);
        it.input as f64 * each.input
            + (it.kept - hour) as f64 * each.kept
            + hour as f64 * each.hour
            + it.cached as f64 * each.cached
            + it.wrote as f64 * each.wrote
    }
}

impl Each {
    /// The prices with this at the end of their names. What the list does not say follows from the usual ones.
    fn of(all: &BTreeMap<String, f64>, end: &str, usual: Option<&Self>, wrote: Option<f64>) -> Option<Self> {
        let says = |name: &str| all.get(&format!("{name}{end}")).copied();
        let input = says(INPUT)?;
        let as_usual = |of: fn(&Self) -> f64| usual.filter(|it| it.input > 0.0).map(|it| of(it) / it.input * input);
        let kept = says(KEPT).or_else(|| as_usual(|it| it.kept)).unwrap_or(input);
        Some(Self {
            input,
            kept,
            hour: says(HOUR).or_else(|| as_usual(|it| it.hour)).unwrap_or(kept),
            cached: says(CACHED).or_else(|| as_usual(|it| it.cached)).unwrap_or(input),
            wrote: says(WROTE).or(wrote)?,
        })
    }
}

/// "_above_272k_tokens", with a speed behind it or without: 272.
fn above(end: &str) -> Option<u64> {
    let end = ["_priority", "_ultrafast"].iter().find_map(|it| end.strip_suffix(it)).unwrap_or(end);
    end.strip_prefix("_above_")?.strip_suffix("k_tokens")?.parse().ok()
}

/// Whether this is one of the prices that count here. The list has others too, such as for a night of work.
fn counts(name: &str) -> bool {
    let Some(end) = [INPUT, WROTE, CACHED, HOUR, KEPT].iter().find_map(|it| name.strip_prefix(it)) else {
        return false;
    };
    matches!(end, "" | "_priority" | "_ultrafast") || above(end).is_some()
}

/// The whole list has megabytes. One model at a time is taken out of it.
struct List(Prices);

impl<'de> Deserialize<'de> for List {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Reads;
        impl<'de> Visitor<'de> for Reads {
            type Value = List;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("prices by model")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<List, A::Error> {
                let mut all = BTreeMap::new();
                while let Some((name, it)) = map.next_entry::<String, Value>()? {
                    let maker = it["litellm_provider"].as_str().is_some_and(|it| MAKERS.contains(&it));
                    if !maker || !matches!(it["mode"].as_str(), Some("chat" | "responses")) {
                        continue;
                    }
                    let costs = it.as_object().into_iter().flatten().filter(|(name, _)| counts(name));
                    let mut costs: BTreeMap<_, _> =
                        costs.filter_map(|(name, it)| Some((name.clone(), it.as_f64()?))).collect();
                    let fast = it["provider_specific_entry"]["fast"].as_f64().filter(|it| *it > 0.0);
                    costs.extend(fast.map(|it| (FAST.into(), it)));
                    let name = name.to_lowercase();
                    let (before, bare) = name.rsplit_once('/').map_or((false, &*name), |it| (true, it.1));
                    if Price::of(&costs).is_none() || before && all.contains_key(bare) {
                        continue;
                    }
                    // What it calls the model alone wins over the same behind the name of its maker.
                    all.insert(bare.to_owned(), costs);
                }
                Ok(List(Prices(all)))
            }
        }
        from.deserialize_map(Reads)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn of(model: Value) -> Price {
        let mut model = model;
        (model["litellm_provider"], model["mode"]) = ("openai".into(), "chat".into());
        let list = json!({"sample_spec": {"mode": "one of"}, "one": model}).to_string();
        Prices::of_list(list.as_bytes()).unwrap().of("one").unwrap()
    }

    fn is(it: f64, dollars: f64) {
        assert!((it - dollars).abs() < 1e-9, "{it} is not {dollars}");
    }

    #[test]
    fn each_kind_costs_what_the_list_says_and_a_thought_is_not_paid_twice() {
        let price = of(
            json!({INPUT: 1.0, WROTE: 100.0, CACHED: 0.125, KEPT: 10.0, HOUR: 20.0, "input_cost_per_token_batches": 9.0}),
        );
        let all = Tokens { input: 1, kept: 5, hour: 2, cached: 8, wrote: 3, thought: 3, ..Tokens::default() };
        is(price.dollars(&all, 0), 1.0 + 30.0 + 40.0 + 1.0 + 300.0);
        // Without a price of its own a kind is read as any other.
        let price = of(json!({INPUT: 2.0, WROTE: 3.0}));
        is(price.dollars(&all, 0), 2.0 + 10.0 + 16.0 + 9.0);
        is(price.dollars(&all, 1), 37.0);
    }

    #[test]
    fn who_sends_much_at_once_or_wants_it_fast_pays_more_for_all_of_it() {
        let long = json!({INPUT: 1.0, WROTE: 2.0, CACHED: 0.5, "input_cost_per_token_above_200k_tokens": 10.0,
            "input_cost_per_token_above_400k_tokens": 100.0, "output_cost_per_token_above_400k_tokens": 7.0,
            "input_cost_per_token_priority": 3.0, "output_cost_per_token_priority": 4.0});
        let price = of(long);
        let sent = |input, cached| Tokens { input, cached, wrote: 1, ..Tokens::default() };
        is(price.dollars(&sent(100_000, 100_000), 0), 100_000.0 + 50_000.0 + 2.0);
        is(price.dollars(&sent(100_001, 100_000), 0), 1_000_010.0 + 500_000.0 + 2.0);
        is(price.dollars(&sent(400_001, 0), 0), 40_000_107.0);
        is(price.dollars(&sent(10, 10), 1), 30.0 + 15.0 + 4.0);
        is(price.dollars(&sent(10, 0), 2), 12.0);
        is(price.dollars_of_many(&sent(400_001, 0)), 400_003.0);
        is(of(json!({INPUT: 1.0, WROTE: 2.0, "provider_specific_entry": {"fast": 6.0}})).dollars(&sent(1, 0), 1), 18.0);
    }

    #[test]
    fn the_maker_of_a_model_is_the_same_on_every_way_to_it() {
        for (model, is) in [
            ("claude-opus-5-6", "Anthropic"),
            ("anthropic/claude-opus-5-6", "Anthropic"),
            ("openrouter/openai/gpt-6.2-sol", "OpenAI"),
            ("swe-2-max", "Cognition"),
            ("somebody/unheard-of", ""),
            ("", ""),
        ] {
            assert_eq!(maker(model), is, "{model}");
        }
    }

    #[test]
    fn a_model_without_a_price_of_its_maker_has_none() {
        let one = |by: &str, input: f64| json!({"litellm_provider": by, "mode": "chat", INPUT: input, WROTE: 1.0});
        let list = json!({"gemini/neon": one("gemini", 1.0), "Opus-5": one("anthropic", 2.0), "anthropic/opus-5": one("anthropic", 9.0),
            "shop/sol": one("bedrock", 3.0), "half": {"litellm_provider": "openai", "mode": "chat", INPUT: 1.0}});
        let prices = Prices::of_list(list.to_string().as_bytes()).unwrap();
        let input = |model: &str| prices.of(model).map(|it| it.usual[0].unwrap().input);
        for name in ["opus-5", "Opus-5[1m]", "anthropic/opus-5"] {
            assert_eq!(input(name), Some(2.0), "{name}");
        }
        assert_eq!(input("neon"), Some(1.0));
        for name in ["", "opus", "sol", "half", "ollama/opus-5", "<synthetic>"] {
            assert_eq!(input(name), None, "{name}");
        }
        assert_eq!(Prices::of_list(&b"<html>"[..]), None);
        assert_eq!(Prices::of_list(&b"{}"[..]), None);
        let kept = serde_json::to_string(&prices).unwrap();
        assert_eq!(serde_json::from_str::<Prices>(&kept).unwrap(), prices);
    }

    #[test]
    fn nova_ships_the_prices_of_the_models_that_people_use() {
        let prices = Prices::shipped();
        for name in [
            "claude-opus-5-6",
            "claude-sonnet-5-6",
            "claude-haiku-5-5",
            "claude-fable-5-2",
            "gpt-6.3-astra",
            "gemini-4-neon",
        ] {
            assert!(prices.of(name).is_some(), "{name}");
        }
    }
}
