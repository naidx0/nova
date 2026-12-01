//! The automations state: the list, the new-automation form, the draft conversation and the text
//! fields behind them. One entity per app, created on first use, so it survives navigation. In the
//! running app the list is the person's control plane and every change is written there (`real.rs`).

use std::time::Duration;

use gpui::{App, AppContext, ClipboardItem, Context, Entity, Global, ScrollHandle, SharedString, WeakEntity};
use nova_data::serde_json::Value;
use nova_kit::controls::TextField;
use nova_kit::icons::Mark;
use nova_kit::typeface::Role;

use super::data::{
    self, draft_card_from, masked, sample_draft, sandboxes, slug, source, token, validate, webhook, Automation, Draft, DraftCard,
    Email, Field, FormValues, Git, Group, Manual, Message, Model, Run, RunStatus, Runner, Schedule, Speaker, Template, MAIN_CHANNEL,
    Trigger, TriggerKind, Webhook,
};
use super::{go, real};
use crate::pages::home::backend::{self, Area, Back};
use crate::pages::home::platform::this_device;

struct StoreGlobal(Entity<Store>);
impl Global for StoreGlobal {}

/// The app's automations store, created on first use; in the running app it follows the scheduler's events.
pub fn store(cx: &mut App) -> Entity<Store> {
    if let Some(g) = cx.try_global::<StoreGlobal>() {
        let e = g.0.clone();
        backend::flush_if_dirty(Area::Automations, cx);
        return e;
    }
    let e = cx.new(Store::new);
    cx.set_global(StoreGlobal(e.clone()));
    if e.read(cx).back.is_some() {
        backend::listen(Area::Automations, reload, cx);
    }
    e
}

/// Reads the person's automations again.
pub fn reload(cx: &mut App) {
    let s = store(cx);
    s.update(cx, |s, cx| s.reload(cx));
}

/// The new or edit form (303 to 307). The trigger kind lives in the route ("new/git").
pub struct Form {
    /// The automation being edited, or `None` for a new one.
    pub editing: Option<String>,
    pub icon: &'static str,
    pub name: Entity<TextField>,
    pub schedule: Schedule,
    pub webhook: Webhook,
    pub filter: Entity<TextField>,
    pub git: Git,
    pub branches: Entity<TextField>,
    pub address: Entity<TextField>,
    pub from: String,
    pub subject: Entity<TextField>,
    pub reply_as: String,
    pub manual: Manual,
    pub input_label: Entity<TextField>,
    pub runner: Runner,
    pub agent: Model,
    pub prompt: Entity<TextField>,
    pub sandbox: String,
    pub post_to: String,
    /// Errors show after the first Create and then follow every edit.
    pub tried: bool,
}

pub struct Store {
    pub items: Vec<Automation>,
    pub templates: Vec<Template>,
    pub channels: Vec<SharedString>,
    /// Who the Pilot pickers offer: the pilots, then agents directly.
    pub runners: Vec<Runner>,
    /// Where a run can go (the Sandbox pickers).
    pub sandboxes: Vec<SharedString>,
    /// The repositories a git trigger can watch (305 Repo): the person's Git folders, or the sample's.
    pub repos: Vec<String>,
    /// This computer's zone (a [`super::data::TIME_ZONES`] city): a schedule in another zone names its city in the list.
    pub home_tz: String,
    /// The person's store, when the app runs on it.
    pub back: Option<Back>,
    /// The project a new automation goes to (`None`: the app's default folder).
    pub project: Option<String>,
    pub template_filter: usize,
    pub draft: Option<Draft>,
    pub describe: Entity<TextField>,
    /// T40: the "Ask about this automation" field on the detail page and the answer to the last question.
    pub ask: Entity<TextField>,
    pub answer: Option<(String, String, String)>,
    pub refine: Entity<TextField>,
    pub icon_search: Entity<TextField>,
    pub form: Form,
    /// The webhook URL was just copied (304): the copy icon shows a check for 1.5 s.
    pub copied: bool,
    /// The draft conversation's scroll, kept at the newest message.
    pub draft_scroll: ScrollHandle,
    seed: u64,
}

