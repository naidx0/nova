//! Reading a shell command into words and parts: quotes, expansions, here-documents, redirections and the nesting a
//! script can hide commands in.

/// The shell a command is written for. Claude's `Bash` tool and Codex run a POSIX shell; Claude's `PowerShell` tool (on
/// Windows) runs PowerShell, which quotes, escapes and redirects differently: read with the POSIX rules, `"a\" ; x ; "\"`
/// is one quoted word, while PowerShell runs `x`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shell {
    Posix,
    PowerShell,
}

impl Shell {
    pub(crate) fn of(tool: &str) -> Shell {
        if tool.eq_ignore_ascii_case("powershell") {
            Shell::PowerShell
        } else {
            Shell::Posix
        }
    }
}

/// One shell word as the shell would pass it: quotes removed, and whether a `$` expansion makes its value unknown here.
#[derive(Debug, Default)]
pub(crate) struct Word {
    pub(crate) text: String,
    pub(crate) quoted: bool,
    pub(crate) dynamic: bool,
    /// How much of `text` was read before its last expansion: what follows is known (the delete check takes a command's
    /// name from it when a folder separator follows, as in `$HOME/bin/rm`, [`run_name`]).
    pub(crate) dyn_at: usize,
    /// A PowerShell escape (`` `x ``) went into it: the surface text is a different script than the one read, so
    /// [`script_class`] keeps it asking, as [`shell_parts`] did.
    pub(crate) escaped: bool,
}

impl Word {
    /// An expansion (a parameter, a substitution) at this point of the word: its value is not known here.
    pub(crate) fn expands(&mut self) {
        self.dynamic = true;
        self.dyn_at = self.text.len();
    }
}

/// What the word after a redirection operator is: a file read from, a file written to, or a descriptor copied; and, read
/// for the delete check only ([`commands`]), a here-string (`<<< text`), the command's input.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Target {
    In,
    Out,
    Dup,
    Here,
}

/// One command of a script as [`shell_parts`] reads it: its words, the files its redirections write (`> f`, `>> f`,
/// `2> f`, `&> f`), which [`script_class`] judges, and the files they read (`< f`; bash's `< /dev/tcp/host/port` opens a
/// connection), which keep an "Always allow" rule exact ([`rule_prefix`]). Read for the delete check ([`commands`]), also
/// what it reads on its input when that is written in the script (a here-document's lines, a here-string), and whether
/// its input is the output of the command before it (`a | b`).
#[derive(Debug, Default)]
pub(crate) struct Part {
    pub(crate) words: Vec<Word>,
    pub(crate) writes: Vec<Word>,
    pub(crate) reads: Vec<Word>,
    pub(crate) input: Option<String>,
    /// `input` is a here-string (`<<< text`), not a here-document's lines: what the command runs on it is not read
    /// here the way a quoted document's is, so [`script_class`] keeps it asking.
    pub(crate) here_string: bool,
    /// `input` is a here-string with an expansion in it: its text is not what the command reads.
    pub(crate) input_unknown: bool,
    pub(crate) piped: bool,
    /// A `&` ended it, so the command runs outside the run's watch: [`script_class`] keeps it asking, as [`shell_parts`]
    /// did.
    pub(crate) background: bool,
}

/// A here-document opened on the line being read ([`here_doc`]): the line that ends it, whether leading tabs are stripped
/// from its lines (`<<-`), whether its delimiter was quoted (its lines are then taken as written, not expanded), and the
/// command it feeds (its index in [`Lex::parts`]).
#[derive(Debug)]
pub(crate) struct HereDoc {
    pub(crate) delim: String,
    pub(crate) strip: bool,
    pub(crate) quoted: bool,
    pub(crate) part: usize,
}

/// A script as [`commands`] reads it: its commands, and the scripts inside them (command and process substitutions,
/// subshells, groups, script blocks, an unquoted here-document's substitutions), read the same way.
#[derive(Debug, Default)]
pub(crate) struct Script {
    pub(crate) parts: Vec<Part>,
    pub(crate) inner: Vec<Script>,
    /// How a script inside another was opened: a bare `(` whose commands just run where they are read (a subshell),
    /// which [`script_class`] judges in place; anything else stands for a value or a side channel it keeps asking about.
    pub(crate) nest: Nest,
}

/// What a [`Script::inner`] script is inside the one that holds it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Nest {
    /// The script [`commands`] was given.
    #[default]
    Top,
    /// A subshell's `( .. )`.
    Group,
    /// A substitution's commands (`$( .. )`, `${ .. }`, a backquote, a process substitution, a PowerShell value or an
    /// expansion in a here-document's lines): they run for what they print, where they are is not where they run.
    Other,
}

/// How [`commands`] reads a script inside the one it was given: how deep in scripts inside scripts it is, and where it
/// notes that one went deeper than [`MAX_DEPTH`], so the caller can tell that cause apart ([`Unread`]).
#[derive(Clone, Copy)]
pub(crate) struct Follow<'a> {
    pub(crate) depth: usize,
    pub(crate) too_deep: &'a std::cell::Cell<bool>,
}

