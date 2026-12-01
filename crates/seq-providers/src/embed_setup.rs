//! Getting the memory's local embedding model onto a machine (`seqd corpus setup`). Nothing is bundled and nothing is
//! installed unless the person says yes: [`plan`] reads what is here and returns the steps, in order, that would make
//! `nomic-embed-text` answer on Ollama's port; the caller shows them and runs them only with the person's yes.
//!
//! The pure part ([`plan`]) takes what was found as plain values so every branch is a test.

/// What a machine has now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// Ollama answers on its port.
    pub running: bool,
    /// The model is listed by the running Ollama.
    pub has_model: bool,
    /// An `ollama` program is on the path.
    pub has_binary: bool,
    pub os: Os,
    /// `brew` (macOS) or `winget` (Windows) is on the path.
    pub has_installer: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    Linux,
}

impl Os {
    pub fn here() -> Os {
        if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        }
    }
}

/// One thing to do. `Run` is a program and its arguments; `Tell` is for the person to do (no installer to use).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Run {
        why: &'static str,
        program: &'static str,
        args: Vec<&'static str>,
    },
    Tell(&'static str),
}

pub const MODEL: &str = "nomic-embed-text";

/// The steps that take `found` to a working embedder. Empty when it already is.
pub fn plan(found: Found) -> Vec<Step> {
    if found.running && found.has_model {
        return vec![];
    }
    let mut steps = vec![];
    if !found.has_binary {
        match (found.os, found.has_installer) {
            (Os::Mac, true) => steps.push(Step::Run {
                why: "install Ollama (the local model runner, MIT)",
                program: "brew",
                args: vec!["install", "ollama"],
            }),
            (Os::Windows, true) => steps.push(Step::Run {
                why: "install Ollama (the local model runner, MIT)",
                program: "winget",
                args: vec!["install", "-e", "--id", "Ollama.Ollama"],
            }),
            _ => {
                steps.push(Step::Tell(
                    "Install Ollama (download it from its official site), then run this again.",
                ));
                return steps;
            }
        }
    }
    if !found.running {
        steps.push(match found.os {
            Os::Mac => Step::Run {
                why: "start Ollama in the background",
                program: "brew",
                args: vec!["services", "start", "ollama"],
            },
            _ => Step::Tell("Start Ollama (its app, or `ollama serve`), then run this again."),
        });
    }
    steps.push(Step::Run {
        why: "download the embedding model (about 270 MB, once)",
        program: "ollama",
        args: vec!["pull", MODEL],
    });
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(running: bool, has_model: bool, has_binary: bool, os: Os, has_installer: bool) -> Found {
        Found {
            running,
            has_model,
            has_binary,
            os,
            has_installer,
        }
    }

    #[test]
    fn a_ready_machine_needs_nothing() {
        assert!(plan(f(true, true, true, Os::Mac, true)).is_empty());
    }

    #[test]
    fn a_running_ollama_without_the_model_only_pulls_it() {
        let p = plan(f(true, false, true, Os::Linux, false));
        assert_eq!(p.len(), 1);
        assert!(
            matches!(&p[0], Step::Run { program: "ollama", args, .. } if args == &["pull", MODEL])
        );
    }

    #[test]
    fn a_bare_mac_installs_starts_and_pulls_in_that_order() {
        let p = plan(f(false, false, false, Os::Mac, true));
        let programs: Vec<&str> = p
            .iter()
            .map(|s| match s {
                Step::Run { program, args, .. } => {
                    if *program == "brew" && args[0] == "install" {
                        "brew install"
                    } else if *program == "brew" {
                        "brew services"
                    } else {
                        program
                    }
                }
                Step::Tell(_) => "tell",
            })
            .collect();
        assert_eq!(programs, ["brew install", "brew services", "ollama"]);
    }

    #[test]
    fn windows_uses_winget_and_asks_the_person_to_start_ollama() {
        let p = plan(f(false, false, false, Os::Windows, true));
        assert!(matches!(
            &p[0],
            Step::Run {
                program: "winget",
                ..
            }
        ));
        assert!(matches!(&p[1], Step::Tell(_)));
        assert!(matches!(
            &p[2],
            Step::Run {
                program: "ollama",
                ..
            }
        ));
    }

    #[test]
    fn no_installer_means_the_person_is_told_and_nothing_else_is_planned() {
        let p = plan(f(false, false, false, Os::Linux, false));
        assert_eq!(p.len(), 1);
        assert!(matches!(&p[0], Step::Tell(t) if t.contains("Install Ollama")));
        let p = plan(f(false, false, false, Os::Mac, false));
        assert_eq!(p.len(), 1);
    }
}
