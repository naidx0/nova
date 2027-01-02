//! Each press with a precondition gets its own subject. Taking a step out of the
//! replay never makes the following step depend on a question that no longer exists.
use crate::{
    Result,
    catalog::Verb,
    check::Book,
    company, issue, planning,
    play::{Step, make},
    setup,
    world::{PHONE, World},
};
use nova_desk::View;
use nova_model::{
    Act, ActId, AskId, Body, DecisionId, Do, How, ItemId, Kind, Mark, MemoryId, PersonId, RoutineId, Row, RuleId,
    ThingId, Up,
    plans::DoPlan,
    rooms::{May, See, Share},
    routines::DoRoutine,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Ready {
    pub thread: Option<ThingId>,
    pub ask: Option<AskId>,
    pub decision: Option<(DecisionId, u64)>,
    pub item: Option<ItemId>,
    pub note: Option<MemoryId>,
    pub rule: Option<RuleId>,
    pub guest: Option<PersonId>,
    pub phone: Option<usize>,
    pub routine: Option<RoutineId>,
    pub plan: Option<DoPlan>,
}

pub struct Shop {
    pub shared: ThingId,
    pub terminal: ThingId,
    pub file: String,
    /// What only the project remembers: it stays on its computer.
    pub note: (MemoryId, String),
    pub ready: BTreeMap<usize, Ready>,
}

impl Shop {
    pub async fn new(world: &mut World, steps: &[Step]) -> Result<Self> {
        use Verb::*;
        let shared = company::room(world, "clean").await?;
        let owner = &mut world.players[0];
        let folder = world.hosts[0].dir.path().join("shop");
        std::fs::create_dir_all(&folder).map_err(setup)?;
        let file = folder.join("hours.txt");
        std::fs::write(&file, "Open at eight").map_err(setup)?;
        let file = file.display().to_string();
        let idea = world.work[0].project;
        let project = owner.desk.make_project(0, "Counter", Some(folder.display().to_string()));
        let about = folder.display().to_string();
        let note = (owner.desk.remember(0, "Flour stands on the third shelf", Some(about.clone())), about);
        // An inert program in a throwaway project. Never start a user's shell.
        let exe = std::env::current_exe().map_err(setup)?;
        let shell = Some(format!("\"{}\" counter", exe.display()));
        let terminal = make(&mut owner.desk, project, Kind::Terminal { shell }, "Till");
        if steps.iter().any(|step| step.verb == PhoneMore) {
            for number in 1..=8 {
                let name = format!("Aisle {number}");
                let path = folder.join(&name);
                std::fs::create_dir(&path).map_err(setup)?;
                let aisle = owner.desk.make_project(0, &name, Some(path.display().to_string()));
                make(&mut owner.desk, aisle, Kind::Thread { pick: None }, &name);
            }
            // A folder stands in the list only for what is older than the newest sessions, and those are here.
            for number in 1..=10 {
                make(&mut owner.desk, idea, Kind::Thread { pick: None }, &format!("Order {number}"));
            }
        }
        let mut ready = BTreeMap::new();
        let (mut questions, mut lists, mut limits) = (vec![], vec![], vec![]);
        for step in steps {
            let mut slot = Ready::default();
            let desk = &mut owner.desk;
            let name = format!("Basket {}", step.index);
            match step.verb {
                AccountUse => {
                    desk.do_account(
                        step.home,
                        nova_model::DoAccount::New { agent: "pretend".into(), account: "2".into() },
                    );
                }
                PlanTake | PlanTitle | PlanWhy | PlanRules | PlanStart | PlanBegin | PlanStop | PlanRemove
                | PlanKeep | PlanPutOff | PlanAgain | PlanTell | PlanWish | StepNew | StepWords | StepDoneWhen
                | StepNeeds | StepBy | StepFolder | StepAfter | StepDone | StepGone | PhonePlan => {
                    let pick =
                        Some(nova_model::Pick { agent: "pretend".into(), model: Some("fine".into()), effort: None });
                    let thing = make(desk, idea, Kind::Thread { pick }, &name);
                    slot.thread = Some(thing);
                    // On the phone it is Start that is pressed.
                    let verb = if step.verb == PhonePlan { PlanBegin } else { step.verb };
                    slot.plan = planning::prepare(desk, thing, verb);
                    if verb == PlanTake {
                        lists.push(thing);
                    }
                }
                Draft | PhoneDraft | Group | Pin | PhonePin | PhoneRename | PhoneGroup | PhoneSettle => {
                    let thing = make(desk, idea, Kind::Thread { pick: None }, &name);
                    slot.thread = Some(thing);
                    if step.verb == PhoneDraft {
                        desk.typed(thing, "From the counter");
                    }
                }
                Delete | TakeBack | SendAgain | SendAgainWith | SendNow | WaitingHold | WaitingKeep | WaitingLetGo
                | WaitingTooLate | WaitingOrder | WaitingJoin | WaitingBack | PhoneNow | Stop | StopCall | Answer
                | Decide | PhoneChoose | PhonePicks | PhoneAside | PhoneLetter | PhoneOlderLetters | PhoneSteer
                | PhoneStop | PhoneUnfold | PhoneAgain | PhoneTakeBack | PhoneStopCall | PhonePrints | PhoneGoesOn
                | PhoneStays | Later | InboxTurn | InboxPress | InboxReply | InboxTicked | InboxUndo | InboxHalt
                | ControlAskAgain | Shorten => {
                    let broken = matches!(step.verb, SendAgain | SendAgainWith | PhoneAgain);
                    // A turn of another one with the same model that goes well would end the limit at once.
                    let model = match step.verb {
                        PhoneStays => "lost",
                        _ if broken => "broken",
                        _ => "fine",
                    };
                    let pick =
                        Some(nova_model::Pick { agent: "pretend".into(), model: Some(model.into()), effort: None });
                    let t = make(desk, idea, Kind::Thread { pick }, &name);
                    slot.thread = Some(t);
                    let words;
                    let text = match step.verb {
                        PhoneChoose | PhonePicks | PhoneAside | Answer | Later | InboxTurn | InboxPress
                        | InboxTicked | InboxUndo | ControlAskAgain | InboxReply => {
                            questions.push(t);
                            let free = if step.verb == InboxReply { "free" } else { "choose" };
                            // No two ask the same, so what an agent hears belongs to one of them.
                            words = format!("{free} Which one of {}? Yes, No\nsay Ready", step.index);
                            &words
                        }
                        StopCall | PhoneStopCall | PhonePrints => "behind till => open\nsay Ready",
                        PhoneGoesOn => {
                            "help rye asks Explore | Rye | Look at the rye.\nhelp rye fail No flour.\nsay Ready"
                        }
                        PhoneStays => {
                            limits.push(t);
                            "ran count => 12\nsay Half\nlimit 600"
                        }
                        // One that helps answers, so something was said in both directions.
                        PhoneLetter | PhoneOlderLetters => {
                            "tool start {\"name\": \"Rye\", \"words\": \"say Two loaves\"}\nsay Ready"
                        }
                        PhoneUnfold => "ran count => 12\nsay Ready",
                        Decide => "fail No more stock",
                        SendAgain | SendAgainWith | PhoneAgain => "say Again",
                        Delete => "",
                        Shorten => "full 50\nsay Ready",
                        // Only what a command holds up can be hurried.
                        PhoneNow => "between\nrun till\nwait",
                        _ => "say Started\nwait",
                    };
                    if !text.is_empty() {
                        desk.typed(t, text);
                        desk.send(t, Some(How::Next));
                    }
                    if matches!(
                        step.verb,
                        TakeBack
                            | SendNow
                            | WaitingHold
                            | WaitingKeep
                            | WaitingLetGo
                            | WaitingTooLate
                            | WaitingOrder
                            | WaitingJoin
                            | WaitingBack
                            | PhoneTakeBack
                            | PhoneNow
                    ) {
                        desk.typed(t, &format!("say Later {}", step.index));
                        desk.send(t, Some(How::Next));
                    }
                }
                Forget => slot.note = Some(desk.remember(0, &name, None)),
                ControlDropRule => {
                    let id = RuleId::new();
                    slot.rule = Some(id);
                    // The Pretend agent matches the first word of a rule against the thread title.
                    let act =
                        Act::Control(nova_model::DoControl::Rule { id, text: format!("Postage only {}", step.index) });
                    owner.send(0, Up::Do(Do { id: ActId::new(), act }), "")?;
                }
                RoomEnd => slot.guest = Some(desk.invite(shared, May::Read, See::FromNow)),
                PhoneLeave => slot.guest = Some(desk.invite(shared, May::Read, See::FromNow)),
                RoomUnshare | GetShared | PhoneRead => {
                    let id = ItemId::new();
                    slot.item = Some(id);
                    let path = if step.verb == PhoneRead {
                        let copy = folder.join(format!("counter-{}.txt", step.index));
                        std::fs::write(&copy, format!("Open at eight, counter {}", step.index)).map_err(setup)?;
                        copy.display().to_string()
                    } else {
                        file.clone()
                    };
                    let what = Share::File { path };
                    let act = Act::Room(nova_model::rooms::DoRoom::Share { thing: shared, id, what });
                    owner.send(0, Up::Do(Do { id: ActId::new(), act }), "")?;
                }
                RoutinePause | PhonePause | RoutineLimit | RoutineModel | RoutineAsYou | RoutineNow | RoutineDrop => {
                    let id = RoutineId::new();
                    slot.routine = Some(id);
                    let text = format!("Every 12 hours say {name}");
                    let act = Act::Routine(DoRoutine::Put { id, text, project: None, name: None });
                    owner.send(0, Up::Do(Do { id: ActId::new(), act }), "")?;
                }
                _ => {}
            }
            owner.flush("")?;
            ready.insert(step.index, slot);
        }
        world.pass(3_000).await?;
        // The simulated clock can run ahead of the agents that fill these rows.
        world
            .prepare(20_000, "the questions and lists did not arrive before play", |w| {
                let desk = &w.players[0].desk;
                questions.iter().all(|&id| desk.thing(id).is_some_and(|t| t.mark == Mark::Asks))
                    && lists
                        .iter()
                        .all(|&id| desk.thing(id).is_some_and(|t| matches!(t.mark, Mark::Fresh | Mark::Seen)))
                    && limits.iter().all(|&id| desk.goes_on_later(id).is_some())
            })
            .await?;
        // The list says that it asks before its talk has the question. Until then there is no button, and no answer goes out.
        let again: Vec<_> =
            steps.iter().filter(|s| s.verb == ControlAskAgain).filter_map(|s| ready[&s.index].thread).collect();
        world
            .prepare(20_000, "the questions to answer twice did not come to their talks before play", |w| {
                again.iter().all(|&id| !w.players[0].desk.questions(id).is_empty())
            })
            .await?;
        let book = Book::read(&world.hosts[0])?;
        for step in steps {
            let slot = ready.get_mut(&step.index).expect("fixture for each press");
            let Some(t) = slot.thread else { continue };
            match step.verb {
                PhonePin | PhoneRename | PhoneGroup | PhoneSettle => {
                    let owner = &mut world.players[0];
                    owner.desk.put_in_group(t, Some("Produce"));
                    owner.flush("")?;
                }
                PlanTake | PlanTell => {
                    let owner = &mut world.players[0];
                    planning::finish(slot, t, &book, &mut owner.desk)?;
                    owner.flush("")?;
                }
                PhoneChoose | PhonePicks | PhoneAside | Answer | Later | InboxTurn | InboxPress | InboxReply
                | InboxTicked | InboxUndo | ControlAskAgain => {
                    let ask = book
                        .items
                        .iter()
                        .find_map(|i| match &i.body {
                            Body::Ask(q) if i.thing == t => Some((q.id, &q.state)),
                            _ => None,
                        })
                        .ok_or_else(|| issue("setup", format!("no question for {:?}", step.verb)))?;
                    let (ask, state) = ask;
                    if *state != nova_model::AskState::Open {
                        return Err(issue(
                            "setup",
                            format!("question for {:?} already {state:?} before play", step.verb),
                        ));
                    }
                    slot.ask = Some(ask);
                    if step.verb == ControlAskAgain {
                        let owner = &mut world.players[0];
                        owner.desk.answer(t, ask, nova_model::Answer::Picked(vec![0]));
                        owner.flush("")?;
                    }
                }
                Decide => {
                    slot.decision = Some(
                        book.rows
                            .values()
                            .find_map(|r| match r {
                                Row::Decision(d) if d.about.is_some_and(|(thing, _)| thing == t) => Some((d.id, d.rev)),
                                _ => None,
                            })
                            .ok_or_else(|| issue("setup", "the stopped agent gave no decision"))?,
                    );
                }
                StopCall => {
                    let behind = |i: &&nova_model::Item| i.thing == t && matches!(&i.body, Body::Call(it) if it.behind);
                    slot.item = book.items.iter().find(behind).map(|i| i.id);
                }
                TakeBack | SendAgain | SendAgainWith | SendNow | WaitingHold | WaitingKeep | WaitingLetGo
                | WaitingTooLate | WaitingOrder | WaitingJoin | WaitingBack | PhoneAgain | PhoneTakeBack | PhoneNow => {
                    slot.item = Some(
                        book.items
                            .iter()
                            .rev()
                            .find(|i| i.thing == t && matches!(i.body, Body::Said(_)))
                            .ok_or_else(|| issue("setup", "the waiting line is missing"))?
                            .id,
                    );
                }
                _ => {}
            }
        }
        // Only what was answered can be asked again.
        world
            .prepare(20_000, "the first answers were not taken before play", |w| {
                let owner = &w.players[0];
                let answers = owner.sent.iter().filter(|(_, (_, it))| matches!(it, Act::Answer { .. }));
                answers.filter(|(id, _)| owner.done.contains_key(id)).count() == again.len()
            })
            .await?;
        for step in steps.iter().filter(|s| s.verb == PhoneLeave) {
            let slot = ready.get_mut(&step.index).expect("leaving phone");
            slot.phone = Some(world.guest_phone(shared, slot.guest.expect("guest invitation")).await?);
        }
        for step in steps.iter().filter(|s| {
            matches!(
                s.verb,
                PhoneUnfold
                    | PhoneAgain
                    | PhoneTakeBack
                    | PhoneNow
                    | PhoneStopCall
                    | PhonePrints
                    | PhoneGoesOn
                    | PhoneStays
            )
        }) {
            let t = ready[&step.index].thread.expect("phone item thread");
            world.players[PHONE].desk.go(View::Thing(t));
            world.players[PHONE].flush("")?;
            world
                .prepare(5_000, "a phone talk did not load before play", |w| w.players[PHONE].desk.around(t).loaded)
                .await?;
            if step.verb == PhoneNow {
                // By the clock of the phone it has not made way for three seconds.
                let phone = &mut world.players[PHONE];
                phone.flush("")?;
                phone.desk.time(phone.desk.now() + 3_000);
                phone.flush("")?;
            }
        }
        for step in steps.iter().filter(|s| matches!(s.verb, PhoneLetter | PhoneOlderLetters)) {
            let t = ready[&step.index].thread.expect("a session with messages");
            let phone = &mut world.players[PHONE];
            phone.desk.go(View::Thing(t));
            // Read once they stay on the phone, also when its line is gone at the press.
            phone.desk.follow_all(t);
            phone.flush("")?;
            let answered = |w: &World| {
                let desk = &w.players[PHONE].desk;
                desk.around(t).loaded && desk.trace(t).is_some_and(|it| it.letters().any(|it| it.answer))
            };
            world
                .prepare(20_000, "the messages between two agents did not come to the phone before play", answered)
                .await?;
        }
        for player in &mut world.players {
            player.desk.go(View::Thing(shared));
            player.flush("")?;
            player.presses.clear();
        }
        world.pass(1_000).await?;
        if !world.players[PHONE].desk.around(shared).loaded {
            return Err(issue("setup", "the phone did not receive the shared thread"));
        }
        if steps.iter().any(|s| matches!(s.verb, PhonePin | PhoneRename | PhoneGroup | PhoneSettle)) {
            let phone = &mut world.players[PHONE];
            phone.desk.fold_group("Produce");
            phone.flush("")?;
        }
        // This is the counter's saved draft, before the day or its outage starts.
        // It can already be in the empty phone box. Only the next edit makes it an alternative.
        for step in steps.iter().filter(|step| step.verb == PhoneDraft) {
            let t = ready[&step.index].thread.expect("phone draft thread");
            world
                .prepare(5_000, "the counter draft did not reach the phone before play", |w| {
                    w.players[PHONE].desk.paper(t).text == "From the counter"
                })
                .await?;
        }
        Ok(Self { shared, terminal, file, note, ready })
    }
}
