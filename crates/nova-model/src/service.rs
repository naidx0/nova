//! What a person calls the plans and services that OMP signs in to. Its own names for them are made for programs.

use crate::ModelInfo;

/// Those that are not called as OMP writes them.
const CALLED: [(&str, &str); 35] = [
    ("amazon-bedrock", "Bedrock"),
    ("anthropic", "Claude"),
    ("anthropic-long-lived", "Claude"),
    ("antigravity-cli", "Antigravity"),
    ("deepinfra", "DeepInfra"),
    ("deepseek", "DeepSeek"),
    ("devin-cli", "Devin"),
    ("github-copilot", "GitHub Copilot"),
    ("gitlab-duo", "GitLab Duo"),
    ("gitlab-duo-agent", "GitLab Duo"),
    ("google", "Gemini"),
    ("google-ai-ultra", "Google AI Ultra"),
    ("google-vertex", "Vertex AI"),
    ("huggingface", "Hugging Face"),
    ("kimi-code", "Kimi"),
    ("kimi-code-global", "Kimi"),
    ("litellm", "LiteLLM"),
    ("llama.cpp", "llama.cpp"),
    ("lm-studio", "LM Studio"),
    ("minimax", "MiniMax"),
    ("nanogpt", "NanoGPT"),
    ("nvidia", "NVIDIA"),
    ("openai", "OpenAI"),
    ("openai-codex", "ChatGPT"),
    ("openai-codex-device", "ChatGPT"),
    ("opencode-go", "OpenCode Go"),
    ("opencode-zen", "OpenCode Zen"),
    ("openrouter", "OpenRouter"),
    ("sambanova", "SambaNova"),
    ("siliconflow", "SiliconFlow"),
    ("vllm", "vLLM"),
    ("xai", "xAI"),
    ("xai-oauth", "SuperGrok"),
    ("zai", "Z.AI"),
    ("zai-coding-plan", "Z.AI"),
];

/// Those that OMP signs in to in the browser. That can come to its end by itself. For the others it takes a key.
const IN_THE_BROWSER: [&str; 18] = [
    "anthropic",
    "antigravity-cli",
    "cursor",
    "devin",
    "fireworks-nexus",
    "github-copilot",
    "gitlab-duo",
    "gitlab-duo-agent",
    "google-ai-ultra",
    "kilo",
    "kimi-code",
    "kimi-code-global",
    "kiro",
    "muse-code",
    "openai-codex",
    "openrouter",
    "stencil",
    "xai-oauth",
];

/// Whether `omp login` with this id leads to a sign-in in the browser.
pub fn has_sign_in(id: &str) -> bool {
    IN_THE_BROWSER.contains(&id)
}

/// Whose plan a model of OMP goes with: "stencil" of "stencil/some-model".
pub fn plan_of(model: &str) -> Option<&str> {
    model.split_once('/').map(|it| it.0)
}

/// Behind the name of one that nobody signed in to: a key pays for it, and that lies where OMP finds it by itself.
pub const BY_KEY: &str = " by key";

/// Whose these models are, by how their ids begin and as one calls them, in the order of the models.
pub fn services(models: &[ModelInfo]) -> Vec<(&str, String)> {
    let mut all: Vec<(&str, String)> = vec![];
    for (id, it) in models.iter().filter_map(|it| Some((plan_of(&it.id)?, it))) {
        if all.iter().all(|it| it.0 != id) {
            let by = it.label.split(" / ").next().is_some_and(|who| who.ends_with(BY_KEY));
            all.push((id, service(id) + if by { BY_KEY } else { "" }));
        }
    }
    all
}

/// The same without those that only a key pays for: nobody can sign out of these.
pub fn signed_in_to(models: &[ModelInfo]) -> impl Iterator<Item = &str> {
    services(models).into_iter().filter(|it| !it.1.ends_with(BY_KEY)).map(|it| it.0)
}

/// How it begins when a look at an agent says that it works with the models of others. An engine from before does not say that.
pub const WORKS_WITH: &str = "Its program answers, and works with ";

/// All of it. One more plan changes nothing else of a look.
pub fn works_with(models: &[ModelInfo]) -> String {
    let names: Vec<_> = services(models).into_iter().map(|it| it.1).collect();
    format!("{WORKS_WITH}{}.", names.join(", "))
}

/// "openai-codex" is ChatGPT. One that is not here is called by its own words: "some-plan" is "Some Plan".
pub fn service(id: &str) -> String {
    if let Some((_, called)) = CALLED.iter().find(|it| it.0 == id) {
        return (*called).into();
    }
    let capital = |it: &str| it[..1].to_uppercase() + &it[1..];
    let words: Vec<_> = id.split('-').filter(|it| it.is_ascii() && !it.is_empty()).map(capital).collect();
    words.join(" ")
}
