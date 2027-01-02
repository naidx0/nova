//! How the page looks: what it is for, why, and the steps, each with its state before it and who does it at its end.

use nova_desk::{Far, Show, Sign, Under, View, words};
use nova_model::{
    StepId, ThingId, called_in_a_row, own_name, plain,
    plans::{By, DoPlan, Plan, State, Step},
};
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, Key, NodeId, ScrollBlock, Sheet, sheet, ui};

use super::{
    Caret, Field, Plans, enter, field_id, fields, focus_is, folds, glass, hand_on_all, home, is_long, join, keeps_keys,
    moves, pull, start, step_to, take_list, to, typed, unfold,
};
use crate::areas::Area;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand, opens, press, soon, taken, typing};
use crate::start::Icon;
use crate::talk::{links, rows};
use crate::{clock, marks, signs};

pub const SHEET: Sheet = sheet!("plans.css");

pub fn page_id(thing: ThingId) -> String {
    format!("plan-{thing}")
}

pub fn who_id(step: StepId) -> String {
    format!("who-{step}")
}

pub struct Page {
    thing: ThingId,
    at: NodeId,
    page: NodeId,
    /// What it is for, in no more than two lines, and all of that.
    why: [NodeId; 2],
    /// The line that had the keyboard in the last picture.
    writes: Option<u32>,
    /// It is the list of the agent and not a plan with its fields.
    list: bool,
    goes: Goes,
}

/// The list goes with the step it is at, as a talk goes with its end. Who scrolled is left alone until that step is in sight.
struct Goes {
    step: Option<usize>,
    /// Where its row stood on the page, and how high it was.
    stood: Option<[f32; 2]>,
    /// How far it was scrolled in the last picture.
    down: f32,
    along: bool,
}

impl Page {
    pub fn new(doc: &mut Document, host: NodeId, thing: ThingId, _: &Nova) -> Self {
        let at = ui!(retain doc, host => <div class="plan"></div>);
        links::listen(doc, at, thing);
        Self {
            thing,
            at,
            page: NodeId::default(),
            why: Default::default(),
            writes: None,
            list: false,
            goes: Goes { step: None, stood: None, down: 0.0, along: true },
        }
    }
}

impl Area for Page {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let thing = self.thing;
        let mine = |show: &Show| match show {
            Show::Plan(it) | Show::Chat(it) => *it == thing,
            // The list of an agent stands in its talk.
            Show::Rows { thing: it, .. } => *it == thing && super::is_list(nova, thing),
            Show::Thing(_) | Show::List | Show::Models | Show::Computers => true,
            // Whether a step at its limit goes on by itself is said there.
            Show::Control => nova.desk.plan(thing).is_some_and(|it| it.steps.iter().any(|step| step.state.at_limit())),
            _ => false,
        };
        if !news.any(mine) && !news.own::<Plans>() {
            return;
        }
        keeps_keys(doc, self.at, thing, |doc| self.lays(doc, nova));
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        if self.list {
            let step = nova.desk.doing(self.thing).filter(|it| !it.page).map(|it| it.at);
            return self.goes.fit(doc, self.page, step);
        }
        pull::carry(doc, self.page, Some(nova.larger()));
        if doc.contains(self.why[0]) {
            let [shown, all] = self.why.map(|it| doc.rect(it).raw().h);
            doc.toggle_class(self.why[0], "pl-short", all > shown + 1.0);
        }
        let thing = self.thing;
        let focused = doc.focused();
        let of = |field: Field, key: u32| {
            !matches!(field, Field::Folder(_)) && focused.is_some() && doc.get_element_by_id(&field_id(key)) == focused
        };
        let lines = nova.see::<Plans>().pages.get(&thing).into_iter().flat_map(|page| &page.lines);
        let writes = lines.filter(|(field, line)| of(**field, line.key)).map(|(_, line)| line.key).next();
        if std::mem::replace(&mut self.writes, writes) != writes {
            soon(doc, move |n| focus_is(n, thing, writes));
        }
    }
}