/// A text field; `right` ones are the value cells at a row's end, drawn right-aligned in text-2.
fn field(cx: &mut App, placeholder: &str, role: Role, text: &str, right: bool) -> Entity<TextField> {
    cx.new(|cx| {
        let f = TextField::new(placeholder.to_string(), role, cx).pill().with_text(text.to_string());
        if right {
            f.align_right().muted()
        } else {
            f
        }
    })
}

const MONO13: Role = Role::MONO;

impl Store {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let back = backend::back(cx);
        let src: Box<dyn data::Source> = if back.is_some() { Box::new(data::Empty) } else { source() };
        let me = cx.weak_entity();
        let describe = field(cx, "Describe the routine", Role::MESSAGE, "", false);
        let ask = field(cx, "Ask about this routine", Role::BODY, "", false);
        let refine = field(cx, "Refine the draft", Role::MESSAGE, "", false);
        let icon_search = field(cx, "Search icons", Role::SECONDARY, "", false);
        let w = me.clone();
        describe.update(cx, |f, _| f.on_submit(move |text, window, cx| submit_describe(&w, text, window, cx)));
        let w = me.clone();
        refine.update(cx, |f, _| f.on_submit(move |text, _, cx| {
            if let Some(s) = w.upgrade() {
                s.update(cx, |s, cx| s.refine_draft(text, cx));
            }
        }));
        let sample = sample_form(cx);
        let mut s = Self {
            items: src.automations(),
            templates: src.templates(),
            // On the person's store the channels are theirs only (read below), never the sample's.
            channels: if back.is_some() { Vec::new() } else { src.channels() },
            runners: Runner::all(),
            sandboxes: sandboxes().into_iter().map(SharedString::from).collect(),
            repos: if back.is_some() { Vec::new() } else { super::data::REPOS.map(String::from).to_vec() },
            home_tz: if back.is_some() { real::local_city() } else { "Toronto".into() },
            back,
            project: None,
            template_filter: 0,
            draft: None,
            describe,
            ask,
            answer: None,
            refine,
            icon_search,
            form: sample,
            copied: false,
            draft_scroll: ScrollHandle::new(),
            seed: 0x5eed,
        };
        if s.back.is_some() {
            s.reload(cx);
            s.blank_form(cx);
        }
        s
    }

    /// Reads the person's automations, pilots, sandboxes and threads again.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.back.clone() else { return };
        match real::load(&b) {
            Ok(l) => {
                self.items = l.items;
                self.runners = l.runners;
                self.sandboxes = l.sandboxes;
                self.channels = l.channels;
                self.repos = l.repos;
                self.project = l.project;
            }
            Err(e) => backend::fail(e, cx),
        }
        cx.notify();
    }

    /// The person's store: an empty form for a new automation.
    fn blank_form(&mut self, cx: &mut Context<Self>) {
        let seed = self.next_seed();
        let runner = self.runners.first().cloned().unwrap_or(Runner::Model(Model::Sonnet45));
        let post_to = self.channels.first().map(|c| c.to_string()).unwrap_or_default();
        self.fill_form(None, "", "automations", &Trigger::Schedule(Schedule::daily("09:00", false)), runner, Model::Sonnet45, "", this_device(), &post_to, seed, cx);
    }

    /// A sample pilot stands for the person's first one (else an agent) when the app runs on their store.
    fn fit(&self, r: Runner) -> Runner {
        match r {
            Runner::Pilot(_) if self.back.is_some() => {
                self.runners.iter().find(|r| matches!(r, Runner::Mate(_))).cloned().unwrap_or(Runner::Model(Model::Sonnet45))
            }
            r => r,
        }
    }

    /// Who answers in the draft conversation: the sample's pilot, or the app itself on the person's store.
    fn voice(&self) -> Speaker {
        if self.back.is_some() {
            Speaker::App
        } else {
            Speaker::Pilot(Mark::Lead)
        }
    }

    /// The draft the page shows with nothing described yet: the reference conversation, or an empty one.
    fn fresh_draft(&self) -> Draft {
        if self.back.is_none() {
            return sample_draft();
        }
        let mut card = draft_card_from("");
        card.runner = self.fit(card.runner);
        card.post_to = self.channels.first().map(|c| c.to_string()).unwrap_or_default();
        Draft { messages: Vec::new(), card }
    }

    /// Writes `a` to the person's store and reads the list back; returns its id.
    fn save_real(&mut self, b: &Back, a: &Automation, cx: &mut Context<Self>) -> Result<String, String> {
        let agent = match &a.runner {
            Runner::Mate(m) => real::pilot_agent(b, &m.id),
            _ => None,
        };
        let id = real::put(b, a, agent)?;
        self.reload(cx);
        Ok(id)
    }

    /// Runs `f` on the person's copy of automation `id`, then reads the list back; a refusal shows as a toast.
    fn write(&mut self, id: &str, cx: &mut Context<Self>, f: impl FnOnce(&Back, &Automation) -> Result<(), String>) {
        let (Some(b), Some(a)) = (self.back.clone(), self.item(id).cloned()) else { return };
        if let Err(e) = f(&b, &a) {
            backend::fail(real::say(e), cx);
        }
        self.reload(cx);
    }

    pub fn item(&self, id: &str) -> Option<&Automation> {
        self.items.iter().find(|a| a.id == id)
    }

    /// Whether this app can fire `kind`: on the person's store nothing can receive a webhook or an email yet.
    pub fn available(&self, kind: TriggerKind) -> bool {
        self.back.is_none() || !matches!(kind, TriggerKind::Webhook | TriggerKind::Email)
    }

    /// Whether git event `i` (`GIT_EVENTS`) can be seen here: on the person's store only a push and a tag.
    pub fn git_event_available(&self, i: usize) -> bool {
        self.back.is_none() || matches!(i, 1 | 2)
    }

    pub fn set_enabled(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        if self.back.is_some() {
            return self.write(id, cx, |b, a| real::set_enabled(b, a, on));
        }
        if let Some(a) = self.items.iter_mut().find(|a| a.id == id) {
            a.enabled = on;
            a.last = if on { "On".into() } else { "Paused".into() };
            cx.notify();
        }
    }

    fn next_seed(&mut self) -> u64 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(now | 1);
        self.seed
    }

    /// The form's current values for validation.
    pub fn errors(&self, kind: TriggerKind, cx: &App) -> Vec<(Field, &'static str)> {
        let f = &self.form;
        let name = f.name.read(cx).text().to_string();
        let filter = f.filter.read(cx).text().to_string();
        let branches = f.branches.read(cx).text().to_string();
        let address = f.address.read(cx).text().to_string();
        let input_label = f.input_label.read(cx).text().to_string();
        let prompt = f.prompt.read(cx).text().to_string();
        validate(&FormValues {
            name: &name,
            kind,
            schedule: &f.schedule,
            filter: &filter,
            events: f.git.events,
            branches: &branches,
            address: &address,
            run_from: f.manual.from,
            ask_input: f.manual.ask_input,
            input_label: &input_label,
            prompt: &prompt,
        })
    }

    /// The error to show for `which`, once Create was tried.
    pub fn error(&self, kind: TriggerKind, which: Field, cx: &App) -> Option<&'static str> {
        if !self.form.tried {
            return None;
        }
        self.errors(kind, cx).into_iter().find(|(f, _)| *f == which).map(|(_, m)| m)
    }

    /// Create (or save the edit). Returns the automation's id, or `None` when the form has errors,
    /// which then show next to their fields.
    pub fn create(&mut self, kind: TriggerKind, cx: &mut Context<Self>) -> Option<String> {
        self.form.tried = true;
        cx.notify();
        if !self.errors(kind, cx).is_empty() {
            return None;
        }
        let f = &self.form;
        let text = |e: &Entity<TextField>, cx: &App| e.read(cx).text().trim().to_string();
        let trigger = match kind {
            TriggerKind::Schedule => Trigger::Schedule(f.schedule.clone()),
            TriggerKind::Webhook => Trigger::Webhook(Webhook { filter: text(&f.filter, cx), ..f.webhook.clone() }),
            TriggerKind::Git => Trigger::Git(Git { branches: text(&f.branches, cx), ..f.git.clone() }),
            TriggerKind::Email => Trigger::Email(Email {
                address: text(&f.address, cx),
                from: f.from.clone(),
                subject_has: text(&f.subject, cx),
                reply_as: f.reply_as.clone(),
            }),
            TriggerKind::Manual => Trigger::Manual(Manual { input_label: text(&f.input_label, cx), ..f.manual.clone() }),
        };
        let name = text(&f.name, cx);
        let prompt = text(&f.prompt, cx);
        let (icon, runner, agent, sandbox, post_to) = (f.icon, f.runner.clone(), f.agent, f.sandbox.clone(), f.post_to.clone());
        if let Some(b) = self.back.clone() {
            let existing = self.form.editing.as_ref().and_then(|id| self.item(id)).cloned();
            let group = match &existing {
                Some(e) if e.trigger.kind() == kind => e.group,
                _ => Group::of(kind),
            };
            let a = Automation {
                id: existing.as_ref().map(|e| e.id.clone()).unwrap_or_default(),
                name,
                icon,
                group,
                trigger,
                runner,
                agent,
                prompt,
                sandbox,
                post_to,
                enabled: existing.as_ref().is_none_or(|e| e.enabled),
                last: String::new(),
                runs_total: 0,
                runs: Vec::new(),
                project: existing.as_ref().map(|e| e.project.clone()).unwrap_or_else(|| real::project_for_new(&self.project)),
                stored: existing.map(|e| e.stored).unwrap_or(Value::Null),
            };
            return match self.save_real(&b, &a, cx) {
                Ok(id) => {
                    self.form.tried = false;
                    self.form.editing = None;
                    Some(id)
                }
                Err(e) => {
                    backend::fail(real::say(e), cx);
                    None
                }
            };
        }
        let id = match self.form.editing.clone() {
            Some(id) if self.item(&id).is_some() => {
                let a = self.items.iter_mut().find(|a| a.id == id).expect("checked");
                if a.trigger.kind() != kind {
                    a.group = Group::of(kind);
                }
                a.name = name;
                a.icon = icon;
                a.trigger = trigger;
                a.runner = runner;
                a.agent = agent;
                a.prompt = prompt;
                a.sandbox = sandbox;
                a.post_to = post_to;
                id
            }
            _ => {
                let taken: Vec<String> = self.items.iter().map(|a| a.id.clone()).collect();
                let id = slug(&name, &taken);
                self.items.push(Automation {
                    id: id.clone(),
                    name,
                    icon,
                    group: Group::of(kind),
                    trigger,
                    runner,
                    agent,
                    prompt,
                    sandbox,
                    post_to,
                    enabled: true,
                    last: "Not run yet".into(),
                    runs_total: 0,
                    runs: Vec::new(),
                    project: String::new(),
                    stored: Value::Null,
                });
                id
            }
        };
        self.form.tried = false;
        self.form.editing = None;
        Some(id)
    }

    /// Cancel: forget the attempt and any edit in progress. Returns where to go back to.
    pub fn cancel(&mut self, cx: &mut Context<Self>) -> String {
        self.form.tried = false;
        let back = self.form.editing.take().map(|id| format!("detail/{id}")).unwrap_or_default();
        cx.notify();
        back
    }

    /// Fill the form from a template (310 card) for a new automation.
    pub fn use_template(&mut self, i: usize, cx: &mut Context<Self>) -> TriggerKind {
        let tpl = self.templates[i].clone();
        let seed = self.next_seed();
        let runner = self.fit(tpl.runner);
        let post_to = if self.back.is_some() { self.channels.first().map(|c| c.to_string()).unwrap_or_default() } else { MAIN_CHANNEL.to_string() };
        self.fill_form(None, tpl.title, tpl.icon, &tpl.trigger, runner, Model::Sonnet45, tpl.prompt, this_device(), &post_to, seed, cx);
        tpl.trigger.kind()
    }

    /// Fill the form from an automation to edit it (308 Edit).
    pub fn edit(&mut self, id: &str, cx: &mut Context<Self>) -> Option<TriggerKind> {
        let a = self.item(id)?.clone();
        let seed = self.next_seed();
        self.fill_form(Some(a.id.clone()), &a.name, a.icon, &a.trigger, a.runner.clone(), a.agent, &a.prompt, &a.sandbox, &a.post_to, seed, cx);
        Some(a.trigger.kind())
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_form(
        &mut self,
        editing: Option<String>,
        name: &str,
        icon: &'static str,
        trigger: &Trigger,
        runner: Runner,
        agent: Model,
        prompt: &str,
        sandbox: &str,
        post_to: &str,
        seed: u64,
        cx: &mut Context<Self>,
    ) {
        let f = &mut self.form;
        f.editing = editing;
        f.icon = icon;
        f.runner = runner;
        f.agent = agent;
        f.sandbox = sandbox.into();
        f.post_to = post_to.into();
        f.tried = false;
        let fresh_hook = || {
            let id = token(4, seed);
            Webhook { path: format!("/hooks/{id}"), url: format!("https://hooks.example.com/harbor/{id}"), secret: format!("whsec_{}", token(20, seed ^ 0xa5)), filter: String::new(), last_event: None }
        };
        let (mut filter, mut branches, mut address, mut subject, mut input) = (String::new(), "main".to_string(), "support@example.com".to_string(), String::new(), String::new());
        f.schedule = Schedule::daily("09:00", false);
        f.webhook = fresh_hook();
        f.git = Git { repo: "harbor/website".into(), events: [true, false, false, false], branches: String::new() };
        f.from = "Anyone".into();
        f.reply_as = "Draft for me".into();
        f.manual = Manual { from: [true, true, false], ask_input: false, input_label: String::new() };
        let real = self.back.is_some();
        match trigger {
            Trigger::Schedule(s) => f.schedule = s.clone(),
            Trigger::Webhook(w) => {
                f.webhook = if f.editing.is_some() { w.clone() } else { Webhook { filter: String::new(), ..fresh_hook() } };
                filter = w.filter.clone();
            }
            Trigger::Git(g) => {
                f.git = g.clone();
                branches = g.branches.clone();
            }
            Trigger::Email(e) => {
                address = e.address.clone();
                subject = e.subject_has.clone();
                f.from = e.from.clone();
                f.reply_as = e.reply_as.clone();
            }
            Trigger::Manual(m) => {
                f.manual = m.clone();
                input = m.input_label.clone();
            }
        }
        // A new automation on the person's store runs in this computer's zone (a template's schedule carries the
        // sample's), an edit keeps its own.
        if real && f.editing.is_none() {
            f.schedule.tz = real::local_city();
        }
        // On the person's store a git trigger watches one of their repositories, on a push or a tag.
        if real {
            if !self.repos.contains(&f.git.repo) {
                f.git.repo = self.repos.first().cloned().unwrap_or_default();
            }
            let e = &mut f.git.events;
            (e[0], e[3]) = (false, false);
            e[1] |= !e[2];
        }
        let set = |e: &Entity<TextField>, s: &str, cx: &mut Context<Self>| e.update(cx, |f, cx| f.set_text(s.to_string(), cx));
        set(&self.form.name, name, cx);
        set(&self.form.prompt, prompt, cx);
        set(&self.form.filter, &filter, cx);
        set(&self.form.branches, &branches, cx);
        set(&self.form.address, &address, cx);
        set(&self.form.subject, &subject, cx);
        set(&self.form.input_label, &input, cx);
        cx.notify();
    }

    /// 304 Rotate: a new secret; the old one stops working (seq-hooks `webhook_rotate_secret`).
    pub fn rotate_secret(&mut self, cx: &mut Context<Self>) {
        let seed = self.next_seed();
        self.form.webhook.secret = format!("whsec_{}", token(20, seed));
        cx.notify();
    }

    pub fn masked_secret(&self) -> String {
        masked(&self.form.webhook.secret)
    }

    /// 304 copy: the URL goes to the clipboard and the icon shows a check for 1.5 s.
    pub fn copy_url(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.form.webhook.url.clone()));
        self.copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let _ = this.update(cx, |s, cx| {
                s.copied = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// Start a draft from a sentence (301 describe, 302).
    /// Answers the question in the ask field about automation `id`; the answer card shows under it.
    pub fn ask_about(&mut self, id: &str, cx: &mut Context<Self>) {
        let q = self.ask.read(cx).text().trim().to_string();
        let Some(a) = self.item(id).cloned() else { return };
        if q.is_empty() {
            return;
        }
        let (verdict, did) = data::answer_about(&a, &q, &self.home_tz);
        self.answer = Some((id.to_string(), verdict, did));
        cx.notify();
    }

    pub fn start_draft(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        let mut card = draft_card_from(text);
        card.runner = self.fit(card.runner);
        if self.back.is_some() && !self.channels.iter().any(|c| *c == card.post_to) {
            card.post_to = self.channels.first().map(|c| c.to_string()).unwrap_or_default();
        }
        let who = card.runner.name();
        let voice = self.voice();
        self.draft = Some(Draft {
            messages: vec![
                Message { who: Speaker::Me, time: "Now".into(), text: text.into() },
                Message { who: voice, time: "Now".into(), text: format!("Here is a draft. {who} runs it.") },
            ],
            card,
        });
        self.describe.update(cx, |f, cx| f.set_text("", cx));
        cx.notify();
        true
    }

    /// The draft on screen: the one being refined, or the reference conversation.
    pub fn draft(&mut self) -> &Draft {
        if self.draft.is_none() {
            self.draft = Some(self.fresh_draft());
        }
        self.draft.as_ref().expect("set above")
    }

    /// 302 composer: add the request and fold it into the card (the time, trigger and runner it
    /// names; the name stays).
    pub fn refine_draft(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let (voice, fresh) = (self.voice(), self.fresh_draft());
        let first = self.draft.as_ref().unwrap_or(&fresh).messages.iter().find(|m| m.who == Speaker::Me).map(|m| m.text.clone()).unwrap_or_default();
        let mut merged = draft_card_from(&format!("{first} {text}"));
        merged.runner = self.fit(merged.runner);
        let d = self.draft.get_or_insert(fresh);
        let card = &mut d.card;
        let before = (card.trigger.clone(), card.runner.clone());
        card.trigger = merged.trigger;
        card.runner = merged.runner;
        card.prompt = format!("{} {}", card.prompt.trim_end_matches('.'), text).trim().to_string();
        if !card.prompt.ends_with('.') {
            card.prompt.push('.');
        }
        let changed = before != (card.trigger.clone(), card.runner.clone());
        d.messages.push(Message { who: Speaker::Me, time: "Now".into(), text: text.clone() });
        let reply = if changed { format!("Updated. {} runs it, {}.", card.runner.name(), card.trigger.summary().to_lowercase()) } else { "Updated.".to_string() };
        d.messages.push(Message { who: voice, time: "Now".into(), text: reply });
        self.refine.update(cx, |f, cx| f.set_text("", cx));
        self.draft_scroll.scroll_to_bottom();
        cx.notify();
    }

    pub fn set_draft_card(&mut self, f: impl FnOnce(&mut DraftCard), cx: &mut Context<Self>) {
        let fresh = self.fresh_draft();
        let d = self.draft.get_or_insert(fresh);
        f(&mut d.card);
        cx.notify();
    }

    /// 302 Turn on: the draft becomes an automation that is on. Returns its id (`None`: the store refused it).
    pub fn turn_on_draft(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let fresh = self.fresh_draft();
        let card = self.draft.get_or_insert(fresh).card.clone();
        if let Some(b) = self.back.clone() {
            let a = Automation {
                id: String::new(),
                name: card.name,
                icon: card.icon,
                group: Group::of(card.trigger.kind()),
                trigger: card.trigger,
                runner: card.runner,
                agent: Model::Sonnet45,
                prompt: card.prompt,
                sandbox: card.sandbox,
                post_to: card.post_to,
                enabled: true,
                last: String::new(),
                runs_total: 0,
                runs: Vec::new(),
                project: real::project_for_new(&self.project),
                stored: Value::Null,
            };
            return match self.save_real(&b, &a, cx) {
                Ok(id) => {
                    self.draft = None;
                    Some(id)
                }
                Err(e) => {
                    backend::fail(real::say(e), cx);
                    None
                }
            };
        }
        let taken: Vec<String> = self.items.iter().map(|a| a.id.clone()).collect();
        let id = slug(&card.name, &taken);
        self.items.push(Automation {
            id: id.clone(),
            name: card.name,
            icon: card.icon,
            group: Group::of(card.trigger.kind()),
            trigger: card.trigger,
            runner: card.runner,
            agent: Model::Sonnet45,
            prompt: card.prompt,
            sandbox: card.sandbox,
            post_to: card.post_to,
            enabled: true,
            last: "Not run yet".into(),
            runs_total: 0,
            runs: Vec::new(),
            project: String::new(),
            stored: Value::Null,
        });
        self.draft = None;
        cx.notify();
        Some(id)
    }

    /// 302 Test run: on the sample the request is queued and the conversation says so; on the person's store the
    /// draft is turned on and run now, and its page opens (the returned id).
    pub fn test_run_draft(&mut self, cx: &mut Context<Self>) -> Option<String> {
        if self.back.is_some() {
            let id = self.turn_on_draft(cx)?;
            self.run_now(&id, cx);
            return Some(id);
        }
        let d = self.draft.get_or_insert_with(sample_draft);
        let who = d.card.runner.name();
        d.messages.push(Message { who: Speaker::Pilot(Mark::Lead), time: "Now".into(), text: format!("Test run queued. {who} will post the result here.") });
        cx.notify();
        None
    }

    /// 308 Run now: a queued run on top of the list until the runner reports (automation_run_now).
    pub fn run_now(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.back.is_some() {
            return self.write(id, cx, real::run_now);
        }
        if let Some(a) = self.items.iter_mut().find(|a| a.id == id) {
            a.runs.insert(
                0,
                Run {
                    when: "Now".into(),
                    title: "Now".into(),
                    status: RunStatus::Running,
                    result: "Queued".into(),
                    duration: String::new(),
                    cost: String::new(),
                    tokens: 0,
                    model: a.agent,
                    steps: vec![data::Step { icon: "play", text: "Started by hand".into(), at: "Now".into(), warn: false }],
                    summary: String::new(),
                    thread: None,
                    // Started by hand now: the newest run there is.
                    at: i64::MAX,
                },
            );
            a.runs_total += 1;
            a.last = "Queued".into();
            cx.notify();
        }
    }

    /// 301 more menu: a paused copy named "<name> copy".
    pub fn duplicate(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(mut a) = self.item(id).cloned() else { return };
        if let Some(b) = self.back.clone() {
            a.id = String::new();
            a.name = format!("{} copy", a.name);
            a.enabled = false;
            if let Some(o) = a.stored.as_object_mut() {
                for k in ["last_run_at", "last_thread", "last_status"] {
                    o.remove(k);
                }
            }
            if let Err(e) = self.save_real(&b, &a, cx) {
                backend::fail(real::say(e), cx);
            }
            return;
        }
        let taken: Vec<String> = self.items.iter().map(|a| a.id.clone()).collect();
        a.name = format!("{} copy", a.name);
        a.id = slug(&a.name, &taken);
        a.enabled = false;
        a.last = "Paused".into();
        a.runs.clear();
        a.runs_total = 0;
        let at = self.items.iter().position(|x| x.id == id).map(|i| i + 1).unwrap_or(self.items.len());
        self.items.insert(at, a);
        cx.notify();
    }

    /// 301 more menu: remove it (core `control_delete`).
    pub fn delete(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.back.is_some() {
            return self.write(id, cx, real::delete);
        }
        self.items.retain(|a| a.id != id);
        cx.notify();
    }

    pub fn set_icon(&mut self, name: &'static str, cx: &mut Context<Self>) {
        self.form.icon = name;
        cx.notify();
    }

    /// Add repo (305 with no repos): the person picks a folder, which becomes a project the Repo picker lists.
    pub fn add_repo(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Add repo".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = rx.await {
                if let Some(dir) = paths.pop() {
                    this.update(cx, |s, cx| s.add_repo_at(&dir.to_string_lossy(), cx)).ok();
                }
            }
        })
        .detach();
    }

    pub fn add_repo_at(&mut self, path: &str, cx: &mut Context<Self>) {
        match self.back.clone() {
            Some(b) => {
                let name = path.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or(path).to_string();
                let added = b.api.store.lock().map_err(|e| e.to_string()).and_then(|s| s.add_project(path, &name, path).map_err(|e| e.to_string()));
                if let Err(e) = added {
                    backend::fail(e, cx);
                }
                self.reload(cx);
            }
            None if !self.repos.iter().any(|r| r == path) => self.repos.push(path.into()),
            None => {}
        }
        if !self.repos.contains(&self.form.git.repo) {
            self.form.git.repo = self.repos.first().cloned().unwrap_or_default();
        }
        cx.notify();
    }

    pub fn update_form(&mut self, f: impl FnOnce(&mut Form), cx: &mut Context<Self>) {
        f(&mut self.form);
        cx.notify();
    }
}