impl Follow<'_> {
    pub(crate) fn deeper(self) -> Self {
        Follow {
            depth: self.depth + 1,
            ..self
        }
    }
}

/// The words of a script's commands as [`shell_parts`] reads them.
pub(crate) struct Lex<'a> {
    pub(crate) parts: Vec<Part>,
    pub(crate) word: Option<Word>,
    pub(crate) target: Option<Target>,
    pub(crate) shell: Shell,
    /// Here-documents opened on the line being read: their lines follow it ([`here_bodies`]).
    pub(crate) docs: Vec<HereDoc>,
    /// Read for the delete check ([`commands`]), at this depth of nesting: what [`shell_parts`] stops at is followed.
    pub(crate) follow: Option<Follow<'a>>,
    /// The scripts inside this one's commands (follow mode).
    pub(crate) inner: Vec<Script>,
}

impl Lex<'_> {
    pub(crate) fn word(&mut self) -> &mut Word {
        self.word.get_or_insert_with(Word::default)
    }
    /// Follow mode: read `c`, a script inside this one taken out of its text (a backquoted command, a `${..}`), into
    /// `inner`.
    pub(crate) fn follow_into(&mut self, c: &[char]) -> Option<()> {
        let deeper = self.follow?.deeper();
        let mut s = read_script(c, self.shell, Some(deeper))?;
        s.nest = Nest::Other;
        self.inner.push(s);
        Some(())
    }
    /// Follow mode: the group opened just before `c[i]` (a subshell's `(`, `$(`, `<(`, PowerShell's `{`, `@(`), read as
    /// a script of its own up to the `close` that ends it, into `inner`. Returns the index of that `close`.
    pub(crate) fn follow_group(
        &mut self,
        c: &[char],
        i: usize,
        close: char,
        nest: Nest,
    ) -> Option<usize> {
        let deeper = self.follow?.deeper();
        let (mut s, end) = read_from(c, i, self.shell, Some(deeper), Some(close))?;
        s.nest = nest;
        self.inner.push(s);
        Some(end)
    }
    /// Follow mode: a `$` at `c[i - 1]`. A command substitution `$(..)` and (POSIX) a `${..}`, whose value can come from
    /// one, are followed and leave the word's value unknown; `$".."`, and `$'..'` where it is no ANSI-C quoting (inside
    /// double quotes, in PowerShell; [`ansi_c`] reads it everywhere else), are read as their quotes; anything else is
    /// [`dollar`]'s (`null` as there). Returns where reading goes on.
    pub(crate) fn follow_dollar(&mut self, c: &[char], i: usize, null: bool) -> Option<usize> {
        let close = match c.get(i) {
            Some('(') => self.follow_group(c, i + 1, ')', Nest::Other)?,
            Some('{') if self.shell == Shell::Posix => {
                let close = i + c[i..].iter().position(|&x| x == '}')?;
                self.follow_into(&c[i + 1..close])?;
                close
            }
            Some('\'' | '"') => return Some(i),
            _ => return dollar(c, i, self.word(), null),
        };
        self.word().expands();
        Some(close + 1)
    }
    /// Follow mode: the substitutions in text the shell expands but does not split into commands (an unquoted
    /// here-document's lines, PowerShell's `@" "@`): each `$(..)`, backquoted command and (POSIX) `${..}` is followed.
    pub(crate) fn follow_expansions(&mut self, c: &[char]) -> Option<()> {
        let ps = self.shell == Shell::PowerShell;
        let mut i = 0;
        while let Some(&x) = c.get(i) {
            i += 1;
            match x {
                '\\' if !ps => i += 1,
                '`' if ps => i += 1,
                '`' => {
                    let end = backquote_end(c, i - 1)?;
                    self.follow_into(&unbackquote(&c[i..end]))?;
                    i = end + 1;
                }
                '$' if c.get(i) == Some(&'(') => {
                    i = self.follow_group(c, i + 1, ')', Nest::Other)? + 1
                }
                '$' if !ps && c.get(i) == Some(&'{') => {
                    let close = i + c[i..].iter().position(|&y| y == '}')?;
                    self.follow_into(&c[i + 1..close])?;
                    i = close + 1;
                }
                _ => {}
            }
        }
        Some(())
    }
    /// Skip the here-documents opened on the line that ended just before `c[i]` ([`here_bodies`]; PowerShell has none).
    /// In follow mode each one's lines become the input of the command that opened it, and an unquoted one's
    /// substitutions are followed.
    pub(crate) fn here_bodies(&mut self, c: &[char], i: usize) -> Option<usize> {
        let docs = std::mem::take(&mut self.docs);
        let (next, bodies) = here_bodies(c, i, docs, self.follow.is_some())?;
        for (d, body) in bodies {
            if !d.quoted {
                self.follow_expansions(&body)?;
            }
            let input = &mut self.parts.get_mut(d.part)?.input;
            input.get_or_insert_with(String::new).extend(body);
        }
        Some(next)
    }
    /// End the word being read: a redirection's target is checked (the terminal and a file read are dropped, a file
    /// written joins the command's writes), any other word joins the current command. `None`: a target not known here.
    pub(crate) fn end_word(&mut self) -> Option<()> {
        let Some(w) = self.word.take() else {
            return Some(());
        };
        let sink = match self.shell {
            Shell::Posix => matches!(w.text.as_str(), "/dev/null" | "/dev/stdout" | "/dev/stderr"),
            // PowerShell has no `/dev/null` (on Windows `> /dev/null` writes `\dev\null`); its sink is `$null`, a
            // variable (unknown anywhere else) read here as itself ([`dollar`]).
            Shell::PowerShell => !w.quoted && w.text.eq_ignore_ascii_case("$null"),
        };
        match self.target.take() {
            Some(Target::Out | Target::Dup) if sink && self.shell == Shell::PowerShell => Some(()),
            // Follow mode: a here-string is the command's input; where any other redirection points does not matter.
            Some(Target::Here) => {
                let part = self.parts.last_mut()?;
                part.here_string = true;
                part.input_unknown = w.dynamic;
                part.input = Some(w.text);
                Some(())
            }
            // Follow mode: a file read (`< f`) is kept, for the credential check ([`command_reads_secret`]), and a
            // file written is kept, for the write check ([`script_class`]).
            Some(Target::In) if self.follow.is_some() => {
                self.parts.last_mut()?.reads.push(w);
                Some(())
            }
            Some(Target::Out) if self.follow.is_some() && sink => Some(()),
            Some(Target::Out) if self.follow.is_some() => {
                self.parts.last_mut()?.writes.push(w);
                Some(())
            }
            Some(_) if self.follow.is_some() => Some(()),
            Some(_) if w.dynamic => None,
            Some(Target::In) => {
                self.parts.last_mut()?.reads.push(w);
                Some(())
            }
            Some(Target::Out) if sink => Some(()),
            Some(Target::Out) => {
                self.parts.last_mut()?.writes.push(w);
                Some(())
            }
            Some(Target::Dup) => {
                (sink || w.text == "-" || w.text.bytes().all(|b| b.is_ascii_digit())).then_some(())
            }
            None => {
                self.parts.last_mut()?.words.push(w);
                Some(())
            }
        }
    }
    pub(crate) fn end_part(&mut self) -> Option<()> {
        self.end_word()?;
        if self.target.is_some() {
            return None;
        }
        self.parts.push(Part::default());
        Some(())
    }
}