impl Page {
    fn lays(&mut self, doc: &mut Document, nova: &Nova) {
        let thing = self.thing;
        // Without a plan of Nova's it is the list that the agent keeps for itself, to be read.
        let list = super::is_list(nova, thing);
        if std::mem::replace(&mut self.list, list) != list {
            // One side shows one thing.
            doc.children(self.at).to_vec().into_iter().for_each(|it| doc.remove(it));
        }
        if list {
            ui!(retain doc, self.at =>
                <div class="pl-all">
                    <div ref={&mut self.page} id={page_id(thing)} class="pl-page scrolls" role="group" aria-label={words::OWN_LIST} tabindex="0">
                        <div class="pl-in pl-list">{|doc: &mut Document, at| glass::of_list(doc, at, nova, thing)}{|doc: &mut Document, at| glass::makes(doc, at, nova, thing)}</div>
                    </div>
                </div>
            );
            return;
        }
        let none = Plan::new(thing, 0);
        let it = nova.desk.plan(thing).unwrap_or(&none);
        let plans = nova.see::<Plans>();
        // The first picture may come before they are filled.
        let steps = fields(nova, thing).into_iter().filter(|it| matches!(it, Field::Step(_) | Field::New));
        let steps: Vec<(u32, Field)> = steps.filter_map(|it| Some((plans.line(thing, it)?.key, it))).collect();
        let is_past = |field: &Field| {
            let Field::Step(id) = field else { return false };
            it.step(*id).is_some_and(|step| super::is_past(nova, it, step))
        };
        let (past, steps): (Vec<_>, Vec<_>) = steps.into_iter().partition(|(_, field)| is_past(field));
        let (done, opened) =
            (it.steps.iter().filter(|step| super::is_past(nova, it, step)).count(), plans.done.contains(&thing));
        let held = plans.held.filter(|it| it.thing == thing);
        let (marks, whole) = (|words: &str| !words.is_empty() && plain(words) != words, plans.whole.contains(&thing));
        let title = Some(&*it.title).filter(|it| marks(it) || it.chars().count() > 30).map(plain);
        let why = Some(&*it.why).filter(|it| marks(it) || it.chars().count() > 80);
        let carried = held.and_then(|held| Some(nova_model::called(&it.step(held.step)?.words)));
        ui!(retain doc, self.at =>
            <div class="pl-all">
                <div ref={&mut self.page} id={page_id(thing)} class="pl-page scrolls" class:holds={held.is_some()} role="group" aria-label="Plan" tabindex="0"
                    on:pointerdown={move |doc: &mut Document, ev: &mut Event| pull::down(doc, ev, thing)}
                    on:pointermove={|doc: &mut Document, ev: &mut Event| pull::goes(doc, ev)}
                    on:pointerup={|doc: &mut Document, ev: &mut Event| _ = pull::ends(doc, ev.current, true)}
                    on:pointercancel={|doc: &mut Document, ev: &mut Event| _ = pull::ends(doc, ev.current, false)}
                    on:keydown={|doc: &mut Document, ev: &mut Event| pull::escape(doc, ev)}>
                    <div class="pl-in">
                        <div class="pl-title" class:drawn={title.is_some()}>
                            {|doc: &mut Document, at| field(doc, at, nova, thing, Field::Title, "Title", "What is to be done")}
                            if let Some(title) = &title { <p class="pl-drawn" title={title.clone()} on:click={move |doc: &mut Document, _: &mut Event| writes(doc, thing, Field::Title)}>{title}</p> }
                        </div>
                        <div class="pl-why" class:drawn={why.is_some()} class:whole={whole}>
                            {|doc: &mut Document, at| field(doc, at, nova, thing, Field::Why, "Why", "Why, in one sentence")}
                            if let Some(why) = why {
                                <div ref={&mut self.why[0]} class="pl-drawn pl-goal" on:click={move |doc: &mut Document, _: &mut Event| writes(doc, thing, Field::Why)}><div ref={&mut self.why[1]}>{|doc: &mut Document, at| reads(doc, at, why)}</div></div>
                                <button class="act bare pl-more" aria-expanded={whole.to_string()} on:click={press(move |n| {
                                    let all = &mut n.my::<Plans>().whole;
                                    if !all.remove(&thing) { all.insert(thing); }
                                })}>{if whole { "less" } else { "more" }}</button>
                            }
                        </div>
                        if done > 0 && !it.over() { {|doc: &mut Document, at| glass::done_opens(doc, at, thing, done, opened)} }
                        {|doc: &mut Document, at| crate::unroll::rolls(doc, at, opened && done > 0, |doc, at| lines(doc, at, nova, it, &past))}
                        {|doc: &mut Document, at| lines(doc, at, nova, it, &steps)}
                    </div>
                    if let Some(words) = carried { <div class="glass pl-held" aria-hidden="true"><span class="fades">{words}</span></div> }
                </div>
                {|doc: &mut Document, at| foot(doc, at, nova, it)}
            </div>
        );
    }
}

