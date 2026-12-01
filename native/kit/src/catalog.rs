//! The one model list and the one set of provider marks for the whole app (orchestrator, Nov 5).
//! Every picker, hover card, settings page and fixture reads models and provider icons from here, so
//! a model never has two names and a provider never has two marks.
//!
//! Names are short ("Opus 5.5", never "Claude Opus 5.5"). Provider marks are the monochrome
//! `assets/icons/logo-<name>.svg` files drawn in one treatment everywhere: the theme's one logo tint
//! (`logos::tint`), never a brand's own colour.

use gpui::{Hsla, Svg};

use crate::icons::icon;
use crate::theme::Theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    Anthropic,
    OpenAI,
    Xai,
    Google,
    Cursor,
    /// Open models served by others (Kimi, DeepSeek): the "More" row.
    Other,
    /// OpenCode (738): an agent program the core runs (providers.json) that brings no models of its own; a model it
    /// runs keeps its maker's mark. Not in `ALL`, the pickers' providers, each of which lists models.
    OpenCode,
    /// Devin (owner, Nov 16): an ACP agent like OpenCode; its models come over ACP.
    Devin,
    /// Kiro's CLI and fx (review 6, Nov 20: the providers T3 Code has): ACP agents like Devin, started as T3 Code
    /// starts them; their models come over ACP.
    Kiro,
    Fx,
    /// Google's Antigravity CLI (`agy`, ACP): an agent program like Kiro; its models come over ACP.
    Antigravity,
    /// Pi (`pi --mode rpc`): an agent program whose live RPC session discovers its own models.
    Pi,
}

impl Provider {
    /// The pickers' providers, each with models in `MODELS`.
    pub const ALL: [Provider; 6] = [Provider::Anthropic, Provider::OpenAI, Provider::Xai, Provider::Google, Provider::Cursor, Provider::Other];

    /// The provider's one display name on every screen (pickers, Settings > Providers,
    /// onboarding tiles): the company, never the product or the CLI.
    pub fn name(self) -> &'static str {
        match self {
            Provider::Anthropic => "Anthropic",
            Provider::OpenAI => "OpenAI",
            Provider::Xai => "xAI",
            Provider::Google => "Google",
            Provider::Cursor => "Cursor",
            Provider::Other => "More",
            Provider::OpenCode => "OpenCode",
            Provider::Devin => "Devin",
            Provider::Kiro => "Kiro",
            Provider::Fx => "fx",
            Provider::Antigravity => "Antigravity",
            Provider::Pi => "Pi",
        }
    }

    /// The product people sign in to and chats name as the agent ("Claude", "Gemini"), not the
    /// provider's display name — that is `name()`.
    pub fn product(self) -> &'static str {
        match self {
            Provider::Anthropic => "Claude",
            Provider::OpenAI => "OpenAI",
            Provider::Xai => "xAI",
            Provider::Google => "Gemini",
            Provider::Cursor => "Cursor",
            Provider::Other => "Other models",
            Provider::OpenCode => "OpenCode",
            Provider::Devin => "Devin",
            Provider::Kiro => "Kiro",
            Provider::Fx => "fx",
            Provider::Antigravity => "Antigravity",
            Provider::Pi => "Pi",
        }
    }

    /// The embedded icon name (`icons::path` resolves it).
    pub fn icon(self) -> &'static str {
        match self {
            Provider::Anthropic => "logo-claude",
            Provider::OpenAI => "logo-openai",
            Provider::Xai => "logo-grok",
            Provider::Google => "logo-gemini",
            Provider::Cursor => "logo-cursor",
            Provider::Other => "dots",
            Provider::OpenCode => "logo-opencode",
            Provider::Devin => "logo-devin",
            Provider::Kiro => "logo-kiro",
            Provider::Fx => "logo-fx",
            Provider::Antigravity => "logo-antigravity",
            Provider::Pi => "logo-pi",
        }
    }

    /// The vendor logo key (`logos`), if the provider has one.
    pub fn logo(self) -> Option<&'static str> {
        crate::logos::key(self.icon())
    }

    /// The colour its logo is drawn in (logos.rs): the theme's logo tint, else text-1.
    pub fn tint(self, t: &Theme) -> Hsla {
        self.logo().map(|k| crate::logos::colour(k, t.mode, t.text1)).unwrap_or(t.text1)
    }

    /// From a stored or typed name ("anthropic", "Claude", "gpt", "grok", "gemini").
    pub fn parse(s: &str) -> Option<Provider> {
        match s.trim().to_ascii_lowercase().as_str() {
            "anthropic" | "claude" | "brand-anthropic" | "provider-anthropic" | "provider-claude" => Some(Provider::Anthropic),
            "openai" | "gpt" | "codex" | "chatgpt" | "brand-openai" | "provider-openai" => Some(Provider::OpenAI),
            "xai" | "grok" | "brand-xai" | "provider-xai" => Some(Provider::Xai),
            "google" | "gemini" | "brand-google" | "provider-google" => Some(Provider::Google),
            "cursor" | "composer" | "brand-cursor" | "provider-cursor" => Some(Provider::Cursor),
            "more" | "other" => Some(Provider::Other),
            "opencode" | "brand-opencode" | "provider-opencode" => Some(Provider::OpenCode),
            "devin" | "brand-devin" | "provider-devin" => Some(Provider::Devin),
            "kiro" | "kiro-cli" | "brand-kiro" | "provider-kiro" => Some(Provider::Kiro),
            "fx" | "brand-fx" | "provider-fx" => Some(Provider::Fx),
            "antigravity" | "agy" | "google antigravity" | "brand-antigravity" | "provider-antigravity" => Some(Provider::Antigravity),
            "pi" | "pi coding agent" | "brand-pi" | "provider-pi" => Some(Provider::Pi),
            _ => None,
        }
    }
}