/// The commands of a shell script, split at `;`, `&&`, `||`, `|`, `|&` and new lines, each as its words, with redirections
/// to the terminal (`2>&1`, `>&2`, `/dev/null`, PowerShell's `$null`) and from files (`< in.txt`) taken out and the files
/// its redirections write kept apart ([`Part`]). A here-document's lines (`<<'EOF'` to `EOF`) are the command's input and
/// are skipped, never read as commands ([`here_bodies`]). `None` when the script does anything this cannot follow: a
/// command or process substitution, a subshell, a here-string, a background `&`, a redirection to a target not known here,
/// an unclosed quote or here-document. PowerShell is read by its own rules ([`Shell`]): `''` and `""` are quotes inside
/// quotes, `\` escapes nothing, and a script block, splat, here-string, array, call operator, escape, typographic quote or
/// dash, `<` and `--%` are not followed.
pub(crate) fn shell_parts(cmd: &str, shell: Shell) -> Option<Vec<Part>> {
    let c: Vec<char> = cmd.chars().collect();
    read_script(&c, shell, None).map(|s| s.parts)
}

/// Deepest nesting the delete check reads (a substitution in a substitution, `sh -c` in `sh -c`); a script nested
/// deeper stops in every mode ([`destroys`]).
pub(crate) const MAX_DEPTH: usize = 16;

/// Every command the shell would run for `cmd`, for the delete check ([`destroys`]): [`shell_parts`]'s reading, but what
/// that stops at is followed. A command or process substitution, a subshell, a group, a PowerShell script block or
/// expression, a backquoted command and an unquoted here-document's substitutions are read as scripts of their own
/// ([`Script::inner`]); a background `&` ends a command as `;` does; ANSI-C quoting is decoded ([`ansi_c`]);
/// PowerShell's escapes, block comments and here-strings are read. A here-document's lines and a here-string are kept
/// as the input of the command they feed ([`Part::input`]), never read as commands, and where a redirection points is
/// not checked. `None` only when the script cannot be read: an unclosed quote, group or here-document, a `)` that closes
/// nothing (a `case` pattern), nesting deeper than [`MAX_DEPTH`], a typographic quote in PowerShell ([`read_commands`]
/// says which).
pub(crate) fn commands(cmd: &str, shell: Shell, depth: usize) -> Option<Script> {
    read_commands(cmd, shell, depth).ok()
}

