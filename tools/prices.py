#!/usr/bin/env python3
"""Makes the copy of the list prices that ships with Nova: the models of the makers that an agent works with, out of LiteLLM's
public list, under the names that it has there.  prices.py <model_prices_and_context_window.json>
The list: https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json (MIT)"""
import json, pathlib, re, sys

MAKERS = "anthropic openai gemini vertex_ai-language-models xai deepseek mistral moonshot zai minimax meta".split()
MODELS = r"claude-|gpt-([5-9]|oss)|codex|o[34]|gemini-([3-9]|2\.5)|grok-([4-9]|code)|deepseek-|glm-[5-9]|kimi-|minimax-"
NOT = r"audio|realtime|image|search|embed|tts|live|@|:"
COSTS = r"(input_cost_per_token|output_cost_per_token|cache_read_input_token_cost|cache_creation_input_token_cost(_above_1hr)?)(_above_\d+k_tokens)?(_priority|_ultrafast)?"
cut = {}
for name, it in sorted(json.loads(pathlib.Path(sys.argv[1]).read_text()).items(), key=lambda it: "/" in it[0]):
    bare = name.lower().rsplit("/", 1)[-1]
    if it.get("litellm_provider") in MAKERS and it.get("mode") in ("chat", "responses") and re.match(MODELS, bare) and not re.search(NOT, bare):
        costs = {key: value for key, value in sorted(it.items()) if re.fullmatch(COSTS, key) and value is not None}
        fast = (it.get("provider_specific_entry") or {}).get("fast")
        costs |= {"fast": fast} if fast else {}
        if "input_cost_per_token" in costs and "output_cost_per_token" in costs:
            cut.setdefault(bare, costs)
to = pathlib.Path(__file__).parent.parent / "crates/nova-model/src/prices.json"
to.write_text("{\n" + ",\n".join(f"{json.dumps(name)}: {json.dumps(it)}" for name, it in sorted(cut.items())) + "\n}\n")
print(len(cut), "models", to.stat().st_size, "bytes")
