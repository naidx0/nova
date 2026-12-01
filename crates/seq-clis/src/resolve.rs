//! Two or more installs of one CLI on PATH (for example Claude Code from npm and from the native installer).
//! [`resolve_plan`] says in one sentence what conflicts and how to end it: keep one install (the vendor's recommended
//! one when present, else the one that runs), bring it to the latest version with its own installer (the update plan,
//! which rolls back on a failed smoke test), and remove the others with the package manager that installed them.
//! An install no package manager owns (a native binary, a system package) is never deleted here: the plan is then not
//! `safe` and carries the exact commands for the person to run. [`Clis::resolve_with_progress`] runs a safe plan.
use super::*;

/// One install the plan removes. `argv` is empty when no package manager can remove it; `command` is always the line a
/// person could run (the argv joined, or a delete command for this platform).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Removal {
    pub path: PathBuf,
    pub method: Method,
    pub version: Option<String>,
    pub argv: Vec<String>,
    pub command: String,
}

/// The install the plan keeps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub path: PathBuf,
    pub method: Method,
    pub version: Option<String>,
    /// It is the one that runs now (first on PATH).
    pub active: bool,
}

/// CORE-API `ResolvePlan` (`clis_resolve_plan`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvePlan {
    pub tool: String,
    /// "Two installs of Claude Code: npm 2.1.307 and native 2.1.280."
    pub summary: String,
    pub keep: Kept,
    /// The kept install brought to the latest version first, when it is behind.
    pub update: Option<UpdatePlan>,
    pub remove: Vec<Removal>,
    /// Every step has a proven command and needs no privilege, so one button can run it.
    pub safe: bool,
    /// The button: "Keep the native install".
    pub action: String,
    /// What the button does, in one sentence.
    pub detail: String,
    /// The exact commands, in order, for a person to run when it is not safe (or to see what runs).
    pub commands: Vec<String>,
}

/// Display name of a tool.
pub fn tool_name(tool: &str) -> &str {
    match tool {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "gemini" => "Gemini CLI",
        "opencode" => "OpenCode",
        "cursor-agent" => "Cursor Agent",
        "fx" => "fx",
        "pi" => "Pi",
        "grok" => "Grok Build",
        "gh" => "GitHub CLI",
        t => t,
    }
}

/// One short word for how something was installed, for sentences.
pub fn method_word(m: Method) -> &'static str {
    match m {
        Method::Npm => "npm",
        Method::Pnpm => "pnpm",
        Method::Bun => "bun",
        Method::Volta => "Volta",
        Method::Brew => "Homebrew",
        Method::Native => "native",
        Method::Winget => "winget",
        Method::Scoop => "Scoop",
        Method::System => "system",
        Method::Unknown => "other",
    }
}

/// The install method a vendor recommends, when it says so (Anthropic: the native installer for Claude Code).
pub fn recommended_method(tool: &str) -> Option<Method> {
    (tool == "claude").then_some(Method::Native)
}

fn count_word(n: usize) -> String {
    match n {
        2 => "Two".into(),
        3 => "Three".into(),
        4 => "Four".into(),
        n => n.to_string(),
    }
}

fn quoted(platform: &str, p: &Path) -> String {
    let s = p.display().to_string();
    if platform == "windows" {
        format!("Remove-Item -LiteralPath '{}'", s.replace('\'', "''"))
    } else {
        format!("rm -- '{}'", s.replace('\'', r"'\''"))
    }
}

/// The package-manager command that removes `i`, or empty when none owns it.
pub fn removal_argv(i: &CliInstall) -> Vec<String> {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let pkg = npm_package(&i.tool).unwrap_or(&i.tool);
    match i.method {
        Method::Npm => s(&["npm", "uninstall", "-g", pkg]),
        Method::Pnpm => s(&["pnpm", "remove", "-g", pkg]),
        Method::Bun => s(&["bun", "remove", "-g", pkg]),
        Method::Volta => s(&["volta", "uninstall", pkg]),
        Method::Brew => match brew_name(&i.tool) {
            Some((name, true)) => s(&["brew", "uninstall", "--cask", name]),
            Some((name, false)) => s(&["brew", "uninstall", name]),
            None => vec![],
        },
        Method::Winget => match winget_id(&i.tool) {
            Some(id) => s(&["winget", "uninstall", "--id", id, "--exact", "--silent"]),
            None => vec![],
        },
        Method::Scoop => match scoop_app(&i.tool) {
            Some(app) => s(&["scoop", "uninstall", app]),
            None => vec![],
        },
        Method::Native | Method::System | Method::Unknown => vec![],
    }
}