/// Why [`commands`] could not read a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unread {
    /// Nesting deeper than [`MAX_DEPTH`]: what runs down there is not known at all ([`Judge::script`] stops).
    TooDeep,
    /// Anything else (an unclosed quote, a `case` pattern's `)`): judged by its words ([`unread_destroys`]).
    Other,
}

/// [`commands`], and when it cannot read the script, why.
pub(crate) fn read_commands(cmd: &str, shell: Shell, depth: usize) -> Result<Script, Unread> {
    let c: Vec<char> = cmd.chars().collect();
    let too_deep = std::cell::Cell::new(false);
    let follow = Follow {
        depth,
        too_deep: &too_deep,
    };
    // Reading stops at the first thing it cannot follow, so a script nested too deep was stopped by that.
    read_script(&c, shell, Some(follow)).ok_or_else(|| {
        if too_deep.get() {
            Unread::TooDeep
        } else {
            Unread::Other
        }
    })
}

/// The lexer behind [`shell_parts`] (`follow` is `None`) and [`commands`] (`follow` is the depth of nesting).
pub(crate) fn read_script(c: &[char], shell: Shell, follow: Option<Follow<'_>>) -> Option<Script> {
    read_from(c, 0, shell, follow, None).map(|(s, _)| s)
}

/// [`read_script`] from `c[start]` to the end, or (follow mode, [`Lex::follow_group`]) to the `close` that ends the group
/// being read: the script, and the index where it ended (that `close`).
pub(crate) fn read_from(
    c: &[char],
    start: usize,
    shell: Shell,
    follow: Option<Follow<'_>>,
    close: Option<char>,
) -> Option<(Script, usize)> {
    let ps = shell == Shell::PowerShell;
    // PowerShell reads these as quotes and dashes too, inside a quoted string as well: a check that did not would see a
    // different script.
    const TYPOGRAPHIC: [char; 10] = [
        '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}', '\u{201c}', '\u{201d}', '\u{201e}',
        '\u{2013}', '\u{2014}', '\u{2015}',
    ];
    if ps && start == 0 && c.iter().any(|x| TYPOGRAPHIC.contains(x)) {
        return None;
    }
    if let Some(f) = follow.filter(|f| f.depth > MAX_DEPTH) {
        f.too_deep.set(true);
        return None;
    }
    let fol = follow.is_some();
    let mut lx = Lex {
        parts: vec![Part::default()],
        word: None,
        target: None,
        shell,
        docs: vec![],
        follow,
        inner: vec![],
    };
    let at = |i: usize| c.get(i).copied();
    let mut i = start;
    let mut closed = None;
    while let Some(ch) = at(i) {
        i += 1;
        match ch {
            // Follow mode: the bracket that closes the group being read ends it.
            ')' | '}' if fol && close == Some(ch) => {
                closed = Some(i - 1);
                break;
            }
            ' ' | '\t' | '\r' => lx.end_word()?,
            ';' => lx.end_part()?,
            '\n' => {
                lx.end_part()?;
                i = lx.here_bodies(c, i)?;
            }
            '|' => {
                lx.end_part()?;
                if at(i) == Some('|') {
                    i += 1;
                } else {
                    // A pipe: the next command reads this one's output.
                    lx.parts.last_mut()?.piped = true;
                    if at(i) == Some('&') {
                        i += 1;
                    }
                }
            }
            '&' if at(i) == Some('&') => {
                lx.end_part()?;
                i += 1;
            }
            // `&>` and `&>>`: both streams to the target.
            '&' if !ps && at(i) == Some('>') => {
                lx.end_word()?;
                i += if at(i + 1) == Some('>') { 2 } else { 1 };
                lx.target.is_none().then_some(())?;
                lx.target = Some(Target::Out);
            }
            // Follow mode: a background `&` ends a command as `;` does. PowerShell's call operator `&` starts one, and is
            // kept as its first word ([`command_start`]).
            '&' if fol => {
                if !ps {
                    lx.parts.last_mut()?.background = true;
                }
                lx.end_part()?;
                if ps {
                    lx.word().text.push('&');
                    lx.end_word()?;
                }
            }
            // Follow mode: PowerShell's block comment, `<#` to `#>`: the surface text is a different script than the
            // one read (the delete check still follows it), so the word it stands on asks as an escape does.
            '<' if ps && fol && at(i) == Some('#') => {
                lx.end_word()?;
                lx.word().escaped = true;
                i = 1 + (i + 2..c.len()).find(|&k| c[k] == '>' && c[k - 1] == '#')?;
            }
            // PowerShell reserves `<`, and `<#` opens a block comment.
            '<' if ps => return None,
            '>' | '<' => {
                // A descriptor number written right before (`2>`, PowerShell's `*>` for all streams) belongs to the
                // operator; any other word ends here.
                match &lx.word {
                    Some(w)
                        if !w.quoted
                            && !w.dynamic
                            && (w.text.bytes().all(|b| b.is_ascii_digit())
                                || (ps && w.text == "*")) =>
                    {
                        lx.word = None
                    }
                    _ => lx.end_word()?,
                }
                lx.target.is_none().then_some(())?;
                let next = at(i);
                // A here-document (PowerShell has none: its `<` returned above). Follow mode: a here-string's word is the
                // command's input.
                if (ch, next) == ('<', Some('<')) {
                    if fol && at(i + 1) == Some('<') {
                        lx.target = Some(Target::Here);
                        i += 2;
                        continue;
                    }
                    let part = lx.parts.len() - 1;
                    i = here_doc(c, i + 1, &mut lx.docs, part)?;
                    continue;
                }
                // Follow mode: a process substitution runs its commands and stands for a file not known here.
                if fol && next == Some('(') {
                    i = lx.follow_group(c, i + 1, ')', Nest::Other)? + 1;
                    lx.word().expands();
                    continue;
                }
                lx.target = Some(match (ch, next) {
                    ('>', Some('&')) | ('<', Some('&')) => {
                        i += 1;
                        Target::Dup
                    }
                    ('>', Some('>' | '|')) => {
                        i += 1;
                        Target::Out
                    }
                    ('>', _) => Target::Out,
                    ('<', Some('>')) if fol => {
                        i += 1;
                        Target::Out
                    }
                    // A read-write open, a process substitution.
                    ('<', Some('>' | '(')) => return None,
                    _ => Target::In,
                });
                if next == Some('(') {
                    return None;
                }
            }
            // Follow mode: a subshell (or a function's `()`) runs its commands and ends the command it is in; PowerShell's
            // `(..)` and script block `{..}` are values whose commands run.
            '(' | '{' if fol && (ch == '(' || ps) => {
                if !ps {
                    lx.end_word()?;
                }
                i = lx.follow_group(
                    c,
                    i,
                    if ch == '(' { ')' } else { '}' },
                    if ps { Nest::Other } else { Nest::Group },
                )? + 1;
                if ps {
                    lx.word().expands();
                } else {
                    lx.end_part()?;
                }
            }
            ')' if fol => return None,
            '}' if fol && ps => return None,
            // Follow mode: a backquoted command (POSIX), PowerShell's escape character.
            '`' if fol && !ps => {
                let end = backquote_end(c, i - 1)?;
                lx.follow_into(&unbackquote(&c[i..end]))?;
                lx.word().expands();
                i = end + 1;
            }
            '`' if fol => i = ps_escape(c, i, lx.word())?,
            // Follow mode: PowerShell's `@(..)` and `@{..}` are values whose commands run; `@'` and `@"` on a line of
            // their own open a here-string (an expandable one's `$(..)` runs); any other `@` is a splat.
            '@' if ps && fol => match at(i) {
                Some(open @ ('(' | '{')) => {
                    i = lx.follow_group(
                        c,
                        i + 1,
                        if open == '(' { ')' } else { '}' },
                        Nest::Other,
                    )? + 1;
                    lx.word().expands();
                }
                Some(q @ ('\'' | '"')) if at(i + 1) == Some('\n') || at(i + 1) == Some('\r') => {
                    let start = i + 1;
                    let end = (start..c.len().saturating_sub(1))
                        .find(|&k| c[k] == q && c[k + 1] == '@' && c[k - 1] == '\n')?;
                    let body = &c[start..end];
                    if q == '"' {
                        lx.follow_expansions(body)?;
                    }
                    let w = lx.word();
                    w.quoted = true;
                    w.text.extend(body);
                    i = end + 2;
                }
                _ => {
                    lx.word().text.push('@');
                    lx.word().expands();
                }
            },
            // Follow mode, PowerShell: `$x=rm y` assigns what the command after `=` prints.
            '=' if ps && fol && lx.word.as_ref().is_some_and(|w| w.dynamic) => {
                lx.end_word()?;
                lx.word().text.push('=');
                lx.end_word()?;
            }
            '(' | ')' | '`' | '&' => return None,
            // A script block, a splat or here-string.
            '{' | '}' | '@' if ps => return None,
            // An array: its items are not followed, so the word's value is unknown here.
            ',' if ps => {
                let w = lx.word();
                w.text.push(',');
                w.dynamic = true;
            }
            '#' if lx.word.is_none() => {
                while at(i).is_some_and(|x| x != '\n') {
                    i += 1;
                }
            }
            '\'' => {
                let w = lx.word();
                w.quoted = true;
                loop {
                    match at(i) {
                        None => return None,
                        // PowerShell: `''` is one quote inside the string.
                        Some('\'') if ps && at(i + 1) == Some('\'') => {
                            w.text.push('\'');
                            i += 1;
                        }
                        Some('\'') => break,
                        Some(x) => w.text.push(x),
                    }
                    i += 1;
                }
                i += 1;
            }
            '"' if ps => {
                lx.word().quoted = true;
                loop {
                    let x = at(i)?;
                    i += 1;
                    match x {
                        // `""` is one quote inside the string; `\` is a plain character.
                        '"' if at(i) == Some('"') => {
                            lx.word().text.push('"');
                            i += 1;
                        }
                        '"' => break,
                        '`' if fol => i = ps_escape(c, i, lx.word())?,
                        '`' => return None,
                        '$' if fol => i = lx.follow_dollar(c, i, false)?,
                        '$' => i = dollar(c, i, lx.word(), false)?,
                        x => lx.word().text.push(x),
                    }
                }
            }
            '"' => {
                lx.word().quoted = true;
                loop {
                    let x = at(i)?;
                    i += 1;
                    match x {
                        '"' => break,
                        '`' if fol => {
                            let end = backquote_end(c, i - 1)?;
                            lx.follow_into(&unbackquote(&c[i..end]))?;
                            lx.word().expands();
                            i = end + 1;
                        }
                        '`' => return None,
                        '$' if fol => i = lx.follow_dollar(c, i, false)?,
                        '$' => i = dollar(c, i, lx.word(), false)?,
                        '\\' if matches!(at(i), Some('$' | '`' | '"' | '\\')) => {
                            lx.word().text.push(c[i]);
                            i += 1;
                        }
                        '\\' if at(i) == Some('\n') => i += 1,
                        x => lx.word().text.push(x),
                    }
                }
            }
            '\\' if !ps => match at(i)? {
                '\n' => i += 1,
                x => {
                    let w = lx.word();
                    w.quoted = true;
                    w.text.push(x);
                    i += 1;
                }
            },
            // Follow mode, POSIX: ANSI-C quoting (`$'..'`), decoded as the shell decodes it ([`ansi_c`]); a string it is not
            // sure of leaves the word's value unknown from where the string starts.
            '$' if fol && !ps && at(i) == Some('\'') => {
                let (text, sure, next) = ansi_c(c, i + 1)?;
                let w = lx.word();
                if !sure {
                    w.expands();
                }
                w.quoted = true;
                w.text.push_str(&text);
                i = next;
            }
            '$' if fol => i = lx.follow_dollar(c, i, ps)?,
            '$' => i = dollar(c, i, lx.word(), ps)?,
            x => lx.word().text.push(x),
        }
    }
    // A group that never closed.
    if close.is_some() && closed.is_none() {
        return None;
    }
    lx.end_part()?;
    // A here-document whose lines never came.
    if !lx.docs.is_empty() {
        return None;
    }
    // PowerShell's `--%` passes the rest of the line on unparsed (the delete check judges the command it belongs to).
    if ps
        && !fol
        && lx
            .parts
            .iter()
            .flat_map(|p| &p.words)
            .any(|w| !w.quoted && w.text == "--%")
    {
        return None;
    }
    let script = Script {
        parts: lx.parts,
        inner: lx.inner,
        nest: Nest::Top,
    };
    Some((script, closed.unwrap_or(c.len())))
}