impl Goes {
    fn fit(&mut self, doc: &mut Document, page: NodeId, step: Option<usize>) {
        let (down, room) = (doc.node(page).scroll.y, doc.rect(page).raw());
        // This comes only with something new, so a step can have changed since the person scrolled. Its row is gone then.
        if (down - self.down).abs() > 1.0
            && let Some([y, h]) = self.stood
        {
            self.along = y < down + room.h && y + h > down;
        }
        let Some(now) = crate::press::drawn_in(doc, page, ".plan-of-list.now") else { return };
        let it = doc.rect(now).raw();
        let y = it.y - room.y + down;
        if std::mem::replace(&mut self.step, step) != step {
            if self.along {
                doc.scroll_into_view(now, ScrollBlock::Nearest);
            }
        } else if self.stood.is_some_and(|[was, _]| (y - was).abs() > 1.0) {
            // Who opened what is done reads that, though nothing was scrolled.
            self.along = y < down + room.h && y + it.h > down;
        }
        self.down = doc.node(page).scroll.y;
        self.stood = Some([y, it.h]);
    }
}

/// Words that one can write in, on no ground of their own.
pub fn field(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, of: Field, name: &str, hint: &str) -> NodeId {
    let line = nova.see::<Plans>().line(thing, of);
    let mut node = NodeId::default();
    let whole = ui!(retain doc, at =>
        <span class="pl-field-place">for key in line.map(|line| line.key).into_iter(), key = key {
            <textarea ref={&mut node} id={field_id(key)} class="pl-field" rows="1" placeholder={hint} aria-label={name}
                on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| typed(n, thing, key, text))}
                on:keydown={move |doc: &mut Document, ev: &mut Event| keys(doc, ev, thing, key)}></textarea>
        }</span>
    );
    if let Some(line) = line {
        doc.sync_input_value(node, FieldIdentity::Stable, &line.text);
    }
    whole
}

/// A press into what is drawn there writes in it. Whoever chose words in it to copy them only wanted those. The kit hears
/// only a closure that is written there, so this is called in one.
fn writes(doc: &mut Document, thing: ThingId, field: Field) {
    if stencil_ui::input::selection_text(doc).is_empty() {
        hand(doc, move |n| to(n, thing, field, Caret::End));
    }
}

/// Words as one reads them: code looks like code, and a file is a quiet link with its name.
pub fn reads(doc: &mut Document, at: NodeId, words: &str) -> NodeId {
    struct Read(String);
    let node = ui!(retain doc, at => <div class="answer pl-reads"></div>);
    if doc.state::<Read>(node).is_none_or(|it| it.0 != words) {
        doc.children(node).to_vec().into_iter().for_each(|it| doc.remove(it));
        rows::page(doc, node, words);
        for code in doc.query_all_in(node, "code").unwrap_or_default() {
            let path = doc.text_content(code);
            let is_long = path.starts_with(['/', '~']) && path.matches('/').count() > 2
                || path.contains('/') && words::is_file(&path);
            // The folder of a file is unseen there already.
            if let Some(first) = doc.children(code).first().copied().filter(|_| is_long) {
                if doc.node(first).is_text() {
                    doc.set_text(first, own_name(&path));
                }
                doc.set_attr(code, "title", path);
            }
        }
        doc.set_state(node, Read(words.into()));
    }
    node
}

