//! Where an agent's program runs: in a small JavaScript engine of its own (QuickJS), on the thread that asks for it.
//!
//! A program must not be able to do more than its helpers: this engine has no network, no files and no timers, only
//! `act`, which reaches the one thing the program is for and refuses everything it does not know. So it cannot reach
//! Nova, the disk or anything else.
//!
//! The helpers wait by themselves, so `await` in front of them is welcome but not needed. The engine asks all the time
//! whether the program is over, so an endless loop ends too; memory is limited.

use rquickjs::context::EvalOptions;
use rquickjs::{CatchResultExt, CaughtError, Context, Ctx, Function, Promise, Runtime, Value as Js};
use serde_json::{Value, json};

const HELPERS: &str = r#"((names, act) => {
  for (const name of names.split(" ")) {
    globalThis[name] = (...args) => {
      const { ok, no } = JSON.parse(act(name, JSON.stringify(args)));
      if (no !== undefined) throw new Error(no);
      // `press("Send").catch(...)` is a habit. A step that has nothing to say takes it.
      return ok ?? Promise.resolve();
    };
  }
  const words = (v) => (typeof v === "string" ? v : v instanceof Error ? v.message : JSON.stringify(v) ?? String(v));
  globalThis.say = (...all) => void act("say", JSON.stringify([all.map(words).join(" ")]));
  globalThis.console = { log: say, info: say, warn: say, error: say };
})"#;

const MEMORY: usize = 64 << 20;
const STACK: usize = 1 << 20;
/// What a program may say in the end.
const MOST: usize = 20_000;

/// Why a helper did nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum No {
    /// The program is over, whatever it still does.
    Over,
    /// For the agent, in plain words.
    Why(String),
}

impl From<String> for No {
    fn from(why: String) -> Self {
        Self::Why(why)
    }
}

impl From<&str> for No {
    fn from(why: &str) -> Self {
        Self::Why(why.into())
    }
}

impl From<No> for String {
    fn from(no: No) -> Self {
        if let No::Why(why) = no { why } else { Self::new() }
    }
}

/// What a program did so far, and what it is at. One that does not go to its end leaves whoever wrote it with that
/// question.
#[derive(Default)]
pub struct Did {
    done: Vec<String>,
    doing: Option<String>,
}

impl Did {
    /// The helper `name` begins. What it types stays out of it: that can be long, and a secret.
    pub fn begins(&mut self, name: &str, args: &[Value]) {
        let told = if matches!(name, "choose" | "drag") { args } else { &args[..args.len().min(1)] };
        let words = told.iter().map(Value::to_string).collect::<Vec<_>>().join(", ");
        self.doing = Some(format!("{name}({words})"));
    }

    /// `done`: false when it did nothing.
    pub fn ends(&mut self, done: bool) {
        self.done.extend(self.doing.take().filter(|_| done));
    }

    pub fn words(&self) -> Option<String> {
        const FEW: usize = 12;
        let more = self.done.len().saturating_sub(FEW);
        let first = if more > 0 { format!("{more} steps, then ") } else { String::new() };
        let done =
            (!self.done.is_empty()).then(|| format!("Done before that: {first}{}.", self.done[more..].join(", ")));
        let doing = self.doing.as_ref().map(|it| format!("In the middle of {it}: look whether it was done."));
        let all: Vec<_> = done.into_iter().chain(doing).collect();
        (!all.is_empty()).then(|| all.join(" "))
    }
}