/// A provider's mark at `size` in the one treatment.
pub fn provider_icon(p: Provider, size: f32, t: &Theme) -> Svg {
    icon(p.icon(), size, p.tint(t))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    /// The one name the app shows ("Opus 5.5").
    pub name: &'static str,
    pub provider: Provider,
    /// Context window as the pickers write it ("1M", "200K").
    pub context: &'static str,
    /// In the Favourites group by default.
    pub favourite: bool,
}

const fn m(name: &'static str, provider: Provider, context: &'static str, favourite: bool) -> Model {
    Model { name, provider, context, favourite }
}

/// Every model the app offers, grouped by provider in picker order.
pub const MODELS: &[Model] = &[
    m("Opus 5.5", Provider::Anthropic, "1M", false),
    m("Sonnet 5.5", Provider::Anthropic, "1M", true),
    m("Haiku 5.5", Provider::Anthropic, "200K", false),
    m("GPT-6.1 Sol", Provider::OpenAI, "400K", false),
    m("GPT-6 Luna", Provider::OpenAI, "400K", false),
    m("Grok 4", Provider::Xai, "256K", false),
    m("Grok 4 Fast", Provider::Xai, "2M", false),
    m("Gemini 2.5 Pro", Provider::Google, "1M", false),
    m("Gemini 2.5 Flash", Provider::Google, "1M", false),
    m("Composer 2", Provider::Cursor, "200K", true),
    m("Kimi K2", Provider::Other, "256K", false),
    m("DeepSeek V3.2", Provider::Other, "128K", false),
];

/// Effort levels, one spelling everywhere.
pub const EFFORTS: [&str; 4] = ["Low", "Medium", "High", "Max"];

/// The model called `name` (exact, the one spelling).
pub fn model(name: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.name == name)
}

/// A provider's models in picker order.
pub fn models_of(p: Provider) -> impl Iterator<Item = &'static Model> {
    MODELS.iter().filter(move |m| m.provider == p)
}

/// The default favourites.
pub fn favourites() -> impl Iterator<Item = &'static Model> {
    MODELS.iter().filter(|m| m.favourite)
}

/// The provider a model belongs to by any name the app meets: the catalogue's ("Sonnet 5.5"), a registry or usage id
/// ("claude-opus-5-5", "gpt-6.1-sol", "gemini-3-pro", "grok-4", "composer-2") or a picker label ("GPT-6 Luna",
/// "Cursor Auto"). Owner, Nov 5: "models need to be matched to providers".
pub fn provider_of(name: &str) -> Option<Provider> {
    if let Some(m) = model(name) {
        return Some(m.provider);
    }
    let n = name.trim().to_ascii_lowercase();
    // Any word that names a provider family settles it: an alias the CLI labels ("Use the default model
    // (currently Opus 5.5)") still resolves by the model it names, not only by its first word.
    for w in n.split(['-', ' ', '.', '/', '[', ':', '(', ')']) {
        match w {
            "claude" | "opus" | "sonnet" | "haiku" | "fable" | "opusplan" | "anthropic" => return Some(Provider::Anthropic),
            "gpt" | "codex" | "o1" | "o3" | "o4" | "openai" | "chatgpt" => return Some(Provider::OpenAI),
            "gemini" | "google" => return Some(Provider::Google),
            "grok" | "xai" => return Some(Provider::Xai),
            "composer" | "cursor" => return Some(Provider::Cursor),
            "pi" => return Some(Provider::Pi),
            // Devin's own models (SWE-2, SWE-2 Flash): the logo it runs on (Max's walk, Nov 22 2026, 03.png).
            "swe" | "devin" => return Some(Provider::Devin),
            "kimi" | "deepseek" => return Some(Provider::Other),
            _ => {}
        }
    }
    None
}

/// Hermes is an agent with its own mark, not a catalogue provider.
fn is_hermes(name: &str) -> bool {
    name.trim().to_ascii_lowercase().starts_with("hermes")
}

