//! What Nova can do, by the words that a person has for it. An agent that looks for one of them hears which of its tools does
//! it, and does not search on. That costs nothing until it asks: the list of tools stays as short as it is.

use nova_mcp::refused;

struct Can {
    words: &'static str,
    /// Who does not get this tool does not hear of it.
    tool: &'static str,
    says: &'static str,
}

const ALL: [Can; 17] = [
    CANVAS,
    Can {
        words: "model effort quota",
        tool: "start",
        says: "Agents, models, efforts and used plans: `find` with \"agents and models\". Another model for a helper: `say` with model.",
    },
    Can {
        words: "browser browse website internet chrome webpage",
        tool: "open",
        says: "Browser: `open` with an address shows it to the person beside your session, `read` gives its words, `run` works on it.",
    },
    Can {
        words: "terminal shell console",
        tool: "open",
        says: "Terminal: `open` with \"$ command\" runs it where the person sees it.",
    },
    Can {
        words: "library",
        tool: "start",
        says: "Library: what agents made for the person. `find` with words from its name, then `read` it.",
    },
    Can {
        words: "inbox mail email",
        tool: "inbox",
        says: "Inbox: `inbox` with words, a name or a source, and with an id for all of one.",
    },
    Can {
        words: "routine schedule reminder timer cron",
        tool: "settings",
        says: "Routine: `settings` with what \"routine\", and in to a short name, when and what, like \"Week, Fridays at 9:00 and 16:00: say what was done\".",
    },
    Can {
        words: "settings setting preferences permission permissions allow allowed",
        tool: "settings",
        says: "Settings: `settings` without anything lists them, and changes one when the person asks. What agents may do: the person opens Settings, General, \"What agents may do\".",
    },
    Can {
        words: "plan",
        tool: "plan",
        says: "Plan: `plan` with a title and steps. The person changes and starts them. Without anything it says how yours stands.",
    },
    Can {
        words: "window desktop",
        tool: "borrow",
        says: "Window of another program: `borrow` asks the person to lend you one, then `read` and `run` work in it.",
    },
    Can {
        words: "memory memories remember",
        tool: "remember",
        says: "Memory: `remember` keeps a sentence for later sessions, and `find` with words looks there too.",
    },
    Can {
        words: "helper subagent",
        tool: "start",
        says: "Helper: `start` with all that it has to know. What it found comes back to you. When it only watches work somewhere else, say where with follows: \"DESKTOP\", and the person sees it.",
    },
    Can {
        words: "computer",
        tool: "start",
        says: "Another computer of the person: `find` with \"computers\" names them, and `start` with computer works there. With bring: true a branch that is not there goes along.",
    },
    Can {
        words: "connector connection connected integration",
        tool: "find_tool",
        says: "Connected services: `find_tool` with the service or the task, then `use_tool`.",
    },
    Can {
        words: "import imported t3 t3code",
        tool: "use_tool",
        says: "Old sessions of T3 Code, Claude Code, Codex, OMP and Grok Build: `use_tool` with tool \"bring\" and arguments {\"find\": \"words from its name\"}. The person chooses what comes.",
    },
    Can { words: "chart graph", tool: "show", says: "Chart: `show`, or a fence in your answer." },
    Can {
        words: "board dashboard report html",
        tool: "show",
        says: "Page in your answer: `show` with the title page says how.",
    },
];

const CANVAS: Can = Can {
    words: "canvas draw drawing sketch whiteboard diagram flowchart",
    tool: "draw",
    says: "Canvas: a drawing beside your session. `draw` with page \"Name.canvas.stx\" begins one and draws. How to draw: `read` \"canvas\".",
};

/// They say only that one wants it.
const AROUND: &str = "a an the my your this new nova nova's how to do i can use using open make create show start tool tools in on \
                      with for of and or please what is";

fn is(words: &str, word: &str) -> bool {
    let one = word.strip_suffix('s').unwrap_or(word);
    words.split(' ').any(|it| it == word || it == one)
}

fn asked(words: &str) -> Vec<String> {
    let bare = |it: &str| it.trim_matches(|it: char| !it.is_alphanumeric()).to_lowercase();
    words.split_whitespace().map(bare).filter(|it| !it.is_empty() && !is(AROUND, it)).collect()
}

/// How it is done, a line for each, and whether the words are about nothing else. `who`: as the list of tools has it.
pub fn how(words: &str, who: &[&str]) -> Option<(String, bool)> {
    let asked = asked(words);
    let has = |it: &&Can| !refused(who, it.tool) && asked.iter().any(|word| is(it.words, word));
    let its: Vec<_> = ALL.iter().filter(has).collect();
    let only = asked.iter().all(|word| its.iter().any(|it| is(it.words, word)));
    (!its.is_empty()).then(|| (its.iter().map(|it| it.says).collect::<Vec<_>>().join("\n"), only))
}

/// Whether this means the canvas, and no drawing by its name.
pub fn is_canvas(words: &str) -> bool {
    let asked = asked(words);
    !asked.is_empty() && asked.iter().all(|word| is(CANVAS.words, word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_nova_can_do_is_found_by_the_words_of_a_person() {
        for (words, begins, only) in [
            ("canvas", "Canvas:", true),
            ("the Canvas", "Canvas:", true),
            ("canvas draw diagram", "Canvas:", true),
            ("whiteboards", "Canvas:", true),
            ("how to open a browser", "Browser:", true),
            ("terminal", "Terminal:", true),
            ("library", "Library:", true),
            ("inbox", "Inbox:", true),
            ("routine", "Routine:", true),
            ("plan", "Plan:", true),
            ("bring over my T3 sessions", "Old sessions", false),
            ("lend me a window", "Window", false),
            ("canvas of the login bug", "Canvas:", false),
        ] {
            let (says, is) = how(words, &[]).unwrap_or_else(|| panic!("{words}"));
            assert!(says.starts_with(begins) && is == only, "{words}: {is} {says}");
        }
        for words in ["", "the new", "orders of may", "search", "s"] {
            assert!(how(words, &[]).is_none(), "{words}");
        }
        assert!(is_canvas("a new drawing") && !is_canvas("the new") && !is_canvas("canvas of the login"));
    }

    #[test]
    fn nobody_hears_of_what_they_may_not_do() {
        assert!(how("canvas", &[nova_mcp::READS]).is_none() && how("inbox", &[nova_mcp::ROOM]).is_none());
        let all = nova_mcp::list(&[nova_mcp::NOVA.into()]);
        for it in &ALL {
            assert!(all.iter().any(|tool| tool["name"] == it.tool), "there is no tool {}", it.tool);
            for tool in it.says.split('`').skip(1).step_by(2) {
                assert!(all.iter().any(|it| it["name"] == tool), "{} names {tool}", it.words);
            }
        }
    }
}