/// Read a here-document's delimiter at `c[i..]` (just after `<<`) into `docs`, returning where reading goes on. `<<-`
/// strips leading tabs from its lines; any quoting in the delimiter (`'EOF'`, `"EOF"`, `\EOF`) keeps its lines as written.
/// `part` is the command it feeds. `None` for a here-string (`<<<`), an empty delimiter, or one with `$` or a backquote in
/// it.
pub(crate) fn here_doc(
    c: &[char],
    mut i: usize,
    docs: &mut Vec<HereDoc>,
    part: usize,
) -> Option<usize> {
    let strip = match c.get(i) {
        Some('<') => return None,
        Some('-') => {
            i += 1;
            true
        }
        _ => false,
    };
    while matches!(c.get(i), Some(' ' | '\t')) {
        i += 1;
    }
    let (mut delim, mut quoted) = (String::new(), false);
    while let Some(&x) = c.get(i) {
        match x {
            ' ' | '\t' | '\n' | ';' | '&' | '|' | '<' | '>' | '(' | ')' => break,
            '\'' | '"' => {
                quoted = true;
                let end = i + 1 + c[i + 1..].iter().position(|&y| y == x)?;
                delim.extend(&c[i + 1..end]);
                i = end + 1;
            }
            '\\' => {
                quoted = true;
                delim.push(*c.get(i + 1)?);
                i += 2;
            }
            x => {
                delim.push(x);
                i += 1;
            }
        }
    }
    if delim.is_empty() || delim.contains(['$', '`', '\n']) {
        return None;
    }
    docs.push(HereDoc {
        delim,
        strip,
        quoted,
        part,
    });
    Some(i)
}