/// How far a step is and who does it, in one sign: its number, or its helper.
pub fn sign(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, step: &Step, nth: usize) -> NodeId {
    let far = nova_desk::far(step);
    let who = if step.by == By::Here { Some(thing) } else { step.thing };
    let held = far == Far::Limit || far == Far::Works && who.is_some_and(|it| nova.desk.waits_for_plan(it).is_some());
    if let Some(agent) = nova.desk.helps_with(thing, step) {
        return signs::helps(doc, at, agent, if held { Far::Limit } else { far });
    }
    if held {
        return marks::draw(doc, at, Sign::Limit, Icon::Limit);
    }
    ui!(retain doc, at =>
        <span class="pl-is">match far {
            Far::ToCome => <i class="pl-nth digits" class:due={step.due}>{nth.to_string()}</i>,
            Far::Works => <span class="pl-works">{|doc: &mut Document, at| signs::one_of_many(doc, at, false)}</span>,
            Far::Waits => <i class="needs"><i:asks/></i>,
            Far::Done => <i class="pl-tick"><i:check/></i>,
            Far::Stopped => <i class="pl-cross"><i:x/></i>,
            // Drawn above.
            Far::Limit => {},
        }</span>
    )
}

/// A key in one of its places, when it is for the page and not for the words.
fn keys(doc: &mut Document, ev: &mut Event, thing: ThingId, key: u32) {
    let input = doc.node(ev.current).input();
    if ev.mods.primary || ev.mods.secondary || ev.mods.shift {
        return;
    }
    let (from, until) = (input.caret().min(input.anchor()), input.caret().max(input.anchor()));
    // Whether the caret is in the first or the last line that one sees.
    let edge = |doc: &Document, down: bool| {
        let lines = doc.field_lines(ev.current);
        let at = lines.iter().rposition(|line| line.stops.first().is_some_and(|it| it.0 <= from));
        at.is_none_or(|at| if down { at + 1 == lines.len() } else { at == 0 })
    };
    let job: Box<dyn FnOnce(&mut Nova)> = match ev.key {
        Some(Key::Enter) if !ev.mods.alt => Box::new(move |n| enter(n, thing, key, from, until)),
        Some(Key::Backspace) if !ev.mods.alt && (from, until) == (0, 0) => Box::new(move |n| join(n, thing, key)),
        Some(it @ (Key::Up | Key::Down)) if ev.mods.alt => Box::new(move |n| moves(n, thing, key, it == Key::Down)),
        Some(it @ (Key::Up | Key::Down)) if edge(doc, it == Key::Down) => Box::new(move |n| {
            if let Some(field) = n.see::<Plans>().field(thing, key).filter(|it| !matches!(it, Field::Folder(_))) {
                step_to(n, thing, field, it == Key::Down);
            }
        }),
        // The glass closes by itself.
        Some(Key::Escape) if doc.closest(ev.current, ".sheet").is_none() => Box::new(move |n| home(n, thing)),
        _ => return,
    };
    taken(ev);
    hand(doc, job);
}

fn lines(doc: &mut Document, at: NodeId, nova: &Nova, it: &Plan, all: &[(u32, Field)]) -> NodeId {
    ui!(retain doc, at =>
        <div class="pl-steps">for (key, one) in all.iter().copied(), key = key {
            <div>{|doc: &mut Document, at| line(doc, at, nova, it, one)}</div>
        }</div>
    )
}