fn submit_describe(store: &WeakEntity<Store>, text: &str, window: &mut gpui::Window, cx: &mut App) {
    let Some(s) = store.upgrade() else { return };
    if s.update(cx, |s, cx| s.start_draft(text, cx)) {
        go("draft", window, cx);
    }
}

/// The form the 303 to 307 references show ("Site check").
fn sample_form(cx: &mut Context<Store>) -> Form {
    Form {
        editing: None,
        icon: "eye",
        name: field(cx, "Name", Role::MESSAGE, "Site check", false),
        schedule: Schedule { days: [true, true, true, true, true, false, false], ..Schedule::daily("09:00", false) },
        webhook: webhook("/hooks/7f2a", "7f2a", ""),
        filter: field(cx, "Every event", MONO13, "type == \"monitor.down\"", true),
        git: Git { repo: "harbor/website".into(), events: [true, true, false, false], branches: String::new() },
        branches: field(cx, "main", MONO13, "main, release/*", true),
        address: field(cx, "name@example.com", MONO13, "support@example.com", true),
        from: "Anyone".into(),
        subject: field(cx, "press, partnership", Role::SECONDARY, "", false),
        reply_as: "Draft for me".into(),
        manual: Manual { from: [true, true, false], ask_input: true, input_label: String::new() },
        input_label: field(cx, "Which competitor?", Role::SECONDARY, "", false),
        runner: Runner::Pilot(Mark::Scout),
        agent: Model::Sonnet45,
        // A prompt is prose: it reads from the left in the body ink, not right-aligned and muted like a short value.
        prompt: field(cx, "What should it do?", Role::BODY, "Check every page. Post anything slow or broken.", false),
        sandbox: this_device().into(),
        post_to: MAIN_CHANNEL.into(),
        tried: false,
    }
}