/// Here-documents with their lines, as written ([`here_bodies`] with `follow`).
pub(crate) type Bodies = Vec<(HereDoc, Vec<char>)>;

/// Skip the lines of the here-documents `docs`, opened on the line that ended just before `c[i]`, in order, returning where
/// the next command starts. Each ends at a line equal to its delimiter (after leading tabs, for `<<-`), as the shell ends
/// it. The shell expands the lines of one whose delimiter was not quoted, so one with a command substitution (`$(`, a
/// backquote) or a `${` expansion in them is not followed; nor is one the input ends inside. With `follow` (the delete
/// check, [`Lex::here_bodies`]) each one's lines are returned with it, and substitutions in them are left to the caller.
pub(crate) fn here_bodies(
    c: &[char],
    mut i: usize,
    docs: Vec<HereDoc>,
    follow: bool,
) -> Option<(usize, Bodies)> {
    let mut bodies = vec![];
    for d in docs {
        let start = i;
        loop {
            let end = c[i..].iter().position(|&x| x == '\n').map(|n| i + n);
            let line: String = c[i..end.unwrap_or(c.len())].iter().collect();
            let next = end.map_or(c.len(), |e| e + 1);
            let text = if d.strip {
                line.trim_start_matches('\t')
            } else {
                line.as_str()
            };
            if text == d.delim {
                if follow {
                    bodies.push((d, c[start..i].to_vec()));
                }
                i = next;
                break;
            }
            if !follow
                && !d.quoted
                && (line.contains('`') || line.contains("$(") || line.contains("${"))
            {
                return None;
            }
            end?;
            i = next;
        }
    }
    Some((i, bodies))
}