/// A step, or the empty line that becomes one: the same nodes, so that whoever writes there writes on.
fn line(doc: &mut Document, at: NodeId, nova: &Nova, it: &Plan, of: Field) -> NodeId {
    let thing = it.thing;
    let at_step = if let Field::Step(id) = of { it.steps.iter().position(|step| step.id == id) } else { None };
    let step = at_step.map(|at| &it.steps[at]);
    let proposed = step.is_some_and(Step::proposed);
    let far = step.filter(|_| !proposed).map(nova_desk::far);
    let opened = nova.see::<Plans>().done.contains(&thing);
    let held = nova.see::<Plans>().held.filter(|held| held.thing == thing);
    let lands = held.and_then(|held| held.lands).and_then(|to| match to {
        Some(to) if step.is_some_and(|step| step.id == to) => Some("below"),
        // Above the first that one sees there.
        to if at_step.is_some_and(|at| {
            at.checked_sub(1)
                .map(|at| &it.steps[at])
                .map_or(to.is_none(), |above| to == Some(above.id) && super::is_past(nova, it, above) && !opened)
        }) =>
        {
            Some("above")
        }
        _ => None,
    });
    let nth = at_step.map_or(0, |at| it.steps[..=at].iter().filter(|step| !step.proposed()).count());
    let heard = match (at_step, far) {
        (Some(_), Some(far)) => {
            let place = format!("Step {nth} of {}", it.real().count());
            if far.words().is_empty() { place } else { format!("{place}, {}", far.words()) }
        }
        _ => "New step".into(),
    };
    let hint = match step {
        Some(_) => "An empty step goes away",
        None if it.steps.is_empty() => "The first step",
        None => "Add a step",
    };
    let done = step.filter(|step| !proposed && fields(nova, thing).contains(&Field::Done(step.id)));
    let until = done.map(|step| Field::Done(step.id));
    let long = step.filter(|step| !proposed && is_long(step));
    let folds = step.filter(|step| !proposed && folds(step)).map(|step| step.id);
    let open = folds.is_some_and(|id| nova.see::<Plans>().open.contains(&id));
    // Anywhere on its row, but not when it was only let go there.
    let presses = folds.filter(|_| !open && held.is_none());
    ui!(retain doc, at =>
        <div class={if step.is_some() { "pl-line pl-step" } else { "pl-line" }} class:in-hand={held.is_some_and(|held| step.is_some_and(|step| step.id == held.step))}
            class:past={far == Some(Far::Done)} class:wished={proposed} class:open={open} data-step={step.map(|step| step.id.to_string())}
            on:click={move |doc: &mut Document, ev: &mut Event| if let Some(id) = presses && doc.closest(ev.target, "button, textarea, a").is_none() { hand(doc, move |n| unfold(n, id)) }}>
            <span class="pl-sign">
                match step.filter(|_| !proposed) {
                    None => <i class="pl-plus"><i:{Icon::Plus12} class="small"/></i>,
                    Some(step) => <span class="pl-is">{|doc: &mut Document, at| sign(doc, at, nova, thing, step, nth)}</span>,
                }
            </span>
            <div class="pl-what">
                <div class="pl-words" class:drawn={long.is_some()}>
                    if let Some(step) = step.filter(|_| proposed) { {|doc: &mut Document, at| reads(doc, at, &step.words)} } else { {|doc: &mut Document, at| field(doc, at, nova, thing, of, &heard, hint)} }
                    if let Some(step) = long {
                        if open { <div class="pl-drawn" on:click={move |doc: &mut Document, _: &mut Event| writes(doc, thing, of)}>{|doc: &mut Document, at| reads(doc, at, &step.words)}</div> }
                        else { <p class="pl-drawn pl-name">{called_in_a_row(&step.words)}</p> }
                    }
                </div>
                if let (Some(step), Some(until)) = (done, until) {
                    <div class="pl-done"><span>"Done when"</span><div class="pl-until" class:drawn={plain(&step.done_when) != step.done_when}>
                        {|doc: &mut Document, at| field(doc, at, nova, thing, Field::Done(step.id), "Done when", "What tells that it is done")}
                        if plain(&step.done_when) != step.done_when { <div class="pl-drawn" on:click={move |doc: &mut Document, _: &mut Event| writes(doc, thing, until)}>{|doc: &mut Document, at| reads(doc, at, &step.done_when)}</div> }
                    </div></div>
                }
                if let (Some(step), Some(at_step)) = (step, at_step) { <div>{|doc: &mut Document, at| about(doc, at, nova, it, step, at_step)}</div> }
            </div>
            if let Some(step) = step.filter(|_| !proposed) { {|doc: &mut Document, at| who(doc, at, nova, it, step)} }
            if let Some(id) = folds {
                <button id={format!("fold-{id}")} class="icon pl-fold" aria-expanded={open.to_string()} title={if open { "Only its name" } else { "All of this step" }} aria-label={if open { "Only its name" } else { "All of this step" }}
                    on:click={press(move |n| unfold(n, id))}><span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span></button>
            }
            if let Some(lands) = lands { <i class="pl-lands" class:pl-top={lands == "above"}></i> }
        </div>
    )
}

