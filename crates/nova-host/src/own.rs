//! What the person makes of Nova: its role, and what they always want of it. Both are theirs alone. They stand behind what
//! Nova is told by itself and never in its place, and no word there gives a right: what needs a press asks for it in the
//! engine, whatever an agent was told.

use crate::{
    Host, foreign, memory,
    tools::{did, refuse},
};
use nova_model::{Memory, MemoryId, Ms, NoCode, ROLE, ROLE_LETTERS, ThingId, WANTS, WANTS_LETTERS, What, tools::Own};
use nova_store::{Result, Write};

/// Under this name the store keeps what Nova's agent was last told of it.
const TOLD: &str = "own";
const CHANGED: &str =
    "The person changed who you are for them. From now on this holds, in place of what you were told of it before:";

/// As the person writes it. Without words it is gone.
pub fn write(w: &mut Write, id: MemoryId, text: &str, at: Option<Ms>) -> Result<()> {
    let (text, most) = if id == ROLE {
        (text.split_whitespace().collect::<Vec<_>>().join(" "), ROLE_LETTERS)
    } else {
        (text.trim().replace("\r\n", "\n"), WANTS_LETTERS)
    };
    if text.chars().count() > most {
        return refuse(NoCode::Invalid, format!("At most {most} letters, please: Nova reads them with every answer."));
    }
    if memory::secret(&text) {
        return refuse(
            NoCode::Forbidden,
            "This looks like it holds a key or a password. Nova never keeps those there.",
        );
    }
    match w.memory(id)? {
        None if text.is_empty() => Ok(()),
        Some(_) if text.is_empty() => w.delete_memory_at(id, at),
        Some(it) => w.put_memory_at(Memory { text, ..it }, at),
        None => w.put_memory_at(Memory::new(id, text, None, None, at.unwrap_or(w.now)), at),
    }
}

fn says(w: &Write) -> Result<String> {
    let mut all = String::new();
    if let Some(it) = w.memory(ROLE)? {
        all += &format!("Your role for this person, in their words: {}", it.text);
    }
    if let Some(it) = w.memory(WANTS)? {
        let gap = if all.is_empty() { "" } else { "\n\n" };
        all += &format!(
            "{gap}What this person always wants of you, in their words. It says how you work, comes after all that you were told \
             above, and gives you no right to what only their press gives:\n{}",
            it.text
        );
    }
    Ok(all)
}

/// Behind all else that Nova is told when its agent begins.
pub fn begins(w: &mut Write, nova: ThingId) -> Result<String> {
    let all = says(w)?;
    w.keep(TOLD, nova.0, Some(&all))?;
    Ok(if all.is_empty() { all } else { format!("\n\n{all}") })
}

/// With a message, when it is another one than its agent knows.
pub fn changed(w: &mut Write, nova: ThingId) -> Result<String> {
    let all = says(w)?;
    if w.kept::<String>(TOLD, nova.0)?.unwrap_or_default() == all {
        return Ok(String::new());
    }
    w.keep(TOLD, nova.0, Some(&all))?;
    Ok(format!("\n\n{CHANGED}\n{}", if all.is_empty() { "No role, and nothing that they always want." } else { &all }))
}

impl Host {
    /// The person said it to Nova. After something from outside was in the talk, only what they said in these words.
    pub fn tells_own(&self, w: &mut Write, thing: ThingId, own: Own, words: &str) -> Result<String> {
        let me = self.me(w, thing)?;
        if !me.nova {
            return refuse(NoCode::Forbidden, "Only Nova, the main agent, keeps its role and instructions.");
        }
        let id = if own == Own::Role { ROLE } else { WANTS };
        let old = w.memory(id)?.map(|it| it.text).unwrap_or_default();
        if foreign::first(w, thing)?.is_some() {
            let lines = |text: &str| {
                text.lines().map(|it| it.trim().to_owned()).filter(|it| !it.is_empty()).collect::<Vec<_>>()
            };
            let (before, after) = (lines(&old), lines(words));
            let stays = own == Own::Role && !after.is_empty() || before.iter().all(|it| after.contains(it));
            let mut theirs = stays;
            for line in after.iter().filter(|it| !before.contains(it)) {
                theirs &= foreign::holds(w, thing, line)?;
            }
            if !theirs {
                return refuse(
                    NoCode::Forbidden,
                    "This talk had something from outside in it, and the person did not just say this in these words. They can \
                     write it themselves, beside your talk.",
                );
            }
        }
        write(w, id, words, None)?;
        // Its agent said it, so it knows.
        let all = says(w)?;
        w.keep(TOLD, thing.0, Some(&all))?;
        did(
            w,
            &me,
            What::Remembered,
            None,
            if words.trim().is_empty() { "nothing of that any more" } else { words.trim() },
        )?;
        Ok("It holds from now on. The person sees it beside your talk and can change it there.".into())
    }
}