/// Read a `$` expansion at `c[i..]` (just after the `$`) into `w`, returning where reading goes on. A parameter (`$HOME`,
/// `${X}`, `$?`) makes the word's value unknown; a lone `$` is itself. `None` for a command substitution or arithmetic
/// (`$(`), and for `$'...'` and `$"..."` quoting. With `null` (PowerShell, outside quotes), `$null` also keeps its text, so
/// a redirection to it is known as the sink ([`Lex::end_word`]); as an argument it stays unknown.
pub(crate) fn dollar(c: &[char], i: usize, w: &mut Word, null: bool) -> Option<usize> {
    match c.get(i).copied() {
        Some('(' | '\'' | '"') => None,
        Some('{') => {
            let end = i + c[i..].iter().position(|&x| x == '}')?;
            let inner: String = c[i..end].iter().collect();
            if inner.contains('`') || inner.contains("$(") {
                return None;
            }
            w.expands();
            Some(end + 1)
        }
        Some(x) if x.is_ascii_alphabetic() || x == '_' => {
            let n = c[i..]
                .iter()
                .take_while(|x| x.is_ascii_alphanumeric() || **x == '_')
                .count();
            let name: String = c[i..i + n].iter().collect();
            if null && name.eq_ignore_ascii_case("null") {
                w.text.push_str("$null");
            }
            w.expands();
            Some(i + n)
        }
        Some(x) if x.is_ascii_digit() || "?#@*$!-".contains(x) => {
            w.expands();
            Some(i + 1)
        }
        _ => {
            w.text.push('$');
            Some(i)
        }
    }
}

/// An ANSI-C quoted string (`$'..'`) at `c[i..]`, just after its opening quote, as bash, zsh and ksh decode it before the
/// word is used (N5, ticket 48: `$'\x72m'` runs `rm`): `\xHH` (one or two hex digits), `\NNN` (one to three octal digits),
/// `\uHHHH` and `\UHHHHHHHH` (a code point), `\cX` (a control character), `\a`, `\b`, `\e`, `\E`, `\f`, `\n`, `\r`, `\t`,
/// `\v`, `\\`, `\'`, `\"` and `\?`; any other `\` stays, with the character after it. Returns the text, whether it is
/// surely what the shell makes of it, and the index after the closing quote; `None` when the string never closes. Not
/// sure: a NUL (bash ends the string there and other shells do not; the text stops there), bytes that are not UTF-8 and a
/// code point that is no character (each replaced by U+FFFD).
pub(crate) fn ansi_c(c: &[char], i: usize) -> Option<(String, bool, usize)> {
    escape_run(c, i, Some('\''), false)
}