/// The global prefix of an npm install: the folder before `lib/node_modules` (Unix) or `node_modules` (Windows) in its
/// real path, else the folder of a Windows shim (`<prefix>\claude.cmd`), else the parent of a `bin` folder.
fn npm_global_prefix(i: &CliInstall) -> Option<String> {
    let real = i.real_path.to_string_lossy();
    let fwd = real.replace('\\', "/");
    if let Some(n) = fwd
        .find("/lib/node_modules/")
        .or_else(|| fwd.find("/node_modules/"))
    {
        return Some(real[..n].to_string());
    }
    let path = i.path.to_string_lossy();
    let cut = path.rfind(['/', '\\'])?;
    let (dir, file) = (&path[..cut], path[cut + 1..].to_ascii_lowercase());
    if file.ends_with(".cmd") || file.ends_with(".ps1") {
        return Some(dir.to_string());
    }
    let up = dir.rfind(['/', '\\'])?;
    (&dir[up + 1..] == "bin").then(|| dir[..up].to_string())
}

/// One argument as a person would type it in this platform's shell.
fn shell_word(platform: &str, s: &str) -> String {
    if !s.contains(|c: char| c.is_whitespace() || "'\"&;|<>()$`".contains(c)) {
        s.to_string()
    } else if platform == "windows" {
        format!("'{}'", s.replace('\'', "''"))
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

/// The plan for `tool`, or None when there is at most one install of it. `latest` is the newest released version; when
/// it is unknown (the lookup failed) the newest copy found is kept, never an older one, and when a copy's version is
/// unknown too the plan is not `safe` (which copy is newest cannot be told). Copies from the same package manager as
/// the kept one are never removed automatically: `npm uninstall -g` acts on npm's own global prefix, which may be the
/// kept copy's.
pub fn resolve_plan(
    installs: &[CliInstall],
    tool: &str,
    latest: Option<&str>,
    platform: &str,
) -> Option<ResolvePlan> {
    let mine: Vec<&CliInstall> = installs.iter().filter(|i| i.tool == tool).collect();
    if mine.len() < 2 {
        return None;
    }
    let active = mine
        .iter()
        .position(|i| i.shadowed_by.is_none())
        .unwrap_or(0);
    let preferred = recommended_method(tool)
        .and_then(|m| mine.iter().position(|i| i.method == m))
        .unwrap_or(active);
    let (k, unsure) = match latest {
        Some(_) => (preferred, false),
        None => {
            // The newest copy whose version is known; the preferred one wins a tie.
            let mut best = preferred;
            for (n, i) in mine.iter().enumerate() {
                if let Some(v) = i.version.as_deref() {
                    if mine[best]
                        .version
                        .as_deref()
                        .is_none_or(|b| cmp_versions(v, b) == std::cmp::Ordering::Greater)
                    {
                        best = n;
                    }
                }
            }
            (best, mine.iter().any(|i| i.version.is_none()))
        }
    };
    let keep = mine[k];
    let ver = |i: &CliInstall| {
        i.version
            .clone()
            .unwrap_or_else(|| "unknown version".into())
    };
    let name = tool_name(tool);
    let parts: Vec<String> = mine
        .iter()
        .map(|i| format!("{} {}", method_word(i.method), ver(i)))
        .collect();
    let listed = match parts.len() {
        2 => format!("{} and {}", parts[0], parts[1]),
        _ => format!(
            "{}, and {}",
            parts[..parts.len() - 1].join(", "),
            parts[parts.len() - 1]
        ),
    };
    let summary = format!("{} installs of {name}: {listed}.", count_word(mine.len()));
    let update = latest
        .filter(|l| {
            keep.version
                .as_deref()
                .is_none_or(|v| cmp_versions(l, v) == std::cmp::Ordering::Greater)
        })
        .map(|l| plan(keep, l, vec![]));
    let remove: Vec<Removal> = mine
        .iter()
        .enumerate()
        .filter(|(n, _)| *n != k)
        .map(|(_, i)| {
            let mut argv = removal_argv(i);
            // The same package manager as the kept copy: name this copy's prefix, so the command a person runs
            // removes this copy and not the kept one (npm's configured prefix may be the kept copy's).
            if i.method == Method::Npm && keep.method == Method::Npm && !argv.is_empty() {
                if let Some(prefix) = npm_global_prefix(i) {
                    argv.splice(3..3, ["--prefix".to_string(), prefix]);
                }
            }
            let command = if argv.is_empty() {
                quoted(platform, &i.path)
            } else {
                argv.iter()
                    .map(|a| shell_word(platform, a))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            Removal {
                path: i.path.clone(),
                method: i.method,
                version: i.version.clone(),
                argv,
                command,
            }
        })
        .collect();
    let update_ok = update
        .as_ref()
        .is_none_or(|u| !u.argv.is_empty() && !u.needs_privilege);
    let shared = remove.iter().any(|r| r.method == keep.method);
    let safe = update_ok && !unsure && !shared && remove.iter().all(|r| !r.argv.is_empty());
    let kw = method_word(keep.method);
    let gone: Vec<String> = remove
        .iter()
        .map(|r| format!("the {} copy", method_word(r.method)))
        .collect();
    let gone = gone.join(" and ");
    let detail = if unsure {
        format!("The latest version of {name} could not be checked and the version of a copy is unknown, so which copy is newest cannot be told. Run the commands yourself, keeping the newest.")
    } else if shared {
        format!("Both copies come from {kw}, so removing one could reach the copy that is kept. Check that each command names the copy to remove, then run the commands yourself.")
    } else {
        match &update {
            Some(u) => format!("Updates the {kw} install to {}, then removes {gone}. If the update fails, nothing is removed.", u.to),
            None => format!("Removes {gone}. The {kw} install, {}, keeps running.", ver(keep)),
        }
    };
    let mut commands: Vec<String> = update
        .iter()
        .filter(|u| !u.argv.is_empty())
        .map(|u| u.argv.join(" "))
        .collect();
    commands.extend(remove.iter().map(|r| r.command.clone()));
    Some(ResolvePlan {
        tool: tool.into(),
        summary,
        keep: Kept {
            path: keep.path.clone(),
            method: keep.method,
            version: keep.version.clone(),
            active: keep.shadowed_by.is_none(),
        },
        update,
        remove,
        safe,
        action: format!("Keep the {kw} install"),
        detail,
        commands,
    })
}

impl Clis {
    /// Run a safe [`ResolvePlan`]: wait for idle, update the kept install (rolled back on failure, and then nothing is
    /// removed), remove the others with their package manager, and check that the kept install is the one on `PATH`.
    /// Progress is reported as [`UpdateProgress`] with steps "wait_idle", "update", "remove", "verify".
    pub fn resolve_with_progress(
        &self,
        installs: &[CliInstall],
        rp: &ResolvePlan,
        gate: &dyn TurnGate,
        run_env: &[(String, String)],
        opt: &UpdateOptions,
        on: &mut dyn FnMut(UpdateProgress),
    ) -> Result<UpdateOutcome> {
        let keep = installs
            .iter()
            .find(|i| i.tool == rp.tool && i.path == rp.keep.path)
            .ok_or_else(|| {
                Error::Other(format!(
                    "{} is no longer at {}",
                    tool_name(&rp.tool),
                    rp.keep.path.display()
                ))
            })?;
        let active = installs
            .iter()
            .find(|i| i.tool == rp.tool && i.shadowed_by.is_none());
        let to = rp
            .update
            .as_ref()
            .map(|u| u.to.clone())
            .or_else(|| keep.version.clone())
            .unwrap_or_default();
        let mut out = UpdateOutcome {
            tool: rp.tool.clone(),
            from: active.and_then(|a| a.version.clone()),
            to: to.clone(),
            status: UpdateStatus::Failed,
            smoke: None,
            log: vec![],
            at: now_ms(),
            command: None,
            fixes: vec![],
            reason: None,
        };
        if !rp.safe {
            out.reason = Some("There is no safe automatic fix. Run the commands yourself.".into());
            out.command = Some(rp.commands.join("\n"));
            out.fixes = vec!["run_manually".into()];
            return Ok(out);
        }
        let mut steps = vec!["wait_idle"];
        if rp.update.is_some() {
            steps.push("update");
        }
        steps.extend(["remove", "verify"]);
        let total = steps.len() as u32;
        let index = |s: &str| steps.iter().position(|x| *x == s).unwrap_or(0) as u32;
        let mut best = 0u32;
        let mut emit = |step: &str, state: StepState, done: u32, part: u32, line: Option<&str>| {
            // Never backwards: a later line of the same step cannot lower the bar.
            best = best.max(((done * 100 + part.min(99)) / total).min(100));
            on(UpdateProgress {
                tool: rp.tool.clone(),
                to: to.clone(),
                step: step.into(),
                state,
                index: index(step),
                total,
                pct: best,
                line: line.map(String::from),
            });
        };
        emit("wait_idle", StepState::Active, 0, 0, None);
        let start = Instant::now();
        while gate.busy(&rp.tool) {
            if start.elapsed() >= opt.wait {
                out.status = UpdateStatus::Waiting;
                out.log
                    .push("a turn is still running; try again when it ends".into());
                return Ok(out);
            }
            std::thread::sleep(opt.poll);
        }
        let mut done = 1;
        emit("wait_idle", StepState::Done, done, 0, None);
        if let Some(u) = &rp.update {
            emit("update", StepState::Active, done, 0, None);
            let o = self.update_with_progress(keep, u, &Idle, run_env, opt, &mut |p| {
                let part = if p.total > 0 { p.pct.min(99) } else { 0 };
                emit("update", StepState::Active, done, part, p.line.as_deref());
            })?;
            out.log.extend(o.log.iter().cloned());
            if o.status != UpdateStatus::Updated {
                emit("update", StepState::Failed, done, 0, None);
                out.status = UpdateStatus::Failed;
                out.smoke = o.smoke;
                out.command = o.command.or_else(|| Some(u.argv.join(" ")));
                out.reason = Some(format!(
                    "The {} install could not be updated to {}{}. Nothing was removed, and {} keeps working.",
                    method_word(keep.method),
                    u.to,
                    if o.status == UpdateStatus::RolledBack { " and was put back" } else { "" },
                    active.map(|a| format!("the {} copy", method_word(a.method))).unwrap_or_else(|| "the current install".into()),
                ));
                out.fixes = vec!["retry".into(), "run_manually".into()];
                out.at = now_ms();
                return Ok(out);
            }
            done += 1;
            emit("update", StepState::Done, done, 0, None);
        }
        let mut env: Vec<(String, String)> = run_env.to_vec();
        let updated = rp.update.is_some();
        for (n, r) in rp.remove.iter().enumerate() {
            // The copy that is kept must still be there before anything more goes: a removal that reached it (a
            // package manager acting on another prefix than the one named) stops the plan at once. After an update its
            // real path may have moved (a native install's link to its new version), so the PATH entry is checked.
            if !keep.path.exists() || (!updated && !keep.real_path.exists()) {
                emit("remove", StepState::Failed, done, 0, None);
                out.command = Some(rp.commands.join("\n"));
                out.reason = Some(format!(
                    "The {} install at {} is gone{}, so nothing more was removed. Reinstall {} and check each command before running it.",
                    method_word(keep.method),
                    keep.path.display(),
                    match n.checked_sub(1).map(|p| &rp.remove[p]) {
                        Some(p) => format!(" after removing the {} copy", method_word(p.method)),
                        None => String::new(),
                    },
                    tool_name(&rp.tool),
                ));
                out.fixes = vec!["run_manually".into()];
                out.at = now_ms();
                return Ok(out);
            }
            emit("remove", StepState::Active, done, 0, None);
            out.log.push(format!("$ {}", r.command));
            let res = run_streaming(&r.argv, &env, Duration::from_secs(600), &mut |l| {
                emit("remove", StepState::Active, done, 50, Some(l))
            });
            let (ok, text) = res.unwrap_or_else(|e| (false, e.to_string()));
            out.log.extend(text.lines().map(String::from));
            if !ok {
                emit("remove", StepState::Failed, done, 0, None);
                out.command = Some(r.command.clone());
                out.reason = Some(format!(
                    "The {} copy could not be removed{}. The {} install keeps working.",
                    method_word(r.method),
                    if is_npm_permission_error(&text) {
                        ": npm cannot write its global folder"
                    } else {
                        ""
                    },
                    method_word(keep.method)
                ));
                out.fixes = vec!["retry".into(), "run_manually".into()];
                out.at = now_ms();
                return Ok(out);
            }
        }
        done += 1;
        emit("remove", StepState::Done, done, 0, None);
        emit("verify", StepState::Active, done, 0, None);
        let path = env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        env.retain(|(k, _)| !k.eq_ignore_ascii_case("PATH"));
        let now = scan_path(&path, &[rp.tool.as_str()]);
        let runs = now.iter().find(|i| i.shadowed_by.is_none());
        let same = |a: &Path, b: &Path| norm(a) == norm(b);
        match runs {
            Some(i) if same(&i.real_path, &keep.real_path) && now.len() == 1 => {
                out.status = UpdateStatus::Updated;
                if let Some(v) = i.version.clone() {
                    out.to = v;
                }
                done += 1;
                emit("verify", StepState::Done, done, 0, None);
                self.record(keep, &out.to, UpdateStatus::Updated)?;
            }
            other => {
                emit("verify", StepState::Failed, done, 0, None);
                out.reason = Some(match other {
                    Some(i) => format!(
                        "{} on PATH is still {} {}.",
                        tool_name(&rp.tool),
                        method_word(i.method),
                        i.version.as_deref().unwrap_or("")
                    ),
                    None => format!("{} is no longer on PATH.", tool_name(&rp.tool)),
                });
                out.fixes = vec!["run_manually".into()];
            }
        }
        out.at = now_ms();
        Ok(out)
    }
}