/// How the nodes of one line under a step and of its presses are called. The first of what is proposed has the name of the step.
fn named(step: StepId, nth: usize, one: &Under) -> (String, Vec<String>) {
    let id = if nth == 0 || one.of != "wish" { step.to_string() } else { format!("{step}-{nth}") };
    let act = |(_, act): &(_, DoPlan)| match act {
        DoPlan::Wish { take: true, .. } => "take",
        DoPlan::Wish { .. } => "leave",
        DoPlan::Tell { .. } => "tell",
        _ => "again",
    };
    (
        format!("{}-{id}", if one.of == "now" { "under" } else { one.of }),
        one.acts.iter().map(|it| format!("{}-{id}", act(it))).collect(),
    )
}

fn about(doc: &mut Document, at: NodeId, nova: &Nova, it: &Plan, step: &Step, at_step: usize) -> NodeId {
    let (thing, about) = (it.thing, &step.words);
    let calls = nova_desk::far(step) == Far::Waits;
    // One step is one row, until it has something to say.
    let there = |one: &Under| one.of != "now" || !one.says.is_empty() || one.since.is_some();
    let all: Vec<_> = nova
        .desk
        .under(it, at_step)
        .into_iter()
        .filter(there)
        .enumerate()
        .map(|(nth, one)| (named(step.id, nth, &one), one))
        .collect();
    // The words with the hour in them change at midnight and in the last minute.
    let plan = nova.desk.step_opens(step);
    let says = |doc: &mut Document, at: NodeId, one: &Under| match plan.filter(|_| one.of == "now") {
        Some(plan) => clock::plan_opens(doc, at, plan),
        None => ui!(retain doc, at => <span>{&one.says}</span>),
    };
    ui!(retain doc, at =>
        <div class="pl-about">
            for ((id, presses), one) in all.iter(), key = id.clone() {
                <div class="pl-quiet" class:pl-calls={calls && one.of == "now"} class:pl-wish={one.of == "wish" && !step.proposed()}>
                    if let Some(to) = one.to {
                        <button id={id.clone()} class="pl-goes" aria-label={if one.says.is_empty() { "Go to its session".to_owned() } else { one.says.clone() }}
                            on:click={opens(move |n| { hand_on_all(n); n.act_then_type(|d| d.go(View::Thing(to))); })}>
                            <span class="pl-says-now">{|doc: &mut Document, at| says(doc, at, one)}</span>
                            if let Some(since) = one.since { <span class="pl-since">{|doc: &mut Document, at| clock::short(doc, at, since)}</span> }
                        </button>
                    } else {
                        <span id={id.clone()} class="pl-goes">
                            <span class="pl-says-now">{|doc: &mut Document, at| says(doc, at, one)}</span>
                            if let Some(since) = one.since { <span class="pl-since">{|doc: &mut Document, at| clock::short(doc, at, since)}</span> }
                        </span>
                    }
                    if !one.acts.is_empty() { <span class="pl-acts">for (key, (name, act)) in presses.iter().zip(&one.acts), key = key.clone() {
                        <button id={key.clone()} class="act bare" aria-label={format!("{name}: {about}")} on:click={press({
                            let act = act.clone();
                            move |n| {
                                hand_on_all(n);
                                n.act(|d| d.do_plan(act.clone()));
                                // The word goes with what it did.
                                home(n, thing);
                            }
                        })}>{*name}</button>
                    }</span> }
                </div>
            }
        </div>
    )
}