/// Runs a program to its end: its last words, or what went wrong. `names` are the helpers, with a space between them;
/// each call comes to `act`, and `say` does as well.
pub fn run(
    names: &str,
    over: impl Fn() -> bool + 'static,
    act: impl Fn(&str, &[Value]) -> Result<Value, No> + 'static,
    program: &str,
) -> Result<String, String> {
    let broken = |e: rquickjs::Error| format!("The program could not be run: {e}");
    let runtime = Runtime::new().map_err(broken)?;
    runtime.set_memory_limit(MEMORY);
    runtime.set_max_stack_size(STACK);
    runtime.set_interrupt_handler(Some(Box::new(over)));
    let context = Context::full(&runtime).map_err(broken)?;
    context.with(|ctx| {
        let act = Function::new(ctx.clone(), move |ctx: Ctx, name: String, args: String| -> rquickjs::Result<String> {
            let args: Vec<Value> = serde_json::from_str(&args).unwrap_or_default();
            match act(&name, &args) {
                Ok(value) => Ok(json!({ "ok": value }).to_string()),
                Err(No::Why(why)) => Ok(json!({ "no": why }).to_string()),
                // Catching this does not help: the engine stops at its next breath.
                Err(No::Over) => Err(ctx.throw(Js::new_null(ctx.clone()))),
            }
        })
        .map_err(broken)?;
        ctx.eval::<Function, _>(HELPERS).and_then(|set| set.call::<_, ()>((names, act))).map_err(broken)?;
        // On one line with the program's first, so that the lines in an error are the program's own.
        let mut options = EvalOptions::default();
        (options.strict, options.filename) = (true, Some("program".into()));
        let promise: Promise = ctx
            .eval_with_options(format!("(async () => {{{program}\n}})()"), options)
            .catch(&ctx)
            .map_err(|e| said(&e))?;
        let value = promise.finish::<Js>().catch(&ctx).map_err(|e| match e {
            CaughtError::Error(rquickjs::Error::WouldBlock) => {
                "The program waits for something that never comes.".into()
            }
            other => said(&other),
        })?;
        let text = if value.is_undefined() || value.is_null() {
            None
        } else if let Some(text) = value.as_string() {
            Some(text.to_string().map_err(broken)?)
        } else {
            ctx.json_stringify(&value).map_err(broken)?.map(|text| text.to_string().map_err(broken)).transpose()?
        };
        Ok(text.map_or_else(String::new, |words| cut(&words, MOST)))
    })
}

fn said(error: &CaughtError) -> String {
    match error {
        CaughtError::Exception(e) => {
            let message = e.message().unwrap_or_default();
            // Only places in the program itself help whoever wrote it.
            let line = e
                .stack()
                .unwrap_or_default()
                .lines()
                .find_map(|l| l.split("program:").nth(1)?.split([':', ')']).next()?.parse::<u32>().ok());
            line.map_or(message.clone(), |line| format!("{message} (line {line})"))
        }
        CaughtError::Value(value) => format!(
            "The program threw {}",
            value.as_string().and_then(|s| s.to_string().ok()).unwrap_or_else(|| "something".into())
        ),
        CaughtError::Error(e) => e.to_string(),
    }
}

pub fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}\n(cut here: {} letters in all)", &text[..at], text.chars().count()),
        None => text.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use super::*;

    #[test]
    fn a_program_reaches_its_helpers_and_nothing_else() {
        let calls = Rc::new(RefCell::new(vec![]));
        let heard = calls.clone();
        let act = move |name: &str, args: &[Value]| {
            heard.borrow_mut().push(format!("{name} {}", json!(args)));
            if name == "press" { Err(No::Why("It is gone.".into())) } else { Ok(json!(7)) }
        };
        let program = "say('hi', 1); const n = await look();\ntry { press('A') } catch (e) { say(e.message) }\n\
            return [n, typeof fetch, typeof require, typeof setTimeout, typeof std]";
        let said = run("look press", || false, act, program).unwrap();
        assert_eq!(said, "[7,\"undefined\",\"undefined\",\"undefined\",\"undefined\"]");
        assert_eq!(calls.borrow().join("; "), "say [\"hi 1\"]; look []; press [\"A\"]; say [\"It is gone.\"]");
        let wrong = run("look", || false, |_, _| Err(No::Why("No.".into())), "\nlook()").unwrap_err();
        assert_eq!(wrong, "No. (line 2)");
    }

    #[test]
    fn a_program_that_never_ends_ends() {
        let breaths = Rc::new(Cell::new(0));
        let count = breaths.clone();
        let over = move || count.replace(count.get() + 1) > 100;
        run("look", over, |_, _| Ok(Value::Null), "for (;;) { try { look() } catch {} }").unwrap_err();
        assert!(breaths.get() > 100);
    }
}
