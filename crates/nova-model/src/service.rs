//! What a person calls the plans and services that OMP signs in to. Its own names for them are made for programs.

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

/// "openai-codex" is ChatGPT. One that is not here is called by its own words: "some-plan" is "Some Plan".
pub fn service(id: &str) -> String {
    if let Some((_, called)) = CALLED.iter().find(|it| it.0 == id) {
        return (*called).into();
    }
    let capital = |it: &str| it[..1].to_uppercase() + &it[1..];
    let words: Vec<_> = id.split('-').filter(|it| it.is_ascii() && !it.is_empty()).map(capital).collect();
    words.join(" ")
}
