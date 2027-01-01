//! The folders of skills that only one agent reads.

/// Where each agent keeps the skills of a person, below the home folder, as the maker of each says it. `.agents/skills`, which all of them read, is none of these.
/// https://code.claude.com/docs/en/skills, https://antigravity.google/docs/skills, https://docs.devin.ai/cli/extensibility/skills,
/// https://docs.grok.com/build/features/skills-plugins-marketplaces, https://omp.sh/docs/skills, https://opencode.ai/docs/skills.
/// Codex had its own before it went over to the folder of all.
pub const SKILLS: [(&str, &str); 10] = [
    ("claude", ".claude/skills"),
    ("codex", ".codex/skills"),
    ("antigravity", ".gemini/config/skills"),
    ("antigravity", ".gemini/antigravity/skills"),
    ("antigravity", ".gemini/antigravity-cli/skills"),
    ("grok", ".grok/skills"),
    ("omp", ".omp/agent/skills"),
    ("devin", ".config/devin/skills"),
    ("devin", "AppData/Roaming/devin/skills"),
    ("opencode", ".config/opencode/skills"),
];