/// The icon a model's chip, row or picker shows: its provider's logo. `None` when the provider is
/// unknown: a surface draws the provider monogram or nothing, never a default glyph (T346, owner:
/// "no model means no model glyph").
pub fn model_icon(name: &str) -> Option<&'static str> {
    if is_hermes(name) {
        return Some("brand-hermes");
    }
    provider_of(name).map(|p| p.icon())
}

/// A model's mark at `size` in the one treatment (the provider's logo in the theme's logo tint), or `None`
/// when the provider is unknown.
pub fn model_mark(name: &str, size: f32, t: &Theme) -> Option<Svg> {
    match provider_of(name) {
        Some(p) => Some(provider_icon(p, size, t)),
        None => model_icon(name).map(|i| icon(i, size, t.text1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_name_per_model_and_every_provider_has_a_mark() {
        let mut names: Vec<&str> = MODELS.iter().map(|m| m.name).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n, "a model is listed twice");
        for m in MODELS {
            assert!(!m.name.starts_with("Claude ") && !m.name.contains("  "), "short names only: {}", m.name);
            assert!(crate::icons::path(m.provider.icon()).is_some(), "{} has no embedded mark", m.provider.name());
        }
        for p in Provider::ALL {
            assert_eq!(Provider::parse(p.name()), Some(p));
            assert!(models_of(p).count() >= 1, "{} lists no model", p.name());
        }
        // 738: OpenCode is an agent program with no models of its own; it still has its one name and its real logo.
        assert_eq!(Provider::parse("opencode"), Some(Provider::OpenCode));
        assert_eq!(Provider::parse(Provider::OpenCode.name()), Some(Provider::OpenCode));
        assert!(crate::icons::path(Provider::OpenCode.icon()).is_some(), "OpenCode has no embedded mark");
        assert_eq!(Provider::OpenCode.logo(), Some("opencode"));
        assert!(!Provider::ALL.contains(&Provider::OpenCode), "the pickers list providers with models");
        assert_eq!(Provider::parse("devin"), Some(Provider::Devin));
        assert!(crate::icons::path(Provider::Devin.icon()).is_some(), "Devin has no embedded mark");
        assert_eq!(Provider::Devin.logo(), Some("devin"));
        for (id, p, key) in [("kiro", Provider::Kiro, "kiro"), ("fx", Provider::Fx, "fx"), ("antigravity", Provider::Antigravity, "antigravity"), ("pi", Provider::Pi, "pi")] {
            assert_eq!(Provider::parse(id), Some(p));
            assert!(crate::icons::path(p.icon()).is_some(), "{id} has no embedded mark");
            assert_eq!(p.logo(), Some(key));
        }
        assert_eq!(Provider::parse("kiro-cli"), Some(Provider::Kiro), "by its binary's name too");
        assert_eq!(Provider::parse("agy"), Some(Provider::Antigravity), "Antigravity by its binary's name too");
        assert_eq!(Provider::parse("pi"), Some(Provider::Pi));
        // Contract change (owner, Nov 5): providers draw the vendors' real logos in colour.
        assert_eq!(model_icon("Sonnet 5.5"), Some("logo-claude"));
        assert_ne!(Provider::Anthropic.tint(&Theme::light()), Theme::light().text1, "Claude is coral, not grey");
        assert_eq!(model_icon("no such model"), None);
        assert!(favourites().count() >= 1);
        assert_eq!(EFFORTS[1], "Medium");
    }

    /// The owner's Usage by model (Nov 5, image-10) drew a default box for every row: ids, not catalogue names.
    #[test]
    fn model_ids_draw_their_providers_logo() {
        for (id, icon) in [
            ("claude-opus-5-5", "logo-claude"),
            ("claude-sonnet-5-5[1m]", "logo-claude"),
            ("claude-haiku-4-5-20251001", "logo-claude"),
            ("claude-fable-5-1", "logo-claude"),
            ("Haiku 5.5", "logo-claude"),
            ("opus", "logo-claude"),
            ("gpt-6.1-sol", "logo-openai"),
            ("gpt-5.6-luna", "logo-openai"),
            ("GPT-6 Luna", "logo-openai"),
            ("codex-mini", "logo-openai"),
            ("gemini-3-pro", "logo-gemini"),
            ("grok-code-fast-1", "logo-grok"),
            ("composer-2", "logo-cursor"),
            ("Cursor Auto", "logo-cursor"),
            ("Pi default", "logo-pi"),
            ("pi/default", "logo-pi"),
            ("hermes-4-405b", "brand-hermes"),
        ] {
            assert_eq!(model_icon(id), Some(icon), "{id}");
            assert!(crate::icons::path(icon).is_some(), "{icon} is embedded");
        }
        assert_eq!(model_icon("mystery-7b"), None, "an unknown provider means monogram or nothing");
    }
}