/// Who does it. That it is this thread itself shows under the pointer only.
fn who(doc: &mut Document, at: NodeId, nova: &Nova, it: &Plan, step: &Step) -> NodeId {
    let (thing, id) = (it.thing, step.id);
    let [short, name] = nova.desk.step_by(it, step);
    let open = nova.is_open(glass::STEP) && nova.see::<Plans>().glass.is_some_and(|it| (it.0, it.1) == (thing, id));
    ui!(retain doc, at =>
        <button id={who_id(id)} class="act bare pl-who" class:usual={step.by == By::Here && step.folder.is_empty() && !open} aria-haspopup="dialog"
            aria-expanded={open.to_string()} aria-label={format!("Who does it: {name}")} title={name.clone()} on:click={press(move |n| glass::step(n, thing, id))}>
            <span class="fades">{&short}</span>
        </button>
    )
}

fn at_a_time(n: u32) -> String {
    if n == 1 { "One step at a time".into() } else { format!("At most {n} at a time") }
}

/// Start, and what it will do; once it goes on, how far it is, and Stop. On an empty page: the agent works by a list of its
/// own, and that can be the plan.
fn foot(doc: &mut Document, at: NodeId, nova: &Nova, it: &Plan) -> NodeId {
    let rev = it.rev;
    let thing = it.thing;
    let some = it.real().next().is_some();
    let list = nova.desk.doing(thing).filter(|it| !some && !it.page && !nova.desk.is_guest(thing));
    let says = match &list {
        Some(list) => format!("The agent works by a list of its own, {}", list.count()),
        // Until then the line of what is done says it.
        None if it.over() => nova_desk::plan_says(it),
        None => String::new(),
    };
    // It counts only among helpers: the thread itself does one after the other.
    let again = nova.desk.again_all(it);
    let helpers = it.real().filter(|step| step.by != By::Here && step.state != State::Done).count();
    ui!(retain doc, at =>
        <div class="pl-foot-place">if some || list.is_some() {
            <div class="pl-foot">
                <span class="pl-says" role="status">{&says}</span>
                if list.is_some() { <button id="take-list" class="act large" on:click={press(move |n| take_list(n, thing))}>{words::MAKE_PLAN}</button> }
                if some && helpers > 1 {
                    <button id={glass::rules_id(thing)} class="act bare" aria-haspopup="dialog" on:click={press(move |n| glass::rules(n, thing))}>{at_a_time(it.at_once)}</button>
                }
                if some { <button id="remove-plan" class="act bare" on:click={press(move |n| super::remove(n, thing))}>"Remove"</button> }
                if !again.is_empty() {
                    <button id="again-plan" class="act large" on:click={press(move |n| {
                        hand_on_all(n);
                        n.act(|d| again.iter().for_each(|it| d.do_plan(it.clone())));
                        home(n, thing);
                    })}>"Again"</button>
                } else if some && nova_desk::goes(it) {
                    <button id="stop-plan" class="act large" on:click={press(move |n| { n.act(|d| d.do_plan(DoPlan::Stop { thing, step: None, seen: None })); home(n, thing); })}>{words::STOP}</button>
                }
                if some && it.can_start() && !nova.desk.is_left(thing) { <button id="start-plan" class="act main large pl-start" on:click={press(move |n| start(n, thing, rev))}>"Start"</button> }
            </div>
        }</div>
    )
}