/// [`ansi_c`]'s decoding of `c[i..]` up to `end` (`None`: the end of `c`, where a lone `\` stays), the way `printf` and
/// `echo -e` decode what they print; with `zero`, an octal escape is `\0` and up to three digits (`echo -e` and `printf
/// %b`), not three digits from the first.
pub(crate) fn escape_run(
    c: &[char],
    mut i: usize,
    end: Option<char>,
    zero: bool,
) -> Option<(String, bool, usize)> {
    let mut out: Vec<u8> = vec![];
    let mut sure = true;
    let put = |out: &mut Vec<u8>, ch: char| {
        out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
    };
    // Up to `max` digits in `radix` at `c[*at..]`: their value, and how many there were.
    let digits = |at: &mut usize, radix: u32, max: usize| {
        let (mut v, mut n) = (0u32, 0);
        while let Some(d) = c
            .get(*at)
            .and_then(|d| d.to_digit(radix))
            .filter(|_| n < max)
        {
            v = v * radix + d;
            *at += 1;
            n += 1;
        }
        (v, n)
    };
    loop {
        let Some(&x) = c.get(i) else {
            end.is_none().then_some(())?;
            break;
        };
        i += 1;
        match x {
            x if Some(x) == end => break,
            '\\' => {}
            x => {
                put(&mut out, x);
                continue;
            }
        }
        let Some(&e) = c.get(i) else {
            end.is_none().then_some(())?;
            out.push(b'\\');
            break;
        };
        i += 1;
        match e {
            'a' => out.push(0x07),
            'b' => out.push(0x08),
            'e' | 'E' => out.push(0x1b),
            'f' => out.push(0x0c),
            'n' => out.push(b'\n'),
            'r' => out.push(b'\r'),
            't' => out.push(b'\t'),
            'v' => out.push(0x0b),
            '\\' | '\'' | '"' | '?' => put(&mut out, e),
            '0'..='7' => {
                i -= usize::from(!(zero && e == '0'));
                let (v, _) = digits(&mut i, 8, 3);
                out.push((v & 0xff) as u8);
            }
            'x' => match digits(&mut i, 16, 2) {
                (_, 0) => out.extend_from_slice(b"\\x"),
                (v, _) => out.push(v as u8),
            },
            'u' | 'U' => match digits(&mut i, 16, if e == 'u' { 4 } else { 8 }) {
                (_, 0) => {
                    out.push(b'\\');
                    put(&mut out, e);
                }
                (v, _) => {
                    let ch = char::from_u32(v);
                    sure &= ch.is_some();
                    put(&mut out, ch.unwrap_or(char::REPLACEMENT_CHARACTER));
                }
            },
            'c' if c.get(i).is_some_and(|&k| k != '\'') => {
                let k = c[i];
                i += 1;
                if k == '\\' && c.get(i) == Some(&'\\') {
                    i += 1;
                }
                out.push(match k {
                    '?' => 0x7f,
                    k => (u32::from(k.to_ascii_uppercase()) & 0x1f) as u8,
                });
            }
            e => {
                out.push(b'\\');
                put(&mut out, e);
            }
        }
    }
    if let Some(nul) = out.iter().position(|&b| b == 0) {
        out.truncate(nul);
        sure = false;
    }
    let text = String::from_utf8(out).unwrap_or_else(|e| {
        sure = false;
        String::from_utf8_lossy(e.as_bytes()).into_owned()
    });
    Some((text, sure, i))
}

/// `text` as `printf` and `echo -e` decode it ([`escape_run`]), and whether that is surely what they print.
pub(crate) fn decode_escapes(text: &str, zero: bool) -> (String, bool) {
    let c: Vec<char> = text.chars().collect();
    escape_run(&c, 0, None, zero).map_or((text.to_string(), false), |(t, sure, _)| (t, sure))
}

/// `cmd` with each ANSI-C quoted string in it (`$'..'`) replaced by its text ([`ansi_c`]), for a script judged by its
/// words ([`unread_destroys`]).
pub(crate) fn decode_ansi_c(cmd: &str) -> String {
    let c: Vec<char> = cmd.chars().collect();
    let mut out = String::with_capacity(cmd.len());
    let mut i = 0;
    while let Some(&x) = c.get(i) {
        if x == '$' && c.get(i + 1) == Some(&'\'') {
            if let Some((text, _, next)) = ansi_c(&c, i + 2) {
                out.push_str(&text);
                i = next;
                continue;
            }
        }
        out.push(x);
        i += 1;
    }
    out
}

/// The index of the backquote that closes the backquoted command opened at `c[open]` (POSIX), past `\` escapes.
pub(crate) fn backquote_end(c: &[char], open: usize) -> Option<usize> {
    let mut i = open + 1;
    loop {
        match c.get(i)? {
            '\\' => i += 2,
            '`' => return Some(i),
            _ => i += 1,
        }
    }
}

/// A backquoted command's text as the shell runs it: `\\`, `` \` `` and `\$` stand for the character after them.
pub(crate) fn unbackquote(c: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(c.len());
    let mut i = 0;
    while let Some(&x) = c.get(i) {
        match (x, c.get(i + 1)) {
            ('\\', Some(&y @ ('\\' | '`' | '$'))) => {
                out.push(y);
                i += 2;
            }
            _ => {
                out.push(x);
                i += 1;
            }
        }
    }
    out
}

/// PowerShell's escape character at `c[i - 1]`: the character after it is taken as written into `w` (a new line after it
/// continues the line). Returns where reading goes on.
pub(crate) fn ps_escape(c: &[char], i: usize, w: &mut Word) -> Option<usize> {
    match c.get(i)? {
        '\n' => Some(i + 1),
        '\r' if c.get(i + 1) == Some(&'\n') => Some(i + 2),
        &x => {
            w.quoted = true;
            w.escaped = true;
            w.text.push(x);
            Some(i + 1)
        }
    }
}

/// The name a command is looked up by: as written for a POSIX shell; for PowerShell, which looks names up in any case,
/// lower case and without `.exe`.
pub(crate) fn command_name(w: &Word, shell: Shell) -> String {
    match shell {
        Shell::Posix => w.text.clone(),
        Shell::PowerShell => {
            let n = w.text.to_ascii_lowercase();
            n.strip_suffix(".exe").map(String::from).unwrap_or(n)
        }
    }
}
